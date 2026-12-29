"""Style C 1-line preset recipes returning fully customizable :class:`hep_fig.Figure` builders.

Every preset builds a publication-ready Scene IR :class:`~hep_fig.builder.Figure` (with sensible
HEP defaults: collaboration stamp, colourblind-safe palettes, Garwood Poisson errors, hatched
background uncertainty, automatic Data/MC ratio & signed significance pads, or multi-experiment
right sidebars) while returning the full builder so callers can add signals, cut arrows, callouts,
notes, or extra pads without falling off an API cliff.

The KU Combine/ROOT fit-framework workflows are exposed cleanly under ``hep_fig.presets.ku``.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from typing import Any

from . import presets_ku as ku
from ._convert import _series_entries, _to_float_list, _unpack_errors
from .builder import DEFAULT_PALETTE, Figure, Panel

_SIGNAL_COLORS: tuple[str, ...] = ("#D62728", "#2CA02C", "#1F77B4", "#9467BD", "#FF7F0E", "#17BECF")
_SIGNAL_STYLES: tuple[str, ...] = ("dashed", "dotted", "dashdot", "longdash", "solid")
_COMPONENT_STYLES: tuple[str, ...] = ("solid", "dashed", "dotted", "dashdot", "longdash")

_ENTRY_FIELDS = ("label", "values", "color", "style")
_ENTRY_ERROR = "{} entries must be (label, values[, color[, style]]) tuples or dicts"

# Keyword names forwarded verbatim from preset functions to Figure / Panel / add_heatmap.
_FIGURE_FIELDS = (
    "experiment",
    "status",
    "lumi",
    "lumi_label",
    "header_left",
    "header_right",
    "extra_lines",
    "suptitle",
    "width",
    "height",
)
_PANEL_FIELDS = ("x_title", "y_title", "x_range", "y_range", "log_x", "log_y")
_HEATMAP_FIELDS = (
    "x_edges",
    "y_edges",
    "scatter",
    "nx",
    "ny",
    "delaunay_log_z",
    "mask_zeros",
    "clip_polygon",
    "rasterize",
    "annotate",
    "fmt",
    "palette",
    "z_title",
    "z_range",
    "log_z",
    "n_levels",
    "z_levels",
    "custom_stops",
)


def _open_figure(args: Mapping[str, Any], **panel_kwargs: Any) -> tuple[Figure, Panel]:
    """Create a :class:`Figure` and its main panel from a preset's ``locals()`` dict *args*."""
    fig = Figure(**{name: args[name] for name in _FIGURE_FIELDS if name in args})
    axes = {name: args[name] for name in _PANEL_FIELDS if name in args}
    return fig, fig.panel(id="main", **axes, **panel_kwargs)


def _add_legend(panel: Panel, args: Mapping[str, Any]) -> None:
    panel.legend(**{name: args[f"legend_{name}"] for name in ("pos", "ncol", "title", "size", "frame")})


def _add_yields(panel: Panel, args: Mapping[str, Any], edges: Sequence[float] | None = None) -> None:
    """Add stacked backgrounds with optional uncertainty band, signal overlays, and data points."""
    stack = panel.add_stack(args["backgrounds"], edges=edges, colors=args["bkg_colors"])
    if args["bkg_err"] is not None:
        stack.set_uncertainty(
            args["bkg_err"], label=args["bkg_err_label"], color=args["bkg_err_color"], hatch=args["bkg_err_hatch"]
        )
    _add_signals_to_panel(panel, args["signals"], edges=edges)

    data, data_err = args["data"], args.get("data_err")
    if data is None:
        return
    errors: dict[str, Any] = {"error_mode": args["error_mode"]}
    if data_err is not None:
        data = _to_float_list(data, name="data")
        lo, hi = _unpack_errors(data_err, len(data), name="data_err")
        errors = {"errors_lo": lo, "errors_hi": hi}
    panel.add_data(data, edges=edges, label=args["data_label"], **errors)


