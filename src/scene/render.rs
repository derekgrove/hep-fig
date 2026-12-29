//! Z-ordered layer painter and composition engine for [`FigureSpec`].

use std::fmt::Write as _;

use crate::plots::cmap::{
    color_index_for, luminance, quantize_colors, resolve_palette_colors, RasterMode,
};
use crate::plots::theme::LabelLoc;
use crate::plots::{
    draw_marker_with_edge, place_unified_legend, AnnotationCoords, LegendObstacles,
    LegendPlacement, LineStyle, Meta, TitleAlign, UnifiedLegend, UnifiedLegendEntry,
};
use crate::render::axis::{
    self, draw_bracket_tiers_styled, pixel as pix, AxisOptions, Divisions, HorizontalAxis, Side,
    TickDir, VerticalAxis,
};
use crate::render::contour::{contour_label_placement, delaunay_to_grid, extract_contours};
use crate::render::pad::{Frame, PadRect};
use crate::render::zaxis::{PaletteAxis, PaletteOptions};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::layout::{
    build_categorical_x_axis, panel_label_loc, solve_layout, x2_top_reserve, PanelLayout,
    SolvedLayout,
};
use super::spec::{
    ArrowTextPos, ColorbarSpec, DataErrorMode, FigureSpec, HistDraw, HistErrorStyle, LayerKind,
    LayoutKind, PanelGridSpec, PanelSpec, SidebarBlock, XErrSpec, YAxisRef,
};

/// Render a complete [`FigureSpec`] into a publication-ready vector [`Canvas`].
pub fn draw(spec: &FigureSpec) -> Result<Canvas, String> {
    if spec.panels.iter().all(|p| p.inset.is_some()) {
        return Err("figure spec requires at least one non-inset main panel".into());
    }
    let layout = solve_layout(spec);
    let mut c = Canvas::new(layout.width, layout.height, layout.pt_per_px);
    c.rect(
        0.0,
        0.0,
        layout.width,
        layout.height,
        Some(Color::WHITE),
        None,
    );

    // 1. Infer data ranges per panel (synchronizing shared_x in StackV).
    let ranges = infer_all_panel_ranges(spec, &layout);

    // Track which panels have their legend claimed by a right sidebar block.
    let mut sidebar_legend_panels: Vec<usize> = Vec::new();
    if let Some(ref sb) = spec.sidebar {
        for blk in &sb.blocks {
            if let SidebarBlock::Legend { panel, .. } = blk {
                sidebar_legend_panels.push(*panel);
            }
        }
    }

    // 2. Render non-inset panels first, then inset panels on top.
    let mut panel_entries: Vec<Vec<UnifiedLegendEntry>> = vec![Vec::new(); spec.panels.len()];
    let mut order: Vec<usize> = (0..spec.panels.len())
        .filter(|&i| spec.panels[i].inset.is_none())
        .collect();
    order.extend((0..spec.panels.len()).filter(|&i| spec.panels[i].inset.is_some()));

    for idx in order {
        let entries = render_panel(
            &mut c,
            spec,
            &layout.panels[idx],
            &ranges[idx],
            sidebar_legend_panels.contains(&idx),
        )?;
        panel_entries[idx] = entries;
    }

    // 3. Render optional right sidebar blocks.
    if let (Some(ref sb), Some(sr)) = (&spec.sidebar, layout.sidebar_rect) {
        render_sidebar(&mut c, spec, sb, sr, layout.fig_pad, &panel_entries);
    }

    // 4. Render figure-level chrome: suptitle, header_left/header_right, footnote.
    render_figure_chrome(&mut c, spec, &layout);

    Ok(c)
}

#[derive(Debug, Clone)]
struct PanelRanges {
    x: (f64, f64),
    y: (f64, f64),
    y2: Option<(f64, f64)>,
    log_x: bool,
    log_y: bool,
}

#[derive(Debug, Clone)]
struct ResolvedHeatmap {
    x_edges: Vec<f64>,
    y_edges: Vec<f64>,
    x_centers: Vec<f64>,
    y_centers: Vec<f64>,
    values: Vec<Vec<f64>>,
}

#[derive(Debug, Clone)]
struct ResolvedColorbar {
    colors: Vec<Color>,
    zmin: f64,
    zmax: f64,
    log_z: bool,
    log_lo: f64,
    log_hi: f64,
    z_levels: Option<Vec<f64>>,
    reversed: bool,
    tick_dir: TickDir,
    title: String,
    ndivz: i32,
}

fn default_edges(n: usize) -> Vec<f64> {
    (0..=n).map(|i| i as f64).collect()
}

fn data_errors(
    values: &[f64],
    elo: Option<&[f64]>,
    ehi: Option<&[f64]>,
    mode: DataErrorMode,
) -> (Vec<f64>, Vec<f64>) {
    let n = values.len();
    match mode {
        DataErrorMode::None => (vec![0.0; n], vec![0.0; n]),
        DataErrorMode::Explicit => (
            elo.map_or_else(|| vec![0.0; n], |v| v.to_vec()),
            ehi.map_or_else(|| vec![0.0; n], |v| v.to_vec()),
        ),
        DataErrorMode::Sqrt => {
            let e: Vec<f64> = values
                .iter()
                .map(|&v| {
                    if v.is_finite() && v > 0.0 {
                        v.sqrt()
                    } else {
                        0.0
                    }
                })
                .collect();
            (e.clone(), e)
        }
        DataErrorMode::Garwood => values.iter().map(|&v| crate::shapes::garwood(v)).unzip(),
    }
}

fn resolve_data_centers_and_widths(
    n: usize,
    edges: Option<&[f64]>,
    x: Option<&[f64]>,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    if let Some(e) = edges {
        if e.len() == n + 1 {
            let centers = e.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
            let lo = e.windows(2).map(|w| 0.5 * (w[1] - w[0]).abs()).collect();
            let hi = e.windows(2).map(|w| 0.5 * (w[1] - w[0]).abs()).collect();
            return (centers, lo, hi);
        }
    }
    if let Some(xv) = x {
        if xv.len() == n {
            let mut hw = vec![0.0; n];
            if n >= 2 {
                for i in 0..n {
                    let d = if i == 0 {
                        (xv[1] - xv[0]).abs()
                    } else if i + 1 == n {
                        (xv[n - 1] - xv[n - 2]).abs()
                    } else {
                        0.5 * ((xv[i] - xv[i - 1]).abs() + (xv[i + 1] - xv[i]).abs())
                    };
                    hw[i] = 0.5 * d;
                }
            }
            return (xv.to_vec(), hw.clone(), hw);
        }
    }
    let centers = (0..n).map(|i| i as f64 + 0.5).collect();
    (centers, vec![0.5; n], vec![0.5; n])
}

#[derive(Default)]
struct Extent {
    min: f64,
    max: f64,
    min_pos: f64,
    any: bool,
    tight: bool,
}

impl Extent {
    fn new() -> Self {
        Self {
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            min_pos: f64::INFINITY,
            any: false,
            tight: false,
        }
    }

    fn push(&mut self, v: f64) {
        if v.is_finite() {
            self.min = self.min.min(v);
            self.max = self.max.max(v);
            if v > 0.0 {
                self.min_pos = self.min_pos.min(v);
            }
            self.any = true;
        }
    }
}

fn infer_panel_raw_ranges(
    spec: &FigureSpec,
    panel: &PanelSpec,
    pl: &PanelLayout,
    sidebar_claims_legend: bool,
) -> (Extent, Extent, Extent, bool) {
    let mut ex = Extent::new();
    let mut ey1 = Extent::new();
    let mut ey2 = Extent::new();
    let mut has_heatmap = false;

    fn push_y(ey1: &mut Extent, ey2: &mut Extent, axis: YAxisRef, v: f64) {
        match axis {
            YAxisRef::Y1 => ey1.push(v),
            YAxisRef::Y2 => ey2.push(v),
        }
    }

    for layer in &panel.layers {
        match &layer.kind {
            LayerKind::HistStack {
                edges,
                series,
                uncertainty,
            } => {
                let n = series.first().map_or(0, |s| s.values.len());
                let e = edges.clone().unwrap_or_else(|| default_edges(n));
                if let (Some(&lo), Some(&hi)) = (e.first(), e.last()) {
                    ex.push(lo);
                    ex.push(hi);
                    ex.tight = true;
                }
                let mut totals = vec![0.0; n];
                for s in series {
                    for (i, &v) in s.values.iter().enumerate() {
                        if v.is_finite() && v > 0.0 {
                            totals[i] += v;
                            ey1.push(v);
                        }
                    }
                }
                ey1.push(0.0);
                for (i, &t) in totals.iter().enumerate() {
                    ey1.push(t);
                    if let Some(ref unc) = uncertainty {
                        if let Some(&eh) = unc.errors_hi.get(i) {
                            ey1.push(t + eh.max(0.0));
                        }
                        if let Some(&el) = unc.errors_lo.get(i) {
                            ey1.push((t - el.max(0.0)).max(0.0));
                        }
                    }
                }
            }
            LayerKind::Hist {
                edges,
                values,
                errors_lo,
                errors_hi,
                axis,
                ..
            } => {
                let n = values.len();
                let e = edges.clone().unwrap_or_else(|| default_edges(n));
                if let (Some(&lo), Some(&hi)) = (e.first(), e.last()) {
                    ex.push(lo);
                    ex.push(hi);
                    ex.tight = true;
                }
                for (i, &v) in values.iter().enumerate() {
                    push_y(&mut ey1, &mut ey2, *axis, v);
                    if let Some(el) = errors_lo.as_ref().and_then(|a| a.get(i)) {
                        push_y(&mut ey1, &mut ey2, *axis, v - el.max(0.0));
                    }
                    if let Some(eh) = errors_hi.as_ref().and_then(|a| a.get(i)) {
                        push_y(&mut ey1, &mut ey2, *axis, v + eh.max(0.0));
                    }
                }
            }
            LayerKind::Data {
                edges,
                x,
                values,
                errors_lo,
                errors_hi,
                error_mode,
                axis,
                ..
            } => {
                let n = values.len();
                if let Some(ref e) = edges {
                    if let (Some(&lo), Some(&hi)) = (e.first(), e.last()) {
                        ex.push(lo);
                        ex.push(hi);
                        ex.tight = true;
                    }
                } else if let Some(ref xv) = x {
                    for &v in xv {
                        ex.push(v);
                    }
                } else if n > 0 {
                    ex.push(0.0);
                    ex.push(n as f64);
                    ex.tight = true;
                }
                let (elo, ehi) = data_errors(
                    values,
                    errors_lo.as_deref(),
                    errors_hi.as_deref(),
                    *error_mode,
                );
                for i in 0..n {
                    let v = values[i];
                    if !v.is_finite() {
                        continue;
                    }
                    push_y(&mut ey1, &mut ey2, *axis, v);
                    if elo[i].is_finite() {
                        push_y(
                            &mut ey1,
                            &mut ey2,
                            *axis,
                            (v - elo[i]).max(if panel.y_axis.log {
                                0.0
                            } else {
                                f64::NEG_INFINITY
                            }),
                        );
                    }
                    if ehi[i].is_finite() {
                        push_y(&mut ey1, &mut ey2, *axis, v + ehi[i]);
                    }
                }
            }
            LayerKind::Curve { segments, axis, .. } => {
                for seg in segments {
                    for &(xv, yv) in seg {
                        ex.push(xv);
                        push_y(&mut ey1, &mut ey2, *axis, yv);
                    }
                }
            }
            LayerKind::Band {
                x,
                y_lo,
                y_hi,
                y,
                x_lo,
                x_hi,
                polygons,
                center_x,
                center_y,
                axis,
                ..
            } => {
                for &v in x {
                    ex.push(v);
                }
                for &v in y_lo.iter().chain(y_hi.iter()) {
                    push_y(&mut ey1, &mut ey2, *axis, v);
                }
                for &v in y {
                    push_y(&mut ey1, &mut ey2, *axis, v);
                }
                for &v in x_lo.iter().chain(x_hi.iter()) {
                    ex.push(v);
                }
                for ring in polygons {
                    for &(xv, yv) in ring {
                        ex.push(xv);
                        push_y(&mut ey1, &mut ey2, *axis, yv);
                    }
                }
                for &v in center_x {
                    ex.push(v);
                }
                for &v in center_y {
                    push_y(&mut ey1, &mut ey2, *axis, v);
                }
            }
            LayerKind::Heatmap {
                x_edges,
                y_edges,
                values,
                scatter,
                ..
            } => {
                has_heatmap = true;
                if !scatter.is_empty() {
                    for &(xv, yv, _) in scatter {
                        ex.push(xv);
                        ey1.push(yv);
                    }
                    ex.tight = true;
                    ey1.tight = true;
                } else if !values.is_empty() {
                    let ny = values.len();
                    let nx = values[0].len();
                    let xe = x_edges.clone().unwrap_or_else(|| default_edges(nx));
                    let ye = y_edges.clone().unwrap_or_else(|| default_edges(ny));
                    if let (Some(&lo), Some(&hi)) = (xe.first(), xe.last()) {
                        ex.push(lo);
                        ex.push(hi);
                        ex.tight = true;
                    }
                    if let (Some(&lo), Some(&hi)) = (ye.first(), ye.last()) {
                        ey1.push(lo);
                        ey1.push(hi);
                        ey1.tight = true;
                    }
                }
            }
            LayerKind::Contours {
                x_centers,
                y_centers,
                ..
            } => {
                if let Some(ref xc) = x_centers {
                    for &v in xc {
                        ex.push(v);
                    }
                }
                if let Some(ref yc) = y_centers {
                    for &v in yc {
                        ey1.push(v);
                    }
                }
            }
            LayerKind::Bars {
                x,
                edges,
                values,
                baseline,
                horizontal,
                axis,
                ..
            } => {
                let n = values.len();
                if *horizontal {
                    ex.push(*baseline);
                    for &v in values {
                        ex.push(v);
                    }
                    if let Some(ref e) = edges {
                        if let (Some(&lo), Some(&hi)) = (e.first(), e.last()) {
                            ey1.push(lo);
                            ey1.push(hi);
                            ey1.tight = true;
                        }
                    } else if let Some(ref yv) = x {
                        for &v in yv {
                            ey1.push(v);
                        }
                    } else if n > 0 {
                        ey1.push(0.0);
                        ey1.push(n as f64);
                        ey1.tight = true;
                    }
                } else {
                    push_y(&mut ey1, &mut ey2, *axis, *baseline);
                    for &v in values {
                        push_y(&mut ey1, &mut ey2, *axis, v);
                    }
                    if let Some(ref e) = edges {
                        if let (Some(&lo), Some(&hi)) = (e.first(), e.last()) {
                            ex.push(lo);
                            ex.push(hi);
                            ex.tight = true;
                        }
                    } else if let Some(ref xv) = x {
                        for &v in xv {
                            ex.push(v);
                        }
                    } else if n > 0 {
                        ex.push(0.0);
                        ex.push(n as f64);
                        ex.tight = true;
                    }
                }
            }
            LayerKind::ErrorRows {
                y_positions,
                values,
                tot_lo,
                tot_hi,
                stat_lo,
                stat_hi,
                ..
            } => {
                let n = values.len();
                if let Some(ref yp) = y_positions {
                    for &v in yp {
                        ey1.push(v);
                    }
                } else if n > 0 {
                    ey1.push(0.0);
                    ey1.push(n as f64);
                    ey1.tight = true;
                }
                for (i, &v) in values.iter().enumerate() {
                    ex.push(v);
                    if let Some(lo) = tot_lo.as_ref().or(stat_lo.as_ref()).and_then(|a| a.get(i)) {
                        ex.push(v - lo.max(0.0));
                    }
                    if let Some(hi) = tot_hi.as_ref().or(stat_hi.as_ref()).and_then(|a| a.get(i)) {
                        ex.push(v + hi.max(0.0));
                    }
                }
            }
            LayerKind::VSpan { x0, x1, .. } => {
                ex.push(*x0);
                ex.push(*x1);
            }
            LayerKind::HSpan { y0, y1, axis, .. } => {
                push_y(&mut ey1, &mut ey2, *axis, *y0);
                push_y(&mut ey1, &mut ey2, *axis, *y1);
            }
            LayerKind::VLine { x, .. } => ex.push(*x),
            LayerKind::HLine { y, axis, .. } => push_y(&mut ey1, &mut ey2, *axis, *y),
            LayerKind::Arrow {
                x1,
                y1,
                x2,
                y2,
                coords,
                ..
            } if *coords == AnnotationCoords::Data => {
                ex.push(*x1);
                ex.push(*x2);
                ey1.push(*y1);
                ey1.push(*y2);
            }
            LayerKind::Arrow { .. } | LayerKind::Annotation { .. } => {}
        }
    }

    // Reserve extra headroom on Y1 when inside-frame header or inside-frame legend is present.
    let has_inside_header = pl.show_header && {
        let loc = panel_label_loc(spec, panel);
        let extra = panel
            .header
            .as_ref()
            .and_then(|h| h.extra_lines.as_ref())
            .unwrap_or(&spec.extra_lines);
        loc.is_inside() || !extra.is_empty()
    };
    let has_inside_legend = !sidebar_claims_legend
        && panel.legend.as_ref().is_none_or(|l| {
            !matches!(
                l.placement,
                LegendPlacement::None | LegendPlacement::OutsideRight
            )
        })
        && panel_has_legend_entries(panel);
    let wants_headroom = !has_heatmap && (has_inside_header || has_inside_legend);
    (ex, ey1, ey2, wants_headroom)
}

fn finalize_x_range(panel: &PanelSpec, ex: &Extent, log_x: bool) -> (f64, f64) {
    if let Some(r) = panel.x_axis.range {
        return if log_x {
            (r.0.max(1e-12), r.1.max(r.0.max(1e-12) * 10.0))
        } else {
            r
        };
    }
    if !panel.x_axis.categories.is_empty() {
        return (0.0, panel.x_axis.categories.len() as f64);
    }
    if !ex.any {
        return if log_x { (1.0, 10.0) } else { (0.0, 1.0) };
    }
    if log_x {
        let lo = if ex.min_pos.is_finite() {
            ex.min_pos
        } else {
            1.0
        };
        let hi = ex.max.max(lo * 10.0);
        if ex.tight {
            (lo, hi)
        } else {
            let span = (hi.log10() - lo.log10()).max(0.5);
            (
                10f64.powf(lo.log10() - 0.04 * span),
                10f64.powf(hi.log10() + 0.04 * span),
            )
        }
    } else if ex.tight && ex.max > ex.min {
        (ex.min, ex.max)
    } else {
        let span = (ex.max - ex.min).abs();
        let pad = if span > 1e-12 { 0.05 * span } else { 0.5 };
        (ex.min - pad, ex.max + pad)
    }
}

fn finalize_y_range(
    explicit: Option<(f64, f64)>,
    categories: &[String],
    ey: &Extent,
    log_y: bool,
    wants_headroom: bool,
) -> (f64, f64) {
    if let Some(r) = explicit {
        return if log_y {
            (r.0.max(1e-12), r.1.max(r.0.max(1e-12) * 10.0))
        } else {
            r
        };
    }
    if !categories.is_empty() {
        return (0.0, categories.len() as f64);
    }
    if !ey.any {
        return if log_y { (0.1, 10.0) } else { (0.0, 1.0) };
    }
    if ey.tight && ey.max > ey.min && !log_y {
        return (ey.min, ey.max);
    }
    if log_y {
        let min_p = if ey.min_pos.is_finite() {
            ey.min_pos
        } else {
            0.1
        };
        let max_p = ey.max.max(min_p * 10.0);
        let lo = (min_p * 0.35).min(0.5 * min_p).max(1e-12);
        let lo_nice = 10f64.powf(lo.log10().floor().min((min_p * 0.5).log10()));
        let lo_eff = if min_p >= 0.5 && lo_nice < 0.05 {
            0.1
        } else {
            lo_nice.max(1e-12)
        };
        let dec = (max_p.log10() - lo_eff.log10()).max(1.0);
        let top_boost = if wants_headroom {
            0.38 * dec + 0.55
        } else {
            0.16 * dec + 0.25
        };
        let hi = 10f64.powf(max_p.log10() + top_boost.clamp(0.4, 2.2));
        (lo_eff, hi)
    } else {
        let lo = if ey.min >= 0.0 {
            0.0
        } else {
            let span = (ey.max - ey.min).max(1e-6);
            ey.min - 0.12 * span
        };
        let span = (ey.max - lo).max(1e-6);
        let top_frac = if wants_headroom { 0.36 } else { 0.12 };
        let hi = ey.max + top_frac * span;
        (lo, hi)
    }
}

