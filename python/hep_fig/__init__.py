"""hep-fig: analysis-agnostic publication figures for HEP workflows, without ROOT.

Style C Hybrid Python API
-------------------------
- **1-line presets** (:func:`data_mc`, :func:`sr_summary`, :func:`exclusion_overlay`,
  :func:`syst_breakdown`, :func:`brazil_plot`, :func:`plane2d_plot`) return a full,
  customizable :class:`Figure` builder compiling to the declarative Scene IR.
- **Fluent builder** (:class:`Figure`, :class:`Panel`, :class:`StackHandle`, :class:`Sidebar`)
  composes arbitrary multi-pad stacks, grids, insets, secondary axes, and sidebars, and exports
  to ``.pdf``, ``.png``, ``.svg``, Jupyter ``_repr_png_``, or ``.to_json()`` for CLI use.
- **Classic catalogue renderers** (:func:`brazil`, :func:`nll`, :func:`matrix`, :func:`overlay`,
  :func:`forest`, :func:`gof`, :func:`eff`, :func:`roc`, :func:`massfit`, :func:`spectrum`,
  :func:`hist`, :func:`hist2d`, :func:`points`) return a :class:`RenderedFigure` (virtually
  registered as a :class:`Figure`).
- **KU Combine/ROOT workflows** (:mod:`hep_fig.presets.ku` and top-level aliases :func:`stack`,
  :func:`tables`, :func:`cutflow2d`, :func:`impacts`, :func:`limits`, :func:`significance`,
  :func:`zscore`) accept ROOT/JSON/TOML/YAML paths directly.
"""

from __future__ import annotations

import json
import math
import os
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any, Union, overload

from . import presets
from .builder import (
    DEFAULT_PALETTE,
    Figure,
    Panel,
    PathLike,
    Sidebar,
    StackHandle,
    _normalize,
    compute_significance,
    garwood_errors,
)
from .presets import (
    brazil_plot,
    data_mc,
    exclusion_overlay,
    plane2d_plot,
    sr_summary,
    syst_breakdown,
)
from .presets_ku import (
    cutflow2d,
    impacts,
    limits,
    significance,
    stack,
    tables,
    zscore,
)

try:
    from ._native import (
        Figure as RenderedFigure,
        __version__,
        available_experiments,
        available_plots,
        render_json,
        render_workflow,
        run_cli,
        run_command,
        schema_json,
        yields3d_html,
    )

    Figure.register(RenderedFigure)
except ImportError:
    __version__ = "1.3.0-dev"

    class RenderedFigure:  # type: ignore[no-redef]
        """Placeholder when the native Rust extension ``hep_fig._native`` is not built."""

        def __init__(self, *args: Any, **kwargs: Any) -> None:
            raise ImportError(
                "hep_fig._native extension is not built/installed; build with maturin or pip install hep-fig"
            )

    Figure.register(RenderedFigure)

    def _missing_native(*_args: Any, **_kwargs: Any) -> Any:
        raise ImportError(
            "hep_fig._native extension is not built/installed; build with maturin or pip install hep-fig"
        )

    available_experiments = _missing_native  # type: ignore[assignment]
    available_plots = _missing_native  # type: ignore[assignment]
    render_json = _missing_native  # type: ignore[assignment]
    render_workflow = _missing_native  # type: ignore[assignment]
    run_cli = _missing_native  # type: ignore[assignment]
    run_command = _missing_native  # type: ignore[assignment]
    schema_json = _missing_native  # type: ignore[assignment]
    yields3d_html = _missing_native  # type: ignore[assignment]

__all__ = [
    "DEFAULT_PALETTE",
    "Figure",
    "Panel",
    "RenderedFigure",
    "Sidebar",
    "StackHandle",
    "__version__",
    "available_experiments",
    "available_plots",
    "brazil",
    "brazil_plot",
    "cli",
    "compute_significance",
    "curve1d",
    "cutflow2d",
    "data_mc",
    "dist1d",
    "eff",
    "exclusion_overlay",
    "figure",
    "forest",
    "garwood_errors",
    "gof",
    "hist",
    "hist1d",
    "hist2d",
    "impacts",
    "limits",
    "massfit",
    "matrix",
    "nll",
    "overlay",
    "plane2d",
    "plane2d_plot",
    "points",
    "presets",
    "render",
    "render_workflow",
    "roc",
    "schema",
    "significance",
    "spectrum",
    "sr_summary",
    "stack",
    "summary1d",
    "syst_breakdown",
    "table2d",
    "tables",
    "yields3d",
    "yields3d_html",
    "zscore",
]

