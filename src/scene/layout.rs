//! Geometry solver for declarative `FigureSpec` layouts: `Single`, `StackV(1..N)`, `Grid(rows, cols)`,
//! `SidebarRight`, and `Inset` panels, with exact measured margins for categorical axes, multi-tier
//! brackets, secondary axes, colorbars, suptitles, headers, and footnotes.

use crate::plots::theme::LabelLoc;
use crate::plots::{LegendPlacement, PAPER_WIDTH};
use crate::render::axis::{
    bracket_tiers_height_with_font, format_g, pixel, CategoricalAxis, TickDir,
};
use crate::render::latex::FormSize;
use crate::render::pad::{Frame, PadRect};
use crate::render::{Latex, Pad};

use super::spec::{FigureSpec, LayerKind, LayoutKind, LayoutSpec, PanelSpec};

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

/// Relative font size for bracket labels and captions below a categorical x-axis.
const BRACKET_FONT_SIZE: f64 = 0.028;

/// Upper bound on grid rows/columns to guard against pathological layout allocations.
const MAX_GRID: usize = 10_000;

/// Pad-scaled font helper used to measure and draw panel typography.
#[derive(Clone, Copy)]
pub(super) struct Lettering {
    pub font: u16,
    pub pad: Pad,
}

impl Lettering {
    /// Creates a [`Lettering`] context for a pad of `height` pixels.
    fn new(font: u16, height: f64) -> Self {
        let pad = Pad {
            height,
            ttf_height: height.trunc(),
        };
        Self { font, pad }
    }

    pub fn measure(self, text: &str, size: f64) -> FormSize {
        Latex::new(text, 0.0, 0.0, size, self.font, 11).size(&self.pad)
    }

    /// Returns the maximum rendered width in pixels across `texts`.
    pub fn widest<'t>(self, texts: impl IntoIterator<Item = &'t String>, size: f64) -> f64 {
        let widths = texts.into_iter().map(|t| self.measure(t, size).width);
        widths.fold(0.0, f64::max)
    }

    /// Builds a [`Latex`] label snapped to integer canvas pixels.
    pub fn label<'t>(self, text: &'t str, x: f64, y: f64, size: f64, align: u8) -> Latex<'t> {
        Latex::new(text, pixel(x), pixel(y), size, self.font, align)
    }

    /// Returns vertical height reserved for `title` (at least `least` px), or `None` if empty.
    fn title_height(self, title: &str, size: f64, least: f64) -> Option<f64> {
        (!title.is_empty()).then(|| self.measure(title, size).height().max(least))
    }
}

/// Selects bold Helvetica for figure suptitles unless the text already specifies markup styling.
pub(super) fn suptitle_font(text: &str, font: u16) -> u16 {
    if font == 42 && !text.contains("#bf") && !text.contains("#it") {
        62
    } else {
        font
    }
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
    let categories = &panel.x_axis.categories;
    let n = categories.len();
    if n == 0 {
        return 0.0;
    }
    let size = panel.x_axis.label_size.unwrap_or(0.032);
    let bin_w = (frame_w / n as f64).max(1.0);
    if (Lettering { font, pad }).widest(categories, size) <= 0.85 * bin_w {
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
    let axis = CategoricalAxis::new(x0, x1, y, panel.x_axis.categories.clone())
        .angle(resolve_cat_angle(panel, (x1 - x0).abs(), pad, font))
        .label_size(panel.x_axis.label_size.unwrap_or(0.032))
        .tick_dir(panel.x_axis.tick_dir)
        .font(font)
        .auto_shrink(true);
    match panel.x_axis.color {
        Some(color) => axis.color(color),
        None => axis,
    }
}

/// Determine whether a panel should display a colorbar.
pub fn panel_has_colorbar(panel: &PanelSpec) -> bool {
    let mut kinds = panel.layers.iter().map(|l| &l.kind);
    let has_heatmap = kinds.any(|kind| matches!(kind, LayerKind::Heatmap { .. }));
    match &panel.colorbar {
        Some(cb) => cb.show && (has_heatmap || cb.z_range.is_some()),
        None => has_heatmap,
    }
}

/// Returns `true` if the figure defines a top-level `header_left` or `header_right`.
fn has_figure_header(spec: &FigureSpec) -> bool {
    spec.header_left.is_some() || spec.header_right.is_some()
}

/// Determine whether a panel draws the experiment header stamp.
pub fn panel_shows_header(spec: &FigureSpec, panel_idx: usize, first_main_idx: usize) -> bool {
    let p = &spec.panels[panel_idx];
    match &p.header {
        Some(header) => header.show,
        // If figure-level header_left/header_right is provided, skip redundant per-panel stamp by default.
        None => p.inset.is_none() && !has_figure_header(spec) && panel_idx == first_main_idx,
    }
}

/// Resolve the effective [`LabelLoc`] for a panel's header.
pub fn panel_label_loc(spec: &FigureSpec, panel: &PanelSpec) -> LabelLoc {
    let own = panel.header.as_ref().and_then(|h| h.label_loc);
    own.unwrap_or(spec.theme.label_loc)
}

/// Resolves `(stamp, lumi, extra_lines)` for a panel header, falling back to figure-level values.
pub(super) fn header_texts<'a>(
    spec: &'a FigureSpec,
    panel: &'a PanelSpec,
) -> (&'a str, &'a str, &'a [String]) {
    let own = panel.header.as_ref();
    (
        own.and_then(|h| h.cms_label.as_ref())
            .unwrap_or(&spec.cms_label),
        own.and_then(|h| h.lumi_label.as_ref())
            .unwrap_or(&spec.lumi_label),
        own.and_then(|h| h.extra_lines.as_ref())
            .unwrap_or(&spec.extra_lines),
    )
}

