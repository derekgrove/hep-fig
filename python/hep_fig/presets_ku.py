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

from ._convert import _normalize
from ._engine import render_json, render_workflow, run_command
from .builder import PathLike

SpecInput = Union[Mapping[str, Any], PathLike, None]

_SWITCHES = {"pulls", "relative", "blind"}
_COMMA_SEPARATED = {"fit", "mode"}
_REPEATED = {"group", "hist", "set", "signal", "sum_row"}


def _option_args(name: str, value: Any) -> list[str]:
    """Command line arguments for one keyword argument."""
    flag = "--" + name.replace("_", "-")
    if name in _SWITCHES:
        return [flag] if value else []
    if value is None:
        return []
    if name in _REPEATED and not isinstance(value, str):
        return [arg for item in value for arg in (flag, str(item))]
    if name in _COMMA_SEPARATED:
        joined = value if isinstance(value, str) else ",".join(str(item) for item in value)
        return [flag, joined] if joined else []
    return [flag, os.fspath(value) if isinstance(value, os.PathLike) else str(value)]


def _run_workflow(command: str, arguments: Mapping[str, Any]) -> Any:
    """Run ``hep-fig <command>`` and return the written paths, or with ``return_figure`` the figure itself.

    *arguments* are the ``locals()`` of a function below: each of its keywords is the option of the same name.
    """
    options = dict(arguments)
    args = [os.fspath(options.pop("input"))]
    return_figure = options.pop("return_figure")
    for name, value in options.items():
        args += _option_args(name, value)
    if return_figure:
        return render_workflow(command, args)
    return list(run_command([command, *args]))


def _spec_json(spec: Any, expected: str, overrides: Mapping[str, Any]) -> str:
    """JSON text of *spec*, a dict or the path of a JSON file, updated with the keyword arguments *overrides*.

    *expected* names the accepted types in the error message.
    """
    if spec is None:
        data = {}
    elif isinstance(spec, (str, os.PathLike)):
        data = json.loads(Path(spec).read_text(encoding="utf-8"))
        if not isinstance(data, dict):
            raise ValueError(f"{spec}: expected a JSON object")
    elif isinstance(spec, Mapping):
        data = {str(k): v for k, v in spec.items()}
    else:
        raise TypeError(f"spec must be {expected} (got {type(spec).__name__})")
    if overrides.keys() & {"experiment", "status"} and not overrides.keys() & {"cms_label", "exp_label"}:
        # The label of the spec belongs to the experiment and status that are being replaced.
        data = {key: value for key, value in data.items() if key not in ("cms_label", "exp_label")}
    return json.dumps(_normalize({**data, **overrides}), allow_nan=False)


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
    return _run_workflow("stack", locals())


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
    return _run_workflow("significance", locals())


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
    return _run_workflow("cutflow2d", locals())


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
    return _run_workflow("tables", locals())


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
    return _run_workflow("impacts", locals())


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
    if isinstance(rasterize, bool):
        rasterize = str(rasterize).lower()
    return _run_workflow("limits", locals())


def points(spec: SpecInput = None, *, out: PathLike | None = None, dpi: float = 200.0, **kwargs: Any) -> Any:
    """Draw a multi-fit expected significance comparison plot (1 to 4 series)."""
    fig = render_json("points", _spec_json(spec, "a dict, JSON file path, or None", kwargs))
    if out is not None:
        fig.save(os.fspath(out), dpi=dpi)
    return fig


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
    return _run_workflow("zscore", locals())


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
