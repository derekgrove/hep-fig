"""Duck-typed converters for PyROOT, uproot, hist, boost-histogram, and NumPy histograms (zero imports)."""

from __future__ import annotations

import math
import os
from collections.abc import Mapping
from typing import Any

from ._convert import _normalize
from .builder import Figure

_TITLES = ("x_title", "y_title", "z_title")


def _has_method(obj: Any, name: str) -> bool:
    return callable(getattr(obj, name, None))


def _check_dimension(expected: int, found: int, kind: str) -> None:
    if found != expected:
        name = "hist" if expected == 1 else "hist2d"
        raise ValueError(f"hep_fig.{name} expects a {expected}D histogram (got {found}D {kind} histogram)")


def _with_bins(edges: list[list[float]], values: Any) -> dict[str, Any]:
    """Build a 1D or 2D histogram spec from *edges* and ``values[ix]`` / ``values[ix][iy]``."""
    if len(edges) == 1:
        return {"edges": edges[0], "values": [float(v) for v in values]}
    nx, ny = len(edges[0]) - 1, len(edges[1]) - 1
    if len(values) != nx or any(len(column) != ny for column in values):
        raise ValueError(f"histogram values must have shape ({nx}, {ny}) to fit the edges")
    # hep-fig expects row-major values[iy][ix] ordered bottom-to-top.
    rows = [[float(column[iy]) for column in values] for iy in range(ny)]
    return {"x_edges": edges[0], "y_edges": edges[1], "values": rows}


def _from_root(obj: Any, dim: int) -> dict[str, Any]:
    """Convert a PyROOT ``TH1`` or ``TH2`` object to a spec dict."""
    _check_dimension(dim, int(obj.GetDimension()) if _has_method(obj, "GetDimension") else dim, "ROOT")
    edges = []
    for letter in "XY"[:dim]:
        n, axis = int(getattr(obj, f"GetNbins{letter}")()), getattr(obj, f"Get{letter}axis")()
        edges.append([float(axis.GetBinLowEdge(i)) for i in range(1, n + 1)] + [float(axis.GetBinUpEdge(n))])
    x_bins = range(1, len(edges[0]))
    if dim == 1:
        out = _with_bins(edges, [obj.GetBinContent(ix) for ix in x_bins])
        if _has_method(obj, "GetBinError"):
            errors = [float(obj.GetBinError(ix)) for ix in x_bins]
            if any(e > 0.0 for e in errors):
                out["errors"] = errors
    else:
        y_bins = range(1, len(edges[1]))
        out = _with_bins(edges, [[obj.GetBinContent(ix, iy) for iy in y_bins] for ix in x_bins])
    for letter, key in zip("XYZ"[: dim + 1], _TITLES):
        axis = getattr(obj, f"Get{letter}axis")() if _has_method(obj, f"Get{letter}axis") else None
        title = str(axis.GetTitle()).strip() if hasattr(axis, "GetTitle") else ""
        if title:
            out[key] = title
    return out


def _uhi_edges(axis: Any) -> list[float]:
    """Extract strictly increasing bin edges from a UHI / uproot / boost-histogram axis."""
    edges = getattr(axis, "edges", None)
    if edges is not None:
        return [float(x) for x in _normalize(edges() if callable(edges) else edges)]
    intervals = list(axis)
    if not intervals:
        raise ValueError("histogram axis has no bins")
    if isinstance(intervals[0], (tuple, list)) and len(intervals[0]) == 2:
        return [float(lo) for lo, _ in intervals] + [float(intervals[-1][1])]
    raise TypeError(f"cannot extract bin edges from axis of type {type(axis).__name__}")


def _from_uhi(obj: Any, dim: int) -> dict[str, Any]:
    """Convert a UHI PlottableHistogram (uproot, hist.Hist, boost_histogram, custom) to a spec dict."""
    axes = obj.axes
    _check_dimension(dim, len(axes), "UHI")
    out = _with_bins([_uhi_edges(axis) for axis in axes], _normalize(obj.values()))
    variances = obj.variances() if dim == 1 and _has_method(obj, "variances") else None
    if variances is not None:
        errors = [math.sqrt(max(0.0, float(v))) for v in _normalize(variances)]
        if any(e > 0.0 for e in errors):
            out["errors"] = errors
    for key, axis in zip(_TITLES, axes):
        label = getattr(axis, "label", None)
        if isinstance(label, str) and label.strip():
            out[key] = label.strip()
    return out


def _from_numpy(obj: tuple[Any, ...]) -> dict[str, Any] | None:
    """Convert a ``np.histogram`` or ``np.histogram2d`` return tuple to a spec dict, or ``None`` otherwise."""
    values, *edges = _normalize(obj)
    if not all(isinstance(array, list) for array in (values, *edges)) or not values:
        return None
    first = values[0]
    if len(edges) == 1:
        is_histogram = isinstance(first, (int, float))
    else:
        is_histogram = isinstance(first, list) and len(first) == len(edges[1]) - 1
    if not is_histogram or len(values) != len(edges[0]) - 1:
        return None
    return _with_bins([[float(e) for e in axis] for axis in edges], values)


def _read_histogram(obj: Any, dim: int) -> dict[str, Any] | None:
    """Convert a *dim*-dimensional histogram object to a spec dict, or return ``None`` if unrecognized."""
    root_methods = ("GetNbinsX", "GetXaxis", "GetBinContent", "GetNbinsY", "GetYaxis")[: 3 if dim == 1 else 5]
    if callable(getattr(obj, "GetNbinsX", None)) and all(hasattr(obj, name) for name in root_methods):
        return _from_root(obj, dim)
    if hasattr(obj, "axes") and _has_method(obj, "values"):
        return _from_uhi(obj, dim)
    if isinstance(obj, tuple) and len(obj) == dim + 1:
        return _from_numpy(obj)
    return None


def _coerce_histogram(spec: Any, dim: int) -> Any:
    """Convert a histogram object (or list of 1D histograms for ``dim=1``) into a spec dict, leaving other inputs unchanged."""
    if spec is None or isinstance(spec, (Mapping, Figure, str, os.PathLike)):
        return spec
    single = _read_histogram(spec, dim)
    if single is not None:
        return single
    if dim != 1 or not isinstance(spec, list) or not spec:
        return spec
    items: list[dict[str, Any]] = []
    titles: dict[str, str] = {}  # the first one found of each
    for entry in spec:
        item = {str(k): v for k, v in entry.items()} if isinstance(entry, Mapping) else _read_histogram(entry, 1)
        if item is None:
            return spec
        if not isinstance(entry, Mapping):
            for key in ("x_title", "y_title"):
                if key in item:
                    titles.setdefault(key, item.pop(key))
        items.append(item)
    return {"histograms": items, **{key: titles[key] for key in ("x_title", "y_title") if key in titles}}
