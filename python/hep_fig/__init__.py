"""hep-fig: analysis-agnostic publication figures for HEP workflows, without ROOT.

Every standard catalogue plot (`brazil`, `nll`, `matrix`, `overlay`, `forest`,
`gof`, `eff`, `roc`, `points`) returns a native :class:`Figure` object that
supports in-memory PNG/PDF/SVG rendering, Jupyter notebook display
(``_repr_png_``), and saving to ``.pdf``, ``.png``, or ``.svg``.

Fit-framework workflows (`stack`, `significance`, `cutflow2d`, `tables`,
`impacts`, `limits`, `zscore`) accept ROOT/JSON/TOML/YAML paths directly and
return the list of written output file paths.
"""

from __future__ import annotations

import json
import os
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any, Union, overload

from ._native import (
    Figure,
    __version__,
    available_experiments,
    available_plots,
    render_json,
    run_cli,
    run_command,
    schema_json,
)

__all__ = [
    "Figure",
    "__version__",
    "available_experiments",
    "available_plots",
    "brazil",
    "cli",
    "cutflow2d",
    "eff",
    "forest",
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
    "points",
    "render",
    "roc",
    "schema",
    "significance",
    "spectrum",
    "stack",
    "tables",
    "zscore",
]

PathLike = Union[str, "os.PathLike[str]"]
SpecInput = Union[Mapping[str, Any], PathLike, None]


def _normalize(obj: Any) -> Any:
    """Recursively convert NumPy arrays/scalars, Paths, and iterables to JSON-safe Python types."""
    if obj is None or isinstance(obj, (bool, int, float, str)):
        return obj
    if isinstance(obj, os.PathLike):
        return os.fspath(obj)
    # Duck-type NumPy / PyTorch / JAX arrays and scalars without requiring numpy as a dependency
    if hasattr(obj, "tolist") and callable(obj.tolist):
        return _normalize(obj.tolist())
    if hasattr(obj, "item") and callable(obj.item) and not isinstance(obj, Mapping):
        return _normalize(obj.item())
    if isinstance(obj, Mapping):
        return {str(k): _normalize(v) for k, v in obj.items()}
    if isinstance(obj, (list, tuple, set)):
        return [_normalize(x) for x in obj]
    return obj


def _to_json_spec(spec: SpecInput, overrides: dict[str, Any]) -> str:
    if isinstance(spec, (str, os.PathLike)):
        data = json.loads(Path(spec).read_text(encoding="utf-8"))
        if not isinstance(data, dict):
            raise ValueError(f"{spec}: expected a JSON object")
    elif isinstance(spec, Mapping):
        data = {str(k): v for k, v in spec.items()}
    elif spec is None:
        data = {}
    else:
        raise TypeError(f"spec must be a dict, JSON file path, or None (got {type(spec).__name__})")
    if overrides:
        if ("experiment" in overrides or "status" in overrides) and "cms_label" not in overrides and "exp_label" not in overrides:
            data.pop("cms_label", None)
            data.pop("exp_label", None)
        data.update(overrides)
    return json.dumps(_normalize(data))


def _append_opt(args: list[str], flag: str, value: Any) -> None:
    if value is None:
        return
    args.extend([flag, os.fspath(value) if isinstance(value, os.PathLike) else str(value)])


def _append_multi(args: list[str], flag: str, value: str | Sequence[str] | None) -> None:
    if value is None:
        return
    if isinstance(value, str):
        args.extend([flag, value])
    else:
        for item in value:
            args.extend([flag, str(item)])


def _append_csv(args: list[str], flag: str, value: str | Sequence[str] | None) -> None:
    if value is None:
        return
    joined = value if isinstance(value, str) else ",".join(str(x) for x in value)
    if joined:
        args.extend([flag, joined])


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
) -> Figure:
    """Render any JSON-driven figure (*brazil*, *nll*, *matrix*, *overlay*, *forest*, *gof*, *eff*, *roc*, *points*).

    Accepts a Python ``dict`` (NumPy arrays supported), a path to a ``.json``
    file, or direct keyword arguments matching ``hep_fig.schema(kind)``.
    If *out* is given, saves the figure immediately before returning it.
    """
    fig = render_json(kind, _to_json_spec(spec, kwargs))
    if out is not None:
        fig.save(os.fspath(out), dpi=dpi)
    return fig