def _add_pads(fig: Figure, args: Mapping[str, Any], *, ratio: bool, significance: bool, pull: bool) -> None:
    if ratio:
        fig.add_ratio_pad(
            y_title=args["ratio_title"],
            y_range=args["ratio_range"],
            offscale_arrows=args["offscale_arrows"],
            band_hatch=args["bkg_err_hatch"],
        )
    if significance:
        fig.add_significance_pad(
            y_title=args["significance_title"],
            y_range=args["significance_range"],
            method=args["significance_method"],
        )
    if pull:
        fig.add_pull_pad(y_title=args.get("pull_title", "Pull"), y_range=args.get("pull_range", (-3.5, 3.5)))


def _add_dividers(panels: Sequence[Panel], args: Mapping[str, Any]) -> None:
    """Add vertical divider lines between bin groups across all *panels*."""
    positions = [float(x) for x in args["dividers"] or ()]
    for panel in panels:
        for x in positions:
            panel.add_vline(x, color=args["divider_color"], style=args["divider_style"], width=1.1, zorder=9.0)


def _add_signals_to_panel(
    panel: Panel,
    signals: Mapping[str, Any] | Sequence[Any] | None,
    edges: Sequence[float] | None = None,
) -> None:
    for idx, entry in enumerate(_series_entries(signals or (), _ENTRY_FIELDS, _ENTRY_ERROR.format("signals"))):
        panel.add_signal(
            str(entry.get("label", f"Signal {idx + 1}")),
            entry["values"],
            edges=entry.get("edges", edges),
            color=entry.get("color", _SIGNAL_COLORS[idx % len(_SIGNAL_COLORS)]),
            style=str(entry.get("style", _SIGNAL_STYLES[idx % len(_SIGNAL_STYLES)])),
            width=float(entry.get("width", 2.2)),
            alpha=entry.get("alpha"),
            draw=str(entry.get("draw", "step")),
            hatch=entry.get("hatch"),
            zorder=float(entry.get("zorder", 6.0 + 0.1 * idx)),
        )


def _add_brackets_to_panel(
    panel: Panel,
    brackets: Sequence[Any] | None,
) -> None:
    for tier in brackets or ():
        if isinstance(tier, Mapping):
            panel.add_bracket_tier(str(tier.get("caption", "")), tier["spans"])
        elif isinstance(tier, (list, tuple)) and len(tier) == 2:
            panel.add_bracket_tier(str(tier[0]), tier[1])
        else:
            raise TypeError("brackets entries must be (caption, spans) tuples or {caption, spans} dicts")


def data_mc(
    *,
    edges: Sequence[float] | None = None,
    backgrounds: Mapping[str, Any] | Sequence[Any],
    bkg_err: Any = None,
    bkg_err_label: str = "SM unc.",
    bkg_err_hatch: str | None = "/",
    bkg_err_color: str = "#333333",
    bkg_colors: Sequence[str] | Mapping[str, str] | None = None,
    data: Any = None,
    data_label: str = "Data",
    data_err: Any = None,
    error_mode: str = "garwood",
    signals: Mapping[str, Any] | Sequence[Any] | None = None,
    ratio: bool = True,
    ratio_title: str = "Data / Pred.",
    ratio_range: Sequence[float] = (0.0, 2.5),
    offscale_arrows: bool = True,
    significance: bool = False,
    significance_title: str = "Significance",
    significance_range: Sequence[float] = (-3.0, 3.0),
    significance_method: str = "cousins_highland",
    pull: bool = False,
    pull_title: str = "Pull",
    pull_range: Sequence[float] = (-3.5, 3.5),
    x_title: str | None = None,
    y_title: str = "Events / bin",
    x_range: Sequence[float] | None = None,
    y_range: Sequence[float] | None = None,
    log_x: bool = False,
    log_y: bool = False,
    legend_pos: str = "auto",
    legend_ncol: int = 2,
    legend_title: str | None = None,
    legend_size: float | None = None,
    legend_frame: bool | None = None,
    experiment: str = "cms",
    status: str | None = None,
    lumi: str | None = None,
    lumi_label: str | None = None,
    extra_lines: Sequence[str] | str | None = None,
    suptitle: str | None = None,
    width: float | None = None,
    height: float | None = None,
) -> Figure:
    """Create a 1D stacked Data/MC comparison figure with optional ratio, significance, or pull pad.

    Returns a customizable :class:`~hep_fig.builder.Figure` so signals, cut arrows, annotations,
    or extra layers can be attached via ``fig.main.add_*()``.
    """
    args = locals()
    fig, main = _open_figure(args, edges=edges)
    _add_yields(main, args, edges)
    _add_legend(main, args)
    if data is not None:
        _add_pads(fig, args, ratio=ratio, significance=significance, pull=pull)
    return fig