fn infer_all_panel_ranges(spec: &FigureSpec, layout: &SolvedLayout) -> Vec<PanelRanges> {
    let mut sidebar_legend_panels = Vec::new();
    if let Some(ref sb) = spec.sidebar {
        for blk in &sb.blocks {
            if let SidebarBlock::Legend { panel, .. } = blk {
                sidebar_legend_panels.push(*panel);
            }
        }
    }

    let mut raw: Vec<(Extent, Extent, Extent, bool)> = Vec::with_capacity(spec.panels.len());
    for (idx, p) in spec.panels.iter().enumerate() {
        raw.push(infer_panel_raw_ranges(
            spec,
            p,
            &layout.panels[idx],
            sidebar_legend_panels.contains(&idx),
        ));
    }

    let mut out: Vec<PanelRanges> = Vec::with_capacity(spec.panels.len());
    for (idx, p) in spec.panels.iter().enumerate() {
        let (ref ex, ref ey1, ref ey2, wants_headroom) = raw[idx];
        let x = finalize_x_range(p, ex, p.x_axis.log);
        let y = finalize_y_range(
            p.y_axis.range,
            &p.y_axis.categories,
            ey1,
            p.y_axis.log,
            wants_headroom,
        );
        let y2 = p
            .y2_axis
            .as_ref()
            .map(|y2s| finalize_y_range(y2s.range, &[], ey2, y2s.log, false));
        out.push(PanelRanges {
            x,
            y,
            y2,
            log_x: p.x_axis.log,
            log_y: p.y_axis.log,
        });
    }

    // Synchronize shared X range across all stacked main panels when `layout.shared_x == true`.
    if spec.layout.kind == LayoutKind::StackV && spec.layout.shared_x {
        let main_ids: Vec<usize> = spec
            .panels
            .iter()
            .enumerate()
            .filter(|(_, p)| p.inset.is_none())
            .map(|(i, _)| i)
            .collect();
        if main_ids.len() > 1 {
            let shared_log_x = main_ids.iter().any(|&i| spec.panels[i].x_axis.log);
            // Prefer explicit x_axis.range (bottom-most first, then top), else categorical count, else union.
            let explicit = main_ids
                .iter()
                .rev()
                .find_map(|&i| spec.panels[i].x_axis.range);
            let cat_len = main_ids.iter().rev().find_map(|&i| {
                (!spec.panels[i].x_axis.categories.is_empty())
                    .then_some(spec.panels[i].x_axis.categories.len())
            });
            let shared_x = if let Some(r) = explicit {
                if shared_log_x {
                    (r.0.max(1e-12), r.1.max(r.0.max(1e-12) * 10.0))
                } else {
                    r
                }
            } else if let Some(nc) = cat_len {
                (0.0, nc as f64)
            } else {
                let mut u = Extent::new();
                for &i in &main_ids {
                    if raw[i].0.any {
                        u.push(raw[i].0.min);
                        u.push(raw[i].0.max);
                        if raw[i].0.min_pos.is_finite() {
                            u.push(raw[i].0.min_pos);
                        }
                        u.tight |= raw[i].0.tight;
                    }
                }
                finalize_x_range(&spec.panels[main_ids[0]], &u, shared_log_x)
            };
            for &i in &main_ids {
                out[i].x = shared_x;
                out[i].log_x = shared_log_x;
            }
        }
    }

    out
}

fn panel_has_legend_entries(panel: &PanelSpec) -> bool {
    if let Some(ref leg) = panel.legend {
        if let Some(ref ents) = leg.entries {
            return !ents.is_empty();
        }
    }
    panel.layers.iter().any(|l| match &l.kind {
        LayerKind::HistStack {
            series,
            uncertainty,
            ..
        } => {
            series.iter().any(|s| !s.label.is_empty())
                || uncertainty.as_ref().is_some_and(|u| !u.label.is_empty())
        }
        LayerKind::Hist { label, .. }
        | LayerKind::Data { label, .. }
        | LayerKind::Curve { label, .. }
        | LayerKind::Band { label, .. }
        | LayerKind::Bars { label, .. }
        | LayerKind::ErrorRows { label, .. }
        | LayerKind::VSpan { label, .. }
        | LayerKind::HSpan { label, .. } => !label.is_empty(),
        LayerKind::Contours { legend_label, .. } => legend_label.is_some(),
        _ => false,
    })
}

fn build_auto_legend_entries(panel: &PanelSpec) -> Vec<UnifiedLegendEntry> {
    let has_stack = panel
        .layers
        .iter()
        .any(|l| matches!(l.kind, LayerKind::HistStack { .. }));
    let mut data_entries = Vec::new();
    let mut stack_entries = Vec::new();
    let mut other_entries = Vec::new();

    for layer in &panel.layers {
        match &layer.kind {
            LayerKind::HistStack {
                series,
                uncertainty,
                ..
            } => {
                // List stacked backgrounds top-to-bottom so legend order matches visual stack order!
                for s in series.iter().rev() {
                    if s.label.is_empty() {
                        continue;
                    }
                    let mut e = UnifiedLegendEntry::fill_entry(&s.label, s.color, s.alpha);
                    if let Some(ref h) = s.hatch {
                        e = e.with_hatch(h, s.line_color.unwrap_or(Color(0.2, 0.2, 0.2)), 0.80);
                    }
                    stack_entries.push(e);
                }
                if let Some(ref u) = uncertainty {
                    if !u.label.is_empty() {
                        let mut e = UnifiedLegendEntry::new(&u.label);
                        if let Some(fc) = u.fill {
                            e = e.with_fill(fc, u.alpha);
                        }
                        if let Some(ref h) = u.hatch {
                            let ha = if u.fill.is_none() && u.alpha > 0.0 {
                                u.alpha.max(0.70)
                            } else {
                                u.alpha
                            };
                            e = e.with_hatch(h, u.color, ha);
                        }
                        stack_entries.push(e);
                    }
                }
            }
            LayerKind::Hist {
                label,
                draw,
                color,
                alpha,
                style,
                width,
                hatch,
                error_style,
                error_color,
                error_hatch,
                ..
            } => {
                if label.is_empty() {
                    continue;
                }
                let mut e = UnifiedLegendEntry::new(label);
                match draw {
                    HistDraw::Step => {
                        if !style.is_none() {
                            e = e.with_line(*color, (*width).max(1.4), *style);
                        }
                    }
                    HistDraw::StepFilled | HistDraw::Bar => {
                        e = e.with_fill(*color, *alpha);
                        if let Some(ref h) = hatch {
                            e = e.with_hatch(h, *color, 0.80);
                        }
                        if !style.is_none() && *width > 0.0 {
                            e = e.with_line(*color, (*width).min(2.0), *style);
                        }
                    }
                    HistDraw::None => {
                        if *error_style == HistErrorStyle::Hatch {
                            e = e.with_hatch(error_hatch, error_color.unwrap_or(*color), 0.80);
                        } else if *error_style == HistErrorStyle::Band {
                            e = e.with_fill(error_color.unwrap_or(*color), 0.30);
                        }
                    }
                }
                other_entries.push(e);
            }
            LayerKind::Data {
                label,
                color,
                marker,
                marker_size,
                marker_edge,
                error_mode,
                ..
            } => {
                if label.is_empty() {
                    continue;
                }
                let mut e = UnifiedLegendEntry::new(label);
                if let Some(m) = marker {
                    e = e.with_marker(*m, (*marker_size).min(1.15), *color);
                }
                if let Some(me) = marker_edge {
                    e = e.with_marker_edge(*me);
                }
                if *error_mode != DataErrorMode::None {
                    e = e.with_error_bar(true);
                }
                if has_stack {
                    data_entries.push(e);
                } else {
                    other_entries.push(e);
                }
            }
            LayerKind::Curve {
                label,
                color,
                width,
                style,
                marker,
                marker_size,
                marker_edge,
                legend_band_lines,
                legend_fill,
                ..
            } => {
                if label.is_empty() {
                    continue;
                }
                let mut e = UnifiedLegendEntry::new(label);
                if let Some((fc, fa)) = legend_fill {
                    e = e.with_fill(*fc, *fa);
                }
                if let Some((bc, bw, bs)) = legend_band_lines {
                    e = e.with_band_lines(*bc, *bw, *bs);
                }
                if !style.is_none() && *width > 0.0 {
                    e = e.with_line(*color, (*width).clamp(1.2, 3.2), *style);
                }
                if let Some(m) = marker {
                    e = e.with_marker(*m, (*marker_size).min(1.1), *color);
                }
                if let Some(me) = marker_edge {
                    e = e.with_marker_edge(*me);
                }
                other_entries.push(e);
            }
            LayerKind::Band {
                label,
                color,
                alpha,
                hatch,
                hatch_color,
                hatch_alpha,
                edge_color,
                edge_style,
                edge_width,
                center_x,
                center_y,
                center_style,
                center_color,
                center_width,
                legend_band_lines,
                ..
            } => {
                if label.is_empty() {
                    continue;
                }
                let mut e = UnifiedLegendEntry::new(label);
                if *alpha > 0.0 {
                    e = e.with_fill(*color, *alpha);
                }
                if let Some(ref h) = hatch {
                    let hc = hatch_color.unwrap_or_else(|| default_hatch_color(*color));
                    e = e.with_hatch(h, hc, *hatch_alpha);
                }
                if let Some(ec) = edge_color {
                    if !edge_style.is_none() && *edge_width > 0.0 && legend_band_lines.is_none() {
                        e = e.with_fill_edge(*ec, (*edge_width).clamp(0.9, 2.4));
                    }
                }
                if let Some((bc, bw, bs)) = legend_band_lines {
                    e = e.with_band_lines(*bc, *bw, *bs);
                }
                if !center_x.is_empty()
                    && !center_y.is_empty()
                    && !center_style.is_none()
                    && *center_width > 0.0
                {
                    let cc = center_color.or(*edge_color).unwrap_or(*color);
                    e = e.with_line(cc, (*center_width).clamp(1.2, 3.0), *center_style);
                }
                other_entries.push(e);
            }
            LayerKind::Contours {
                legend_label,
                color,
                width,
                style,
                ..
            } => {
                if let Some(ref lbl) = legend_label {
                    other_entries.push(UnifiedLegendEntry::line_entry(
                        lbl,
                        *color,
                        (*width).clamp(1.2, 3.0),
                        *style,
                    ));
                }
            }
            LayerKind::Bars {
                label,
                color,
                pos_color,
                alpha,
                hatch,
                edge_color,
                ..
            } => {
                if label.is_empty() {
                    continue;
                }
                let col = pos_color.unwrap_or(*color);
                let mut e = UnifiedLegendEntry::fill_entry(label, col, *alpha);
                if let Some(ref h) = hatch {
                    e = e.with_hatch(h, col, 0.80);
                }
                if let Some(ec) = edge_color {
                    e = e.with_fill_edge(*ec, 1.2);
                }
                other_entries.push(e);
            }
            LayerKind::ErrorRows {
                label,
                color,
                marker,
                marker_size,
                ..
            } => {
                if label.is_empty() {
                    continue;
                }
                let mut e = UnifiedLegendEntry::new(label).with_line(*color, 1.8, LineStyle::Solid);
                if let Some(m) = marker {
                    e = e.with_marker(*m, (*marker_size).min(1.1), *color);
                }
                other_entries.push(e);
            }
            LayerKind::VSpan {
                label,
                color,
                alpha,
                hatch,
                edge_color,
                edge_style,
                ..
            }
            | LayerKind::HSpan {
                label,
                color,
                alpha,
                hatch,
                edge_color,
                edge_style,
                ..
            } => {
                if label.is_empty() {
                    continue;
                }
                let mut e = UnifiedLegendEntry::fill_entry(label, *color, *alpha);
                if let Some(ref h) = hatch {
                    e = e.with_hatch(h, default_hatch_color(*color), 0.80);
                }
                if let Some(ec) = edge_color {
                    if !edge_style.is_none() {
                        e = e.with_fill_edge(*ec, 1.2);
                    }
                }
                other_entries.push(e);
            }
            LayerKind::Heatmap { .. }
            | LayerKind::VLine { .. }
            | LayerKind::HLine { .. }
            | LayerKind::Arrow { .. }
            | LayerKind::Annotation { .. } => {}
        }
    }

    if has_stack {
        let mut out =
            Vec::with_capacity(data_entries.len() + stack_entries.len() + other_entries.len());
        out.extend(data_entries);
        out.extend(stack_entries);
        out.extend(other_entries);
        out
    } else {
        other_entries
    }
}

fn default_hatch_color(fill: Color) -> Color {
    if luminance(fill) > 0.78 {
        Color(0.52, 0.54, 0.58)
    } else {
        fill
    }
}

fn resolve_panel_heatmap(
    panel: &PanelSpec,
    f: &Frame,
    cb_spec: Option<&ColorbarSpec>,
) -> Result<Option<ResolvedHeatmap>, String> {
    let cb_log_z = cb_spec.is_some_and(|c| c.log_z);
    for layer in &panel.layers {
        if let LayerKind::Heatmap {
            x_edges,
            y_edges,
            values,
            scatter,
            nx,
            ny,
            delaunay_log_z,
            ..
        } = &layer.kind
        {
            if !scatter.is_empty() {
                let grid = delaunay_to_grid(
                    scatter,
                    *nx,
                    *ny,
                    Some((f.xmin, f.xmax)),
                    Some((f.ymin, f.ymax)),
                    delaunay_log_z.unwrap_or(cb_log_z),
                )?;
                return Ok(Some(ResolvedHeatmap {
                    x_edges: grid.x_edges,
                    y_edges: grid.y_edges,
                    x_centers: grid.x_centers,
                    y_centers: grid.y_centers,
                    values: grid.values,
                }));
            } else if !values.is_empty() && !values[0].is_empty() {
                let g_ny = values.len();
                let g_nx = values[0].len();
                let xe = x_edges.clone().unwrap_or_else(|| default_edges(g_nx));
                let ye = y_edges.clone().unwrap_or_else(|| default_edges(g_ny));
                if xe.len() != g_nx + 1 || ye.len() != g_ny + 1 {
                    return Err(format!(
                        "heatmap grid ({g_ny}x{g_nx}) does not match x_edges ({}) / y_edges ({})",
                        xe.len(),
                        ye.len()
                    ));
                }
                let xc = xe.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
                let yc = ye.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
                return Ok(Some(ResolvedHeatmap {
                    x_edges: xe,
                    y_edges: ye,
                    x_centers: xc,
                    y_centers: yc,
                    values: values.clone(),
                }));
            }
        }
    }
    Ok(None)
}

fn resolve_colorbar(panel: &PanelSpec, hm: Option<&ResolvedHeatmap>) -> Option<ResolvedColorbar> {
    let default_cb = ColorbarSpec::default();
    let cb = panel.colorbar.as_ref().unwrap_or(&default_cb);
    if !cb.show && hm.is_none() {
        return None;
    }
    if hm.is_none() && cb.z_range.is_none() {
        return None;
    }

    let base_colors = resolve_palette_colors(cb.palette, cb.palette_reversed, &cb.custom_stops);
    let (colors, ndivz) = if let Some(ref zl) = cb.z_levels {
        let n_int = zl.len().saturating_sub(1).max(2);
        (quantize_colors(&base_colors, n_int), n_int as i32)
    } else if let Some(nl) = cb.n_levels {
        (quantize_colors(&base_colors, nl), nl as i32)
    } else {
        (base_colors, 255)
    };

    let (zmin, zmax) = if let Some(r) = cb.z_range {
        r
    } else if let Some(ref zl) = cb.z_levels {
        (*zl.first().unwrap_or(&0.0), *zl.last().unwrap_or(&1.0))
    } else if let Some(hm) = hm {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let mut min_pos = f64::INFINITY;
        for row in &hm.values {
            for &v in row {
                if v.is_finite() {
                    lo = lo.min(v);
                    hi = hi.max(v);
                    if v > 0.0 {
                        min_pos = min_pos.min(v);
                    }
                }
            }
        }
        if !lo.is_finite() || !hi.is_finite() {
            (if cb.log_z { 0.1 } else { 0.0 }, 1.0)
        } else if cb.log_z {
            let l = if min_pos.is_finite() { min_pos } else { 1e-3 };
            let h = hi.max(l * 10.0);
            (l, h)
        } else if cb.palette.is_diverging() && lo < 0.0 && hi > 0.0 {
            let m = lo.abs().max(hi.abs());
            (-m, m)
        } else if (hi - lo).abs() < 1e-12 {
            (lo - 0.5, hi + 0.5)
        } else {
            (lo, hi)
        }
    } else {
        (if cb.log_z { 0.1 } else { 0.0 }, 1.0)
    };

    let (zmin, zmax) = if cb.log_z {
        let l = zmin.max(1e-12);
        let h = zmax.max(l * 10.0);
        (l, h)
    } else {
        (zmin, if zmax > zmin { zmax } else { zmin + 1.0 })
    };

    let log_lo = if cb.log_z { zmin.log10() } else { 0.0 };
    let log_hi = if cb.log_z { zmax.log10() } else { 1.0 };

    Some(ResolvedColorbar {
        colors,
        zmin,
        zmax,
        log_z: cb.log_z,
        log_lo,
        log_hi,
        z_levels: cb.z_levels.clone(),
        reversed: cb.reversed,
        tick_dir: cb.tick_dir,
        title: cb.title.clone(),
        ndivz,
    })
}

fn map_x(x: f64, f: &Frame) -> f64 {
    let clamped = if f.logx { x.max(f.xmin * 0.25) } else { x };
    f.px(f.ux(clamped))
}

fn map_y(y: f64, f: &Frame) -> f64 {
    let clamped = if f.logy { y.max(f.ymin * 0.25) } else { y };
    f.py(f.uy(clamped))
}

fn format_num(v: f64, fmt: &str) -> String {
    if !v.is_finite() {
        return String::new();
    }
    let clean = fmt
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim_start_matches(':')
        .trim_start_matches('%');
    if clean.is_empty() || clean == "g" {
        return axis::format_g(v, 3);
    }
    if clean == "d" || clean == "i" {
        return format!("{:.0}", v.round());
    }
    if let Some(rest) = clean.strip_prefix('.') {
        if let Some(prec_s) = rest.strip_suffix('f') {
            if let Ok(p) = prec_s.parse::<usize>() {
                return format!("{v:.p$}");
            }
        }
        if let Some(prec_s) = rest.strip_suffix('e') {
            if let Ok(p) = prec_s.parse::<usize>() {
                return format!("{v:.p$e}");
            }
        }
        if let Some(prec_s) = rest.strip_suffix('g') {
            if let Ok(p) = prec_s.parse::<usize>() {
                return axis::format_g(v, p.max(1));
            }
        }
        if let Some(prec_s) = rest.strip_suffix('%') {
            if let Ok(p) = prec_s.parse::<usize>() {
                return format!("{:.p$}%", v * 100.0);
            }
        }
    }
    axis::format_g(v, 3)
}

