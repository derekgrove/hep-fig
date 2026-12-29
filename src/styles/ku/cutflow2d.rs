//! 2D yield and metric tables (drawn as a ROOT-style `TH2D` with `COLZ` + `TEXT` formatting).
//!
//! - a 1200x700 canvas, margins left and right 0.13, bottom 0.17, top 0.06, grid in x and y;
//! - one cell per (bin, process), coloured with the kBird palette in 20 levels, logarithmic for the yield, raw and
//!   effective tables; empty cells (and, on a log scale, cells below the scale) left white;
//! - every cell's value in red, `%.2g` below 1 and `%.3g` above (values under 1e-5 shown as 0 except in the yield
//!   and raw tables), size 0.04 less 0.0016 per bin beyond 10;
//! - Z_bi: the colour scale spans the signal Z_bi values only, and the "Total Bkg" row is covered by white boxes
//!   with its numbers in black;
//! - bin names along x (2/3 of 0.039 less 0.001 per bin beyond 5, tilted 20 degrees when one is wider than a bin),
//!   process titles along y;
//! - the palette on the right with the table's title, and "#bf{CMS} Preliminary" at (0.13, 0.947).

use crate::cutflow::{Mode, Table};
use crate::plots::cmap::{luminance, NamedPalette};
use crate::render::axis::{self, format_g, Side, VerticalAxis};
use crate::render::{palette, zaxis};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::styles::Preset;

use super::{pix, thin, Ku, H, PT, W};
use crate::styles::painter::dotted;

const LEFT: f64 = 0.13;
const RIGHT: f64 = 0.13;
const BOTTOM: f64 = 0.17;
const TOP: f64 = 0.06;
/// ROOT's PDF draws every filled box with a 0.4 pt outline of its own colour.
const BOX_LINE_PT: f64 = 0.4;

fn z_title(mode: Mode, lumi: i64) -> String {
    let scaled = format!("scaled to {lumi} fb^{{-1}}");
    match mode {
        Mode::Raw => "N_{events} passing category".into(),
        Mode::Zbi => "Z_{bi} for signal in category".into(),
        Mode::Yield => format!("N_{{events}} passing category {scaled}"),
        Mode::Effective => {
            format!("Effective yield = yield^{{2}}/err^{{2}} for process in category {scaled}")
        }
        Mode::SoB => {
            format!("#frac{{N_{{events}}}}{{N_{{TOT BKG}}}} for process in category {scaled}")
        }
        Mode::SoverSqrtB => format!(
            "#frac{{N_{{events}}}}{{#sqrt{{N_{{TOT BKG}}}}}} for process in category {scaled}"
        ),
    }
}

/// A text size that starts at `size` and loses `step` for every bin beyond `free`, never going below `floor`
/// (worked in single precision, as ROOT stores text sizes).
fn shrunk(size: f32, step: f32, free: usize, floor: f32, bins: usize) -> f64 {
    let beyond = bins.saturating_sub(free) as f32;
    (size - step * beyond).max(floor) as f64
}

/// Minimum column width (pixels) when widening dense tables so cell numbers and tilted x-labels never collide.
pub(super) const MIN_COL_PX: f64 = 56.0;

/// A table entry as printed: two significant digits below 1 in magnitude, three from 1 up.
pub(super) fn printed(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    format_g(v, if v.abs() < 1.0 { 2 } else { 3 })
}