/// Determine whether a panel needs space above `frame.top` for an experiment stamp or lumi label.
fn panel_needs_above_header(spec: &FigureSpec, panel_idx: usize, first_main_idx: usize) -> bool {
    if !panel_shows_header(spec, panel_idx, first_main_idx) {
        return false;
    }
    let p = &spec.panels[panel_idx];
    let (stamp, lumi, _) = header_texts(spec, p);
    match panel_label_loc(spec, p) {
        LabelLoc::AboveLeft | LabelLoc::Split => !stamp.is_empty() || !lumi.is_empty(),
        LabelLoc::InsideTopLeft | LabelLoc::InsideTopLeftStacked => {
            spec.experiment == crate::plots::Experiment::Cms && !lumi.is_empty()
        }
        LabelLoc::AtlasInside | LabelLoc::InsideTopRight => false,
    }
}

/// Outward protrusion of a tick of length `len` beyond the frame edge.
pub(super) fn tick_outward_px(dir: TickDir, len: f64) -> f64 {
    match dir {
        TickDir::In => 0.0,
        TickDir::Out => len,
        TickDir::Both => 0.5 * len,
    }
}

/// Compute required left margin for a panel (y-tick labels / y-categories + y-title + bracket caption clearance).
fn measure_left_margin(
    panel: &PanelSpec,
    text: Lettering,
    avail_w: f64,
    with_brackets: bool,
) -> f64 {
    let axis = &panel.y_axis;
    let tick_clear = tick_outward_px(axis.tick_dir, 10.0);
    let labels = if !axis.categories.is_empty() {
        let widest = text.widest(&axis.categories, axis.label_size.unwrap_or(0.032));
        widest.min(0.34 * avail_w) + tick_clear + 24.0
    } else if axis.log {
        64.0 + tick_clear
    } else {
        58.0 + tick_clear
    };
    let title = text.title_height(&axis.title, 0.040, 20.0);
    let mut margin = labels + title.map_or(12.0, |h| h + 18.0);

    if with_brackets {
        let captions = panel.x_axis.brackets.iter().map(|b| &b.caption);
        let widest = text.widest(captions, BRACKET_FONT_SIZE);
        if widest > 0.0 {
            margin = margin.max((widest + 18.0).min(138.0));
        }
    }
    margin.max(56.0).min(0.42 * avail_w)
}