SpecInput = Union[Mapping[str, Any], PathLike, Figure, Any, None]


def _extract_axis_edges(axis: Any) -> list[float]:
    """Extract strictly increasing bin edges from a UHI / uproot / boost-histogram axis."""
    edges_attr = getattr(axis, "edges", None)
    if edges_attr is not None:
        raw = edges_attr() if callable(edges_attr) else edges_attr
        return [float(x) for x in _normalize(raw)]
    intervals = list(axis)
    if not intervals:
        raise ValueError("histogram axis has no bins")
    first = intervals[0]
    if isinstance(first, (tuple, list)) and len(first) == 2:
        return [float(lo) for lo, _ in intervals] + [float(intervals[-1][1])]
    raise TypeError(f"cannot extract bin edges from axis of type {type(axis).__name__}")


def _extract_hist1d_object(obj: Any) -> dict[str, Any] | None:
    """Convert a PyROOT TH1, UHI 1D PlottableHistogram (uproot/hist), or np.histogram tuple to a dict."""
    # 1. PyROOT TH1 (duck-typed without importing ROOT)
    if (
        hasattr(obj, "GetNbinsX")
        and hasattr(obj, "GetXaxis")
        and hasattr(obj, "GetBinContent")
        and callable(obj.GetNbinsX)
    ):
        dim = int(obj.GetDimension()) if hasattr(obj, "GetDimension") and callable(obj.GetDimension) else 1
        if dim != 1:
            raise ValueError(f"hep_fig.hist expects a 1D histogram (got {dim}D ROOT histogram)")
        nx = int(obj.GetNbinsX())
        xaxis = obj.GetXaxis()
        edges = [float(xaxis.GetBinLowEdge(i)) for i in range(1, nx + 1)] + [float(xaxis.GetBinUpEdge(nx))]
        values = [float(obj.GetBinContent(i)) for i in range(1, nx + 1)]
        out: dict[str, Any] = {"edges": edges, "values": values}
        if hasattr(obj, "GetBinError") and callable(obj.GetBinError):
            errors = [float(obj.GetBinError(i)) for i in range(1, nx + 1)]
            if any(e > 0.0 for e in errors):
                out["errors"] = errors
        x_title = str(xaxis.GetTitle()).strip() if hasattr(xaxis, "GetTitle") else ""
        if x_title:
            out["x_title"] = x_title
        if hasattr(obj, "GetYaxis") and callable(obj.GetYaxis):
            yaxis = obj.GetYaxis()
            y_title = str(yaxis.GetTitle()).strip() if hasattr(yaxis, "GetTitle") else ""
            if y_title:
                out["y_title"] = y_title
        return out

    # 2. UHI PlottableHistogram 1D (uproot TH1, hist.Hist, boost_histogram, custom UHI)
    if hasattr(obj, "axes") and hasattr(obj, "values") and callable(obj.values):
        axes = obj.axes
        if len(axes) != 1:
            raise ValueError(f"hep_fig.hist expects a 1D histogram (got {len(axes)}D UHI histogram)")
        edges = _extract_axis_edges(axes[0])
        values = [float(v) for v in _normalize(obj.values())]
        out = {"edges": edges, "values": values}
        if hasattr(obj, "variances") and callable(obj.variances):
            variances = obj.variances()
            if variances is not None:
                errors = [math.sqrt(max(0.0, float(v))) for v in _normalize(variances)]
                if any(e > 0.0 for e in errors):
                    out["errors"] = errors
        x_label = getattr(axes[0], "label", None)
        if isinstance(x_label, str) and x_label.strip():
            out["x_title"] = x_label.strip()
        return out

    # 3. NumPy np.histogram(...) 2-tuple: (counts, edges)
    if isinstance(obj, tuple) and len(obj) == 2:
        raw_vals = _normalize(obj[0])
        raw_edges = _normalize(obj[1])
        if (
            isinstance(raw_vals, list)
            and isinstance(raw_edges, list)
            and len(raw_edges) == len(raw_vals) + 1
            and raw_vals
            and isinstance(raw_vals[0], (int, float))
        ):
            return {
                "edges": [float(e) for e in raw_edges],
                "values": [float(v) for v in raw_vals],
            }
    return None