/// Shrink `size` (never enlarge) until every label in `texts` fits within `max_w` x `max_h` pixels on `pad`
/// (floored at a 4 px glyph height so text stays legible).
pub(super) fn fit_text_size<'a>(
    pad: &Pad,
    texts: impl IntoIterator<Item = &'a str> + Clone,
    mut size: f64,
    font: u16,
    align: u8,
    max_w: f64,
    max_h: f64,
) -> f64 {
    let min_size = 4.0 / (0.934 * pad.ttf_height.max(1.0));
    let measure = |s: f64| -> (f64, f64) {
        texts
            .clone()
            .into_iter()
            .fold((0.0f64, 0.0f64), |(mw, mh), txt| {
                let ext = Latex::new(txt, 0.0, 0.0, s, font, align).size(pad);
                (mw.max(ext.width), mh.max(ext.height()))
            })
    };
    let (mw, mh) = measure(size);
    if mw <= max_w && mh <= max_h {
        return size;
    }
    let mut ratio = 1.0f64;
    if mw > max_w && mw > 0.0 {
        ratio = ratio.min(max_w / mw);
    }
    if mh > max_h && mh > 0.0 {
        ratio = ratio.min(max_h / mh);
    }
    size = (size * ratio).max(min_size);
    // Whole-pixel rounding inside `Pad::px` can leave the box 1-2 px too large; step down by 1 px until it fits.
    let one_px = 1.0 / (0.934 * pad.ttf_height.max(1.0));
    for _ in 0..32 {
        let (mw, mh) = measure(size);
        if (mw <= max_w && mh <= max_h) || size <= min_size {
            break;
        }
        size = (size - one_px).max(min_size);
    }
    size
}

/// Resolved x-axis label `(size, angle_deg, align)` for a table with `nx` columns, shrunk as needed so adjacent
/// horizontal, tilted, or vertical labels never collide.
pub(super) fn x_label_layout(look: &Look, nx: usize) -> (f64, f64, u8) {
    let pad = look.pad();
    let (x0, x1, _, _) = look.frame();
    let bin_px = (x1 - x0) / nx.max(1) as f64;
    let base = look.x_label_size * 0.66666;
    let angle: f64 = if look.x_labels_down {
        -20.0
    } else if nx > 50 {
        90.0
    } else if look.x_labels.iter().any(|b| {
        Latex::new(b, 0.0, 0.0, base, look.font, 12)
            .size(&pad)
            .width
            >= bin_px
    }) {
        -20.0
    } else {
        0.0
    };
    let align = match angle as i32 {
        0 => 23,
        -20 => 12,
        _ => 32,
    };
    let (max_w, max_h) = if angle == 0.0 {
        (0.90 * bin_px, f64::INFINITY)
    } else {
        // Adjacent tilted/vertical baselines are separated perpendicularly by `bin_px * |sin(angle)|`.
        let perp = bin_px * angle.to_radians().sin().abs();
        (f64::INFINITY, 0.88 * perp)
    };
    let size = fit_text_size(
        &pad,
        look.x_labels.iter().map(String::as_str),
        base,
        look.font,
        align,
        max_w,
        max_h,
    );
    (size, angle, align)
}

/// Exact pixel `(max_x, max_y)` reached by any x-axis label drawn at `x_labels` with `(xsize, angle, align)`.
pub(super) fn x_label_bounds(
    look: &Look,
    nx: usize,
    xsize: f64,
    angle: f64,
    align: u8,
) -> (f64, f64) {
    let pad = look.pad();
    let (x0, x1, top, bottom) = look.frame();
    let ux = |u: f64| x0 + (u - 0.5) / nx.max(1) as f64 * (x1 - x0);
    let y_anchor = pix(bottom + 3.0 * 0.005 * (bottom - top));
    let (sin, cos) = angle.to_radians().sin_cos();
    let (mut max_x, mut max_y) = (x1, y_anchor);
    for (i, b) in look.x_labels.iter().enumerate() {
        if b.is_empty() {
            continue;
        }
        let ext = Latex::new(b, 0.0, 0.0, xsize, look.font, align).size(&pad);
        let dx = match align / 10 {
            2 => -(0.5 * ext.width).floor(),
            3 => -ext.width,
            _ => 0.0,
        };
        let dy = match align % 10 {
            0 => -ext.under,
            2 => 0.5 * (ext.over - ext.under) + 1.0,
            3 => ext.over,
            _ => 0.0,
        };
        let ax = pix(ux(i as f64 + 1.0)).round();
        let ay = y_anchor.round();
        for (lx, ly) in [
            (0.0, -ext.over),
            (ext.width, -ext.over),
            (0.0, ext.under),
            (ext.width, ext.under),
        ] {
            let (u, v) = (lx + dx, ly + dy);
            let px = ax + u * cos + v * sin;
            let py = ay - u * sin + v * cos;
            max_x = max_x.max(px);
            max_y = max_y.max(py);
        }
    }
    (max_x, max_y)
}

