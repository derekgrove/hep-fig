//! Geometry solver for declarative `FigureSpec` layouts: `Single`, `StackV(1..N)`, `Grid(rows, cols)`,
//! `SidebarRight`, and `Inset` panels, with exact measured margins for categorical axes, multi-tier
//! brackets, secondary axes, colorbars, suptitles, headers, and footnotes.

use crate::plots::theme::LabelLoc;
use crate::plots::LegendPlacement;
use crate::render::axis::{bracket_tiers_height_with_font, CategoricalAxis, TickDir};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Latex, Pad};

use super::spec::{FigureSpec, LayerKind, LayoutKind, PanelSpec};

/// Resolved pixel geometry for a single panel (main pad or inset).
#[derive(Debug, Clone)]
pub struct PanelLayout {
    pub panel_idx: usize,
    pub pad_rect: PadRect,
    /// Pixel coordinates of the plot frame (`xmin/xmax/ymin/ymax` are placeholders until range inference).
    pub frame: Frame,
    pub text_pad: Pad,
    pub draw_x_labels: bool,
    pub is_inset: bool,
    pub has_colorbar: bool,
    pub cat_axis_margin: f64,
    pub brackets_height: f64,
    pub bracket_font_size: f64,
    /// Optional resolved y-baseline for `panel.title`.
    pub title_y: Option<f64>,
    /// Whether this panel renders an experiment header (panel override or default panel 0).
    pub show_header: bool,
    /// Colorbar box horizontal span `(x1, x2)` in canvas pixels when `has_colorbar == true`.
    pub colorbar_x: Option<(f64, f64)>,
    /// True for lower pads in a tightly stacked `StackV` `shared_x` layout where a y-tick label
    /// right on `frame.top` would collide with the panel directly above.
    pub seam_above: bool,
}

/// Complete solved canvas and panel geometry for a [`FigureSpec`].
#[derive(Debug, Clone)]
pub struct SolvedLayout {
    pub width: f64,
    pub height: f64,
    pub pt_per_px: f64,
    pub fig_pad: Pad,
    pub suptitle_pos: Option<(f64, f64)>,
    pub fig_header_y: Option<f64>,
    pub fig_header_span: (f64, f64),
    pub footnote_pos: Option<(f64, f64)>,
    pub sidebar_rect: Option<PadRect>,
    pub panels: Vec<PanelLayout>,
}

/// Resolve an optional gap: `0.0` stays `0.0`, `0 < g < 1` is treated as fraction of `ref_dim`,
/// `>= 1.0` is treated as pixels.
fn resolve_gap(opt: Option<f64>, ref_dim: f64, default_px: f64) -> f64 {
    match opt {
        None => default_px,
        Some(g) if g <= 0.0 => 0.0,
        Some(g) if g < 1.0 => g * ref_dim,
        Some(g) => g,
    }
}

/// Choose a clean default rotation angle for a categorical x-axis when not explicitly specified.
pub fn resolve_cat_angle(panel: &PanelSpec, frame_w: f64, pad: Pad, font: u16) -> f64 {
    if let Some(a) = panel.x_axis.label_angle {
        return a;
    }
    let n = panel.x_axis.categories.len();
    if n == 0 {
        return 0.0;
    }
    let sz = panel.x_axis.label_size.unwrap_or(0.032);
    let bin_w = (frame_w / n as f64).max(1.0);
    let max_w = panel
        .x_axis
        .categories
        .iter()
        .map(|s| Latex::new(s, 0.0, 0.0, sz, font, 21).size(&pad).width)
        .fold(0.0f64, f64::max);
    if max_w <= 0.85 * bin_w {
        0.0
    } else if n <= 16 {
        -45.0
    } else {
        -90.0
    }
}

/// Build a [`CategoricalAxis`] configured consistently for both layout measurement and final drawing.
pub fn build_categorical_x_axis(
    panel: &PanelSpec,
    x0: f64,
    x1: f64,
    y: f64,
    pad: Pad,
    font: u16,
) -> CategoricalAxis {
    let angle = resolve_cat_angle(panel, (x1 - x0).abs(), pad, font);
    let label_size = panel.x_axis.label_size.unwrap_or(0.032);
    let mut axis = CategoricalAxis::new(x0, x1, y, panel.x_axis.categories.clone())
        .angle(angle)
        .label_size(label_size)
        .tick_dir(panel.x_axis.tick_dir)
        .font(font)
        .auto_shrink(true);
    if let Some(col) = panel.x_axis.color {
        axis = axis.color(col);
    }
    axis
}

/// Determine whether a panel should display a colorbar.
pub fn panel_has_colorbar(panel: &PanelSpec) -> bool {
    let has_heatmap = panel
        .layers
        .iter()
        .any(|l| matches!(l.kind, LayerKind::Heatmap { .. }));
    match &panel.colorbar {
        Some(cb) => cb.show && (has_heatmap || cb.z_range.is_some()),
        None => has_heatmap,
    }
}

/// Determine whether a panel draws the experiment header stamp.
pub fn panel_shows_header(spec: &FigureSpec, panel_idx: usize, first_main_idx: usize) -> bool {
    let p = &spec.panels[panel_idx];
    if let Some(ref h) = p.header {
        return h.show;
    }
    if p.inset.is_some() {
        return false;
    }
    // If figure-level header_left/header_right is provided, skip redundant per-panel stamp by default.
    if spec.header_left.is_some() || spec.header_right.is_some() {
        return false;
    }
    panel_idx == first_main_idx
}

/// Resolve the effective [`LabelLoc`] for a panel's header.
pub fn panel_label_loc(spec: &FigureSpec, panel: &PanelSpec) -> LabelLoc {
    panel
        .header
        .as_ref()
        .and_then(|h| h.label_loc)
        .unwrap_or(spec.theme.label_loc)
}

/// Determine whether a panel needs space above `frame.top` for an experiment stamp or lumi label.
fn panel_needs_above_header(spec: &FigureSpec, panel_idx: usize, first_main_idx: usize) -> bool {
    if !panel_shows_header(spec, panel_idx, first_main_idx) {
        return false;
    }
    let p = &spec.panels[panel_idx];
    let loc = panel_label_loc(spec, p);
    let stamp = p
        .header
        .as_ref()
        .and_then(|h| h.cms_label.as_deref())
        .unwrap_or(&spec.cms_label);
    let lumi = p
        .header
        .as_ref()
        .and_then(|h| h.lumi_label.as_deref())
        .unwrap_or(&spec.lumi_label);
    match loc {
        LabelLoc::AboveLeft | LabelLoc::Split => !stamp.is_empty() || !lumi.is_empty(),
        LabelLoc::InsideTopLeft | LabelLoc::InsideTopLeftStacked => {
            spec.experiment == crate::plots::Experiment::Cms && !lumi.is_empty()
        }
        LabelLoc::AtlasInside | LabelLoc::InsideTopRight => false,
    }
}

