//! The 2D yield tables of CascadesCombine's `PlotYields.x` (60032a6), as ROOT 6.30 draws a `TH2D` with option
//! `COLZ`.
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

use crate::cutflow::{Kind, Mode, Table};
use crate::render::axis::{self, format_g, Side, VerticalAxis};
use crate::render::{palette, zaxis};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::{dotted, pix, thin, Ku, H, PT, W};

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
        Mode::Effective => format!("Effective yield = yield^{{2}}/err^{{2}} for process in category {scaled}"),
        Mode::SoB => format!("#frac{{N_{{events}}}}{{N_{{TOT BKG}}}} for process in category {scaled}"),
        Mode::SoverSqrtB => format!("#frac{{N_{{events}}}}{{#sqrt{{N_{{TOT BKG}}}}}} for process in category {scaled}"),
    }
}

/// A text size that starts at `size` and loses `step` for every bin beyond `free`, never going below `floor`
/// (worked in single precision, as ROOT stores text sizes).
fn shrunk(size: f32, step: f32, free: usize, floor: f32, bins: usize) -> f64 {
    let beyond = bins.saturating_sub(free) as f32;
    (size - step * beyond).max(floor) as f64
}

/// A table entry as printed: two significant digits below 1, three from 1 up.
fn printed(v: f64) -> String {
    format_g(v, if v < 1.0 { 2 } else { 3 })
}

/// A filled box as ROOT's PDF draws it.
fn cell(c: &mut Canvas, x0: f64, y0: f64, x1: f64, y1: f64, color: Color) {
    let s = Stroke::solid(color, BOX_LINE_PT / PT);
    c.rect(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs(), Some(color), Some(&s));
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
}

impl Look<'_> {
    /// The text metrics of the canvas.
    pub fn pad(&self) -> Pad {
        let m = self.canvas.0.min(self.canvas.1);
        Pad { height: m, ttf_height: m }
    }

    /// The frame (x0, x1, top, bottom) in pixels.
    pub fn frame(&self) -> (f64, f64, f64, f64) {
        let (w, h) = self.canvas;
        let (l, r, b, t) = self.margins;
        (l * w, (1.0 - r) * w, t * h, (1.0 - b) * h)
    }
}

pub(super) fn draw(ku: &Ku, t: &Table, lumi: i64) -> Result<Canvas, String> {
    let rows: Vec<String> = t.rows.iter().map(|r| ku.cutflow_label(&r.name)).collect();
    let title = z_title(t.mode, lumi);
    let nx = t.bins.len();
    let look = Look {
        canvas: (W, H),
        margins: (LEFT, RIGHT, BOTTOM, TOP),
        x_labels: &t.bins,
        y_labels: &rows,
        x_label_size: shrunk(0.039, 0.001, 5, 0.015, nx),
        y_label_size: 0.035f32 as f64,
        x_labels_down: false,
        text_size: shrunk(0.04, 0.0016, 10, 0.01, nx),
        z_title: &title,
        z_title_size: 0.03,
        z_title_offset: 1.03,
    };
    let mut c = paint(&look, t)?;
    Latex::new("#bf{CMS} Preliminary", pix(0.13 * W), pix((1.0 - 0.947) * H), 0.04, 42, 11).draw(&mut c, &look.pad());
    Ok(c)
}

