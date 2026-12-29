//! The KU stack figure, written from the behaviour specification `docs/cleanroom/stack_layout.md`.
//!
//! The figure has two pads: a log-scale stack of the backgrounds with data, the summed model and its hatched
//! uncertainty, a legend and a header on top; data over model with the relative band, the channel tick labels and
//! the bracket tiers below. The numbers below are the specification's (section 10 lists them all).

use crate::render::latex::LINE_UNIT;
use crate::render::pad::Frame;
use crate::render::{Canvas, Color, Stroke};
use crate::stack::{Series, StackData};
use crate::styles::painter::{fitted, label, page, text_width, Painter, UPRIGHT, VERTICAL};
use crate::styles::{BracketTier, Preset, StackFigure, StackLabels};

use super::{
    bins, bracket_marks, hatch, linear_ticks, number, pix, point, thin, tick_label_layout,
    tick_labels_differ, Ku, Mark, PadBox, GAP, GRAY2, H, LEFT, PT, RATIO_LABEL_RIGHT,
    RATIO_TITLE_X, RIGHT, TICK_LABEL_DY, TOP_LABEL_RIGHT, TOP_TITLE_X, W,
};

mod scene;
use scene::compile_generic_scene;

/// Upper cap for automatic ratio-pad ceiling so a near-zero background bin cannot blow up the axis.
const RATIO_MAX_AUTO: f64 = 5.0;

/// High-contrast signal curve palette (used when a signal process is not overridden in `--processes`).
const SIGNAL_COLORS: [&str; 6] = [
    "#0052CC", "#832DB6", "#008080", "#D55E00", "#C2185B", "#2E7D32",
];
/// Dash patterns for signal curves in ROOT line units.
const SIGNAL_DASHES: [&[f64]; 4] = [
    &[6.0, 4.0],
    &[7.0, 3.0, 1.8, 3.0],
    &[2.0, 3.0],
    &[10.0, 4.0],
];

/// The upper pad: canvas rows 0 to 336.
const UPPER: PadBox = PadBox {
    top: 0.0,
    bottom: 336.0,
};
/// The lower pad: canvas rows 336 to 638.4, text sized on 302 whole pixels.
const LOWER: PadBox = PadBox {
    top: 336.0,
    bottom: 638.4,
};
/// The red summed-model line: 3 ROOT line units.
const SUM_WIDTH: f64 = 3.0 * LINE_UNIT;
/// Marker radii, pixels.
const DATA_RADIUS: f64 = 3.2;
const RATIO_RADIUS: f64 = 3.4;
/// The legend box (upper-pad fractions) and its symbol column (canvas-width fractions).
const KEY_LEFT: f64 = 0.89;
const KEY_RIGHT: f64 = 1.0;
const KEY_TOP: f64 = 0.925;
const KEY_SYMBOL: f64 = 0.0275;
/// Legend text uses Times (ROOT font 132).
const KEY_FONT: u16 = 132;

/// The backgrounds made ready for stacking.
#[derive(Debug, Clone, PartialEq)]
struct Stacked {
    /// Background indices, largest total yield first (the top of the stack first).
    order: Vec<usize>,
    /// Smallest positive background, SM total, or data value (0.1 if there is none).
    floor: f64,
    /// Largest drawn upper extent (visual stack top, SM total + spread, data + upper error), at least 0.
    largest: f64,
    /// Per position in `order`, the per-bin cumulative sum of non-negative contributions of that process
    /// and every smaller one (for visual stacked bar polygons only, with no per-layer floor inflation).
    tops: Vec<Vec<f64>>,
    /// Per bin, the true unfloored SM total (from `total_background` if provided, else sum of all backgrounds
    /// including negative contributions).
    model: Vec<f64>,
    /// Per bin, the total background uncertainty (correlated `total_background` error if provided, else all
    /// background errors added in quadrature, including negative-yield components).
    spread: Vec<f64>,
}