def _coerce_hist1d_spec(spec: Any) -> Any:
    """Coerce PyROOT TH1, UHI 1D histogram, np.histogram tuple, or list of them into a spec dict."""
    if spec is None or isinstance(spec, (Mapping, Figure, str, os.PathLike)):
        return spec
    extracted = _extract_hist1d_object(spec)
    if extracted is not None:
        return extracted
    if isinstance(spec, list) and spec:
        items: list[dict[str, Any]] = []
        x_title: str | None = None
        y_title: str | None = None
        for entry in spec:
            if isinstance(entry, Mapping):
                items.append({str(k): v for k, v in entry.items()})
                continue
            item = _extract_hist1d_object(entry)
            if item is None:
                return spec
            if x_title is None and "x_title" in item:
                x_title = item.pop("x_title")
            else:
                item.pop("x_title", None)
            if y_title is None and "y_title" in item:
                y_title = item.pop("y_title")
            else:
                item.pop("y_title", None)
            items.append(item)
        combined: dict[str, Any] = {"histograms": items}
        if x_title:
            combined["x_title"] = x_title
        if y_title:
            combined["y_title"] = y_title
        return combined
    return spec


def _coerce_hist2d_spec(spec: Any) -> Any:
    """Coerce PyROOT TH2, UHI 2D PlottableHistogram (uproot/hist), or np.histogram2d tuple to a dict."""
    if spec is None or isinstance(spec, (Mapping, Figure, str, os.PathLike)):
        return spec

    # 1. PyROOT TH2 (duck-typed without importing ROOT)
    if (
        hasattr(spec, "GetNbinsX")
        and hasattr(spec, "GetNbinsY")
        and hasattr(spec, "GetXaxis")
        and hasattr(spec, "GetYaxis")
        and hasattr(spec, "GetBinContent")
        and callable(spec.GetNbinsX)
    ):
        dim = int(spec.GetDimension()) if hasattr(spec, "GetDimension") and callable(spec.GetDimension) else 2
        if dim != 2:
            raise ValueError(f"hep_fig.hist2d expects a 2D histogram (got {dim}D ROOT histogram)")
        nx = int(spec.GetNbinsX())
        ny = int(spec.GetNbinsY())
        xaxis = spec.GetXaxis()
        yaxis = spec.GetYaxis()
        x_edges = [float(xaxis.GetBinLowEdge(i)) for i in range(1, nx + 1)] + [float(xaxis.GetBinUpEdge(nx))]
        y_edges = [float(yaxis.GetBinLowEdge(j)) for j in range(1, ny + 1)] + [float(yaxis.GetBinUpEdge(ny))]
        # hep-fig hist2d expects values[iy][ix] bottom-to-top
        values = [[float(spec.GetBinContent(ix, iy)) for ix in range(1, nx + 1)] for iy in range(1, ny + 1)]
        out: dict[str, Any] = {"x_edges": x_edges, "y_edges": y_edges, "values": values}
        x_title = str(xaxis.GetTitle()).strip() if hasattr(xaxis, "GetTitle") else ""
        y_title = str(yaxis.GetTitle()).strip() if hasattr(yaxis, "GetTitle") else ""
        if x_title:
            out["x_title"] = x_title
        if y_title:
            out["y_title"] = y_title
        if hasattr(spec, "GetZaxis") and callable(spec.GetZaxis):
            zaxis = spec.GetZaxis()
            z_title = str(zaxis.GetTitle()).strip() if hasattr(zaxis, "GetTitle") else ""
            if z_title:
                out["z_title"] = z_title
        return out

    # 2. UHI PlottableHistogram 2D (uproot TH2, hist.Hist, boost_histogram, custom UHI)
    if hasattr(spec, "axes") and hasattr(spec, "values") and callable(spec.values):
        axes = spec.axes
        if len(axes) != 2:
            raise ValueError(f"hep_fig.hist2d expects a 2D histogram (got {len(axes)}D UHI histogram)")
        x_edges = _extract_axis_edges(axes[0])
        y_edges = _extract_axis_edges(axes[1])
        nx = len(x_edges) - 1
        ny = len(y_edges) - 1
        raw = _normalize(spec.values())
        # UHI / uproot / hist store values as [ix][iy]; transpose to hep-fig's [iy][ix]
        values = [[float(raw[ix][iy]) for ix in range(nx)] for iy in range(ny)]
        out = {"x_edges": x_edges, "y_edges": y_edges, "values": values}
        x_label = getattr(axes[0], "label", None)
        y_label = getattr(axes[1], "label", None)
        if isinstance(x_label, str) and x_label.strip():
            out["x_title"] = x_label.strip()
        if isinstance(y_label, str) and y_label.strip():
            out["y_title"] = y_label.strip()
        return out

    # 3. NumPy np.histogram2d(...) 3-tuple: (H, xedges, yedges) where H has shape (nx, ny)
    if isinstance(spec, tuple) and len(spec) == 3:
        raw = _normalize(spec[0])
        x_edges_raw = _normalize(spec[1])
        y_edges_raw = _normalize(spec[2])
        if (
            isinstance(raw, list)
            and isinstance(x_edges_raw, list)
            and isinstance(y_edges_raw, list)
            and len(raw) == len(x_edges_raw) - 1
            and raw
            and isinstance(raw[0], list)
            and len(raw[0]) == len(y_edges_raw) - 1
        ):
            nx = len(x_edges_raw) - 1
            ny = len(y_edges_raw) - 1
            return {
                "x_edges": [float(e) for e in x_edges_raw],
                "y_edges": [float(e) for e in y_edges_raw],
                "values": [[float(raw[ix][iy]) for ix in range(nx)] for iy in range(ny)],
            }
    return spec