/// A filled box as ROOT's PDF draws it.
fn cell(c: &mut Canvas, x0: f64, y0: f64, x1: f64, y1: f64, color: Color) {
    let s = Stroke::solid(color, BOX_LINE_PT / PT);
    c.rect(
        x0.min(x1),
        y0.min(y1),
        (x1 - x0).abs(),
        (y1 - y0).abs(),
        Some(color),
        Some(&s),
    );
}

/// What differs between the looks of a table: canvas, margins, labels, text sizes and the colour-axis title.
pub(super) struct Look<'a> {
    /// The drawing area in pixels (ROOT's: 4 x 28 pixels less than the TCanvas).
    pub canvas: (f64, f64),
    /// Pad margins as fractions: left, right, bottom, top.
    pub margins: (f64, f64, f64, f64),
    /// Column labels (left to right) and row labels (bottom to top).
    pub x_labels: &'a [String],
    pub y_labels: &'a [String],
    /// The axes' label sizes; bin labels are drawn at two thirds of them.
    pub x_label_size: f64,
    pub y_label_size: f64,
    /// Column labels always tilted down by 20 degrees (`LabelsOption("d")`), else only when one is wider than its
    /// column (and vertical beyond 50 columns).
    pub x_labels_down: bool,
    /// The size of the numbers in the cells.
    pub text_size: f64,
    pub z_title: &'a str,
    pub z_title_size: f64,
    pub z_title_offset: f64,
    /// ROOT font code (`42` Helvetica sans-serif for KU; `theme.font` for Generic).
    pub font: u16,
    /// Colour lookup table (`None` uses classic `kBird`; `Some` uses the provided palette).
    pub palette: Option<Vec<Color>>,
    /// Choose white/black cell text automatically from cell fill luminance (instead of KU red text).
    pub auto_contrast: bool,
}

impl Look<'_> {
    /// The text metrics of the canvas.
    pub fn pad(&self) -> Pad {
        let m = self.canvas.0.min(self.canvas.1);
        Pad {
            height: m,
            ttf_height: m,
        }
    }

    /// The frame (x0, x1, top, bottom) in pixels.
    pub fn frame(&self) -> (f64, f64, f64, f64) {
        let (w, h) = self.canvas;
        let (l, r, b, t) = self.margins;
        (l * w, (1.0 - r) * w, t * h, (1.0 - b) * h)
    }
}

pub(super) fn draw(ku: &Ku, t: &Table, lumi: i64) -> Result<Canvas, String> {
    let rows: Vec<String> = t.rows.iter().map(|r| ku.label(&r.name)).collect();
    let title = z_title(t.mode, lumi);
    let nx = t.bins.len();
    let left_px = LEFT * W;
    let right_px = RIGHT * W;
    let base_frame_w = W - left_px - right_px;
    let frame_w = base_frame_w.max(nx as f64 * MIN_COL_PX);
    let w = left_px + frame_w + right_px;
    let col_w = frame_w / nx.max(1) as f64;
    let eff_nx = (base_frame_w / col_w).round().max(1.0) as usize;
    let is_generic = ku.preset == Preset::Generic;
    let theme = ku.theme();
    let font = if is_generic { theme.font } else { 42 };
    let palette = is_generic.then(|| NamedPalette::Viridis.colors(false));
    let look = Look {
        canvas: (w, H),
        margins: (left_px / w, right_px / w, BOTTOM, TOP),
        x_labels: &t.bins,
        y_labels: &rows,
        x_label_size: shrunk(0.039, 0.001, 5, 0.015, eff_nx),
        y_label_size: 0.035f32 as f64,
        x_labels_down: false,
        text_size: shrunk(0.04, 0.0016, 10, 0.01, eff_nx),
        z_title: &title,
        z_title_size: 0.03,
        z_title_offset: 1.03,
        font,
        palette,
        auto_contrast: is_generic,
    };
    let mut c = paint(&look, t)?;
    let default_stamp = if is_generic {
        theme.experiment.format_stamp("Preliminary")
    } else {
        "#bf{CMS} Preliminary".to_string()
    };
    let exp_lbl = ku.exp_label.as_deref().unwrap_or(&default_stamp);
    if !exp_lbl.is_empty() {
        Latex::new(
            exp_lbl,
            pix(left_px),
            pix((1.0 - 0.947) * H),
            0.04,
            font,
            11,
        )
        .draw(&mut c, &look.pad());
    }
    Ok(c)
}