fn stack_up(
    backgrounds: &[Series],
    data: &Series,
    data_err_hi: &[f64],
    total_background: Option<&Series>,
) -> Stacked {
    // + 0.0 makes a -0 yield equal to 0, so the two stay in input order like any other tie
    let yields: Vec<f64> = backgrounds.iter().map(|s| s.integral() + 0.0).collect();
    let mut order: Vec<usize> = (0..backgrounds.len()).collect();
    order.sort_by(|&a, &b| yields[b].total_cmp(&yields[a]));

    let n = data.values.len();
    let finite = |v: &f64| v.is_finite();
    // Prefer explicit `total_background` where finite; otherwise sum individual backgrounds.
    let given = |total: Option<&Vec<f64>>, b: usize| total?.get(b).copied().filter(finite);
    let total_of = |b: usize| -> f64 {
        let values = backgrounds.iter().map(|s| s.values[b]);
        values.filter(finite).sum()
    };
    let spread_of = |b: usize| {
        let errors = backgrounds.iter().map(|s| s.errors[b]);
        errors.filter(finite).map(|e| e * e).sum::<f64>().sqrt()
    };
    let model: Vec<f64> = (0..n)
        .map(|b| given(total_background.map(|t| &t.values), b).unwrap_or_else(|| total_of(b)))
        .collect();
    let spread: Vec<f64> = (0..n)
        .map(|b| match given(total_background.map(|t| &t.errors), b) {
            Some(e) => e.abs(),
            None => spread_of(b),
        })
        .collect();

    // Ignore zero/negative bins when computing upper y-bounds; log clamping happens in `LogScale::row`.
    let mut running = vec![0.0; n];
    let mut tops = Vec::with_capacity(order.len());
    for &k in order.iter().rev() {
        for (sum, &v) in running.iter_mut().zip(&backgrounds[k].values) {
            if v.is_finite() && v > 0.0 {
                *sum += v;
            }
        }
        tops.push(running.clone());
    }
    tops.reverse();

    let values = backgrounds.iter().flat_map(|s| &s.values);
    let floor = values
        .chain(&model)
        .chain(&data.values)
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .reduce(f64::min)
        .unwrap_or(0.1);

    let bands = model.iter().zip(&spread).map(|(m, s)| m + s);
    let bars = tops.first().into_iter().flatten().copied().chain(bands);
    let counts = (0..n).filter(|&b| data.values[b].is_finite() && data.values[b] >= 0.0);
    let points = counts.map(|b| {
        let error = data_err_hi.get(b).copied().unwrap_or(data.errors[b]);
        let up = Some(error).filter(finite).map_or(0.0, |e| e.max(0.0));
        data.values[b] + up
    });
    let largest = bars.filter(finite).chain(points).fold(0.0, f64::max);

    Stacked {
        order,
        floor,
        largest,
        tops,
        model,
        spread,
    }
}

/// The upper pad's logarithmic y axis.
#[derive(Clone, Copy)]
struct LogScale {
    low: f64,
    high: f64,
    frame: Frame,
}

impl LogScale {
    fn new(floor: f64, largest: f64, frame: Frame) -> LogScale {
        let least = if largest > 0.0 { 0.1 * largest } else { 1e-2 };
        LogScale {
            low: (0.9 * floor).max(least.min(1e-2)),
            high: 1.8 * largest,
            frame,
        }
    }

    /// Returns `true` when the scale has a positive upper bound (non-empty positive data).
    fn usable(&self) -> bool {
        self.high > self.low && self.low > 0.0
    }

    /// The row of `v`, unbounded; non-positive values or a degenerate scale return +infinity.
    fn row_free(&self, v: f64) -> f64 {
        if !v.is_finite() || v <= 0.0 || !self.usable() {
            return f64::INFINITY;
        }
        let f = &self.frame;
        let along = (v.log10() - self.low.log10()) / (self.high.log10() - self.low.log10());
        f.bottom - along * (f.bottom - f.top)
    }

    /// The row of `v`, kept inside the frame; non-positive values sit on the bottom edge.
    fn row(&self, v: f64) -> f64 {
        self.row_free(v).clamp(self.frame.top, self.frame.bottom)
    }