def _to_json_spec(spec: SpecInput, overrides: dict[str, Any]) -> str:
    if isinstance(spec, Figure) and not isinstance(spec, RenderedFigure):
        data: dict[str, Any] = spec.to_dict()
    elif isinstance(spec, (str, os.PathLike)):
        data = json.loads(Path(spec).read_text(encoding="utf-8"))
        if not isinstance(data, dict):
            raise ValueError(f"{spec}: expected a JSON object")
    elif isinstance(spec, Mapping):
        data = {str(k): v for k, v in spec.items()}
    elif spec is None:
        data = {}
    else:
        raise TypeError(
            f"spec must be a dict, Figure, JSON file path, or None (got {type(spec).__name__})"
        )
    if overrides:
        if (
            ("experiment" in overrides or "status" in overrides)
            and "cms_label" not in overrides
            and "exp_label" not in overrides
        ):
            data.pop("cms_label", None)
            data.pop("exp_label", None)
        data.update(overrides)
    return json.dumps(_normalize(data))


@overload
def schema(name: str, *, raw: bool = False) -> dict[str, Any] | str: ...


def schema(name: str, *, raw: bool = False) -> dict[str, Any] | str:
    """Return the JSON input schema for *name* (as a ``dict`` by default, or raw JSON string if ``raw=True``)."""
    text = schema_json(name)
    return text if raw else json.loads(text)