fn tick_outward_px(dir: TickDir, tick_len: f64) -> f64 {
    match dir {
        TickDir::In => 0.0,
        TickDir::Out => tick_len,
        TickDir::Both => 0.5 * tick_len,
    }
}

/// Compute required left margin for a panel (y-tick labels / y-categories + y-title + bracket caption clearance).
fn measure_left_margin(
    panel: &PanelSpec,
    pad: Pad,
    font: u16,
    avail_w: f64,
    include_brackets: bool,
) -> f64 {
    let tick_clear = tick_outward_px(panel.y_axis.tick_dir, 10.0);
    let mut margin = if !panel.y_axis.categories.is_empty() {
        let sz = panel.y_axis.label_size.unwrap_or(0.032);
        let max_w = panel
            .y_axis
            .categories
            .iter()
            .map(|s| Latex::new(s, 0.0, 0.0, sz, font, 32).size(&pad).width)
            .fold(0.0f64, f64::max);
        let capped = max_w.min(0.34 * avail_w);
        capped + tick_clear + 24.0
    } else {
        let base = if panel.y_axis.log { 64.0 } else { 58.0 };
        base + tick_clear
    };

    if !panel.y_axis.title.is_empty() {
        let th = Latex::new(&panel.y_axis.title, 0.0, 0.0, 0.040, font, 22)
            .size(&pad)
            .height();
        margin += th.max(20.0) + 18.0;
    } else {
        margin += 12.0;
    }

    if include_brackets {
        let bsz = 0.028;
        let max_cap_w = panel
            .x_axis
            .brackets
            .iter()
            .filter(|b| !b.caption.is_empty())
            .map(|b| {
                Latex::new(&b.caption, 0.0, 0.0, bsz, font, 32)
                    .size(&pad)
                    .width
            })
            .fold(0.0f64, f64::max);
        if max_cap_w > 0.0 {
            margin = margin.max((max_cap_w + 18.0).min(138.0));
        }
    }

    margin.clamp(56.0, 0.42 * avail_w)
}

/// Measure how many pixels rotated categorical x-axis labels extend past `frame.x1`.
fn categorical_right_overhang(panel: &PanelSpec, frame_w: f64, pad: Pad, font: u16) -> f64 {
    let n = panel.x_axis.categories.len();
    if n == 0 || frame_w <= 1.0 {
        return 0.0;
    }
    let cat = build_categorical_x_axis(panel, 0.0, frame_w, 0.0, pad, font);
    let size = cat.effective_label_size(pad);
    if size <= 0.0 {
        return 0.0;
    }
    let mut ang = (cat.angle + 180.0).rem_euclid(360.0) - 180.0;
    if ang <= -180.0 {
        ang += 360.0;
    }
    let align: u8 = if ang.abs() < 1e-3 {
        21
    } else if ang > 0.0 {
        32
    } else {
        12
    };
    let rad = ang.to_radians();
    let (s, c) = (rad.sin(), rad.cos());
    let bin_w = frame_w / n as f64;
    let mut max_overhang = 0.0f64;
    for (k, lbl) in panel.x_axis.categories.iter().enumerate() {
        if lbl.is_empty() {
            continue;
        }
        let sz = Latex::new(lbl, 0.0, 0.0, size, font, align).size(&pad);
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
        let xs = [dx, dx + sz.width];
        let ys = [dy - sz.over, dy + sz.under];
        let mut max_sx = f64::NEG_INFINITY;
        for lx in xs {
            for ly in ys {
                // SVG rotate(-ang): x' = lx * cos(ang) + ly * sin(ang)
                max_sx = max_sx.max(lx * c + ly * s);
            }
        }
        let dist_to_right = (n as f64 - 0.5 - k as f64) * bin_w;
        max_overhang = max_overhang.max(max_sx - dist_to_right);
    }
    max_overhang.max(0.0)
}

