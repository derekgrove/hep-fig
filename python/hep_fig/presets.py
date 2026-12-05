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
from .builder import DEFAULT_PALETTE, Figure, Panel, _to_float_list

_SIGNAL_COLORS: tuple[str, ...] = ("#D62728", "#2CA02C", "#1F77B4", "#9467BD", "#FF7F0E", "#17BECF")
_SIGNAL_STYLES: tuple[str, ...] = ("dashed", "dotted", "dashdot", "longdash", "solid")


def _add_signals_to_panel(
    panel: Panel,
    signals: Mapping[str, Any] | Sequence[Any] | None,
    edges: Sequence[float] | None = None,
) -> None:
    if not signals:
        return
    if isinstance(signals, Mapping):
        items: list[Any] = [(str(k), v) for k, v in signals.items()]
    else:
        items = list(signals)

    for idx, entry in enumerate(items):
        default_col = _SIGNAL_COLORS[idx % len(_SIGNAL_COLORS)]
        default_style = _SIGNAL_STYLES[idx % len(_SIGNAL_STYLES)]
        if isinstance(entry, Mapping):
            panel.add_signal(
                str(entry.get("label", f"Signal {idx + 1}")),
                entry["values"],
                edges=entry.get("edges", edges),
                color=entry.get("color", default_col),
                style=str(entry.get("style", default_style)),
                width=float(entry.get("width", 2.2)),
                alpha=entry.get("alpha"),
                draw=str(entry.get("draw", "step")),
                hatch=entry.get("hatch"),
                zorder=float(entry.get("zorder", 6.0 + 0.1 * idx)),
            )
        elif isinstance(entry, (list, tuple)) and 2 <= len(entry) <= 4:
            lbl = str(entry[0])
            vals = entry[1]
            col = str(entry[2]) if len(entry) >= 3 and entry[2] is not None else default_col
            sty = str(entry[3]) if len(entry) >= 4 and entry[3] is not None else default_style
            panel.add_signal(
                lbl,
                vals,
                edges=edges,
                color=col,
                style=sty,
                width=2.2,
                zorder=6.0 + 0.1 * idx,
            )
        else:
            raise TypeError(
                "signals entries must be (label, values[, color[, style]]) tuples or dicts"
            )


