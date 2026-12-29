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
import json
import math
import os
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import Any, NamedTuple, Union

from ._convert import (
    _check_edges,
    _check_lengths,
    _clean_dict,
    _floats,
    _grid_cells,
    _index_edges,
    _normalize,
    _normalize_contour_segments,
    _opt,
    _pair,
    _points,
    _series_entries,
    _split_finite_polyline,
    _strings,
    _text_lines,
    _to_float,
    _to_float_list,
    _unpack_errors,
)
from ._engine import render_json
from ._stats import compute_significance, garwood_errors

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
# Forbidden kinematic wedges
# ---------------------------------------------------------------------------


def _clip_to_wedge(
    x_range: Sequence[float],
    y_range: Sequence[float],
    slope: float,
    intercept: float,
    *,
    below: bool,
    log_x: bool,
    log_y: bool,
) -> tuple[list[list[float]], tuple[float, float] | None]:
    """Clip the frame against ``y >= slope*x + intercept`` (or ``<=`` if *below*).

    Returns ``(polygon_vertices, diagonal_midpoint)``. Under a logarithmic axis the diagonal is no straight line, so it
    gets intermediate points there.
    """
    xmin, xmax = map(float, x_range)
    ymin, ymax = map(float, y_range)

    def signed_dist(p: tuple[float, float]) -> float:
        diff = p[1] - (slope * p[0] + intercept)
        return -diff if below else diff

    def distance(p: tuple[float, float], q: tuple[float, float]) -> float:
        return math.hypot(p[0] - q[0], p[1] - q[1])

    corners = [(xmin, ymin), (xmax, ymin), (xmax, ymax), (xmin, ymax)]
    clipped: list[tuple[float, float]] = []
    diagonal: list[tuple[float, float]] = []  # the ends of the visible part of the diagonal
    for p, q in zip(corners, corners[1:] + corners[:1]):
        dp, dq = signed_dist(p), signed_dist(q)
        if dp >= 0.0:
            clipped.append(p)
            if abs(dp) <= 1e-12:
                diagonal.append(p)
        if (dp >= 0.0) != (dq >= 0.0) and abs(dp - dq) > 1e-15:
            t = dp / (dp - dq)
            crossing = (p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1]))
            clipped.append(crossing)
            diagonal.append(crossing)
    if len(clipped) < 3:
        return [], None

    vertices: list[tuple[float, float]] = []
    for p in clipped:
        if not vertices or distance(p, vertices[-1]) > 1e-12:
            vertices.append(p)
    if len(vertices) > 1 and distance(vertices[0], vertices[-1]) <= 1e-12:
        vertices.pop()

    polygon: list[list[float]] = []
    for p, q in zip(vertices, vertices[1:] + vertices[:1]):
        polygon.append(list(p))
        if (log_x or log_y) and abs(signed_dist(p)) < 1e-7 and abs(signed_dist(q)) < 1e-7:
            for k in range(1, 32):
                if log_x and p[0] > 0 and q[0] > 0:
                    x = p[0] * ((q[0] / p[0]) ** (k / 32.0))
                else:
                    x = p[0] + k / 32.0 * (q[0] - p[0])
                y = slope * x + intercept
                if ymin <= y <= ymax:
                    polygon.append([x, y])

    ends: list[tuple[float, float]] = []
    for p in diagonal:
        if all(distance(p, q) > 1e-9 for q in ends):
            ends.append(p)
    if len(ends) < 2:
        return polygon, None
    x0, x1 = ends[0][0], ends[1][0]
    middle = math.sqrt(x0 * x1) if log_x and x0 > 0 and x1 > 0 else 0.5 * (x0 + x1)
    return polygon, (middle, slope * middle + intercept)


def _native_render_figure(spec_json: str) -> Any:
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
        errors = lo if hi is None else (_to_float_list(lo, name="errors_lo"), _to_float_list(hi, name="errors_hi"))
        e_lo, e_hi = _unpack_errors(errors, self._n_bins, name="uncertainty")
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

    def _add_block(self, kind: str, **fields: Any) -> Sidebar:
        self._blocks.append(_clean_dict({"kind": kind, **fields}))
        self._fig._invalidate()
        return self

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
        for shown, text, line_color, line_width, style in (
            (obs, "Observed (95% CL)", obs_color, 2.4, "solid"),
            (exp, "Expected (95% CL)", exp_color, 2.0, "dashed"),
        ):
            if shown:
                built.append(
                    {
                        "label": shown if isinstance(shown, str) else text,
                        "color": line_color,
                        "line": line_color,
                        "line_width": line_width,
                        "style": style,
                    }
                )
        if lep:
            built.append({"label": str(lep), "color": lep_color, "fill": lep_color, "fill_alpha": float(lep_alpha)})
        for patch in patches or ():
            patch_color = patch.get("color", "#D5D8DC")
            built.append(
                _clean_dict(
                    {
                        "label": str(patch["label"]),
                        "color": patch_color,
                        "fill": patch.get("fill", patch_color),
                        "fill_alpha": float(patch.get("alpha", patch.get("fill_alpha", 0.55))),
                        "hatch": patch.get("hatch"),
                        "hatch_color": patch.get("hatch_color"),
                        "hatch_alpha": patch.get("hatch_alpha"),
                    }
                )
            )
        built.extend(_normalize(dict(entry)) for entry in entries or ())
        return self._add_block(
            "style_key",
            title=title,
            entries=built,
            frame=frame,
            bg=bg,
            alpha=_opt(float, alpha),
            size=_opt(float, size),
        )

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
        self._add_block(
            "legend",
            title=title,
            panel=int(panel),
            ncol=int(ncols if ncols is not None else ncol),
            frame=frame,
            bg=bg,
            alpha=_opt(float, alpha),
            size=_opt(float, size),
        )
        # Suppress duplicate in-frame legend on that panel unless explicitly configured by user.
        if 0 <= panel < len(self._fig._panels):
            target = self._fig._panels[panel]
            if not target._legend_explicit:
                target._legend["pos"] = "none"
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
        return self._add_block("note", text=str(text), bg=bg, border=border, rx=float(rx), size=_opt(float, size))

    def to_dict(self) -> dict[str, Any]:
        return _normalize(self._fields())

    def _fields(self) -> dict[str, Any]:
        return {"side": self._side, "width_frac": self._width_frac, "blocks": self._blocks}


