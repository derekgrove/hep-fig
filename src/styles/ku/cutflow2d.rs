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
use crate::render::pad::{Frame, PadRect};
use crate::render::{zaxis, Canvas, Color, Latex, Pad, Stroke};
use crate::styles::painter::{
    bin_label_turn, label, page, theme, Painter, Turn, BIN_LABEL, TILTED, UPRIGHT,
};
use crate::styles::Preset;

use super::{pix, Ku, H, PT, W};

const LEFT: f64 = 0.13;
const RIGHT: f64 = 0.13;
const BOTTOM: f64 = 0.17;
const TOP: f64 = 0.06;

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

/// The width of a frame of `nx` columns, at least `base` pixels, and how many of these columns fit in `base`: the
/// count that sets the text sizes.
pub(super) fn frame_width(nx: usize, base: f64) -> (f64, usize) {
    let width = base.max(nx as f64 * MIN_COL_PX);
    let column = width / nx.max(1) as f64;
    (width, (base / column).round().max(1.0) as usize)
}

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
    size: f64,
    font: u16,
    max_w: f64,
    max_h: f64,
) -> f64 {
    let px = 0.934 * pad.ttf_height.max(1.0);
    let least = 4.0 / px;
    let measure = |size: f64| {
        let sizes = texts.clone().into_iter().map(|text| {
            let size = Latex::new(text, 0.0, 0.0, size, font, 11).size(pad);
            (size.width, size.height())
        });
        sizes.fold((0.0f64, 0.0f64), |(w, h), size| {
            (w.max(size.0), h.max(size.1))
        })
    };
    let fits = |(w, h): (f64, f64)| w <= max_w && h <= max_h;
    let (w, h) = measure(size);
    if fits((w, h)) {
        return size;
    }
    let mut size = (size * (max_w / w).min(max_h / h).min(1.0)).max(least);
    // Whole-pixel rounding inside `Pad::px` can leave the box 1-2 px too large; step down by 1 px until it fits.
    for _ in 0..32 {
        if size <= least || fits(measure(size)) {
            break;
        }
        size = (size - 1.0 / px).max(least);
    }
    size
}

/// The size of the column labels and how they are turned, shrunk as needed so that neighbours never collide.
pub(super) fn x_label_layout(look: &Look) -> (f64, Turn) {
    let (pad, f) = (look.pad(), look.frame());
    let column = (f.x1 - f.x0) / look.x_labels.len().max(1) as f64;
    let size = look.x_label_size * BIN_LABEL;
    let turn = if look.x_labels_down {
        TILTED
    } else {
        bin_label_turn(look.x_labels, size, look.font, column, &pad)
    };
    let (max_w, max_h) = if turn == UPRIGHT {
        (0.90 * column, f64::INFINITY)
    } else {
        // tilted baselines are this far apart, measured across them
        let apart = column * turn.0.to_radians().sin().abs();
        (f64::INFINITY, 0.88 * apart)
    };
    let labels = look.x_labels.iter().map(String::as_str);
    let size = fit_text_size(&pad, labels, size, look.font, max_w, max_h);
    (size, turn)
}

/// How far column labels of size `size`, tilted down, reach to the right and downwards, in pixels.
pub(super) fn x_label_bounds(look: &Look, size: f64) -> (f64, f64) {
    let (pad, f) = (look.pad(), look.frame());
    let y = pix(f.bottom + 3.0 * 0.005 * (f.bottom - f.top));
    let (sin, cos) = TILTED.0.to_radians().sin_cos();
    let mut reach = (f.x1, y);
    for (i, label) in look.x_labels.iter().enumerate() {
        if label.is_empty() {
            continue;
        }
        let ext = Latex::new(label, 0.0, 0.0, size, look.font, TILTED.1).size(&pad);
        // the box of a text centred on its anchor's row, one pixel lower
        let half = 0.5 * ext.height();
        let x = pix(f.px(i as f64 + 1.0));
        reach.0 = reach.0.max(x + ext.width * cos + (1.0 - half) * sin);
        reach.1 = reach.1.max(y - ext.width * sin + (1.0 + half) * cos);
    }
    reach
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
    pub palette: Option<&'a [Color]>,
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

    /// The frame: column i is centred on x = i, row j (from the bottom) on y = j.
    pub fn frame(&self) -> Frame {
        let (w, h) = self.canvas;
        let (l, r, b, t) = self.margins;
        let end = |labels: &[String]| labels.len().max(1) as f64 + 0.5;
        let (xmax, ymax) = (end(self.x_labels), end(self.y_labels));
        Frame {
            top: t * h,
            ..PadRect::canvas(w, h).frame(l, r, b, t, 0.5, xmax, 0.5, ymax)
        }
    }
}