/// Estimate the largest x-value shown on a numeric x-axis for right-margin tick clearance.
fn estimated_max_x(panel: &PanelSpec) -> Option<f64> {
    if let Some((_, hi)) = panel.x_axis.range {
        return Some(hi);
    }
    let mut hi = f64::NEG_INFINITY;
    for layer in &panel.layers {
        match &layer.kind {
            LayerKind::HistStack { edges: Some(e), .. }
            | LayerKind::Hist { edges: Some(e), .. }
            | LayerKind::Data { edges: Some(e), .. }
            | LayerKind::Bars { edges: Some(e), .. } => {
                if let Some(&v) = e.last() {
                    if v.is_finite() {
                        hi = hi.max(v);
                    }
                }
            }
            LayerKind::Data { x: Some(xv), .. } | LayerKind::Bars { x: Some(xv), .. } => {
                for &v in xv {
                    if v.is_finite() {
                        hi = hi.max(v);
                    }
                }
            }
            LayerKind::Curve { segments, .. } => {
                for seg in segments {
                    for &(xv, _) in seg {
                        if xv.is_finite() {
                            hi = hi.max(xv);
                        }
                    }
                }
            }
            LayerKind::Band {
                x, x_hi, polygons, ..
            } => {
                for &v in x.iter().chain(x_hi.iter()) {
                    if v.is_finite() {
                        hi = hi.max(v);
                    }
                }
                for ring in polygons {
                    for &(xv, _) in ring {
                        if xv.is_finite() {
                            hi = hi.max(xv);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    hi.is_finite().then_some(hi)
}

/// Compute required right margin for a panel (colorbar, y2_axis, outside-right legend,
/// rotated categorical tail overhang, or wide rightmost numeric x-tick clearance).
#[allow(clippy::too_many_arguments)]
fn measure_right_margin(
    panel: &PanelSpec,
    has_sidebar: bool,
    draw_x: bool,
    left_m: f64,
    avail_w: f64,
    pad: Pad,
    font: u16,
) -> f64 {
    let base = if panel_has_colorbar(panel) {
        let has_title = panel.colorbar.as_ref().is_some_and(|c| !c.title.is_empty());
        let tick_clear = panel
            .colorbar
            .as_ref()
            .map_or(0.0, |c| tick_outward_px(c.tick_dir, 9.0));
        let title_w = if has_title {
            let t = panel.colorbar.as_ref().map_or("", |c| c.title.as_str());
            Latex::new(t, 0.0, 0.0, 0.036, font, 22)
                .size(&pad)
                .height()
                .max(20.0)
                + 18.0
        } else {
            10.0
        };
        // 12 px gap + 22 px bar + 48 px tick labels + tick_clear + title_w
        12.0 + 22.0 + 48.0 + tick_clear + title_w
    } else if let Some(ref y2) = panel.y2_axis {
        let tick_clear = tick_outward_px(y2.tick_dir, 10.0);
        let title_w = if !y2.title.is_empty() {
            Latex::new(&y2.title, 0.0, 0.0, 0.038, font, 22)
                .size(&pad)
                .height()
                .max(20.0)
                + 18.0
        } else {
            12.0
        };
        54.0 + tick_clear + title_w
    } else if !has_sidebar
        && panel
            .legend
            .as_ref()
            .is_some_and(|l| l.placement == LegendPlacement::OutsideRight)
    {
        185.0
    } else if draw_x && panel.x_axis.categories.is_empty() && !has_sidebar {
        // Reserve half the rightmost numeric x-tick label width + >=14px breathing room from the canvas edge.
        let lsz = panel.x_axis.label_size.unwrap_or(0.036);
        let sample = if panel.x_axis.log {
            "10^{2}".to_string()
        } else if let Some(hi) = estimated_max_x(panel) {
            crate::render::axis::format_g(hi, 4)
        } else {
            "1200".to_string()
        };
        let half_w = 0.5
            * Latex::new(&sample, 0.0, 0.0, lsz, font, 21)
                .size(&pad)
                .width;
        (half_w + 14.0).max(28.0)
    } else {
        24.0
    };

    if draw_x && !panel.x_axis.categories.is_empty() {
        let mut right = base;
        let cap = (0.30 * avail_w).max(base);
        for _ in 0..2 {
            let est_fw = (avail_w - left_m - right).max(120.0);
            let ov = categorical_right_overhang(panel, est_fw, pad, font);
            let needed = if ov > 0.0 {
                if has_sidebar {
                    (ov + 6.0 - 12.0).max(0.0)
                } else {
                    ov + 14.0
                }
            } else {
                0.0
            };
            right = base.max(needed).min(cap);
        }
        return right;
    }

    base
}

/// Vertical pixels reserved directly above `frame.top` for a secondary top `x2_axis`
/// (ticks + top tick labels + optional `x2_axis.title`).
pub fn x2_top_reserve(panel: &PanelSpec, pad: Pad, font: u16) -> f64 {
    let Some(ref x2) = panel.x2_axis else {
        return 0.0;
    };
    let mut h = 30.0 + tick_outward_px(x2.tick_dir, 9.0);
    if !x2.title.is_empty() {
        let th = Latex::new(&x2.title, 0.0, 0.0, 0.036, font, 22)
            .size(&pad)
            .height();
        h += th.max(18.0) + 10.0;
    }
    h
}

/// Compute required top margin above `frame.top` for a panel (x2_axis, panel title, above-frame stamp).
fn measure_top_margin(
    spec: &FigureSpec,
    panel_idx: usize,
    first_main_idx: usize,
    is_top_row: bool,
    pad: Pad,
    font: u16,
) -> f64 {
    let p = &spec.panels[panel_idx];
    let x2_res = x2_top_reserve(p, pad, font);
    let has_stamp = panel_needs_above_header(spec, panel_idx, first_main_idx);
    let title_h = p.title.as_ref().map_or(0.0, |title| {
        Latex::new(title, 0.0, 0.0, 0.038, font, 22)
            .size(&pad)
            .height()
            .max(18.0)
            + 10.0
    });
    let has_fig_header = is_top_row && (spec.header_left.is_some() || spec.header_right.is_some());

    if has_fig_header {
        // Figure-level `header_left`/`header_right` already reserves its own exact hugging
        // clearance above `top_frame_top`. Only add top margin when the top panel itself carries
        // additional above-frame chrome (x2_axis, panel title, or explicit per-panel stamp).
        let mut extra = x2_res + title_h;
        if has_stamp {
            extra += 30.0;
        }
        if extra > 0.0 {
            extra += 4.0;
        }
        return extra;
    }

    let mut top = 12.0 + x2_res;
    if has_stamp {
        top += 30.0;
    }
    top += title_h;
    // Always leave at least 26 px for linear y-axis ×10^n exponent or top tick overhang on top rows.
    top.max(26.0)
}

/// Compute required bottom margin below `frame.bottom` for a panel that draws x labels.
/// Returns `(total_bottom_px, cat_axis_margin, brackets_height, bracket_font_size)`.
fn measure_bottom_margin(
    panel: &PanelSpec,
    est_frame_w: f64,
    pad: Pad,
    font: u16,
) -> (f64, f64, f64, f64) {
    let bracket_font_size = 0.028;
    let mut cat_margin = 0.0;
    let mut brackets_h = 0.0;
    let mut bottom = if !panel.x_axis.categories.is_empty() {
        let cat = build_categorical_x_axis(panel, 0.0, est_frame_w.max(120.0), 0.0, pad, font);
        cat_margin = cat.needed_bottom_margin(pad);
        let mut h = cat_margin;
        if !panel.x_axis.brackets.is_empty() {
            brackets_h = bracket_tiers_height_with_font(
                &panel.x_axis.brackets,
                bracket_font_size,
                font,
                pad,
            );
            h += brackets_h + 4.0;
        }
        h
    } else {
        let tick_clear = tick_outward_px(panel.x_axis.tick_dir, 10.0);
        let label_h = Latex::new("10^{#minus2}", 0.0, 0.0, 0.036, font, 21)
            .size(&pad)
            .height();
        tick_clear + label_h.max(20.0) + 12.0
    };

    if !panel.x_axis.title.is_empty() {
        let th = Latex::new(&panel.x_axis.title, 0.0, 0.0, 0.040, font, 22)
            .size(&pad)
            .height();
        bottom += th.max(20.0) + 12.0;
    } else {
        bottom += 8.0;
    }

    (bottom, cat_margin, brackets_h, bracket_font_size)
}

/// Solve the full pixel layout for `spec` before data rendering begins.
pub fn solve_layout(spec: &FigureSpec) -> SolvedLayout {
    let main_indices: Vec<usize> = spec
        .panels
        .iter()
        .enumerate()
        .filter(|(_, p)| p.inset.is_none())
        .map(|(i, _)| i)
        .collect();
    let n_main = main_indices.len();
    let first_main_idx = main_indices[0];
    let has_sidebar = spec.sidebar.is_some();

    // Resolve grid dimensions when `layout.kind == Grid`.
    let (grid_rows, grid_cols) = match spec.layout.kind {
        LayoutKind::Grid => {
            let cols = if spec.layout.cols > 0 {
                spec.layout.cols
            } else if spec.layout.rows > 0 {
                n_main.div_ceil(spec.layout.rows)
            } else {
                (n_main as f64).sqrt().ceil().max(1.0) as usize
            };
            let min_rows = n_main.div_ceil(cols.max(1));
            let rows = if spec.layout.rows > 0 {
                spec.layout.rows.max(min_rows)
            } else {
                min_rows
            };
            (rows.max(1), cols.max(1))
        }
        LayoutKind::StackV => (n_main.max(1), 1),
        LayoutKind::Single => (1, 1),
    };

    // 1. Default canvas dimensions honoring exact v1.0.0 contract defaults.
    let width = spec.width.unwrap_or_else(|| {
        if has_sidebar {
            if spec.layout.kind == LayoutKind::Grid && grid_cols >= 2 {
                (560.0 * grid_cols as f64 + 320.0).min(2400.0)
            } else {
                1100.0
            }
        } else {
            match spec.layout.kind {
                LayoutKind::Single => 800.0,
                LayoutKind::StackV => 860.0,
                LayoutKind::Grid => {
                    if grid_rows == 1 && grid_cols == 2 {
                        1200.0
                    } else {
                        (600.0 * grid_cols as f64).clamp(800.0, 2400.0)
                    }
                }
            }
        }
    });

    let mut height = spec.height.unwrap_or_else(|| match spec.layout.kind {
        LayoutKind::Single => 600.0,
        LayoutKind::StackV => match n_main {
            0 | 1 => 600.0,
            2 => 720.0,
            3 => 860.0,
            k => 860.0 + 130.0 * (k - 3) as f64,
        },
        LayoutKind::Grid => {
            if grid_rows == 1 {
                600.0
            } else {
                (480.0 * grid_rows as f64).min(1800.0)
            }
        }
    });

    let font = spec.theme.font;
    let make_fig_pad = |w: f64, h: f64| -> Pad {
        let ph = w.min(h).clamp(540.0, 680.0);
        Pad {
            height: ph,
            ttf_height: ph.trunc(),
        }
    };
    let mut fig_pad = make_fig_pad(width, height);

    // 2. Measure global top chrome (suptitle + figure-level header) and bottom chrome (footnote).
    let has_fig_header = spec.header_left.is_some() || spec.header_right.is_some();
    let measure_top_chrome = |pad: Pad| -> (f64, Option<f64>, f64, Option<f64>) {
        let mut tc = 10.0;
        let mut sup_y: Option<f64> = None;
        let mut sup_w = 0.0;
        if let Some(ref sup) = spec.suptitle {
            let sup_font = if font == 42 && !sup.contains("#bf") && !sup.contains("#it") {
                62
            } else {
                font
            };
            let sz = Latex::new(sup, 0.0, 0.0, 0.042, sup_font, 23).size(&pad);
            sup_w = sz.width;
            sup_y = Some(tc + 2.0);
            // Keep a tight, cohesive rhythm between suptitle and figure-level header.
            tc += sz.height().max(22.0) + if has_fig_header { 8.0 } else { 10.0 };
        }

        let mut hdr_y: Option<f64> = None;
        if has_fig_header {
            let hl = spec.header_left.as_deref().unwrap_or("");
            let hr = spec.header_right.as_deref().unwrap_or("");
            let sz_l = if hl.is_empty() {
                None
            } else {
                Some(Latex::new(hl, 0.0, 0.0, 0.036, font, 11).size(&pad))
            };
            let sz_r = if hr.is_empty() {
                None
            } else {
                Some(Latex::new(hr, 0.0, 0.0, 0.034, font, 31).size(&pad))
            };
            let over = sz_l
                .as_ref()
                .map_or(0.0, |s| s.over)
                .max(sz_r.as_ref().map_or(0.0, |s| s.over))
                .max(16.0);
            let under = sz_l
                .as_ref()
                .map_or(0.0, |s| s.under)
                .max(sz_r.as_ref().map_or(0.0, |s| s.under));
            // Hug the top frame border cleanly (~4.5 px below lowest descender, >=8.5 px baseline-to-frame),
            // matching CMS/mplhep above-frame header rhythm.
            let hug_gap = (under + 4.5).max(8.5);
            hdr_y = Some(tc + over);
            tc += over + hug_gap;
        }
        (tc, sup_y, sup_w, hdr_y)
    };
    let (mut top_chrome, mut suptitle_y, mut suptitle_w, mut fig_header_y) =
        measure_top_chrome(fig_pad);

    let mut bottom_chrome = 8.0;
    let mut footnote_h = 0.0;
    if let Some(ref fn_txt) = spec.footnote {
        let sz = Latex::new(fn_txt, 0.0, 0.0, 0.025, font, 11).size(&fig_pad);
        footnote_h = sz.height().max(14.0);
        bottom_chrome += footnote_h + 10.0;
    }

    // 3. Reserve sidebar horizontal width when configured.
    let (plot_region_right, sidebar_x_span) = if let Some(ref sb) = spec.sidebar {
        let sb_w = (width * sb.width_frac).clamp(180.0, 0.56 * width);
        let right_pad = 14.0;
        let sb_x0 = width - right_pad - sb_w;
        let sb_gap = 16.0;
        ((sb_x0 - sb_gap).max(280.0), Some((sb_x0, sb_w)))
    } else {
        (width, None)
    };

    // 4. Auto-grow default height slightly ONLY if explicit height was omitted and tall categorical
    //    labels + brackets would squeeze the frame vertically.
    if spec.height.is_none() && spec.layout.kind != LayoutKind::Grid {
        let bottom_panel = &spec.panels[*main_indices.last().unwrap()];
        let est_w = (plot_region_right - 120.0).max(240.0);
        let (bot_m, _, _, _) = measure_bottom_margin(bottom_panel, est_w, fig_pad, font);
        let min_frames_h = match n_main {
            0 | 1 => 360.0,
            2 => 440.0,
            _ => 500.0,
        };
        let needed_h = top_chrome + 42.0 + min_frames_h + bot_m + bottom_chrome;
        if needed_h > height {
            height = needed_h.ceil();
            fig_pad = make_fig_pad(width, height);
            (top_chrome, suptitle_y, suptitle_w, fig_header_y) = measure_top_chrome(fig_pad);
        }
    }

    // 5. Solve main panel geometries for Single, StackV, or Grid.
    let mut panel_layouts: Vec<Option<PanelLayout>> = vec![None; spec.panels.len()];
    let mut first_frame_x0 = 96.0;
    let mut last_frame_x1 = plot_region_right - 24.0;
    let mut top_frame_top = top_chrome + 32.0;
    let mut bot_frame_bot = height - bottom_chrome - 60.0;
    let _ = bot_frame_bot;

    match spec.layout.kind {
        LayoutKind::Single => {
            let idx = main_indices[0];
            let p = &spec.panels[idx];
            let draw_x = p.x_axis.show_labels.unwrap_or(true);
            let left_m = measure_left_margin(p, fig_pad, font, plot_region_right, draw_x);
            let right_m = measure_right_margin(
                p,
                has_sidebar,
                draw_x,
                left_m,
                plot_region_right,
                fig_pad,
                font,
            );
            let x0 = left_m;
            let x1 = (plot_region_right - right_m).max(x0 + 120.0);
            let top_m = measure_top_margin(spec, idx, first_main_idx, true, fig_pad, font);
            let (bot_m, cat_m, brk_h, brk_fs) = if draw_x {
                measure_bottom_margin(p, x1 - x0, fig_pad, font)
            } else {
                (16.0, 0.0, 0.0, 0.028)
            };
            let f_top = top_chrome + top_m;
            let f_bot = (height - bottom_chrome - bot_m).max(f_top + 100.0);
            let has_cb = panel_has_colorbar(p);
            let cb_x = has_cb.then_some((x1 + 12.0, x1 + 34.0));
            let title_y = compute_panel_title_y(spec, idx, first_main_idx, f_top, fig_pad, font);

            first_frame_x0 = x0;
            last_frame_x1 = x1;
            top_frame_top = f_top;
            bot_frame_bot = f_bot;

            panel_layouts[idx] = Some(PanelLayout {
                panel_idx: idx,
                pad_rect: PadRect {
                    x: 0.0,
                    y: top_chrome,
                    w: plot_region_right,
                    h: height - top_chrome - bottom_chrome,
                },
                frame: Frame {
                    x0,
                    x1,
                    top: f_top,
                    bottom: f_bot,
                    xmin: 0.0,
                    xmax: 1.0,
                    ymin: 0.0,
                    ymax: 1.0,
                    logx: p.x_axis.log,
                    logy: p.y_axis.log,
                },
                text_pad: fig_pad,
                draw_x_labels: draw_x,
                is_inset: false,
                has_colorbar: has_cb,
                cat_axis_margin: cat_m,
                brackets_height: brk_h,
                bracket_font_size: brk_fs,
                title_y,
                show_header: panel_shows_header(spec, idx, first_main_idx),
                colorbar_x: cb_x,
                seam_above: false,
            });
        }
        LayoutKind::StackV => {
            let shared_x = spec.layout.shared_x;
            let gap = resolve_gap(spec.layout.gap, height, if shared_x { 10.0 } else { 18.0 });

            // Compute aligned shared left & right margins across all stacked pads.
            let mut max_left = 64.0f64;
            let mut max_right = 24.0f64;
            for (pos, &idx) in main_indices.iter().enumerate() {
                let p = &spec.panels[idx];
                let draw_x = p
                    .x_axis
                    .show_labels
                    .unwrap_or(!shared_x || pos + 1 == n_main);
                max_left = max_left.max(measure_left_margin(
                    p,
                    fig_pad,
                    font,
                    plot_region_right,
                    draw_x,
                ));
            }
            for (pos, &idx) in main_indices.iter().enumerate() {
                let p = &spec.panels[idx];
                let draw_x = p
                    .x_axis
                    .show_labels
                    .unwrap_or(!shared_x || pos + 1 == n_main);
                max_right = max_right.max(measure_right_margin(
                    p,
                    has_sidebar,
                    draw_x,
                    max_left,
                    plot_region_right,
                    fig_pad,
                    font,
                ));
            }
            let x0 = max_left;
            let x1 = (plot_region_right - max_right).max(x0 + 120.0);

            // Relative heights for each stacked panel.
            let weights: Vec<f64> = if !spec.layout.heights.is_empty() {
                (0..n_main)
                    .map(|i| *spec.layout.heights.get(i).unwrap_or(&1.0))
                    .collect()
            } else if n_main == 1 {
                vec![1.0]
            } else {
                let mut w = vec![1.0; n_main];
                w[0] = 3.2;
                w
            };
            let weight_sum: f64 = weights.iter().sum::<f64>().max(1e-9);

            // Measure per-pad top/bottom extras (in shared_x, only top pad has top chrome and bottom pad has bottom chrome).
            let mut pad_tops = Vec::with_capacity(n_main);
            let mut pad_bots = Vec::with_capacity(n_main);
            let mut pad_cat_m = Vec::with_capacity(n_main);
            let mut pad_brk_h = Vec::with_capacity(n_main);
            let mut pad_brk_fs = Vec::with_capacity(n_main);
            let mut pad_draw_x = Vec::with_capacity(n_main);

            for (pos, &idx) in main_indices.iter().enumerate() {
                let p = &spec.panels[idx];
                let draw_x = p
                    .x_axis
                    .show_labels
                    .unwrap_or(!shared_x || pos + 1 == n_main);
                pad_draw_x.push(draw_x);

                let tm = if pos == 0 {
                    measure_top_margin(spec, idx, first_main_idx, true, fig_pad, font)
                } else {
                    let mut m = 0.0;
                    if let Some(ref title) = p.title {
                        let th = Latex::new(title, 0.0, 0.0, 0.034, font, 22)
                            .size(&fig_pad)
                            .height();
                        m += th.max(16.0) + 6.0;
                    }
                    if p.x2_axis.is_some() {
                        m += 26.0;
                    }
                    m
                };
                pad_tops.push(tm);

                let (bm, cm, bh, bfs) = if draw_x {
                    measure_bottom_margin(p, x1 - x0, fig_pad, font)
                } else {
                    (0.0, 0.0, 0.0, 0.028)
                };
                pad_bots.push(bm);
                pad_cat_m.push(cm);
                pad_brk_h.push(bh);
                pad_brk_fs.push(bfs);
            }

            let total_chrome_v: f64 = pad_tops.iter().sum::<f64>()
                + pad_bots.iter().sum::<f64>()
                + gap * (n_main.saturating_sub(1)) as f64;
            let avail_frames_h =
                (height - top_chrome - bottom_chrome - total_chrome_v).max(80.0 * n_main as f64);

            let mut cur_y = top_chrome;
            first_frame_x0 = x0;
            last_frame_x1 = x1;

            for (pos, &idx) in main_indices.iter().enumerate() {
                let p = &spec.panels[idx];
                let fh = avail_frames_h * (weights[pos] / weight_sum);
                let pad_y0 = cur_y;
                let f_top = cur_y + pad_tops[pos];
                let f_bot = f_top + fh;
                let pad_y1 = f_bot + pad_bots[pos];
                if pos == 0 {
                    top_frame_top = f_top;
                }
                if pos + 1 == n_main {
                    bot_frame_bot = f_bot;
                }
                let has_cb = panel_has_colorbar(p);
                let cb_x = has_cb.then_some((x1 + 12.0, x1 + 34.0));
                let title_y =
                    compute_panel_title_y(spec, idx, first_main_idx, f_top, fig_pad, font);

                panel_layouts[idx] = Some(PanelLayout {
                    panel_idx: idx,
                    pad_rect: PadRect {
                        x: 0.0,
                        y: pad_y0,
                        w: plot_region_right,
                        h: (pad_y1 - pad_y0).max(1.0),
                    },
                    frame: Frame {
                        x0,
                        x1,
                        top: f_top,
                        bottom: f_bot,
                        xmin: 0.0,
                        xmax: 1.0,
                        ymin: 0.0,
                        ymax: 1.0,
                        logx: p.x_axis.log,
                        logy: p.y_axis.log,
                    },
                    text_pad: fig_pad,
                    draw_x_labels: pad_draw_x[pos],
                    is_inset: false,
                    has_colorbar: has_cb,
                    cat_axis_margin: pad_cat_m[pos],
                    brackets_height: pad_brk_h[pos],
                    bracket_font_size: pad_brk_fs[pos],
                    title_y,
                    show_header: panel_shows_header(spec, idx, first_main_idx),
                    colorbar_x: cb_x,
                    seam_above: pos > 0 && shared_x && (gap + pad_tops[pos]) < 24.0,
                });

                cur_y = pad_y1 + gap;
            }
        }
        LayoutKind::Grid => {
            let col_gap = resolve_gap(spec.layout.col_gap, width, 16.0);
            let row_gap = resolve_gap(spec.layout.row_gap, height, 18.0);
            let cell_w = ((plot_region_right - col_gap * (grid_cols.saturating_sub(1)) as f64)
                / grid_cols as f64)
                .max(160.0);

            // Row weights (optional `layout.heights`).
            let row_weights: Vec<f64> = if !spec.layout.heights.is_empty() {
                (0..grid_rows)
                    .map(|r| *spec.layout.heights.get(r).unwrap_or(&1.0))
                    .collect()
            } else {
                vec![1.0; grid_rows]
            };
            let rw_sum: f64 = row_weights.iter().sum::<f64>().max(1e-9);

            // Compute aligned per-column left/right margins and per-row top/bottom margins.
            let mut col_left = vec![64.0f64; grid_cols];
            let mut col_right = vec![24.0f64; grid_cols];
            let mut row_top = vec![26.0f64; grid_rows];
            if has_fig_header {
                row_top[0] = 0.0;
            }
            let mut row_bot = vec![44.0f64; grid_rows];

            for (pos, &idx) in main_indices.iter().enumerate() {
                let r = pos / grid_cols;
                let c_col = pos % grid_cols;
                if r >= grid_rows {
                    break;
                }
                let p = &spec.panels[idx];
                let draw_x = p.x_axis.show_labels.unwrap_or(true);
                col_left[c_col] =
                    col_left[c_col].max(measure_left_margin(p, fig_pad, font, cell_w, draw_x));
                row_top[r] = row_top[r].max(measure_top_margin(
                    spec,
                    idx,
                    first_main_idx,
                    r == 0,
                    fig_pad,
                    font,
                ));
            }
            for (pos, &idx) in main_indices.iter().enumerate() {
                let r = pos / grid_cols;
                let c_col = pos % grid_cols;
                if r >= grid_rows {
                    break;
                }
                let p = &spec.panels[idx];
                let draw_x = p.x_axis.show_labels.unwrap_or(true);
                let cell_has_sb = has_sidebar && c_col + 1 == grid_cols;
                col_right[c_col] = col_right[c_col].max(measure_right_margin(
                    p,
                    cell_has_sb,
                    draw_x,
                    col_left[c_col],
                    cell_w,
                    fig_pad,
                    font,
                ));
            }
            for (pos, &idx) in main_indices.iter().enumerate() {
                let r = pos / grid_cols;
                let c_col = pos % grid_cols;
                if r >= grid_rows {
                    break;
                }
                let p = &spec.panels[idx];
                let draw_x = p.x_axis.show_labels.unwrap_or(true);
                let fw = (cell_w - col_left[c_col] - col_right[c_col]).max(100.0);
                if draw_x {
                    let (bm, _, _, _) = measure_bottom_margin(p, fw, fig_pad, font);
                    row_bot[r] = row_bot[r].max(bm);
                } else {
                    row_bot[r] = row_bot[r].max(10.0);
                }
            }

            let total_row_chrome: f64 = row_top.iter().sum::<f64>()
                + row_bot.iter().sum::<f64>()
                + row_gap * (grid_rows.saturating_sub(1)) as f64;
            let avail_frames_h = (height - top_chrome - bottom_chrome - total_row_chrome)
                .max(100.0 * grid_rows as f64);

            let mut row_y0s = Vec::with_capacity(grid_rows);
            let mut row_fh = Vec::with_capacity(grid_rows);
            let mut cy = top_chrome;
            for r in 0..grid_rows {
                let fh = avail_frames_h * (row_weights[r] / rw_sum);
                row_y0s.push(cy);
                row_fh.push(fh);
                cy += row_top[r] + fh + row_bot[r] + row_gap;
            }

            let mut min_x0 = f64::INFINITY;
            let mut max_x1 = f64::NEG_INFINITY;
            let mut min_top = f64::INFINITY;
            let mut max_bot = f64::NEG_INFINITY;

            for (pos, &idx) in main_indices.iter().enumerate() {
                let r = pos / grid_cols;
                let c_col = pos % grid_cols;
                if r >= grid_rows {
                    break;
                }
                let p = &spec.panels[idx];
                let cell_x0 = c_col as f64 * (cell_w + col_gap);
                let x0 = cell_x0 + col_left[c_col];
                let x1 = (cell_x0 + cell_w - col_right[c_col]).max(x0 + 80.0);
                let pad_y0 = row_y0s[r];
                let f_top = pad_y0 + row_top[r];
                let f_bot = f_top + row_fh[r];
                let pad_h = row_top[r] + row_fh[r] + row_bot[r];
                let draw_x = p.x_axis.show_labels.unwrap_or(true);
                let (_, cat_m, brk_h, brk_fs) = if draw_x {
                    measure_bottom_margin(p, x1 - x0, fig_pad, font)
                } else {
                    (0.0, 0.0, 0.0, 0.028)
                };
                let has_cb = panel_has_colorbar(p);
                let cb_x = has_cb.then_some((x1 + 12.0, x1 + 34.0));
                let title_y =
                    compute_panel_title_y(spec, idx, first_main_idx, f_top, fig_pad, font);

                min_x0 = min_x0.min(x0);
                max_x1 = max_x1.max(x1);
                min_top = min_top.min(f_top);
                max_bot = max_bot.max(f_bot);

                panel_layouts[idx] = Some(PanelLayout {
                    panel_idx: idx,
                    pad_rect: PadRect {
                        x: cell_x0,
                        y: pad_y0,
                        w: cell_w,
                        h: pad_h,
                    },
                    frame: Frame {
                        x0,
                        x1,
                        top: f_top,
                        bottom: f_bot,
                        xmin: 0.0,
                        xmax: 1.0,
                        ymin: 0.0,
                        ymax: 1.0,
                        logx: p.x_axis.log,
                        logy: p.y_axis.log,
                    },
                    text_pad: fig_pad,
                    draw_x_labels: draw_x,
                    is_inset: false,
                    has_colorbar: has_cb,
                    cat_axis_margin: cat_m,
                    brackets_height: brk_h,
                    bracket_font_size: brk_fs,
                    title_y,
                    show_header: panel_shows_header(spec, idx, first_main_idx),
                    colorbar_x: cb_x,
                    seam_above: false,
                });
            }

            if min_x0.is_finite() {
                first_frame_x0 = min_x0;
                last_frame_x1 = max_x1;
                top_frame_top = min_top;
                bot_frame_bot = max_bot;
            }
        }
    }

    // 6. Solve inset panels relative to their parent frames.
    for (idx, p) in spec.panels.iter().enumerate() {
        let Some(ins) = p.inset else { continue };
        let parent_f = panel_layouts[ins.parent]
            .as_ref()
            .map(|pl| pl.frame)
            .unwrap_or(Frame {
                x0: first_frame_x0,
                x1: last_frame_x1,
                top: top_frame_top,
                bottom: bot_frame_bot,
                xmin: 0.0,
                xmax: 1.0,
                ymin: 0.0,
                ymax: 1.0,
                logx: false,
                logy: false,
            });
        let pw = (parent_f.x1 - parent_f.x0).max(1.0);
        let ph = (parent_f.bottom - parent_f.top).max(1.0);
        let [fx, fy, fw, fh] = ins.rect;
        let box_x = parent_f.x0 + fx * pw;
        let box_w = (fw * pw).max(60.0);
        let box_h = (fh * ph).max(50.0);
        let box_y = parent_f.bottom - (fy + fh) * ph;

        let inset_pad_h = (fig_pad.height * 0.68).clamp(320.0, 460.0);
        let inset_pad = Pad {
            height: inset_pad_h,
            ttf_height: inset_pad_h.trunc(),
        };
        let draw_x = p.x_axis.show_labels.unwrap_or(true);
        let in_left = if p.y_axis.title.is_empty() {
            38.0
        } else {
            54.0
        };
        let in_right = if panel_has_colorbar(p) { 78.0 } else { 10.0 };
        let in_top = if p.title.is_some() { 24.0 } else { 10.0 };
        let in_bot = if !draw_x {
            10.0
        } else if p.x_axis.title.is_empty() {
            24.0
        } else {
            42.0
        };
        let ix0 = box_x + in_left;
        let ix1 = (box_x + box_w - in_right).max(ix0 + 36.0);
        let itop = box_y + in_top;
        let ibot = (box_y + box_h - in_bot).max(itop + 32.0);
        let has_cb = panel_has_colorbar(p);
        let cb_x = has_cb.then_some((ix1 + 8.0, ix1 + 20.0));
        let title_y = p.title.as_ref().map(|_| itop - 8.0);

        panel_layouts[idx] = Some(PanelLayout {
            panel_idx: idx,
            pad_rect: PadRect {
                x: box_x,
                y: box_y,
                w: box_w,
                h: box_h,
            },
            frame: Frame {
                x0: ix0,
                x1: ix1,
                top: itop,
                bottom: ibot,
                xmin: 0.0,
                xmax: 1.0,
                ymin: 0.0,
                ymax: 1.0,
                logx: p.x_axis.log,
                logy: p.y_axis.log,
            },
            text_pad: inset_pad,
            draw_x_labels: draw_x,
            is_inset: true,
            has_colorbar: has_cb,
            cat_axis_margin: 0.0,
            brackets_height: 0.0,
            bracket_font_size: 0.026,
            title_y,
            show_header: panel_shows_header(spec, idx, first_main_idx),
            colorbar_x: cb_x,
            seam_above: false,
        });
    }

    let panels: Vec<PanelLayout> = panel_layouts
        .into_iter()
        .map(|opt| opt.expect("every panel solved"))
        .collect();
    let suptitle_pos = suptitle_y.map(|y| {
        // Center suptitle over the plot frame span (so sidebar plots stay visually centered above
        // the plot frame and headers), clamped gently within the canvas bounds so wide titles never clip.
        let frame_cx = 0.5 * (first_frame_x0 + last_frame_x1);
        let half_w = 0.5 * suptitle_w;
        let lo = (half_w + 12.0).min(0.5 * width);
        let hi = (width - half_w - 12.0).max(0.5 * width);
        (frame_cx.clamp(lo, hi), y)
    });
    let footnote_pos = spec
        .footnote
        .as_ref()
        .map(|_| (first_frame_x0, height - 8.0 - 0.15 * footnote_h));
    let sidebar_rect = sidebar_x_span.map(|(sx, sw)| PadRect {
        x: sx,
        y: top_frame_top,
        w: sw,
        h: (height - bottom_chrome - top_frame_top).max(120.0),
    });
    let pt_per_px = 566.929_133_858_267_7 / width.max(800.0);

    SolvedLayout {
        width,
        height,
        pt_per_px,
        fig_pad,
        suptitle_pos,
        fig_header_y,
        fig_header_span: (first_frame_x0, last_frame_x1),
        footnote_pos,
        sidebar_rect,
        panels,
    }
}

fn compute_panel_title_y(
    spec: &FigureSpec,
    panel_idx: usize,
    first_main_idx: usize,
    f_top: f64,
    pad: Pad,
    font: u16,
) -> Option<f64> {
    let p = &spec.panels[panel_idx];
    p.title.as_ref()?;
    let mut y = f_top - 10.0 - x2_top_reserve(p, pad, font);
    if panel_needs_above_header(spec, panel_idx, first_main_idx) {
        y -= 30.0;
    }
    Some(y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_categorical_right_margin_reserves_tail_overhang() {
        let spec = FigureSpec::from_json(
            r#"{
                "experiment": "atlas",
                "width": 960,
                "height": 500,
                "panels": [{
                    "x_axis": {
                        "categories": ["SR-BDT1", "SR-BDT2", "SR-C1C1-LM", "SR-Wh-LM", "SR-Wh-HM"],
                        "label_angle": -30
                    },
                    "y_axis": {"title": "Rel. unc."},
                    "layers": [{"kind": "hist", "values": [0.2, 0.3, 0.4, 0.3, 0.35]}]
                }]
            }"#,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        let p = &lay.panels[0];
        let right_margin = lay.width - p.frame.x1;
        let overhang = categorical_right_overhang(
            &spec.panels[0],
            p.frame.x1 - p.frame.x0,
            lay.fig_pad,
            spec.theme.font,
        );
        assert!(
            right_margin >= overhang + 10.0,
            "right margin ({right_margin:.1}) must clear rotated tail overhang ({overhang:.1})"
        );
    }

    #[test]
    fn numeric_right_margin_leaves_breathing_room_for_wide_ticks() {
        let spec = FigureSpec::from_json(
            r#"{
                "experiment": "cms",
                "width": 860,
                "height": 720,
                "panels": [{
                    "x_axis": {"title": "p_{T}^{miss} [GeV]", "range": [200, 1400]},
                    "y_axis": {"title": "Events"},
                    "layers": [{"kind": "curve", "x": [200, 1400], "y": [10, 1]}]
                }]
            }"#,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        let right_margin = lay.width - lay.panels[0].frame.x1;
        let tick_half = 0.5
            * Latex::new("1400", 0.0, 0.0, 0.036, spec.theme.font, 21)
                .size(&lay.fig_pad)
                .width;
        assert!(
            right_margin >= tick_half + 12.0,
            "right margin ({right_margin:.1}) must clear rightmost '1400' half-width ({tick_half:.1}) by >=12px"
        );
    }

    #[test]
    fn header_right_aligns_to_plot_frame_right_spine_with_sidebar() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "none",
                "header_left": "#bf{CMS + ATLAS}",
                "header_right": "95% CL (13 TeV)",
                "sidebar": {
                    "side": "right",
                    "width_frac": 0.34,
                    "blocks": [{"kind": "note", "text": "Summary"}]
                },
                "panels": [{
                    "x_axis": {"range": [80, 550]},
                    "y_axis": {"range": [0, 500]},
                    "layers": [{"kind": "curve", "x": [100, 400], "y": [100, 300]}]
                }]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        assert!(lay.sidebar_rect.is_some());
        assert!(
            (lay.fig_header_span.1 - lay.panels[0].frame.x1).abs() < 1e-6,
            "header_right ({}) must align to plot frame right spine ({}), not canvas/sidebar edge",
            lay.fig_header_span.1,
            lay.panels[0].frame.x1
        );
    }

    #[test]
    fn figure_header_hugs_top_frame_tightly_and_suptitle_centers_on_plot() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "none",
                "width": 1360,
                "height": 740,
                "suptitle": "pp #rightarrow #tilde{#chi}_{1}^{#pm} #tilde{#chi}_{2}^{0} (Wino-bino)",
                "header_left": "#bf{CMS + ATLAS}  SUSY Survey",
                "header_right": "95% CL (#sqrt{s} = 13 TeV, Run 2)",
                "sidebar": {
                    "side": "right",
                    "width_frac": 0.38,
                    "blocks": [{"kind": "note", "text": "Summary"}]
                },
                "panels": [{
                    "x_axis": {"range": [80, 500]},
                    "y_axis": {"range": [0, 100]},
                    "layers": [{"kind": "curve", "x": [100, 300], "y": [10, 80]}]
                }]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        let f = &lay.panels[0].frame;
        let hy = lay.fig_header_y.expect("fig_header_y set");
        let gap = f.top - hy;
        assert!(
            (8.0..=14.0).contains(&gap),
            "figure header baseline ({hy:.1}) should hug top frame ({:.1}) within 8..14px, got {gap:.1}px",
            f.top
        );
        let (sup_x, _) = lay.suptitle_pos.expect("suptitle_pos set");
        let frame_cx = 0.5 * (f.x0 + f.x1);
        assert!(
            (sup_x - frame_cx).abs() < 1.0,
            "suptitle x ({sup_x:.1}) should center over plot frame ({frame_cx:.1}), not canvas midpoint ({:.1})",
            0.5 * lay.width
        );
    }

    #[test]
    fn figure_header_hugs_top_row_in_grid_without_panel_titles() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "none",
                "header_left": "#bf{CMS + ATLAS}",
                "header_right": "138 fb^{-1} (13 TeV)",
                "layout": {"kind": "grid", "rows": 1, "cols": 2},
                "panels": [
                    {"x_axis": {"range": [0, 10]}, "y_axis": {"range": [0, 10]}, "layers": [{"kind": "curve", "x": [1, 9], "y": [1, 9]}]},
                    {"x_axis": {"range": [0, 10]}, "y_axis": {"range": [0, 10]}, "layers": [{"kind": "curve", "x": [1, 9], "y": [9, 1]}]}
                ]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        let hy = lay.fig_header_y.expect("fig_header_y set");
        let gap = lay.panels[0].frame.top - hy;
        assert!(
            (8.0..=14.0).contains(&gap),
            "grid figure header baseline ({hy:.1}) should hug top frame ({:.1}) within 8..14px, got {gap:.1}px",
            lay.panels[0].frame.top
        );
    }
}