def render(
    kind: str,
    spec: SpecInput = None,
    *,
    out: PathLike | None = None,
    dpi: float = 200.0,
    **kwargs: Any,
) -> RenderedFigure:
    """Render any JSON-driven figure (*figure*, *dist1d*, *plane2d*, *curve1d*, *table2d*, *summary1d*, *brazil*, *nll*, *matrix*, *overlay*, *forest*, *gof*, *eff*, *roc*, *hist*, *hist2d*, *points*).

    Accepts a Python ``dict`` (NumPy arrays supported), a :class:`Figure` builder, a path to a
    ``.json`` file, or direct keyword arguments matching ``hep_fig.schema(kind)``.
    If *out* is given, saves the figure immediately before returning it.
    """
    fig = render_json(kind, _to_json_spec(spec, kwargs))
    if out is not None:
        fig.save(os.fspath(out), dpi=dpi)
    return fig


def figure(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a declarative Scene IR ``FigureSpec`` (dict, :class:`Figure`, JSON file path, or kwargs)."""
    return render("figure", spec, out=out, dpi=dpi, **kwargs)


def dist1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 1D binned distribution via the ``dist1d`` semantic archetype."""
    return render("dist1d", spec, out=out, dpi=dpi, **kwargs)


def plane2d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 2D plane / heatmap / contour figure via the ``plane2d`` semantic archetype."""
    return render("plane2d", spec, out=out, dpi=dpi, **kwargs)


def curve1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 1D curve / band / limit figure via the ``curve1d`` semantic archetype."""
    return render("curve1d", spec, out=out, dpi=dpi, **kwargs)


def table2d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 2D matrix / table figure via the ``table2d`` semantic archetype."""
    return render("table2d", spec, out=out, dpi=dpi, **kwargs)


def summary1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 1D horizontal measurement summary / forest figure via the ``summary1d`` semantic archetype."""
    return render("summary1d", spec, out=out, dpi=dpi, **kwargs)


def brazil(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a 1D Brazil-band 95% CL upper-limit plot (±1σ/±2σ bands, expected, observed, theory)."""
    return render("brazil", spec, out=out, dpi=dpi, **kwargs)


def nll(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a 1D profile likelihood / NLL scan (-2 Δ ln L vs. POI with 68% and 95% CL lines)."""
    return render("nll", spec, out=out, dpi=dpi, **kwargs)


def matrix(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a 2D correlation, covariance, or migration matrix heatmap with colour bar."""
    return render("matrix", spec, out=out, dpi=dpi, **kwargs)


def overlay(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a 1D continuous-axis histogram overlay & systematic shape comparison with optional ratio pad."""
    return render("overlay", spec, out=out, dpi=dpi, **kwargs)


def forest(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a horizontal measurement summary / forest plot with inner stat and outer total bars."""
    return render("forest", spec, out=out, dpi=dpi, **kwargs)


def gof(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a goodness-of-fit toy distribution with shaded tail, observed arrow, χ² curve, and p-value."""
    return render("gof", spec, out=out, dpi=dpi, **kwargs)


def eff(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw efficiency / trigger turn-on curves with exact Clopper-Pearson intervals and optional ratio pad."""
    return render("eff", spec, out=out, dpi=dpi, **kwargs)


def roc(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw ROC / classifier performance curves with automatic trapezoidal AUC and working-point markers."""
    return render("roc", spec, out=out, dpi=dpi, **kwargs)


def massfit(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw an invariant-mass fit with component PDFs and lower pull panel."""
    return render("massfit", spec, out=out, dpi=dpi, **kwargs)


def spectrum(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a data spectrum / R_AA plot with vertical stat bars, syst boxes, theory bands, and global norm box."""
    return render("spectrum", spec, out=out, dpi=dpi, **kwargs)


def hist(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a generic 1D histogram (pre-binned, raw samples, PyROOT ``TH1``, UHI/``uproot``/``hist``, or ``np.histogram``)."""
    return render("hist", _coerce_hist1d_spec(spec), out=out, dpi=dpi, **kwargs)


def hist1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Alias for :func:`hist`: draw a generic 1D histogram."""
    return render("hist", _coerce_hist1d_spec(spec), out=out, dpi=dpi, **kwargs)


def hist2d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a generic 2D histogram / heatmap (pre-binned, raw samples, PyROOT ``TH2``, UHI/``uproot``/``hist``, or ``np.histogram2d``)."""
    return render("hist2d", _coerce_hist2d_spec(spec), out=out, dpi=dpi, **kwargs)


def points(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a multi-fit expected significance comparison plot (1 to 4 series)."""
    return render("points", spec, out=out, dpi=dpi, **kwargs)


def yields3d(
    input: PathLike | None = None,
    *,
    era: Mapping[str, PathLike] | Sequence[str] | None = None,
    hists: PathLike | None = None,
    limits: PathLike | None = None,
    compare: PathLike | None = None,
    stitch: Mapping[str, PathLike] | Sequence[str | PathLike] | PathLike | None = None,
    sideband_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
    signal: str | Sequence[str] | None = None,
    signal_select: str | None = None,
    bkg_mode: str | None = None,
    view: str | None = None,
    processes: PathLike | None = None,
    bins: PathLike | None = None,
    region: str | None = None,
    tier: str | None = None,
    x_axis: str | None = None,
    y_axis: str | None = None,
    yaw: float | None = None,
    pitch: float | None = None,
    log_z: bool = False,
    match_z: bool = False,
    embed: bool = False,
    theme: str | None = None,
    lumi: str | float | None = None,
    title: str | None = None,
    subtitle: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    cms_label: str | None = None,
    return_html: bool = False,
    return_figure: bool = False,
) -> Any:
    """Render an interactive Yield Table / 3D / 2D HTML explorer or static side-by-side 3D figure from ``yields.json``.

    Pass ``return_html=True`` to receive the interactive HTML string in memory, ``return_figure=True``
    to receive an in-memory static 3D :class:`RenderedFigure`, or ``out=...`` to write to disk.
    """
    args: list[str] = []
    if input is not None:
        args.append(os.fspath(input))
    if era is not None:
        if isinstance(era, Mapping):
            for era_name, era_path in era.items():
                args.extend(["--era", f"{era_name}={os.fspath(era_path)}"])
        else:
            for item in era:
                args.extend(["--era", str(item)])

    def _opt(flag: str, val: Any) -> None:
        if val is not None:
            args.extend([flag, os.fspath(val) if isinstance(val, os.PathLike) else str(val)])

    _opt("--hists", hists)
    _opt("--limits", limits)
    _opt("--compare", compare)
    if stitch is not None:
        if isinstance(stitch, Mapping):
            for label, page_path in stitch.items():
                args.extend(["--stitch", f"{label}={os.fspath(page_path)}"])
        elif isinstance(stitch, (str, os.PathLike)):
            args.extend(["--stitch", os.fspath(stitch)])
        else:
            for item in stitch:
                args.extend(["--stitch", os.fspath(item) if isinstance(item, os.PathLike) else str(item)])
    _opt("--sideband-label", sideband_label)
    _opt("--out", out)
    _opt("--format", format)
    _opt("--dpi", dpi)
    if signal is not None:
        if isinstance(signal, str):
            args.extend(["--signal", signal])
        else:
            for pat in signal:
                args.extend(["--signal", str(pat)])
    _opt("--signal-select", signal_select)
    _opt("--bkg-mode", bkg_mode)
    _opt("--view", view)
    _opt("--processes", processes)
    _opt("--bins", bins)
    _opt("--region", region)
    _opt("--tier", tier)
    _opt("--x-axis", x_axis)
    _opt("--y-axis", y_axis)
    _opt("--yaw", yaw)
    _opt("--pitch", pitch)
    if log_z:
        args.append("--log-z")
    if match_z:
        args.append("--match-z")
    if embed:
        args.append("--embed")
    _opt("--theme", theme)
    _opt("--lumi", lumi)
    _opt("--title", title)
    _opt("--subtitle", subtitle)
    _opt("--experiment", experiment)
    _opt("--status", status)
    _opt("--cms-label", cms_label)

    if return_html:
        return yields3d_html(args)
    if return_figure:
        return render_workflow("yields3d", args)
    return list(run_command(["yields3d", *args]))


def cli(args: Sequence[str]) -> int:
    """Run the ``hep-fig`` CLI in-process with *args* (excluding argv[0]); returns the exit code."""
    return run_cli([str(a) for a in args])