    /// Ticks in increasing value: (value, whether it is a power of ten).
    fn ticks(&self) -> Vec<(f64, bool)> {
        if !self.usable() {
            return Vec::new();
        }
        let (from, to) = (self.low * (1.0 - 1e-9), self.high * (1.0 + 1e-9));
        let decades = self.low.log10().floor() as i32 - 1..=self.high.log10().ceil() as i32;
        decades
            .map(|decade| 10f64.powi(decade))
            // Guard against overflowed bounds (e.g. 1.8 * f64::MAX) causing an infinite decade loop.
            .take_while(|unit| unit.is_finite())
            .flat_map(|unit| (1..=9).map(move |m| (m as f64 * unit, m == 1)))
            .filter(|(v, _)| (from..=to).contains(v))
            .collect()
    }
}

/// A power-of-ten label: `1`, `10`, else `10^{d}`.
fn decade_label(v: f64) -> String {
    match v.log10().round() as i32 {
        0 => "1".into(),
        1 => "10".into(),
        d => format!("10^{{{d}}}"),
    }
}

/// Data over model in one bin, with its (possibly asymmetric) errors.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Quotient {
    r: f64,
    err_lo: f64,
    err_hi: f64,
    valid: bool,
}

fn quotients(
    data: &Series,
    data_err_lo: &[f64],
    data_err_hi: &[f64],
    model: &[f64],
    spread: &[f64],
) -> Vec<Quotient> {
    let bins = model.iter().zip(spread).enumerate();
    bins.map(|(b, (&m, &s))| {
        let d = data.values[b];
        let error = |errors: &[f64]| {
            let e = errors.get(b).copied().unwrap_or(data.errors[b]);
            (e * e * (m * m) + s * s * d * d).sqrt() / (m * m)
        };
        let (r, err_lo, err_hi) = (d / m, error(data_err_lo), error(data_err_hi));
        // Any non-finite input propagates into one of these three values.
        let valid = m > 0.0 && [r, err_lo, err_hi].iter().all(|v| v.is_finite());
        let kept = |v: f64| if valid { v } else { 0.0 };
        Quotient {
            r: kept(r),
            err_lo: kept(err_lo),
            err_hi: kept(err_hi),
            valid,
        }
    })
    .collect()
}

/// The lower pad's y range: the valid points with their errors and 5% room, never inside [0.6, 1.4].
fn quotient_range(points: &[Quotient]) -> (f64, f64) {
    let counted = points
        .iter()
        .filter(|q| q.valid && (q.r, q.err_lo, q.err_hi) != (0.0, 0.0, 0.0));
    let (lo, hi) = counted.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| {
        (lo.min(q.r - q.err_lo), hi.max(q.r + q.err_hi))
    });
    if lo > hi || !lo.is_finite() || !hi.is_finite() {
        return (0.6, 1.4);
    }
    // the low end never starts above 1e9 (seen on the reference program; spec section 6 leaves it out)
    let lo = lo.min(1e9);
    let room = 0.05 * (hi - lo);
    let bottom = if lo - room > 0.0 { lo - room } else { 0.01 };
    (bottom.min(0.6), (hi + room).max(1.4))
}

/// Auto ratio-pad range capped at `max_high` so a tiny background bin (e.g. 0.001) cannot blow up the axis.
fn quotient_range_capped(points: &[Quotient], max_high: f64) -> (f64, f64) {
    let (low, high) = quotient_range(points);
    (low, high.min(max_high.max(1.4)))
}

/// The lower pad's linear y axis.
struct LinearScale {
    low: f64,
    high: f64,
    frame: Frame,
}

impl LinearScale {
    fn row_free(&self, v: f64) -> f64 {
        let f = &self.frame;
        f.bottom - (v - self.low) / (self.high - self.low) * (f.bottom - f.top)
    }

    fn row(&self, v: f64) -> f64 {
        self.row_free(v).clamp(self.frame.top, self.frame.bottom)
    }
}

