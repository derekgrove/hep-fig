"""Converts user inputs (lists, NumPy arrays, pandas columns, tensors, scalars) to JSON-safe values."""

from __future__ import annotations

import math
import os
from collections.abc import Callable, Iterable, Mapping, Sequence
from typing import Any

_PLAIN = frozenset({type(None), bool, int, float, str})


def _normalize(obj: Any) -> Any:
    """Recursively convert NumPy/PyTorch/JAX arrays, scalars, Paths, and iterables to JSON-safe types.

    Always returns fresh lists and dicts, acting as a deep copy of the input spec.
    """
    if obj is None or isinstance(obj, (bool, int, float, str)):
        return obj
    if isinstance(obj, (list, tuple, set)):
        return [x if type(x) in _PLAIN else _normalize(x) for x in obj]
    if isinstance(obj, os.PathLike):
        return os.fspath(obj)
    if callable(getattr(obj, "tolist", None)):
        plain = obj.tolist()
        # NumPy has no built-in scalar for extended-precision floats (e.g. longdouble) and returns self.
        return float(plain) if type(plain) is type(obj) else _normalize(plain)
    if isinstance(obj, Mapping):
        return {str(k): _normalize(v) for k, v in obj.items()}
    if callable(getattr(obj, "item", None)):
        return _normalize(obj.item())
    return obj


def _clean_dict(d: Mapping[str, Any]) -> dict[str, Any]:
    """Return a shallow copy of *d* with all ``None``-valued entries removed."""
    return {k: v for k, v in d.items() if v is not None}


def _opt(convert: Callable[[Any], Any], value: Any) -> Any:
    """Apply *convert* to *value* if it is not ``None``."""
    return None if value is None else convert(value)


def _to_float(x: Any) -> float:
    """Convert a Python or NumPy scalar to a built-in ``float``."""
    return float(_normalize(x))


def _to_float_list(seq: Any, *, name: str = "values") -> list[float]:
    """Convert any 1D sequence or array-like object into a list of floats."""
    norm = _normalize(seq)
    # Iterating over a dict or DataFrame yields keys or column names rather than numeric values.
    is_table = isinstance(norm, Mapping) or getattr(norm, "ndim", 1) != 1
    if is_table or isinstance(norm, (str, bytes)) or not isinstance(norm, Iterable):
        raise TypeError(f"{name} must be a 1D sequence of numbers (got {type(seq).__name__})")
    return [float(item) for item in norm]


def _floats(seq: Any, name: str) -> list[float] | None:
    """Optional variant of :func:`_to_float_list`."""
    return None if seq is None else _to_float_list(seq, name=name)


def _pair(val: Any, name: str) -> list[float] | None:
    """Convert an optional ``(low, high)`` sequence to a 2-element float list."""
    pair = _floats(val, name)
    if pair is not None and len(pair) != 2:
        raise ValueError(f"{name} must contain exactly 2 numbers (got {len(pair)})")
    return pair


def _strings(items: Iterable[Any]) -> list[str]:
    return [str(item) for item in items]


def _text_lines(lines: Sequence[str] | str) -> list[str]:
    """Normalize a single string or sequence of strings into a list of strings."""
    return [lines] if isinstance(lines, str) else _strings(lines)


def _index_edges(n: int) -> list[float]:
    """Return unit bin edges ``[0.0, 1.0, ..., float(n)]``."""
    return [float(i) for i in range(n + 1)]


def _check_edges(edges: Sequence[float], n_bins: int) -> None:
    if len(edges) != n_bins + 1:
        raise ValueError(f"edges must have length {n_bins + 1} for {n_bins} bins (got {len(edges)})")


def _check_lengths(
    layer: str, base_name: str, base: Sequence[float] | None, **arrays: Sequence[float] | None
) -> None:
    """Raise ``ValueError`` if any non-``None`` array in *arrays* differs in length from *base*."""
    for name, array in arrays.items():
        if base is not None and array is not None and len(array) != len(base):
            raise ValueError(f"{layer} {name} length ({len(array)}) != {base_name} length ({len(base)})")


def _unpack_errors(err: Any, n: int, *, name: str = "errors") -> tuple[list[float], list[float]]:
    """Normalize symmetric 1D errors or asymmetric ``(lo, hi)`` error pairs into ``(lo, hi)``."""
    norm = _normalize(err)
    if isinstance(norm, list) and len(norm) == 2 and all(isinstance(side, list) for side in norm):
        lo, hi = (_to_float_list(side, name=f"{name}[{i}]") for i, side in enumerate(norm))
    else:
        lo = _to_float_list(norm, name=name)
        hi = list(lo)
    if len(lo) != n or len(hi) != n:
        raise ValueError(f"{name} length mismatch: expected {n}, got ({len(lo)}, {len(hi)})")
    return lo, hi


