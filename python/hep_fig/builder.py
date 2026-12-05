"""Typed, fluent Python builder API compiling to the declarative ``hep-fig`` Scene IR.

Classes
-------
- :class:`Figure`: Top-level figure container (single pad, vertical stack, grid, inset, right sidebar).
  Compiles via :meth:`Figure.to_dict` / :meth:`Figure.to_json` and renders via ``render_json("figure", ...)``.
- :class:`Panel`: Single coordinate frame holding z-ordered data, stacked histograms, signals, curves,
  bands, heatmaps, contours, bars, error rows, reference lines/spans, arrows, and annotations.
- :class:`StackHandle`: Fluent handle returned by :meth:`Panel.add_stack` for attaching hatched or
  shaded total background uncertainties (:meth:`StackHandle.set_uncertainty`).
- :class:`Sidebar`: Chainable right-hand sidebar container holding style keys, legends, and notes.
"""

from __future__ import annotations

import abc
import copy
import json
import math
import os
from collections.abc import Iterable, Mapping, Sequence
from pathlib import Path
from typing import Any, Union

PathLike = Union[str, "os.PathLike[str]"]

# Petroff's CMS colourblind-safe categorical palette (arXiv:2107.02270), matching Rust PALETTE.
DEFAULT_PALETTE: tuple[str, ...] = (
    "#3F90DA",
    "#FFA90E",
    "#BD1F01",
    "#832DB6",
    "#A96B59",
    "#3D9350",
    "#E76300",
    "#94A4A2",
    "#6CA3A8",
    "#717581",
)

# ---------------------------------------------------------------------------
# Zero-dependency normalization & array coercion helpers
# ---------------------------------------------------------------------------


def _normalize(obj: Any) -> Any:
    """Recursively convert NumPy/PyTorch/JAX arrays, scalars, Paths, and iterables to JSON-safe types."""
    if obj is None or isinstance(obj, (bool, int, float, str)):
        return obj
    if isinstance(obj, os.PathLike):
        return os.fspath(obj)
    if hasattr(obj, "tolist") and callable(obj.tolist):
        return _normalize(obj.tolist())
    if hasattr(obj, "item") and callable(obj.item) and not isinstance(obj, Mapping):
        return _normalize(obj.item())
    if isinstance(obj, Mapping):
        return {str(k): _normalize(v) for k, v in obj.items()}
    if isinstance(obj, (list, tuple, set)):
        return [_normalize(x) for x in obj]
    return obj


def _clean_dict(d: dict[str, Any]) -> dict[str, Any]:
    """Return a shallow copy of *d* with all ``None``-valued entries removed."""
    return {k: v for k, v in d.items() if v is not None}


def _to_float(x: Any) -> float:
    """Convert a Python or NumPy scalar to a built-in ``float``."""
    v = _normalize(x)
    return float(v)


def _to_float_list(seq: Any, *, name: str = "values") -> list[float]:
    """Convert any 1D sequence or array-like object into a list of finite floats."""
    norm = _normalize(seq)
    if isinstance(norm, (str, bytes)) or not isinstance(norm, Iterable):
        raise TypeError(f"{name} must be a 1D sequence of numbers (got {type(seq).__name__})")
    out: list[float] = []
    for item in norm:
        f = float(item)
        out.append(f)
    return out


def _to_pair(val: Sequence[Any], *, name: str = "range") -> list[float]:
    pair = _to_float_list(val, name=name)
    if len(pair) != 2:
        raise ValueError(f"{name} must contain exactly 2 numbers (got {len(pair)})")
    return pair


def _unpack_errors(
    err: Any,
    n: int,
    *,
    name: str = "errors",
) -> tuple[list[float], list[float]]:
    """Normalize symmetric 1D errors or asymmetric ``(lo, hi)`` error pairs into ``(lo, hi)``."""
    norm = _normalize(err)
    if (
        isinstance(norm, (list, tuple))
        and len(norm) == 2
        and isinstance(norm[0], (list, tuple))
        and isinstance(norm[1], (list, tuple))
    ):
        lo = _to_float_list(norm[0], name=f"{name}[0]")
        hi = _to_float_list(norm[1], name=f"{name}[1]")
    else:
        sym = _to_float_list(norm, name=name)
        lo = sym
        hi = list(sym)
    if len(lo) != n or len(hi) != n:
        raise ValueError(f"{name} length mismatch: expected {n}, got ({len(lo)}, {len(hi)})")
    return lo, hi


def _is_number(x: Any) -> bool:
    return isinstance(x, (int, float)) and not isinstance(x, bool)


def _split_finite_polyline(xs: Sequence[float], ys: Sequence[float]) -> list[list[list[float]]]:
    """Split an ``(xs, ys)`` polyline on non-finite (NaN/Inf) entries into valid segments."""
    if len(xs) != len(ys):
        raise ValueError(f"curve x and y must have equal length ({len(xs)} != {len(ys)})")
    segments: list[list[list[float]]] = []
    cur: list[list[float]] = []
    for x, y in zip(xs, ys):
        fx, fy = float(x), float(y)
        if math.isfinite(fx) and math.isfinite(fy):
            cur.append([fx, fy])
        elif cur:
            if len(cur) >= 2:
                segments.append(cur)
            cur = []
    if len(cur) >= 2:
        segments.append(cur)
    elif len(cur) == 1 and not segments:
        segments.append(cur)
    return segments


def _normalize_contour_segments(data: Any) -> list[list[list[float]]]:
    """Normalize contour data into ``[[[x, y], ...], ...]`` multi-segment polylines.

    Accepted input forms:
    - ``{"segments": [...]}`` or ``{"x": xs, "y": ys}``
    - ``(xs, ys)`` pair of 1D sequences (automatically splits on NaN separators)
    - ``[[x0, y0], [x1, y1], ...]`` single ``(N, 2)`` polyline
    - ``[[[x0, y0], ...], [[x2, y2], ...]]`` list of polylines
    - ``[(xs1, ys1), (xs2, ys2), ...]`` list of ``(xs, ys)`` polyline pairs
    """
    norm = _normalize(data)
    if isinstance(norm, Mapping):
        if "segments" in norm and norm["segments"] is not None:
            return _normalize_contour_segments(norm["segments"])
        if "x" in norm and "y" in norm:
            return _split_finite_polyline(norm["x"], norm["y"])
        raise ValueError("contour mapping must contain 'segments' or ('x', 'y')")

    if not isinstance(norm, (list, tuple)) or len(norm) == 0:
        return []

    first = norm[0]
    # Form 1: (xs, ys) pair of 1D numeric sequences where len(norm) == 2 and elements of norm[0] are numbers
    if (
        len(norm) == 2
        and isinstance(first, (list, tuple))
        and isinstance(norm[1], (list, tuple))
        and (len(first) == 0 or _is_number(first[0]))
    ):
        # Distinguish a 2-point single polyline [[x0, y0], [x1, y1]] vs (xs, ys) with len 2!
        # If lengths differ, cannot be (xs, ys); if len(first) != 2, definitely (xs, ys).
        # If both are length 2, treat a tuple (xs, ys) as (xs, ys) and list-of-lists as [[x0,y0],[x1,y1]]
        # unless the raw input was a 2-tuple of sequences.
        if len(first) != 2 or isinstance(data, tuple):
            return _split_finite_polyline(first, norm[1])
        # Fall through to 2-point single polyline [[x0, y0], [x1, y1]]

    # Form 2: Single (N, 2) polyline: [[x0, y0], [x1, y1], ...]
    if isinstance(first, (list, tuple)) and len(first) == 2 and _is_number(first[0]) and _is_number(first[1]):
        xs = [float(pt[0]) for pt in norm]
        ys = [float(pt[1]) for pt in norm]
        return _split_finite_polyline(xs, ys)

    # Form 3: List of segments — each segment is either [[x, y], ...] or (xs, ys)
    segments: list[list[list[float]]] = []
    for seg in norm:
        if not isinstance(seg, (list, tuple)) or len(seg) == 0:
            continue
        s0 = seg[0]
        if (
            len(seg) == 2
            and isinstance(s0, (list, tuple))
            and isinstance(seg[1], (list, tuple))
            and (len(s0) == 0 or _is_number(s0[0]))
            and (len(s0) != 2 or isinstance(seg, tuple))
        ):
            segments.extend(_split_finite_polyline(s0, seg[1]))
        elif isinstance(s0, (list, tuple)) and len(s0) == 2 and _is_number(s0[0]):
            xs = [float(pt[0]) for pt in seg]
            ys = [float(pt[1]) for pt in seg]
            segments.extend(_split_finite_polyline(xs, ys))
        else:
            raise ValueError(f"unrecognized contour segment shape: {seg!r}")
    return segments


# ---------------------------------------------------------------------------
# Pure-Python exact HEP statistics (matching src/stats.rs & src/shapes.rs)
# ---------------------------------------------------------------------------

_HALF_LN_TWO_PI = 0.5 * math.log(2.0 * math.pi)
_GARWOOD_ALPHA = 1.0 - 0.682689492137086


def _continued_fraction(b0: float, term_fn: Any) -> float:
    tiny = 1e-300
    val = tiny if abs(b0) < tiny else b0
    c = val
    d = 0.0
    for n in range(1, 200_000):
        a_n, b_n = term_fn(float(n))
        denom = b_n + a_n * d
        d = 1.0 / (tiny if abs(denom) < tiny else denom)
        c_num = b_n + a_n / c
        c = tiny if abs(c_num) < tiny else c_num
        step = c * d
        val *= step
        if abs(step - 1.0) <= 2.220446049250313e-16:
            break
    return val


def _gamma_p(a: float, x: float) -> float:
    """Regularized lower incomplete gamma function P(a, x)."""
    if a <= 0.0:
        return 1.0
    if x <= 0.0:
        return 0.0
    if math.isinf(x):
        return 1.0
    ln_front = a * math.log(x) - x - math.lgamma(a)
    if x < a + 1.0:
        term = 1.0
        total = 1.0
        k = a
        for _ in range(100_000):
            k += 1.0
            term *= x / k
            total += term
            if term <= total * 1e-16:
                break
        res = math.exp(ln_front - math.log(a)) * total
        return min(max(res, 0.0), 1.0)
    frac = _continued_fraction(x + 1.0 - a, lambda n: (-n * (n - a), x + 2.0 * n + 1.0 - a))
    q = math.exp(ln_front) / frac
    return min(max(1.0 - q, 0.0), 1.0)


def _gamma_quantile(p: float, a: float) -> float:
    """Solve P(a, x) = p by bisection."""
    lo = 0.0
    hi = a + 20.0 * math.sqrt(max(a, 1.0)) + 20.0
    while _gamma_p(a, hi) < p:
        hi *= 2.0
    for _ in range(100):
        mid = 0.5 * (lo + hi)
        if _gamma_p(a, mid) < p:
            lo = mid
        else:
            hi = mid
    return 0.5 * (lo + hi)


def _beta_left(x: float, y: float, a: float, b: float) -> float:
    def _term(n: float) -> tuple[float, float]:
        m = math.floor(0.5 * n)
        if n % 2.0 == 0.0:
            d_n = m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m))
        else:
            d_n = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0))
        return (d_n, 1.0)

    frac = _continued_fraction(1.0, _term)
    ln_front = a * math.log(x) + b * math.log(y) + math.lgamma(a + b) - math.lgamma(a) - math.lgamma(b)
    val = math.exp(ln_front - math.log(a * frac))
    return 0.0 if val < 2.2250738585072014e-308 else min(val, 1.0)


def _beta_incomplete(x: float, a: float, b: float) -> float:
    """Regularized incomplete beta function I_x(a, b)."""
    if a <= 0.0 or b <= 0.0 or x <= 0.0:
        return 0.0
    if x >= 1.0:
        return 1.0
    y = 1.0 - x
    if x <= (a + 1.0) / (a + b + 2.0):
        return _beta_left(x, y, a, b)
    return max(0.0, 1.0 - _beta_left(y, x, b, a))


def _normal_quantile(p: float) -> float:
    """Standard normal quantile Phi^{-1}(p) via Acklam's approximation + Halley refinement."""
    if not (0.0 < p < 1.0) or math.isnan(p):
        return 0.0
    a = (
        -3.969683028665376e01,
        2.209460984245205e02,
        -2.759285104469687e02,
        1.383577518672690e02,
        -3.066479806614716e01,
        2.506628277459239e00,
    )
    b = (
        -5.447609879822406e01,
        1.615858368580409e02,
        -1.556989798598866e02,
        6.680131188771972e01,
        -1.328068155288572e01,
    )
    c = (
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e00,
        -2.549732539343734e00,
        4.374664141464968e00,
        2.938163982698783e00,
    )
    d = (
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e00,
        3.754408661907416e00,
    )
    lo = 0.02425
    if p < lo:
        q = math.sqrt(-2.0 * math.log(p))
        x = (((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5]) / (
            ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q) + 1.0
        )
    elif p <= 1.0 - lo:
        q = p - 0.5
        r = q * q
        x = (
            (((((a[0] * r + a[1]) * r + a[2]) * r + a[3]) * r + a[4]) * r + a[5]) * q
            / (((((b[0] * r + b[1]) * r + b[2]) * r + b[3]) * r + b[4]) * r + 1.0)
        )
    else:
        q = math.sqrt(-2.0 * math.log(1.0 - p))
        x = -(((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5]) / (
            ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q) + 1.0
        )
    inv_sqrt2 = 1.0 / math.sqrt(2.0)
    sqrt_two_pi = math.sqrt(2.0 * math.pi)
    for _ in range(3):
        err = 0.5 * math.erfc(-x * inv_sqrt2) - p
        u = err * sqrt_two_pi * math.exp(0.5 * x * x)
        x -= u / (1.0 + 0.5 * x * u)
    return x