/// Computes ROOT's factored power-of-ten exponent (multiples of 3 once labels reach `1e5`, else `0`).
/// Capped at [`RATIO_MAX_AUTO`], the ratio axis never needs one.
#[cfg(test)]
fn label_power(majors: &[f64]) -> i32 {
    let biggest = majors.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
    if biggest >= 1e5 {
        3 * (biggest.log10() / 3.0).floor() as i32
    } else {
        0
    }
}

/// The legend's rows for `n` backgrounds (spec section 8): the box bottom drops 0.51/9 of the pad per background
/// past the first, and N + 3 equal rows fill the box.
struct KeyGrid {
    /// The box's bottom edge, an upper-pad fraction (may be negative).
    bottom: f64,
    /// One row's height, an upper-pad fraction.
    pitch: f64,
}

impl KeyGrid {
    fn new(n: usize) -> KeyGrid {
        let bottom = 0.71 - (n as f64 - 1.0) * 0.51 / 9.0;
        KeyGrid {
            bottom,
            pitch: (KEY_TOP - bottom) / (n + 3) as f64,
        }
    }

    /// The pixel row through the middle of row `j` (0 at the top).
    fn middle(&self, j: usize) -> f64 {
        UPPER.y(KEY_TOP - (j as f64 + 0.5) * self.pitch)
    }

    /// The whole-pixel text baseline of row `j`.
    fn baseline(&self, j: usize) -> f64 {
        pix(UPPER.y(KEY_TOP - (j as f64 + 0.5) * self.pitch - 0.225 * self.pitch))
    }

    /// Half the height of a box symbol, pixels.
    fn half_height(&self) -> f64 {
        0.35 * self.pitch * UPPER.height()
    }

    /// How far the data symbol's error bar reaches from its centre, pixels.
    fn bar(&self) -> f64 {
        0.30 * self.pitch * UPPER.height()
    }
}

/// Cycles signal curve colors from `palette` hex codes.
fn hex(palette: &[&str], i: usize) -> Color {
    Color::hex(palette[i % palette.len()]).unwrap_or(Color::BLACK)
}

/// Builds the dashed stroke for signal curve `i`.
fn signal_pen(ku: &Ku, name: &str, i: usize) -> Stroke {
    let color = ku.table_color(name);
    let dashes = SIGNAL_DASHES[i % SIGNAL_DASHES.len()].iter();
    Stroke::dashed(
        color.unwrap_or_else(|| hex(&SIGNAL_COLORS, i)),
        2.4 * LINE_UNIT,
        dashes.map(|d| d * LINE_UNIT).collect(),
    )
}

/// Precomputed stack figure state shared between the upper and ratio pads.
struct Contents<'a> {
    input: &'a StackData,
    data: &'a Series,
    /// Asymmetric `(err_lo, err_hi)` data uncertainties.
    data_errors: (&'a [f64], &'a [f64]),
    stacked: Stacked,
    /// Resolved background fill colors in stacking order.
    colors: Vec<Color>,
    signal_pens: Vec<Stroke>,
    /// Pixel x coordinates of bin edges (`nbins + 1` values).
    edges: Vec<f64>,
}