def sr_summary(
    *,
    categories: Sequence[str],
    backgrounds: Mapping[str, Any] | Sequence[Any],
    bkg_err: Any = None,
    bkg_err_label: str = "SM unc.",
    bkg_err_hatch: str | None = "/",
    bkg_err_color: str = "#333333",
    bkg_colors: Sequence[str] | Mapping[str, str] | None = None,
    data: Any = None,
    data_label: str = "Data",
    error_mode: str = "garwood",
    signals: Mapping[str, Any] | Sequence[Any] | None = None,
    brackets: Sequence[Any] | None = None,
    dividers: Sequence[float | int] | None = None,
    divider_style: str = "dashed",
    divider_color: str = "#888888",
    bottom: str | None = "ratio",
    ratio_title: str = "Data / Pred.",
    ratio_range: Sequence[float] = (0.0, 2.5),
    offscale_arrows: bool = True,
    significance_title: str = "Significance",
    significance_range: Sequence[float] = (-3.0, 3.0),
    significance_method: str = "cousins_highland",
    y_title: str = "Events",
    y_range: Sequence[float] | None = None,
    log_y: bool = True,
    label_angle: float = -90.0,
    label_size: float | None = None,
    legend_pos: str = "top-right",
    legend_ncol: int = 2,
    legend_title: str | None = None,
    legend_size: float | None = None,
    legend_frame: bool | None = None,
    experiment: str = "cms",
    status: str | None = None,
    lumi: str | None = None,
    lumi_label: str | None = None,
    extra_lines: Sequence[str] | str | None = None,
    suptitle: str | None = None,
    width: float | None = None,
    height: float | None = None,
) -> Figure:
    """Create a panoramic categorical Signal Region yield summary figure.

    Supports rotated bin labels, multi-tier grouping brackets, vertical region dividers across
    all pads, and ``bottom="ratio" | "significance" | "both" | "pull" | "none"``.
    """
    cats = [str(c) for c in categories]
    n_bins = len(cats)
    if n_bins == 0:
        raise ValueError("sr_summary requires at least one category")
    if width is None and n_bins > 15:
        width = max(950.0, min(1600.0, 220.0 + 26.0 * n_bins))
    args = locals()

    fig, main = _open_figure(args)
    main.set_x_categories(cats, angle=label_angle, size=label_size)
    _add_brackets_to_panel(main, brackets)
    _add_yields(main, args)
    _add_legend(main, args)

    bottom_mode = (bottom or "none").strip().lower()
    if data is not None and bottom_mode not in ("none", "off", "false"):
        if bottom_mode not in ("ratio", "significance", "sig", "both", "pull"):
            raise ValueError(
                f"bottom must be 'ratio', 'significance', 'both', 'pull', or 'none' (got {bottom!r})"
            )
        _add_pads(
            fig,
            args,
            ratio=bottom_mode in ("ratio", "both"),
            significance=bottom_mode in ("significance", "sig", "both"),
            pull=bottom_mode == "pull",
        )
    _add_dividers(fig.panels, args)
    return fig


