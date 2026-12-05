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
    )

    Figure.register(RenderedFigure)
except ImportError:
    __version__ = "1.0.0-dev"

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
    "zscore",
]

SpecInput = Union[Mapping[str, Any], PathLike, Figure, None]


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


def _is_figure_spec(spec: SpecInput, overrides: dict[str, Any]) -> bool:
    if isinstance(spec, Figure) and not isinstance(spec, RenderedFigure):
        return True
    if "panels" in overrides:
        return True
    if isinstance(spec, Mapping) and "panels" in spec:
        return True
    return False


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
    """Render any JSON-driven figure (*figure*, *brazil*, *nll*, *matrix*, *overlay*, *forest*, *gof*, *eff*, *roc*, *hist*, *hist2d*, *points*).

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
    """Render a 1D binned distribution (forwards to ``figure`` if ``panels`` is present, else ``hist``)."""
    kind = "figure" if _is_figure_spec(spec, kwargs) else "hist"
    return render(kind, spec, out=out, dpi=dpi, **kwargs)


def plane2d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 2D plane / heatmap / contour figure (forwards to ``figure`` if ``panels`` is present, else ``hist2d``)."""
    kind = "figure" if _is_figure_spec(spec, kwargs) else "hist2d"
    return render(kind, spec, out=out, dpi=dpi, **kwargs)


def curve1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 1D curve / shape overlay figure (forwards to ``figure`` if ``panels`` is present, else ``overlay``)."""
    kind = "figure" if _is_figure_spec(spec, kwargs) else "overlay"
    return render(kind, spec, out=out, dpi=dpi, **kwargs)


def table2d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 2D matrix / table figure (forwards to ``figure`` if ``panels`` is present, else ``matrix``)."""
    kind = "figure" if _is_figure_spec(spec, kwargs) else "matrix"
    return render(kind, spec, out=out, dpi=dpi, **kwargs)


def summary1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Render a 1D horizontal measurement summary / forest figure (forwards to ``figure`` if ``panels`` is present, else ``forest``)."""
    kind = "figure" if _is_figure_spec(spec, kwargs) else "forest"
    return render(kind, spec, out=out, dpi=dpi, **kwargs)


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
    """Draw a generic 1D histogram (pre-binned or raw samples; step, filled, hatched, bar, points, or stacked)."""
    return render("hist", spec, out=out, dpi=dpi, **kwargs)


def hist1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Alias for :func:`hist`: draw a generic 1D histogram."""
    return render("hist", spec, out=out, dpi=dpi, **kwargs)


def hist2d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a generic 2D histogram / Dalitz / phase-space heatmap (colz or box, log-x/y/z, grids, contours)."""
    return render("hist2d", spec, out=out, dpi=dpi, **kwargs)


def points(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> RenderedFigure:
    """Draw a multi-fit expected significance comparison plot (1 to 4 series)."""
    return render("points", spec, out=out, dpi=dpi, **kwargs)


def cli(args: Sequence[str]) -> int:
    """Run the ``hep-fig`` CLI in-process with *args* (excluding argv[0]); returns the exit code."""
    return run_cli([str(a) for a in args])