pub(super) fn draw(ku: &Ku, fig: &StackFigure) -> Result<Canvas, String> {
    if ku.preset == Preset::Generic {
        return crate::scene::draw(&compile_generic_scene(ku, fig)?);
    }
    let group = &fig.group.name;
    let input = &fig.stack;
    if input.channels.is_empty() {
        return Err(format!("group {group}: no channels"));
    }
    let Some(data) = &input.data else {
        return Err(format!(
            "group {group}: the input has no data for these channels; the KU stack layout is the one with data and a \
             ratio pad"
        ));
    };
    if input.backgrounds.is_empty() {
        return Err(format!("group {group}: no background processes above 1e-7"));
    }

    let n = input.channels.len();
    let (lo, hi) = match &input.data_errors {
        Some((lo, hi)) if lo.len() == n && hi.len() == n => (lo, hi),
        _ => (&data.errors, &data.errors),
    };
    let total = input.total_background.as_ref();
    let stacked = stack_up(&input.backgrounds, data, hi, total);
    // Assign fallback colors in stacking order before any other lookup requests them.
    let backgrounds = stacked.order.iter().map(|&k| &input.backgrounds[k]);
    let colors = backgrounds.map(|s| ku.color(&s.name)).collect();
    let signals = input.signals.iter().enumerate();
    let (upper, lower) = (UPPER.frame(0.10, 0.01), LOWER.frame(0.01, 0.35));
    let width = (upper.x1 - upper.x0) / n as f64;
    let shown = Contents {
        input,
        data,
        data_errors: (lo, hi),
        stacked,
        colors,
        signal_pens: signals.map(|(i, s)| signal_pen(ku, &s.name, i)).collect(),
        edges: (0..=n).map(|i| upper.x0 + i as f64 * width).collect(),
    };

    // Use explicit `--labels` metadata when provided; otherwise infer tick labels, brackets, and title from channel names.
    let (ticks, tiers, heading) = match fig.labels {
        Some(given) => (
            given.ticks.clone(),
            given_tiers(given),
            given.heading.clone(),
        ),
        None => {
            let ticks = input.channels.iter().map(|c| bins::short_label(c));
            let neighbours = bins::risr_neighbours(fig.all_groups);
            let tiers = bins::tiers(&input.channels, fig.group, &neighbours);
            let heading = bins::title(fig.group, fig.all_groups, &tiers, &input.channels);
            (ticks.collect(), tiers, heading)
        }
    };

    let mut p = Painter::new(page(W, H, PT), UPPER.rect(), upper, &ku.theme());
    shown.draw_stack(&mut p);
    shown.draw_key(&mut p, ku);
    draw_header(&mut p, &ku.stamp("", "#bf{CMS} Preliminary"), &heading);
    p.enter(LOWER.rect(), lower);
    shown.draw_ratio(&mut p, &ticks);
    draw_brackets(&mut p, &tiers, &ticks);
    Ok(p.canvas)
}

/// Converts user-supplied `--labels` bracket tiers into drawable spans (attaching each tier's caption to its first bracket).
fn given_tiers(given: &StackLabels) -> Vec<bins::Tier> {
    let tiers = given.tiers.iter().map(|tier: &BracketTier| {
        let mut caption = Some(tier.caption.clone());
        let brackets = tier
            .brackets
            .iter()
            .map(|(first, last, text)| bins::Bracket {
                bins: *first..=*last,
                text: text.clone(),
                caption: caption.take().unwrap_or_default(),
            });
        bins::Tier {
            variable: "",
            brackets: brackets.collect(),
        }
    });
    tiers.collect()
}

/// Draws the empty frame border, axis lines, and horizontal grid lines at pixel `rows`.
fn draw_frame(p: &mut Painter, rows: impl Iterator<Item = f64>) {
    p.outline(Some(Color::WHITE));
    p.bottom_line();
    p.left_line();
    for y in rows {
        p.canvas.line(p.frame.x1, y, p.frame.x0, y, &p.grid);
    }
}

/// Draws a left-axis tick at pixel `y` (3% of pad width for major ticks, half that for minor).
fn left_tick(p: &mut Painter, y: f64, long: bool) {
    let f = p.frame;
    let length = 0.03 * (f.bottom - f.top) / p.pad.h * W;
    let x = f.x0 + if long { length } else { 0.5 * length };
    p.canvas.line(x, y, f.x0, y, &p.line);
}

/// Draws a vertical segment at `x` from `low` up to `high` when `high < low` (canvas y points down).
fn bar(p: &mut Painter, x: f64, low: f64, high: f64) {
    if high < low {
        p.canvas.line(x, low, x, high, &p.line);
    }
}