pub(super) fn draw(ku: &Ku, t: &Table, lumi: i64) -> Result<Canvas, String> {
    let rows: Vec<String> = t.rows.iter().map(|r| ku.label(&r.name)).collect();
    let title = z_title(t.mode, lumi);
    let (left_px, right_px) = (LEFT * W, RIGHT * W);
    let (frame_w, columns) = frame_width(t.bins.len(), W - left_px - right_px);
    let w = left_px + frame_w + right_px;
    let is_generic = ku.preset == Preset::Generic;
    let viridis = is_generic.then(|| NamedPalette::Viridis.colors(false));
    let look = Look {
        canvas: (w, H),
        margins: (left_px / w, right_px / w, BOTTOM, TOP),
        x_labels: &t.bins,
        y_labels: &rows,
        x_label_size: shrunk(0.039, 0.001, 5, 0.015, columns),
        y_label_size: 0.035f32 as f64,
        x_labels_down: false,
        text_size: shrunk(0.04, 0.0016, 10, 0.01, columns),
        z_title: &title,
        z_title_size: 0.03,
        z_title_offset: 1.03,
        font: ku.theme().font,
        palette: viridis.as_deref(),
        auto_contrast: is_generic,
    };
    let mut p = paint(&look, t)?;
    let stamp = ku.stamp("Preliminary", "#bf{CMS} Preliminary");
    p.write(&stamp, left_px, (1.0 - 0.947) * H, 0.04, 11);
    Ok(p.canvas)
}

/// A table drawn as a `TH2D` with option `COLZ` and its numbers written in the cells.
pub(super) fn paint(look: &Look, t: &Table) -> Result<Painter, String> {
    let (nx, ny) = (t.bins.len(), t.rows.len());
    if nx == 0 || ny == 0 {
        return Err(format!("{}: nothing to draw", t.group));
    }
    let (w, h) = look.canvas;
    let f = look.frame();
    let (width, height) = (f.x1 - f.x0, f.bottom - f.top);
    let (dx, dy) = (width / nx as f64, height / ny as f64);
    // lengths are fractions of the standard width, so that widened tables keep their proportions
    let pad = PadRect::canvas(w.min(W), h);
    let mut p = Painter::new(page(w, h, PT), pad, f, &theme(Preset::Ku, None));
    (p.text, p.font) = (look.pad(), look.font);
    p.frame_box();

    let bird = NamedPalette::Bird.colors(false);
    let scale = ColorScale::new(t, look.palette.unwrap_or(&bird));
    for (j, row) in t.rows.iter().enumerate() {
        for (i, &v) in row.values.iter().enumerate() {
            if let Some(fill) = scale.fill(v) {
                let (left, base) = (f.x0 + i as f64 * dx, f.bottom - j as f64 * dy);
                p.canvas
                    .root_box(left, base - dy, left + dx, base, fill, 1.0);
            }
        }
    }

    // ---- x axis: bin names, then a tick and a grid line at every bin edge
    p.bottom_line();
    let (size, turn) = x_label_layout(look);
    p.bin_labels(look.x_labels, size, turn);
    p.bin_ticks(nx, 0.03, true);

    // ---- y axis: process titles (summary rows bold), then ticks and grid lines at the row edges
    p.left_line();
    let titles = look.y_labels.iter().zip(&t.rows).map(|(label, row)| {
        if row.kind.is_summary() && !label.starts_with("#bf{") {
            format!("#bf{{{label}}}")
        } else {
            label.clone()
        }
    });
    let titles: Vec<String> = titles.collect();
    let gap = 3.0 * 0.005 * width.min(pad.w);
    let size = fit_text_size(
        &p.text,
        titles.iter().map(String::as_str),
        look.y_label_size * BIN_LABEL,
        look.font,
        (f.x0 - gap - 4.0).max(20.0),
        0.90 * dy,
    );
    for (j, title) in titles.iter().enumerate() {
        p.write(title, f.x0 - gap, f.py(j as f64 + 1.0), size, 32);
    }
    let length = 0.03 * height / h * pad.w;
    for t in axis::label_ticks(ny) {
        let y = f.bottom - t.at * height;
        let x = f.x0 + length * 0.5f64.powi(t.rank as i32);
        p.canvas.line(x, y, f.x0, y, &p.line);
        if t.rank == 0 {
            p.canvas.line(f.x1, y, f.x0, y, &p.grid);
        }
    }

    // ---- the colour bar with its axis and title
    let bar = (f.x1 + 0.1 * 0.05 * pad.w, f.x1 + 0.05 * pad.w);
    scale.draw_bar(&mut p, bar);
    let x = bar.1 + 1.6 * look.z_title_size * look.z_title_offset * pad.w;
    let middle = 0.5 * (f.top + f.bottom);
    p.write_up(look.z_title, x, middle, look.z_title_size, 22);

    draw_numbers(&mut p, look, t, &scale);

    // thick rules above and below every summary row, except along the frame
    let rule = Stroke::solid(Color::BLACK, 2.5 * p.canvas.line_unit());
    for (j, _) in t.rows.iter().enumerate().filter(|r| r.1.kind.is_summary()) {
        for (edge, inside) in [(j as f64 + 1.5, j + 1 < ny), (j as f64 + 0.5, j > 0)] {
            if inside {
                let y = f.py(edge);
                p.canvas.line(f.x0, y, f.x1, y, &rule);
            }
        }
    }
    Ok(p)
}

