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
- **Yields report** (:func:`yields_report`) turns the folders of finished runs into one offline HTML page, or one run
  into a static 3D figure.
"""

from __future__ import annotations

import json
import os
from collections.abc import Mapping, Sequence
from typing import Any, Union

from . import presets
from ._engine import (
    RenderedFigure,
    __version__,
    available_experiments,
    available_plots,
    render_json,
    render_workflow,
    run_cli,
    run_command,
    schema_json,
    yields_report_html,
)
from ._histograms import _coerce_histogram
from .builder import (
    DEFAULT_PALETTE,
    Figure,
    Panel,
    PathLike,
    Sidebar,
    StackHandle,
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
    _spec_json,
    cutflow2d,
    impacts,
    limits,
    significance,
    stack,
    tables,
    zscore,
)

Figure.register(RenderedFigure)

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
    "yields_report",
    "zscore",
]

SpecInput = Union[Mapping[str, Any], PathLike, Figure, Any, None]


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
    if isinstance(spec, Figure) and not isinstance(spec, RenderedFigure):
        spec = spec.to_dict()
    fig = render_json(kind, _spec_json(spec, "a dict, Figure, JSON file path, or None", kwargs))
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
    return render("hist", _coerce_histogram(spec, 1), out=out, dpi=dpi, **kwargs)


def hist1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Alias for :func:`hist`: draw a generic 1D histogram."""
    return render("hist", _coerce_histogram(spec, 1), out=out, dpi=dpi, **kwargs)


def hist2d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a generic 2D histogram / heatmap (pre-binned, raw samples, PyROOT ``TH2``, UHI/``uproot``/``hist``, or ``np.histogram2d``)."""
    return render("hist2d", _coerce_histogram(spec, 2), out=out, dpi=dpi, **kwargs)


def points(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a multi-fit expected significance comparison plot (1 to 4 series)."""
    return render("points", spec, out=out, dpi=dpi, **kwargs)


def yields_report(
    runs: PathLike | Sequence[PathLike] | Mapping[str, PathLike],
    *,
    out: PathLike | None = None,
    title: str | None = None,
    contour_open: bool = False,
    limits: bool = True,
    hists: bool = True,
    allow_mismatch: str | None = None,
    theme: str | None = None,
    view: str | None = None,
    show: Mapping[str, str | Sequence[float | None]] | None = None,
    rows: str | None = None,
    columns: str | None = None,
    signal: str | None = None,
    background: str | None = None,
    log_z: bool = False,
    match_z: bool = False,
    yaw: float | None = None,
    pitch: float | None = None,
    dpi: float | None = None,
    return_html: bool = False,
    return_figure: bool = False,
) -> Any:
    """Put finished runs on one offline HTML page, or draw one run as a static 3D figure.

    *runs* is the folder of a run, a list of folders, or a dict from label to folder. ``docs/yields_report.md`` says
    what such a folder holds. *show* picks a part of the bins, e.g. ``{"region": "2ℓ", "met": [300, None]}`` with
    ``None`` for an open end; all other options are the ones of ``hep-fig yields-report``.

    Writes *out* (``.html``, ``.pdf``, ``.png`` or ``.svg``; default ``yields_report.html``) and returns the written
    paths. ``return_html=True`` returns the page as a string instead, ``return_figure=True`` the 3D figure.
    """
    if (out is not None) + return_html + return_figure > 1:
        raise ValueError("choose one of out, return_html and return_figure")
    if isinstance(runs, Mapping):
        args = [f"{label}={os.fspath(folder)}" for label, folder in runs.items()]
    elif isinstance(runs, (str, os.PathLike)):
        args = [os.fspath(runs)]
    else:
        args = [os.fspath(folder) for folder in runs]
    options = {
        "--out": None if out is None else os.fspath(out),
        "--title": title,
        "--allow-mismatch": allow_mismatch,
        "--theme": theme,
        "--view": view,
        "--rows": rows,
        "--columns": columns,
        "--signal": signal,
        "--background": background,
        "--yaw": yaw,
        "--pitch": pitch,
        "--dpi": dpi,
    }
    for name, value in options.items():
        if value is not None:
            args += [name, str(value)]
    for dimension, value in (show or {}).items():
        if not isinstance(value, str):
            low, high = value
            value = ("-inf" if low is None else f"{low:.15g}") + "-" + ("inf" if high is None else f"{high:.15g}")
        args += ["--show", f"{dimension}={value}"]
    flags = {
        "--contour-open": contour_open,
        "--no-limits": not limits,
        "--no-hists": not hists,
        "--log-z": log_z,
        "--match-z": match_z,
    }
    args += [name for name, on in flags.items() if on]

    if return_html:
        return yields_report_html(args)
    if return_figure:
        return render_workflow("yields-report", args)
    return list(run_command(["yields-report", *args]))


def cli(args: Sequence[str]) -> int:
    """Run the ``hep-fig`` CLI in-process with *args* (excluding argv[0]); returns the exit code."""
    return run_cli([str(a) for a in args])