impl Contents<'_> {
    /// Iterates `(left_px, right_px)` edges for every bin.
    fn bins(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.edges.windows(2).map(|pair| (pair[0], pair[1]))
    }

    /// Draws upward ticks along the bottom edge at each bin boundary.
    fn draw_edge_ticks(&self, p: &mut Painter) {
        let f = p.frame;
        let length = 0.03 * (f.x1 - f.x0) / W * p.pad.h;
        for &x in &self.edges {
            p.canvas.line(x, f.bottom - length, x, f.bottom, &p.line);
        }
    }

    /// Draws one stacked background layer (filled polygon down to frame bottom, plus top step outline).
    fn draw_layer(
        &self,
        p: &mut Painter,
        scale: &LogScale,
        heights: &[f64],
        color: Option<Color>,
        line: &Stroke,
    ) {
        let f = &p.frame;
        let steps = self.bins().zip(heights);
        let steps: Vec<(f64, f64)> = steps
            .flat_map(|((x0, x1), &h)| [(x0, scale.row(h)), (x1, scale.row(h))])
            .collect();
        if let Some(color) = color {
            let mut outline = vec![(f.x0, f.bottom)];
            outline.extend(&steps);
            outline.push((f.x1, f.bottom));
            p.canvas.fill(&outline, color);
        }
        p.canvas.polyline(&steps, line);
    }

    /// Draws the upper pad: stacked backgrounds, total model uncertainty band, signals, and data on a log y-axis.
    fn draw_stack(&self, p: &mut Painter) {
        let f = p.frame;
        let black = thin(Color::BLACK);
        let stacked = &self.stacked;
        let signals = self.input.signals.iter().flat_map(|s| &s.values);
        let signals = signals.copied().filter(|v| v.is_finite());
        let largest = signals.fold(stacked.largest, f64::max);
        let scale = LogScale::new(stacked.floor, largest, f);
        let ticks = scale.ticks();

        draw_frame(p, ticks.iter().map(|&(v, _)| scale.row(v)));
        self.draw_layer(p, &scale, &stacked.tops[0], Some(self.colors[0]), &black);
        p.bottom_line();
        self.draw_edge_ticks(p);
        p.left_line();
        for (v, power) in ticks {
            let y = scale.row(v);
            left_tick(p, y, power);
            if power {
                p.write(&decade_label(v), TOP_LABEL_RIGHT, y, 0.05, 32);
            }
        }
        let middle = 0.5 * (f.top + f.bottom);
        p.write_up("N_{events}", TOP_TITLE_X, middle, 0.072, 22);

        for (heights, &color) in stacked.tops.iter().zip(&self.colors) {
            self.draw_layer(p, &scale, heights, Some(color), &black);
        }
        let red = Stroke::solid(Color::RED, SUM_WIDTH);
        self.draw_layer(p, &scale, &stacked.model, None, &red);
        for (signal, pen) in self.input.signals.iter().zip(&self.signal_pens) {
            self.draw_layer(p, &scale, &signal.values, None, pen);
        }

        for (b, (x0, x1)) in self.bins().enumerate() {
            let v = self.data.values[b];
            let (lo, hi) = (self.data_errors.0[b], self.data_errors.1[b]);
            if v.is_finite() && v > 0.0 {
                let [y, lo, hi] = [v, v - lo.max(0.0), v + hi.max(0.0)].map(|v| scale.row_free(v));
                point(&mut p.canvas, &f, x0, x1, y, lo, hi, DATA_RADIUS);
            } else if v == 0.0 {
                // Draw the upward Garwood error bar for empty data bins so they remain visible.
                bar(p, 0.5 * (x0 + x1), f.bottom, scale.row(hi));
            }
        }
        for (b, (x0, x1)) in self.bins().enumerate() {
            let (m, s) = (stacked.model[b], stacked.spread[b]);
            let (top, bottom) = (scale.row(m + s), scale.row(m - s));
            hatch(&mut p.canvas, &UPPER, x0, top, x1, bottom);
            centre_mark(p, 0.5 * (x0 + x1), scale.row_free(m));
        }
    }

    /// Draws the lower ratio pad: Data/Model points and hatched relative model uncertainty band.
    fn draw_ratio(&self, p: &mut Painter, labels: &[String]) {
        let f = p.frame;
        let (lo, hi) = self.data_errors;
        let (model, spread) = (&self.stacked.model, &self.stacked.spread);
        let points = quotients(self.data, lo, hi, model, spread);
        let (low, high) = quotient_range_capped(&points, RATIO_MAX_AUTO);
        let scale = LinearScale {
            low,
            high,
            frame: f,
        };
        let (majors, minors) = linear_ticks(low, high, 5, 5);

        draw_frame(p, majors.iter().map(|&v| scale.row(v)));
        for (q, (x0, x1)) in points.iter().zip(self.bins()).filter(|(q, _)| q.valid) {
            let x = 0.5 * (x0 + x1);
            let (lo, hi) = (q.r - q.err_lo, q.r + q.err_hi);
            if q.r > high {
                // Draw an upward arrow at the top frame edge for off-scale points.
                bar(p, x, scale.row(lo), f.top);
                let (tip, base) = (f.top + 1.0, f.top + 8.0);
                let arrow = [(x, tip), (x - 3.5, base), (x + 3.5, base)];
                p.canvas.fill(&arrow, Color::BLACK);
            } else if q.r != 0.0 {
                let [y, lo, hi] = [q.r, lo, hi].map(|v| scale.row_free(v));
                point(&mut p.canvas, &f, x0, x1, y, lo, hi, RATIO_RADIUS);
            } else {
                bar(p, x, scale.row(0.0), scale.row(hi));
            }
        }
        for (b, (x0, x1)) in self.bins().enumerate() {
            let (m, s) = (model[b], spread[b]);
            if !(m.is_finite() && m > 0.0 && s.is_finite()) {
                continue;
            }
            let t = s / m;
            if t.is_finite() {
                let (top, bottom) = (scale.row(1.0 + t), scale.row(1.0 - t));
                hatch(&mut p.canvas, &LOWER, x0, top, x1, bottom);
            }
            centre_mark(p, 0.5 * (x0 + x1), scale.row_free(1.0));
        }

        p.bottom_line();
        if tick_labels_differ(labels) {
            let (vertical, size) = tick_label_layout(self.input.channels.len());
            let turn = if vertical { VERTICAL } else { UPRIGHT };
            let y = f.bottom + 0.005 * p.pad.h + TICK_LABEL_DY;
            for (label, (x0, x1)) in labels.iter().zip(self.bins()) {
                p.write_turned(label, 0.5 * (x0 + x1), y, size * 2.0 / 3.0, turn);
            }
        }
        self.draw_edge_ticks(p);
        p.left_line();
        for &v in &minors {
            let near = |m: &f64| (m - v).abs() <= 1e-9 * (1.0 + v.abs());
            left_tick(p, scale.row(v), majors.iter().any(near));
        }
        for &v in &majors {
            p.write(&number(v), RATIO_LABEL_RIGHT, scale.row(v), 0.055, 32);
        }
        let middle = 0.5 * (f.top + f.bottom);
        p.write_up("#frac{data}{bkg model}", RATIO_TITLE_X, middle, 0.07, 22);
    }

    /// Draws the figure legend (spec section 8): white backing box followed by each row's swatch and label.
    fn draw_key(&self, p: &mut Painter, ku: &Ku) {
        let red = Stroke::solid(Color::RED, SUM_WIDTH);
        let mut rows = vec![(Symbol::Line(&red), "SM total".to_string())];
        for (&k, &color) in self.stacked.order.iter().zip(&self.colors) {
            let label = ku.label(&self.input.backgrounds[k].name);
            rows.push((Symbol::Filled(color), label));
        }
        rows.push((Symbol::Marker, "Data".into()));
        rows.push((Symbol::Hatched, "Bkg unc.".into()));
        for (signal, pen) in self.input.signals.iter().zip(&self.signal_pens) {
            rows.push((Symbol::Line(pen), ku.label(&signal.name)));
        }

        let grid = KeyGrid::new(rows.len() - 3);
        let (top, bottom) = (UPPER.y(KEY_TOP), UPPER.y(grid.bottom));
        let (left, width) = (KEY_LEFT * W, (KEY_RIGHT - KEY_LEFT) * W);
        p.canvas
            .rect(left, top, width, bottom - top, Some(Color::WHITE), None);

        let xm = (KEY_LEFT + KEY_SYMBOL / 2.0) * W;
        let half = KEY_SYMBOL * 0.35 * W;
        let (xl, xr) = (xm - half, xm + half);
        let (dy, reach) = (grid.half_height(), grid.bar());
        let text_x = pix((KEY_LEFT + KEY_SYMBOL) * W);
        for (j, (symbol, text)) in rows.iter().enumerate() {
            let y = grid.middle(j);
            let (above, below) = (y - dy, y + dy);
            let c = &mut p.canvas;
            match symbol {
                Symbol::Line(pen) => c.line(xl, y, xr, y, pen),
                Symbol::Filled(color) => {
                    let corners = [(xl, below), (xr, below), (xr, above), (xl, above)];
                    c.fill(&corners, *color);
                    c.line(xl, above, xr, above, &p.line);
                    c.line(xl, below, xr, below, &p.line);
                    c.line(xr, below, xr, above, &p.line);
                    c.line(xl, below, xl, above, &p.line);
                }
                Symbol::Marker => {
                    c.line(xm, y - GAP, xm, y - reach, &p.line);
                    c.line(xm, y + GAP, xm, y + reach, &p.line);
                    c.circle(xm, y, DATA_RADIUS, Color::BLACK);
                }
                Symbol::Hatched => hatch(c, &UPPER, xl, above, xr, below),
            }
            let size = fitted(text, 0.05, KEY_FONT, W - text_x - 2.0, &p.text);
            label(text, text_x, grid.baseline(j), size, KEY_FONT, 11).draw(&mut p.canvas, &p.text);
        }
    }
}