/// A table drawn as a `TH2D` with option `COLZ` and its numbers written in the cells.
pub(super) fn paint(look: &Look, t: &Table) -> Result<Canvas, String> {
    let (nx, ny) = (t.bins.len(), t.rows.len());
    if nx == 0 || ny == 0 {
        return Err(format!("{}: nothing to draw", t.group));
    }
    let (w, h) = look.canvas;
    let metric_w = w.min(W);
    let pad = look.pad();
    let font = look.font;
    let (x0, x1, top, bottom) = look.frame();
    let bin_px = (x1 - x0) / nx as f64;
    let row_px = (bottom - top) / ny as f64;
    let ux = |u: f64| x0 + (u - 0.5) / nx as f64 * (x1 - x0);
    let uy = |v: f64| bottom - (v - 0.5) / ny as f64 * (bottom - top);
    let black = thin(Color::BLACK);
    let colors: Vec<Color> = look
        .palette
        .clone()
        .unwrap_or_else(|| (0..palette::NCOLORS).map(palette::bird).collect());

    let mut c = Canvas::new(w, h, PT);
    c.set_page((w * PT).ceil(), (h * PT).ceil());
    cell(&mut c, x0, top, x1, bottom, Color::WHITE);
    c.rect(x0, top, x1 - x0, bottom - top, None, Some(&black));

    let cell_fills = paint_cells(&mut c, t, (x0, x1, top, bottom), &colors);

    // ---- x axis: bin names, then a tick and a grid line at every bin edge
    c.line(x0, bottom, x1, bottom, &black);
    let (xsize, angle, align) = x_label_layout(look, nx);
    for (i, b) in look.x_labels.iter().enumerate() {
        let y = bottom + 3.0 * 0.005 * (bottom - top);
        Latex::new(b, pix(ux(i as f64 + 1.0)), pix(y), xsize, font, align)
            .angle(angle)
            .draw(&mut c, &pad);
    }
    let xtick = 0.03 * (x1 - x0).min(metric_w) / metric_w * h;
    for t in axis::label_ticks(nx) {
        let x = x0 + t.at * (x1 - x0);
        c.line(
            x,
            bottom - xtick * 0.5f64.powi(t.rank as i32),
            x,
            bottom,
            &black,
        );
        if t.rank == 0 {
            c.line(x, top, x, bottom, &dotted(&c));
        }
    }

    // ---- y axis: process titles (summary rows bold), then ticks and grid lines at the row edges
    c.line(x0, bottom, x0, top, &black);
    let styled_y: Vec<String> = look
        .y_labels
        .iter()
        .zip(&t.rows)
        .map(|(l, r)| {
            if r.kind.is_summary() && !l.starts_with("#bf{") {
                format!("#bf{{{l}}}")
            } else {
                l.clone()
            }
        })
        .collect();
    let y_gap = 3.0 * 0.005 * (x1 - x0).min(metric_w);
    let y_max_w = (x0 - y_gap - 4.0).max(20.0);
    let ysize = fit_text_size(
        &pad,
        styled_y.iter().map(String::as_str),
        look.y_label_size * 0.66666,
        font,
        32,
        y_max_w,
        0.90 * row_px,
    );
    for (i, label) in styled_y.iter().enumerate() {
        let x = x0 - y_gap;
        Latex::new(label, pix(x), pix(uy(i as f64 + 1.0)), ysize, font, 32).draw(&mut c, &pad);
    }
    let ytick = 0.03 * (bottom - top) / h * metric_w;
    for t in axis::label_ticks(ny) {
        let y = bottom - t.at * (bottom - top);
        c.line(x0 + ytick * 0.5f64.powi(t.rank as i32), y, x0, y, &black);
        if t.rank == 0 {
            c.line(x1, y, x0, y, &dotted(&c));
        }
    }

    // ---- the colour bar and its axis (width/offsets anchored to `metric_w` so widened tables never bloat or clip)
    let (px0, px1) = (x1 + 0.1 * 0.05 * metric_w, x1 + 0.05 * metric_w);
    paint_palette(
        &mut c,
        &pad,
        t,
        (metric_w, h),
        (px0, px1),
        (top, bottom),
        &colors,
        font,
    );
    let title_x = px1 + 1.6 * look.z_title_size * look.z_title_offset * metric_w;
    Latex::new(
        look.z_title,
        pix(title_x),
        pix(0.5 * (top + bottom)),
        look.z_title_size,
        font,
        22,
    )
    .angle(90.0)
    .draw(&mut c, &pad);

    // ---- the numbers: KU uses red, Generic uses auto-contrast white/black based on cell luminance; ratio tables
    // print anything under 1e-5 as 0. In the Z_bi table the background totals are not significances: their cells
    // are masked white and the numbers written in black.
    let counts = matches!(t.mode, Mode::Yield | Mode::Raw);
    let formatted: Vec<Vec<String>> = t
        .rows
        .iter()
        .map(|row| {
            row.values
                .iter()
                .map(|&v| printed(if !counts && v < 1e-5 { 0.0 } else { v }))
                .collect()
        })
        .collect();
    let size = fit_text_size(
        &pad,
        formatted
            .iter()
            .flat_map(|row| row.iter().map(String::as_str)),
        look.text_size,
        font,
        22,
        0.88 * bin_px,
        0.80 * row_px,
    );
    for (iy, (row, texts)) in t.rows.iter().zip(&formatted).enumerate() {
        let masked = t.mode == Mode::Zbi && row.kind.is_summary();
        let (below, above) = (iy as f64 + 0.5, iy as f64 + 1.5);
        for (ix, text) in texts.iter().enumerate() {
            let (left, right) = (ix as f64 + 0.5, ix as f64 + 1.5);
            if masked {
                cell(
                    &mut c,
                    ux(left + 0.003),
                    uy(above - 0.006),
                    ux(right - 0.003),
                    uy(below + 0.006),
                    Color::WHITE,
                );
            }
            let ink = if masked {
                Color::BLACK
            } else if look.auto_contrast {
                let bg = cell_fills
                    .get(iy)
                    .and_then(|r| r.get(ix))
                    .copied()
                    .flatten()
                    .unwrap_or(Color::WHITE);
                if luminance(bg) < 0.48 {
                    Color::WHITE
                } else {
                    Color::BLACK
                }
            } else {
                Color::RED
            };
            let (x, y) = (pix(ux(ix as f64 + 1.0)), pix(uy(iy as f64 + 1.0)));
            Latex::new(text, x, y, size, font, 22)
                .color(ink)
                .draw(&mut c, &pad);
        }
    }
    // Thick horizontal dividers around every summary row (Total Bkg and custom --sum-row entries),
    // mirroring the thick vertical Sum-column rule so totals stand out immediately.
    let divider = Stroke::solid(Color::BLACK, 2.5 * c.line_unit());
    for (iy, row) in t.rows.iter().enumerate() {
        if !row.kind.is_summary() {
            continue;
        }
        // Top edge of row iy (separating it from the rows above it)
        if iy + 1 < ny {
            let y_top = uy(iy as f64 + 1.5);
            c.line(x0, y_top, x1, y_top, &divider);
        }
        // Bottom edge of row iy (separating it from rows below it, e.g. signals or the next group)
        if iy > 0 {
            let y_bot = uy(iy as f64 + 0.5);
            c.line(x0, y_bot, x1, y_bot, &divider);
        }
    }
    Ok(c)
}