/// A table drawn as a `TH2D` with option `COLZ` and its numbers written in the cells.
pub(super) fn paint(look: &Look, t: &Table) -> Result<Canvas, String> {
    let (nx, ny) = (t.bins.len(), t.rows.len());
    if nx == 0 || ny == 0 {
        return Err(format!("{}: nothing to draw", t.group));
    }
    let (w, h) = look.canvas;
    let pad = look.pad();
    let (x0, x1, top, bottom) = look.frame();
    let ux = |u: f64| x0 + (u - 0.5) / nx as f64 * (x1 - x0);
    let uy = |v: f64| bottom - (v - 0.5) / ny as f64 * (bottom - top);
    let black = thin(Color::BLACK);

    let mut c = Canvas::new(w, h, PT);
    c.set_page((w * PT).ceil(), (h * PT).ceil());
    cell(&mut c, x0, top, x1, bottom, Color::WHITE);
    c.rect(x0, top, x1 - x0, bottom - top, None, Some(&black));

    paint_cells(&mut c, t, (x0, x1, top, bottom));

    // ---- x axis: bin names, then a tick and a grid line at every bin edge
    c.line(x0, bottom, x1, bottom, &black);
    let xsize = look.x_label_size * 0.66666;
    let bin_px = (x1 - x0) / nx as f64;
    let angle = if look.x_labels_down {
        -20.0
    } else if nx > 50 {
        90.0
    } else if look.x_labels.iter().any(|b| Latex::new(b, 0.0, 0.0, xsize, 42, 12).size(&pad).width >= bin_px) {
        -20.0
    } else {
        0.0
    };
    let align = match angle as i32 {
        0 => 23,
        -20 => 12,
        _ => 32,
    };
    for (i, b) in look.x_labels.iter().enumerate() {
        let y = bottom + 3.0 * 0.005 * (bottom - top);
        Latex::new(b, pix(ux(i as f64 + 1.0)), pix(y), xsize, 42, align).angle(angle).draw(&mut c, &pad);
    }
    let xtick = 0.03 * (x1 - x0) / w * h;
    for t in axis::label_ticks(nx) {
        let x = x0 + t.at * (x1 - x0);
        c.line(x, bottom - xtick * 0.5f64.powi(t.rank as i32), x, bottom, &black);
        if t.rank == 0 {
            c.line(x, top, x, bottom, &dotted());
        }
    }

    // ---- y axis: process titles, then ticks and grid lines at the row edges
    c.line(x0, bottom, x0, top, &black);
    let ysize = look.y_label_size * 0.66666;
    for (i, label) in look.y_labels.iter().enumerate() {
        let x = x0 - 3.0 * 0.005 * (x1 - x0);
        Latex::new(label, pix(x), pix(uy(i as f64 + 1.0)), ysize, 42, 32).draw(&mut c, &pad);
    }
    let ytick = 0.03 * (bottom - top) / h * w;
    for t in axis::label_ticks(ny) {
        let y = bottom - t.at * (bottom - top);
        c.line(x0 + ytick * 0.5f64.powi(t.rank as i32), y, x0, y, &black);
        if t.rank == 0 {
            c.line(x1, y, x0, y, &dotted());
        }
    }

    // ---- the colour bar and its axis
    let (px0, px1) = (x1 + 0.1 * 0.05 * w, x1 + 0.05 * w);
    paint_palette(&mut c, &pad, t, (w, h), (px0, px1), (top, bottom));
    let title_x = px1 + 1.6 * look.z_title_size * look.z_title_offset * w;
    Latex::new(look.z_title, pix(title_x), pix(0.5 * (top + bottom)), look.z_title_size, 42, 22).angle(90.0).draw(&mut c, &pad);

    // ---- the numbers: red, centred in their cells; ratio tables print anything under 1e-5 as 0. In the Z_bi table
    // the background totals are not significances: their cells are masked white (all but a rim 0.3% of a cell wide
    // at the sides and 0.6% of a cell tall at the top and bottom) and the numbers written in black.
    let size = look.text_size;
    let counts = matches!(t.mode, Mode::Yield | Mode::Raw);
    for (iy, row) in t.rows.iter().enumerate() {
        let masked = t.mode == Mode::Zbi && row.kind == Kind::Total;
        let (below, above) = (iy as f64 + 0.5, iy as f64 + 1.5);
        for (ix, &v) in row.values.iter().enumerate() {
            let (left, right) = (ix as f64 + 0.5, ix as f64 + 1.5);
            if masked {
                cell(&mut c, ux(left + 0.003), uy(above - 0.006), ux(right - 0.003), uy(below + 0.006), Color::WHITE);
            }
            let text = printed(if !counts && v < 1e-5 { 0.0 } else { v });
            let ink = if masked { Color::BLACK } else { Color::RED };
            let (x, y) = (pix(ux(ix as f64 + 1.0)), pix(uy(iy as f64 + 1.0)));
            Latex::new(&text, x, y, size, 42, 22).color(ink).draw(&mut c, &pad);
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
        let values = t.rows.iter().flat_map(|r| r.values.iter().copied());
        values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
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

/// The cells' colours: the table's colour scale (logarithmic for `t.mode.log()`) in 20 levels of the kBird palette,
/// each cell a box drawn with [`cell`]; `frame` is (x0, x1, top, bottom) in canvas pixels. Cells left white: empty
/// ones (unless a linear scale reaches below 0) and those below the scale; on a log scale negative cells take the
/// lowest colour.
fn paint_cells(c: &mut Canvas, t: &Table, (x0, x1, top, bottom): (f64, f64, f64, f64)) {
    let (lo, hi) = z_scale(t);
    let log = t.mode.log();
    if !(lo.is_finite() && hi.is_finite()) || (log && lo <= 0.0) {
        return;
    }
    let (dx, dy) = ((x1 - x0) / t.bins.len() as f64, (bottom - top) / t.rows.len() as f64);
    for (j, row) in t.rows.iter().enumerate() {
        for (i, &v) in row.values.iter().enumerate() {
            let level = if v == 0.0 && (lo >= 0.0 || log) {
                continue;
            } else if log && v < 0.0 {
                0
            } else if v < lo {
                continue;
            } else {
                zaxis::level_of(v, lo, hi, log, LEVELS)
            };
            let (left, base) = (x0 + i as f64 * dx, bottom - j as f64 * dy);
            cell(c, left, base - dy, left + dx, base, palette::level_color(level, LEVELS));
        }
    }
}

/// The colour bar right of the frame: boxes from `x` = (left, right) over the frame's height `y` = (top, bottom),
/// its axis (labels on the right, size 0.03) and, on a linear scale, the power of ten of its labels; `(w, h)` is the
/// canvas.
fn paint_palette(c: &mut Canvas, pad: &Pad, t: &Table, (w, h): (f64, f64), x: (f64, f64), (top, bottom): (f64, f64)) {
    let log = t.mode.log();
    let (lo, hi) = z_scale(t);
    let Some((lo, hi)) = zaxis::scale(lo, hi, log) else { return };
    let colours: Vec<Color> = (0..palette::NCOLORS).map(palette::bird).collect();
    zaxis::paint_boxes(c, x, (bottom, top), &colours, LEVELS);
    let divisions = if log { axis::log(lo, hi, 10, (bottom - top) / h) } else { axis::linear(lo, hi, 10) };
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
        font: 42,
        grid_to: None,
    }
    .draw(c, pad, &black, &black);
    if !log && divisions.exponent != 0 {
        let text = format!("#times10^{{{}}}", divisions.exponent);
        Latex::new(&text, pix(x.1 + 0.005 * w), pix(top - 0.003 * h), 0.03, 42, 11).draw(c, pad);
    }
}