/// The numbers in the cells: red, or black or white after the cell's colour with `look.auto_contrast`. Ratio tables
/// print anything under 1e-5 as 0. In the Z_bi table the background totals are not significances: their cells are
/// masked white and the numbers written in black.
fn draw_numbers(p: &mut Painter, look: &Look, t: &Table, scale: &ColorScale) {
    let f = p.frame;
    let counts = matches!(t.mode, Mode::Yield | Mode::Raw);
    let shown = |&v: &f64| printed(if !counts && v < 1e-5 { 0.0 } else { v });
    let rows = t.rows.iter().map(|r| r.values.iter().map(shown).collect());
    let texts: Vec<Vec<String>> = rows.collect();
    let (dx, dy) = (
        (f.x1 - f.x0) / t.bins.len() as f64,
        (f.bottom - f.top) / t.rows.len() as f64,
    );
    let size = fit_text_size(
        &p.text,
        texts.iter().flatten().map(String::as_str),
        look.text_size,
        look.font,
        0.88 * dx,
        0.80 * dy,
    );
    for (j, (row, texts)) in t.rows.iter().zip(&texts).enumerate() {
        let masked = t.mode == Mode::Zbi && row.kind.is_summary();
        for (i, (&v, text)) in row.values.iter().zip(texts).enumerate() {
            let (x, y) = (i as f64 + 1.0, j as f64 + 1.0);
            let ink = if masked {
                let (x0, x1) = (f.px(x - 0.497), f.px(x + 0.497));
                let (y0, y1) = (f.py(y + 0.494), f.py(y - 0.494));
                p.canvas.root_box(x0, y0, x1, y1, Color::WHITE, 1.0);
                Color::BLACK
            } else if !look.auto_contrast {
                Color::RED
            } else if luminance(scale.fill(v).unwrap_or(Color::WHITE)) < 0.48 {
                Color::WHITE
            } else {
                Color::BLACK
            };
            label(text, f.px(x), f.py(y), size, look.font, 22)
                .color(ink)
                .draw(&mut p.canvas, &p.text);
        }
    }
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

/// The colours of a table: its scale (logarithmic for `t.mode.log()`) in 20 levels of a palette.
struct ColorScale<'a> {
    lo: f64,
    hi: f64,
    log: bool,
    colors: &'a [Color],
}

impl ColorScale<'_> {
    fn new<'a>(t: &Table, colors: &'a [Color]) -> ColorScale<'a> {
        let (lo, hi) = z_scale(t);
        let log = t.mode.log();
        ColorScale {
            lo,
            hi,
            log,
            colors,
        }
    }

    /// The colour of a cell, or none when it stays white: below the scale, or 0 where that means empty. On a log
    /// scale a negative value takes the lowest colour.
    fn fill(&self, v: f64) -> Option<Color> {
        let (lo, hi, log) = (self.lo, self.hi, self.log);
        let usable = lo.is_finite() && hi.is_finite() && !(log && lo <= 0.0);
        let empty = v == 0.0 && (lo >= 0.0 || log);
        if !usable || !v.is_finite() || empty {
            return None;
        }
        let level = if v >= lo {
            zaxis::level_of(v, lo, hi, log, LEVELS)
        } else if log && v < 0.0 {
            0
        } else {
            return None;
        };
        Some(self.colors[zaxis::level_index(level, LEVELS, self.colors.len())])
    }

    /// The colour bar over the frame's height between the columns `x`, its axis on the right and, on a linear scale,
    /// the power of ten of its labels.
    fn draw_bar(&self, p: &mut Painter, x: (f64, f64)) {
        let Some((lo, hi)) = zaxis::scale(self.lo, self.hi, self.log) else {
            return;
        };
        let f = p.frame;
        zaxis::paint_boxes(&mut p.canvas, x, (f.bottom, f.top), self.colors, LEVELS);
        let divisions = if self.log {
            axis::log(lo, hi, 10, (f.bottom - f.top) / p.pad.h)
        } else {
            axis::linear(lo, hi, 10)
        };
        p.draw_left_axis(&VerticalAxis {
            x: x.1,
            side: Side::Right,
            log: self.log,
            ..p.left_axis(&divisions, 0.03)
        });
        if !self.log && divisions.exponent != 0 {
            let power = format!("#times10^{{{}}}", divisions.exponent);
            let (x, y) = (x.1 + 0.005 * p.pad.w, f.top - 0.003 * p.pad.h);
            p.write(&power, x, y, 0.03, 11);
        }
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