/// Measure how many pixels rotated categorical x-axis labels extend past `frame.x1`.
fn categorical_right_overhang(panel: &PanelSpec, frame_w: f64, text: Lettering) -> f64 {
    let n = panel.x_axis.categories.len();
    let cat = build_categorical_x_axis(panel, 0.0, frame_w, 0.0, text.pad, text.font);
    let size = cat.effective_label_size(text.pad);
    let mut angle = (cat.angle + 180.0).rem_euclid(360.0) - 180.0;
    if angle <= -180.0 {
        angle += 360.0;
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    let bin_w = frame_w / n as f64;
    let mut max_overhang = 0.0f64;
    for (k, label) in panel.x_axis.categories.iter().enumerate() {
        if label.is_empty() {
            continue;
        }
        let sz = text.measure(label, size);
        // Bounding box around the anchor matching `CategoricalAxis` alignment (centered above, or anchored at end/start when rotated).
        let (left, base) = if angle.abs() < 1e-3 {
            (-(0.5 * sz.width).floor(), 0.0)
        } else {
            let left = if angle > 0.0 { -sz.width } else { 0.0 };
            (left, 0.5 * (sz.over - sz.under) + 1.0)
        };
        // SVG rotate(-angle): x' = x * cos(angle) + y * sin(angle)
        let mut reach = f64::NEG_INFINITY;
        for x in [left, left + sz.width] {
            for y in [base - sz.over, base + sz.under] {
                reach = reach.max(x * cos + y * sin);
            }
        }
        let dist_to_right = (n as f64 - 0.5 - k as f64) * bin_w;
        max_overhang = max_overhang.max(reach - dist_to_right);
    }
    max_overhang
}

/// Estimate the largest x-value shown on a numeric x-axis for right-margin tick clearance.
fn estimated_max_x(panel: &PanelSpec) -> Option<f64> {
    if let Some((_, hi)) = panel.x_axis.range {
        return Some(hi);
    }
    let mut hi = f64::NEG_INFINITY;
    let mut see = |xs: &mut dyn Iterator<Item = f64>| {
        hi = xs.filter(|x| x.is_finite()).fold(hi, f64::max);
    };
    for layer in &panel.layers {
        match &layer.kind {
            LayerKind::HistStack { edges: Some(e), .. }
            | LayerKind::Hist { edges: Some(e), .. }
            | LayerKind::Data { edges: Some(e), .. }
            | LayerKind::Bars { edges: Some(e), .. } => see(&mut e.last().copied().into_iter()),
            LayerKind::Data { x: Some(x), .. } | LayerKind::Bars { x: Some(x), .. } => {
                see(&mut x.iter().copied());
            }
            LayerKind::Curve { segments, .. } => see(&mut segments.iter().flatten().map(|p| p.0)),
            LayerKind::Band {
                x, x_hi, polygons, ..
            } => {
                see(&mut x.iter().chain(x_hi).copied());
                see(&mut polygons.iter().flatten().map(|p| p.0));
            }
            _ => {}
        }
    }
    hi.is_finite().then_some(hi)
}

/// Compute required right margin for a panel (colorbar, y2_axis, outside-right legend,
/// rotated categorical tail overhang, or wide rightmost numeric x-tick clearance).
fn measure_right_margin(
    panel: &PanelSpec,
    has_sidebar: bool,
    draw_x: bool,
    left_m: f64,
    avail_w: f64,
    text: Lettering,
) -> f64 {
    let legend_outside =
        (panel.legend.as_ref()).is_some_and(|l| l.placement == LegendPlacement::OutsideRight);
    let base = if panel_has_colorbar(panel) {
        let (title, tick_dir) = (panel.colorbar.as_ref())
            .map_or(("", TickDir::In), |cb| (cb.title.as_str(), cb.tick_dir));
        let title = text.title_height(title, 0.036, 20.0);
        // 12 px gap + 22 px bar + 48 px tick labels + ticks + title
        12.0 + 22.0 + 48.0 + tick_outward_px(tick_dir, 9.0) + title.map_or(10.0, |h| h + 18.0)
    } else if let Some(y2) = &panel.y2_axis {
        let title = text.title_height(&y2.title, 0.038, 20.0);
        54.0 + tick_outward_px(y2.tick_dir, 10.0) + title.map_or(12.0, |h| h + 18.0)
    } else if !has_sidebar && legend_outside {
        185.0
    } else if draw_x && panel.x_axis.categories.is_empty() && !has_sidebar {
        // Reserve half the rightmost numeric x-tick label width + >=14px breathing room from the canvas edge.
        let sample = if panel.x_axis.log {
            "10^{2}".to_string()
        } else {
            estimated_max_x(panel).map_or("1200".to_string(), |hi| format_g(hi, 4))
        };
        let size = panel.x_axis.label_size.unwrap_or(0.036);
        (0.5 * text.measure(&sample, size).width + 14.0).max(28.0)
    } else {
        24.0
    };
    if !draw_x || panel.x_axis.categories.is_empty() {
        return base;
    }

    // Rotated category labels can overhang to the right by an amount that depends on frame width;
    // run a second pass to refine the right margin.
    let cap = (0.30 * avail_w).max(base);
    let mut right = base;
    for _ in 0..2 {
        let frame_w = (avail_w - left_m - right).max(120.0);
        let overhang = categorical_right_overhang(panel, frame_w, text);
        let needed = if overhang <= 0.0 {
            0.0
        } else if has_sidebar {
            overhang + 6.0 - 12.0
        } else {
            overhang + 14.0
        };
        right = base.max(needed).min(cap);
    }
    right
}

/// Vertical pixels reserved directly above `frame.top` for a secondary top `x2_axis`
/// (ticks + top tick labels + optional `x2_axis.title`).
pub fn x2_top_reserve(panel: &PanelSpec, pad: Pad, font: u16) -> f64 {
    let Some(x2) = &panel.x2_axis else {
        return 0.0;
    };
    let title = (Lettering { font, pad }).title_height(&x2.title, 0.036, 18.0);
    30.0 + tick_outward_px(x2.tick_dir, 9.0) + title.map_or(0.0, |h| h + 10.0)
}

/// Compute required top margin above `frame.top` for a panel (x2_axis, panel title, above-frame stamp).
fn measure_top_margin(
    spec: &FigureSpec,
    panel_idx: usize,
    first_main_idx: usize,
    is_top_row: bool,
    text: Lettering,
) -> f64 {
    let p = &spec.panels[panel_idx];
    let x2_res = x2_top_reserve(p, text.pad, text.font);
    let stamp_h = if panel_needs_above_header(spec, panel_idx, first_main_idx) {
        30.0
    } else {
        0.0
    };
    let title_h =
        (p.title.as_ref()).map_or(0.0, |t| text.measure(t, 0.038).height().max(18.0) + 10.0);
    if is_top_row && has_figure_header(spec) {
        // Figure-level `header_left`/`header_right` already reserves its own exact hugging
        // clearance above `top_frame_top`. Only add top margin when the top panel itself carries
        // additional above-frame chrome (x2_axis, panel title, or explicit per-panel stamp).
        let extra = x2_res + title_h + stamp_h;
        return if extra > 0.0 { extra + 4.0 } else { extra };
    }
    // Always leave at least 26 px for linear y-axis ×10^n exponent or top tick overhang on top rows.
    (12.0 + x2_res + stamp_h + title_h).max(26.0)
}

/// Vertical clearance below a panel frame: total bottom margin, category label span, and bracket tier span.
#[derive(Clone, Copy, Default)]
struct BottomMargin {
    total: f64,
    labels: f64,
    brackets: f64,
}

/// Compute required bottom margin below `frame.bottom` for a panel that draws x labels.
fn measure_bottom_margin(panel: &PanelSpec, est_frame_w: f64, text: Lettering) -> BottomMargin {
    let axis = &panel.x_axis;
    let Lettering { font, pad } = text;
    let mut margin = BottomMargin::default();
    if !axis.categories.is_empty() {
        let cat = build_categorical_x_axis(panel, 0.0, est_frame_w.max(120.0), 0.0, pad, font);
        margin.labels = cat.needed_bottom_margin(pad);
        margin.total = margin.labels;
        if !axis.brackets.is_empty() {
            margin.brackets =
                bracket_tiers_height_with_font(&axis.brackets, BRACKET_FONT_SIZE, font, pad);
            margin.total += margin.brackets + 4.0;
        }
    } else {
        let label_h = text.measure("10^{#minus2}", 0.036).height();
        margin.total = tick_outward_px(axis.tick_dir, 10.0) + label_h.max(20.0) + 12.0;
    }
    let title = text.title_height(&axis.title, 0.040, 20.0);
    margin.total += title.map_or(8.0, |h| h + 12.0);
    margin
}

/// Top-level figure chrome above the panels (suptitle and figure-level header).
struct TopChrome {
    height: f64,
    /// `(top_y, measured_width)` of the suptitle, if present.
    suptitle: Option<(f64, f64)>,
    header_y: Option<f64>,
}

impl TopChrome {
    fn measure(spec: &FigureSpec, text: Lettering) -> Self {
        let has_header = has_figure_header(spec);
        let mut height = 10.0;
        let suptitle = spec.suptitle.as_ref().map(|title| {
            let font = suptitle_font(title, text.font);
            let size = Lettering { font, ..text }.measure(title, 0.042);
            let top = height + 2.0;
            // Keep a tight, cohesive rhythm between suptitle and figure-level header.
            height += size.height().max(22.0) + if has_header { 8.0 } else { 10.0 };
            (top, size.width)
        });
        let header_y = has_header.then(|| {
            let left = text.measure(spec.header_left.as_deref().unwrap_or(""), 0.036);
            let right = text.measure(spec.header_right.as_deref().unwrap_or(""), 0.034);
            let over = left.over.max(right.over).max(16.0);
            let baseline = height + over;
            // Hug the top frame border cleanly (~4.5 px below lowest descender, >=8.5 px baseline-to-frame),
            // matching CMS/mplhep above-frame header rhythm.
            height += over + (left.under.max(right.under) + 4.5).max(8.5);
            baseline
        });
        Self {
            height,
            suptitle,
            header_y,
        }
    }
}

/// Computes `(rows, cols)` for a grid of `n` panels, expanding rows if needed so `rows * cols >= n`.
fn grid_shape(layout: &LayoutSpec, n: usize) -> (usize, usize) {
    let (rows, cols) = (layout.rows.min(MAX_GRID), layout.cols.min(MAX_GRID));
    let cols = match (rows, cols) {
        (0, 0) => (n as f64).sqrt().ceil() as usize,
        (_, 0) => n.div_ceil(rows),
        _ => cols,
    };
    (rows.max(n.div_ceil(cols)), cols)
}

/// Returns relative height weights for `n` rows, defaulting to `first` for row 0 and `1.0` for remaining rows.
fn height_shares(heights: &[f64], rows: usize, first: f64) -> Vec<f64> {
    let mut weights: Vec<f64> = heights.iter().copied().take(rows).collect();
    if weights.is_empty() {
        weights.push(first);
    }
    weights.resize(rows, 1.0);
    let sum = weights.iter().sum::<f64>().max(1e-9);
    weights.iter().map(|w| w / sum).collect()
}

/// Solve the full pixel layout for `spec` before data rendering begins.
///
/// # Panics
/// Panics if every panel is an inset; [`FigureSpec::from_json`] and [`draw`](super::render::draw) reject such figures.
pub fn solve_layout(spec: &FigureSpec) -> SolvedLayout {
    let mains: Vec<usize> = (0..spec.panels.len())
        .filter(|&i| spec.panels[i].inset.is_none())
        .collect();
    let n_main = mains.len();
    let kind = match spec.layout.kind {
        // `LayoutKind::Single` with multiple non-inset panels falls back to vertical stacking.
        LayoutKind::Single if n_main > 1 => LayoutKind::StackV,
        kind => kind,
    };
    let (rows, cols) = match kind {
        LayoutKind::Grid => grid_shape(&spec.layout, n_main),
        _ => (n_main, 1),
    };

    // 1. Default canvas dimensions honoring exact v1.0.0 contract defaults.
    let width = spec.width.unwrap_or(match kind {
        LayoutKind::Grid if spec.sidebar.is_some() && cols >= 2 => {
            (560.0 * cols as f64 + 320.0).min(2400.0)
        }
        _ if spec.sidebar.is_some() => 1100.0,
        LayoutKind::Single => 800.0,
        LayoutKind::StackV => 860.0,
        LayoutKind::Grid if (rows, cols) == (1, 2) => 1200.0,
        LayoutKind::Grid => (600.0 * cols as f64).clamp(800.0, 2400.0),
    });
    let mut height = spec.height.unwrap_or(match (kind, rows) {
        (_, 1) => 600.0,
        (LayoutKind::Grid, _) => (480.0 * rows as f64).min(1800.0),
        (_, 2) => 720.0,
        _ => 860.0 + 130.0 * (rows as f64 - 3.0),
    });

    // 2. Measure global top chrome (suptitle + figure-level header) and bottom chrome (footnote).
    let lettering =
        |height: f64| Lettering::new(spec.theme.font, width.min(height).clamp(540.0, 680.0));
    let mut text = lettering(height);
    let mut top = TopChrome::measure(spec, text);
    let footnote_h =
        (spec.footnote.as_ref()).map(|note| text.measure(note, 0.025).height().max(14.0));
    let bottom_chrome = 8.0 + footnote_h.map_or(0.0, |h| h + 10.0);

    // 3. Reserve sidebar horizontal width when configured.
    let sidebar = spec.sidebar.as_ref().map(|sb| {
        let w = (width * sb.width_frac).max(180.0).min(0.56 * width);
        (width - 14.0 - w, w)
    });
    let right = sidebar.map_or(width, |(x, _)| (x - 16.0).max(280.0));

    // 4. Auto-grow default height slightly ONLY if explicit height was omitted and tall categorical
    //    labels + brackets would squeeze the frame vertically.
    if spec.height.is_none() && kind != LayoutKind::Grid {
        let est_w = (right - 120.0).max(240.0);
        let below = measure_bottom_margin(&spec.panels[mains[n_main - 1]], est_w, text);
        let min_frames_h = match n_main {
            1 => 360.0,
            2 => 440.0,
            _ => 500.0,
        };
        let needed_h = top.height + 42.0 + min_frames_h + below.total + bottom_chrome;
        if needed_h > height {
            height = needed_h.ceil();
            text = lettering(height);
            top = TopChrome::measure(spec, text);
        }
    }

    // 5. Solve main panel geometries for Single, StackV, or Grid.
    let area = PlotArea {
        spec,
        mains: &mains,
        text,
        right,
        top: top.height,
        bottom: height - bottom_chrome,
        inner_h: height - top.height - bottom_chrome,
        height,
        width,
    };
    let solved = match kind {
        LayoutKind::Single => vec![area.single()],
        LayoutKind::StackV => area.stack(),
        LayoutKind::Grid => area.grid(rows, cols),
    };
    // The span of all main frames.
    let mut bounds = solved[0].frame;
    let mut panels: Vec<Option<PanelLayout>> = vec![None; spec.panels.len()];
    for panel in solved {
        let f = panel.frame;
        bounds.x0 = bounds.x0.min(f.x0);
        bounds.x1 = bounds.x1.max(f.x1);
        bounds.top = bounds.top.min(f.top);
        bounds.bottom = bounds.bottom.max(f.bottom);
        let idx = panel.panel_idx;
        panels[idx] = Some(panel);
    }

    // 6. Solve inset panels relative to their parent frames.
    for (idx, p) in spec.panels.iter().enumerate() {
        let Some(inset) = p.inset else { continue };
        let parent = panels.get(inset.parent).and_then(Option::as_ref);
        let parent = parent.map_or(bounds, |pl| pl.frame);
        panels[idx] = Some(area.inset(idx, inset.rect, parent));
    }

    let suptitle_pos = top.suptitle.map(|(y, text_w)| {
        // Center suptitle over the plot frame span (so sidebar plots stay visually centered above
        // the plot frame and headers), clamped gently within the canvas bounds so wide titles never clip.
        let half_w = 0.5 * text_w;
        let lo = (half_w + 12.0).min(0.5 * width);
        let hi = (width - half_w - 12.0).max(0.5 * width);
        ((0.5 * (bounds.x0 + bounds.x1)).clamp(lo, hi), y)
    });
    SolvedLayout {
        width,
        height,
        pt_per_px: PAPER_WIDTH / width.max(800.0),
        fig_pad: text.pad,
        suptitle_pos,
        fig_header_y: top.header_y,
        fig_header_span: (bounds.x0, bounds.x1),
        footnote_pos: footnote_h.map(|h| (bounds.x0, height - 8.0 - 0.15 * h)),
        sidebar_rect: sidebar.map(|(x, w)| PadRect {
            x,
            y: bounds.top,
            w,
            h: (height - bottom_chrome - bounds.top).max(120.0),
        }),
        panels: panels.into_iter().flatten().collect(),
    }
}

/// Available layout region for main (non-inset) panels inside figure chrome and sidebar.
struct PlotArea<'a> {
    spec: &'a FigureSpec,
    /// Indices of non-inset panels (guaranteed non-empty).
    mains: &'a [usize],
    text: Lettering,
    /// Total canvas `(width, height)`.
    width: f64,
    height: f64,
    right: f64,
    top: f64,
    bottom: f64,
    /// Available vertical height (`bottom - top`).
    inner_h: f64,
}