def exclusion_overlay(
    *,
    x_title: str = "m(#tilde{#chi}_{1}^{#pm}) [GeV]",
    y_title: str = "#Delta m(#tilde{#chi}_{1}^{#pm}, #tilde{#chi}_{1}^{0}) [GeV]",
    x_range: Sequence[float] | None = None,
    y_range: Sequence[float] | None = None,
    log_x: bool = False,
    log_y: bool = False,
    lep_mass: float | None = None,
    lep_label: str | None = None,
    lep_color: str = "#D5D8DC",
    lep_alpha: float = 0.55,
    lep_edge_color: str = "#666666",
    kinematic_wedge: bool = False,
    wedge_slope: float = 1.0,
    wedge_intercept: float = 0.0,
    wedge_side: str = "above",
    wedge_label: str | None = None,
    wedge_hatch: str | None = "/",
    wedge_color: str = "#EAECEE",
    wedge_hatch_color: str = "#B5BCC4",
    sidebar: bool = True,
    sidebar_width_frac: float = 0.36,
    style_key_title: str = "Line Conventions",
    legend_title: str = "Analyses (95% CL)",
    legend_size: float | None = None,
    legend_frame: bool | None = None,
    note: str | None = None,
    curves: Sequence[Mapping[str, Any]] | None = None,
    grid: bool | str = "dotted",
    minor_grid: bool = True,
    experiment: str | None = None,
    status: str | None = None,
    lumi: str | None = None,
    lumi_label: str | None = None,
    header_left: str | None = None,
    header_right: str | None = None,
    extra_lines: Sequence[str] | str | None = None,
    suptitle: str | None = None,
    width: float | None = None,
    height: float | None = None,
) -> Figure:
    """Create a 2D multi-experiment exclusion contour comparison figure with optional right sidebar."""
    if experiment is None:
        experiment = "none" if (header_left is not None or suptitle is not None) else "cms"
    args = locals()
    fig, ax = _open_figure(args, grid=grid, minor_grid=minor_grid)

    if lep_mass is None:
        lep_label = None
    else:
        if lep_label is None:
            lep_label = f"LEP2 ({lep_mass:g} GeV)"
        ax.add_vspan(
            float(x_range[0]) if x_range is not None else 0.0,
            float(lep_mass),
            color=lep_color,
            alpha=lep_alpha,
            edge_color=lep_edge_color,
            edge_style="dotted",
            text=lep_label,
            angle=90.0,
            zorder=1.0,
        )

    if kinematic_wedge:
        ax.add_forbidden_wedge(
            slope=wedge_slope,
            intercept=wedge_intercept,
            side=wedge_side,
            hatch=wedge_hatch,
            color=wedge_color,
            hatch_color=wedge_hatch_color,
            label=wedge_label,
            zorder=2.0,
        )

    for idx, spec in enumerate(curves or ()):
        ax.add_contour_pair(
            str(spec["label"]),
            obs=spec.get("obs"),
            exp=spec.get("exp"),
            color=spec.get("color", DEFAULT_PALETTE[idx % len(DEFAULT_PALETTE)]),
            width=float(spec.get("width", spec.get("lw", 2.2))),
            glow=bool(spec.get("glow", False)),
            glow_alpha=spec.get("glow_alpha"),
            glow_width=spec.get("glow_width"),
            zorder=float(spec.get("zorder", 10.0 + idx)),
        )

    if sidebar:
        sb = fig.sidebar_right(width_frac=sidebar_width_frac)
        sb.add_style_key(
            style_key_title, obs=True, exp=True, lep=lep_label, lep_color=lep_color, lep_alpha=lep_alpha
        )
        sb.add_legend(legend_title, frame=True if legend_frame is None else legend_frame, size=legend_size)
        if note is not None:
            sb.add_note(note)
    elif legend_size is not None or legend_frame is not None:
        ax.legend(title=legend_title, frame=legend_frame, size=legend_size)

    return fig