def garwood_errors(n: float) -> tuple[float, float]:
    """Exact 68.27% CL Poisson (Garwood) lower and upper errors ``(err_lo, err_hi)``."""
    if not math.isfinite(n) or n < 0.0:
        return (0.0, 0.0)
    lo = n - _gamma_quantile(0.5 * _GARWOOD_ALPHA, n) if n > 0.0 else 0.0
    hi = _gamma_quantile(1.0 - 0.5 * _GARWOOD_ALPHA, n + 1.0) - n
    return (max(0.0, lo), max(0.0, hi))


def compute_significance(
    obs: float,
    bkg: float,
    bkg_err: float = 0.0,
    *,
    method: str = "cousins_highland",
) -> float:
    """Compute signed per-bin data-vs-background significance.

    Methods
    -------
    - ``"cousins_highland"`` (default): Exact Cousins-Highland / Choudalakis-Casadei (arXiv:1111.2062)
      marginalized Gamma-Poisson binomial tail converted to signed Gaussian sigma (exact Poisson limit
      when ``bkg_err <= 0``).
    - ``"asymptotic"``: Signed Cowan et al. (2011) profile-likelihood significance with Gaussian
      background uncertainty.
    - ``"pull"``: Standardized pull ``(obs - bkg) / sqrt(sigma_obs^2 + bkg_err^2)`` using asymmetric
      Garwood errors on ``obs``.
    """
    if not (math.isfinite(obs) and math.isfinite(bkg) and math.isfinite(bkg_err)):
        return 0.0
    if bkg <= 0.0 or obs == bkg:
        return 0.0

    m = method.strip().lower().replace("-", "_")
    err = max(0.0, bkg_err)

    if m == "pull":
        g_lo, g_hi = garwood_errors(max(obs, 0.0))
        data_err = g_lo if obs > bkg else g_hi
        denom = math.hypot(data_err, err)
        return (obs - bkg) / denom if denom > 0.0 else 0.0

    if m == "asymptotic":
        sign = 1.0 if obs > bkg else -1.0
        n = max(obs, 0.0)
        if err <= 0.0:
            if n == 0.0:
                val = 2.0 * bkg
            else:
                val = 2.0 * (n * math.log(n / bkg) - (n - bkg))
            return sign * math.sqrt(max(0.0, val))
        s2 = err * err
        b0 = bkg
        if n == 0.0:
            val = 2.0 * (b0 - (b0 * b0 / s2) * math.log(1.0 + s2 / b0))
            return sign * math.sqrt(max(0.0, val))
        # Exact Cowan et al. (2011) Eq. (25) / profile likelihood with auxiliary measurement
        tot = b0 + s2
        term1 = n * math.log(n * tot / (b0 * b0 + n * s2))
        term2 = (b0 * b0 / s2) * math.log(1.0 + s2 * (n - b0) / (b0 * tot))
        val = 2.0 * (term1 - term2)
        return sign * math.sqrt(max(0.0, val))

    # Default: "cousins_highland" (exact Gamma-Poisson / BinomialObsZ)
    n = max(obs, 0.0)
    use_poisson = err <= 0.0 or (bkg / err) > 1e4
    if n > bkg:
        if use_poisson:
            p = _gamma_p(n, bkg)
        else:
            tau = bkg / (err * err)
            n_off = tau * bkg
            p = _beta_incomplete(1.0 / (1.0 + tau), n, n_off + 1.0)
        if p <= 0.0:
            return compute_significance(obs, bkg, err, method="asymptotic")
        if p >= 0.5:
            return 0.0
        return max(0.0, -_normal_quantile(p))
    else:
        if use_poisson:
            p = 1.0 - _gamma_p(n + 1.0, bkg)
        else:
            tau = bkg / (err * err)
            n_off = tau * bkg
            p = _beta_incomplete(tau / (1.0 + tau), n_off + 1.0, n + 1.0)
        if p <= 0.0:
            return compute_significance(obs, bkg, err, method="asymptotic")
        if p >= 0.5:
            return 0.0
        return min(0.0, _normal_quantile(p))


# ---------------------------------------------------------------------------
# Half-plane polygon clipper for forbidden kinematic wedges
# ---------------------------------------------------------------------------


def _clip_rect_halfplane(
    xmin: float,
    xmax: float,
    ymin: float,
    ymax: float,
    slope: float,
    intercept: float,
    side: str,
    *,
    log_y: bool = False,
    log_x: bool = False,
    n_samples: int = 32,
) -> tuple[list[list[float]], tuple[float, float] | None]:
    """Clip ``[xmin, xmax] x [ymin, ymax]`` against ``y >= slope*x + intercept`` (above) or ``<=`` (below).

    Returns ``(polygon_vertices, diagonal_midpoint)``. Samples the diagonal boundary with *n_samples*
    points when either axis is logarithmic so the kinematic boundary stays exact under log transforms.
    """
    above = side.strip().lower() != "below"

    def signed_dist(x: float, y: float) -> float:
        diff = y - (slope * x + intercept)
        return diff if above else -diff

    poly: list[tuple[float, float]] = [
        (xmin, ymin),
        (xmax, ymin),
        (xmax, ymax),
        (xmin, ymax),
    ]
    clipped: list[tuple[float, float]] = []
    boundary_pts: list[tuple[float, float]] = []

    for i in range(len(poly)):
        p1 = poly[i]
        p2 = poly[(i + 1) % len(poly)]
        d1 = signed_dist(p1[0], p1[1])
        d2 = signed_dist(p2[0], p2[1])
        in1 = d1 >= 0.0
        in2 = d2 >= 0.0
        if in1:
            clipped.append(p1)
            if abs(d1) <= 1e-12:
                boundary_pts.append(p1)
        if in1 != in2 and abs(d1 - d2) > 1e-15:
            t = d1 / (d1 - d2)
            inter = (p1[0] + t * (p2[0] - p1[0]), p1[1] + t * (p2[1] - p1[1]))
            clipped.append(inter)
            boundary_pts.append(inter)

    if len(clipped) < 3:
        return ([], None)

    # Deduplicate consecutive identical points
    dedup: list[tuple[float, float]] = []
    for pt in clipped:
        if not dedup or math.hypot(pt[0] - dedup[-1][0], pt[1] - dedup[-1][1]) > 1e-12:
            dedup.append(pt)
    if len(dedup) > 1 and math.hypot(dedup[0][0] - dedup[-1][0], dedup[0][1] - dedup[-1][1]) <= 1e-12:
        dedup.pop()

    # Subdivide any edge lying along y = slope*x + intercept when axes are logarithmic
    final_pts: list[list[float]] = []
    if log_x or log_y:
        m = len(dedup)
        for i in range(m):
            p1 = dedup[i]
            p2 = dedup[(i + 1) % m]
            final_pts.append([p1[0], p1[1]])
            if abs(signed_dist(p1[0], p1[1])) < 1e-7 and abs(signed_dist(p2[0], p2[1])) < 1e-7:
                for k in range(1, n_samples):
                    frac = k / float(n_samples)
                    if log_x and p1[0] > 0 and p2[0] > 0:
                        xk = p1[0] * ((p2[0] / p1[0]) ** frac)
                    else:
                        xk = p1[0] + frac * (p2[0] - p1[0])
                    yk = slope * xk + intercept
                    if ymin <= yk <= ymax:
                        final_pts.append([xk, yk])
    else:
        final_pts = [[p[0], p[1]] for p in dedup]

    # Deduplicate boundary endpoints to find diagonal midpoint for optional annotation
    b_dedup: list[tuple[float, float]] = []
    for pt in boundary_pts:
        if all(math.hypot(pt[0] - q[0], pt[1] - q[1]) > 1e-9 for q in b_dedup):
            b_dedup.append(pt)
    midpoint: tuple[float, float] | None = None
    if len(b_dedup) >= 2:
        a_pt, b_pt = b_dedup[0], b_dedup[1]
        if log_x and a_pt[0] > 0 and b_pt[0] > 0:
            mx = math.sqrt(a_pt[0] * b_pt[0])
        else:
            mx = 0.5 * (a_pt[0] + b_pt[0])
        my = slope * mx + intercept
        midpoint = (mx, my)

    return (final_pts, midpoint)


# ---------------------------------------------------------------------------
# Native extension binding helper (graceful in unbuilt pure-Python checkouts)
# ---------------------------------------------------------------------------


def _native_render_figure(spec_json: str) -> Any:
    from ._native import render_json  # pylint: disable=import-outside-toplevel

    return render_json("figure", spec_json)


# ---------------------------------------------------------------------------
# StackHandle
# ---------------------------------------------------------------------------


class StackHandle:
    """Fluent handle returned by :meth:`Panel.add_stack` for attaching uncertainty bands."""

    def __init__(self, panel: Panel, layer: dict[str, Any], n_bins: int) -> None:
        self._panel = panel
        self._layer = layer
        self._n_bins = n_bins

    @property
    def panel(self) -> Panel:
        """The parent :class:`Panel` owning this stack layer."""
        return self._panel

    def set_uncertainty(
        self,
        lo: Any,
        hi: Any = None,
        *,
        label: str = "SM unc.",
        color: str = "#333333",
        hatch: str | None = "/",
        fill: str | None = None,
        alpha: float = 0.35,
    ) -> StackHandle:
        """Attach a symmetric or asymmetric total uncertainty band to the stack.

        Examples
        --------
        ``p.add_stack(...).set_uncertainty(err_sym, hatch="/")``
        ``p.add_stack(...).set_uncertainty(err_lo, err_hi, hatch="/", label="SM unc.")``
        ``p.add_stack(...).set_uncertainty((err_lo, err_hi), hatch="/")``
        """
        if hi is None:
            e_lo, e_hi = _unpack_errors(lo, self._n_bins, name="uncertainty")
        else:
            e_lo = _to_float_list(lo, name="errors_lo")
            e_hi = _to_float_list(hi, name="errors_hi")
            if len(e_lo) != self._n_bins or len(e_hi) != self._n_bins:
                raise ValueError(
                    f"uncertainty length mismatch: expected {self._n_bins}, got ({len(e_lo)}, {len(e_hi)})"
                )
        self._layer["uncertainty"] = _clean_dict(
            {
                "label": label,
                "errors_lo": e_lo,
                "errors_hi": e_hi,
                "color": color,
                "hatch": hatch,
                "fill": fill,
                "alpha": float(alpha),
            }
        )
        self._panel._invalidate()
        return self


# ---------------------------------------------------------------------------
# Sidebar
# ---------------------------------------------------------------------------


class Sidebar:
    """Chainable right-hand sidebar container holding style keys, legends, and notes."""

    def __init__(self, figure: Figure, *, side: str = "right", width_frac: float = 0.36) -> None:
        self._fig = figure
        self._side = side
        self._width_frac = float(width_frac)
        self._blocks: list[dict[str, Any]] = []

    @property
    def figure(self) -> Figure:
        """The parent :class:`Figure`."""
        return self._fig

    @property
    def width_frac(self) -> float:
        return self._width_frac

    @width_frac.setter
    def width_frac(self, value: float) -> None:
        self._width_frac = float(value)
        self._fig._invalidate()

    def add_style_key(
        self,
        title: str | None = "Line Conventions",
        *,
        obs: bool | str = False,
        exp: bool | str = False,
        obs_color: str = "#222222",
        exp_color: str = "#222222",
        lep: str | None = None,
        lep_color: str = "#D5D8DC",
        lep_alpha: float = 0.55,
        patches: Sequence[Mapping[str, Any]] | None = None,
        entries: Sequence[Mapping[str, Any]] | None = None,
        frame: bool = True,
        bg: str | None = None,
        alpha: float | None = None,
        size: float | None = None,
    ) -> Sidebar:
        """Append a styled key block (e.g. Solid=Observed, Dashed=Expected, LEP patch)."""
        built: list[dict[str, Any]] = []
        if obs:
            obs_lbl = obs if isinstance(obs, str) else "Observed (95% CL)"
            built.append(
                {
                    "label": obs_lbl,
                    "color": obs_color,
                    "line": obs_color,
                    "line_width": 2.4,
                    "style": "solid",
                }
            )
        if exp:
            exp_lbl = exp if isinstance(exp, str) else "Expected (95% CL)"
            built.append(
                {
                    "label": exp_lbl,
                    "color": exp_color,
                    "line": exp_color,
                    "line_width": 2.0,
                    "style": "dashed",
                }
            )
        if lep:
            built.append(
                {
                    "label": str(lep),
                    "color": lep_color,
                    "fill": lep_color,
                    "fill_alpha": float(lep_alpha),
                }
            )
        if patches:
            for p in patches:
                p_col = p.get("color", "#D5D8DC")
                entry = _clean_dict(
                    {
                        "label": str(p["label"]),
                        "color": p_col,
                        "fill": p.get("fill", p_col),
                        "fill_alpha": float(p.get("alpha", p.get("fill_alpha", 0.55))),
                        "hatch": p.get("hatch"),
                        "hatch_color": p.get("hatch_color"),
                        "hatch_alpha": p.get("hatch_alpha"),
                    }
                )
                built.append(entry)
        if entries:
            for e in entries:
                built.append(_normalize(dict(e)))

        self._blocks.append(
            _clean_dict(
                {
                    "kind": "style_key",
                    "title": title,
                    "entries": built,
                    "frame": frame,
                    "bg": bg,
                    "alpha": float(alpha) if alpha is not None else None,
                    "size": float(size) if size is not None else None,
                }
            )
        )
        self._fig._invalidate()
        return self

    def add_legend(
        self,
        title: str | None = None,
        *,
        panel: int = 0,
        ncol: int = 1,
        ncols: int | None = None,
        frame: bool = True,
        bg: str | None = None,
        alpha: float | None = None,
        size: float | None = None,
    ) -> Sidebar:
        """Append a panel legend block inside the sidebar."""
        eff_ncol = int(ncols if ncols is not None else ncol)
        self._blocks.append(
            _clean_dict(
                {
                    "kind": "legend",
                    "title": title,
                    "panel": int(panel),
                    "ncol": eff_ncol,
                    "frame": frame,
                    "bg": bg,
                    "alpha": float(alpha) if alpha is not None else None,
                    "size": float(size) if size is not None else None,
                }
            )
        )
        # Suppress duplicate in-frame legend on that panel unless explicitly configured by user.
        if 0 <= panel < len(self._fig._panels):
            target = self._fig._panels[panel]
            if not target._legend_explicit:
                target._legend["pos"] = "none"
        self._fig._invalidate()
        return self

    def add_note(
        self,
        text: str,
        *,
        bg: str = "#F7F8FA",
        border: str = "#D0D4DC",
        rx: float = 6.0,
        size: float | None = None,
    ) -> Sidebar:
        """Append a rounded TLatex note card to the sidebar."""
        self._blocks.append(
            _clean_dict(
                {
                    "kind": "note",
                    "text": str(text),
                    "bg": bg,
                    "border": border,
                    "rx": float(rx),
                    "size": float(size) if size is not None else None,
                }
            )
        )
        self._fig._invalidate()
        return self

    def to_dict(self) -> dict[str, Any]:
        return {
            "side": self._side,
            "width_frac": self._width_frac,
            "blocks": copy.deepcopy(self._blocks),
        }


