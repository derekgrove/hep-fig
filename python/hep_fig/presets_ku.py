"""KU / Combine fit-framework preset workflows (``hep_fig.presets.ku``).

This namespace isolates the KU Compressed SUSY / Recursive Jigsaw Combine/ROOT workflows
(`stack`, `tables`, `cutflow2d`, `impacts`, `limits`, `significance`, `points`, `zscore`)
while preserving 100% compatibility with the top-level convenience wrappers in :mod:`hep_fig`.
"""

from __future__ import annotations

import json
import os
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any, Union

from .builder import PathLike, _normalize

SpecInput = Union[Mapping[str, Any], PathLike, None]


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


def _run_native_command(args: list[str]) -> list[str]:
    from ._native import run_command  # pylint: disable=import-outside-toplevel

    return list(run_command(args))


def _render_native_workflow(kind: str, args: list[str]) -> Any:
    from ._native import render_workflow  # pylint: disable=import-outside-toplevel

    return render_workflow(kind, args)


def _dispatch_workflow(args: list[str], *, return_figure: bool) -> Any:
    if return_figure:
        return _render_native_workflow(args[0], args[1:])
    return _run_native_command(args)


def _render_native(kind: str, spec: SpecInput, *, out: PathLike | None, dpi: float, overrides: dict[str, Any]) -> Any:
    from ._native import render_json  # pylint: disable=import-outside-toplevel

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
        if (
            ("experiment" in overrides or "status" in overrides)
            and "cms_label" not in overrides
            and "exp_label" not in overrides
        ):
            data.pop("cms_label", None)
            data.pop("exp_label", None)
        data.update(overrides)
    fig = render_json(kind, json.dumps(_normalize(data)))
    if out is not None:
        fig.save(os.fspath(out), dpi=dpi)
    return fig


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
    preset: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
    return_figure: bool = False,
) -> Any:
    """Render pre/post-fit stacked histograms from ``fitDiagnostics.Test.root`` or ``diagnostics.json``."""
    args = ["stack", os.fspath(input)]
    _append_opt(args, "--groups", groups)
    _append_opt(args, "--labels", labels)
    _append_opt(args, "--processes", processes)
    _append_csv(args, "--fit", fit)
    _append_multi(args, "--group", group)
    _append_multi(args, "--signal", signal)
    _append_opt(args, "--style", style)
    _append_opt(args, "--preset", preset)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return _dispatch_workflow(args, return_figure=return_figure)


def significance(
    input: PathLike,
    *,
    processes: PathLike | None = None,
    set: str | Sequence[str] | None = None,
    style: str | None = None,
    preset: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
    return_figure: bool = False,
) -> Any:
    """Render expected discovery significance per signal benchmark."""
    args = ["significance", os.fspath(input)]
    _append_opt(args, "--processes", processes)
    _append_multi(args, "--set", set)
    _append_opt(args, "--style", style)
    _append_opt(args, "--preset", preset)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return _dispatch_workflow(args, return_figure=return_figure)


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
    preset: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
    return_figure: bool = False,
) -> Any:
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
    _append_opt(args, "--preset", preset)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return _dispatch_workflow(args, return_figure=return_figure)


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
    preset: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
    return_figure: bool = False,
) -> Any:
    """Render styled 2D yield tables with a leading **Sum** column, custom labels, and configurable sum rows."""
    args = ["tables", os.fspath(input)]
    _append_opt(args, "--tables", tables)
    _append_opt(args, "--labels", labels)
    _append_opt(args, "--lumi", lumi)
    _append_csv(args, "--mode", mode)
    _append_multi(args, "--signal", signal)
    _append_multi(args, "--sum-row", sum_row)
    _append_opt(args, "--cms-label", cms_label)
    _append_opt(args, "--preset", preset)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return _dispatch_workflow(args, return_figure=return_figure)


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
    preset: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    relative: bool = False,
    blind: bool = False,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
    return_figure: bool = False,
) -> Any:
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
    _append_opt(args, "--preset", preset)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    if relative:
        args.append("--relative")
    if blind:
        args.append("--blind")
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return _dispatch_workflow(args, return_figure=return_figure)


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
    preset: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
    return_figure: bool = False,
) -> Any:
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
    _append_opt(args, "--preset", preset)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return _dispatch_workflow(args, return_figure=return_figure)


def points(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Any:
    """Draw a multi-fit expected significance comparison plot (1 to 4 series)."""
    return _render_native("points", spec, out=out, dpi=dpi, overrides=kwargs)


def zscore(
    input: PathLike,
    *,
    hist: str | Sequence[str] | None = None,
    style: str | None = None,
    preset: str | None = None,
    experiment: str | None = None,
    status: str | None = None,
    exp_label: str | None = None,
    out: PathLike | None = None,
    format: str | None = None,
    dpi: float | None = None,
    return_figure: bool = False,
) -> Any:
    """Render post-fit z-score (pull) distributions from top-level ``TH1`` histograms in a ROOT file."""
    args = ["zscore", os.fspath(input)]
    _append_multi(args, "--hist", hist)
    _append_opt(args, "--style", style)
    _append_opt(args, "--preset", preset)
    _append_opt(args, "--experiment", experiment)
    _append_opt(args, "--status", status)
    _append_opt(args, "--exp-label", exp_label)
    _append_opt(args, "--out", out)
    _append_opt(args, "--format", format)
    _append_opt(args, "--dpi", dpi)
    return _dispatch_workflow(args, return_figure=return_figure)


__all__ = [
    "cutflow2d",
    "impacts",
    "limits",
    "points",
    "significance",
    "stack",
    "tables",
    "zscore",
]