def syst_breakdown(
    *,
    categories: Sequence[str],
    total: Any,
    components: Mapping[str, Any] | Sequence[Any],
    total_label: str = "Total uncertainty",
    total_color: str = "#D0D4DC",
    total_alpha: float = 0.55,
    total_hatch: str | None = None,
    total_edge_color: str | None = "#000000",
    total_edge_width: float = 1.6,
    dividers: Sequence[float | int] | None = None,
    divider_style: str = "dashed",
    divider_color: str = "#888888",
    brackets: Sequence[Any] | None = None,
    y_title: str = "Relative uncertainty [%]",
    y_range: Sequence[float] | None = None,
    log_y: bool = False,
    label_angle: float = -45.0,
    label_size: float | None = None,
    legend_pos: str = "top-right",
    legend_ncol: int = 2,
    legend_title: str | None = None,
    legend_size: float | None = None,
    legend_frame: bool | None = None,
    experiment: str = "atlas",
    status: str | None = None,
    lumi: str | None = None,
    lumi_label: str | None = None,
    extra_lines: Sequence[str] | str | None = None,
    suptitle: str | None = None,
    width: float | None = None,
    height: float | None = None,
) -> Figure:
    """Create a systematic uncertainty breakdown plot (shaded Total + unstacked component steps)."""
    cats = [str(c) for c in categories]
    if not cats:
        raise ValueError("syst_breakdown requires at least one category")
    if width is None and len(cats) > 12:
        width = max(920.0, min(1550.0, 220.0 + 30.0 * len(cats)))
    args = locals()

    fig, ax = _open_figure(args, grid_y=True)
    ax.set_x_categories(cats, angle=label_angle, size=label_size)
    _add_brackets_to_panel(ax, brackets)

    edge = str(total_edge_color or "none")
    has_total_edge = edge.strip().lower() not in ("none", "transparent")
    ax.add_hist(
        total,
        label=total_label,
        draw="stepfilled",
        color=total_color,
        alpha=total_alpha,
        hatch=total_hatch,
        width=0.0 if has_total_edge else float(total_edge_width),
        zorder=2.0,
    )
    if has_total_edge:
        ax.add_hist(total, color=edge, style="solid", width=float(total_edge_width), zorder=2.1)

    entries = _series_entries(components, _ENTRY_FIELDS, _ENTRY_ERROR.format("components"))
    for idx, entry in enumerate(entries):
        ax.add_hist(
            entry["values"],
            label=str(entry.get("label", f"Syst {idx + 1}")),
            color=entry.get("color", DEFAULT_PALETTE[idx % len(DEFAULT_PALETTE)]),
            style=str(entry.get("style", _COMPONENT_STYLES[idx % len(_COMPONENT_STYLES)])),
            width=float(entry.get("width", 2.0)),
            zorder=4.0 + 0.1 * idx,
        )

    _add_dividers([ax], args)
    _add_legend(ax, args)
    return fig