# ---------------------------------------------------------------------------
# Panel
# ---------------------------------------------------------------------------


class Panel:
    """Single plot frame holding axes, grid, colorbar, header, legend, and z-ordered layers."""

    def __init__(
        self,
        figure: Figure,
        *,
        id: str | None = None,
        title: str | None = None,
        inset: dict[str, Any] | None = None,
        x_title: str | None = None,
        y_title: str | None = None,
        x_range: Sequence[float] | None = None,
        y_range: Sequence[float] | None = None,
        log_x: bool = False,
        log_y: bool = False,
        edges: Sequence[float] | None = None,
        categories: Sequence[str] | None = None,
        label_angle: float | None = None,
        label_size: float | None = None,
        tick_dir: str | None = None,
        y_tick_dir: str | None = None,
        y_categories: Sequence[str] | None = None,
        y_color: str | None = None,
        show_x_labels: bool | None = None,
        grid: bool | str | Mapping[str, Any] | None = None,
        grid_x: bool | None = None,
        grid_y: bool | None = None,
        minor_grid: bool | None = None,
        minor_x: bool | None = None,
        minor_y: bool | None = None,
        grid_style: str | None = None,
        grid_color: str | None = None,
        grid_over_heatmap: bool | None = None,
        header: Mapping[str, Any] | bool | None = None,
    ) -> None:
        self._fig = figure
        self._id = id
        self._title = title
        self._inset = inset
        self._default_edges: list[float] | None = (
            _to_float_list(edges, name="edges") if edges is not None else None
        )
        self._color_idx = 0

        self._x_axis: dict[str, Any] = _clean_dict(
            {
                "title": x_title,
                "range": _to_pair(x_range, name="x_range") if x_range is not None else None,
                "log": True if log_x else None,
                "categories": [str(c) for c in categories] if categories is not None else None,
                "label_angle": float(label_angle) if label_angle is not None else None,
                "label_size": float(label_size) if label_size is not None else None,
                "tick_dir": tick_dir,
                "show_labels": show_x_labels,
            }
        )
        if categories is not None and self._default_edges is None:
            self._default_edges = [float(i) for i in range(len(categories) + 1)]
        if self._default_edges is not None and "range" not in self._x_axis and len(self._default_edges) >= 2:
            self._x_axis["range"] = [self._default_edges[0], self._default_edges[-1]]

        self._y_axis: dict[str, Any] = _clean_dict(
            {
                "title": y_title,
                "range": _to_pair(y_range, name="y_range") if y_range is not None else None,
                "log": True if log_y else None,
                "categories": [str(c) for c in y_categories] if y_categories is not None else None,
                "tick_dir": y_tick_dir if y_tick_dir is not None else tick_dir,
                "color": y_color,
            }
        )
        self._y2_axis: dict[str, Any] | None = None
        self._x2_axis: dict[str, Any] | None = None
        self._grid: dict[str, Any] = {}
        self._colorbar: dict[str, Any] | None = None
        self._header: dict[str, Any] | None = None
        self._legend: dict[str, Any] = {}
        self._legend_explicit = False
        self._layers: list[dict[str, Any]] = []
        self._pending_cut_arrows: list[dict[str, Any]] = []

        # Configure grid if any grid option was supplied
        if any(
            opt is not None
            for opt in (grid, grid_x, grid_y, minor_grid, minor_x, minor_y, grid_style, grid_color, grid_over_heatmap)
        ):
            self._apply_grid_options(
                grid=grid,
                grid_x=grid_x,
                grid_y=grid_y,
                minor_grid=minor_grid,
                minor_x=minor_x,
                minor_y=minor_y,
                grid_style=grid_style,
                grid_color=grid_color,
                grid_over_heatmap=grid_over_heatmap,
            )

        if header is not None:
            if isinstance(header, bool):
                self._header = {"show": header}
            elif isinstance(header, Mapping):
                self._header = _clean_dict(_normalize(dict(header)))

    def _invalidate(self) -> None:
        self._fig._invalidate()

    def _next_color(self) -> str:
        col = DEFAULT_PALETTE[self._color_idx % len(DEFAULT_PALETTE)]
        self._color_idx += 1
        return col

    def _resolve_edges(self, edges: Any, n_bins: int) -> list[float]:
        if edges is not None:
            e = _to_float_list(edges, name="edges")
            if len(e) != n_bins + 1:
                raise ValueError(f"edges must have length {n_bins + 1} for {n_bins} bins (got {len(e)})")
            if self._default_edges is None:
                self._default_edges = list(e)
            return e
        if self._default_edges is not None:
            if len(self._default_edges) != n_bins + 1:
                raise ValueError(
                    f"panel default edges have {len(self._default_edges) - 1} bins, "
                    f"but layer has {n_bins} values; pass explicit edges="
                )
            return list(self._default_edges)
        e = [float(i) for i in range(n_bins + 1)]
        self._default_edges = list(e)
        return e

    def _apply_grid_options(
        self,
        *,
        grid: bool | str | Mapping[str, Any] | None = None,
        grid_x: bool | None = None,
        grid_y: bool | None = None,
        minor_grid: bool | None = None,
        minor_x: bool | None = None,
        minor_y: bool | None = None,
        grid_style: str | None = None,
        grid_color: str | None = None,
        grid_over_heatmap: bool | None = None,
    ) -> None:
        if isinstance(grid, Mapping):
            self._grid.update(_clean_dict(_normalize(dict(grid))))
        elif isinstance(grid, str):
            self._grid["x"] = True
            self._grid["y"] = True
            self._grid["style"] = grid
        elif isinstance(grid, bool):
            self._grid["x"] = grid
            self._grid["y"] = grid

        if grid_x is not None:
            self._grid["x"] = bool(grid_x)
        if grid_y is not None:
            self._grid["y"] = bool(grid_y)
        if minor_grid is not None:
            self._grid["minor_x"] = bool(minor_grid)
            self._grid["minor_y"] = bool(minor_grid)
        if minor_x is not None:
            self._grid["minor_x"] = bool(minor_x)
        if minor_y is not None:
            self._grid["minor_y"] = bool(minor_y)
        if grid_style is not None:
            self._grid["style"] = str(grid_style)
        if grid_color is not None:
            self._grid["color"] = str(grid_color)
        if grid_over_heatmap is not None:
            self._grid["over_heatmap"] = bool(grid_over_heatmap)

    def _infer_x_bounds(self) -> tuple[float, float] | None:
        if "range" in self._x_axis:
            r = self._x_axis["range"]
            return (float(r[0]), float(r[1]))
        if self._default_edges is not None and len(self._default_edges) >= 2:
            return (self._default_edges[0], self._default_edges[-1])
        xs: list[float] = []
        for layer in self._layers:
            if "edges" in layer and layer["edges"]:
                xs.extend([float(layer["edges"][0]), float(layer["edges"][-1])])
            elif "x_edges" in layer and layer["x_edges"]:
                xs.extend([float(layer["x_edges"][0]), float(layer["x_edges"][-1])])
            elif "x" in layer and layer["x"]:
                xs.extend(float(v) for v in layer["x"] if math.isfinite(float(v)))
            elif "segments" in layer and layer["segments"]:
                for seg in layer["segments"]:
                    xs.extend(float(pt[0]) for pt in seg)
        if xs:
            return (min(xs), max(xs))
        return None

    # ---- Title / Axis / Grid / Colorbar / Header / Legend setters ----

    def set_title(self, title: str | None) -> Panel:
        """Set or clear the centered per-panel title."""
        self._title = str(title) if title is not None else None
        self._invalidate()
        return self

    def set_x_axis(
        self,
        *,
        title: str | None = None,
        range: Sequence[float] | None = None,
        log: bool | None = None,
        categories: Sequence[str] | None = None,
        label_angle: float | None = None,
        label_size: float | None = None,
        tick_dir: str | None = None,
        show_labels: bool | None = None,
    ) -> Panel:
        """Update primary x-axis properties."""
        updates = _clean_dict(
            {
                "title": title,
                "range": _to_pair(range, name="x_range") if range is not None else None,
                "log": bool(log) if log is not None else None,
                "categories": [str(c) for c in categories] if categories is not None else None,
                "label_angle": float(label_angle) if label_angle is not None else None,
                "label_size": float(label_size) if label_size is not None else None,
                "tick_dir": tick_dir,
                "show_labels": bool(show_labels) if show_labels is not None else None,
            }
        )
        self._x_axis.update(updates)
        if categories is not None:
            self._default_edges = [float(i) for i in range(len(categories) + 1)]
            if "range" not in self._x_axis:
                self._x_axis["range"] = [0.0, float(len(categories))]
        self._invalidate()
        return self

    def set_y_axis(
        self,
        *,
        title: str | None = None,
        range: Sequence[float] | None = None,
        log: bool | None = None,
        categories: Sequence[str] | None = None,
        tick_dir: str | None = None,
        color: str | None = None,
    ) -> Panel:
        """Update primary y-axis properties."""
        updates = _clean_dict(
            {
                "title": title,
                "range": _to_pair(range, name="y_range") if range is not None else None,
                "log": bool(log) if log is not None else None,
                "categories": [str(c) for c in categories] if categories is not None else None,
                "tick_dir": tick_dir,
                "color": color,
            }
        )
        self._y_axis.update(updates)
        self._invalidate()
        return self

    def set_x_categories(
        self,
        labels: Sequence[str],
        *,
        angle: float = -90.0,
        size: float | None = None,
    ) -> Panel:
        """Configure a categorical x-axis with rotated tick labels."""
        cats = [str(lbl) for lbl in labels]
        self._x_axis["categories"] = cats
        self._x_axis["label_angle"] = float(angle)
        if size is not None:
            self._x_axis["label_size"] = float(size)
        self._default_edges = [float(i) for i in range(len(cats) + 1)]
        if "range" not in self._x_axis:
            self._x_axis["range"] = [0.0, float(len(cats))]
        self._invalidate()
        return self

    def add_bracket_tier(
        self,
        caption: str,
        spans: Sequence[tuple[int, int, str] | Sequence[Any]],
    ) -> Panel:
        """Add a horizontal grouping bracket tier beneath a categorical x-axis.

        Each span is ``(lo, hi, label)`` with 1-based inclusive bin indices.
        """
        norm_spans: list[list[Any]] = []
        for span in spans:
            if len(span) != 3:
                raise ValueError(f"bracket span must be (lo, hi, label), got {span!r}")
            lo, hi, lbl = int(span[0]), int(span[1]), str(span[2])
            if lo < 1 or hi < lo:
                raise ValueError(f"bracket span indices must satisfy 1 <= lo <= hi, got ({lo}, {hi})")
            norm_spans.append([lo, hi, lbl])
        brackets = self._x_axis.setdefault("brackets", [])
        brackets.append({"caption": str(caption), "spans": norm_spans})
        self._invalidate()
        return self

    def set_y2(
        self,
        title: str | None = None,
        *,
        range: Sequence[float] | None = None,
        log: bool = False,
        color: str | None = None,
        tick_dir: str | None = None,
    ) -> Panel:
        """Configure a secondary right-hand y-axis (``axis="y2"``)."""
        self._y2_axis = _clean_dict(
            {
                "title": title,
                "range": _to_pair(range, name="y2_range") if range is not None else None,
                "log": True if log else None,
                "color": color,
                "tick_dir": tick_dir,
            }
        )
        self._invalidate()
        return self

    def set_x2(
        self,
        title: str | None = None,
        *,
        range: Sequence[float] | None = None,
        log: bool = False,
        tick_dir: str | None = None,
    ) -> Panel:
        """Configure a secondary top x-axis."""
        self._x2_axis = _clean_dict(
            {
                "title": title,
                "range": _to_pair(range, name="x2_range") if range is not None else None,
                "log": True if log else None,
                "tick_dir": tick_dir,
            }
        )
        self._invalidate()
        return self

    def set_grid(
        self,
        *,
        x: bool | None = None,
        y: bool | None = None,
        minor_x: bool | None = None,
        minor_y: bool | None = None,
        minor: bool | None = None,
        style: str | None = None,
        color: str | None = None,
        over_heatmap: bool | None = None,
    ) -> Panel:
        """Configure major/minor grid lines on this panel."""
        self._apply_grid_options(
            grid_x=x,
            grid_y=y,
            minor_grid=minor,
            minor_x=minor_x,
            minor_y=minor_y,
            grid_style=style,
            grid_color=color,
            grid_over_heatmap=over_heatmap,
        )
        self._invalidate()
        return self

    def set_colorbar(
        self,
        *,
        show: bool = True,
        title: str | None = None,
        palette: str | None = None,
        z_range: Sequence[float] | None = None,
        log_z: bool = False,
        n_levels: int | None = None,
        z_levels: Sequence[float] | None = None,
        reversed: bool = False,
        custom_stops: Sequence[Sequence[Any]] | None = None,
    ) -> Panel:
        """Configure the panel's z-axis colour bar."""
        stops = None
        if custom_stops is not None:
            stops = [[_to_float(stop[0]), str(stop[1])] for stop in custom_stops]
        self._colorbar = _clean_dict(
            {
                "show": bool(show),
                "title": title,
                "palette": palette,
                "z_range": _to_pair(z_range, name="z_range") if z_range is not None else None,
                "log_z": True if log_z else None,
                "n_levels": int(n_levels) if n_levels is not None else None,
                "z_levels": _to_float_list(z_levels, name="z_levels") if z_levels is not None else None,
                "reversed": True if reversed else None,
                "custom_stops": stops,
            }
        )
        self._invalidate()
        return self

    def set_header(
        self,
        *,
        show: bool = True,
        cms_label: str | None = None,
        lumi_label: str | None = None,
        lumi: str | None = None,
        extra_lines: Sequence[str] | str | None = None,
        label_loc: str | None = None,
    ) -> Panel:
        """Override per-panel collaboration / luminosity header settings."""
        eff_lumi = lumi_label if lumi_label is not None else lumi
        lines: list[str] | None = None
        if extra_lines is not None:
            lines = [extra_lines] if isinstance(extra_lines, str) else [str(s) for s in extra_lines]
        self._header = _clean_dict(
            {
                "show": bool(show),
                "cms_label": cms_label,
                "lumi_label": eff_lumi,
                "extra_lines": lines,
                "label_loc": label_loc,
            }
        )
        self._invalidate()
        return self

    def legend(
        self,
        *,
        pos: str = "auto",
        anchor: Sequence[float] | None = None,
        ncol: int = 1,
        ncols: int | None = None,
        title: str | None = None,
        frame: bool | None = None,
        bg: str | None = None,
        alpha: float | None = None,
        size: float | None = None,
        entries: Sequence[Mapping[str, Any]] | None = None,
    ) -> Panel:
        """Configure the panel's unified legend."""
        eff_ncol = int(ncols if ncols is not None else ncol)
        self._legend = _clean_dict(
            {
                "pos": str(pos),
                "anchor": _to_pair(anchor, name="anchor") if anchor is not None else None,
                "ncol": eff_ncol,
                "title": title,
                "frame": bool(frame) if frame is not None else None,
                "bg": bg,
                "alpha": float(alpha) if alpha is not None else None,
                "size": float(size) if size is not None else None,
                "entries": [_normalize(dict(e)) for e in entries] if entries is not None else None,
            }
        )
        self._legend_explicit = True
        self._invalidate()
        return self

    # ---- Layer builders (all 15 Scene IR layer kinds) ----

    def add_stack(
        self,
        series: Mapping[str, Any] | Sequence[Any],
        edges: Sequence[float] | None = None,
        *,
        colors: Sequence[str] | Mapping[str, str] | None = None,
        alpha: float | None = None,
        line_color: str | None = None,
        line_width: float | None = None,
        hatch: str | None = None,
        zorder: float = 2.0,
    ) -> StackHandle:
        """Add a stacked background histogram layer and return a :class:`StackHandle`.

        *series* may be:
        - ``dict[label, values]``
        - ``[(label, values), ...]`` or ``[(label, values, color), ...]``
        - ``[{"label": ..., "values": ..., "color": ..., ...}, ...]``
        """
        items: list[dict[str, Any]] = []
        n_bins: int | None = None

        if isinstance(series, Mapping):
            raw_entries: list[Any] = [(str(k), v) for k, v in series.items()]
        else:
            raw_entries = list(series)

        if not raw_entries:
            raise ValueError("add_stack requires at least one series")

        for idx, entry in enumerate(raw_entries):
            if isinstance(entry, Mapping):
                lbl = str(entry.get("label", f"Process {idx + 1}"))
                vals = _to_float_list(entry["values"], name=f"series[{idx}].values")
                col = entry.get("color")
                item_alpha = entry.get("alpha", alpha)
                item_lc = entry.get("line_color", line_color)
                item_lw = entry.get("line_width", line_width)
                item_hatch = entry.get("hatch", hatch)
            elif isinstance(entry, (list, tuple)) and len(entry) in (2, 3):
                lbl = str(entry[0])
                vals = _to_float_list(entry[1], name=f"series[{idx}][1]")
                col = entry[2] if len(entry) == 3 else None
                item_alpha = alpha
                item_lc = line_color
                item_lw = line_width
                item_hatch = hatch
            else:
                raise TypeError(
                    "add_stack series entries must be (label, values[, color]) tuples or dicts"
                )

            if n_bins is None:
                n_bins = len(vals)
            elif len(vals) != n_bins:
                raise ValueError(
                    f"stack series {lbl!r} has {len(vals)} bins, expected {n_bins}"
                )

            if col is None:
                if isinstance(colors, Mapping) and lbl in colors:
                    col = colors[lbl]
                elif isinstance(colors, Sequence) and not isinstance(colors, str) and idx < len(colors):
                    col = colors[idx]
                else:
                    col = self._next_color()

            items.append(
                _clean_dict(
                    {
                        "label": lbl,
                        "values": vals,
                        "color": str(col),
                        "alpha": float(item_alpha) if item_alpha is not None else None,
                        "line_color": str(item_lc) if item_lc is not None else None,
                        "line_width": float(item_lw) if item_lw is not None else None,
                        "hatch": str(item_hatch) if item_hatch is not None else None,
                    }
                )
            )

        assert n_bins is not None
        resolved_edges = self._resolve_edges(edges, n_bins)
        layer: dict[str, Any] = {
            "kind": "hist_stack",
            "edges": resolved_edges,
            "series": items,
            "zorder": float(zorder),
        }
        self._layers.append(layer)
        self._invalidate()
        return StackHandle(self, layer, n_bins)

    def add_hist(
        self,
        values: Any,
        edges: Sequence[float] | None = None,
        *,
        label: str | None = None,
        errors: Any = None,
        errors_lo: Any = None,
        errors_hi: Any = None,
        draw: str = "step",
        color: str | None = None,
        alpha: float | None = None,
        style: str | None = None,
        width: float | None = None,
        hatch: str | None = None,
        error_style: str | None = None,
        error_color: str | None = None,
        error_hatch: str | None = None,
        axis: str = "y1",
        zorder: float = 4.0,
    ) -> Panel:
        """Add an unstacked 1D histogram layer (step, stepfilled, bar, or error-band-only ``none``)."""
        vals = _to_float_list(values, name="values")
        resolved_edges = self._resolve_edges(edges, len(vals))
        col = color if color is not None else self._next_color()

        e_sym = _to_float_list(errors, name="errors") if errors is not None else None
        e_lo = _to_float_list(errors_lo, name="errors_lo") if errors_lo is not None else None
        e_hi = _to_float_list(errors_hi, name="errors_hi") if errors_hi is not None else None

        layer = _clean_dict(
            {
                "kind": "hist",
                "edges": resolved_edges,
                "values": vals,
                "errors": e_sym,
                "errors_lo": e_lo,
                "errors_hi": e_hi,
                "label": label,
                "draw": draw,
                "color": str(col),
                "alpha": float(alpha) if alpha is not None else None,
                "style": style,
                "width": float(width) if width is not None else None,
                "hatch": hatch,
                "error_style": error_style,
                "error_color": error_color,
                "error_hatch": error_hatch,
                "axis": axis if axis != "y1" else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_signal(
        self,
        label: str,
        values: Any,
        edges: Sequence[float] | None = None,
        *,
        color: str | None = None,
        style: str = "dashed",
        width: float = 2.2,
        alpha: float | None = None,
        draw: str = "step",
        hatch: str | None = None,
        axis: str = "y1",
        zorder: float = 6.0,
    ) -> Panel:
        """Add an unstacked signal hypothesis overlay (dashed step histogram by default)."""
        return self.add_hist(
            values,
            edges=edges,
            label=label,
            draw=draw,
            color=color,
            alpha=alpha,
            style=style,
            width=width,
            hatch=hatch,
            axis=axis,
            zorder=zorder,
        )

    def add_data(
        self,
        values: Any,
        edges: Sequence[float] | None = None,
        *,
        x: Sequence[float] | None = None,
        errors: Any = None,
        errors_lo: Any = None,
        errors_hi: Any = None,
        x_err: bool | Sequence[float] | None = None,
        syst_lo: Any = None,
        syst_hi: Any = None,
        error_mode: str | None = None,
        label: str = "Data",
        color: str = "#000000",
        marker: str | int = "circle",
        marker_size: float | None = None,
        marker_edge: str | None = None,
        clip_markers: bool | None = None,
        draw_zero_bars: bool = True,
        offscale_arrows: bool = False,
        axis: str = "y1",
        zorder: float = 8.0,
    ) -> Panel:
        """Add observed data points with Garwood Poisson or explicit asymmetric error bars."""
        vals = _to_float_list(values, name="values")
        n = len(vals)

        resolved_edges: list[float] | None = None
        resolved_x: list[float] | None = None
        if x is not None:
            resolved_x = _to_float_list(x, name="x")
            if len(resolved_x) != n:
                raise ValueError(f"data x length ({len(resolved_x)}) != values length ({n})")
        else:
            resolved_edges = self._resolve_edges(edges, n)

        has_explicit = any(v is not None for v in (errors, errors_lo, errors_hi))
        eff_mode = error_mode if error_mode is not None else ("explicit" if has_explicit else "garwood")

        if isinstance(x_err, bool):
            norm_x_err: bool | list[float] | None = x_err
        elif x_err is not None:
            norm_x_err = _to_float_list(x_err, name="x_err")
        else:
            norm_x_err = None

        layer = _clean_dict(
            {
                "kind": "data",
                "edges": resolved_edges,
                "x": resolved_x,
                "values": vals,
                "errors": _to_float_list(errors, name="errors") if errors is not None else None,
                "errors_lo": _to_float_list(errors_lo, name="errors_lo") if errors_lo is not None else None,
                "errors_hi": _to_float_list(errors_hi, name="errors_hi") if errors_hi is not None else None,
                "x_err": norm_x_err,
                "syst_lo": _to_float_list(syst_lo, name="syst_lo") if syst_lo is not None else None,
                "syst_hi": _to_float_list(syst_hi, name="syst_hi") if syst_hi is not None else None,
                "error_mode": eff_mode,
                "label": label,
                "color": str(color),
                "marker": marker,
                "marker_size": float(marker_size) if marker_size is not None else None,
                "marker_edge": marker_edge,
                "clip_markers": bool(clip_markers) if clip_markers is not None else None,
                "draw_zero_bars": bool(draw_zero_bars),
                "offscale_arrows": bool(offscale_arrows),
                "axis": axis if axis != "y1" else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_curve(
        self,
        x: Sequence[float] | None = None,
        y: Sequence[float] | None = None,
        *,
        segments: Any = None,
        label: str | None = None,
        color: str | None = None,
        width: float = 2.2,
        style: str = "solid",
        alpha: float | None = None,
        round: bool = True,
        glow: bool = False,
        glow_alpha: float | None = None,
        glow_width: float | None = None,
        marker: str | int | None = None,
        marker_size: float | None = None,
        marker_edge: str | None = None,
        clip_markers: bool | None = None,
        legend_band_lines: bool | Mapping[str, Any] | None = None,
        legend_fill: bool | str | Mapping[str, Any] | None = None,
        axis: str = "y1",
        zorder: float = 10.0,
    ) -> Panel:
        """Add a 1D/2D polyline curve (single ``(x, y)`` or multi-segment ``segments``)."""
        col = color if color is not None else self._next_color()
        norm_x: list[float] | None = None
        norm_y: list[float] | None = None
        norm_segments: list[list[list[float]]] | None = None

        if segments is not None:
            norm_segments = _normalize_contour_segments(segments)
        elif x is not None and y is not None:
            xs = _to_float_list(x, name="x")
            ys = _to_float_list(y, name="y")
            if len(xs) != len(ys):
                raise ValueError(f"curve x ({len(xs)}) and y ({len(ys)}) must have equal length")
            if any(not (math.isfinite(a) and math.isfinite(b)) for a, b in zip(xs, ys)):
                norm_segments = _split_finite_polyline(xs, ys)
            else:
                norm_x, norm_y = xs, ys
        else:
            raise ValueError("add_curve requires either (x, y) or segments=")

        eff_glow_alpha = glow_alpha
        eff_glow_width = glow_width
        if glow and eff_glow_alpha is None:
            eff_glow_alpha = 0.18
        if (glow or eff_glow_alpha is not None) and eff_glow_width is None:
            eff_glow_width = max(width * 2.8, width + 3.0)

        layer = _clean_dict(
            {
                "kind": "curve",
                "x": norm_x,
                "y": norm_y,
                "segments": norm_segments,
                "label": label,
                "color": str(col),
                "width": float(width),
                "style": str(style),
                "alpha": float(alpha) if alpha is not None else None,
                "round": bool(round),
                "glow_alpha": float(eff_glow_alpha) if eff_glow_alpha is not None else None,
                "glow_width": float(eff_glow_width) if eff_glow_width is not None else None,
                "marker": marker,
                "marker_size": float(marker_size) if marker_size is not None else None,
                "marker_edge": marker_edge,
                "clip_markers": bool(clip_markers) if clip_markers is not None else None,
                "legend_band_lines": _normalize(legend_band_lines) if legend_band_lines is not None else None,
                "legend_fill": _normalize(legend_fill) if legend_fill is not None else None,
                "axis": axis if axis != "y1" else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_contour_pair(
        self,
        label: str,
        *,
        obs: Any = None,
        exp: Any = None,
        color: str | None = None,
        width: float = 2.2,
        obs_style: str = "solid",
        exp_style: str = "dashed",
        alpha: float | None = None,
        glow: bool = False,
        glow_alpha: float | None = None,
        glow_width: float | None = None,
        round: bool = True,
        legend_band_lines: bool | Mapping[str, Any] | None = None,
        legend_fill: bool | str | Mapping[str, Any] | None = None,
        axis: str = "y1",
        zorder: float = 10.0,
    ) -> Panel:
        """Add an observed (solid) + expected (dashed) 95% CL contour pair with deduplicated legend."""
        if obs is None and exp is None:
            raise ValueError("add_contour_pair requires at least one of obs= or exp=")
        col = color if color is not None else self._next_color()

        obs_segs = _normalize_contour_segments(obs) if obs is not None else []
        exp_segs = _normalize_contour_segments(exp) if exp is not None else []

        if exp_segs:
            self.add_curve(
                segments=exp_segs,
                label=None if obs_segs else label,
                color=col,
                width=max(1.2, width * 0.85) if obs_segs else width,
                style=exp_style,
                alpha=alpha if alpha is not None else (0.85 if obs_segs else None),
                round=round,
                glow=False if obs_segs else glow,
                glow_alpha=None if obs_segs else glow_alpha,
                glow_width=None if obs_segs else glow_width,
                legend_band_lines=None if obs_segs else legend_band_lines,
                legend_fill=None if obs_segs else legend_fill,
                axis=axis,
                zorder=zorder - 0.1 if obs_segs else zorder,
            )
        if obs_segs:
            self.add_curve(
                segments=obs_segs,
                label=label,
                color=col,
                width=width,
                style=obs_style,
                alpha=alpha,
                round=round,
                glow=glow,
                glow_alpha=glow_alpha,
                glow_width=glow_width,
                legend_band_lines=legend_band_lines,
                legend_fill=legend_fill,
                axis=axis,
                zorder=zorder,
            )
        return self

    def add_band(
        self,
        x: Sequence[float] | None = None,
        y_lo: Sequence[float] | None = None,
        y_hi: Sequence[float] | None = None,
        *,
        y: Sequence[float] | None = None,
        x_lo: Sequence[float] | None = None,
        x_hi: Sequence[float] | None = None,
        polygons: Sequence[Sequence[Sequence[float]]] | None = None,
        polygon: Sequence[Sequence[float]] | None = None,
        even_odd: bool = True,
        label: str | None = None,
        color: str | None = None,
        alpha: float = 0.35,
        hatch: str | None = None,
        hatch_color: str | None = None,
        hatch_width: float | None = None,
        edge_color: str | None = None,
        edge_style: str | None = None,
        edge_width: float | None = None,
        center_x: Sequence[float] | None = None,
        center_y: Sequence[float] | None = None,
        center_style: str | None = None,
        center_color: str | None = None,
        center_width: float | None = None,
        legend_band_lines: bool | Mapping[str, Any] | None = None,
        axis: str = "y1",
        zorder: float = 3.0,
    ) -> Panel:
        """Add a vertical ``(x, y_lo, y_hi)``, horizontal ``(y, x_lo, x_hi)``, or polygonal shaded/hatched band."""
        col = color if color is not None else self._next_color()
        norm_polys: list[list[list[float]]] | None = None
        if polygons is not None:
            norm_polys = [
                [[_to_float(pt[0]), _to_float(pt[1])] for pt in poly] for poly in _normalize(polygons)
            ]
        elif polygon is not None:
            norm_polys = [[[_to_float(pt[0]), _to_float(pt[1])] for pt in _normalize(polygon)]]

        layer = _clean_dict(
            {
                "kind": "band",
                "x": _to_float_list(x, name="x") if x is not None else None,
                "y_lo": _to_float_list(y_lo, name="y_lo") if y_lo is not None else None,
                "y_hi": _to_float_list(y_hi, name="y_hi") if y_hi is not None else None,
                "y": _to_float_list(y, name="y") if y is not None else None,
                "x_lo": _to_float_list(x_lo, name="x_lo") if x_lo is not None else None,
                "x_hi": _to_float_list(x_hi, name="x_hi") if x_hi is not None else None,
                "polygons": norm_polys,
                "even_odd": bool(even_odd) if norm_polys is not None else None,
                "label": label,
                "color": str(col),
                "alpha": float(alpha),
                "hatch": hatch,
                "hatch_color": hatch_color,
                "hatch_width": float(hatch_width) if hatch_width is not None else None,
                "edge_color": edge_color,
                "edge_style": edge_style,
                "edge_width": float(edge_width) if edge_width is not None else None,
                "center_x": _to_float_list(center_x, name="center_x") if center_x is not None else None,
                "center_y": _to_float_list(center_y, name="center_y") if center_y is not None else None,
                "center_style": center_style,
                "center_color": center_color,
                "center_width": float(center_width) if center_width is not None else None,
                "legend_band_lines": _normalize(legend_band_lines) if legend_band_lines is not None else None,
                "axis": axis if axis != "y1" else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_heatmap(
        self,
        values: Sequence[Sequence[float | None]] | None = None,
        *,
        x_edges: Sequence[float] | None = None,
        y_edges: Sequence[float] | None = None,
        scatter: Sequence[Sequence[float]] | None = None,
        nx: int | None = None,
        ny: int | None = None,
        delaunay_log_z: bool = False,
        mask_zeros: bool = False,
        clip_polygon: Sequence[Sequence[float]] | None = None,
        rasterize: str | bool = "auto",
        annotate: bool = False,
        fmt: str = ".2g",
        text_size: float | None = None,
        colorbar: bool | None = None,
        palette: str | None = None,
        z_title: str | None = None,
        z_range: Sequence[float] | None = None,
        log_z: bool | None = None,
        n_levels: int | None = None,
        z_levels: Sequence[float] | None = None,
        reversed: bool | None = None,
        custom_stops: Sequence[Sequence[Any]] | None = None,
        zorder: float = 1.0,
    ) -> Panel:
        """Add a 2D gridded or Delaunay-scattered heatmap layer (and optionally configure colorbar)."""
        if values is None and scatter is None:
            raise ValueError("add_heatmap requires either values= (2D grid) or scatter= ([[x,y,z], ...])")

        norm_values: list[list[float | None]] | None = None
        if values is not None:
            raw_rows = _normalize(values)
            norm_values = []
            for row in raw_rows:
                clean_row: list[float | None] = []
                for cell in row:
                    if cell is None:
                        clean_row.append(None)
                    else:
                        f = float(cell)
                        clean_row.append(f if math.isfinite(f) else None)
                norm_values.append(clean_row)

        norm_scatter: list[list[float]] | None = None
        if scatter is not None:
            norm_scatter = [
                [_to_float(p[0]), _to_float(p[1]), _to_float(p[2])] for p in _normalize(scatter)
            ]

        norm_clip: list[list[float]] | None = None
        if clip_polygon is not None:
            norm_clip = [[_to_float(pt[0]), _to_float(pt[1])] for pt in _normalize(clip_polygon)]

        if isinstance(rasterize, bool):
            rast_val: str = "true" if rasterize else "false"
        else:
            rast_val = str(rasterize)

        layer = _clean_dict(
            {
                "kind": "heatmap",
                "x_edges": _to_float_list(x_edges, name="x_edges") if x_edges is not None else None,
                "y_edges": _to_float_list(y_edges, name="y_edges") if y_edges is not None else None,
                "values": norm_values,
                "scatter": norm_scatter,
                "nx": int(nx) if nx is not None else None,
                "ny": int(ny) if ny is not None else None,
                "delaunay_log_z": True if delaunay_log_z else None,
                "mask_zeros": True if mask_zeros else None,
                "clip_polygon": norm_clip,
                "rasterize": rast_val,
                "annotate": True if annotate else None,
                "fmt": fmt if annotate else None,
                "text_size": float(text_size) if text_size is not None else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)

        # Convenience colorbar configuration if any colorbar kwarg was supplied
        if any(
            opt is not None
            for opt in (colorbar, palette, z_title, z_range, log_z, n_levels, z_levels, reversed, custom_stops)
        ):
            self.set_colorbar(
                show=True if colorbar is None else bool(colorbar),
                title=z_title,
                palette=palette,
                z_range=z_range,
                log_z=bool(log_z) if log_z is not None else False,
                n_levels=n_levels,
                z_levels=z_levels,
                reversed=bool(reversed) if reversed is not None else False,
                custom_stops=custom_stops,
            )
        self._invalidate()
        return self

    def add_contours(
        self,
        levels: Sequence[float],
        *,
        x_centers: Sequence[float] | None = None,
        y_centers: Sequence[float] | None = None,
        values: Sequence[Sequence[float | None]] | None = None,
        from_heatmap: bool | None = None,
        smooth: bool = True,
        labels: bool = False,
        label_fmt: str | None = None,
        color: str = "#111111",
        width: float = 2.0,
        style: str = "solid",
        legend_label: str | None = None,
        label: str | None = None,
        zorder: float = 8.0,
    ) -> Panel:
        """Add marching-squares iso-contours (from explicit 2D grid or panel's heatmap)."""
        eff_from_hm = (values is None) if from_heatmap is None else bool(from_heatmap)
        eff_legend_label = legend_label if legend_label is not None else label

        norm_values: list[list[float | None]] | None = None
        if values is not None:
            norm_values = [
                [None if c is None or not math.isfinite(float(c)) else float(c) for c in row]
                for row in _normalize(values)
            ]

        layer = _clean_dict(
            {
                "kind": "contours",
                "x_centers": _to_float_list(x_centers, name="x_centers") if x_centers is not None else None,
                "y_centers": _to_float_list(y_centers, name="y_centers") if y_centers is not None else None,
                "values": norm_values,
                "from_heatmap": eff_from_hm,
                "levels": _to_float_list(levels, name="levels"),
                "smooth": bool(smooth),
                "labels": bool(labels),
                "label_fmt": label_fmt,
                "color": str(color),
                "width": float(width),
                "style": str(style),
                "legend_label": eff_legend_label,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_bars(
        self,
        values: Any,
        *,
        x: Sequence[float] | None = None,
        edges: Sequence[float] | None = None,
        baseline: float = 0.0,
        width_frac: float = 0.8,
        label: str | None = None,
        color: str | None = None,
        pos_color: str | None = None,
        neg_color: str | None = None,
        alpha: float | None = None,
        hatch: str | None = None,
        edge_color: str | None = None,
        horizontal: bool = False,
        axis: str = "y1",
        zorder: float = 3.0,
    ) -> Panel:
        """Add vertical or horizontal bars (e.g. signed significance bars, categorical yields, impacts)."""
        vals = _to_float_list(values, name="values")
        resolved_edges: list[float] | None = None
        resolved_x: list[float] | None = None
        if x is not None:
            resolved_x = _to_float_list(x, name="x")
        elif edges is not None:
            resolved_edges = _to_float_list(edges, name="edges")
        elif not horizontal and self._default_edges is not None and len(self._default_edges) == len(vals) + 1:
            resolved_edges = list(self._default_edges)
        elif not horizontal:
            resolved_edges = [float(i) for i in range(len(vals) + 1)]

        eff_color = color
        if eff_color is None and pos_color is None and neg_color is None:
            eff_color = self._next_color()

        layer = _clean_dict(
            {
                "kind": "bars",
                "x": resolved_x,
                "edges": resolved_edges,
                "values": vals,
                "baseline": float(baseline),
                "width_frac": float(width_frac),
                "label": label,
                "color": str(eff_color) if eff_color is not None else None,
                "pos_color": str(pos_color) if pos_color is not None else None,
                "neg_color": str(neg_color) if neg_color is not None else None,
                "alpha": float(alpha) if alpha is not None else None,
                "hatch": hatch,
                "edge_color": edge_color,
                "horizontal": True if horizontal else None,
                "axis": axis if axis != "y1" else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_error_rows(
        self,
        values: Any,
        *,
        y_positions: Sequence[float] | None = None,
        stat_lo: Sequence[float] | None = None,
        stat_hi: Sequence[float] | None = None,
        tot_lo: Sequence[float] | None = None,
        tot_hi: Sequence[float] | None = None,
        label: str | None = None,
        color: str = "#000000",
        marker: str | int = "circle",
        marker_size: float | None = None,
        zorder: float = 6.0,
    ) -> Panel:
        """Add horizontal measurement/pull rows with inner stat and outer total error bars."""
        vals = _to_float_list(values, name="values")
        y_pos = (
            _to_float_list(y_positions, name="y_positions")
            if y_positions is not None
            else [float(i) for i in range(len(vals))]
        )
        layer = _clean_dict(
            {
                "kind": "error_rows",
                "y_positions": y_pos,
                "values": vals,
                "stat_lo": _to_float_list(stat_lo, name="stat_lo") if stat_lo is not None else None,
                "stat_hi": _to_float_list(stat_hi, name="stat_hi") if stat_hi is not None else None,
                "tot_lo": _to_float_list(tot_lo, name="tot_lo") if tot_lo is not None else None,
                "tot_hi": _to_float_list(tot_hi, name="tot_hi") if tot_hi is not None else None,
                "label": label,
                "color": str(color),
                "marker": marker,
                "marker_size": float(marker_size) if marker_size is not None else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_vspan(
        self,
        x0: float,
        x1: float,
        *,
        color: str = "#D5D8DC",
        alpha: float = 0.55,
        hatch: str | None = None,
        edge_color: str | None = None,
        edge_style: str | None = None,
        label: str | None = None,
        text: str | None = None,
        angle: float | None = None,
        text_angle: float | None = None,
        text_size: float | None = None,
        text_color: str | None = None,
        zorder: float = 1.0,
    ) -> Panel:
        """Add a vertical shaded/hatched band (e.g. LEP2 exclusion strip)."""
        eff_angle = text_angle if text_angle is not None else angle
        layer = _clean_dict(
            {
                "kind": "vspan",
                "x0": _to_float(x0),
                "x1": _to_float(x1),
                "color": str(color),
                "alpha": float(alpha),
                "hatch": hatch,
                "edge_color": edge_color,
                "edge_style": edge_style,
                "label": label,
                "text": text,
                "text_angle": float(eff_angle) if eff_angle is not None else None,
                "text_size": float(text_size) if text_size is not None else None,
                "text_color": text_color,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_hspan(
        self,
        y0: float,
        y1: float,
        *,
        color: str = "#D5D8DC",
        alpha: float = 0.55,
        hatch: str | None = None,
        edge_color: str | None = None,
        edge_style: str | None = None,
        label: str | None = None,
        zorder: float = 1.0,
    ) -> Panel:
        """Add a horizontal shaded/hatched band."""
        layer = _clean_dict(
            {
                "kind": "hspan",
                "y0": _to_float(y0),
                "y1": _to_float(y1),
                "color": str(color),
                "alpha": float(alpha),
                "hatch": hatch,
                "edge_color": edge_color,
                "edge_style": edge_style,
                "label": label,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_vline(
        self,
        x: float,
        *,
        color: str = "#555555",
        style: str = "dashed",
        width: float = 1.4,
        label: str | None = None,
        label_y: float | None = None,
        label_angle: float | None = None,
        zorder: float = 4.0,
    ) -> Panel:
        """Add a vertical reference line."""
        layer = _clean_dict(
            {
                "kind": "vline",
                "x": _to_float(x),
                "color": str(color),
                "style": str(style),
                "width": float(width),
                "label": label,
                "label_y": float(label_y) if label_y is not None else None,
                "label_angle": float(label_angle) if label_angle is not None else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_hline(
        self,
        y: float,
        *,
        color: str = "#555555",
        style: str = "dashed",
        width: float = 1.4,
        label: str | None = None,
        label_x: float | None = None,
        zorder: float = 4.0,
    ) -> Panel:
        """Add a horizontal reference line."""
        layer = _clean_dict(
            {
                "kind": "hline",
                "y": _to_float(y),
                "color": str(color),
                "style": str(style),
                "width": float(width),
                "label": label,
                "label_x": float(label_x) if label_x is not None else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_forbidden_wedge(
        self,
        slope: float = 1.0,
        intercept: float = 0.0,
        *,
        side: str = "above",
        hatch: str | None = "/",
        color: str = "#EAECEE",
        alpha: float = 0.75,
        hatch_color: str = "#B5BCC4",
        hatch_width: float = 0.9,
        edge_color: str = "#666666",
        edge_style: str = "dashed",
        edge_width: float = 1.4,
        label: str | None = None,
        text: str | None = None,
        legend_label: str | None = None,
        text_color: str = "#555555",
        text_size: float | None = None,
        text_bg: str | None = "#FFFFFF",
        text_bg_alpha: float = 0.82,
        x_range: Sequence[float] | None = None,
        y_range: Sequence[float] | None = None,
        zorder: float = 2.0,
    ) -> Panel:
        """Add a hatched kinematically forbidden half-plane wedge ``y >= slope*x + intercept`` (or ``<=``).

        When *label* or *text* is supplied, places a slope-aligned diagonal annotation cleanly along
        the kinematic boundary with a translucent background pill for readability.
        """
        xr = _to_pair(x_range, name="x_range") if x_range is not None else self._x_axis.get("range")
        yr = _to_pair(y_range, name="y_range") if y_range is not None else self._y_axis.get("range")
        if xr is None:
            xr = [0.0, 1000.0]
        if yr is None:
            yr = [0.0, 1000.0]

        log_x = bool(self._x_axis.get("log", False))
        log_y = bool(self._y_axis.get("log", False))
        poly, midpoint = _clip_rect_halfplane(
            float(xr[0]),
            float(xr[1]),
            float(yr[0]),
            float(yr[1]),
            float(slope),
            float(intercept),
            side,
            log_x=log_x,
            log_y=log_y,
        )
        if poly:
            self.add_band(
                polygons=[poly],
                label=legend_label,
                color=color,
                alpha=alpha,
                hatch=hatch,
                hatch_color=hatch_color,
                hatch_width=hatch_width,
                edge_color=edge_color,
                edge_style=edge_style,
                edge_width=edge_width,
                zorder=zorder,
            )
            diag_text = text if text is not None else label
            if diag_text and midpoint is not None:
                self.add_annotation(
                    diag_text,
                    midpoint[0],
                    midpoint[1],
                    coords="data",
                    slope=float(slope),
                    color=text_color,
                    size=text_size,
                    align="bottom-center" if side.strip().lower() != "below" else "top-center",
                    clip=True,
                    bg=text_bg,
                    bg_alpha=text_bg_alpha if text_bg is not None else None,
                    zorder=zorder + 0.5,
                )
        return self

    def add_cut_arrow(
        self,
        x: float,
        *,
        direction: str = "right",
        y_frac: float = 0.72,
        length_frac: float = 0.075,
        color: str = "#E91E63",
        width: float = 2.2,
        line_style: str = "dashed",
        line_width: float = 1.6,
        label: str | None = None,
        text_size: float | None = None,
        zorder: float = 12.0,
    ) -> Panel:
        """Add an N-1 selection cut line at *x* with a directional arrow pointing ``"right"`` or ``"left"``."""
        dir_norm = direction.strip().lower()
        if dir_norm not in ("right", "left"):
            raise ValueError(f"direction must be 'right' or 'left' (got {direction!r})")
        fx_val = _to_float(x)
        self.add_vline(fx_val, color=color, style=line_style, width=line_width, zorder=zorder)
        self._pending_cut_arrows.append(
            {
                "x": fx_val,
                "direction": dir_norm,
                "y_frac": float(y_frac),
                "length_frac": float(length_frac),
                "color": str(color),
                "width": float(width),
                "label": label,
                "text_size": float(text_size) if text_size is not None else None,
                "zorder": float(zorder) + 0.1,
            }
        )
        self._invalidate()
        return self

    def add_arrow(
        self,
        x1: float,
        y1: float,
        x2: float,
        y2: float,
        *,
        coords: str = "data",
        color: str = "#222222",
        width: float = 1.8,
        style: str = "solid",
        both_ends: bool = False,
        text: str | None = None,
        text_pos: str = "start",
        box: bool = False,
        box_bg: str | None = None,
        box_border: str | None = None,
        text_size: float | None = None,
        zorder: float = 14.0,
    ) -> Panel:
        """Add a directional arrow or benchmark callout."""
        layer = _clean_dict(
            {
                "kind": "arrow",
                "x1": _to_float(x1),
                "y1": _to_float(y1),
                "x2": _to_float(x2),
                "y2": _to_float(y2),
                "coords": str(coords),
                "color": str(color),
                "width": float(width),
                "style": str(style),
                "both_ends": True if both_ends else None,
                "text": text,
                "text_pos": str(text_pos) if text is not None else None,
                "box": True if box else None,
                "box_bg": box_bg if box else None,
                "box_border": box_border if box else None,
                "text_size": float(text_size) if text_size is not None else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    def add_annotation(
        self,
        text: str,
        x: float,
        y: float,
        *,
        coords: str = "data",
        angle: float | None = None,
        angle_data: Sequence[float] | None = None,
        slope: float | None = None,
        color: str = "#111111",
        size: float | None = None,
        align: str | int = "left",
        clip: bool = False,
        bg: str | None = None,
        bg_alpha: float | None = None,
        border: str | None = None,
        rx: float | None = None,
        zorder: float = 15.0,
    ) -> Panel:
        """Add a free-form TLatex text annotation (data, axes, or NDC coordinates)."""
        layer = _clean_dict(
            {
                "kind": "annotation",
                "text": str(text),
                "x": _to_float(x),
                "y": _to_float(y),
                "coords": str(coords),
                "angle": float(angle) if angle is not None else None,
                "angle_data": _to_pair(angle_data, name="angle_data") if angle_data is not None else None,
                "slope": float(slope) if slope is not None else None,
                "color": str(color),
                "size": float(size) if size is not None else None,
                "align": align,
                "clip": True if clip else None,
                "bg": bg,
                "bg_alpha": float(bg_alpha) if bg_alpha is not None else None,
                "border": border,
                "rx": float(rx) if rx is not None else None,
                "zorder": float(zorder),
            }
        )
        self._layers.append(layer)
        self._invalidate()
        return self

    # ---- Serialization ----

    def _resolve_cut_arrow_layers(self) -> list[dict[str, Any]]:
        if not self._pending_cut_arrows:
            return []
        bounds = self._infer_x_bounds()
        log_x = bool(self._x_axis.get("log", False))
        out: list[dict[str, Any]] = []
        for ca in self._pending_cut_arrows:
            x = ca["x"]
            sign = 1.0 if ca["direction"] == "right" else -1.0
            if bounds is not None and bounds[1] > bounds[0]:
                xmin, xmax = bounds
                if log_x and xmin > 0 and xmax > 0 and x > 0:
                    fx = (math.log(x) - math.log(xmin)) / (math.log(xmax) - math.log(xmin))
                else:
                    fx = (x - xmin) / (xmax - xmin)
                fx = max(0.0, min(1.0, fx))
                fx2 = max(0.02, min(0.98, fx + sign * ca["length_frac"]))
                arrow = _clean_dict(
                    {
                        "kind": "arrow",
                        "x1": fx,
                        "y1": ca["y_frac"],
                        "x2": fx2,
                        "y2": ca["y_frac"],
                        "coords": "axes",
                        "color": ca["color"],
                        "width": ca["width"],
                        "style": "solid",
                        "text": ca["label"],
                        "text_pos": "end" if ca["label"] is not None else None,
                        "text_size": ca["text_size"],
                        "zorder": ca["zorder"],
                    }
                )
            else:
                arrow = _clean_dict(
                    {
                        "kind": "arrow",
                        "x1": x,
                        "y1": ca["y_frac"],
                        "x2": x + sign * 0.1 * max(abs(x), 1.0),
                        "y2": ca["y_frac"],
                        "coords": "data",
                        "color": ca["color"],
                        "width": ca["width"],
                        "style": "solid",
                        "text": ca["label"],
                        "text_pos": "end" if ca["label"] is not None else None,
                        "text_size": ca["text_size"],
                        "zorder": ca["zorder"],
                    }
                )
            out.append(arrow)
        return out

    def to_dict(self) -> dict[str, Any]:
        layers = copy.deepcopy(self._layers)
        layers.extend(self._resolve_cut_arrow_layers())
        return _clean_dict(
            {
                "id": self._id,
                "title": self._title,
                "inset": copy.deepcopy(self._inset) if self._inset is not None else None,
                "x_axis": copy.deepcopy(self._x_axis) if self._x_axis else None,
                "y_axis": copy.deepcopy(self._y_axis) if self._y_axis else None,
                "y2_axis": copy.deepcopy(self._y2_axis) if self._y2_axis else None,
                "x2_axis": copy.deepcopy(self._x2_axis) if self._x2_axis else None,
                "grid": copy.deepcopy(self._grid) if self._grid else None,
                "colorbar": copy.deepcopy(self._colorbar) if self._colorbar else None,
                "header": copy.deepcopy(self._header) if self._header else None,
                "legend": copy.deepcopy(self._legend) if self._legend else None,
                "layers": layers,
            }
        )


# ---------------------------------------------------------------------------
# Figure (ABC-registered with native RenderedFigure for 100% isinstance parity)
# ---------------------------------------------------------------------------


class Figure(metaclass=abc.ABCMeta):
    """Composable publication figure compiling to the declarative ``hep-fig`` Scene IR.

    Supports single-panel plots, vertical N-pad stacks (Data/MC + Ratio + Significance/Pull),
    ``rows x cols`` multi-panel grids, zoomed insets, and right-hand sidebars.

    Implements the full rendering interface of :class:`hep_fig.RenderedFigure`:
    ``.save()``, ``.to_png()``, ``.to_pdf()``, ``.to_svg()``, ``._repr_png_()``,
    ``.num_pages``, ``.kind``, ``len(fig)``, plus ``.to_dict()``, ``.to_json()``, and ``.render()``.
    """

    def __init__(
        self,
        *,
        experiment: str | None = None,
        status: str | None = None,
        lumi: str | None = None,
        lumi_label: str | None = None,
        cms_label: str | None = None,
        exp_label: str | None = None,
        header_left: str | None = None,
        header_right: str | None = None,
        extra_lines: Sequence[str] | str | None = None,
        label_loc: str | None = None,
        suptitle: str | None = None,
        footnote: str | None = None,
        width: float | None = None,
        height: float | None = None,
    ) -> None:
        if experiment is None:
            eff_exp = "none" if header_left is not None else "cms"
        else:
            eff_exp = str(experiment)

        eff_lumi = lumi_label if lumi_label is not None else lumi
        eff_cms = cms_label if cms_label is not None else exp_label
        lines: list[str] | None = None
        if extra_lines is not None:
            lines = [extra_lines] if isinstance(extra_lines, str) else [str(s) for s in extra_lines]

        self._meta: dict[str, Any] = _clean_dict(
            {
                "width": float(width) if width is not None else None,
                "height": float(height) if height is not None else None,
                "experiment": eff_exp,
                "status": status,
                "cms_label": eff_cms,
                "lumi_label": eff_lumi,
                "header_left": header_left,
                "header_right": header_right,
                "extra_lines": lines,
                "label_loc": label_loc,
                "suptitle": suptitle,
                "footnote": footnote,
            }
        )
        self._layout: dict[str, Any] = {"kind": "single"}
        self._panel_heights: list[float] = []
        self._panels: list[Panel] = []
        self._sidebar: Sidebar | None = None
        self._raw_spec_override: dict[str, Any] | None = None
        self._rendered: Any = None

    @classmethod
    def from_dict(cls, spec: Mapping[str, Any]) -> Figure:
        """Create a :class:`Figure` wrapping an existing ``FigureSpec`` dictionary."""
        fig = cls(experiment=str(spec.get("experiment", "cms")))
        fig._raw_spec_override = _normalize(dict(spec))
        return fig

    @classmethod
    def from_json(cls, source: PathLike | str) -> Figure:
        """Load a :class:`Figure` from a JSON file path or raw JSON string."""
        if isinstance(source, os.PathLike) or (
            isinstance(source, str) and not source.lstrip().startswith("{")
        ):
            data = json.loads(Path(source).read_text(encoding="utf-8"))
        else:
            data = json.loads(source)
        if not isinstance(data, dict):
            raise ValueError("Figure JSON spec must be a JSON object")
        return cls.from_dict(data)

    def _invalidate(self) -> None:
        self._rendered = None

    def _resolve_panel_index(self, panel: int | Panel) -> int:
        if isinstance(panel, Panel):
            return self._panels.index(panel)
        idx = int(panel)
        if idx < 0:
            idx += len(self._panels)
        if not (0 <= idx < len(self._panels)):
            raise IndexError(f"panel index {panel} out of range (have {len(self._panels)} panel(s))")
        return idx

    @property
    def main(self) -> Panel:
        """Primary panel (panel 0); creates a default panel lazily if none exist yet."""
        if not self._panels:
            return self.panel()
        return self._panels[0]

    @property
    def panels(self) -> list[Panel]:
        """List of all panels in this figure."""
        return list(self._panels)

    @property
    def sidebar(self) -> Sidebar:
        """Active right-hand :class:`Sidebar` (lazily created if not yet configured)."""
        if self._sidebar is None:
            self._sidebar = Sidebar(self, side="right", width_frac=0.36)
            self._invalidate()
        return self._sidebar

    def sidebar_right(self, width_frac: float = 0.36) -> Sidebar:
        """Attach or configure the right-hand sidebar and return it for chaining."""
        if self._sidebar is None:
            self._sidebar = Sidebar(self, side="right", width_frac=width_frac)
        else:
            self._sidebar._side = "right"
            self._sidebar._width_frac = float(width_frac)
        self._invalidate()
        return self._sidebar

    def set_layout(
        self,
        *,
        kind: str | None = None,
        heights: Sequence[float] | None = None,
        rows: int | None = None,
        cols: int | None = None,
        shared_x: bool | None = None,
        gap: float | None = None,
        col_gap: float | None = None,
        row_gap: float | None = None,
    ) -> Figure:
        """Update figure layout options."""
        if kind is not None:
            self._layout["kind"] = str(kind)
        if heights is not None:
            self._panel_heights = _to_float_list(heights, name="heights")
            self._layout["heights"] = list(self._panel_heights)
        if rows is not None:
            self._layout["rows"] = int(rows)
        if cols is not None:
            self._layout["cols"] = int(cols)
        if shared_x is not None:
            self._layout["shared_x"] = bool(shared_x)
        if gap is not None:
            self._layout["gap"] = float(gap)
        if col_gap is not None:
            self._layout["col_gap"] = float(col_gap)
        if row_gap is not None:
            self._layout["row_gap"] = float(row_gap)
        self._invalidate()
        return self

    def panel(
        self,
        *,
        height: float | None = None,
        **panel_kwargs: Any,
    ) -> Panel:
        """Add a new :class:`Panel` to this figure.

        Adding a second panel automatically switches layout from ``"single"`` to ``"stack_v"``
        with ``shared_x=True``.
        """
        self._raw_spec_override = None
        p = Panel(self, **panel_kwargs)
        self._panels.append(p)
        non_inset_count = sum(1 for existing in self._panels if existing._inset is None)
        if height is not None:
            self._panel_heights.append(float(height))
        else:
            self._panel_heights.append(3.0 if non_inset_count == 1 else 1.0)

        if self._layout.get("kind") != "grid":
            if non_inset_count > 1:
                self._layout["kind"] = "stack_v"
                self._layout.setdefault("shared_x", True)
                self._layout["heights"] = list(self._panel_heights)
            else:
                self._layout["kind"] = "single"
        self._invalidate()
        return p

    def grid(
        self,
        rows: int,
        cols: int,
        *,
        shared_x: bool = False,
        gap: float | None = None,
        col_gap: float | None = None,
        row_gap: float | None = None,
        heights: Sequence[float] | None = None,
        **panel_kwargs: Any,
    ) -> list[Panel]:
        """Configure a ``rows x cols`` multi-panel grid and return all created panels (row-major)."""
        if rows < 1 or cols < 1:
            raise ValueError(f"grid dimensions must be >= 1 (got {rows}x{cols})")
        self._raw_spec_override = None
        self._panels = []
        self._panel_heights = []
        self._layout = _clean_dict(
            {
                "kind": "grid",
                "rows": int(rows),
                "cols": int(cols),
                "shared_x": bool(shared_x),
                "gap": float(gap) if gap is not None else None,
                "col_gap": float(col_gap) if col_gap is not None else None,
                "row_gap": float(row_gap) if row_gap is not None else None,
                "heights": _to_float_list(heights, name="heights") if heights is not None else None,
            }
        )
        created: list[Panel] = []
        for r in range(rows):
            for c in range(cols):
                kw = dict(panel_kwargs)
                kw.setdefault("id", f"r{r}c{c}")
                p = Panel(self, **kw)
                self._panels.append(p)
                created.append(p)
        self._invalidate()
        return created

    def inset(
        self,
        rect: Sequence[float],
        *,
        parent: int | Panel = 0,
        **panel_kwargs: Any,
    ) -> Panel:
        """Add an inset :class:`Panel` inside *parent* at axes-relative ``[fx, fy, fw, fh]``."""
        r = _to_float_list(rect, name="rect")
        if len(r) != 4:
            raise ValueError(f"inset rect must be [fx, fy, fw, fh] (got {len(r)} values)")
        parent_idx = self._resolve_panel_index(parent)
        p = Panel(self, inset={"parent": parent_idx, "rect": r}, **panel_kwargs)
        self._panels.append(p)
        self._invalidate()
        return p

    # ---- Automatic Data/Model extraction helpers for Ratio / Significance / Pull pads ----

    def _extract_data_and_model(
        self,
        source_idx: int,
        *,
        data: Any = None,
        data_err: Any = None,
        model: Any = None,
        model_err: Any = None,
        edges: Sequence[float] | None = None,
        x: Sequence[float] | None = None,
        error_mode: str | None = None,
    ) -> dict[str, Any]:
        src = self._panels[source_idx]

        # 1. Model & model uncertainty
        stack_layer = next((ly for ly in src._layers if ly["kind"] == "hist_stack"), None)
        hist_layer = next(
            (ly for ly in src._layers if ly["kind"] == "hist" and ly.get("draw") != "none"),
            None,
        )
        data_layer = next((ly for ly in src._layers if ly["kind"] == "data"), None)

        if model is not None:
            model_vals = _to_float_list(model, name="model")
        elif stack_layer is not None:
            n_bins = len(stack_layer["series"][0]["values"])
            model_vals = [0.0] * n_bins
            for s in stack_layer["series"]:
                for i, v in enumerate(s["values"]):
                    model_vals[i] += float(v)
        elif hist_layer is not None:
            model_vals = [float(v) for v in hist_layer["values"]]
        else:
            raise ValueError(
                "Could not infer model prediction from panel; add a stack/hist layer first or pass model="
            )

        n = len(model_vals)
        if model_err is not None:
            m_elo, m_ehi = _unpack_errors(model_err, n, name="model_err")
        elif stack_layer is not None and "uncertainty" in stack_layer:
            unc = stack_layer["uncertainty"]
            if "errors_lo" in unc and "errors_hi" in unc:
                m_elo = [float(v) for v in unc["errors_lo"]]
                m_ehi = [float(v) for v in unc["errors_hi"]]
            elif "errors" in unc:
                m_elo = [float(v) for v in unc["errors"]]
                m_ehi = list(m_elo)
            else:
                m_elo, m_ehi = [0.0] * n, [0.0] * n
        elif hist_layer is not None and (
            "errors_lo" in hist_layer or "errors_hi" in hist_layer or "errors" in hist_layer
        ):
            if "errors_lo" in hist_layer and "errors_hi" in hist_layer:
                m_elo = [float(v) for v in hist_layer["errors_lo"]]
                m_ehi = [float(v) for v in hist_layer["errors_hi"]]
            else:
                e = [float(v) for v in hist_layer["errors"]]
                m_elo, m_ehi = e, list(e)
        else:
            m_elo, m_ehi = [0.0] * n, [0.0] * n

        # 2. Data & data errors
        eff_mode = error_mode
        if data is not None:
            data_vals = _to_float_list(data, name="data")
            if len(data_vals) != n:
                raise ValueError(f"data length ({len(data_vals)}) != model length ({n})")
        elif data_layer is not None:
            data_vals = [float(v) for v in data_layer["values"]]
            if len(data_vals) != n:
                raise ValueError(f"panel data length ({len(data_vals)}) != model length ({n})")
            if eff_mode is None:
                eff_mode = data_layer.get("error_mode", "garwood")
        else:
            raise ValueError(
                "Could not infer observed data from panel; call add_data(...) first or pass data="
            )

        if data_err is not None:
            d_elo, d_ehi = _unpack_errors(data_err, n, name="data_err")
        elif data is None and data_layer is not None and (
            "errors_lo" in data_layer or "errors_hi" in data_layer or "errors" in data_layer
        ):
            if "errors_lo" in data_layer and "errors_hi" in data_layer:
                d_elo = [float(v) for v in data_layer["errors_lo"]]
                d_ehi = [float(v) for v in data_layer["errors_hi"]]
            else:
                e = [float(v) for v in data_layer["errors"]]
                d_elo, d_ehi = e, list(e)
        else:
            mode = (eff_mode or "garwood").strip().lower()
            if mode == "sqrt":
                d_elo = [math.sqrt(max(v, 0.0)) for v in data_vals]
                d_ehi = list(d_elo)
            elif mode == "none":
                d_elo, d_ehi = [0.0] * n, [0.0] * n
            else:
                pairs = [garwood_errors(v) for v in data_vals]
                d_elo = [p[0] for p in pairs]
                d_ehi = [p[1] for p in pairs]

        # 3. Edges or X coordinates
        resolved_edges: list[float] | None = None
        resolved_x: list[float] | None = None
        if edges is not None:
            resolved_edges = _to_float_list(edges, name="edges")
        elif x is not None:
            resolved_x = _to_float_list(x, name="x")
        elif stack_layer is not None and "edges" in stack_layer:
            resolved_edges = list(stack_layer["edges"])
        elif data_layer is not None and "edges" in data_layer:
            resolved_edges = list(data_layer["edges"])
        elif data_layer is not None and "x" in data_layer:
            resolved_x = list(data_layer["x"])
        elif src._default_edges is not None and len(src._default_edges) == n + 1:
            resolved_edges = list(src._default_edges)
        else:
            resolved_edges = [float(i) for i in range(n + 1)]

        return {
            "data": data_vals,
            "data_err_lo": d_elo,
            "data_err_hi": d_ehi,
            "model": model_vals,
            "model_err_lo": m_elo,
            "model_err_hi": m_ehi,
            "edges": resolved_edges,
            "x": resolved_x,
        }

    def add_ratio_pad(
        self,
        *,
        y_title: str = "Data / Pred.",
        y_range: Sequence[float] = (0.0, 2.5),
        offscale_arrows: bool = True,
        data: Any = None,
        data_err: Any = None,
        model: Any = None,
        model_err: Any = None,
        edges: Sequence[float] | None = None,
        x: Sequence[float] | None = None,
        error_mode: str | None = None,
        band_color: str = "#888888",
        band_alpha: float = 0.35,
        band_hatch: str | None = "/",
        band_label: str | None = None,
        data_color: str = "#000000",
        marker: str | int = "circle",
        marker_size: float | None = None,
        ref_line: float = 1.0,
        ref_style: str = "dashed",
        ref_color: str = "#555555",
        height: float = 1.0,
        grid_y: bool = True,
        panel: int | Panel = 0,
    ) -> Panel:
        """Append a Data / Model ratio pad, auto-computing ratios and uncertainty band from *panel*.

        Preserves exact ``N=0`` Garwood upward ratio error bars and cleanly skips zero-prediction
        bins without emitting ``NaN`` or ``Infinity`` into JSON.
        """
        src_idx = self._resolve_panel_index(panel)
        src = self._panels[src_idx]
        extracted = self._extract_data_and_model(
            src_idx,
            data=data,
            data_err=data_err,
            model=model,
            model_err=model_err,
            edges=edges,
            x=x,
            error_mode=error_mode,
        )

        d_vals = extracted["data"]
        d_elo = extracted["data_err_lo"]
        d_ehi = extracted["data_err_hi"]
        m_vals = extracted["model"]
        m_elo = extracted["model_err_lo"]
        m_ehi = extracted["model_err_hi"]
        r_edges = extracted["edges"]
        r_x = extracted["x"]
        n = len(m_vals)

        pad = self.panel(
            id="ratio",
            y_title=y_title,
            y_range=y_range,
            log_x=bool(src._x_axis.get("log", False)),
            x_range=src._x_axis.get("range"),
            edges=r_edges,
            grid_y=grid_y,
            header=False,
            height=height,
        )
        pad.legend(pos="none")
        pad.add_hline(ref_line, color=ref_color, style=ref_style, width=1.2, zorder=1.0)

        # 1. Relative model uncertainty band centered at ref_line (1.0)
        has_model_unc = any(lo > 0.0 or hi > 0.0 for lo, hi in zip(m_elo, m_ehi))
        if has_model_unc:
            rel_lo = [m_elo[i] / m_vals[i] if m_vals[i] > 0.0 else 0.0 for i in range(n)]
            rel_hi = [m_ehi[i] / m_vals[i] if m_vals[i] > 0.0 else 0.0 for i in range(n)]
            if r_edges is not None:
                pad.add_hist(
                    [float(ref_line)] * n,
                    edges=r_edges,
                    errors_lo=rel_lo,
                    errors_hi=rel_hi,
                    label=band_label,
                    draw="none",
                    color=band_color,
                    alpha=band_alpha,
                    error_style="hatch" if band_hatch else "band",
                    error_color=band_color,
                    error_hatch=band_hatch,
                    zorder=2.0,
                )
            elif r_x is not None:
                pad.add_band(
                    x=r_x,
                    y_lo=[max(0.0, ref_line - rel_lo[i]) for i in range(n)],
                    y_hi=[ref_line + rel_hi[i] for i in range(n)],
                    label=band_label,
                    color=band_color,
                    alpha=band_alpha,
                    hatch=band_hatch,
                    zorder=2.0,
                )

        # 2. Data / Model ratio points (skipping model <= 0 bins cleanly; keeping N=0 Garwood bars!)
        all_valid = all(m > 0.0 for m in m_vals)
        if all_valid and r_edges is not None:
            ratios = [d_vals[i] / m_vals[i] for i in range(n)]
            r_lo = [0.0 if d_vals[i] <= 0.0 else d_elo[i] / m_vals[i] for i in range(n)]
            r_hi = [d_ehi[i] / m_vals[i] for i in range(n)]
            pad.add_data(
                ratios,
                edges=r_edges,
                errors_lo=r_lo,
                errors_hi=r_hi,
                error_mode="explicit",
                label="",
                color=data_color,
                marker=marker,
                marker_size=marker_size,
                draw_zero_bars=True,
                offscale_arrows=offscale_arrows,
                zorder=5.0,
            )
        else:
            centers = (
                [0.5 * (r_edges[i] + r_edges[i + 1]) for i in range(n)]
                if r_edges is not None
                else list(r_x or [float(i) + 0.5 for i in range(n)])
            )
            half_w = (
                [0.5 * (r_edges[i + 1] - r_edges[i]) for i in range(n)]
                if r_edges is not None
                else None
            )
            vx: list[float] = []
            vy: list[float] = []
            vlo: list[float] = []
            vhi: list[float] = []
            vxerr: list[float] = []
            for i in range(n):
                if m_vals[i] <= 0.0:
                    continue
                vx.append(centers[i])
                vy.append(d_vals[i] / m_vals[i])
                vlo.append(0.0 if d_vals[i] <= 0.0 else d_elo[i] / m_vals[i])
                vhi.append(d_ehi[i] / m_vals[i])
                if half_w is not None:
                    vxerr.append(half_w[i])
            if vx:
                pad.add_data(
                    vy,
                    x=vx,
                    errors_lo=vlo,
                    errors_hi=vhi,
                    x_err=vxerr if half_w is not None else None,
                    error_mode="explicit",
                    label="",
                    color=data_color,
                    marker=marker,
                    marker_size=marker_size,
                    draw_zero_bars=True,
                    offscale_arrows=offscale_arrows,
                    zorder=5.0,
                )

        return pad

    def add_significance_pad(
        self,
        *,
        y_title: str = "Significance",
        y_range: Sequence[float] = (-3.0, 3.0),
        values: Any = None,
        data: Any = None,
        model: Any = None,
        model_err: Any = None,
        edges: Sequence[float] | None = None,
        x: Sequence[float] | None = None,
        method: str = "cousins_highland",
        pos_color: str = "#D62728",
        neg_color: str = "#3F90DA",
        alpha: float = 0.85,
        width_frac: float = 0.8,
        edge_color: str | None = None,
        ref_lines: Sequence[float] = (0.0,),
        height: float = 1.0,
        grid_y: bool = True,
        panel: int | Panel = 0,
    ) -> Panel:
        """Append a signed significance bar pad, auto-computing Cousins-Highland significance if *values* is omitted."""
        src_idx = self._resolve_panel_index(panel)
        src = self._panels[src_idx]

        r_edges: list[float] | None = _to_float_list(edges, name="edges") if edges is not None else None
        r_x: list[float] | None = _to_float_list(x, name="x") if x is not None else None

        if values is not None:
            sig_vals = _to_float_list(values, name="values")
            if r_edges is None and r_x is None:
                if src._default_edges is not None and len(src._default_edges) == len(sig_vals) + 1:
                    r_edges = list(src._default_edges)
                else:
                    r_edges = [float(i) for i in range(len(sig_vals) + 1)]
        else:
            extracted = self._extract_data_and_model(
                src_idx,
                data=data,
                model=model,
                model_err=model_err,
                edges=edges,
                x=x,
            )
            d_vals = extracted["data"]
            m_vals = extracted["model"]
            m_elo = extracted["model_err_lo"]
            m_ehi = extracted["model_err_hi"]
            r_edges = extracted["edges"]
            r_x = extracted["x"]
            sig_vals = [
                compute_significance(
                    d_vals[i],
                    m_vals[i],
                    m_ehi[i] if d_vals[i] >= m_vals[i] else m_elo[i],
                    method=method,
                )
                for i in range(len(m_vals))
            ]

        pad = self.panel(
            id="significance",
            y_title=y_title,
            y_range=y_range,
            log_x=bool(src._x_axis.get("log", False)),
            x_range=src._x_axis.get("range"),
            edges=r_edges,
            grid_y=grid_y,
            header=False,
            height=height,
        )
        pad.legend(pos="none")
        for rl in ref_lines:
            pad.add_hline(
                float(rl),
                color="#555555" if rl == 0.0 else "#999999",
                style="solid" if rl == 0.0 else "dotted",
                width=1.0 if rl == 0.0 else 0.8,
                zorder=1.0,
            )
        pad.add_bars(
            sig_vals,
            x=r_x,
            edges=r_edges,
            baseline=0.0,
            width_frac=width_frac,
            pos_color=pos_color,
            neg_color=neg_color,
            alpha=alpha,
            edge_color=edge_color,
            zorder=3.0,
        )
        return pad

    def add_pull_pad(
        self,
        *,
        y_title: str = "Pull",
        y_range: Sequence[float] = (-3.5, 3.5),
        values: Any = None,
        data: Any = None,
        model: Any = None,
        model_err: Any = None,
        edges: Sequence[float] | None = None,
        x: Sequence[float] | None = None,
        style: str = "bars",
        color: str = "#3F90DA",
        pos_color: str | None = None,
        neg_color: str | None = None,
        alpha: float = 0.85,
        width_frac: float = 0.78,
        offscale_arrows: bool = True,
        height: float = 1.0,
        grid_y: bool = True,
        panel: int | Panel = 0,
    ) -> Panel:
        """Append a standardized pull pad ``(Data - Model) / sigma``."""
        src_idx = self._resolve_panel_index(panel)
        src = self._panels[src_idx]

        r_edges: list[float] | None = _to_float_list(edges, name="edges") if edges is not None else None
        r_x: list[float] | None = _to_float_list(x, name="x") if x is not None else None

        if values is not None:
            pulls = _to_float_list(values, name="values")
            if r_edges is None and r_x is None:
                if src._default_edges is not None and len(src._default_edges) == len(pulls) + 1:
                    r_edges = list(src._default_edges)
                else:
                    r_edges = [float(i) for i in range(len(pulls) + 1)]
        else:
            extracted = self._extract_data_and_model(
                src_idx,
                data=data,
                model=model,
                model_err=model_err,
                edges=edges,
                x=x,
            )
            d_vals = extracted["data"]
            d_elo = extracted["data_err_lo"]
            d_ehi = extracted["data_err_hi"]
            m_vals = extracted["model"]
            m_elo = extracted["model_err_lo"]
            m_ehi = extracted["model_err_hi"]
            r_edges = extracted["edges"]
            r_x = extracted["x"]
            pulls = []
            for i in range(len(m_vals)):
                diff = d_vals[i] - m_vals[i]
                d_sig = d_elo[i] if diff >= 0.0 else d_ehi[i]
                m_sig = m_ehi[i] if diff >= 0.0 else m_elo[i]
                denom = math.hypot(d_sig, m_sig)
                pulls.append(diff / denom if denom > 0.0 else 0.0)

        pad = self.panel(
            id="pull",
            y_title=y_title,
            y_range=y_range,
            log_x=bool(src._x_axis.get("log", False)),
            x_range=src._x_axis.get("range"),
            edges=r_edges,
            grid_y=grid_y,
            header=False,
            height=height,
        )
        pad.legend(pos="none")
        pad.add_hline(0.0, color="#555555", style="solid", width=1.0, zorder=1.0)
        if style.strip().lower() == "points":
            pad.add_data(
                pulls,
                edges=r_edges,
                x=r_x,
                errors=[1.0] * len(pulls),
                error_mode="explicit",
                label="",
                color="#000000",
                marker="circle",
                draw_zero_bars=False,
                offscale_arrows=offscale_arrows,
                zorder=4.0,
            )
        else:
            pad.add_bars(
                pulls,
                x=r_x,
                edges=r_edges,
                baseline=0.0,
                width_frac=width_frac,
                color=color if (pos_color is None and neg_color is None) else None,
                pos_color=pos_color,
                neg_color=neg_color,
                alpha=alpha,
                zorder=3.0,
            )
        return pad

    # ---- Serialization & Rendering ----

    def to_dict(self) -> dict[str, Any]:
        """Compile this figure into the canonical ``FigureSpec`` JSON-compatible dictionary."""
        if self._raw_spec_override is not None:
            return copy.deepcopy(self._raw_spec_override)

        panels_out = [p.to_dict() for p in self._panels]
        if not panels_out:
            panels_out = [Panel(self).to_dict()]

        layout_out = copy.deepcopy(self._layout)
        # Propagate shared x-axis metadata cleanly in vertical stacks so users can set x_title,
        # categories, brackets, x_range, or log_x on panel 0 and still have the bottom pad render them.
        if layout_out.get("kind") == "stack_v" and layout_out.get("shared_x", True):
            regular_indices = [i for i, p in enumerate(panels_out) if "inset" not in p]
            if len(regular_indices) >= 2:
                top_idx = regular_indices[0]
                bot_idx = regular_indices[-1]
                top_x = panels_out[top_idx].get("x_axis") or {}
                bot_x = dict(panels_out[bot_idx].get("x_axis") or {})
                for key in ("title", "categories", "label_angle", "label_size", "brackets", "range", "log"):
                    if key not in bot_x and key in top_x:
                        bot_x[key] = copy.deepcopy(top_x[key])
                if bot_x:
                    panels_out[bot_idx]["x_axis"] = bot_x
                # Ensure all stacked pads share x_range and log_x consistently
                shared_range = bot_x.get("range") or top_x.get("range")
                shared_log = bot_x.get("log") or top_x.get("log")
                for idx in regular_indices:
                    px = dict(panels_out[idx].get("x_axis") or {})
                    if shared_range is not None and "range" not in px:
                        px["range"] = copy.deepcopy(shared_range)
                    if shared_log and "log" not in px:
                        px["log"] = True
                    if px:
                        panels_out[idx]["x_axis"] = px

        spec: dict[str, Any] = copy.deepcopy(self._meta)
        spec["layout"] = layout_out
        if self._sidebar is not None:
            spec["sidebar"] = self._sidebar.to_dict()
        spec["panels"] = panels_out
        return _normalize(spec)

    def to_json(self, path: PathLike | None = None, *, indent: int | None = 2) -> str:
        """Serialize this figure to a ``FigureSpec`` JSON string (and optionally write to *path*)."""
        text = json.dumps(self.to_dict(), indent=indent, allow_nan=False)
        if path is not None:
            p = Path(path)
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text + "\n", encoding="utf-8")
        return text

    def render(self) -> Any:
        """Render this figure via the native Rust Scene IR engine (cached until mutated)."""
        if self._rendered is None:
            spec_json = json.dumps(self.to_dict(), allow_nan=False)
            self._rendered = _native_render_figure(spec_json)
        return self._rendered

    @property
    def num_pages(self) -> int:
        return int(self._rendered.num_pages) if self._rendered is not None else 1

    @property
    def kind(self) -> str:
        return "figure"

    def __len__(self) -> int:
        return self.num_pages

    def __repr__(self) -> str:
        exp = self._meta.get("experiment", "cms")
        layout = self._layout.get("kind", "single")
        return f"Figure(experiment={exp!r}, layout={layout!r}, panels={len(self._panels)})"

    def save(self, path: PathLike, dpi: float = 200.0) -> list[str]:
        """Render and save this figure to ``.pdf``, ``.png``, or ``.svg``."""
        return list(self.render().save(os.fspath(path), dpi=dpi))

    def to_png(self, dpi: float = 200.0, page: int = 0) -> bytes:
        """Render a single page to PNG bytes in memory."""
        return bytes(self.render().to_png(dpi=dpi, page=page))

    def to_pdf(self) -> bytes:
        """Render the full figure to PDF bytes in memory."""
        return bytes(self.render().to_pdf())

    def to_svg(self, page: int = 0) -> str:
        """Render a single page to a self-contained SVG string."""
        return str(self.render().to_svg(page=page))

    def _repr_png_(self) -> bytes:
        """IPython / Jupyter rich display hook."""
        return bytes(self.render()._repr_png_())


__all__ = [
    "DEFAULT_PALETTE",
    "Figure",
    "Panel",
    "Sidebar",
    "StackHandle",
    "compute_significance",
    "garwood_errors",
]