def _add_brackets_to_panel(
    panel: Panel,
    brackets: Sequence[Any] | None,
) -> None:
    if not brackets:
        return
    for tier in brackets:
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
    fig = Figure(
        experiment=experiment,
        status=status,
        lumi=lumi,
        lumi_label=lumi_label,
        extra_lines=extra_lines,
        suptitle=suptitle,
        width=width,
        height=height,
    )
    main = fig.panel(
        id="main",
        x_title=x_title,
        y_title=y_title,
        x_range=x_range,
        y_range=y_range,
        log_x=log_x,
        log_y=log_y,
        edges=edges,
    )
    stack_handle = main.add_stack(backgrounds, edges=edges, colors=bkg_colors)
    if bkg_err is not None:
        stack_handle.set_uncertainty(
            bkg_err,
            label=bkg_err_label,
            color=bkg_err_color,
            hatch=bkg_err_hatch,
        )

    _add_signals_to_panel(main, signals, edges=edges)

    if data is not None:
        if data_err is not None:
            from .builder import _unpack_errors  # pylint: disable=import-outside-toplevel

            d_vals = _to_float_list(data, name="data")
            d_lo, d_hi = _unpack_errors(data_err, len(d_vals), name="data_err")
            main.add_data(
                d_vals,
                edges=edges,
                errors_lo=d_lo,
                errors_hi=d_hi,
                error_mode="explicit",
                label=data_label,
            )
        else:
            main.add_data(
                data,
                edges=edges,
                error_mode=error_mode,
                label=data_label,
            )

    main.legend(
        pos=legend_pos,
        ncol=legend_ncol,
        title=legend_title,
        size=legend_size,
        frame=legend_frame,
    )

    if data is not None:
        if ratio:
            fig.add_ratio_pad(
                y_title=ratio_title,
                y_range=ratio_range,
                offscale_arrows=offscale_arrows,
                band_hatch=bkg_err_hatch,
            )
        if significance:
            fig.add_significance_pad(
                y_title=significance_title,
                y_range=significance_range,
                method=significance_method,
            )
        if pull:
            fig.add_pull_pad(
                y_title=pull_title,
                y_range=pull_range,
            )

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

    auto_width = width
    if auto_width is None and n_bins > 15:
        auto_width = max(950.0, min(1600.0, 220.0 + 26.0 * n_bins))

    fig = Figure(
        experiment=experiment,
        status=status,
        lumi=lumi,
        lumi_label=lumi_label,
        extra_lines=extra_lines,
        suptitle=suptitle,
        width=auto_width,
        height=height,
    )
    main = fig.panel(
        id="main",
        y_title=y_title,
        y_range=y_range,
        log_y=log_y,
    )
    main.set_x_categories(cats, angle=label_angle, size=label_size)
    _add_brackets_to_panel(main, brackets)

    stack_handle = main.add_stack(backgrounds, colors=bkg_colors)
    if bkg_err is not None:
        stack_handle.set_uncertainty(
            bkg_err,
            label=bkg_err_label,
            color=bkg_err_color,
            hatch=bkg_err_hatch,
        )
    _add_signals_to_panel(main, signals)

    if data is not None:
        main.add_data(data, error_mode=error_mode, label=data_label)

    main.legend(
        pos=legend_pos,
        ncol=legend_ncol,
        title=legend_title,
        size=legend_size,
        frame=legend_frame,
    )

    bottom_mode = (bottom or "none").strip().lower()
    if data is not None and bottom_mode not in ("none", "off", "false"):
        if bottom_mode in ("ratio", "both"):
            fig.add_ratio_pad(
                y_title=ratio_title,
                y_range=ratio_range,
                offscale_arrows=offscale_arrows,
                band_hatch=bkg_err_hatch,
            )
        if bottom_mode in ("significance", "sig", "both"):
            fig.add_significance_pad(
                y_title=significance_title,
                y_range=significance_range,
                method=significance_method,
            )
        elif bottom_mode == "pull":
            fig.add_pull_pad()
        elif bottom_mode not in ("ratio", "both"):
            raise ValueError(
                f"bottom must be 'ratio', 'significance', 'both', 'pull', or 'none' (got {bottom!r})"
            )

    if dividers:
        for pad in fig.panels:
            for d in dividers:
                pad.add_vline(float(d), color=divider_color, style=divider_style, width=1.1, zorder=9.0)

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
    eff_exp = experiment
    if eff_exp is None:
        eff_exp = "none" if (header_left is not None or suptitle is not None) else "cms"

    fig = Figure(
        experiment=eff_exp,
        status=status,
        lumi=lumi,
        lumi_label=lumi_label,
        header_left=header_left,
        header_right=header_right,
        extra_lines=extra_lines,
        suptitle=suptitle,
        width=width,
        height=height,
    )
    ax = fig.panel(
        id="main",
        x_title=x_title,
        y_title=y_title,
        x_range=x_range,
        y_range=y_range,
        log_x=log_x,
        log_y=log_y,
        grid=grid,
        minor_grid=minor_grid,
    )

    eff_lep_label: str | None = None
    if lep_mass is not None:
        x0 = float(x_range[0]) if x_range is not None else 0.0
        eff_lep_label = lep_label if lep_label is not None else f"LEP2 ({lep_mass:g} GeV)"
        ax.add_vspan(
            x0,
            float(lep_mass),
            color=lep_color,
            alpha=lep_alpha,
            edge_color=lep_edge_color,
            edge_style="dotted",
            text=eff_lep_label,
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
            text_bg="#FFFFFF",
            text_bg_alpha=0.82,
            zorder=2.0,
        )

    if curves:
        for idx, spec in enumerate(curves):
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
            style_key_title,
            obs=True,
            exp=True,
            lep=eff_lep_label,
            lep_color=lep_color,
            lep_alpha=lep_alpha,
        )
        sb.add_legend(
            legend_title,
            panel=0,
            frame=True if legend_frame is None else legend_frame,
            size=legend_size,
        )
        if note is not None:
            sb.add_note(note)
    elif legend_size is not None or legend_frame is not None:
        ax.legend(pos="auto", title=legend_title, frame=legend_frame, size=legend_size)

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

    auto_width = width
    if auto_width is None and len(cats) > 12:
        auto_width = max(920.0, min(1550.0, 220.0 + 30.0 * len(cats)))

    fig = Figure(
        experiment=experiment,
        status=status,
        lumi=lumi,
        lumi_label=lumi_label,
        extra_lines=extra_lines,
        suptitle=suptitle,
        width=auto_width,
        height=height,
    )
    ax = fig.panel(
        id="main",
        y_title=y_title,
        y_range=y_range,
        log_y=log_y,
        grid_y=True,
    )
    ax.set_x_categories(cats, angle=label_angle, size=label_size)
    _add_brackets_to_panel(ax, brackets)

    has_total_edge = bool(total_edge_color) and str(total_edge_color).strip().lower() not in (
        "none",
        "transparent",
    )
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
        ax.add_hist(
            total,
            label=None,
            draw="step",
            color=str(total_edge_color),
            style="solid",
            width=float(total_edge_width),
            zorder=2.1,
        )

    comp_styles = ("solid", "dashed", "dotted", "dashdot", "longdash")
    if isinstance(components, Mapping):
        comp_items: list[Any] = [(str(k), v) for k, v in components.items()]
    else:
        comp_items = list(components)

    for idx, entry in enumerate(comp_items):
        def_col = DEFAULT_PALETTE[idx % len(DEFAULT_PALETTE)]
        def_sty = comp_styles[idx % len(comp_styles)]
        if isinstance(entry, Mapping):
            ax.add_hist(
                entry["values"],
                label=str(entry.get("label", f"Syst {idx + 1}")),
                draw="step",
                color=entry.get("color", def_col),
                style=str(entry.get("style", def_sty)),
                width=float(entry.get("width", 2.0)),
                zorder=4.0 + 0.1 * idx,
            )
        elif isinstance(entry, (list, tuple)) and 2 <= len(entry) <= 4:
            lbl = str(entry[0])
            vals = entry[1]
            col = str(entry[2]) if len(entry) >= 3 and entry[2] is not None else def_col
            sty = str(entry[3]) if len(entry) >= 4 and entry[3] is not None else def_sty
            ax.add_hist(
                vals,
                label=lbl,
                draw="step",
                color=col,
                style=sty,
                width=2.0,
                zorder=4.0 + 0.1 * idx,
            )
        else:
            raise TypeError(
                "components entries must be (label, values[, color[, style]]) tuples or dicts"
            )

    if dividers:
        for d in dividers:
            ax.add_vline(float(d), color=divider_color, style=divider_style, width=1.1, zorder=9.0)

    ax.legend(
        pos=legend_pos,
        ncol=legend_ncol,
        title=legend_title,
        size=legend_size,
        frame=legend_frame,
    )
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
    xs = _to_float_list(x, name="x")
    fig = Figure(
        experiment=experiment,
        status=status,
        lumi=lumi,
        lumi_label=lumi_label,
        extra_lines=extra_lines,
        suptitle=suptitle,
        width=width,
        height=height,
    )
    ax = fig.panel(
        id="main",
        x_title=x_title,
        y_title=y_title,
        x_range=x_range,
        y_range=y_range,
        log_x=log_x,
        log_y=log_y,
    )

    if exp_m2 is not None and exp_p2 is not None:
        ax.add_band(
            xs,
            exp_m2,
            exp_p2,
            label=band_2s_label,
            color=band_2s_color,
            alpha=0.85,
            zorder=1.0,
        )
    ax.add_band(
        xs,
        exp_m1,
        exp_p1,
        label=band_1s_label,
        color=band_1s_color,
        alpha=0.90,
        zorder=2.0,
    )
    ax.add_curve(
        xs,
        exp,
        label=exp_label,
        color="#111111",
        width=2.2,
        style="dashed",
        zorder=5.0,
    )
    if theory is not None:
        if theory_lo is not None and theory_hi is not None:
            ax.add_band(
                xs,
                theory_lo,
                theory_hi,
                color=theory_color,
                alpha=0.22,
                zorder=4.0,
            )
        ax.add_curve(
            xs,
            theory,
            label=theory_label,
            color=theory_color,
            width=2.0,
            style=theory_style,
            zorder=6.0,
        )
    if obs is not None:
        ax.add_curve(
            xs,
            obs,
            label=obs_label,
            color="#000000",
            width=2.4,
            style="solid",
            marker="circle",
            marker_size=0.85,
            zorder=8.0,
        )

    ax.legend(pos=legend_pos, ncol=1, title=legend_title)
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
    fig = Figure(
        experiment=experiment,
        status=status,
        lumi=lumi,
        lumi_label=lumi_label,
        extra_lines=extra_lines,
        suptitle=suptitle,
        width=width,
        height=height,
    )
    ax = fig.panel(
        id="main",
        x_title=x_title,
        y_title=y_title,
        x_range=x_range,
        y_range=y_range,
        log_x=log_x,
        log_y=log_y,
    )
    if values is not None or scatter is not None:
        ax.add_heatmap(
            values,
            x_edges=x_edges,
            y_edges=y_edges,
            scatter=scatter,
            nx=nx,
            ny=ny,
            delaunay_log_z=delaunay_log_z,
            mask_zeros=mask_zeros,
            clip_polygon=clip_polygon,
            rasterize=rasterize,
            annotate=annotate,
            fmt=fmt,
            colorbar=True,
            palette=palette,
            z_title=z_title,
            z_range=z_range,
            log_z=log_z,
            n_levels=n_levels,
            z_levels=z_levels,
            reversed=reversed_colorbar,
            custom_stops=custom_stops,
            zorder=1.0,
        )
    if contour_levels is not None:
        ax.add_contours(
            contour_levels,
            from_heatmap=True,
            labels=contour_labels,
            color=contour_color,
            style=contour_style,
            legend_label=contour_label,
            zorder=8.0,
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