def _points(data: Any, dim: int, name: str) -> list[list[float]]:
    """Convert *data* into a list of *dim*-dimensional float coordinate tuples."""
    try:
        return [[_to_float(point[i]) for i in range(dim)] for point in _normalize(data)]
    except IndexError:
        raise ValueError(f"{name} needs {dim} numbers per point") from None


def _grid_cells(rows: Any) -> list[list[float | None]]:
    """Convert a 2D numeric table to floats, replacing missing or non-finite entries with ``None``."""
    grid = []
    for row in _normalize(rows):
        cells = [None if cell is None else float(cell) for cell in row]
        grid.append([None if cell is None or not math.isfinite(cell) else cell for cell in cells])
    if any(len(row) != len(grid[0]) for row in grid):
        raise ValueError(f"2D values must have rows of equal length (got {sorted({len(row) for row in grid})})")
    return grid


def _series_entries(series: Any, names: Sequence[str], error: str) -> list[Mapping[str, Any]]:
    """Normalize ``{label: values}``, ``[(label, values, ...), ...]``, or ``[{"label": ..., "values": ...}, ...]``.

    *names* maps positional tuple fields (the first two are required). Raises ``TypeError(error)``
    on any unrecognized entry.
    """
    if isinstance(series, Mapping):
        return [{"label": str(label), "values": values} for label, values in series.items()]
    entries: list[Mapping[str, Any]] = []
    for entry in series:
        if isinstance(entry, (list, tuple)) and 2 <= len(entry) <= len(names):
            optional = {name: value for name, value in zip(names[2:], entry[2:]) if value is not None}
            entry = {"label": str(entry[0]), "values": entry[1], **optional}
        if not isinstance(entry, Mapping):
            raise TypeError(error)
        entries.append(entry)
    return entries


# ---------------------------------------------------------------------------
# Contours
# ---------------------------------------------------------------------------


def _finite_segments(points: Sequence[list[float]]) -> list[list[list[float]]]:
    """Split a polyline at NaN/Inf points into finite runs."""
    runs: list[list[list[float]]] = [[]]
    for point in points:
        if math.isfinite(point[0]) and math.isfinite(point[1]):
            runs[-1].append(point)
        elif runs[-1]:
            runs.append([])
    segments = [run for run in runs if len(run) >= 2]
    # Keep a trailing single-point run only when no multi-point segments were found.
    return segments or [run for run in runs[-1:] if run]


def _split_finite_polyline(xs: Sequence[float], ys: Sequence[float]) -> list[list[list[float]]]:
    """Split an ``(xs, ys)`` polyline on non-finite (NaN/Inf) entries into valid segments."""
    if len(xs) != len(ys):
        raise ValueError(f"curve x and y must have equal length ({len(xs)} != {len(ys)})")
    return _finite_segments([[float(x), float(y)] for x, y in zip(xs, ys)])


def _is_number(x: Any) -> bool:
    return isinstance(x, (int, float)) and not isinstance(x, bool)


def _line_segments(line: Any, is_xy_pair: bool) -> list[list[list[float]]] | None:
    """Parse one contour line as ``[xs, ys]`` or ``[[x0, y0], ...]``, returning ``None`` if neither.

    A 2x2 nested list is ambiguous; it is treated as two ``[x, y]`` points unless *is_xy_pair* is true.
    """
    if not isinstance(line, list) or not line or not isinstance(line[0], list):
        return None
    first = line[0]
    if len(line) == 2 and isinstance(line[1], list) and (not first or _is_number(first[0])):
        if len(first) != 2 or is_xy_pair:
            return _split_finite_polyline(first, line[1])
    if len(first) == 2 and _is_number(first[0]) and _is_number(first[1]):
        return _finite_segments(_points(line, 2, "contour"))
    return None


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
        if norm.get("segments") is not None:
            return _normalize_contour_segments(norm["segments"])
        if "x" in norm and "y" in norm:
            return _split_finite_polyline(norm["x"], norm["y"])
        raise ValueError("contour mapping must contain 'segments' or ('x', 'y')")
    if not norm:
        return []

    segments = _line_segments(norm, is_xy_pair=isinstance(data, tuple))
    if segments is None:
        segments = []
        for line in norm if isinstance(norm, list) else [norm]:
            part = _line_segments(line, is_xy_pair=False) if line else []
            if part is None:
                raise ValueError(f"unrecognized contour segment shape: {line!r}")
            segments.extend(part)
    return segments