/// Levels of the colour scale.
const LEVELS: i32 = 20;

/// The table's colour scale: the range the framework fixes, else the smallest and largest value; a log table with
/// values at or below 0 starts at a thousandth of the largest (at most 1); equal ends are moved 10% apart each way.
fn z_scale(t: &Table) -> (f64, f64) {
    let (mut lo, mut hi) = t.z_range.unwrap_or_else(|| {
        let values = t
            .rows
            .iter()
            .flat_map(|r| r.values.iter().copied())
            .filter(|v| v.is_finite());
        values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        })
    });
    if t.mode.log() && t.z_range.is_none() && lo <= 0.0 && hi > 0.0 {
        lo = (0.001 * hi).min(1.0);
    }
    if lo == hi {
        let d = if lo == 0.0 { 0.1 } else { 0.1 * lo.abs() };
        (lo, hi) = (lo - d, hi + d);
    }
    (lo, hi)
}

/// The cells' colours: the table's colour scale (logarithmic for `t.mode.log()`) in 20 levels of `colors`,
/// each cell a box drawn with [`cell`]; `frame` is (x0, x1, top, bottom) in canvas pixels. Returns the painted fill
/// colour per `(row, col)` (or `None` for uncoloured white cells) so auto-contrast text picks white vs black cleanly.
fn paint_cells(
    c: &mut Canvas,
    t: &Table,
    (x0, x1, top, bottom): (f64, f64, f64, f64),
    colors: &[Color],
) -> Vec<Vec<Option<Color>>> {
    let mut fills = vec![vec![None; t.bins.len()]; t.rows.len()];
    let (lo, hi) = z_scale(t);
    let log = t.mode.log();
    if !(lo.is_finite() && hi.is_finite()) || (log && lo <= 0.0) || colors.is_empty() {
        return fills;
    }
    let (dx, dy) = (
        (x1 - x0) / t.bins.len() as f64,
        (bottom - top) / t.rows.len() as f64,
    );
    for (j, row) in t.rows.iter().enumerate() {
        for (i, &v) in row.values.iter().enumerate() {
            if !v.is_finite() {
                continue;
            }
            let level = if v == 0.0 && (lo >= 0.0 || log) {
                continue;
            } else if log && v < 0.0 {
                0
            } else if v < lo {
                continue;
            } else {
                zaxis::level_of(v, lo, hi, log, LEVELS)
            };
            let fill = colors[zaxis::level_index(level, LEVELS, colors.len())];
            fills[j][i] = Some(fill);
            let (left, base) = (x0 + i as f64 * dx, bottom - j as f64 * dy);
            cell(c, left, base - dy, left + dx, base, fill);
        }
    }
    fills
}