impl PlotArea<'_> {
    fn main(&self, pos: usize) -> &PanelSpec {
        &self.spec.panels[self.mains[pos]]
    }

    fn left_margin(&self, pos: usize, draw_x: bool, avail_w: f64) -> f64 {
        measure_left_margin(self.main(pos), self.text, avail_w, draw_x)
    }

    fn top_margin(&self, pos: usize, is_top_row: bool) -> f64 {
        let (idx, first_main) = (self.mains[pos], self.mains[0]);
        measure_top_margin(self.spec, idx, first_main, is_top_row, self.text)
    }

    /// Computes the right margin for a panel given its resolved `left` margin.
    fn right_margin(
        &self,
        pos: usize,
        draw_x: bool,
        left: f64,
        avail_w: f64,
        by_sidebar: bool,
    ) -> f64 {
        let has_sidebar = by_sidebar && self.spec.sidebar.is_some();
        measure_right_margin(
            self.main(pos),
            has_sidebar,
            draw_x,
            left,
            avail_w,
            self.text,
        )
    }

    fn bottom_margin(&self, pos: usize, draw_x: bool, frame_w: f64) -> BottomMargin {
        if draw_x {
            measure_bottom_margin(self.main(pos), frame_w, self.text)
        } else {
            BottomMargin::default()
        }
    }

    fn single(&self) -> PanelLayout {
        let draw_x = self.main(0).x_axis.show_labels.unwrap_or(true);
        let x0 = self.left_margin(0, draw_x, self.right);
        let right_m = self.right_margin(0, draw_x, x0, self.right, true);
        let x1 = (self.right - right_m).max(x0 + 120.0);
        let mut below = self.bottom_margin(0, draw_x, x1 - x0);
        if !draw_x {
            below.total = 16.0;
        }
        let top = self.top + self.top_margin(0, true);
        let bottom = (self.bottom - below.total).max(top + 100.0);
        let pad_rect = PadRect {
            x: 0.0,
            y: self.top,
            w: self.right,
            h: self.inner_h,
        };
        self.panel(
            self.mains[0],
            pad_rect,
            (x0, x1),
            (top, bottom),
            draw_x,
            below,
        )
    }

    /// Solves a vertical stack of panels with aligned left and right frame edges.
    fn stack(&self) -> Vec<PanelLayout> {
        let n = self.mains.len();
        let shared_x = self.spec.layout.shared_x;
        let gap = resolve_gap(
            self.spec.layout.gap,
            self.height,
            if shared_x { 10.0 } else { 18.0 },
        );
        let draw_x: Vec<bool> = (0..n)
            .map(|pos| {
                let own = self.main(pos).x_axis.show_labels;
                own.unwrap_or(!shared_x || pos + 1 == n)
            })
            .collect();

        let left = |pos| self.left_margin(pos, draw_x[pos], self.right);
        let x0 = (0..n).map(left).fold(64.0, f64::max);
        let right = |pos| self.right_margin(pos, draw_x[pos], x0, self.right, true);
        let x1 = (self.right - (0..n).map(right).fold(24.0, f64::max)).max(x0 + 120.0);

        let tops: Vec<f64> = (0..n)
            .map(|pos| {
                let p = self.main(pos);
                if pos == 0 {
                    return self.top_margin(0, true);
                }
                let title = p.title.as_ref();
                let title_h = title.map_or(0.0, |t| {
                    self.text.measure(t, 0.034).height().max(16.0) + 6.0
                });
                title_h + if p.x2_axis.is_some() { 26.0 } else { 0.0 }
            })
            .collect();
        let below: Vec<BottomMargin> = (0..n)
            .map(|pos| self.bottom_margin(pos, draw_x[pos], x1 - x0))
            .collect();
        let margins_h = tops.iter().sum::<f64>()
            + below.iter().map(|b| b.total).sum::<f64>()
            + gap * (n - 1) as f64;
        let frames_h = (self.inner_h - margins_h).max(80.0 * n as f64);
        let shares = height_shares(&self.spec.layout.heights, n, if n > 1 { 3.2 } else { 1.0 });

        let mut y = self.top;
        (0..n)
            .map(|pos| {
                let top = y + tops[pos];
                let bottom = top + frames_h * shares[pos];
                let end = bottom + below[pos].total;
                let pad_rect = PadRect {
                    x: 0.0,
                    y,
                    w: self.right,
                    h: (end - y).max(1.0),
                };
                y = end + gap;
                let (idx, y) = (self.mains[pos], (top, bottom));
                PanelLayout {
                    seam_above: pos > 0 && shared_x && gap + tops[pos] < 24.0,
                    ..self.panel(idx, pad_rect, (x0, x1), y, draw_x[pos], below[pos])
                }
            })
            .collect()
    }

    /// Solves an equal-width column grid with aligned row and column frame edges.
    fn grid(&self, rows: usize, cols: usize) -> Vec<PanelLayout> {
        let layout = &self.spec.layout;
        let col_gap = resolve_gap(layout.col_gap, self.width, 16.0);
        let row_gap = resolve_gap(layout.row_gap, self.height, 18.0);
        let cell_w = ((self.right - col_gap * (cols - 1) as f64) / cols as f64).max(160.0);
        let n = self.mains.len();
        let draw_x = |pos| self.main(pos).x_axis.show_labels.unwrap_or(true);

        let mut left = vec![64.0f64; cols];
        let mut right = vec![24.0f64; cols];
        let mut above = vec![26.0f64; rows];
        let mut below = vec![44.0f64; rows];
        if has_figure_header(self.spec) {
            above[0] = 0.0;
        }
        for pos in 0..n {
            let (row, col) = (pos / cols, pos % cols);
            left[col] = left[col].max(self.left_margin(pos, draw_x(pos), cell_w));
            above[row] = above[row].max(self.top_margin(pos, row == 0));
        }
        for pos in 0..n {
            let col = pos % cols;
            let margin = self.right_margin(pos, draw_x(pos), left[col], cell_w, col + 1 == cols);
            right[col] = right[col].max(margin);
        }
        for pos in 0..n {
            let (row, col) = (pos / cols, pos % cols);
            let frame_w = (cell_w - left[col] - right[col]).max(100.0);
            below[row] = below[row].max(self.bottom_margin(pos, draw_x(pos), frame_w).total);
        }
        let margins_h =
            above.iter().sum::<f64>() + below.iter().sum::<f64>() + row_gap * (rows - 1) as f64;
        let frames_h = (self.inner_h - margins_h).max(100.0 * rows as f64);
        let shares = height_shares(&layout.heights, rows, 1.0);

        let mut y = self.top;
        let mut solved = Vec::with_capacity(n);
        for row in 0..n.div_ceil(cols) {
            let frame_h = frames_h * shares[row];
            for pos in (0..n).skip(row * cols).take(cols) {
                let col = pos % cols;
                let cell_x = col as f64 * (cell_w + col_gap);
                let x0 = cell_x + left[col];
                let x1 = (cell_x + cell_w - right[col]).max(x0 + 80.0);
                let top = y + above[row];
                let pad_rect = PadRect {
                    x: cell_x,
                    y,
                    w: cell_w,
                    h: above[row] + frame_h + below[row],
                };
                let labels = self.bottom_margin(pos, draw_x(pos), x1 - x0);
                let (idx, y) = (self.mains[pos], (top, top + frame_h));
                solved.push(self.panel(idx, pad_rect, (x0, x1), y, draw_x(pos), labels));
            }
            y += above[row] + frame_h + below[row] + row_gap;
        }
        solved
    }

    /// Solves an inset panel `idx` placed at normalized `rect` inside `parent`.
    fn inset(&self, idx: usize, rect: [f64; 4], parent: Frame) -> PanelLayout {
        let p = &self.spec.panels[idx];
        let [fx, fy, fw, fh] = rect;
        let parent_w = (parent.x1 - parent.x0).max(1.0);
        let parent_h = (parent.bottom - parent.top).max(1.0);
        let pad_rect = PadRect {
            x: parent.x0 + fx * parent_w,
            y: parent.bottom - (fy + fh) * parent_h,
            w: (fw * parent_w).max(60.0),
            h: (fh * parent_h).max(50.0),
        };
        let draw_x = p.x_axis.show_labels.unwrap_or(true);
        let left = if p.y_axis.title.is_empty() {
            38.0
        } else {
            54.0
        };
        let right = if panel_has_colorbar(p) { 78.0 } else { 10.0 };
        let above = if p.title.is_some() { 24.0 } else { 10.0 };
        let below = match (draw_x, p.x_axis.title.is_empty()) {
            (false, _) => 10.0,
            (true, true) => 24.0,
            (true, false) => 42.0,
        };
        let x0 = pad_rect.x + left;
        let x1 = (pad_rect.x + pad_rect.w - right).max(x0 + 36.0);
        let top = pad_rect.y + above;
        let bottom = (pad_rect.y + pad_rect.h - below).max(top + 32.0);
        let text = Lettering::new(
            self.text.font,
            (self.text.pad.height * 0.68).clamp(320.0, 460.0),
        );
        let panel = self.panel(
            idx,
            pad_rect,
            (x0, x1),
            (top, bottom),
            draw_x,
            BottomMargin::default(),
        );
        PanelLayout {
            text_pad: text.pad,
            is_inset: true,
            bracket_font_size: 0.026,
            title_y: p.title.as_ref().map(|_| top - 8.0),
            colorbar_x: panel.colorbar_x.map(|_| (x1 + 8.0, x1 + 20.0)),
            ..panel
        }
    }

    /// Builds a [`PanelLayout`] for panel `idx` with frame bounds `x` and `y`.
    fn panel(
        &self,
        idx: usize,
        pad_rect: PadRect,
        x: (f64, f64),
        y: (f64, f64),
        draw_x: bool,
        below: BottomMargin,
    ) -> PanelLayout {
        let p = &self.spec.panels[idx];
        let first_main = self.mains[0];
        let Lettering { font, pad } = self.text;
        let has_colorbar = panel_has_colorbar(p);
        let stamp_h = if panel_needs_above_header(self.spec, idx, first_main) {
            30.0
        } else {
            0.0
        };
        let title_y = y.0 - 10.0 - x2_top_reserve(p, pad, font) - stamp_h;
        PanelLayout {
            panel_idx: idx,
            pad_rect,
            frame: Frame {
                x0: x.0,
                x1: x.1,
                top: y.0,
                bottom: y.1,
                xmin: 0.0,
                xmax: 1.0,
                ymin: 0.0,
                ymax: 1.0,
                logx: p.x_axis.log,
                logy: p.y_axis.log,
            },
            text_pad: pad,
            draw_x_labels: draw_x,
            is_inset: false,
            has_colorbar,
            cat_axis_margin: below.labels,
            brackets_height: below.brackets,
            bracket_font_size: BRACKET_FONT_SIZE,
            title_y: p.title.as_ref().map(|_| title_y),
            show_header: panel_shows_header(self.spec, idx, first_main),
            colorbar_x: has_colorbar.then_some((x.1 + 12.0, x.1 + 34.0)),
            seam_above: false,
        }
    }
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
            Lettering::new(spec.theme.font, lay.fig_pad.height),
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