def brazil(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a 1D Brazil-band 95% CL upper-limit plot (±1σ/±2σ bands, expected, observed, theory)."""
    return render("brazil", spec, out=out, dpi=dpi, **kwargs)


def nll(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a 1D profile likelihood / NLL scan (-2 Δ ln L vs. POI with 68% and 95% CL lines)."""
    return render("nll", spec, out=out, dpi=dpi, **kwargs)


def matrix(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a 2D correlation, covariance, or migration matrix heatmap with colour bar."""
    return render("matrix", spec, out=out, dpi=dpi, **kwargs)


def overlay(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a 1D continuous-axis histogram overlay & systematic shape comparison with optional ratio pad."""
    return render("overlay", spec, out=out, dpi=dpi, **kwargs)


def forest(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a horizontal measurement summary / forest plot with inner stat and outer total bars."""
    return render("forest", spec, out=out, dpi=dpi, **kwargs)


def gof(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a goodness-of-fit toy distribution with shaded tail, observed arrow, χ² curve, and p-value."""
    return render("gof", spec, out=out, dpi=dpi, **kwargs)


def eff(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw efficiency / trigger turn-on curves with exact Clopper-Pearson intervals and optional ratio pad."""
    return render("eff", spec, out=out, dpi=dpi, **kwargs)


def roc(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw ROC / classifier performance curves with automatic trapezoidal AUC and working-point markers."""
    return render("roc", spec, out=out, dpi=dpi, **kwargs)


def massfit(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw an invariant-mass fit with component PDFs and lower pull panel."""
    return render("massfit", spec, out=out, dpi=dpi, **kwargs)


def spectrum(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a data spectrum / R_AA plot with vertical stat bars, syst boxes, theory bands, and global norm box."""
    return render("spectrum", spec, out=out, dpi=dpi, **kwargs)


def hist(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a generic 1D histogram (pre-binned or raw samples; step, filled, hatched, bar, points, or stacked)."""
    return render("hist", spec, out=out, dpi=dpi, **kwargs)


def hist1d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Alias for :func:`hist`: draw a generic 1D histogram."""
    return render("hist", spec, out=out, dpi=dpi, **kwargs)


def hist2d(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a generic 2D histogram / Dalitz / phase-space heatmap (colz or box, log-x/y/z, grids, contours)."""
    return render("hist2d", spec, out=out, dpi=dpi, **kwargs)


def points(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Figure:
    """Draw a multi-fit expected significance comparison plot (1 to 4 series)."""
    return render("points", spec, out=out, dpi=dpi, **kwargs)


def stack(
    input: PathLike,
    *,
    groups: PathLike | None = None,
    labels: PathLike | None = None,
    processes: PathLike | None = None,
    fit: str | Sequence[str] | None = None,
    group: str | Sequence[str] | None = None,
    signal: str | Sequence[str] | None = None,
    style: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
) -> list[str]:
    """Render pre/post-fit stacked histograms from ``fitDiagnostics.Test.root`` or ``diagnostics.json``."""
    args = ["stack", os.fspath(input)]
    _append_opt(args, "--groups", groups)
    _append_opt(args, "--labels", labels)
    _append_opt(args, "--processes", processes)
    _append_csv(args, "--fit", fit)
    _append_multi(args, "--group", group)
    _append_multi(args, "--signal", signal)
    _append_opt(args, "--style", style)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return run_command(args)


def significance(
    input: PathLike,
    *,
    processes: PathLike | None = None,
    set: str | Sequence[str] | None = None,
    style: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
) -> list[str]:
    """Render expected discovery significance per signal benchmark."""
    args = ["significance", os.fspath(input)]
    _append_opt(args, "--processes", processes)
    _append_multi(args, "--set", set)
    _append_opt(args, "--style", style)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return run_command(args)


def cutflow2d(
    input: PathLike,
    *,
    groups: PathLike | None = None,
    lumi: float | None = None,
    mode: str | Sequence[str] | None = None,
    group: str | Sequence[str] | None = None,
    signal: str | Sequence[str] | None = None,
    sum_row: str | Sequence[str] | None = None,
    processes: PathLike | None = None,
    style: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
) -> list[str]:
    """Render 2D yield and sensitivity tables (``yield``, ``raw``, ``effective``, ``SoB``, ``SoverSqrtB``, ``Zbi``)."""
    args = ["cutflow2d", os.fspath(input)]
    _append_opt(args, "--groups", groups)
    _append_opt(args, "--lumi", lumi)
    _append_csv(args, "--mode", mode)
    _append_multi(args, "--group", group)
    _append_multi(args, "--signal", signal)
    _append_multi(args, "--sum-row", sum_row)
    _append_opt(args, "--processes", processes)
    _append_opt(args, "--style", style)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return run_command(args)


def tables(
    input: PathLike,
    *,
    tables: PathLike | None = None,
    labels: PathLike | None = None,
    lumi: float | None = None,
    mode: str | Sequence[str] | None = None,
    signal: str | Sequence[str] | None = None,
    sum_row: str | Sequence[str] | None = None,
    cms_label: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
) -> list[str]:
    """Render styled 2D yield tables with a leading **Sum** column, custom labels, and configurable sum rows."""
    args = ["tables", os.fspath(input)]
    _append_opt(args, "--tables", tables)
    _append_opt(args, "--labels", labels)
    _append_opt(args, "--lumi", lumi)
    _append_csv(args, "--mode", mode)
    _append_multi(args, "--signal", signal)
    _append_multi(args, "--sum-row", sum_row)
    _append_opt(args, "--cms-label", cms_label)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return run_command(args)


def impacts(
    input: PathLike,
    *,
    style: str | None = None,
    translate: PathLike | None = None,
    datacard: PathLike | None = None,
    group: str | Sequence[str] | None = None,
    pulls: bool = False,
    sort: str | None = None,
    per_page: int | None = None,
    poi: str | None = None,
    cms_label: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    relative: bool = False,
    blind: bool = False,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
) -> list[str]:
    """Render nuisance impacts and pulls (Combine ``plotImpacts.py`` layout or ``style="custom"``)."""
    args = ["impacts", os.fspath(input)]
    _append_opt(args, "--style", style)
    _append_opt(args, "--translate", translate)
    _append_opt(args, "--datacard", datacard)
    _append_multi(args, "--group", group)
    if pulls:
        args.append("--pulls")
    _append_opt(args, "--sort", sort)
    _append_opt(args, "--per-page", per_page)
    _append_opt(args, "--poi", poi)
    _append_opt(args, "--cms-label", cms_label)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    if relative:
        args.append("--relative")
    if blind:
        args.append("--blind")
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return run_command(args)


def limits(
    input: PathLike,
    *,
    xsec: PathLike | None = None,
    x_title: str | None = None,
    y_title: str | None = None,
    dm_title: str | None = None,
    z_title: str | None = None,
    cms_label: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    lumi_label: str | None = None,
    palette: str | None = None,
    n_levels: int | None = None,
    rasterize: str | bool | None = None,
    style: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
) -> list[str]:
    """Render 2D mass-plane 95% CL exclusion limits (``can_MC`` and ``can_dM``)."""
    args = ["limits", os.fspath(input)]
    _append_opt(args, "--xsec", xsec)
    _append_opt(args, "--x-title", x_title)
    _append_opt(args, "--y-title", y_title)
    _append_opt(args, "--dm-title", dm_title)
    _append_opt(args, "--z-title", z_title)
    _append_opt(args, "--cms-label", cms_label)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--lumi-label", lumi_label)
    _append_opt(args, "--palette", palette)
    _append_opt(args, "--n-levels", n_levels)
    if rasterize is not None:
        r_val = "true" if rasterize is True else ("false" if rasterize is False else str(rasterize))
        _append_opt(args, "--rasterize", r_val)
    _append_opt(args, "--style", style)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return run_command(args)


def zscore(
    input: PathLike,
    *,
    hist: str | Sequence[str] | None = None,
    style: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
) -> list[str]:
    """Render post-fit z-score (pull) distributions from top-level ``TH1`` histograms in a ROOT file."""
    args = ["zscore", os.fspath(input)]
    _append_multi(args, "--hist", hist)
    _append_opt(args, "--style", style)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return run_command(args)


def cli(args: Sequence[str]) -> int:
    """Run the ``hep-fig`` CLI in-process with *args* (excluding argv[0]); returns the exit code."""
    return run_cli([str(a) for a in args])