def brazil_plot(
    *,
    x: Sequence[float],
    exp: Sequence[float],
    exp_m1: Sequence[float],
    exp_p1: Sequence[float],
    exp_m2: Sequence[float] | None = None,
    exp_p2: Sequence[float] | None = None,
    obs: Sequence[float] | None = None,
    theory: Sequence[float] | None = None,
    theory_lo: Sequence[float] | None = None,
    theory_hi: Sequence[float] | None = None,
    x_title: str = "m_{X} [GeV]",
    y_title: str = "95% CL upper limit on #sigma [pb]",
    x_range: Sequence[float] | None = None,
    y_range: Sequence[float] | None = None,
    log_x: bool = False,
    log_y: bool = True,
    band_1s_color: str = "#85D1FB",
    band_2s_color: str = "#FFDF7F",
    band_1s_label: str = "68% expected",
    band_2s_label: str = "95% expected",
    exp_label: str = "Median expected",
    obs_label: str = "Observed",
    theory_label: str = "Theory prediction",
    theory_color: str = "#BD1F01",
    theory_style: str = "solid",
    legend_pos: str = "top-right",
    legend_title: str | None = "95% CL upper limits",
    experiment: str = "cms",
    status: str | None = None,
    lumi: str | None = None,
    lumi_label: str | None = None,
    extra_lines: Sequence[str] | str | None = None,
    suptitle: str | None = None,
    width: float | None = None,
    height: float | None = None,
) -> Figure:
    """Create a customizable 1D Brazil-band 95% CL upper-limit :class:`~hep_fig.builder.Figure`."""
    args = locals()
    xs = _to_float_list(x, name="x")
    fig, ax = _open_figure(args)
    if exp_m2 is not None and exp_p2 is not None:
        ax.add_band(xs, exp_m2, exp_p2, label=band_2s_label, color=band_2s_color, alpha=0.85, zorder=1.0)
    ax.add_band(xs, exp_m1, exp_p1, label=band_1s_label, color=band_1s_color, alpha=0.90, zorder=2.0)
    ax.add_curve(xs, exp, label=exp_label, color="#111111", style="dashed", zorder=5.0)
    if theory is not None:
        if theory_lo is not None and theory_hi is not None:
            ax.add_band(xs, theory_lo, theory_hi, color=theory_color, alpha=0.22, zorder=4.0)
        ax.add_curve(
            xs, theory, label=theory_label, color=theory_color, width=2.0, style=theory_style, zorder=6.0
        )
    if obs is not None:
        ax.add_curve(
            xs, obs, label=obs_label, color="#000000", width=2.4, marker="circle", marker_size=0.85, zorder=8.0
        )
    ax.legend(pos=legend_pos, title=legend_title)
    return fig


def plane2d_plot(
    *,
    values: Sequence[Sequence[float | None]] | None = None,
    x_edges: Sequence[float] | None = None,
    y_edges: Sequence[float] | None = None,
    scatter: Sequence[Sequence[float]] | None = None,
    nx: int | None = None,
    ny: int | None = None,
    delaunay_log_z: bool = False,
    mask_zeros: bool = False,
    clip_polygon: Sequence[Sequence[float]] | None = None,
    contour_levels: Sequence[float] | None = None,
    contour_labels: bool = False,
    contour_color: str = "#111111",
    contour_style: str = "solid",
    contour_label: str | None = None,
    x_title: str | None = None,
    y_title: str | None = None,
    z_title: str | None = None,
    x_range: Sequence[float] | None = None,
    y_range: Sequence[float] | None = None,
    z_range: Sequence[float] | None = None,
    log_x: bool = False,
    log_y: bool = False,
    log_z: bool = True,
    palette: str = "viridis",
    n_levels: int | None = None,
    z_levels: Sequence[float] | None = None,
    reversed_colorbar: bool = False,
    custom_stops: Sequence[Sequence[Any]] | None = None,
    annotate: bool = False,
    fmt: str = ".2g",
    rasterize: str | bool = "auto",
    experiment: str = "cms",
    status: str | None = None,
    lumi: str | None = None,
    lumi_label: str | None = None,
    extra_lines: Sequence[str] | str | None = None,
    suptitle: str | None = None,
    width: float | None = None,
    height: float | None = None,
) -> Figure:
    """Create a customizable 2D mass-plane heatmap + contour + colorbar :class:`~hep_fig.builder.Figure`."""
    args = locals()
    fig, ax = _open_figure(args)
    if values is not None or scatter is not None:
        options = {name: args[name] for name in _HEATMAP_FIELDS}
        ax.add_heatmap(values, **options, colorbar=True, reversed=reversed_colorbar)
    if contour_levels is not None:
        ax.add_contours(
            contour_levels,
            from_heatmap=True,
            labels=contour_labels,
            color=contour_color,
            style=contour_style,
            legend_label=contour_label,
        )
    return fig


__all__ = [
    "brazil_plot",
    "data_mc",
    "exclusion_overlay",
    "ku",
    "plane2d_plot",
    "sr_summary",
    "syst_breakdown",
]