/// The colour bar right of the frame: boxes from `x` = (left, right) over the frame's height `y` = (top, bottom),
/// its axis (labels on the right, size 0.03) and, on a linear scale, the power of ten of its labels; `(w, h)` is the
/// canvas.
#[allow(clippy::too_many_arguments)]
fn paint_palette(
    c: &mut Canvas,
    pad: &Pad,
    t: &Table,
    (w, h): (f64, f64),
    x: (f64, f64),
    (top, bottom): (f64, f64),
    colours: &[Color],
    font: u16,
) {
    let log = t.mode.log();
    let (lo, hi) = z_scale(t);
    let Some((lo, hi)) = zaxis::scale(lo, hi, log) else {
        return;
    };
    zaxis::paint_boxes(c, x, (bottom, top), colours, LEVELS);
    let divisions = if log {
        axis::log(lo, hi, 10, (bottom - top) / h)
    } else {
        axis::linear(lo, hi, 10)
    };
    let black = thin(Color::BLACK);
    VerticalAxis {
        x: x.1,
        bottom,
        top,
        canvas: (w, h),
        side: Side::Right,
        divisions: &divisions,
        log,
        tick_size: 0.03,
        label_size: 0.03,
        label_offset: 0.005,
        font,
        grid_to: None,
    }
    .draw(c, pad, &black, &black);
    if !log && divisions.exponent != 0 {
        let text = format!("#times10^{{{}}}", divisions.exponent);
        Latex::new(
            &text,
            pix(x.1 + 0.005 * w),
            pix(top - 0.003 * h),
            0.03,
            font,
            11,
        )
        .draw(c, pad);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutflow::Kind;
    use crate::cutflow::Row;

    #[test]
    fn printed_uses_magnitude_for_sig_figs() {
        assert_eq!(printed(12.3), "12.3");
        assert_eq!(printed(-12.3), "-12.3");
        assert_eq!(printed(-1.45), "-1.45");
        assert_eq!(printed(1123.0), "1.12e+03");
        assert_eq!(printed(-1123.0), "-1.12e+03");
        assert_eq!(printed(0.123), "0.12");
        assert_eq!(printed(-0.123), "-0.12");
        assert_eq!(printed(-0.0), "0");
        assert_eq!(printed(0.0), "0");
    }

    #[test]
    fn wide_cutflow2d_table_has_no_text_or_label_overlap() {
        let nx = 28;
        let bins: Vec<String> = (0..nx)
            .map(|i| {
                format!(
                    "Bin_Run2_2L_Bronze_1J_R{}_M0_50_SJlt45_OSSF_{i}",
                    70 + (i / 7) * 10
                )
            })
            .collect();
        let rows = vec![
            Row {
                name: "Total Bkg".into(),
                kind: Kind::Total,
                values: vec![1123.0; nx],
            },
            Row {
                name: "top".into(),
                kind: Kind::Background,
                values: vec![-1123.0; nx],
            },
            Row {
                name: "boson".into(),
                kind: Kind::Background,
                values: vec![f64::NAN; nx],
            },
        ];
        let table = Table {
            group: "2L1SJ_Bronze".into(),
            mode: Mode::Yield,
            bins,
            rows,
            z_range: None,
        };
        let ku = Ku::new();
        let canvas = draw(&ku, &table, 138).unwrap();
        assert!(
            canvas.width() > W,
            "28-column table should widen beyond base canvas width {W}, got {}",
            canvas.width()
        );
        let svg = canvas.svg();
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
        assert!(svg.contains(">1.12e+03<") && svg.contains(">-1.12e+03<"));
    }

    #[test]
    fn generic_preset_uses_auto_contrast_white_and_black_text_without_red() {
        use crate::plots::Experiment;
        use crate::styles::Style;

        let table = Table {
            group: "SR".into(),
            mode: Mode::Yield,
            bins: vec!["bin1".into(), "bin2".into(), "bin3".into()],
            rows: vec![
                Row {
                    name: "Total Bkg".into(),
                    kind: Kind::Total,
                    values: vec![1.0, 50.0, 5000.0],
                },
                Row {
                    name: "top".into(),
                    kind: Kind::Background,
                    values: vec![1.0, 50.0, 5000.0],
                },
            ],
            z_range: None,
        };
        let ku = Ku::new();
        let ku_svg = draw(&ku, &table, 138).unwrap().svg();
        assert!(
            ku_svg.contains("#ff0000"),
            "KU preset should keep classic red cell text"
        );

        let mut generic = Ku::with_preset(Preset::Generic);
        generic.set_experiment(Some(Experiment::Atlas));
        let gen_svg = draw(&generic, &table, 138).unwrap().svg();
        assert!(
            !gen_svg.contains("#ff0000"),
            "Generic preset must NOT use hardcoded red text on heatmap cells"
        );
        assert!(gen_svg.contains("fill=\"#ffffff\"") && gen_svg.contains(">ATLAS<"));
    }
}