/// Draws a short black tick mark at a bin center down to the model level when inside the frame.
fn centre_mark(p: &mut Painter, centre: f64, row: f64) {
    if row >= p.frame.top && row <= p.frame.bottom {
        p.canvas.line(centre - 1.0 / PT, row, centre, row, &p.line);
    }
}

/// Draws the experiment stamp at top-left and the heading at top-right, shrinking the heading to fit available space.
fn draw_header(p: &mut Painter, stamp: &str, heading: &str) {
    let (left, right) = (pix(LEFT * W), pix((1.0 - RIGHT) * W));
    let y = UPPER.y(0.94);
    p.write(stamp, left, y, 0.06, 11);
    let end = left + text_width(stamp, 0.06, p.font, &p.text);
    let room = (right - end - 12.0).max(40.0);
    let size = fitted(heading, 0.06, p.font, room, &p.text);
    p.write(heading, right, y, size, 31);
}

/// Draws hierarchical bracket tiers below the ratio pad.
fn draw_brackets(p: &mut Painter, tiers: &[bins::Tier], tick_labels: &[String]) {
    /// Minimum left margin (px) between tier captions and the left page edge.
    const EDGE: f64 = 4.0;
    let gray = thin(GRAY2);
    for mark in bracket_marks(tiers, tick_labels) {
        match mark {
            Mark::Line(x1, y1, x2, y2) => {
                let (y1, y2) = (LOWER.y(y1), LOWER.y(y2));
                p.canvas.line(x1 * W, y1, x2 * W, y2, &gray);
            }
            Mark::Text(s, x, y, mut size, align) => {
                let mut x = pix(x * W);
                if align == 32 {
                    // Shrink oversized captions to fit, shifting right if needed to stay on the page.
                    if text_width(&s, size, p.font, &p.text) > x - EDGE {
                        size = fitted(&s, size, p.font, x - EDGE, &p.text).max(0.024);
                    }
                    x = x.max(pix(EDGE + text_width(&s, size, p.font, &p.text)));
                }
                p.write(&s, x, LOWER.y(y), size, align);
            }
        }
    }
}

/// Swatch kind for one legend row.
enum Symbol<'a> {
    Line(&'a Stroke),
    Filled(Color),
    Marker,
    Hatched,
}

#[cfg(test)]
mod tests;