fn rings_svg_path(rings: &[Vec<(f64, f64)>]) -> String {
    let mut d = String::new();
    for ring in rings {
        if ring.len() < 3 {
            continue;
        }
        let mut first = true;
        for &(x, y) in ring {
            if !(x.is_finite() && y.is_finite()) {
                continue;
            }
            if first {
                let _ = write!(d, "M{x:.3} {y:.3}");
                first = false;
            } else {
                let _ = write!(d, "L{x:.3} {y:.3}");
            }
        }
        if !first {
            d.push('Z');
        }
    }
    d
}

#[allow(clippy::too_many_arguments)]
fn draw_panel_grid(
    c: &mut Canvas,
    f: &Frame,
    xdiv: &Divisions,
    ydiv: &Divisions,
    grid: PanelGridSpec,
    has_heatmap: bool,
    cat_x_n: usize,
    cat_y_n: usize,
) {
    if !grid.x && !grid.y && !grid.minor_x && !grid.minor_y {
        return;
    }
    if has_heatmap && !grid.explicit {
        return;
    }
    if grid.style.is_none() {
        return;
    }
    let col = grid.color.unwrap_or(if has_heatmap && grid.over_heatmap {
        Color(0.88, 0.88, 0.88)
    } else {
        Color(0.78, 0.78, 0.78)
    });
    let alpha = if grid.color.is_some() || grid.alpha < 1.0 {
        grid.alpha
    } else if has_heatmap && grid.over_heatmap {
        0.55
    } else {
        0.90
    };
    let major_pen = grid.style.stroke(c, col, grid.width);
    let minor_pen = LineStyle::Dotted.stroke(c, col, (grid.width * 0.72).max(0.45));
    let minor_alpha = (alpha * 0.55).clamp(0.08, 1.0);

    if grid.x || grid.minor_x {
        if cat_x_n > 0 {
            if grid.x {
                let bw = (f.x1 - f.x0) / cat_x_n as f64;
                for k in 1..cat_x_n {
                    let x = f.x0 + k as f64 * bw;
                    c.line_alpha(x, f.top, x, f.bottom, &major_pen, alpha);
                }
            }
        } else {
            for t in &xdiv.ticks {
                if t.at <= 1e-6 || t.at >= 1.0 - 1e-6 {
                    continue;
                }
                let x = f.x0 + t.at * (f.x1 - f.x0);
                if t.rank == 0 && grid.x {
                    c.line_alpha(x, f.top, x, f.bottom, &major_pen, alpha);
                } else if t.rank == 1 && grid.minor_x {
                    c.line_alpha(x, f.top, x, f.bottom, &minor_pen, minor_alpha);
                }
            }
        }
    }

    if grid.y || grid.minor_y {
        if cat_y_n > 0 {
            if grid.y {
                let bh = (f.bottom - f.top) / cat_y_n as f64;
                for k in 1..cat_y_n {
                    let y = f.bottom - k as f64 * bh;
                    c.line_alpha(f.x0, y, f.x1, y, &major_pen, alpha);
                }
            }
        } else {
            for t in &ydiv.ticks {
                if t.at <= 1e-6 || t.at >= 1.0 - 1e-6 {
                    continue;
                }
                let y = f.bottom - t.at * (f.bottom - f.top);
                if t.rank == 0 && grid.y {
                    c.line_alpha(f.x0, y, f.x1, y, &major_pen, alpha);
                } else if t.rank == 1 && grid.minor_y {
                    c.line_alpha(f.x0, y, f.x1, y, &minor_pen, minor_alpha);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_heatmap_layer(
    c: &mut Canvas,
    f: &Frame,
    pad: &Pad,
    font: u16,
    hm: &ResolvedHeatmap,
    cb: &ResolvedColorbar,
    mask_zeros: bool,
    clip_polygon: Option<&[(f64, f64)]>,
    rasterize: RasterMode,
    annotate: bool,
    fmt: &str,
    text_size: Option<f64>,
) -> Result<(), String> {
    let ny = hm.values.len();
    let nx = hm.values.first().map_or(0, Vec::len);
    if nx == 0 || ny == 0 {
        return Ok(());
    }

    let clipped_poly = clip_polygon.is_some_and(|p| p.len() >= 3);
    if let Some(poly) = clip_polygon {
        if poly.len() >= 3 {
            let pix_poly: Vec<(f64, f64)> = poly
                .iter()
                .map(|&(x, y)| (map_x(x, f), map_y(y, f)))
                .collect();
            c.begin_clip_polygon(&pix_poly);
        }
    }

    let use_raster = match rasterize {
        RasterMode::Always => true,
        RasterMode::Never => false,
        RasterMode::Auto => nx.saturating_mul(ny) > 2500,
    };

    if use_raster {
        let fw = (f.x1 - f.x0).max(1.0);
        let fh = (f.bottom - f.top).max(1.0);
        let to_rgba = |col: Color| -> [u8; 4] {
            [
                (col.0.clamp(0.0, 1.0) * 255.0).round() as u8,
                (col.1.clamp(0.0, 1.0) * 255.0).round() as u8,
                (col.2.clamp(0.0, 1.0) * 255.0).round() as u8,
                255,
            ]
        };
        let pw = ((fw * 1.5).round() as usize).clamp(nx.min(1200), 1200);
        let ph = ((fh * 1.5).round() as usize).clamp(ny.min(1000), 1000);
        let mut rgba = vec![0u8; pw * ph * 4];
        for (iy, row) in hm.values.iter().enumerate() {
            if f.logy && hm.y_edges[iy + 1] <= 0.0 {
                continue;
            }
            let y_bot = map_y(hm.y_edges[iy], f);
            let y_top = map_y(hm.y_edges[iy + 1], f);
            let r0 = (((y_top - f.top) / fh) * ph as f64)
                .floor()
                .clamp(0.0, ph as f64) as usize;
            let r1 = (((y_bot - f.top) / fh) * ph as f64)
                .ceil()
                .clamp(0.0, ph as f64) as usize;
            if r0 >= r1 {
                continue;
            }
            for (ix, &z) in row.iter().enumerate() {
                if f.logx && hm.x_edges[ix + 1] <= 0.0 {
                    continue;
                }
                if !z.is_finite() || (mask_zeros && z <= 0.0) || (cb.log_z && z <= 0.0) {
                    continue;
                }
                let x_l = map_x(hm.x_edges[ix], f);
                let x_r = map_x(hm.x_edges[ix + 1], f);
                let c0 = (((x_l - f.x0) / fw) * pw as f64)
                    .floor()
                    .clamp(0.0, pw as f64) as usize;
                let c1 = (((x_r - f.x0) / fw) * pw as f64)
                    .ceil()
                    .clamp(0.0, pw as f64) as usize;
                if c0 >= c1 {
                    continue;
                }
                let idx = color_index_for(
                    z,
                    cb.zmin,
                    cb.zmax,
                    cb.log_z,
                    cb.log_lo,
                    cb.log_hi,
                    cb.z_levels.as_deref(),
                    cb.colors.len(),
                );
                let px = to_rgba(cb.colors[idx]);
                for r in r0..r1 {
                    let row_off = r * pw * 4;
                    for col_i in c0..c1 {
                        let off = row_off + col_i * 4;
                        rgba[off..off + 4].copy_from_slice(&px);
                    }
                }
            }
        }
        c.raster_rgba(f.x0, f.top, fw, fh, pw as u32, ph as u32, &rgba)?;
    } else {
        for (iy, row) in hm.values.iter().enumerate() {
            if f.logy && hm.y_edges[iy + 1] <= 0.0 {
                continue;
            }
            let y_bot = map_y(hm.y_edges[iy], f);
            let y_top = map_y(hm.y_edges[iy + 1], f);
            // Horizontal RLE merge adjacent cells with identical discrete colour index.
            let mut ix = 0usize;
            while ix < nx {
                let z = row[ix];
                if (f.logx && hm.x_edges[ix + 1] <= 0.0)
                    || !z.is_finite()
                    || (mask_zeros && z <= 0.0)
                    || (cb.log_z && z <= 0.0)
                {
                    ix += 1;
                    continue;
                }
                let idx = color_index_for(
                    z,
                    cb.zmin,
                    cb.zmax,
                    cb.log_z,
                    cb.log_lo,
                    cb.log_hi,
                    cb.z_levels.as_deref(),
                    cb.colors.len(),
                );
                let mut end = ix + 1;
                while end < nx {
                    let zn = row[end];
                    if (f.logx && hm.x_edges[end + 1] <= 0.0)
                        || !zn.is_finite()
                        || (mask_zeros && zn <= 0.0)
                        || (cb.log_z && zn <= 0.0)
                    {
                        break;
                    }
                    let next_idx = color_index_for(
                        zn,
                        cb.zmin,
                        cb.zmax,
                        cb.log_z,
                        cb.log_lo,
                        cb.log_hi,
                        cb.z_levels.as_deref(),
                        cb.colors.len(),
                    );
                    if next_idx != idx {
                        break;
                    }
                    end += 1;
                }
                let x_l = map_x(hm.x_edges[ix], f);
                let x_r = map_x(hm.x_edges[end], f);
                c.root_box(x_l, y_top, x_r, y_bot, cb.colors[idx], 1.0);
                ix = end;
            }
        }
    }

    if annotate && nx * ny <= 400 {
        let cell_w = (f.x1 - f.x0) / nx as f64;
        let cell_h = (f.bottom - f.top) / ny as f64;
        let tsz = text_size.unwrap_or_else(|| {
            ((cell_h.min(cell_w * 0.48) * 0.42) / pad.height).clamp(0.015, 0.032)
        });
        for (iy, row) in hm.values.iter().enumerate() {
            let cy = 0.5 * (map_y(hm.y_edges[iy], f) + map_y(hm.y_edges[iy + 1], f));
            for (ix, &z) in row.iter().enumerate() {
                if !z.is_finite() || (mask_zeros && z <= 0.0) || (cb.log_z && z <= 0.0) {
                    continue;
                }
                let cx = 0.5 * (map_x(hm.x_edges[ix], f) + map_x(hm.x_edges[ix + 1], f));
                let idx = color_index_for(
                    z,
                    cb.zmin,
                    cb.zmax,
                    cb.log_z,
                    cb.log_lo,
                    cb.log_hi,
                    cb.z_levels.as_deref(),
                    cb.colors.len(),
                );
                let txt_col = if luminance(cb.colors[idx]) < 0.48 {
                    Color::WHITE
                } else {
                    Color::BLACK
                };
                let s = format_num(z, fmt);
                Latex::new(&s, pix(cx), pix(cy), tsz, font, 22)
                    .color(txt_col)
                    .draw(c, pad);
            }
        }
    }

    if clipped_poly {
        c.end_clip();
    }
    Ok(())
}

/// Clamp a boxed multi-line callout anchor so the rounded box never clips the plot frame edges.
#[allow(clippy::too_many_arguments)]
fn clamp_multiline_box_anchor(
    text: &str,
    px: f64,
    py: f64,
    size: f64,
    font: u16,
    align: u8,
    pad: &Pad,
    f: &Frame,
) -> (f64, f64) {
    let lines: Vec<&str> = text.split('\n').collect();
    let pad_x = if lines.len() == 1 { 7.0 } else { 8.0 };
    let pad_y = if lines.len() == 1 { 4.5 } else { 6.0 };
    let line_gap = (size * pad.height * 0.28).max(4.0);
    let mut max_w = 0.0f64;
    let mut total_h = 0.0f64;
    for (i, l) in lines.iter().enumerate() {
        let s = Latex::new(l, 0.0, 0.0, size, font, 12).size(pad);
        max_w = max_w.max(s.width);
        total_h += s.height().max(size * pad.height * 0.95);
        if i + 1 < lines.len() {
            total_h += line_gap;
        }
    }
    let h_align = align / 10;
    let v_align = align % 10;
    let box_x0 = match h_align {
        1 => px - pad_x,
        3 => px - max_w - pad_x,
        _ => px - 0.5 * max_w - pad_x,
    };
    let box_y0 = match v_align {
        1 => py - total_h - pad_y,
        3 => py - pad_y,
        _ => py - 0.5 * total_h - pad_y,
    };
    let box_w = max_w + 2.0 * pad_x;
    let box_h = total_h + 2.0 * pad_y;
    let margin = 6.0;
    let dx = if box_x0 < f.x0 + margin {
        (f.x0 + margin) - box_x0
    } else if box_x0 + box_w > f.x1 - margin {
        (f.x1 - margin) - (box_x0 + box_w)
    } else {
        0.0
    };
    let dy = if box_y0 < f.top + margin {
        (f.top + margin) - box_y0
    } else if box_y0 + box_h > f.bottom - margin {
        (f.bottom - margin) - (box_y0 + box_h)
    } else {
        0.0
    };
    (px + dx, py + dy)
}

/// Draw multi-line TLatex text with optional rounded background box.
#[allow(clippy::too_many_arguments)]
fn draw_multiline_box(
    c: &mut Canvas,
    pad: &Pad,
    text: &str,
    px: f64,
    py: f64,
    size: f64,
    font: u16,
    align: u8,
    color: Color,
    angle: f64,
    bg: Option<(Color, f64)>,
    border: Option<Color>,
    rx: f64,
) {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.is_empty() || lines.iter().all(|l| l.trim().is_empty()) {
        return;
    }
    if lines.len() == 1 {
        let line = lines[0];
        let sz = Latex::new(line, 0.0, 0.0, size, font, align).size(pad);
        if bg.is_some() || border.is_some() {
            let stroke = border.map(|bc| Stroke::solid(bc, 1.0 * c.line_unit()));
            let (fill_c, fill_a) = match bg {
                Some((col, a)) => (Some(col), a),
                None => (None, 0.0),
            };
            if angle.abs() > 1e-6 {
                let (ax, ay) = (pix(px).round(), pix(py).round());
                let dx = match align / 10 {
                    2 => -(0.5 * sz.width).floor(),
                    3 => -sz.width,
                    _ => 0.0,
                };
                let dy = match align % 10 {
                    0 => -sz.under,
                    2 => 0.5 * (sz.over - sz.under) + 1.0,
                    3 => sz.over,
                    _ => 0.0,
                };
                let pad_x = 5.0;
                let pad_y = 2.5;
                c.begin_rotate(angle, ax, ay);
                c.rounded_rect(
                    ax + dx - pad_x,
                    ay + dy - sz.over - pad_y,
                    sz.width + 2.0 * pad_x,
                    sz.height() + 2.0 * pad_y,
                    rx.min(4.0),
                    fill_c,
                    fill_a,
                    stroke.as_ref(),
                );
                c.end_group();
            } else {
                let pad_x = 7.0;
                let pad_y = 4.5;
                let x0 = match align / 10 {
                    1 => px,
                    3 => px - sz.width,
                    _ => px - 0.5 * sz.width,
                };
                let y0 = match align % 10 {
                    1 => py - sz.height(),
                    3 => py,
                    _ => py - 0.5 * sz.height(),
                };
                c.rounded_rect(
                    x0 - pad_x,
                    y0 - pad_y,
                    sz.width + 2.0 * pad_x,
                    sz.height() + 2.0 * pad_y,
                    rx,
                    fill_c,
                    fill_a,
                    stroke.as_ref(),
                );
            }
        }
        let mut ltx = Latex::new(line, pix(px), pix(py), size, font, align).color(color);
        if angle.abs() > 1e-6 {
            ltx = ltx.angle(angle);
        }
        ltx.draw(c, pad);
        return;
    }

    let line_gap = (size * pad.height * 0.28).max(4.0);
    let mut widths = Vec::with_capacity(lines.len());
    let mut heights = Vec::with_capacity(lines.len());
    for l in &lines {
        let s = Latex::new(l, 0.0, 0.0, size, font, 12).size(pad);
        widths.push(s.width);
        heights.push(s.height().max(size * pad.height * 0.95));
    }
    let max_w = widths.iter().copied().fold(0.0f64, f64::max);
    let total_h: f64 =
        heights.iter().sum::<f64>() + line_gap * (lines.len().saturating_sub(1)) as f64;
    let h_align = align / 10;
    let v_align = align % 10;
    let x0 = match h_align {
        1 => px,
        3 => px - max_w,
        _ => px - 0.5 * max_w,
    };
    let y0 = match v_align {
        1 => py - total_h,
        3 => py,
        _ => py - 0.5 * total_h,
    };

    if bg.is_some() || border.is_some() {
        let pad_x = 8.0;
        let pad_y = 6.0;
        let stroke = border.map(|bc| Stroke::solid(bc, 1.0 * c.line_unit()));
        let (fill_c, fill_a) = match bg {
            Some((col, a)) => (Some(col), a),
            None => (None, 0.0),
        };
        c.rounded_rect(
            x0 - pad_x,
            y0 - pad_y,
            max_w + 2.0 * pad_x,
            total_h + 2.0 * pad_y,
            rx,
            fill_c,
            fill_a,
            stroke.as_ref(),
        );
    }

    let mut cy = y0;
    for (i, line) in lines.iter().enumerate() {
        let lx = match h_align {
            1 => x0,
            3 => x0 + max_w,
            _ => x0 + 0.5 * max_w,
        };
        let line_align = h_align * 10 + 2;
        if !line.trim().is_empty() {
            Latex::new(
                line,
                pix(lx),
                pix(cy + 0.5 * heights[i]),
                size,
                font,
                line_align,
            )
            .color(color)
            .draw(c, pad);
        }
        cy += heights[i] + line_gap;
    }
}

fn render_panel(
    c: &mut Canvas,
    spec: &FigureSpec,
    pl: &PanelLayout,
    ranges: &PanelRanges,
    sidebar_claims_legend: bool,
) -> Result<Vec<UnifiedLegendEntry>, String> {
    let panel = &spec.panels[pl.panel_idx];
    let theme = spec.theme;
    let pad = pl.text_pad;
    let font = theme.font;

    let f = Frame {
        x0: pl.frame.x0,
        x1: pl.frame.x1,
        top: pl.frame.top,
        bottom: pl.frame.bottom,
        xmin: ranges.x.0,
        xmax: ranges.x.1,
        ymin: ranges.y.0,
        ymax: ranges.y.1,
        logx: ranges.log_x,
        logy: ranges.log_y,
    };
    let f_y2 = ranges.y2.map(|(lo, hi)| Frame {
        ymin: lo,
        ymax: hi,
        logy: panel.y2_axis.as_ref().is_some_and(|y2| y2.log),
        ..f
    });
    let frame_for = |axis: YAxisRef| -> &Frame {
        match axis {
            YAxisRef::Y1 => &f,
            YAxisRef::Y2 => f_y2.as_ref().unwrap_or(&f),
        }
    };

    // Inset panel opaque background card so parent layers underneath are masked cleanly.
    if pl.is_inset {
        let card_border = Stroke::solid(Color(0.68, 0.68, 0.72), 0.9 * c.line_unit());
        c.rect(
            pl.pad_rect.x,
            pl.pad_rect.y,
            pl.pad_rect.w,
            pl.pad_rect.h,
            Some(Color::WHITE),
            Some(&card_border),
        );
    }

    // White plot frame interior.
    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        Some(Color::WHITE),
        None,
    );

    // Pre-resolve heatmap & colorbar so both Heatmap and Contours layers share the same grid.
    let resolved_hm = resolve_panel_heatmap(panel, &f, panel.colorbar.as_ref())?;
    let resolved_cb = resolve_colorbar(panel, resolved_hm.as_ref());
    let has_heatmap = resolved_hm.is_some();

    // Compute axis divisions for grid & ticks.
    let fw = (f.x1 - f.x0).max(1.0);
    let fh = (f.bottom - f.top).max(1.0);
    let x_ndiv = if pl.is_inset || fw < 260.0 { 505 } else { 510 };
    let y_ndiv = if pl.is_inset || fh < 145.0 {
        504
    } else if fh < 195.0 {
        505
    } else {
        510
    };
    let xdiv = if f.logx {
        axis::log(f.xmin, f.xmax, 6, fw / pad.height)
    } else {
        axis::linear(f.xmin, f.xmax, x_ndiv)
    };
    let ydiv = if f.logy {
        axis::log(f.ymin, f.ymax, 6, fh / pad.height)
    } else {
        axis::linear(f.ymin, f.ymax, y_ndiv)
    };

    // Grid under layers (unless over_heatmap is enabled with a heatmap).
    if !(has_heatmap && panel.grid.over_heatmap) {
        draw_panel_grid(
            c,
            &f,
            &xdiv,
            &ydiv,
            panel.grid,
            has_heatmap,
            panel.x_axis.categories.len(),
            panel.y_axis.categories.len(),
        );
    }

    // Sort layer indices stably by zorder.
    let mut layer_order: Vec<usize> = (0..panel.layers.len()).collect();
    layer_order.sort_by(|&a, &b| panel.layers[a].zorder.total_cmp(&panel.layers[b].zorder));

    let mut obstacles = LegendObstacles::default();
    let mut unclipped_markers: Vec<(i32, f64, f64, f64, Color, Option<Color>)> = Vec::new();
    let mut offscale_marks: Vec<(f64, bool, Color)> = Vec::new(); // (px, is_up, color)
    let mut unclipped_annotations: Vec<usize> = Vec::new();
    let mut drew_over_grid = false;

    c.begin_clip(f.x0, f.top, fw, fh);

    for &li in &layer_order {
        let layer = &panel.layers[li];
        match &layer.kind {
            LayerKind::Heatmap {
                mask_zeros,
                clip_polygon,
                rasterize,
                annotate,
                fmt,
                text_size,
                ..
            } => {
                if let (Some(ref hm), Some(ref cb)) = (&resolved_hm, &resolved_cb) {
                    draw_heatmap_layer(
                        c,
                        &f,
                        &pad,
                        font,
                        hm,
                        cb,
                        *mask_zeros,
                        clip_polygon.as_deref(),
                        *rasterize,
                        *annotate,
                        fmt,
                        *text_size,
                    )?;
                }
                if panel.grid.over_heatmap && !drew_over_grid {
                    draw_panel_grid(
                        c,
                        &f,
                        &xdiv,
                        &ydiv,
                        panel.grid,
                        true,
                        panel.x_axis.categories.len(),
                        panel.y_axis.categories.len(),
                    );
                    drew_over_grid = true;
                }
            }
            LayerKind::VSpan {
                x0,
                x1,
                color,
                alpha,
                hatch,
                edge_color,
                edge_style,
                text,
                text_angle,
                text_size,
                text_color,
                ..
            } => {
                let (xa, xb) = (x0.min(*x1), x0.max(*x1));
                if !(f.logx && xb <= 0.0) {
                    let px0 = map_x(xa, &f).clamp(f.x0, f.x1);
                    let px1 = map_x(xb, &f).clamp(f.x0, f.x1);
                    if px1 > px0 + 0.2 {
                        if *alpha > 0.0 {
                            c.root_box(px0, f.top, px1, f.bottom, *color, *alpha);
                        }
                        if let Some(ref pat) = hatch {
                            let hc = default_hatch_color(*color);
                            c.hatch_rect(
                                px0,
                                f.top,
                                px1 - px0,
                                fh,
                                pat,
                                hc,
                                1.0 * c.line_unit(),
                                9.0,
                                0.80,
                            );
                        }
                        if let Some(ec) = edge_color {
                            if !edge_style.is_none() {
                                let pen = edge_style.stroke(c, *ec, 1.3);
                                if px0 > f.x0 + 0.5 && px0 < f.x1 - 0.5 {
                                    c.line(px0, f.top, px0, f.bottom, &pen);
                                }
                                if px1 > f.x0 + 0.5 && px1 < f.x1 - 0.5 {
                                    c.line(px1, f.top, px1, f.bottom, &pen);
                                }
                            }
                        }
                        if let Some(ref txt) = text {
                            let strip_w = px1 - px0;
                            let cy = 0.5 * (f.top + f.bottom);
                            let tsz = Latex::new(txt, 0.0, 0.0, *text_size, font, 22).size(&pad);
                            let text_h = tsz.height().max(*text_size * pad.height);
                            if strip_w < text_h + 4.0 {
                                // Narrow vertical strip: place label just to the right of `x1 + 4.0`
                                // with a subtle white pill so it never clips or collides with the left spine.
                                if text_angle.abs() < 1e-6 {
                                    let (tx, al) = if px1 + 4.0 + tsz.width + 10.0 <= f.x1 {
                                        (px1 + 4.0, 12)
                                    } else {
                                        ((px0 - 4.0).max(f.x0 + tsz.width + 4.0), 32)
                                    };
                                    draw_multiline_box(
                                        c,
                                        &pad,
                                        txt,
                                        tx,
                                        cy,
                                        *text_size,
                                        font,
                                        al,
                                        *text_color,
                                        0.0,
                                        Some((Color::WHITE, 0.78)),
                                        None,
                                        3.0,
                                    );
                                    let bx0 = if al == 12 { tx } else { tx - tsz.width };
                                    obstacles.push_rect(
                                        bx0,
                                        cy - 0.5 * text_h,
                                        bx0 + tsz.width,
                                        cy + 0.5 * text_h,
                                        0.8,
                                    );
                                } else {
                                    let rad = text_angle.to_radians();
                                    let (ca, sa) = (rad.cos().abs(), rad.sin().abs());
                                    let hx = 0.5 * (tsz.width * ca + text_h * sa);
                                    let hy = 0.5 * (tsz.width * sa + text_h * ca);
                                    let pill_pad = 2.5;
                                    let cand_cx = px1 + 4.0 + hx + pill_pad;
                                    let cx = if cand_cx + hx + pill_pad <= f.x1 - 2.0 {
                                        cand_cx
                                    } else {
                                        (px0 - 4.0 - hx - pill_pad).max(f.x0 + hx + pill_pad + 2.0)
                                    };
                                    draw_multiline_box(
                                        c,
                                        &pad,
                                        txt,
                                        cx,
                                        cy,
                                        *text_size,
                                        font,
                                        22,
                                        *text_color,
                                        *text_angle,
                                        Some((Color::WHITE, 0.78)),
                                        None,
                                        3.0,
                                    );
                                    obstacles.push_rect(
                                        cx - hx - 3.0,
                                        cy - hy - 3.0,
                                        cx + hx + 3.0,
                                        cy + hy + 3.0,
                                        0.8,
                                    );
                                }
                            } else {
                                let cx = 0.5 * (px0 + px1);
                                let mut ltx =
                                    Latex::new(txt, pix(cx), pix(cy), *text_size, font, 22)
                                        .color(*text_color);
                                if text_angle.abs() > 1e-6 {
                                    ltx = ltx.angle(*text_angle);
                                }
                                ltx.draw(c, &pad);
                            }
                        }
                        obstacles.push_rect(px0, f.top, px1, f.bottom, 0.5);
                    }
                }
            }
            LayerKind::HSpan {
                y0,
                y1,
                color,
                alpha,
                hatch,
                edge_color,
                edge_style,
                axis,
                ..
            } => {
                let af = frame_for(*axis);
                let (ya, yb) = (y0.min(*y1), y0.max(*y1));
                if !(af.logy && yb <= 0.0) {
                    let py_bot = map_y(ya, af).clamp(af.top, af.bottom);
                    let py_top = map_y(yb, af).clamp(af.top, af.bottom);
                    if py_bot > py_top + 0.2 {
                        if *alpha > 0.0 {
                            c.root_box(af.x0, py_top, af.x1, py_bot, *color, *alpha);
                        }
                        if let Some(ref pat) = hatch {
                            let hc = default_hatch_color(*color);
                            c.hatch_rect(
                                af.x0,
                                py_top,
                                fw,
                                py_bot - py_top,
                                pat,
                                hc,
                                1.0 * c.line_unit(),
                                9.0,
                                0.80,
                            );
                        }
                        if let Some(ec) = edge_color {
                            if !edge_style.is_none() {
                                let pen = edge_style.stroke(c, *ec, 1.3);
                                if py_top > af.top + 0.5 && py_top < af.bottom - 0.5 {
                                    c.line(af.x0, py_top, af.x1, py_top, &pen);
                                }
                                if py_bot > af.top + 0.5 && py_bot < af.bottom - 0.5 {
                                    c.line(af.x0, py_bot, af.x1, py_bot, &pen);
                                }
                            }
                        }
                    }
                }
            }
            LayerKind::Band {
                x,
                y_lo,
                y_hi,
                y,
                x_lo,
                x_hi,
                polygons,
                even_odd,
                color,
                alpha,
                hatch,
                hatch_color,
                hatch_width,
                hatch_spacing,
                hatch_alpha,
                edge_color,
                edge_style,
                edge_width,
                center_x,
                center_y,
                center_style,
                center_color,
                center_width,
                axis,
                ..
            } => {
                let af = frame_for(*axis);
                let mut pix_rings: Vec<Vec<(f64, f64)>> = Vec::new();
                let mut edge_polylines: Vec<Vec<(f64, f64)>> = Vec::new();

                // Vertical band (x, y_lo, y_hi)
                if !x.is_empty() && x.len() == y_lo.len() && x.len() == y_hi.len() {
                    let mut seg_top = Vec::new();
                    let mut seg_bot = Vec::new();
                    let flush_seg =
                        |st: &mut Vec<(f64, f64)>,
                         sb: &mut Vec<(f64, f64)>,
                         rings: &mut Vec<Vec<(f64, f64)>>,
                         edges: &mut Vec<Vec<(f64, f64)>>| {
                            if st.len() >= 2 {
                                edges.push(st.clone());
                                edges.push(sb.clone());
                                let mut ring = Vec::with_capacity(st.len() + sb.len());
                                ring.extend_from_slice(st);
                                ring.extend(sb.iter().rev().copied());
                                rings.push(ring);
                            }
                            st.clear();
                            sb.clear();
                        };
                    for i in 0..x.len() {
                        let (xv, lo, hi) = (x[i], y_lo[i], y_hi[i]);
                        if xv.is_finite()
                            && lo.is_finite()
                            && hi.is_finite()
                            && (!af.logx || xv > 0.0)
                        {
                            let px = map_x(xv, af);
                            seg_top.push((px, map_y(hi, af)));
                            seg_bot.push((px, map_y(lo, af)));
                        } else {
                            flush_seg(
                                &mut seg_top,
                                &mut seg_bot,
                                &mut pix_rings,
                                &mut edge_polylines,
                            );
                        }
                    }
                    flush_seg(
                        &mut seg_top,
                        &mut seg_bot,
                        &mut pix_rings,
                        &mut edge_polylines,
                    );
                }

                // Horizontal band (y, x_lo, x_hi)
                if !y.is_empty() && y.len() == x_lo.len() && y.len() == x_hi.len() {
                    let mut seg_hi = Vec::new();
                    let mut seg_lo = Vec::new();
                    let flush_seg =
                        |sh: &mut Vec<(f64, f64)>,
                         sl: &mut Vec<(f64, f64)>,
                         rings: &mut Vec<Vec<(f64, f64)>>,
                         edges: &mut Vec<Vec<(f64, f64)>>| {
                            if sh.len() >= 2 {
                                edges.push(sh.clone());
                                edges.push(sl.clone());
                                let mut ring = Vec::with_capacity(sh.len() + sl.len());
                                ring.extend_from_slice(sh);
                                ring.extend(sl.iter().rev().copied());
                                rings.push(ring);
                            }
                            sh.clear();
                            sl.clear();
                        };
                    for i in 0..y.len() {
                        let (yv, lo, hi) = (y[i], x_lo[i], x_hi[i]);
                        if yv.is_finite()
                            && lo.is_finite()
                            && hi.is_finite()
                            && (!af.logy || yv > 0.0)
                        {
                            let py = map_y(yv, af);
                            seg_hi.push((map_x(hi, af), py));
                            seg_lo.push((map_x(lo, af), py));
                        } else {
                            flush_seg(
                                &mut seg_hi,
                                &mut seg_lo,
                                &mut pix_rings,
                                &mut edge_polylines,
                            );
                        }
                    }
                    flush_seg(
                        &mut seg_hi,
                        &mut seg_lo,
                        &mut pix_rings,
                        &mut edge_polylines,
                    );
                }

                // Explicit multi-ring polygons
                let has_explicit_polys = !polygons.is_empty();
                for ring in polygons {
                    let pts: Vec<(f64, f64)> = ring
                        .iter()
                        .filter(|&&(xv, yv)| xv.is_finite() && yv.is_finite())
                        .map(|&(xv, yv)| (map_x(xv, af), map_y(yv, af)))
                        .collect();
                    if pts.len() >= 3 {
                        pix_rings.push(pts);
                    }
                }

                if !pix_rings.is_empty() {
                    if *alpha > 0.0 {
                        let d = rings_svg_path(&pix_rings);
                        if !d.is_empty() {
                            c.path_alpha(&d, Some((*color, *alpha)), None, *even_odd);
                        }
                    }
                    if let Some(ref pat) = hatch {
                        let hc = hatch_color.unwrap_or_else(|| default_hatch_color(*color));
                        c.hatch_polygons(
                            &pix_rings,
                            *even_odd,
                            pat,
                            hc,
                            *hatch_width * c.line_unit(),
                            *hatch_spacing,
                            *hatch_alpha,
                        );
                    }
                    if let Some(ec) = edge_color {
                        if !edge_style.is_none() && *edge_width > 0.0 {
                            let st = edge_style.stroke(c, *ec, *edge_width).round();
                            if !edge_polylines.is_empty() {
                                for ep in &edge_polylines {
                                    c.polyline_styled(ep, st.clone());
                                }
                            }
                            if has_explicit_polys {
                                for ring in pix_rings.iter().rev().take(polygons.len()) {
                                    c.polygon_styled(ring, st.clone());
                                }
                            }
                        }
                    }
                    for ring in &pix_rings {
                        let (mut bx0, mut by0, mut bx1, mut by1) = (
                            f64::INFINITY,
                            f64::INFINITY,
                            f64::NEG_INFINITY,
                            f64::NEG_INFINITY,
                        );
                        for &(px, py) in ring {
                            bx0 = bx0.min(px);
                            by0 = by0.min(py);
                            bx1 = bx1.max(px);
                            by1 = by1.max(py);
                        }
                        obstacles.push_rect(bx0, by0, bx1, by1, 0.35);
                    }
                }

                if !center_x.is_empty()
                    && center_x.len() == center_y.len()
                    && !center_style.is_none()
                    && *center_width > 0.0
                {
                    let cc = center_color.or(*edge_color).unwrap_or(*color);
                    let st = center_style.stroke(c, cc, *center_width).round();
                    let pts: Vec<(f64, f64)> = center_x
                        .iter()
                        .zip(center_y)
                        .filter(|(&xv, &yv)| {
                            xv.is_finite()
                                && yv.is_finite()
                                && (!af.logx || xv > 0.0)
                                && (!af.logy || yv > 0.0)
                        })
                        .map(|(&xv, &yv)| (map_x(xv, af), map_y(yv, af)))
                        .collect();
                    if pts.len() >= 2 {
                        c.polyline_styled(&pts, st);
                        obstacles.push_polyline(pts, 0.8);
                    }
                }
            }
            LayerKind::HistStack {
                edges,
                series,
                uncertainty,
            } => {
                let n = series.first().map_or(0, |s| s.values.len());
                if n > 0 {
                    let e = edges.clone().unwrap_or_else(|| default_edges(n));
                    let y_floor = if f.logy { f.ymin * 0.5 } else { 0.0 };
                    let mut cum = vec![0.0f64; n];
                    for s in series {
                        let mut next = cum.clone();
                        for (dst, &v) in next.iter_mut().zip(&s.values) {
                            if v.is_finite() && v > 0.0 {
                                *dst += v;
                            }
                        }
                        for i in 0..n {
                            if f.logx && e[i + 1] <= 0.0 {
                                continue;
                            }
                            let yb = cum[i].max(y_floor);
                            let yt = next[i].max(y_floor);
                            if yt <= yb {
                                continue;
                            }
                            let x0 = map_x(e[i], &f);
                            let x1 = map_x(e[i + 1], &f);
                            let py_top = map_y(yt, &f);
                            let py_bot = map_y(yb, &f);
                            if s.alpha > 0.0 {
                                c.root_box(x0, py_top, x1, py_bot, s.color, s.alpha);
                            }
                            if let Some(ref pat) = s.hatch {
                                let hc =
                                    s.line_color.unwrap_or_else(|| default_hatch_color(s.color));
                                c.hatch_rect(
                                    x0,
                                    py_top,
                                    x1 - x0,
                                    py_bot - py_top,
                                    pat,
                                    hc,
                                    0.9 * c.line_unit(),
                                    8.0,
                                    0.80,
                                );
                            }
                            obstacles.push_rect(x0, py_top, x1, py_bot, 0.9);
                        }
                        if let Some(lc) = s.line_color {
                            if s.line_width > 0.0 {
                                let pen = Stroke::solid(lc, s.line_width * c.line_unit());
                                let mut pts = Vec::with_capacity(2 * n + 2);
                                for i in 0..n {
                                    if f.logx && e[i + 1] <= 0.0 {
                                        continue;
                                    }
                                    let x0 = map_x(e[i], &f);
                                    let x1 = map_x(e[i + 1], &f);
                                    let yt = map_y(next[i].max(y_floor), &f);
                                    pts.push((x0, yt));
                                    pts.push((x1, yt));
                                }
                                c.polyline(&pts, &pen);
                            }
                        }
                        cum = next;
                    }
                    // Total uncertainty band on top of stack
                    if let Some(ref unc) = uncertainty {
                        for i in 0..n {
                            if f.logx && e[i + 1] <= 0.0 {
                                continue;
                            }
                            let lo = (cum[i] - unc.errors_lo[i].max(0.0)).max(y_floor);
                            let hi = (cum[i] + unc.errors_hi[i].max(0.0)).max(y_floor);
                            if hi <= lo {
                                continue;
                            }
                            let x0 = map_x(e[i], &f);
                            let x1 = map_x(e[i + 1], &f);
                            let py_top = map_y(hi, &f);
                            let py_bot = map_y(lo, &f);
                            if let Some(fc) = unc.fill {
                                c.root_box(x0, py_top, x1, py_bot, fc, unc.alpha);
                            }
                            if let Some(ref pat) = unc.hatch {
                                let hatch_a = if unc.fill.is_none() && unc.alpha > 0.0 {
                                    unc.alpha.max(0.70)
                                } else {
                                    unc.alpha
                                };
                                c.hatch_rect(
                                    x0,
                                    py_top,
                                    x1 - x0,
                                    py_bot - py_top,
                                    pat,
                                    unc.color,
                                    1.0 * c.line_unit(),
                                    7.5,
                                    hatch_a,
                                );
                            }
                            obstacles.push_rect(x0, py_top, x1, py_bot, 0.75);
                        }
                    }
                }
            }
            LayerKind::Hist {
                edges,
                values,
                errors_lo,
                errors_hi,
                draw,
                color,
                alpha,
                style,
                width,
                hatch,
                error_style,
                error_color,
                error_hatch,
                axis,
                ..
            } => {
                let af = frame_for(*axis);
                let n = values.len();
                if n > 0 {
                    let e = edges.clone().unwrap_or_else(|| default_edges(n));
                    let y_floor = if af.logy { af.ymin * 0.5 } else { 0.0 };
                    match draw {
                        HistDraw::StepFilled => {
                            let mut poly = Vec::with_capacity(2 * n + 2);
                            let y_base = map_y(y_floor, af);
                            for i in 0..n {
                                if af.logx && e[i + 1] <= 0.0 {
                                    continue;
                                }
                                let x0 = map_x(e[i], af);
                                let x1 = map_x(e[i + 1], af);
                                let yt = map_y(values[i].max(y_floor), af);
                                if poly.is_empty() {
                                    poly.push((x0, y_base));
                                }
                                poly.push((x0, yt));
                                poly.push((x1, yt));
                                obstacles.push_rect(x0, yt, x1, y_base, 0.75);
                            }
                            if let Some(&(last_x, _)) = poly.last() {
                                poly.push((last_x, y_base));
                                if *alpha > 0.0 {
                                    c.fill_alpha(&poly, *color, *alpha);
                                }
                                if let Some(ref pat) = hatch {
                                    c.hatch_polygon(
                                        &poly,
                                        pat,
                                        *color,
                                        1.0 * c.line_unit(),
                                        8.5,
                                        0.80,
                                    );
                                }
                            }
                        }
                        HistDraw::Bar => {
                            for i in 0..n {
                                if af.logx && e[i + 1] <= 0.0 {
                                    continue;
                                }
                                let x0 = map_x(e[i], af);
                                let x1 = map_x(e[i + 1], af);
                                let bw = (x1 - x0) * 0.82;
                                let bx0 = 0.5 * (x0 + x1) - 0.5 * bw;
                                let bx1 = bx0 + bw;
                                let yt = map_y(values[i].max(y_floor), af);
                                let yb = map_y(y_floor, af);
                                if *alpha > 0.0 {
                                    c.root_box(bx0, yt, bx1, yb, *color, *alpha);
                                }
                                if let Some(ref pat) = hatch {
                                    c.hatch_rect(
                                        bx0,
                                        yt,
                                        bx1 - bx0,
                                        yb - yt,
                                        pat,
                                        *color,
                                        1.0 * c.line_unit(),
                                        8.5,
                                        0.80,
                                    );
                                }
                                obstacles.push_rect(bx0, yt, bx1, yb, 0.8);
                            }
                        }
                        HistDraw::Step | HistDraw::None => {}
                    }

                    // Error overlays
                    if *error_style != HistErrorStyle::None {
                        if let (Some(el), Some(eh)) = (errors_lo.as_deref(), errors_hi.as_deref()) {
                            let ec = error_color.unwrap_or(*color);
                            match error_style {
                                HistErrorStyle::Band | HistErrorStyle::Hatch => {
                                    for i in 0..n {
                                        if af.logx && e[i + 1] <= 0.0 {
                                            continue;
                                        }
                                        let lo = (values[i] - el[i].max(0.0)).max(y_floor);
                                        let hi = (values[i] + eh[i].max(0.0)).max(y_floor);
                                        if hi <= lo {
                                            continue;
                                        }
                                        let x0 = map_x(e[i], af);
                                        let x1 = map_x(e[i + 1], af);
                                        let py_t = map_y(hi, af);
                                        let py_b = map_y(lo, af);
                                        if *error_style == HistErrorStyle::Band {
                                            c.root_box(x0, py_t, x1, py_b, ec, 0.25);
                                        } else {
                                            c.hatch_rect(
                                                x0,
                                                py_t,
                                                x1 - x0,
                                                py_b - py_t,
                                                error_hatch,
                                                ec,
                                                1.0 * c.line_unit(),
                                                8.0,
                                                0.80,
                                            );
                                        }
                                    }
                                }
                                HistErrorStyle::Bars => {
                                    let pen = Stroke::solid(ec, 1.5 * c.line_unit());
                                    for i in 0..n {
                                        if af.logx && e[i + 1] <= 0.0 {
                                            continue;
                                        }
                                        let xm = 0.5 * (map_x(e[i], af) + map_x(e[i + 1], af));
                                        let py_t =
                                            map_y((values[i] + eh[i].max(0.0)).max(y_floor), af);
                                        let py_b =
                                            map_y((values[i] - el[i].max(0.0)).max(y_floor), af);
                                        c.line(xm, py_b, xm, py_t, &pen);
                                    }
                                }
                                HistErrorStyle::None => {}
                            }
                        }
                    }

                    // Step outline
                    if matches!(draw, HistDraw::Step | HistDraw::StepFilled)
                        && !style.is_none()
                        && *width > 0.0
                    {
                        let pen = style.stroke(c, *color, *width);
                        let mut pts = Vec::with_capacity(2 * n + 2);
                        let mut prev_pos = false;
                        for i in 0..n {
                            if af.logx && e[i + 1] <= 0.0 {
                                continue;
                            }
                            let x0 = map_x(e[i], af);
                            let x1 = map_x(e[i + 1], af);
                            let v = values[i];
                            if af.logy && v <= 0.0 {
                                if prev_pos {
                                    pts.push((x0, af.bottom));
                                    c.polyline(&pts, &pen);
                                    obstacles.push_polyline(std::mem::take(&mut pts), 0.9);
                                    prev_pos = false;
                                }
                                continue;
                            }
                            let yt = map_y(v.max(y_floor), af);
                            if !prev_pos && af.logy {
                                pts.push((x0, af.bottom));
                            }
                            pts.push((x0, yt));
                            pts.push((x1, yt));
                            prev_pos = true;
                        }
                        if pts.len() >= 2 {
                            if af.logy && prev_pos {
                                if let Some(&(lx, _)) = pts.last() {
                                    pts.push((lx, af.bottom));
                                }
                            }
                            c.polyline(&pts, &pen);
                            obstacles.push_polyline(pts, 0.9);
                        }
                    }
                }
            }
            LayerKind::Bars {
                x,
                edges,
                values,
                baseline,
                width_frac,
                color,
                pos_color,
                neg_color,
                alpha,
                hatch,
                edge_color,
                horizontal,
                axis,
                ..
            } => {
                let af = frame_for(*axis);
                let n = values.len();
                let (centers, hw_lo, hw_hi) =
                    resolve_data_centers_and_widths(n, edges.as_deref(), x.as_deref());
                let stroke = edge_color.map(|ec| Stroke::solid(ec, 1.0 * c.line_unit()));
                for i in 0..n {
                    let v = values[i];
                    if !v.is_finite() {
                        continue;
                    }
                    let col = if v >= *baseline {
                        pos_color.unwrap_or(*color)
                    } else {
                        neg_color.unwrap_or(*color)
                    };
                    if *horizontal {
                        let y_lo_p = map_y(centers[i] - hw_lo[i] * width_frac, af);
                        let y_hi_p = map_y(centers[i] + hw_hi[i] * width_frac, af);
                        let x_base = map_x(*baseline, af);
                        let x_val = map_x(v, af);
                        let (rx0, rx1) = (x_base.min(x_val), x_base.max(x_val));
                        let (ry0, ry1) = (y_hi_p.min(y_lo_p), y_hi_p.max(y_lo_p));
                        if rx1 > rx0 + 0.1 && ry1 > ry0 + 0.1 {
                            if *alpha > 0.0 {
                                c.root_box(rx0, ry0, rx1, ry1, col, *alpha);
                            }
                            if let Some(ref pat) = hatch {
                                c.hatch_rect(
                                    rx0,
                                    ry0,
                                    rx1 - rx0,
                                    ry1 - ry0,
                                    pat,
                                    col,
                                    1.0 * c.line_unit(),
                                    8.0,
                                    0.80,
                                );
                            }
                            if let Some(ref st) = stroke {
                                c.rect(rx0, ry0, rx1 - rx0, ry1 - ry0, None, Some(st));
                            }
                            obstacles.push_rect(rx0, ry0, rx1, ry1, 0.85);
                        }
                    } else {
                        let x_lo_p = map_x(centers[i] - hw_lo[i] * width_frac, af);
                        let x_hi_p = map_x(centers[i] + hw_hi[i] * width_frac, af);
                        let y_base = map_y(*baseline, af);
                        let y_val = map_y(v, af);
                        let (rx0, rx1) = (x_lo_p.min(x_hi_p), x_lo_p.max(x_hi_p));
                        let (ry0, ry1) = (y_base.min(y_val), y_base.max(y_val));
                        if rx1 > rx0 + 0.1 && ry1 > ry0 + 0.1 {
                            if *alpha > 0.0 {
                                c.root_box(rx0, ry0, rx1, ry1, col, *alpha);
                            }
                            if let Some(ref pat) = hatch {
                                c.hatch_rect(
                                    rx0,
                                    ry0,
                                    rx1 - rx0,
                                    ry1 - ry0,
                                    pat,
                                    col,
                                    1.0 * c.line_unit(),
                                    8.0,
                                    0.80,
                                );
                            }
                            if let Some(ref st) = stroke {
                                c.rect(rx0, ry0, rx1 - rx0, ry1 - ry0, None, Some(st));
                            }
                            obstacles.push_rect(rx0, ry0, rx1, ry1, 0.85);
                        }
                    }
                }
            }
            LayerKind::Contours {
                x_centers,
                y_centers,
                values,
                from_heatmap,
                levels,
                smooth,
                labels,
                label_fmt,
                color,
                width,
                style,
                ..
            } => {
                let grid_src = if let (Some(xc), Some(yc), Some(vals)) =
                    (x_centers.as_ref(), y_centers.as_ref(), values.as_ref())
                {
                    Some((xc.as_slice(), yc.as_slice(), vals.as_slice()))
                } else if *from_heatmap {
                    resolved_hm.as_ref().map(|hm| {
                        (
                            hm.x_centers.as_slice(),
                            hm.y_centers.as_slice(),
                            hm.values.as_slice(),
                        )
                    })
                } else {
                    None
                };
                if let Some((xc, yc, grid)) = grid_src {
                    let eff_levels: Vec<f64> = if !levels.is_empty() {
                        levels.clone()
                    } else {
                        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                        for r in grid {
                            for &v in r {
                                if v.is_finite() {
                                    lo = lo.min(v);
                                    hi = hi.max(v);
                                }
                            }
                        }
                        if lo.is_finite() && hi.is_finite() && hi > lo {
                            (1..=5).map(|k| lo + (hi - lo) * k as f64 / 6.0).collect()
                        } else {
                            Vec::new()
                        }
                    };
                    let st = style.stroke(c, *color, *width).round();
                    for &lvl in &eff_levels {
                        let polys = extract_contours(xc, yc, grid, lvl, *smooth);
                        for poly in &polys {
                            let pts: Vec<(f64, f64)> = poly
                                .points
                                .iter()
                                .filter(|&&(xv, yv)| {
                                    xv.is_finite()
                                        && yv.is_finite()
                                        && (!f.logx || xv > 0.0)
                                        && (!f.logy || yv > 0.0)
                                })
                                .map(|&(xv, yv)| (map_x(xv, &f), map_y(yv, &f)))
                                .collect();
                            if pts.len() >= 2 {
                                c.polyline_styled(&pts, st.clone());
                                obstacles.push_polyline(pts, 0.9);
                            }
                            if *labels {
                                if let Some((lx, ly, ang)) = contour_label_placement(
                                    poly,
                                    (f.xmin, f.xmax),
                                    (f.ymin, f.ymax),
                                ) {
                                    let raw_px = map_x(lx, &f);
                                    let raw_py = map_y(ly, &f);
                                    let txt = format_num(lvl, label_fmt);
                                    let lsz = 0.024;
                                    let tsz = Latex::new(&txt, 0.0, 0.0, lsz, font, 22).size(&pad);
                                    let pw = tsz.width + 7.0;
                                    let ph = tsz.height() + 4.0;
                                    let rad = ang.to_radians();
                                    let (ca, sa) = (rad.cos().abs(), rad.sin().abs());
                                    let eff_pw = pw * ca + ph * sa;
                                    let eff_ph = pw * sa + ph * ca;
                                    let x_lo = f.x0 + 0.5 * eff_pw + 4.0;
                                    let x_hi = f.x1 - 0.5 * eff_pw - 4.0;
                                    let y_lo = f.top + 0.5 * eff_ph + 4.0;
                                    let y_hi = f.bottom - 0.5 * eff_ph - 4.0;
                                    let px = if x_lo <= x_hi {
                                        raw_px.clamp(x_lo, x_hi)
                                    } else {
                                        0.5 * (f.x0 + f.x1)
                                    };
                                    let py = if y_lo <= y_hi {
                                        raw_py.clamp(y_lo, y_hi)
                                    } else {
                                        0.5 * (f.top + f.bottom)
                                    };
                                    // Draw a contrast-aware rotated pill behind inline contour labels for readability.
                                    let (pill_col, pill_alpha) = if luminance(*color) > 0.65 {
                                        (Color(0.10, 0.12, 0.16), 0.78)
                                    } else {
                                        (Color::WHITE, 0.88)
                                    };
                                    c.begin_rotate(ang, pix(px), pix(py));
                                    c.rounded_rect(
                                        pix(px) - 0.5 * pw,
                                        pix(py) - 0.5 * ph,
                                        pw,
                                        ph,
                                        3.0,
                                        Some(pill_col),
                                        pill_alpha,
                                        None,
                                    );
                                    c.end_group();
                                    let mut ltx = Latex::new(&txt, pix(px), pix(py), lsz, font, 22)
                                        .color(*color);
                                    if ang.abs() > 1e-6 {
                                        ltx = ltx.angle(ang);
                                    }
                                    ltx.draw(c, &pad);
                                }
                            }
                        }
                    }
                }
            }
            LayerKind::VLine {
                x,
                color,
                style,
                width,
                label,
                label_y,
                label_angle,
            } => {
                if !(f.logx && *x <= 0.0) && x.is_finite() {
                    let u = f.ux(*x);
                    if u >= f.ux_min() && u <= f.ux_max() {
                        let px = f.px(u);
                        if !style.is_none() && *width > 0.0 {
                            let pen = style.stroke(c, *color, *width);
                            c.line(px, f.top, px, f.bottom, &pen);
                        }
                        if !label.is_empty() {
                            let ly_frac = label_y.unwrap_or(0.95).clamp(0.05, 0.98);
                            let py = f.bottom - ly_frac * fh;
                            let right_side = px <= f.x0 + 0.5 * fw + 1.0;
                            let (lx, align) = if right_side {
                                (px + 7.0, 13)
                            } else {
                                (px - 7.0, 33)
                            };
                            let mut ltx = Latex::new(label, pix(lx), pix(py), 0.027, font, align)
                                .color(*color);
                            if label_angle.abs() > 1e-6 {
                                ltx = ltx.angle(*label_angle);
                            }
                            ltx.draw(c, &pad);
                            let sz = Latex::new(label, 0.0, 0.0, 0.027, font, align).size(&pad);
                            let bx0 = if right_side { lx } else { lx - sz.width };
                            obstacles.push_rect(bx0, py, bx0 + sz.width, py + sz.height(), 1.5);
                        }
                    }
                }
            }
            LayerKind::HLine {
                y,
                color,
                style,
                width,
                label,
                label_x,
                axis,
            } => {
                let af = frame_for(*axis);
                if !(af.logy && *y <= 0.0) && y.is_finite() {
                    let v = af.uy(*y);
                    if v >= af.uy_min() && v <= af.uy_max() {
                        let py = af.py(v);
                        if !style.is_none() && *width > 0.0 {
                            let pen = style.stroke(c, *color, *width);
                            c.line(af.x0, py, af.x1, py, &pen);
                        }
                        if !label.is_empty() {
                            let lx_frac = label_x.unwrap_or(0.98).clamp(0.02, 0.99);
                            let px = af.x0 + lx_frac * fw;
                            let align = if lx_frac > 0.65 {
                                31
                            } else if lx_frac < 0.35 {
                                11
                            } else {
                                21
                            };
                            Latex::new(label, pix(px), pix(py - 5.0), 0.027, font, align)
                                .color(*color)
                                .draw(c, &pad);
                        }
                    }
                }
            }
            LayerKind::Curve {
                segments,
                color,
                width,
                style,
                alpha,
                round,
                glow_alpha,
                glow_width,
                marker,
                marker_size,
                marker_edge,
                clip_markers,
                axis,
                ..
            } => {
                let af = frame_for(*axis);
                let cm = clip_markers.unwrap_or(true);
                for seg in segments {
                    let mut sub = Vec::new();
                    let mut sub_data = Vec::new();
                    let mut flush =
                        |pts: &mut Vec<(f64, f64)>, dpts: &mut Vec<(f64, f64, f64, f64)>| {
                            if !style.is_none() && *width > 0.0 && pts.len() >= 2 {
                                if let Some(ga) = glow_alpha {
                                    let gw = glow_width.unwrap_or((*width * 2.6).max(*width + 3.0));
                                    let halo = Stroke::solid(*color, gw * c.line_unit())
                                        .round()
                                        .with_alpha(*ga);
                                    c.polyline_styled(pts, halo);
                                }
                                let base = style.stroke(c, *color, *width);
                                let st = if *round {
                                    base.round().with_alpha(*alpha)
                                } else {
                                    base.with_alpha(*alpha)
                                };
                                c.polyline_styled(pts, st);
                                obstacles.push_polyline(pts.clone(), 1.0);
                            }
                            if let Some(m) = marker {
                                for &(xd, yd, px, py) in dpts.iter() {
                                    obstacles.push_point(px, py, 1.0);
                                    if cm {
                                        draw_marker_with_edge(
                                            c,
                                            *m,
                                            px,
                                            py,
                                            *marker_size,
                                            *color,
                                            *marker_edge,
                                        );
                                    } else if af.contains(af.ux(xd), af.uy(yd)) {
                                        unclipped_markers.push((
                                            *m,
                                            px,
                                            py,
                                            *marker_size,
                                            *color,
                                            *marker_edge,
                                        ));
                                    }
                                }
                            }
                            pts.clear();
                            dpts.clear();
                        };
                    for &(xv, yv) in seg {
                        if xv.is_finite()
                            && yv.is_finite()
                            && (!af.logx || xv > 0.0)
                            && (!af.logy || yv > 0.0)
                        {
                            let (px, py) = (map_x(xv, af), map_y(yv, af));
                            sub.push((px, py));
                            sub_data.push((xv, yv, px, py));
                        } else {
                            flush(&mut sub, &mut sub_data);
                        }
                    }
                    flush(&mut sub, &mut sub_data);
                }
            }
            LayerKind::ErrorRows {
                y_positions,
                values,
                stat_lo,
                stat_hi,
                tot_lo,
                tot_hi,
                color,
                marker,
                marker_size,
                ..
            } => {
                let outer_pen = Stroke::solid(*color, 1.9 * c.line_unit());
                let inner_pen = Stroke::solid(*color, 4.2 * c.line_unit());
                let cap = 5.0;
                // When paired with categorical y-axis [0..N], integer 0..N positions center on bin midpoints k + 0.5.
                let shift_half = !panel.y_axis.categories.is_empty()
                    && panel.y_axis.range.is_none()
                    && y_positions.as_ref().is_some_and(|yp| {
                        yp.len() == values.len()
                            && yp
                                .iter()
                                .enumerate()
                                .all(|(k, &v)| (v - k as f64).abs() < 1e-9)
                    });
                for (i, &val) in values.iter().enumerate() {
                    if !val.is_finite() {
                        continue;
                    }
                    let yv = y_positions
                        .as_ref()
                        .and_then(|yp| yp.get(i).copied())
                        .map(|v| if shift_half { v + 0.5 } else { v })
                        .unwrap_or(i as f64 + 0.5);
                    if !yv.is_finite() {
                        continue;
                    }
                    let px = map_x(val, &f);
                    let py = map_y(yv, &f);
                    if let (Some(tl), Some(th)) = (
                        tot_lo.as_ref().and_then(|a| a.get(i).copied()),
                        tot_hi.as_ref().and_then(|a| a.get(i).copied()),
                    ) {
                        let x_lo = map_x(val - tl.max(0.0), &f);
                        let x_hi = map_x(val + th.max(0.0), &f);
                        c.line(x_lo, py, x_hi, py, &outer_pen);
                        if tl > 0.0 {
                            c.line(x_lo, py - cap, x_lo, py + cap, &outer_pen);
                        }
                        if th > 0.0 {
                            c.line(x_hi, py - cap, x_hi, py + cap, &outer_pen);
                        }
                        obstacles.push_segment((x_lo, py), (x_hi, py), 0.9);
                    }
                    if let (Some(sl), Some(sh)) = (
                        stat_lo.as_ref().and_then(|a| a.get(i).copied()),
                        stat_hi.as_ref().and_then(|a| a.get(i).copied()),
                    ) {
                        if sl > 0.0 || sh > 0.0 {
                            c.line(
                                map_x(val - sl.max(0.0), &f),
                                py,
                                map_x(val + sh.max(0.0), &f),
                                py,
                                &inner_pen,
                            );
                        }
                    }
                    if let Some(m) = marker {
                        draw_marker_with_edge(c, *m, px, py, *marker_size, *color, None);
                    }
                    obstacles.push_point(px, py, 1.0);
                }
            }
            LayerKind::Data {
                edges,
                x,
                values,
                errors_lo,
                errors_hi,
                x_err,
                syst_lo,
                syst_hi,
                error_mode,
                color,
                marker,
                marker_size,
                marker_edge,
                clip_markers,
                draw_zero_bars,
                offscale_arrows,
                axis,
                ..
            } => {
                let af = frame_for(*axis);
                let n = values.len();
                let (xs, hw_lo, hw_hi) =
                    resolve_data_centers_and_widths(n, edges.as_deref(), x.as_deref());
                let (elo, ehi) = data_errors(
                    values,
                    errors_lo.as_deref(),
                    errors_hi.as_deref(),
                    *error_mode,
                );
                let bar_pen = Stroke::solid(*color, 1.6 * c.line_unit());
                let cm = clip_markers.unwrap_or(true);
                let arrow_col = if *color == Color::BLACK {
                    Color::hex("#BD1F01").unwrap_or(*color)
                } else {
                    *color
                };

                for i in 0..n {
                    let xv = xs[i];
                    let yv = values[i];
                    if !xv.is_finite() || !yv.is_finite() || (af.logx && xv <= 0.0) {
                        continue;
                    }
                    let ux = af.ux(xv);
                    if ux < af.ux_min() - 1e-9 || ux > af.ux_max() + 1e-9 {
                        continue;
                    }
                    let px = af.px(ux);
                    let dl = elo[i].max(0.0);
                    let dh = ehi[i].max(0.0);

                    // Zero-count handling on log_y (Garwood upward bar from axis floor).
                    if af.logy && yv <= 0.0 {
                        if *draw_zero_bars && dh > 0.0 {
                            let y_top_v = yv + dh;
                            if y_top_v > af.ymin {
                                let py_top = map_y(y_top_v, af).max(af.top);
                                c.line(px, af.bottom, px, py_top, &bar_pen);
                                obstacles.push_segment((px, af.bottom), (px, py_top), 0.7);
                            }
                        }
                        continue;
                    }

                    // Off-scale point above top or below bottom.
                    if yv > af.ymax {
                        if yv - dl < af.ymax {
                            let py_bot = map_y(
                                (yv - dl).max(if af.logy { af.ymin } else { f64::NEG_INFINITY }),
                                af,
                            )
                            .min(af.bottom);
                            c.line(px, af.top, px, py_bot, &bar_pen);
                        }
                        if *offscale_arrows {
                            offscale_marks.push((px, true, arrow_col));
                        }
                        continue;
                    }
                    if yv < af.ymin {
                        if yv + dh > af.ymin {
                            let py_top = map_y(yv + dh, af).max(af.top);
                            c.line(px, af.bottom, px, py_top, &bar_pen);
                        }
                        if *offscale_arrows {
                            offscale_marks.push((px, false, arrow_col));
                        }
                        continue;
                    }

                    let py = map_y(yv, af);
                    // Optional systematic boxes
                    if let (Some(sl), Some(sh)) = (
                        syst_lo.as_ref().and_then(|a| a.get(i).copied()),
                        syst_hi.as_ref().and_then(|a| a.get(i).copied()),
                    ) {
                        if sl > 0.0 || sh > 0.0 {
                            let bx0 = (px - 6.0).max(af.x0);
                            let bx1 = (px + 6.0).min(af.x1);
                            let by_t = map_y(yv + sh.max(0.0), af).max(af.top);
                            let by_b = map_y(
                                (yv - sl.max(0.0)).max(if af.logy {
                                    af.ymin * 0.5
                                } else {
                                    f64::NEG_INFINITY
                                }),
                                af,
                            )
                            .min(af.bottom);
                            c.root_box(bx0, by_t, bx1, by_b, *color, 0.20);
                        }
                    }
                    // Optional horizontal error bar
                    match x_err {
                        XErrSpec::BinWidth => {
                            let xl = map_x(xv - hw_lo[i], af).max(af.x0);
                            let xr = map_x(xv + hw_hi[i], af).min(af.x1);
                            c.line(xl, py, xr, py, &bar_pen);
                        }
                        XErrSpec::Values(ref xe) => {
                            if let Some(&dx) = xe.get(i) {
                                if dx > 0.0 && dx.is_finite() {
                                    let xl = map_x(xv - dx, af).max(af.x0);
                                    let xr = map_x(xv + dx, af).min(af.x1);
                                    c.line(xl, py, xr, py, &bar_pen);
                                }
                            }
                        }
                        XErrSpec::None => {}
                    }
                    // Vertical error bar
                    if dl > 0.0 || dh > 0.0 {
                        let lo_v = if af.logy {
                            (yv - dl).max(af.ymin * 0.5)
                        } else {
                            yv - dl
                        };
                        let hi_v = yv + dh;
                        let py_bot = map_y(lo_v, af).min(af.bottom);
                        let py_top = map_y(hi_v, af).max(af.top);
                        c.line(px, py_bot, px, py_top, &bar_pen);
                        obstacles.push_segment((px, py_bot), (px, py_top), 0.7);
                    }
                    // Marker (skip marker for N=0 when draw_zero_bars & linear y has zero value & zero marker? No, on linear y N=0 sits cleanly at 0 unless log_y!)
                    if let Some(m) = marker {
                        if !(yv == 0.0 && dl == 0.0 && dh == 0.0 && !*draw_zero_bars) {
                            obstacles.push_point(px, py, 1.0);
                            if cm {
                                draw_marker_with_edge(
                                    c,
                                    *m,
                                    px,
                                    py,
                                    *marker_size,
                                    *color,
                                    *marker_edge,
                                );
                            } else {
                                unclipped_markers.push((
                                    *m,
                                    px,
                                    py,
                                    *marker_size,
                                    *color,
                                    *marker_edge,
                                ));
                            }
                        }
                    }
                }
            }
            LayerKind::Arrow {
                x1,
                y1,
                x2,
                y2,
                coords,
                color,
                width,
                style,
                both_ends,
                head_len,
                head_w,
                text,
                text_pos,
                draw_box,
                box_bg,
                box_border,
                text_size,
            } => {
                let to_px = |xv: f64, yv: f64| -> Option<(f64, f64)> {
                    match coords {
                        AnnotationCoords::Data => {
                            if (f.logx && xv <= 0.0) || (f.logy && yv <= 0.0) {
                                return None;
                            }
                            Some((map_x(xv, &f), map_y(yv, &f)))
                        }
                        AnnotationCoords::Axes => Some((f.x0 + xv * fw, f.bottom - yv * fh)),
                        AnnotationCoords::Ndc => Some((pl.pad_rect.x(xv), pl.pad_rect.y(yv))),
                    }
                };
                if let (Some((px1, py1)), Some((px2, py2))) = (to_px(*x1, *y1), to_px(*x2, *y2)) {
                    let hl = head_len.unwrap_or((*width * 4.6).clamp(7.5, 16.0));
                    let hw = head_w.unwrap_or((*width * 3.4).clamp(5.5, 13.0));
                    let st = style.stroke(c, *color, *width).round();
                    c.arrow(px1, py1, px2, py2, st, hl, hw, *both_ends);
                    obstacles.push_segment((px1, py1), (px2, py2), 1.0);

                    if let Some(ref txt) = text {
                        let dx = px2 - px1;
                        let dy = py2 - py1;
                        let (tx, ty, align) = match text_pos {
                            ArrowTextPos::Start => {
                                let al = if dx > 8.0 {
                                    32
                                } else if dx < -8.0 {
                                    12
                                } else if dy > 0.0 {
                                    21
                                } else {
                                    23
                                };
                                let off_x = if dx > 8.0 {
                                    -5.0
                                } else if dx < -8.0 {
                                    5.0
                                } else {
                                    0.0
                                };
                                let off_y = if dx.abs() <= 8.0 {
                                    if dy > 0.0 {
                                        -5.0
                                    } else {
                                        5.0
                                    }
                                } else {
                                    0.0
                                };
                                (px1 + off_x, py1 + off_y, al)
                            }
                            ArrowTextPos::End => {
                                let al = if dx > 8.0 {
                                    12
                                } else if dx < -8.0 {
                                    32
                                } else {
                                    22
                                };
                                (
                                    px2 + if dx > 8.0 {
                                        6.0
                                    } else if dx < -8.0 {
                                        -6.0
                                    } else {
                                        0.0
                                    },
                                    py2,
                                    al,
                                )
                            }
                            ArrowTextPos::Mid => (0.5 * (px1 + px2), 0.5 * (py1 + py2) - 8.0, 21),
                        };
                        let bg_opt = draw_box.then_some((*box_bg, 0.94));
                        let border_opt = if *draw_box { *box_border } else { None };
                        let (eff_tx, eff_ty) = if *draw_box {
                            clamp_multiline_box_anchor(
                                txt, tx, ty, *text_size, font, align, &pad, &f,
                            )
                        } else {
                            (tx, ty)
                        };
                        draw_multiline_box(
                            c, &pad, txt, eff_tx, eff_ty, *text_size, font, align, *color, 0.0,
                            bg_opt, border_opt, 4.0,
                        );
                    }
                }
            }
            LayerKind::Annotation {
                text,
                x,
                y,
                coords,
                angle,
                angle_data,
                color,
                size,
                align,
                clip,
                bg,
                bg_alpha,
                border,
                rx,
            } => {
                if !*clip {
                    unclipped_annotations.push(li);
                    continue;
                }
                draw_annotation_layer(
                    c,
                    &pad,
                    &pl.pad_rect,
                    &f,
                    font,
                    text,
                    *x,
                    *y,
                    *coords,
                    *angle,
                    *angle_data,
                    *color,
                    *size,
                    *align,
                    *bg,
                    *bg_alpha,
                    *border,
                    *rx,
                    &mut obstacles,
                );
            }
        }
    }

    c.end_clip();

    // Unclipped markers (drawn cleanly over frame edges without clipping).
    for (m, px, py, ms, col, edge) in unclipped_markers {
        draw_marker_with_edge(c, m, px, py, ms, col, edge);
    }

    // Crisp off-scale upward/downward arrows right inside the top/bottom frame border.
    for (px, is_up, col) in offscale_marks {
        let stem_pen = Stroke::solid(col, 1.7 * c.line_unit());
        if is_up {
            let cy = f.top + 8.5;
            c.line(px, cy + 7.5, px, cy + 1.0, &stem_pen);
            c.triangle_marker(px, cy, 90.0, 9.0, Some(col), None);
        } else {
            let cy = f.bottom - 8.5;
            c.line(px, cy - 7.5, px, cy - 1.0, &stem_pen);
            c.triangle_marker(px, cy, -90.0, 9.0, Some(col), None);
        }
    }

    // Unclipped annotations.
    for li in unclipped_annotations {
        if let LayerKind::Annotation {
            text,
            x,
            y,
            coords,
            angle,
            angle_data,
            color,
            size,
            align,
            bg,
            bg_alpha,
            border,
            rx,
            ..
        } = &panel.layers[li].kind
        {
            draw_annotation_layer(
                c,
                &pad,
                &pl.pad_rect,
                &f,
                font,
                text,
                *x,
                *y,
                *coords,
                *angle,
                *angle_data,
                *color,
                *size,
                *align,
                *bg,
                *bg_alpha,
                *border,
                *rx,
                &mut obstacles,
            );
        }
    }

    // Axes & frame border (drawn AFTER clipped data so spines & ticks are crisp!).
    draw_panel_axes(c, spec, pl, &f, f_y2.as_ref(), &xdiv, &ydiv, &pad);

    // Colorbar (drawn outside frame.x1 when enabled).
    if pl.has_colorbar {
        if let (Some(ref cb), Some((cx1, cx2))) = (&resolved_cb, pl.colorbar_x) {
            let label_sz = if pl.is_inset { 0.032 } else { 0.034 };
            let title_sz = if pl.is_inset { 0.036 } else { 0.038 };
            let tick_clear = match cb.tick_dir {
                TickDir::In => 0.0,
                TickDir::Out => 9.0,
                TickDir::Both => 4.5,
            };
            // Exact pixel offset so colorbar title never drifts on wide 1200px grids or crowds wide/negative ticks!
            let max_tick_w = if let Some(zl) = cb.z_levels.as_deref().filter(|zl| zl.len() >= 2) {
                zl.iter()
                    .map(|&v| {
                        let s = axis::format_g(v, 5);
                        Latex::new(&s, 0.0, 0.0, label_sz, font, 12)
                            .size(&pad)
                            .width
                    })
                    .fold(0.0f64, f64::max)
            } else {
                let divs = if cb.log_z {
                    axis::log(
                        cb.zmin.max(1e-30),
                        cb.zmax.max(cb.zmin.max(1e-30) * 10.0),
                        10,
                        (f.bottom - f.top) / c.height().max(1.0),
                    )
                } else {
                    axis::linear(cb.zmin, cb.zmax, 510)
                };
                divs.labels
                    .iter()
                    .map(|l| {
                        Latex::new(&l.text, 0.0, 0.0, label_sz, font, 12)
                            .size(&pad)
                            .width
                    })
                    .fold(0.0f64, f64::max)
            };
            let max_dx = (c.width() - cx2 - 14.0).max(54.0);
            let desired_dx = ((max_tick_w + 26.0).max(54.0) + tick_clear).min(max_dx);
            let title_offset = desired_dx / (1.6 * title_sz * c.width().max(1.0));
            let pal = PaletteAxis {
                x1: cx1,
                x2: cx2,
                bottom: f.bottom,
                top: f.top,
                canvas: (c.width(), c.height()),
                colors: &cb.colors,
                ndivz: cb.ndivz,
                hmin: cb.zmin,
                hmax: cb.zmax,
                log: cb.log_z,
                label_size: label_sz,
                label_offset: 0.006,
                font,
                tick_size: 0.022,
                title: &cb.title,
                title_size: title_sz,
                title_offset,
            };
            let popts = PaletteOptions::new()
                .reversed(cb.reversed)
                .tick_dir(cb.tick_dir);
            if let Some(ref zl) = cb.z_levels {
                if zl.len() >= 2 {
                    pal.draw_discrete_levels(c, &pad, zl, popts);
                } else {
                    pal.draw_with_options(c, &pad, popts);
                }
            } else {
                pal.draw_with_options(c, &pad, popts);
            }
        }
    }

    // Panel title (above frame / x2_axis / stamp).
    if let (Some(ref title), Some(ty)) = (&panel.title, pl.title_y) {
        let tsz = if pl.is_inset { 0.034 } else { 0.038 };
        Latex::new(title, pix(0.5 * (f.x0 + f.x1)), pix(ty), tsz, font, 21).draw(c, &pad);
    }

    // Per-panel experiment header / stamp (and measured header_bot for auto-legend avoidance).
    let mut header_bot = f.top + 16.0;
    let mut panel_meta = build_panel_meta(spec, panel);
    if pl.show_header {
        let h_size = if pl.is_inset { 0.036 } else { 0.042 };
        // If panel has a secondary top x2_axis and an above-frame header, lift header cleanly above x2_axis!
        let x2_shift = if !panel_meta.theme.label_loc.is_inside()
            || matches!(panel_meta.theme.label_loc, LabelLoc::Split)
            || (panel_meta.theme.experiment == crate::plots::Experiment::Cms
                && matches!(
                    panel_meta.theme.label_loc,
                    LabelLoc::InsideTopLeft | LabelLoc::InsideTopLeftStacked
                )) {
            x2_top_reserve(panel, pad, font)
        } else {
            0.0
        };
        let header_frame = if x2_shift > 0.0 && !panel_meta.theme.label_loc.is_inside() {
            Frame {
                top: f.top - x2_shift,
                ..f
            }
        } else {
            f
        };
        header_bot = panel_meta.theme.draw_experiment_header(
            c,
            &pad,
            &header_frame,
            &panel_meta.cms_label,
            &panel_meta.lumi_label,
            &panel_meta.extra_lines,
            h_size,
        );
        if x2_shift > 0.0 && !panel_meta.theme.label_loc.is_inside() {
            header_bot = f.top + 16.0;
        }
    } else {
        panel_meta.cms_label.clear();
        panel_meta.lumi_label.clear();
        panel_meta.extra_lines.clear();
    }

    // Collect auto legend entries (returned for sidebar use as well).
    let auto_entries = build_auto_legend_entries(panel);
    let final_entries = panel
        .legend
        .as_ref()
        .and_then(|l| l.entries.clone())
        .unwrap_or_else(|| auto_entries.clone());

    // Draw panel-interior legend AFTER all layers (including vlines/hlines/dividers) unless disabled or delegated to sidebar.
    let explicit_panel_legend = panel.legend.is_some();
    let skip_for_sidebar = sidebar_claims_legend && !explicit_panel_legend;
    if !skip_for_sidebar && !final_entries.is_empty() {
        let lspec = panel.legend.clone().unwrap_or_default();
        if lspec.placement != LegendPlacement::None {
            let frame = lspec.frame.unwrap_or(theme.legend_frame);
            let bg = lspec.bg.unwrap_or(Color::WHITE);
            let alpha = lspec.alpha.unwrap_or(if frame { 0.96 } else { 0.0 });
            let border = lspec.border.unwrap_or(Color(0.78, 0.78, 0.78));
            let fsz = lspec
                .size
                .unwrap_or(if pl.is_inset { 0.028 } else { 0.029 });
            let mut leg = UnifiedLegend::new(final_entries)
                .ncol(lspec.ncol)
                .font_size(fsz)
                .font(font)
                .frame(frame)
                .bg_color(bg)
                .bg_alpha(alpha)
                .border_color(border)
                .swatch_w(if pl.is_inset { 22.0 } else { 28.0 })
                .swatch_h(if pl.is_inset { 11.0 } else { 13.0 });
            if let Some(t) = lspec.title {
                leg = leg.title(t);
            }

            // Avoid colliding with measured inside-frame experiment headers (e.g. ATLAS + 139 fb^{-1})
            // by tightening column/swatch gaps and smoothly scaling font_size (down to 0.72x).
            let h_size = if pl.is_inset { 0.036 } else { 0.042 };
            let header_box = crate::plots::compute_header_box_measured(
                &f,
                &pad,
                &panel_meta,
                header_bot,
                h_size,
            );
            let mut eff_inset = 14.0f64;
            let max_w_budget: Option<f64> = match (lspec.placement, header_box) {
                (LegendPlacement::TopRight | LegendPlacement::Auto, Some((_, _, hx1, _)))
                    if !panel_meta.theme.label_loc.is_inside_right() =>
                {
                    let avail = (f.x1 - 10.0) - (hx1 + 6.0);
                    (avail > 110.0).then_some(avail)
                }
                (LegendPlacement::TopLeft | LegendPlacement::Auto, Some((hx0, _, _, _)))
                    if panel_meta.theme.label_loc.is_inside_right() =>
                {
                    let avail = (hx0 - 6.0) - (f.x0 + 10.0);
                    (avail > 110.0).then_some(avail)
                }
                (
                    LegendPlacement::TopRight
                    | LegendPlacement::TopLeft
                    | LegendPlacement::BottomRight
                    | LegendPlacement::BottomLeft
                    | LegendPlacement::TopCenter
                    | LegendPlacement::BottomCenter
                    | LegendPlacement::Auto,
                    _,
                ) => Some((fw - 20.0).max(120.0)),
                _ => None,
            };
            if let Some(budget) = max_w_budget {
                if leg.measure(pad).0 > budget {
                    eff_inset = 10.0;
                    if leg.ncol > 1 {
                        leg.col_gap = 11.0;
                    }
                    leg.swatch_w = leg.swatch_w.min(22.0);
                    leg.swatch_gap = leg.swatch_gap.min(6.0);
                    let mut cur_w = leg.measure(pad).0;
                    if cur_w > budget {
                        let min_fsz = (fsz * 0.72).max(0.017);
                        for step in 1..=14 {
                            let frac = 1.0 - (step as f64 / 14.0) * (1.0 - min_fsz / fsz);
                            leg.font_size = (fsz * frac).max(min_fsz);
                            if step >= 8 && leg.ncol > 1 {
                                leg.col_gap = 8.0;
                            }
                            cur_w = leg.measure(pad).0;
                            if cur_w <= budget {
                                break;
                            }
                        }
                    }
                    if cur_w > budget && cur_w <= budget + 3.0 {
                        eff_inset = 8.0;
                    }
                }
            }

            // When a frameless legend has no explicit alpha on a non-heatmap plot and a vertical/horizontal
            // divider (vline/hline) passes behind it, give the legend a clean opaque white backing so
            // dividers never strike across legend entries.
            if !frame && lspec.alpha.is_none() && alpha == 0.0 && !has_heatmap {
                let (lw, lh) = leg.measure(pad);
                let has_inside_left =
                    header_box.is_some() && !panel_meta.theme.label_loc.is_inside_right();
                let has_inside_right =
                    header_box.is_some() && panel_meta.theme.label_loc.is_inside_right();
                let top_left_y = if has_inside_left {
                    header_bot + 6.0
                } else {
                    f.top + 16.0
                };
                let top_right_y = if has_inside_right {
                    header_bot + 6.0
                } else {
                    f.top + 16.0
                };
                let bot_y = (f.bottom - eff_inset - lh).max(f.top + 16.0);
                let center_x = 0.5 * (f.x0 + f.x1) - 0.5 * lw;
                let est_rect = match lspec.placement {
                    LegendPlacement::TopRight | LegendPlacement::Auto | LegendPlacement::None => {
                        Some((
                            f.x1 - eff_inset - lw,
                            top_right_y,
                            f.x1 - eff_inset,
                            top_right_y + lh,
                        ))
                    }
                    LegendPlacement::TopLeft => Some((
                        f.x0 + eff_inset,
                        top_left_y,
                        f.x0 + eff_inset + lw,
                        top_left_y + lh,
                    )),
                    LegendPlacement::BottomRight => {
                        Some((f.x1 - eff_inset - lw, bot_y, f.x1 - eff_inset, bot_y + lh))
                    }
                    LegendPlacement::BottomLeft => {
                        Some((f.x0 + eff_inset, bot_y, f.x0 + eff_inset + lw, bot_y + lh))
                    }
                    LegendPlacement::TopCenter => {
                        Some((center_x, f.top + 16.0, center_x + lw, f.top + 16.0 + lh))
                    }
                    LegendPlacement::BottomCenter => {
                        Some((center_x, bot_y, center_x + lw, bot_y + lh))
                    }
                    LegendPlacement::Anchor(fx, fy) => {
                        let ax = f.x0 + fx * fw;
                        let ay = f.bottom - fy * fh;
                        Some((ax, ay, ax + lw, ay + lh))
                    }
                    LegendPlacement::OutsideRight => None,
                };
                if let Some((lx0, ly0, lx1, ly1)) = est_rect {
                    let divider_crosses = panel.layers.iter().any(|l| match &l.kind {
                        LayerKind::VLine {
                            x, style, width, ..
                        } if !style.is_none()
                            && *width > 0.0
                            && x.is_finite()
                            && (!f.logx || *x > 0.0) =>
                        {
                            let px = map_x(*x, &f);
                            px >= lx0 - 2.0 && px <= lx1 + 2.0
                        }
                        LayerKind::HLine {
                            y,
                            style,
                            width,
                            axis,
                            ..
                        } if !style.is_none() && *width > 0.0 && y.is_finite() => {
                            let af = frame_for(*axis);
                            if af.logy && *y <= 0.0 {
                                false
                            } else {
                                let py = map_y(*y, af);
                                py >= ly0 - 2.0 && py <= ly1 + 2.0
                            }
                        }
                        _ => false,
                    });
                    if divider_crosses {
                        leg = leg.bg_color(Color::WHITE).bg_alpha(0.92);
                    }
                }
            }

            place_unified_legend(
                c,
                &pad,
                &pl.pad_rect,
                &f,
                &panel_meta,
                header_bot,
                lspec.placement,
                &leg,
                eff_inset,
                &obstacles,
            );
        }
    }

    Ok(auto_entries)
}

#[allow(clippy::too_many_arguments)]
fn draw_annotation_layer(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    font: u16,
    text: &str,
    x: f64,
    y: f64,
    coords: AnnotationCoords,
    angle: Option<f64>,
    angle_data: Option<(f64, f64)>,
    color: Color,
    size: f64,
    align: u8,
    bg: Option<Color>,
    bg_alpha: f64,
    border: Option<Color>,
    rx: f64,
    obstacles: &mut LegendObstacles,
) {
    if text.trim().is_empty() {
        return;
    }
    let pos = match coords {
        AnnotationCoords::Data => {
            if (f.logx && x <= 0.0) || (f.logy && y <= 0.0) {
                None
            } else {
                Some((map_x(x, f), map_y(y, f)))
            }
        }
        AnnotationCoords::Axes => {
            Some((f.x0 + x * (f.x1 - f.x0), f.bottom - y * (f.bottom - f.top)))
        }
        AnnotationCoords::Ndc => Some((pad_rect.x(x), pad_rect.y(y))),
    };
    let Some((px, py)) = pos else { return };

    let resolved_angle = if let Some((dx, dy)) = angle_data {
        let (x0, y0) = match coords {
            AnnotationCoords::Data => (x, y),
            _ => (0.5 * (f.xmin + f.xmax), 0.5 * (f.ymin + f.ymax)),
        };
        let span_x = (f.xmax - f.xmin).abs().max(1e-9);
        let span_y = (f.ymax - f.ymin).abs().max(1e-9);
        let eps = 1e-3;
        let step_x = if f.logx {
            x0.abs().max(f.xmin.max(1e-9)) * eps
        } else {
            span_x * eps
        };
        let step_y = if f.logy {
            y0.abs().max(f.ymin.max(1e-9)) * eps
        } else {
            span_y * eps
        };
        let scale = (step_x / dx.abs().max(1e-12))
            .min(step_y / dy.abs().max(1e-12))
            .min(1.0);
        let (x1, y1) = (x0 + dx * scale, y0 + dy * scale);
        if (!f.logx || (x0 > 0.0 && x1 > 0.0)) && (!f.logy || (y0 > 0.0 && y1 > 0.0)) {
            let dpx = f.px(f.ux(x1)) - f.px(f.ux(x0));
            let dpy = f.py(f.uy(y1)) - f.py(f.uy(y0));
            if dpx.hypot(dpy) > 1e-9 {
                (-dpy).atan2(dpx).to_degrees()
            } else {
                angle.unwrap_or(0.0)
            }
        } else {
            angle.unwrap_or(0.0)
        }
    } else {
        angle.unwrap_or(0.0)
    };

    let bg_opt = bg.map(|bc| (bc, bg_alpha));
    draw_multiline_box(
        c,
        pad,
        text,
        px,
        py,
        size,
        font,
        align,
        color,
        resolved_angle,
        bg_opt,
        border,
        rx,
    );
    // Register obstacle approximate footprint for auto-legend avoidance.
    let sz = Latex::new(
        text.lines().next().unwrap_or(text),
        0.0,
        0.0,
        size,
        font,
        align,
    )
    .size(pad);
    obstacles.push_rect(
        px - 0.5 * sz.width,
        py - 0.5 * sz.height(),
        px + 0.5 * sz.width,
        py + 0.5 * sz.height(),
        1.2,
    );
}

fn build_panel_meta(spec: &FigureSpec, panel: &PanelSpec) -> Meta {
    let mut theme = spec.theme;
    if let Some(loc) = panel.header.as_ref().and_then(|h| h.label_loc) {
        theme.label_loc = loc;
    }
    let cms_label = panel
        .header
        .as_ref()
        .and_then(|h| h.cms_label.clone())
        .unwrap_or_else(|| spec.cms_label.clone());
    let lumi_label = panel
        .header
        .as_ref()
        .and_then(|h| h.lumi_label.clone())
        .unwrap_or_else(|| spec.lumi_label.clone());
    let extra_lines = panel
        .header
        .as_ref()
        .and_then(|h| h.extra_lines.clone())
        .unwrap_or_else(|| spec.extra_lines.clone());
    Meta {
        theme,
        grid: crate::plots::GridConfig::from_theme(theme),
        cms_label,
        lumi_label,
        extra_lines,
        title: panel.title.clone().unwrap_or_default(),
        x_title: panel.x_axis.title.clone(),
        y_title: panel.y_axis.title.clone(),
        log_x: panel.x_axis.log,
        log_y: panel.y_axis.log,
        x_range: panel.x_axis.range,
        y_range: panel.y_axis.range,
        width: spec.width,
        height: spec.height,
        legend_alpha: None,
        legend_bg: None,
        legend_size: None,
        legend_entries: None,
        clip_markers: true,
        vlines: Vec::new(),
        hlines: Vec::new(),
        annotations: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_panel_axes(
    c: &mut Canvas,
    spec: &FigureSpec,
    pl: &PanelLayout,
    f: &Frame,
    f_y2: Option<&Frame>,
    xdiv: &Divisions,
    ydiv: &Divisions,
    pad: &Pad,
) {
    let panel = &spec.panels[pl.panel_idx];
    let theme = spec.theme;
    let font = theme.font;
    let fw = (f.x1 - f.x0).max(1.0);
    let fh = (f.bottom - f.top).max(1.0);
    let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
    let no_grid = Stroke::solid(Color(0.75, 0.75, 0.75), 0.8 * c.line_unit());

    // Frame outline.
    c.rect(f.x0, f.top, fw, fh, None, Some(&black));

    // Scale tick & label sizing consistently against the panel typography `pad` (not thin ratio pad height).
    let ref_dim = pad.height;
    let label_size = panel
        .x_axis
        .label_size
        .unwrap_or(if pl.is_inset { 0.034 } else { 0.036 });
    let y_label_size = panel.y_axis.label_size.unwrap_or(if pl.is_inset {
        0.034
    } else if fh < 145.0 {
        0.032
    } else {
        0.036
    });
    let title_size = if pl.is_inset { 0.038 } else { 0.040 };
    let tick_px = if pl.is_inset { 5.5 } else { 8.5 };
    let x_tick_frac = (tick_px * ref_dim) / (fw * ref_dim).max(1.0);
    let y_tick_frac = (tick_px * ref_dim) / (fh * ref_dim).max(1.0);
    let x_ndiv = if pl.is_inset || fw < 260.0 { 505 } else { 510 };
    let y_ndiv = if pl.is_inset || fh < 190.0 { 505 } else { 510 };

    // 1. Bottom X-axis (categorical OR numeric) + brackets + X-title.
    let mut x_bottom_ink = f.bottom;
    if !panel.x_axis.categories.is_empty() {
        let n_cats = panel.x_axis.categories.len();
        if pl.draw_x_labels {
            let cat = build_categorical_x_axis(panel, f.x0, f.x1, f.bottom, *pad, font);
            cat.draw(c, *pad);
            x_bottom_ink = f.bottom + cat.needed_bottom_margin(*pad);
            if !panel.x_axis.brackets.is_empty() {
                x_bottom_ink = draw_bracket_tiers_styled(
                    c,
                    f.x0,
                    f.x1,
                    n_cats,
                    &panel.x_axis.brackets,
                    x_bottom_ink - 2.0,
                    pl.bracket_font_size,
                    font,
                    Color(0.35, 0.35, 0.35),
                    Color::BLACK,
                    *pad,
                );
            }
        } else {
            // Non-bottom shared-x panel: draw crisp bin-edge ticks on bottom spine without labels.
            let bw = fw / n_cats as f64;
            for k in 0..=n_cats {
                let x = f.x0 + k as f64 * bw;
                c.line(x, f.bottom, x, f.bottom - tick_px * 0.85, &black);
            }
        }
        // Matching top bin-edge ticks when x2_axis is not present.
        if panel.x2_axis.is_none() {
            let bw = fw / n_cats as f64;
            for k in 0..=n_cats {
                let x = f.x0 + k as f64 * bw;
                c.line(x, f.top, x, f.top + tick_px * 0.85, &black);
            }
        }
    } else {
        let x_opts = AxisOptions::new()
            .tick_dir(panel.x_axis.tick_dir)
            .with_color(panel.x_axis.color);
        HorizontalAxis {
            y: f.bottom,
            left: f.x0,
            right: f.x1,
            pad_w: ref_dim,
            pad_h: ref_dim,
            divisions: xdiv,
            tick_size: x_tick_frac,
            down: false,
            labels: pl.draw_x_labels,
            label_size,
            label_offset: 0.010,
            font,
            grid_to: None,
        }
        .draw_with_options(c, pad, &black, &no_grid, x_opts);

        if pl.draw_x_labels {
            let out_clear = match panel.x_axis.tick_dir {
                TickDir::In => 0.0,
                TickDir::Out => tick_px,
                TickDir::Both => 0.5 * tick_px,
            };
            let has_sup = xdiv.labels.iter().any(|l| l.text.contains('^'));
            let sup_extra = if has_sup { 0.18 * label_size } else { 0.0 };
            x_bottom_ink =
                f.bottom + out_clear + (0.010 + sup_extra + 0.95 * label_size) * ref_dim + 4.0;
        }

        // Top inward ticks when no secondary x2_axis
        if panel.x2_axis.is_none() {
            for t in &xdiv.ticks {
                let x = f.x0 + t.at * fw;
                let len = tick_px * 0.5f64.powi(t.rank as i32);
                c.line(x, f.top, x, f.top + len, &black);
            }
        }

        // Factored-out linear X exponent (×10^n)
        if pl.draw_x_labels && !f.logx && xdiv.exponent != 0 {
            let exp_txt = axis::exponent_text(xdiv.exponent);
            let exp_sz = Latex::new(&exp_txt, 0.0, 0.0, 0.032, font, 31).size(pad);
            let exp_y = x_bottom_ink + exp_sz.over;
            Latex::new(&exp_txt, pix(f.x1), pix(exp_y), 0.032, font, 31).draw(c, pad);
            if theme.title_align == TitleAlign::Center {
                x_bottom_ink = exp_y + exp_sz.under + 4.0;
            }
        }
    }

    // X-axis title
    if pl.draw_x_labels && !panel.x_axis.title.is_empty() {
        let t_sz = Latex::new(&panel.x_axis.title, 0.0, 0.0, title_size, font, 22).size(pad);
        let ty = x_bottom_ink + 0.5 * t_sz.height() + 5.0;
        let (tx, align) = match theme.title_align {
            TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
            TitleAlign::End => (f.x1, 32),
        };
        let mut ltx = Latex::new(
            &panel.x_axis.title,
            pix(tx),
            pix(ty),
            title_size,
            font,
            align,
        );
        if let Some(col) = panel.x_axis.color {
            ltx = ltx.color(col);
        }
        ltx.draw(c, pad);
    }

    // 2. Secondary Top X-axis (`x2_axis`)
    if let Some(ref x2) = panel.x2_axis {
        let (x2_lo, x2_hi) = x2.range.unwrap_or((f.xmin, f.xmax));
        let x2div = if x2.log {
            axis::log(x2_lo.max(1e-12), x2_hi.max(1e-11), 6, fw / ref_dim)
        } else {
            axis::linear(x2_lo, x2_hi, x_ndiv)
        };
        let x2_opts = AxisOptions::new()
            .tick_dir(x2.tick_dir)
            .with_color(x2.color);
        HorizontalAxis {
            y: f.top,
            left: f.x0,
            right: f.x1,
            pad_w: ref_dim,
            pad_h: ref_dim,
            divisions: &x2div,
            tick_size: x_tick_frac,
            down: true,
            labels: true,
            label_size: label_size * 0.92,
            label_offset: 0.008,
            font,
            grid_to: None,
        }
        .draw_top_labels_with_options(c, pad, &black, &no_grid, x2_opts);

        if !x2.title.is_empty() {
            let out_clear = match x2.tick_dir {
                TickDir::In => 0.0,
                TickDir::Out => tick_px,
                TickDir::Both => 0.5 * tick_px,
            };
            let ty = f.top - out_clear - 0.008 * ref_dim - label_size * ref_dim - 10.0;
            let mut ltx = Latex::new(
                &x2.title,
                pix(0.5 * (f.x0 + f.x1)),
                pix(ty),
                title_size * 0.92,
                font,
                21,
            );
            if let Some(col) = x2.color {
                ltx = ltx.color(col);
            }
            ltx.draw(c, pad);
        }
    }

    // 3. Left Y-axis (categorical OR numeric) + Y-title.
    if !panel.y_axis.categories.is_empty() {
        let n_cats = panel.y_axis.categories.len();
        let bh = fh / n_cats as f64;
        let col = panel.y_axis.color.unwrap_or(Color::BLACK);
        let pen = Stroke::solid(col, theme.frame_width * c.line_unit());
        let max_avail = (f.x0 - pl.pad_rect.x - 18.0).max(40.0);
        let max_w = panel
            .y_axis
            .categories
            .iter()
            .map(|s| {
                Latex::new(s, 0.0, 0.0, y_label_size, font, 32)
                    .size(pad)
                    .width
            })
            .fold(0.0f64, f64::max);
        let eff_sz = if max_w > max_avail && max_w > 0.0 {
            (y_label_size * (max_avail / max_w)).max(0.015)
        } else {
            y_label_size
        };
        for (k, lbl) in panel.y_axis.categories.iter().enumerate() {
            let cy = f.bottom - (k as f64 + 0.5) * bh;
            c.line(f.x0, cy, f.x0 + tick_px * 0.75, cy, &pen);
            if panel.y2_axis.is_none() {
                c.line(f.x1, cy, f.x1 - tick_px * 0.75, cy, &pen);
            }
            if !lbl.is_empty() {
                Latex::new(lbl, pix(f.x0 - 8.0), pix(cy), eff_sz, font, 32)
                    .color(col)
                    .draw(c, pad);
            }
        }
        if !panel.y_axis.title.is_empty() {
            let tx = (pl.pad_rect.x + 16.0).min(f.x0 - max_w.min(max_avail) - 22.0);
            Latex::new(
                &panel.y_axis.title,
                pix(tx),
                pix(0.5 * (f.top + f.bottom)),
                title_size,
                font,
                22,
            )
            .angle(90.0)
            .color(col)
            .draw(c, pad);
        }
    } else {
        let y_opts = AxisOptions::new()
            .tick_dir(panel.y_axis.tick_dir)
            .with_color(panel.y_axis.color);
        // On tightly stacked shared-x lower pads (`seam_above`), drop a top-most y-tick label
        // sitting right on `f.top` (within 3 px of the seam) so it doesn't collide with the pad above.
        let mut ydiv_filtered: Option<Divisions> = None;
        if pl.seam_above && ydiv.labels.len() >= 3 {
            let mut d = ydiv.clone();
            d.labels.retain(|l| (f.bottom - l.at * fh) > f.top + 3.0);
            if d.labels.len() >= 2 {
                ydiv_filtered = Some(d);
            }
        }
        let ydiv_draw = ydiv_filtered.as_ref().unwrap_or(ydiv);
        let va = VerticalAxis {
            x: f.x0,
            bottom: f.bottom,
            top: f.top,
            canvas: (ref_dim, ref_dim),
            side: Side::Left,
            divisions: ydiv_draw,
            log: f.logy,
            tick_size: y_tick_frac,
            label_size: y_label_size,
            label_offset: 0.010,
            font,
            grid_to: None,
        };
        va.draw_with_options(c, pad, &black, &no_grid, y_opts);

        // Right inward ticks when no secondary y2_axis
        if panel.y2_axis.is_none() {
            for t in &ydiv.ticks {
                let y = f.bottom - t.at * fh;
                let len = tick_px * 0.5f64.powi(t.rank as i32);
                c.line(f.x1, y, f.x1 - len, y, &black);
            }
        }

        // Factored-out linear Y exponent (×10^n)
        if !f.logy && ydiv.exponent != 0 {
            let exp_txt = axis::exponent_text(ydiv.exponent);
            let exp_size = 0.032;
            let fig_hdr_hugs_top = spec.header_left.is_some()
                && !pl.is_inset
                && panel.title.is_none()
                && panel.x2_axis.is_none();
            let stamp_above = (pl.show_header
                && matches!(
                    panel_label_loc(spec, panel),
                    LabelLoc::AboveLeft | LabelLoc::Split
                ))
                || fig_hdr_hugs_top;
            if stamp_above {
                let y = (f.top - 12.0).max(exp_size * pad.height + 2.0);
                Latex::new(&exp_txt, pix(f.x0 - 8.0), pix(y), exp_size, font, 31).draw(c, pad);
            } else {
                let y = (f.top - 7.0).max(exp_size * pad.height + 2.0);
                Latex::new(&exp_txt, pix(f.x0), pix(y), exp_size, font, 11).draw(c, pad);
            }
        }

        // Y-axis title (guaranteed clearance past y-tick labels via VerticalAxis::draw_title_with_options!).
        if !panel.y_axis.title.is_empty() {
            let y_title_sz = if fh < 150.0 {
                title_size * 0.86
            } else {
                title_size
            };
            va.draw_title_with_options(c, pad, &panel.y_axis.title, y_title_sz, 0.0, y_opts);
        }
    }

    // 4. Secondary Right Y-axis (`y2_axis`)
    if let (Some(ref y2), Some(fy2)) = (&panel.y2_axis, f_y2) {
        let y2div = if fy2.logy {
            axis::log(fy2.ymin, fy2.ymax, 6, fh / ref_dim)
        } else {
            axis::linear(fy2.ymin, fy2.ymax, y_ndiv)
        };
        let y2_opts = AxisOptions::new()
            .tick_dir(y2.tick_dir)
            .with_color(y2.color);
        let va2 = VerticalAxis {
            x: f.x1,
            bottom: f.bottom,
            top: f.top,
            canvas: (ref_dim, ref_dim),
            side: Side::Right,
            divisions: &y2div,
            log: fy2.logy,
            tick_size: y_tick_frac,
            label_size: y_label_size * 0.94,
            label_offset: 0.010,
            font,
            grid_to: None,
        };
        va2.draw_with_options(c, pad, &black, &no_grid, y2_opts);
        if !y2.title.is_empty() {
            va2.draw_title_with_options(c, pad, &y2.title, title_size * 0.94, 0.0, y2_opts);
        }
    }
}

fn wrap_text_lines(text: &str, max_w: f64, size: f64, font: u16, pad: &Pad) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        if para.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        if Latex::new(para, 0.0, 0.0, size, font, 12).size(pad).width <= max_w {
            out.push(para.to_string());
            continue;
        }
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let cand = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty()
                && Latex::new(&cand, 0.0, 0.0, size, font, 12).size(pad).width > max_w
            {
                out.push(cur);
                cur = word.to_string();
            } else {
                cur = cand;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

fn render_sidebar(
    c: &mut Canvas,
    spec: &FigureSpec,
    sb: &super::spec::SidebarSpec,
    sr: PadRect,
    pad: Pad,
    panel_entries: &[Vec<UnifiedLegendEntry>],
) {
    let font = spec.theme.font;
    let mut cur_y = sr.y;
    let block_gap = 12.0;

    for block in &sb.blocks {
        match block {
            SidebarBlock::Legend {
                title,
                panel,
                ncol,
                frame,
                bg,
                alpha,
                border,
                size,
                entries,
            } => {
                let ents = entries
                    .clone()
                    .or_else(|| panel_entries.get(*panel).cloned())
                    .unwrap_or_default();
                if ents.is_empty() && title.is_none() {
                    continue;
                }
                cur_y = draw_sidebar_legend_card(
                    c,
                    pad,
                    sr.x,
                    cur_y,
                    sr.w,
                    font,
                    ents,
                    title.clone(),
                    *ncol,
                    *frame,
                    *bg,
                    *alpha,
                    *border,
                    size.unwrap_or(0.025),
                ) + block_gap;
            }
            SidebarBlock::StyleKey {
                title,
                entries,
                ncol,
                frame,
                bg,
                alpha,
                border,
                size,
            } => {
                if entries.is_empty() && title.is_none() {
                    continue;
                }
                cur_y = draw_sidebar_legend_card(
                    c,
                    pad,
                    sr.x,
                    cur_y,
                    sr.w,
                    font,
                    entries.clone(),
                    title.clone(),
                    *ncol,
                    *frame,
                    *bg,
                    *alpha,
                    *border,
                    size.unwrap_or(0.024),
                ) + block_gap;
            }
            SidebarBlock::Note {
                text,
                title,
                bg,
                alpha,
                border,
                rx,
                size,
                color,
            } => {
                let pad_x = 11.0;
                let pad_y = 9.0;
                let inner_w = (sr.w - 2.0 * pad_x).max(60.0);
                let lines = wrap_text_lines(text, inner_w, *size, font, &pad);
                let line_gap = (*size * pad.height * 0.30).max(4.0);
                let title_h = title.as_ref().map_or(0.0, |t| {
                    Latex::new(t, 0.0, 0.0, *size * 1.08, font, 12)
                        .size(&pad)
                        .height()
                        .max(15.0)
                        + 6.0
                });
                let line_heights: Vec<f64> = lines
                    .iter()
                    .map(|l| {
                        if l.is_empty() {
                            (*size * pad.height * 0.55).max(7.0)
                        } else {
                            Latex::new(l, 0.0, 0.0, *size, font, 12)
                                .size(&pad)
                                .height()
                                .max(*size * pad.height * 1.05)
                        }
                    })
                    .collect();
                let body_h: f64 = line_heights.iter().sum::<f64>()
                    + line_gap * (line_heights.len().saturating_sub(1)) as f64;
                let box_h = 2.0 * pad_y + title_h + body_h;
                let stroke = border.map(|bc| Stroke::solid(bc, 1.0 * c.line_unit()));
                c.rounded_rect(
                    sr.x,
                    cur_y,
                    sr.w,
                    box_h,
                    *rx,
                    Some(*bg),
                    *alpha,
                    stroke.as_ref(),
                );

                let mut ty = cur_y + pad_y;
                if let Some(ref t) = title {
                    let tf = if font == 42 { 62 } else { font };
                    let h = Latex::new(t, 0.0, 0.0, *size * 1.08, tf, 12)
                        .size(&pad)
                        .height()
                        .max(15.0);
                    Latex::new(
                        t,
                        pix(sr.x + pad_x),
                        pix(ty + 0.5 * h),
                        *size * 1.08,
                        tf,
                        12,
                    )
                    .color(*color)
                    .draw(c, &pad);
                    ty += h + 6.0;
                }
                for (i, line) in lines.iter().enumerate() {
                    if !line.trim().is_empty() {
                        Latex::new(
                            line,
                            pix(sr.x + pad_x),
                            pix(ty + 0.5 * line_heights[i]),
                            *size,
                            font,
                            12,
                        )
                        .color(*color)
                        .draw(c, &pad);
                    }
                    ty += line_heights[i] + line_gap;
                }
                cur_y += box_h + block_gap;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sidebar_legend_card(
    c: &mut Canvas,
    pad: Pad,
    x: f64,
    y: f64,
    card_w: f64,
    font: u16,
    entries: Vec<UnifiedLegendEntry>,
    title: Option<String>,
    ncol: usize,
    frame: bool,
    bg: Color,
    alpha: f64,
    border: Color,
    base_size: f64,
) -> f64 {
    let build = |sz: f64| -> UnifiedLegend {
        let mut leg = UnifiedLegend::new(entries.clone())
            .ncol(ncol)
            .font_size(sz)
            .font(font)
            .frame(false)
            .bg_alpha(0.0)
            .swatch_w(26.0)
            .swatch_h(12.0)
            .swatch_gap(8.0)
            .pad_x(11.0)
            .pad_y(9.0);
        if let Some(ref t) = title {
            leg = leg.title(t.clone());
        }
        leg
    };

    let mut leg = build(base_size);
    let (mut lw, mut lh) = leg.measure(pad);
    if lw > card_w && lw > 1.0 {
        let scale = ((card_w - 4.0) / lw).clamp(0.62, 1.0);
        leg = build((base_size * scale).max(0.016));
        (lw, lh) = leg.measure(pad);
    }
    let box_w = card_w.max(lw);
    if frame || alpha > 0.0 {
        let stroke = frame.then(|| Stroke::solid(border, 1.0 * c.line_unit()));
        let fill_col = (alpha > 0.0).then_some(bg);
        c.rounded_rect(x, y, box_w, lh, 5.0, fill_col, alpha, stroke.as_ref());
    }
    leg.draw_at(c, pad, x, y);
    y + lh
}

fn render_figure_chrome(c: &mut Canvas, spec: &FigureSpec, layout: &SolvedLayout) {
    let font = spec.theme.font;
    let pad = layout.fig_pad;

    if let (Some(ref sup), Some((cx, top_y))) = (&spec.suptitle, layout.suptitle_pos) {
        let sup_font = if font == 42 && !sup.contains("#bf") && !sup.contains("#it") {
            62
        } else {
            font
        };
        Latex::new(sup, pix(cx), pix(top_y), 0.042, sup_font, 23).draw(c, &pad);
    }

    if let Some(hy) = layout.fig_header_y {
        let (hx0, hx1) = layout.fig_header_span;
        if let Some(ref hl) = spec.header_left {
            Latex::new(hl, pix(hx0), pix(hy), 0.036, font, 11).draw(c, &pad);
        }
        if let Some(ref hr) = spec.header_right {
            Latex::new(hr, pix(hx1), pix(hy), 0.034, font, 31).draw(c, &pad);
        }
    }

    if let (Some(ref fn_txt), Some((fx, fy))) = (&spec.footnote, layout.footnote_pos) {
        Latex::new(fn_txt, pix(fx), pix(fy), 0.025, font, 11)
            .color(Color(0.32, 0.32, 0.32))
            .draw(c, &pad);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discrete_reversed_z_levels_colorbar_places_exact_labels() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "atlas",
                "panels": [{
                    "x_axis": {"range": [90, 160]},
                    "y_axis": {"range": [10, 180]},
                    "colorbar": {
                        "show": true,
                        "palette": "viridis_r",
                        "z_levels": [0.5, 0.75, 1.0, 1.5, 2.0, 10.0],
                        "reversed": true,
                        "title": "#sigma_{obs} / #sigma_{SUSY}"
                    },
                    "layers": [
                        {
                            "kind": "heatmap",
                            "x_edges": [90, 125, 160],
                            "y_edges": [10, 95, 180],
                            "values": [[0.6, 1.2], [1.8, 5.0]]
                        },
                        {
                            "kind": "band",
                            "label": "ATLAS JHEP 05 (2024) 150",
                            "polygons": [[[90, 70], [160, 70], [160, 160], [90, 90]]],
                            "color": "#D3D3D3",
                            "alpha": 0.9,
                            "edge_color": "#FF9900",
                            "edge_width": 2.0
                        }
                    ]
                }]
            }"##,
        )
        .unwrap();
        let canvas = draw(&spec).unwrap();
        let svg = canvas.svg();
        for lbl in [
            ">0.5</text>",
            ">0.75</text>",
            ">1</text>",
            ">1.5</text>",
            ">2</text>",
            ">10</text>",
        ] {
            assert!(
                svg.contains(lbl),
                "missing discrete colorbar boundary label {lbl}"
            );
        }
        // Reversed: 0.5 sits above 10 (smaller y)
        let y_of = |needle: &str| -> f64 {
            let ln = svg.lines().find(|l| l.contains(needle)).unwrap();
            ln.split("y=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse()
                .unwrap()
        };
        assert!(y_of(">0.5</text>") < y_of(">10</text>"));
        // Band edge_color must appear as fill_edge stroke on the legend swatch
        assert!(
            svg.contains("stroke=\"#ff9900\""),
            "expected orange fill_edge on band legend swatch"
        );
    }

    #[test]
    fn narrow_vspan_places_label_right_of_strip_with_white_pill() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "none",
                "width": 800,
                "height": 600,
                "panels": [{
                    "x_axis": {"range": [80, 1050]},
                    "y_axis": {"range": [0, 200]},
                    "layers": [
                        {
                            "kind": "vspan",
                            "x0": 80,
                            "x1": 103.5,
                            "color": "#D8DDE3",
                            "alpha": 0.6,
                            "text": "LEP2"
                        },
                        {"kind": "curve", "x": [100, 500], "y": [50, 150]}
                    ]
                }]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        let f = &lay.panels[0].frame;
        let strip_x1 = f.x0 + ((103.5 - 80.0) / (1050.0 - 80.0)) * (f.x1 - f.x0);
        let svg = draw(&spec).unwrap().svg();
        // Translucent white pill drawn for narrow vspan label
        assert!(
            svg.contains("fill-opacity=\"0.7800\""),
            "expected white pill bg_alpha=0.78 for narrow vspan"
        );
        // Rotated group for LEP2 sits to the right of strip_x1 + 4.0
        let grp = svg
            .lines()
            .find(|l| l.contains("rotate(-90.0000 "))
            .expect("expected 90-deg rotated LEP2 label");
        let parts: Vec<&str> = grp
            .split("rotate(-90.0000 ")
            .nth(1)
            .unwrap()
            .split(')')
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        let cx: f64 = parts[0].parse().unwrap();
        assert!(
            cx > strip_x1 + 4.0,
            "narrow vspan label center ({cx:.1}) must sit right of strip x1+4 ({:.1})",
            strip_x1 + 4.0
        );
    }

    #[test]
    fn atlas_multicolumn_legend_avoids_header_and_masks_vlines() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "atlas",
                "status": "",
                "lumi_label": "#sqrt{s} = 13 TeV, 139 fb^{-1}",
                "extra_lines": ["SR-SF-0J"],
                "width": 860,
                "height": 720,
                "layout": {"kind": "stack_v", "heights": [3.0, 1.0], "shared_x": true},
                "panels": [
                    {
                        "y_axis": {"title": "Events", "range": [0.2, 1e5], "log": true},
                        "legend": {"pos": "top-right", "ncol": 2},
                        "layers": [
                            {
                                "kind": "hist_stack",
                                "edges": [100, 150, 200, 250, 280],
                                "series": [
                                    {"label": "WW", "values": [20, 15, 10, 5]},
                                    {"label": "WZ", "values": [10, 8, 6, 3]},
                                    {"label": "ZZ", "values": [5, 4, 3, 2]}
                                ]
                            },
                            {"kind": "hist", "edges": [100, 150, 200, 250, 280], "values": [5, 4, 3, 2], "label": "m(#tilde{#chi}^{#pm}_{1}, #tilde{#chi}^{0}_{1})=(300,50) GeV"},
                            {"kind": "hist", "edges": [100, 150, 200, 250, 280], "values": [3, 3, 2, 1], "label": "m(#tilde{#chi}^{#pm}_{1}, #tilde{#ell}^{#pm}, #tilde{#chi}^{0}_{1})=(600,300,1) GeV"},
                            {"kind": "vline", "x": 220, "style": "dashed", "color": "#888888"}
                        ]
                    },
                    {
                        "x_axis": {"title": "m_{T2} [GeV]"},
                        "y_axis": {"title": "Data / SM", "range": [-2.0, 2.0]},
                        "layers": [
                            {"kind": "hline", "y": 0.0, "style": "dashed"},
                            {"kind": "bars", "edges": [100, 150, 200, 250, 280], "values": [0.5, -0.8, 0.3, -0.4]}
                        ]
                    }
                ]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        assert!(
            lay.panels[1].seam_above,
            "lower shared-x pad must have seam_above=true"
        );
        let svg = draw(&spec).unwrap().svg();
        // Divider-masked frameless legend emits white backing rect with opacity 0.92
        assert!(
            svg.contains("fill-opacity=\"0.9200\""),
            "expected white frameless backing over crossing vline"
        );
        // Lower pad y_range [-2, 2] drops top-most colliding seam label "2" while keeping "-2", "-1", "0", "1"
        let lower_top = lay.panels[1].frame.top;
        let seam_two = svg.lines().any(|l| {
            if !l.contains(">2</text>") {
                return false;
            }
            let y: f64 = l
                .split("y=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            (y - lower_top).abs() < 12.0
        });
        assert!(
            !seam_two,
            "lower shared-x pad should drop top-seam y-tick label '2' near y={lower_top:.1}"
        );
    }

    #[test]
    fn iso_contour_pills_stay_clamped_inside_frame() {
        // Construct a 2D field whose level=500 contour runs right along the bottom edge y=0.2
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "cms",
                "width": 700,
                "height": 600,
                "panels": [{
                    "x_axis": {"range": [0, 10]},
                    "y_axis": {"range": [0, 10]},
                    "layers": [{
                        "kind": "contours",
                        "x_centers": [0, 2.5, 5, 7.5, 10],
                        "y_centers": [0, 0.2, 5, 10],
                        "values": [
                            [400, 400, 400, 400, 400],
                            [500, 500, 500, 500, 500],
                            [900, 900, 900, 900, 900],
                            [900, 900, 900, 900, 900]
                        ],
                        "levels": [500],
                        "smooth": false,
                        "labels": true,
                        "label_fmt": ".0f",
                        "color": "#FFFFFF"
                    }]
                }]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        let f = &lay.panels[0].frame;
        let svg = draw(&spec).unwrap().svg();
        let pill_line = svg
            .lines()
            .find(|l| l.contains("rx=\"3.0000\""))
            .expect("expected contour label pill rect");
        let y: f64 = pill_line
            .split("y=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let h: f64 = pill_line
            .split("height=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            y + h <= f.bottom - 2.0,
            "contour pill bottom ({:.1}) must stay clamped inside frame.bottom ({:.1})",
            y + h,
            f.bottom
        );
    }

    #[test]
    fn forbidden_wedge_defaults_use_lighter_hatch_and_white_pill() {
        let fig = crate::scene::archetypes::plane2d::compile_json(
            r##"{
                "experiment": "atlas",
                "x_range": [80, 320],
                "y_range": [60, 300],
                "regions": [
                    {"kind": "forbidden_wedge", "slope": 1.0, "intercept": 0.0, "side": "above", "label": "m_{#tilde{#chi}^{0}_{1}} < 0"}
                ]
            }"##,
        )
        .unwrap();
        let has_light_wedge = fig.panels[0].layers.iter().any(|l| {
            matches!(
                &l.kind,
                LayerKind::Band { hatch: Some(h), hatch_color: Some(hc), .. }
                    if h == "/" && *hc == Color::hex("#B5BCC4").unwrap()
            )
        });
        assert!(
            has_light_wedge,
            "expected lighter '/' hatch with #B5BCC4 on forbidden_wedge"
        );
        let has_white_pill = fig.panels[0].layers.iter().any(|l| {
            matches!(
                &l.kind,
                LayerKind::Annotation { bg: Some(bg), bg_alpha, .. }
                    if *bg == Color::WHITE && (*bg_alpha - 0.80).abs() < 1e-6
            )
        });
        assert!(
            has_white_pill,
            "expected white translucent pill bg_alpha=0.80 on forbidden_wedge label"
        );
        // And rendering produces a rotated pill rect in SVG
        let svg = draw(&fig).unwrap().svg();
        assert!(
            svg.contains("fill-opacity=\"0.8000\""),
            "expected rendered rotated white pill in SVG"
        );
    }
}