# ---------------------------------------------------------------------------
# Panel
# ---------------------------------------------------------------------------


def _axis_fields(
    range_name: str,
    title: str | None,
    limits: Sequence[float] | None,
    log: bool | None,
    categories: Sequence[str] | None = None,
    **options: Any,
) -> dict[str, Any]:
    """Build an axis config dict; *range_name* identifies the range parameter in error messages."""
    return _clean_dict(
        {
            "title": title,
            "range": _pair(limits, range_name),
            "log": log,
            "categories": _opt(_strings, categories),
            **options,
        }
    )


def _layer_x_values(layer: Mapping[str, Any]) -> list[float]:
    """Extract x coordinates from an unbinned layer for automatic x-range estimation."""
    if layer["kind"] in ("vline", "vspan"):
        return [layer[key] for key in ("x", "x0", "x1") if key in layer]
    if layer["kind"] not in ("curve", "data", "band", "bars") or layer.get("horizontal"):
        return []
    lines = [*layer.get("segments", ()), *layer.get("polygons", ())]
    return layer.get("x", []) + [point[0] for line in lines for point in line]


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
        self._default_edges = _floats(edges, "edges")
        self._color_idx = 0

        self._x_axis = _axis_fields(
            "x_range",
            x_title,
            x_range,
            True if log_x else None,
            categories,
            label_angle=_opt(float, label_angle),
            label_size=_opt(float, label_size),
            tick_dir=tick_dir,
            show_labels=show_x_labels,
        )
        if self._default_edges is None and categories is not None:
            self._default_edges = _index_edges(len(self._x_axis["categories"]))
        if self._default_edges is not None and len(self._default_edges) >= 2:
            self._x_axis.setdefault("range", [self._default_edges[0], self._default_edges[-1]])
        self._y_axis = _axis_fields(
            "y_range",
            y_title,
            y_range,
            True if log_y else None,
            y_categories,
            tick_dir=y_tick_dir if y_tick_dir is not None else tick_dir,
            color=y_color,
        )
        self._y2_axis: dict[str, Any] = {}
        self._x2_axis: dict[str, Any] = {}
        self._grid: dict[str, Any] = {}
        self._colorbar: dict[str, Any] = {}
        self._header: dict[str, Any] = {}
        self._legend: dict[str, Any] = {}
        self._legend_explicit = False
        self._layers: list[dict[str, Any]] = []
        self._cut_arrows: list[dict[str, Any]] = []

        self._update_grid(
            grid, grid_x, grid_y, minor_grid, minor_x, minor_y, grid_style, grid_color, grid_over_heatmap
        )
        if isinstance(header, bool):
            self._header = {"show": header}
        elif isinstance(header, Mapping):
            self._header = _clean_dict(_normalize(dict(header)))

    def _invalidate(self) -> None:
        self._fig._invalidate()

    def _add_layer(self, kind: str, zorder: float, **fields: Any) -> Panel:
        """Append a layer spec dict, omitting ``None`` fields and default ``y1`` axis tags."""
        layer = _clean_dict({"kind": kind, **fields, "zorder": float(zorder)})
        if layer.get("axis") == "y1":
            del layer["axis"]
        self._layers.append(layer)
        self._invalidate()
        return self

    def _color(self, color: Any) -> str:
        """Return *color* if provided, otherwise advance and return the next default palette color."""
        if color is None:
            color = DEFAULT_PALETTE[self._color_idx % len(DEFAULT_PALETTE)]
            self._color_idx += 1
        return str(color)

    def _edges_for(self, n_bins: int) -> list[float]:
        """Return the panel's default bin edges if they match *n_bins*, else unit edges ``[0, 1, ..., n_bins]``."""
        if self._default_edges is not None and len(self._default_edges) == n_bins + 1:
            return list(self._default_edges)
        return _index_edges(n_bins)

    def _resolve_edges(self, edges: Any, n_bins: int) -> list[float]:
        """Resolve bin edges for a new layer, caching the first edges seen as the panel default."""
        if edges is not None:
            own = _to_float_list(edges, name="edges")
            _check_edges(own, n_bins)
        elif self._default_edges is None or len(self._default_edges) == n_bins + 1:
            own = self._edges_for(n_bins)
        else:
            raise ValueError(
                f"panel default edges have {len(self._default_edges) - 1} bins, "
                f"but layer has {n_bins} values; pass explicit edges="
            )
        if self._default_edges is None:
            self._default_edges = list(own)
        return own

    def _update_grid(
        self,
        grid: bool | str | Mapping[str, Any] | None,
        x: bool | None,
        y: bool | None,
        minor: bool | None,
        minor_x: bool | None,
        minor_y: bool | None,
        style: str | None,
        color: str | None,
        over_heatmap: bool | None,
    ) -> None:
        if isinstance(grid, Mapping):
            self._grid.update(_clean_dict(_normalize(dict(grid))))
        elif isinstance(grid, str):
            self._grid.update(x=True, y=True, style=grid)
        elif isinstance(grid, bool):
            self._grid.update(x=grid, y=grid)
        self._grid.update(
            _clean_dict(
                {
                    "x": _opt(bool, x),
                    "y": _opt(bool, y),
                    "minor_x": _opt(bool, minor if minor_x is None else minor_x),
                    "minor_y": _opt(bool, minor if minor_y is None else minor_y),
                    "style": _opt(str, style),
                    "color": _opt(str, color),
                    "over_heatmap": _opt(bool, over_heatmap),
                }
            )
        )

    def _x_bounds(self) -> tuple[float, float]:
        """Estimate the x-axis range the engine will draw (explicit range, bin span, or padded point extent)."""
        if "range" in self._x_axis:
            return self._x_axis["range"][0], self._x_axis["range"][1]
        if self._default_edges is not None and len(self._default_edges) >= 2:
            return self._default_edges[0], self._default_edges[-1]
        log = bool(self._x_axis.get("log"))
        xs: list[float] = []
        binned = False
        for layer in self._layers:
            edges = layer.get("edges") or layer.get("x_edges")
            binned = binned or bool(edges)
            xs += [edges[0], edges[-1]] if edges else _layer_x_values(layer)
        xs = [x for x in xs if math.isfinite(x) and (x > 0.0 or not log)]
        if not xs:
            return (1.0, 10.0) if log else (0.0, 1.0)
        lo, hi = min(xs), max(xs)
        if log:
            hi = max(hi, 10.0 * lo)
            margin = 1.0 if binned else 10.0 ** (0.04 * math.log10(hi / lo))
            return lo / margin, hi * margin
        margin = 0.0 if binned and hi > lo else 0.05 * (hi - lo) or 0.5
        return lo - margin, hi + margin

    def _cut_arrow_layer(self, cut: Mapping[str, Any], bounds: tuple[float, float]) -> dict[str, Any]:
        """Build a horizontal cut-arrow layer starting at the cut line at relative frame height *y_frac*."""
        lo, hi = bounds
        x, y = cut["x"], cut["y"]
        if hi > lo:
            coords = "axes"
            if self._x_axis.get("log") and lo > 0 and x > 0:
                start = (math.log(x) - math.log(lo)) / (math.log(hi) - math.log(lo))
            else:
                start = (x - lo) / (hi - lo)
            start = max(0.0, min(1.0, start))
            end = max(0.02, min(0.98, start + cut["sign"] * cut["length"]))
        else:
            coords = "data"
            start = x
            end = x + cut["sign"] * 0.1 * max(abs(x), 1.0)
        return _clean_dict({"kind": "arrow", "x1": start, "y1": y, "x2": end, "y2": y, "coords": coords, **cut["look"]})

    # ---- Title / Axis / Grid / Colorbar / Header / Legend setters ----

    def set_title(self, title: str | None) -> Panel:
        """Set or clear the centered per-panel title."""
        self._title = _opt(str, title)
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
        self._x_axis.update(
            _axis_fields(
                "x_range",
                title,
                range,
                _opt(bool, log),
                categories,
                label_angle=_opt(float, label_angle),
                label_size=_opt(float, label_size),
                tick_dir=tick_dir,
                show_labels=_opt(bool, show_labels),
            )
        )
        if categories is not None:
            n = len(self._x_axis["categories"])
            self._default_edges = _index_edges(n)
            self._x_axis.setdefault("range", [0.0, float(n)])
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
        self._y_axis.update(
            _axis_fields("y_range", title, range, _opt(bool, log), categories, tick_dir=tick_dir, color=color)
        )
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
        return self.set_x_axis(categories=_strings(labels), label_angle=float(angle), label_size=size)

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
        self._x_axis.setdefault("brackets", []).append({"caption": str(caption), "spans": norm_spans})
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
        self._y2_axis = _axis_fields("y2_range", title, range, True if log else None, color=color, tick_dir=tick_dir)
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
        self._x2_axis = _axis_fields("x2_range", title, range, True if log else None, tick_dir=tick_dir)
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
        self._update_grid(None, x, y, minor, minor_x, minor_y, style, color, over_heatmap)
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
                "z_range": _pair(z_range, "z_range"),
                "log_z": True if log_z else None,
                "n_levels": _opt(int, n_levels),
                "z_levels": _floats(z_levels, "z_levels"),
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
        self._header = _clean_dict(
            {
                "show": bool(show),
                "cms_label": cms_label,
                "lumi_label": lumi_label if lumi_label is not None else lumi,
                "extra_lines": _opt(_text_lines, extra_lines),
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
        self._legend = _clean_dict(
            {
                "pos": str(pos),
                "anchor": _pair(anchor, "anchor"),
                "ncol": int(ncols if ncols is not None else ncol),
                "title": title,
                "frame": _opt(bool, frame),
                "bg": bg,
                "alpha": _opt(float, alpha),
                "size": _opt(float, size),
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
        entries = _series_entries(
            series,
            ("label", "values", "color"),
            "add_stack series entries must be (label, values[, color]) tuples or dicts",
        )
        if not entries:
            raise ValueError("add_stack requires at least one series")
        items: list[dict[str, Any]] = []
        for idx, entry in enumerate(entries):
            name = str(entry.get("label", f"Process {idx + 1}"))
            values = _to_float_list(entry["values"], name=f"series[{idx}].values")
            n_bins = len(items[0]["values"]) if items else len(values)
            if len(values) != n_bins:
                raise ValueError(f"stack series {name!r} has {len(values)} bins, expected {n_bins}")
            color = entry.get("color")
            if color is None:
                if isinstance(colors, Mapping) and name in colors:
                    color = str(colors[name])
                elif isinstance(colors, Sequence) and not isinstance(colors, str) and idx < len(colors):
                    color = str(colors[idx])
            items.append(
                _clean_dict(
                    {
                        "label": name,
                        "values": values,
                        "color": self._color(color),
                        "alpha": _opt(float, entry.get("alpha", alpha)),
                        "line_color": _opt(str, entry.get("line_color", line_color)),
                        "line_width": _opt(float, entry.get("line_width", line_width)),
                        "hatch": _opt(str, entry.get("hatch", hatch)),
                    }
                )
            )
        self._add_layer("hist_stack", zorder, edges=self._resolve_edges(edges, n_bins), series=items)
        return StackHandle(self, self._layers[-1], n_bins)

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
        return self._add_layer(
            "hist",
            zorder,
            edges=self._resolve_edges(edges, len(vals)),
            values=vals,
            errors=_floats(errors, "errors"),
            errors_lo=_floats(errors_lo, "errors_lo"),
            errors_hi=_floats(errors_hi, "errors_hi"),
            label=label,
            draw=draw,
            color=self._color(color),
            alpha=_opt(float, alpha),
            style=style,
            width=_opt(float, width),
            hatch=hatch,
            error_style=error_style,
            error_color=error_color,
            error_hatch=error_hatch,
            axis=axis,
        )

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
        own_x = _floats(x, "x")
        own_x_err = x_err if isinstance(x_err, bool) else _floats(x_err, "x_err")
        systs = {"syst_lo": _floats(syst_lo, "syst_lo"), "syst_hi": _floats(syst_hi, "syst_hi")}
        x_bars = None if isinstance(own_x_err, bool) else own_x_err
        _check_lengths("data", "values", vals, x=own_x, x_err=x_bars, **systs)
        if error_mode is None:
            has_errors = any(err is not None for err in (errors, errors_lo, errors_hi))
            error_mode = "explicit" if has_errors else "garwood"
        return self._add_layer(
            "data",
            zorder,
            edges=self._resolve_edges(edges, len(vals)) if own_x is None else None,
            x=own_x,
            values=vals,
            errors=_floats(errors, "errors"),
            errors_lo=_floats(errors_lo, "errors_lo"),
            errors_hi=_floats(errors_hi, "errors_hi"),
            x_err=own_x_err,
            **systs,
            error_mode=error_mode,
            label=label,
            color=str(color),
            marker=marker,
            marker_size=_opt(float, marker_size),
            marker_edge=marker_edge,
            clip_markers=_opt(bool, clip_markers),
            draw_zero_bars=bool(draw_zero_bars),
            offscale_arrows=bool(offscale_arrows),
            axis=axis,
        )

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
        color = self._color(color)
        own_x = own_y = None
        if segments is not None:
            segments = _normalize_contour_segments(segments)
        elif x is not None and y is not None:
            own_x, own_y = _to_float_list(x, name="x"), _to_float_list(y, name="y")
            if len(own_x) != len(own_y):
                raise ValueError(f"curve x ({len(own_x)}) and y ({len(own_y)}) must have equal length")
            if not all(map(math.isfinite, own_x + own_y)):
                segments = _split_finite_polyline(own_x, own_y)
                own_x = own_y = None
        else:
            raise ValueError("add_curve requires either (x, y) or segments=")

        if glow and glow_alpha is None:
            glow_alpha = 0.18
        if (glow or glow_alpha is not None) and glow_width is None:
            glow_width = max(width * 2.8, width + 3.0)
        return self._add_layer(
            "curve",
            zorder,
            x=own_x,
            y=own_y,
            segments=segments,
            label=label,
            color=color,
            width=float(width),
            style=str(style),
            alpha=_opt(float, alpha),
            round=bool(round),
            glow_alpha=_opt(float, glow_alpha),
            glow_width=_opt(float, glow_width),
            marker=marker,
            marker_size=_opt(float, marker_size),
            marker_edge=marker_edge,
            clip_markers=_opt(bool, clip_markers),
            legend_band_lines=_normalize(legend_band_lines),
            legend_fill=_normalize(legend_fill),
            axis=axis,
        )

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
        common: dict[str, Any] = {"color": self._color(color), "round": round, "axis": axis}
        main = {
            **common,
            "label": label,
            "width": width,
            "alpha": alpha,
            "glow": glow,
            "glow_alpha": glow_alpha,
            "glow_width": glow_width,
            "legend_band_lines": legend_band_lines,
            "legend_fill": legend_fill,
            "zorder": zorder,
        }
        obs_segs = [] if obs is None else _normalize_contour_segments(obs)
        exp_segs = [] if exp is None else _normalize_contour_segments(exp)
        if exp_segs and obs_segs:
            # Observed contour carries the legend entry and optional glow; expected contour sits slightly beneath it.
            self.add_curve(
                segments=exp_segs,
                style=exp_style,
                width=max(1.2, width * 0.85),
                alpha=0.85 if alpha is None else alpha,
                zorder=zorder - 0.1,
                **common,
            )
        elif exp_segs:
            self.add_curve(segments=exp_segs, style=exp_style, **main)
        if obs_segs:
            self.add_curve(segments=obs_segs, style=obs_style, **main)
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
        color = self._color(color)
        if polygons is None and polygon is not None:
            polygons = [polygon]
        own_x, own_y = _floats(x, "x"), _floats(y, "y")
        y_sides = {"y_lo": _floats(y_lo, "y_lo"), "y_hi": _floats(y_hi, "y_hi")}
        x_sides = {"x_lo": _floats(x_lo, "x_lo"), "x_hi": _floats(x_hi, "x_hi")}
        _check_lengths("band", "x", own_x, **y_sides)
        _check_lengths("band", "y", own_y, **x_sides)
        return self._add_layer(
            "band",
            zorder,
            x=own_x,
            **y_sides,
            y=own_y,
            **x_sides,
            polygons=[_points(ring, 2, "polygon") for ring in _normalize(polygons)] if polygons is not None else None,
            even_odd=bool(even_odd) if polygons is not None else None,
            label=label,
            color=color,
            alpha=float(alpha),
            hatch=hatch,
            hatch_color=hatch_color,
            hatch_width=_opt(float, hatch_width),
            edge_color=edge_color,
            edge_style=edge_style,
            edge_width=_opt(float, edge_width),
            center_x=_floats(center_x, "center_x"),
            center_y=_floats(center_y, "center_y"),
            center_style=center_style,
            center_color=center_color,
            center_width=_opt(float, center_width),
            legend_band_lines=_normalize(legend_band_lines),
            axis=axis,
        )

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
        self._add_layer(
            "heatmap",
            zorder,
            x_edges=_floats(x_edges, "x_edges"),
            y_edges=_floats(y_edges, "y_edges"),
            values=_opt(_grid_cells, values),
            scatter=_points(scatter, 3, "scatter") if scatter is not None else None,
            nx=_opt(int, nx),
            ny=_opt(int, ny),
            delaunay_log_z=True if delaunay_log_z else None,
            mask_zeros=True if mask_zeros else None,
            clip_polygon=_points(clip_polygon, 2, "clip_polygon") if clip_polygon is not None else None,
            rasterize=str(rasterize).lower() if isinstance(rasterize, bool) else str(rasterize),
            annotate=True if annotate else None,
            fmt=fmt if annotate else None,
            text_size=_opt(float, text_size),
        )
        colorbar_options = (colorbar, palette, z_title, z_range, log_z, n_levels, z_levels, reversed, custom_stops)
        if any(option is not None for option in colorbar_options):
            self.set_colorbar(
                show=True if colorbar is None else bool(colorbar),
                title=z_title,
                palette=palette,
                z_range=z_range,
                log_z=log_z is not None and bool(log_z),
                n_levels=n_levels,
                z_levels=z_levels,
                reversed=reversed is not None and bool(reversed),
                custom_stops=custom_stops,
            )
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
        return self._add_layer(
            "contours",
            zorder,
            x_centers=_floats(x_centers, "x_centers"),
            y_centers=_floats(y_centers, "y_centers"),
            values=_opt(_grid_cells, values),
            from_heatmap=(values is None) if from_heatmap is None else bool(from_heatmap),
            levels=_to_float_list(levels, name="levels"),
            smooth=bool(smooth),
            labels=bool(labels),
            label_fmt=label_fmt,
            color=str(color),
            width=float(width),
            style=str(style),
            legend_label=legend_label if legend_label is not None else label,
        )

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
        own_x = _floats(x, "x")
        own_edges = None
        if own_x is not None:
            _check_lengths("bar", "values", vals, x=own_x)
        elif edges is not None:
            own_edges = _to_float_list(edges, name="edges")
            _check_edges(own_edges, len(vals))
        elif not horizontal:
            own_edges = self._edges_for(len(vals))
        if color is None and pos_color is None and neg_color is None:
            color = self._color(None)
        return self._add_layer(
            "bars",
            zorder,
            x=own_x,
            edges=own_edges,
            values=vals,
            baseline=float(baseline),
            width_frac=float(width_frac),
            label=label,
            color=_opt(str, color),
            pos_color=_opt(str, pos_color),
            neg_color=_opt(str, neg_color),
            alpha=_opt(float, alpha),
            hatch=hatch,
            edge_color=edge_color,
            horizontal=True if horizontal else None,
            axis=axis,
        )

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
        arrays = {
            "y_positions": _floats(range(len(vals)) if y_positions is None else y_positions, "y_positions"),
            "values": vals,
            "stat_lo": _floats(stat_lo, "stat_lo"),
            "stat_hi": _floats(stat_hi, "stat_hi"),
            "tot_lo": _floats(tot_lo, "tot_lo"),
            "tot_hi": _floats(tot_hi, "tot_hi"),
        }
        _check_lengths("error row", "values", vals, **arrays)
        return self._add_layer(
            "error_rows",
            zorder,
            **arrays,
            label=label,
            color=str(color),
            marker=marker,
            marker_size=_opt(float, marker_size),
        )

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
        return self._add_layer(
            "vspan",
            zorder,
            x0=_to_float(x0),
            x1=_to_float(x1),
            color=str(color),
            alpha=float(alpha),
            hatch=hatch,
            edge_color=edge_color,
            edge_style=edge_style,
            label=label,
            text=text,
            text_angle=_opt(float, text_angle if text_angle is not None else angle),
            text_size=_opt(float, text_size),
            text_color=text_color,
        )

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
        return self._add_layer(
            "hspan",
            zorder,
            y0=_to_float(y0),
            y1=_to_float(y1),
            color=str(color),
            alpha=float(alpha),
            hatch=hatch,
            edge_color=edge_color,
            edge_style=edge_style,
            label=label,
        )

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
        return self._add_layer(
            "vline",
            zorder,
            x=_to_float(x),
            color=str(color),
            style=str(style),
            width=float(width),
            label=label,
            label_y=_opt(float, label_y),
            label_angle=_opt(float, label_angle),
        )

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
        return self._add_layer(
            "hline",
            zorder,
            y=_to_float(y),
            color=str(color),
            style=str(style),
            width=float(width),
            label=label,
            label_x=_opt(float, label_x),
        )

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
        xr = _pair(x_range, "x_range") or self._x_axis.get("range", [0.0, 1000.0])
        yr = _pair(y_range, "y_range") or self._y_axis.get("range", [0.0, 1000.0])
        below = side.strip().lower() == "below"
        polygon, midpoint = _clip_to_wedge(
            xr,
            yr,
            float(slope),
            float(intercept),
            below=below,
            log_x=bool(self._x_axis.get("log")),
            log_y=bool(self._y_axis.get("log")),
        )
        if not polygon:
            return self
        self.add_band(
            polygons=[polygon],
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
        diagonal_text = text if text is not None else label
        if diagonal_text and midpoint is not None:
            self.add_annotation(
                diagonal_text,
                *midpoint,
                slope=float(slope),
                color=text_color,
                size=text_size,
                align="top-center" if below else "bottom-center",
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
        side = direction.strip().lower()
        if side not in ("right", "left"):
            raise ValueError(f"direction must be 'right' or 'left' (got {direction!r})")
        cut = _to_float(x)
        arrow = {
            "x": cut,
            "y": float(y_frac),
            "sign": 1.0 if side == "right" else -1.0,
            "length": float(length_frac),
            "look": {
                "color": str(color),
                "width": float(width),
                "style": "solid",
                "text": label,
                "text_pos": "end" if label is not None else None,
                "text_size": _opt(float, text_size),
                "zorder": float(zorder) + 0.1,
            },
        }
        self.add_vline(cut, color=color, style=line_style, width=line_width, zorder=zorder)
        self._cut_arrows.append(arrow)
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
        return self._add_layer(
            "arrow",
            zorder,
            x1=_to_float(x1),
            y1=_to_float(y1),
            x2=_to_float(x2),
            y2=_to_float(y2),
            coords=str(coords),
            color=str(color),
            width=float(width),
            style=str(style),
            both_ends=True if both_ends else None,
            text=text,
            text_pos=str(text_pos) if text is not None else None,
            box=True if box else None,
            box_bg=box_bg if box else None,
            box_border=box_border if box else None,
            text_size=_opt(float, text_size),
        )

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
        return self._add_layer(
            "annotation",
            zorder,
            text=str(text),
            x=_to_float(x),
            y=_to_float(y),
            coords=str(coords),
            angle=_opt(float, angle),
            angle_data=_pair(angle_data, "angle_data"),
            slope=_opt(float, slope),
            color=str(color),
            size=_opt(float, size),
            align=align,
            clip=True if clip else None,
            bg=bg,
            bg_alpha=_opt(float, bg_alpha),
            border=border,
            rx=_opt(float, rx),
        )

    # ---- Serialization ----

    def to_dict(self) -> dict[str, Any]:
        return _normalize(self._fields())

    def _fields(self) -> dict[str, Any]:
        """Return this panel's spec dict referencing its live internal containers (shallow view)."""
        bounds = self._x_bounds() if self._cut_arrows else (0.0, 0.0)
        return _clean_dict(
            {
                "id": self._id,
                "title": self._title,
                "inset": self._inset,
                "x_axis": self._x_axis or None,
                "y_axis": self._y_axis or None,
                "y2_axis": self._y2_axis or None,
                "x2_axis": self._x2_axis or None,
                "grid": self._grid or None,
                "colorbar": self._colorbar or None,
                "header": self._header or None,
                "legend": self._legend or None,
                "layers": self._layers + [self._cut_arrow_layer(cut, bounds) for cut in self._cut_arrows],
            }
        )


# ---------------------------------------------------------------------------
# Panel data and model extraction for ratio, significance, and pull pads
# ---------------------------------------------------------------------------


class _Bins(NamedTuple):
    """Per-bin data and model values with asymmetric errors, plus bin edges or bin centers."""

    data: list[float]
    data_lo: list[float]
    data_hi: list[float]
    model: list[float]
    model_lo: list[float]
    model_hi: list[float]
    edges: list[float] | None
    x: list[float] | None


def _layer_errors(
    layer: Mapping[str, Any] | None, n: int, name: str
) -> tuple[list[float], list[float]] | None:
    """Read asymmetric errors from a layer dict, matching the engine's fallback between ``errors`` and the opposite side."""
    if layer is None:
        return None
    lo, hi, both = layer.get("errors_lo"), layer.get("errors_hi"), layer.get("errors")
    sides = [next((err for err in order if err is not None), None) for order in ((lo, both, hi), (hi, both, lo))]
    return None if sides[0] is None else _unpack_errors(sides, n, name=name)


def _count_errors(counts: Sequence[float], mode: str) -> tuple[list[float], list[float]]:
    """Compute statistical errors for *counts* according to *mode* (``"sqrt"``, ``"none"``, or Garwood default)."""
    if mode == "none":
        return [0.0] * len(counts), [0.0] * len(counts)
    if mode == "sqrt":
        errors = [math.sqrt(max(v, 0.0)) for v in counts]
        return errors, errors
    pairs = [garwood_errors(v) for v in counts]
    return [lo for lo, _ in pairs], [hi for _, hi in pairs]


def _compare(
    src: Panel,
    *,
    data: Any,
    model: Any,
    model_err: Any,
    edges: Sequence[float] | None,
    x: Sequence[float] | None,
    data_err: Any = None,
    error_mode: str | None = None,
) -> _Bins:
    """Resolve data and model arrays from explicit arguments or from the first stack, histogram, and data layers of *src*."""
    layers: dict[str, dict[str, Any]] = {}
    for layer in src._layers:
        if layer.get("draw") != "none":
            layers.setdefault(layer["kind"], layer)
    stack, hist, points = layers.get("hist_stack"), layers.get("hist"), layers.get("data")

    if model is not None:
        model = _to_float_list(model, name="model")
    elif stack is not None:
        model = [0.0] * len(stack["series"][0]["values"])
        for series in stack["series"]:
            model = [total + v for total, v in zip(model, series["values"])]
    elif hist is not None:
        model = hist["values"]
    else:
        raise ValueError("Could not infer model prediction from panel; add a stack/hist layer first or pass model=")
    n = len(model)
    if model_err is not None:
        model_errors = _unpack_errors(model_err, n, name="model_err")
    else:
        source = stack.get("uncertainty") if stack is not None else None
        if source is None and hist is not None and len(hist["values"]) == n:
            source = hist
        model_errors = _layer_errors(source, n, "model_err from the panel") or _count_errors(model, "none")

    own_errors = None  # the layer that data come from
    if data is not None:
        data = _to_float_list(data, name="data")
        if len(data) != n:
            raise ValueError(f"data length ({len(data)}) != model length ({n})")
    elif points is not None:
        data = points["values"]
        if len(data) != n:
            raise ValueError(f"panel data length ({len(data)}) != model length ({n})")
        error_mode = points.get("error_mode") if error_mode is None else error_mode
        own_errors = points
    else:
        raise ValueError("Could not infer observed data from panel; call add_data(...) first or pass data=")
    if data_err is not None:
        data_errors = _unpack_errors(data_err, n, name="data_err")
    else:
        data_errors = _layer_errors(own_errors, n, "data_err from the panel")
    if data_errors is None:
        data_errors = _count_errors(data, (error_mode or "garwood").strip().lower())

    if edges is not None:
        edges, x = _to_float_list(edges, name="edges"), None
    elif x is not None:
        x = _to_float_list(x, name="x")
    elif stack is not None:
        edges = stack["edges"]
    elif points is not None:
        edges, x = points.get("edges"), points.get("x")
    else:
        edges = src._edges_for(n)
    return _Bins(data, *data_errors, model, *model_errors, *_checked_positions(n, edges, x))


def _checked_positions(n: int, edges: Any, x: Any) -> tuple[Any, Any]:
    if edges is not None:
        _check_edges(edges, n)
    elif x is not None and len(x) != n:
        raise ValueError(f"x length ({len(x)}) != values length ({n})")
    return edges, x


def _pad_bars(
    src: Panel,
    values: Any,
    per_bin: Callable[..., float],
    *,
    edges: Sequence[float] | None,
    x: Sequence[float] | None,
    **sources: Any,
) -> tuple[list[float], list[float] | None, list[float] | None]:
    """Compute pad values, edges, and x positions from explicit *values* or by evaluating *per_bin* on each bin."""
    edges, x = _floats(edges, "edges"), _floats(x, "x")
    if values is None:
        bins = _compare(src, edges=edges, x=x, **sources)
        return [per_bin(*numbers) for numbers in zip(*bins[:6])], bins.edges, bins.x
    heights = _to_float_list(values, name="values")
    if edges is None and x is None:
        edges = src._edges_for(len(heights))
    return (heights, *_checked_positions(len(heights), edges, x))


def _share_x_axis(panels: Sequence[dict[str, Any]]) -> None:
    """Link pads in a vertical stack to share one x-axis.

    ``x_title``, categories, brackets, range, and log scale may be configured on the top panel and
    are rendered on the bottom panel.
    """
    if len(panels) < 2:
        return
    top = panels[0].get("x_axis", {})
    shared = ("title", "categories", "label_angle", "label_size", "brackets", "range", "log")
    bottom = dict(panels[-1].get("x_axis", {}))
    bottom.update((key, top[key]) for key in shared if key in top and key not in bottom)
    if bottom:
        panels[-1]["x_axis"] = bottom
    common = {"range": bottom.get("range"), "log": True if bottom.get("log") or top.get("log") else None}
    for panel in panels:
        x_axis = dict(panel.get("x_axis", {}))
        for key, value in _clean_dict(common).items():
            x_axis.setdefault(key, value)
        if x_axis:
            panel["x_axis"] = x_axis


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
            experiment = "none" if header_left is not None else "cms"
        self._meta: dict[str, Any] = _clean_dict(
            {
                "width": _opt(float, width),
                "height": _opt(float, height),
                "experiment": str(experiment),
                "status": status,
                "cms_label": cms_label if cms_label is not None else exp_label,
                "lumi_label": lumi_label if lumi_label is not None else lumi,
                "header_left": header_left,
                "header_right": header_right,
                "extra_lines": _opt(_text_lines, extra_lines),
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
        is_path = isinstance(source, os.PathLike) or (
            isinstance(source, str) and not source.lstrip().startswith("{")
        )
        data = json.loads(Path(source).read_text(encoding="utf-8") if is_path else source)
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
        return self._panels[0] if self._panels else self.panel()

    @property
    def panels(self) -> list[Panel]:
        """List of all panels in this figure."""
        return list(self._panels)

    @property
    def sidebar(self) -> Sidebar:
        """Active right-hand :class:`Sidebar` (lazily created if not yet configured)."""
        if self._sidebar is None:
            self._sidebar = Sidebar(self)
            self._invalidate()
        return self._sidebar

    def sidebar_right(self, width_frac: float = 0.36) -> Sidebar:
        """Attach or configure the right-hand sidebar and return it for chaining."""
        width = float(width_frac)
        self.sidebar.width_frac = width
        return self.sidebar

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
        own_heights = _floats(heights, "heights")
        if own_heights is not None:
            self._panel_heights = own_heights
        self._layout.update(
            _clean_dict(
                {
                    "kind": _opt(str, kind),
                    "heights": _opt(list, own_heights),
                    "rows": _opt(int, rows),
                    "cols": _opt(int, cols),
                    "shared_x": _opt(bool, shared_x),
                    "gap": _opt(float, gap),
                    "col_gap": _opt(float, col_gap),
                    "row_gap": _opt(float, row_gap),
                }
            )
        )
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
        p = Panel(self, **panel_kwargs)
        own_height = _opt(float, height)
        self._raw_spec_override = None
        self._panels.append(p)
        non_inset_count = sum(existing._inset is None for existing in self._panels)
        if own_height is None:
            own_height = 3.0 if non_inset_count == 1 else 1.0
        self._panel_heights.append(own_height)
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
        layout = _clean_dict(
            {
                "kind": "grid",
                "rows": int(rows),
                "cols": int(cols),
                "shared_x": bool(shared_x),
                "gap": _opt(float, gap),
                "col_gap": _opt(float, col_gap),
                "row_gap": _opt(float, row_gap),
                "heights": _floats(heights, "heights"),
            }
        )
        panels = [Panel(self, **{"id": f"r{r}c{c}", **panel_kwargs}) for r in range(rows) for c in range(cols)]
        self._raw_spec_override = None
        self._layout = layout
        self._panels = panels
        self._panel_heights = []
        self._invalidate()
        return list(panels)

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
        p = Panel(self, inset={"parent": self._resolve_panel_index(parent), "rect": r}, **panel_kwargs)
        self._panels.append(p)
        self._invalidate()
        return p

    # ---- Ratio / Significance / Pull pads ----

    def _add_pad(self, name: str, src: Panel, **panel_kwargs: Any) -> Panel:
        """Append a lower pad sharing *src*'s x-axis without a header or legend."""
        pad = self.panel(
            id=name,
            log_x=bool(src._x_axis.get("log")),
            x_range=src._x_axis.get("range"),
            header=False,
            **panel_kwargs,
        )
        return pad.legend(pos="none")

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
        src = self._panels[self._resolve_panel_index(panel)]
        bins = _compare(
            src,
            data=data,
            data_err=data_err,
            model=model,
            model_err=model_err,
            edges=edges,
            x=x,
            error_mode=error_mode,
        )
        pad = self._add_pad(
            "ratio", src, y_title=y_title, y_range=y_range, edges=bins.edges, grid_y=grid_y, height=height
        )
        pad.add_hline(ref_line, color=ref_color, style=ref_style, width=1.2, zorder=1.0)

        # Relative model uncertainty band around ref_line
        if any(err > 0.0 for err in bins.model_lo + bins.model_hi):
            rel_lo = [err / m if m > 0.0 else 0.0 for err, m in zip(bins.model_lo, bins.model)]
            rel_hi = [err / m if m > 0.0 else 0.0 for err, m in zip(bins.model_hi, bins.model)]
            band = {"label": band_label, "color": band_color, "alpha": band_alpha, "zorder": 2.0}
            if bins.edges is not None:
                pad.add_hist(
                    [float(ref_line)] * len(bins.model),
                    edges=bins.edges,
                    errors_lo=rel_lo,
                    errors_hi=rel_hi,
                    draw="none",
                    error_style="hatch" if band_hatch else "band",
                    error_color=band_color,
                    error_hatch=band_hatch,
                    **band,
                )
            else:
                pad.add_band(
                    x=bins.x,
                    y_lo=[max(0.0, ref_line - lo) for lo in rel_lo],
                    y_hi=[ref_line + hi for hi in rel_hi],
                    hatch=band_hatch,
                    **band,
                )

        # Ratio points: empty bins keep their upward Garwood error; bins with zero prediction have no ratio.
        filled = [i for i, m in enumerate(bins.model) if m > 0.0]
        where: dict[str, Any] = {"edges": bins.edges}
        if bins.edges is None:
            where = {"x": [bins.x[i] for i in filled]}
        elif len(filled) < len(bins.model):
            spans = [(bins.edges[i], bins.edges[i + 1]) for i in filled]
            where = {"x": [0.5 * (lo + hi) for lo, hi in spans], "x_err": [0.5 * (hi - lo) for lo, hi in spans]}
        if filled or "edges" in where:
            pad.add_data(
                [bins.data[i] / bins.model[i] for i in filled],
                **where,
                errors_lo=[0.0 if bins.data[i] <= 0.0 else bins.data_lo[i] / bins.model[i] for i in filled],
                errors_hi=[bins.data_hi[i] / bins.model[i] for i in filled],
                error_mode="explicit",
                label="",
                color=data_color,
                marker=marker,
                marker_size=marker_size,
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
        src = self._panels[self._resolve_panel_index(panel)]

        def significance(n: float, _lo: float, _hi: float, m: float, m_lo: float, m_hi: float) -> float:
            return compute_significance(n, m, m_hi if n >= m else m_lo, method=method)

        heights, own_edges, own_x = _pad_bars(
            src, values, significance, data=data, model=model, model_err=model_err, edges=edges, x=x
        )
        pad = self._add_pad(
            "significance", src, y_title=y_title, y_range=y_range, edges=own_edges, grid_y=grid_y, height=height
        )
        for line in ref_lines:
            at_zero = line == 0.0
            pad.add_hline(
                float(line),
                color="#555555" if at_zero else "#999999",
                style="solid" if at_zero else "dotted",
                width=1.0 if at_zero else 0.8,
                zorder=1.0,
            )
        return pad.add_bars(
            heights,
            x=own_x,
            edges=own_edges,
            width_frac=width_frac,
            pos_color=pos_color,
            neg_color=neg_color,
            alpha=alpha,
            edge_color=edge_color,
        )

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
        src = self._panels[self._resolve_panel_index(panel)]

        def pull(n: float, n_lo: float, n_hi: float, m: float, m_lo: float, m_hi: float) -> float:
            sigma = math.hypot(n_lo, m_hi) if n - m >= 0.0 else math.hypot(n_hi, m_lo)
            return (n - m) / sigma if sigma > 0.0 else 0.0

        pulls, own_edges, own_x = _pad_bars(
            src, values, pull, data=data, model=model, model_err=model_err, edges=edges, x=x
        )
        pad = self._add_pad("pull", src, y_title=y_title, y_range=y_range, edges=own_edges, grid_y=grid_y, height=height)
        pad.add_hline(0.0, color="#555555", style="solid", width=1.0, zorder=1.0)
        if style.strip().lower() == "points":
            return pad.add_data(
                pulls,
                edges=own_edges,
                x=own_x,
                errors=[1.0] * len(pulls),
                label="",
                draw_zero_bars=False,
                offscale_arrows=offscale_arrows,
                zorder=4.0,
            )
        return pad.add_bars(
            pulls,
            x=own_x,
            edges=own_edges,
            width_frac=width_frac,
            color=color if (pos_color is None and neg_color is None) else None,
            pos_color=pos_color,
            neg_color=neg_color,
            alpha=alpha,
        )

    # ---- Serialization & Rendering ----

    def to_dict(self) -> dict[str, Any]:
        """Compile this figure into the canonical ``FigureSpec`` JSON-compatible dictionary."""
        if self._raw_spec_override is not None:
            return _normalize(self._raw_spec_override)
        panels = [p._fields() for p in self._panels] or [Panel(self)._fields()]
        if self._layout.get("kind") == "stack_v" and self._layout.get("shared_x", True):
            _share_x_axis([p for p in panels if "inset" not in p])
        spec: dict[str, Any] = {**self._meta, "layout": self._layout}
        if self._sidebar is not None:
            spec["sidebar"] = self._sidebar._fields()
        spec["panels"] = panels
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
            self._rendered = _native_render_figure(json.dumps(self.to_dict(), allow_nan=False))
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
