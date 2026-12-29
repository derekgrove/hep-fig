//! Numeric axes: nice tick values for linear and logarithmic ranges, their labels, the ticks of bin-label axes,
//! and drawing vertical and horizontal axes with ticks, grid lines and labels.
//!
//! Positions are canvas pixels (y down).
//!
//! Linear axes pick a round step (1, 2 or 5 times a power of ten) that gives at most about the wanted number of
//! labelled intervals (the next smaller one when the steps covering the range are just half that number), put a major
//! tick at every multiple of it inside the range, and split each interval again with the same rule for the shorter
//! ticks. Logarithmic axes put a major tick at each power of ten and shorter
//! ones at the multiples in between.

use super::canvas::{Canvas, Color, Stroke};
use super::latex::{FormSize, Latex, Pad};

/// How close to the range (in steps) a multiple must be to count as inside.
const INSIDE: f64 = 1e-4;

/// The round step for an interval of about `want`: the smallest 1, 2 or 5 times a power of ten not below it.
fn round_step(want: f64) -> f64 {
    if want.is_nan() {
        return want;
    }
    // the power underflows for the smallest numbers
    let mut decade = 10f64.powf(want.log10().floor()).max(f64::from_bits(1));
    loop {
        for m in [1.0, 2.0, 5.0] {
            if m * decade >= want * (1.0 - 1e-10) {
                return m * decade;
            }
        }
        decade *= 10.0;
    }
}

/// The round step below `step` (5 gives 2, 2 gives 1, 1 gives 0.5).
fn smaller_step(step: f64) -> f64 {
    let decade = 10f64.powf((step.log10() + 1e-9).floor());
    match (step / decade).round() as i64 {
        5 => 2.0 * decade,
        2 => decade,
        _ => 0.5 * decade,
    }
}

/// The multiples of `step` inside [lo, hi]: (first, last, number of steps between them).
fn multiples(lo: f64, hi: f64, step: f64) -> (f64, f64, i32) {
    let k0 = (lo / step - INSIDE).ceil();
    let k1 = (hi / step + INSIDE).floor();
    (k0 * step, k1 * step, (k1 - k0) as i32)
}

/// A round step and the multiples of it inside [a1, a2], for about `n` steps. Returns (low, high, nbins, step).
pub fn optimize(a1: f64, a2: f64, n: i32) -> (f64, f64, i32, f64) {
    let (lo, mut hi) = if a1 <= a2 { (a1, a2) } else { (a2, a1) };
    if hi == lo {
        hi = lo + 1.0;
    }
    let mut step = round_step((hi - lo) / n.max(2) as f64);
    // when the steps covering the range (the multiple at or below its low end to the one past its high end) are just
    // half the wanted number, the next smaller step is taken (ROOT's choice: 0..2.45 in 0.2s, -0.0001..2.03 in 0.5s)
    let covering = (hi / step + 1.00001).floor() - (lo / step).floor();
    if 2.0 * covering == n as f64 {
        step = smaller_step(step);
    }
    let (first, last, count) = multiples(lo, hi, step);
    if count < 1 {
        // not one whole step inside: the multiples just outside
        let (k0, k1) = ((lo / step).floor(), (hi / step).ceil());
        return (k0 * step, k1 * step, (k1 - k0) as i32, step);
    }
    (first, last, count, step)
}

/// A tick: its position along the axis (0 at `wmin`, 1 at `wmax`) and its rank (0 major, 1 and 2 shorter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    pub at: f64,
    pub rank: u8,
}

/// A label: position along the axis (0..1) and text (`#` markup).
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub at: f64,
    pub text: String,
}

/// What an axis shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Divisions {
    pub ticks: Vec<Tick>,
    pub labels: Vec<Label>,
    /// The power of ten factored out of the labels (written as `x10^{n}` by the caller), 0 if none.
    pub exponent: i32,
    /// The first and last labelled values.
    pub low: f64,
    pub high: f64,
}

/// The three counts packed in a divisions number: labelled intervals, secondary per labelled, tertiary per
/// secondary (510: 10, 5, 0).
fn unpack(ndiv: i32) -> (i32, i32, i32) {
    let d = ndiv.abs();
    (d % 100, d / 100 % 100, d / 10000 % 100)
}

/// How many parts a step splits into for about `n` parts: the most, up to `n`, that leave a round part (1, 2, 2.5 or
/// 5 times a power of ten), so 0.5 in 4 gives quarters and 1 in 6 fifths; 1 when no split is wanted.
fn parts(step: f64, n: i32) -> i64 {
    let round = |v: f64| {
        let m = v / 10f64.powf(v.log10().floor());
        [1.0, 2.0, 2.5, 5.0, 10.0]
            .iter()
            .any(|r| (m - r).abs() < 1e-6 * r)
    };
    (2..=n.max(1) as i64)
        .rev()
        .find(|&k| round(step / k as f64))
        .unwrap_or(1)
}

/// A number as an axis label: `decimals` places, trailing zeros dropped, a real minus sign.
fn label_text(v: f64, decimals: usize) -> String {
    let mut s = format!("{v:.decimals$}");
    if s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    match s.strip_prefix('-') {
        Some("0") => "0".into(),
        Some(rest) => format!("#minus{rest}"),
        None => s,
    }
}

/// The decimal places a step of `step` needs (no number has more than 324 before its first digit).
fn decimals_for(step: f64) -> usize {
    (-(step.log10() + 1e-9).floor()).clamp(0.0, 324.0) as usize
}

/// A linear axis over [wmin, wmax] with divisions `ndiv` (e.g. 510): labels at round values, major ticks at the
/// labels and shorter ticks between them and out to the ends.
pub fn linear(wmin: f64, wmax: f64, ndiv: i32) -> Divisions {
    let (n1, n2, n3) = unpack(ndiv);
    let span = wmax - wmin;
    if n1 <= 1 || !(span > 0.0 && span.is_finite()) {
        return Divisions::default();
    }
    let (_, _, _, step) = optimize(wmin, wmax, n1);
    let (first, last, count) = multiples(wmin, wmax, step);
    if count < 0 {
        return Divisions::default();
    }
    let at = |v: f64| (v - wmin) / span;

    // ticks: walk the finest spacing over the whole axis, ranking each by what it divides
    let (sub2, sub3) = (
        parts(step, n2),
        if n2 > 1 {
            parts(step / parts(step, n2) as f64, n3)
        } else {
            1
        },
    );
    let per_major = sub2 * sub3;
    let fine = step / per_major as f64;
    let j0 = ((wmin - first) / fine - INSIDE).ceil() as i64;
    let j1 = ((wmax - first) / fine + INSIDE).floor() as i64;
    let ticks = (j0..=j1)
        .map(|j| {
            let rank = if j.rem_euclid(per_major) == 0 {
                0
            } else if j.rem_euclid(sub3) == 0 {
                1
            } else {
                2
            };
            Tick {
                at: at(first + j as f64 * fine),
                rank,
            }
        })
        .collect();

    // labels, with a power of ten taken out when they would get long
    let biggest = first.abs().max(last.abs());
    let exponent = if biggest >= 1e5 {
        3 * (biggest.log10() / 3.0).floor() as i32
    } else if decimals_for(step) >= 5 {
        3 * (biggest.log10() / 3.0).ceil() as i32
    } else {
        0
    };
    let scale = 10f64.powi(exponent);
    let decimals = decimals_for(step / scale);
    let labels = (0..=count)
        .map(|i| {
            let v = first + i as f64 * step;
            Label {
                at: at(v),
                text: label_text(v / scale, decimals),
            }
        })
        .collect();
    Divisions {
        ticks,
        labels,
        exponent,
        low: first,
        high: last,
    }
}

/// The ticks of an axis with one label per bin (`nbins` bins): one at every bin edge. Beyond 99 bins the count is
/// read as a divisions number (144: 44 intervals; 250: 50 intervals split in two).
pub fn label_ticks(nbins: usize) -> Vec<Tick> {
    let (mut major, mut minor) = (nbins, 1);
    if nbins > 99 && !nbins.is_multiple_of(100) {
        major = nbins % 100;
        minor = (nbins / 100 % 100).max(1);
    }
    let total = major * minor;
    (0..=total)
        .map(|k| Tick {
            at: k as f64 / total.max(1) as f64,
            rank: if k % minor == 0 { 0 } else { 1 },
        })
        .collect()
}

/// Format a non-zero linear axis exponent (from [`Divisions::exponent`]) as TLatex markup
/// (`#times10^{3}`, `#times10^{#minus3}`).
pub fn exponent_text(exp: i32) -> String {
    if exp < 0 {
        format!("#times10^{{#minus{}}}", -exp)
    } else {
        format!("#times10^{{{exp}}}")
    }
}

/// A power of ten as a label: "1", "10", then "10^{n}".
fn decade_text(d: i32) -> String {
    match d {
        0 => "1".into(),
        1 => "10".into(),
        _ if d < 0 => format!("10^{{#minus{}}}", -d),
        _ => format!("10^{{{d}}}"),
    }
}

/// A logarithmic axis over [wmin, wmax] (both > 0), about `n1` labelled decades; `length` is the axis length as a
/// fraction of the pad (a tick within about 1/10000 of the pad of an end is kept).
pub fn log(wmin: f64, wmax: f64, n1: i32, length: f64) -> Divisions {
    if !(wmin > 0.0 && wmax > wmin && wmax.is_finite()) {
        return Divisions::default();
    }
    let (l0, l1) = (wmin.log10(), wmax.log10());
    let at = |v: f64| (v.log10() - l0) / (l1 - l0);
    let tol = 1e-4 / length.max(1e-3);
    let inside = |a: f64| (-tol..=1.0 + tol).contains(&a);
    let n1 = n1.max(1);
    let dense = l1 - l0 <= 2.0 * n1 as f64;

    let (d0, d1) = (l0.floor() as i32, l1.ceil() as i32);
    let mut ticks = Vec::new();
    let mut decades = Vec::new();
    for d in d0..=d1 {
        let p = 10f64.powi(d);
        for m in 1..=9 {
            if m > 1 && !dense && m != 5 {
                continue;
            }
            let a = at(m as f64 * p);
            if inside(a) {
                ticks.push(Tick {
                    at: a.clamp(0.0, 1.0),
                    rank: if m == 1 { 0 } else { 1 },
                });
                if m == 1 {
                    decades.push((d, a.clamp(0.0, 1.0)));
                }
            }
        }
    }
    // with many decades only every k-th is labelled, and the first and last
    let every = (decades.len() as i32 / n1).max(1) as usize;
    let last = decades.len().saturating_sub(1);
    let mut labels: Vec<Label> = decades
        .iter()
        .enumerate()
        .filter(|(i, _)| i % every == 0 || *i == last)
        .map(|(_, &(d, a))| Label {
            at: a,
            text: decade_text(d),
        })
        .collect();
    // Narrow log spans (< 2 whole decades inside [wmin, wmax], e.g. [2, 8] or [1.5, 25]):
    // also label the 2x and 5x multiples so the axis is never unlabelled.
    if labels.len() < 2 {
        let mut sub_labels: Vec<(f64, Label)> = labels.into_iter().map(|l| (l.at, l)).collect();
        for d in d0..=d1 {
            let p = 10f64.powi(d);
            for m in [2, 5] {
                let v = m as f64 * p;
                let a = at(v);
                if inside(a) {
                    let ac = a.clamp(0.0, 1.0);
                    let txt = if (-3..=4).contains(&d) {
                        label_text(v, (-d).max(0) as usize)
                    } else {
                        format!(
                            "{m}#times10^{{{}}}",
                            if d < 0 {
                                format!("#minus{}", -d)
                            } else {
                                d.to_string()
                            }
                        )
                    };
                    sub_labels.push((ac, Label { at: ac, text: txt }));
                }
            }
        }
        sub_labels.sort_by(|a, b| a.0.total_cmp(&b.0));
        labels = sub_labels.into_iter().map(|(_, l)| l).collect();
    }
    Divisions {
        ticks,
        labels,
        exponent: 0,
        low: 0.0,
        high: 0.0,
    }
}

/// Where a vertical axis's labels go and which way its ticks point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    /// A frame's left axis: ticks into the frame (right), labels on the left, right-aligned.
    Left,
    /// A colour-bar axis: ticks to the left, labels on the right, left-aligned.
    Right,
}

/// Direction axis ticks point relative to the frame interior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TickDir {
    /// Ticks point inward into the frame (ROOT/CMS/ATLAS default).
    #[default]
    In,
    /// Ticks point outward away from the frame.
    Out,
    /// Ticks straddle the axis line equally inward and outward.
    Both,
}

/// Which side of a [`HorizontalAxis`] numeric tick labels are placed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AxisLabelSide {
    /// Below the axis line (standard bottom x-axis).
    #[default]
    Bottom,
    /// Above the axis line (secondary top x-axis).
    Top,
}

/// Optional rendering extensions for [`VerticalAxis`] and [`HorizontalAxis`].
///
/// Defaults (`TickDir::In`, `AxisLabelSide::Bottom`, `color: None`) reproduce the exact legacy
/// bit-identical output of `VerticalAxis::draw` and `HorizontalAxis::draw`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AxisOptions {
    pub tick_dir: TickDir,
    pub label_side: AxisLabelSide,
    /// Optional color override applied to spine, ticks, tick labels, and rotated titles.
    pub color: Option<Color>,
}

impl AxisOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tick_dir(mut self, dir: TickDir) -> Self {
        self.tick_dir = dir;
        self
    }

    pub fn label_side(mut self, side: AxisLabelSide) -> Self {
        self.label_side = side;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn with_color(mut self, color: Option<Color>) -> Self {
        self.color = color;
        self
    }
}

/// A vertical numeric axis.
pub struct VerticalAxis<'a> {
    /// x of the axis line and its bottom and top, canvas pixels.
    pub x: f64,
    pub bottom: f64,
    pub top: f64,
    /// Canvas size in pixels (lengths are fractions of it).
    pub canvas: (f64, f64),
    pub side: Side,
    pub divisions: &'a Divisions,
    pub log: bool,
    /// Tick length as a fraction of the axis length (0.03 typically).
    pub tick_size: f64,
    pub label_size: f64,
    pub label_offset: f64,
    pub font: u16,
    /// Grid lines from the axis to this x (dotted), if any.
    pub grid_to: Option<f64>,
}

/// The length of a tick of `rank` when a major one is `major` long.
fn tick_length(major: f64, rank: u8) -> f64 {
    major * 0.5f64.powi(rank as i32)
}

/// Signed endpoints `(d0, d1)` of a tick of length `len` relative to the axis spine, given unit
/// `inward` direction (`+1.0` or `-1.0`) and [`TickDir`].
fn tick_span(dir: TickDir, inward: f64, len: f64) -> (f64, f64) {
    match dir {
        TickDir::In => (0.0, inward * len),
        TickDir::Out => (0.0, -inward * len),
        TickDir::Both => (-0.5 * inward * len, 0.5 * inward * len),
    }
}

impl VerticalAxis<'_> {
    /// The axis line, ticks (with grid lines at the major ticks) and labels.
    pub fn draw(&self, c: &mut Canvas, pad: &Pad, line: &Stroke, grid: &Stroke) {
        self.draw_with_options(c, pad, line, grid, AxisOptions::default());
    }

    /// Convenience wrapper drawing with a custom [`TickDir`].
    pub fn draw_with_tick_dir(
        &self,
        c: &mut Canvas,
        pad: &Pad,
        line: &Stroke,
        grid: &Stroke,
        tick_dir: TickDir,
    ) {
        self.draw_with_options(
            c,
            pad,
            line,
            grid,
            AxisOptions::default().tick_dir(tick_dir),
        );
    }

    /// Draw the axis line, ticks, optional grid lines, and tick labels with [`AxisOptions`]
    /// (custom [`TickDir`] and optional `color` for secondary / split-Y axes).
    pub fn draw_with_options(
        &self,
        c: &mut Canvas,
        pad: &Pad,
        line: &Stroke,
        grid: &Stroke,
        opts: AxisOptions,
    ) {
        let (w, h) = self.canvas;
        let len = self.bottom - self.top;
        // the tick length is a fraction of the axis, measured across the canvas so both axes' ticks match
        let major = self.tick_size * len / h * w;
        let inward = if self.side == Side::Left { 1.0 } else { -1.0 };
        let y_of = |at: f64| self.bottom - at * len;
        let colored_line;
        let axis_line = if let Some(col) = opts.color {
            colored_line = Stroke {
                color: col,
                width: line.width,
                dash: line.dash.clone(),
            };
            &colored_line
        } else {
            line
        };
        c.line(self.x, self.bottom, self.x, self.top, axis_line);
        // grid lines run from the far side to the axis
        for t in &self.divisions.ticks {
            let y = y_of(t.at);
            let (dx0, dx1) = tick_span(opts.tick_dir, inward, tick_length(major, t.rank));
            c.line(self.x + dx0, y, self.x + dx1, y, axis_line);
            if let (0, Some(to)) = (t.rank, self.grid_to) {
                c.line(to, y, self.x, y, grid);
            }
        }
        if self.label_size <= 0.0 {
            return;
        }
        let (m0, m1) = tick_span(opts.tick_dir, inward, major);
        let tick_clearance = match self.side {
            Side::Left => (-m0.min(m1)).max(0.0),
            Side::Right => m0.max(m1).max(0.0),
        };
        let mut gap = self.label_offset * w + tick_clearance;
        if self.log {
            gap += 0.15 * self.label_size * w;
        }
        let (x, align) = match self.side {
            Side::Left => (self.x - gap, 32),
            Side::Right => (self.x + gap, 12),
        };
        for l in &self.divisions.labels {
            let mut y = y_of(l.at);
            // Keep bottom-left y-tick labels from hanging below the x-axis line and colliding
            // with the leftmost x-tick label at the frame corner.
            if self.side == Side::Left {
                let sz = Latex::new(&l.text, 0.0, 0.0, self.label_size, self.font, align).size(pad);
                let ink_bottom = y + 0.5 * (sz.over + sz.under) + 1.0;
                let limit = self.bottom + 2.0;
                if ink_bottom > limit {
                    y -= (ink_bottom - limit).min(0.5 * sz.over);
                }
            }
            let mut ltx = Latex::new(
                &l.text,
                pixel(x),
                pixel(y),
                self.label_size,
                self.font,
                align,
            );
            if let Some(col) = opts.color {
                ltx = ltx.color(col);
            }
            ltx.draw(c, pad);
        }
    }

    /// Draw a rotated vertical axis title (90° counter-clockwise) beside this axis, honoring
    /// [`AxisOptions::color`] and [`AxisOptions::tick_dir`] while guaranteeing clearance past all
    /// rendered tick labels.
    pub fn draw_title_with_options(
        &self,
        c: &mut Canvas,
        pad: &Pad,
        title: &str,
        title_size: f64,
        title_offset: f64,
        opts: AxisOptions,
    ) {
        if title.is_empty() || title_size <= 0.0 {
            return;
        }
        let (w, h) = self.canvas;
        let len = self.bottom - self.top;
        let major = self.tick_size * len / h * w;
        let inward = if self.side == Side::Left { 1.0 } else { -1.0 };
        let (m0, m1) = tick_span(opts.tick_dir, inward, major);
        let tick_clearance = match self.side {
            Side::Left => (-m0.min(m1)).max(0.0),
            Side::Right => m0.max(m1).max(0.0),
        };
        let mut gap = self.label_offset * w + tick_clearance;
        if self.log {
            gap += 0.15 * self.label_size * w;
        }
        let align = if self.side == Side::Left { 32 } else { 12 };
        let max_label_w = if self.label_size > 0.0 {
            self.divisions
                .labels
                .iter()
                .map(|l| {
                    Latex::new(&l.text, 0.0, 0.0, self.label_size, self.font, align)
                        .size(pad)
                        .width
                })
                .fold(0.0f64, f64::max)
        } else {
            0.0
        };
        let title_sz = Latex::new(title, 0.0, 0.0, title_size, self.font, 22).size(pad);
        let min_dx = gap + max_label_w + 0.5 * title_sz.height() + 8.0;
        let req_dx = if title_offset > 0.0 {
            1.6 * title_size * title_offset * w
        } else {
            0.0
        };
        let dx = req_dx.max(min_dx);
        let tx = match self.side {
            Side::Left => self.x - dx,
            Side::Right => self.x + dx,
        };
        let ty = 0.5 * (self.top + self.bottom);
        let mut ltx =
            Latex::new(title, pixel(tx), pixel(ty), title_size, self.font, 22).angle(90.0);
        if let Some(col) = opts.color {
            ltx = ltx.color(col);
        }
        ltx.draw(c, pad);
    }

    /// Convenience wrapper around [`VerticalAxis::draw_title_with_options`] with an optional color.
    pub fn draw_title(
        &self,
        c: &mut Canvas,
        pad: &Pad,
        title: &str,
        title_size: f64,
        title_offset: f64,
        color: Option<Color>,
    ) {
        self.draw_title_with_options(
            c,
            pad,
            title,
            title_size,
            title_offset,
            AxisOptions::default().with_color(color),
        );
    }
}

/// A horizontal numeric axis: ticks up into the frame and labels below, or ticks down and no labels (a frame's top
/// axis).
pub struct HorizontalAxis<'a> {
    /// y of the axis line and its left and right ends, canvas pixels.
    pub y: f64,
    pub left: f64,
    pub right: f64,
    /// The pad's width and height in pixels (tick lengths, label offsets and sizes are fractions of the pad).
    pub pad_w: f64,
    pub pad_h: f64,
    pub divisions: &'a Divisions,
    /// Tick length as a fraction of the axis length.
    pub tick_size: f64,
    /// Ticks pointing down: the top axis.
    pub down: bool,
    /// Whether labels are drawn (not on the top axis), their size, offset and font.
    pub labels: bool,
    pub label_size: f64,
    pub label_offset: f64,
    pub font: u16,
    /// Grid lines from the axis to this y (dotted), drawn at the major ticks.
    pub grid_to: Option<f64>,
}

impl HorizontalAxis<'_> {
    /// The axis line, ticks (with grid lines at the major ticks) and labels.
    pub fn draw(&self, c: &mut Canvas, pad: &Pad, line: &Stroke, grid: &Stroke) {
        self.draw_with_options(c, pad, line, grid, AxisOptions::default());
    }

    /// Convenience wrapper drawing with a custom [`TickDir`].
    pub fn draw_with_tick_dir(
        &self,
        c: &mut Canvas,
        pad: &Pad,
        line: &Stroke,
        grid: &Stroke,
        tick_dir: TickDir,
    ) {
        self.draw_with_options(
            c,
            pad,
            line,
            grid,
            AxisOptions::default().tick_dir(tick_dir),
        );
    }

    /// Draw a secondary top horizontal axis with tick labels placed cleanly above `self.y`
    /// (enables labels even when `self.labels == false`).
    pub fn draw_top_labels(&self, c: &mut Canvas, pad: &Pad, line: &Stroke, grid: &Stroke) {
        self.draw_top_labels_with_options(
            c,
            pad,
            line,
            grid,
            AxisOptions::default().label_side(AxisLabelSide::Top),
        );
    }

    /// Draw a secondary top horizontal axis with custom [`AxisOptions`] (forcing top labels on).
    pub fn draw_top_labels_with_options(
        &self,
        c: &mut Canvas,
        pad: &Pad,
        line: &Stroke,
        grid: &Stroke,
        opts: AxisOptions,
    ) {
        self.draw_inner(
            c,
            pad,
            line,
            grid,
            opts.label_side(AxisLabelSide::Top),
            true,
        );
    }

    /// Draw the axis line, ticks, optional grid lines, and tick labels with [`AxisOptions`]
    /// (custom [`TickDir`], [`AxisLabelSide::Top`] / [`AxisLabelSide::Bottom`], and optional `color`).
    pub fn draw_with_options(
        &self,
        c: &mut Canvas,
        pad: &Pad,
        line: &Stroke,
        grid: &Stroke,
        opts: AxisOptions,
    ) {
        self.draw_inner(c, pad, line, grid, opts, self.labels);
    }

    fn draw_inner(
        &self,
        c: &mut Canvas,
        pad: &Pad,
        line: &Stroke,
        grid: &Stroke,
        opts: AxisOptions,
        draw_labels: bool,
    ) {
        let len = self.right - self.left;
        let major = self.tick_size * len / self.pad_w * self.pad_h;
        let dir = if self.down { 1.0 } else { -1.0 };
        let x_of = |at: f64| self.left + at * len;
        let colored_line;
        let axis_line = if let Some(col) = opts.color {
            colored_line = Stroke {
                color: col,
                width: line.width,
                dash: line.dash.clone(),
            };
            &colored_line
        } else {
            line
        };
        c.line(self.left, self.y, self.right, self.y, axis_line);
        for t in &self.divisions.ticks {
            let x = x_of(t.at);
            let (dy0, dy1) = tick_span(opts.tick_dir, dir, tick_length(major, t.rank));
            c.line(x, self.y + dy0, x, self.y + dy1, axis_line);
            if let (0, Some(to)) = (t.rank, self.grid_to) {
                c.line(x, to, x, self.y, grid);
            }
        }
        if !draw_labels || self.label_size <= 0.0 {
            return;
        }
        let (m0, m1) = tick_span(opts.tick_dir, dir, major);
        let baseline = match opts.label_side {
            AxisLabelSide::Bottom => {
                let tick_clearance = m0.max(m1).max(0.0);
                let has_sup = self.divisions.labels.iter().any(|l| l.text.contains('^'));
                let sup_extra = if has_sup { 0.18 * self.label_size } else { 0.0 };
                pixel(
                    self.y
                        + tick_clearance
                        + (self.label_offset + sup_extra + 0.8 * self.label_size) * self.pad_h,
                )
            }
            AxisLabelSide::Top => {
                let tick_clearance = (-m0.min(m1)).max(0.0);
                let max_under = self
                    .divisions
                    .labels
                    .iter()
                    .map(|l| {
                        Latex::new(&l.text, 0.0, 0.0, self.label_size, self.font, 21)
                            .size(pad)
                            .under
                    })
                    .fold(0.0f64, f64::max);
                pixel(self.y - tick_clearance - self.label_offset * self.pad_h - max_under - 2.0)
            }
        };
        for l in &self.divisions.labels {
            let mut ltx = Latex::new(
                &l.text,
                pixel(x_of(l.at)),
                baseline,
                self.label_size,
                self.font,
                21,
            );
            if let Some(col) = opts.color {
                ltx = ltx.color(col);
            }
            ltx.draw(c, pad);
        }
    }
}

/// Normalize an angle in degrees to `(-180, 180]`.
fn normalize_angle(deg: f64) -> f64 {
    let mut a = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if a <= -180.0 {
        a += 360.0;
    }
    a
}

/// Exact vertical `(min_sy, max_sy)` ink extent relative to anchor `ay` for a [`Latex`] formula of
/// `sz` drawn with `align` and counter-clockwise rotation `angle_deg`.
fn rotated_y_bounds(sz: FormSize, align: u8, angle_deg: f64) -> (f64, f64) {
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
    let rad = angle_deg.to_radians();
    let (s, c) = (rad.sin(), rad.cos());
    let xs = [dx, dx + sz.width];
    let ys = [dy - sz.over, dy + sz.under];
    let mut min_sy = f64::INFINITY;
    let mut max_sy = f64::NEG_INFINITY;
    for lx in xs {
        for ly in ys {
            let sy = -lx * s + ly * c;
            min_sy = min_sy.min(sy);
            max_sy = max_sy.max(sy);
        }
    }
    (min_sy, max_sy)
}

/// A categorical horizontal axis drawing `N` equal-width bins across `[x0, x1]` at baseline `y`,
/// with TLatex labels at arbitrary rotation angles (`0°`, `-45°`, `45°`, `-90°`, `90°`, ...),
/// automatic font shrinking for dense bin counts, and configurable bin-edge / bin-center ticks.
#[derive(Debug, Clone, PartialEq)]
pub struct CategoricalAxis {
    /// Left and right x-coordinates of the axis span in canvas pixels.
    pub x0: f64,
    pub x1: f64,
    /// Baseline y-coordinate in canvas pixels.
    pub y: f64,
    /// Categorical bin labels (supports full ROOT TLatex markup).
    pub labels: Vec<String>,
    /// Label rotation in degrees counter-clockwise (`0.0`, `-45.0`, `45.0`, `-90.0`, `90.0`, etc.).
    pub angle: f64,
    /// Base label text size as a fraction of `pad.height`.
    pub label_size: f64,
    /// Automatically reduce label size when dense bin counts (e.g. 30–50 bins) would overlap.
    pub auto_shrink: bool,
    /// Tick length in canvas pixels.
    pub tick_len: f64,
    /// Tick direction relative to the frame interior (`In` = upward, `Out` = downward, `Both` = straddling).
    pub tick_dir: TickDir,
    /// Draw ticks at bin boundaries (`0..=N`). When `false`, ticks are drawn at bin centers.
    pub show_bin_edges: bool,
    /// Also draw shorter ticks at bin centers when `show_bin_edges` is `true`.
    pub show_bin_centers: bool,
    /// Gap in canvas pixels between the axis line (or outward tick tip) and the top of label ink.
    pub label_gap: f64,
    /// ROOT font code (default `42`).
    pub font: u16,
    /// Axis, tick, and label colour (default `Color::BLACK`).
    pub color: Color,
    /// Stroke width multiplier in `Canvas::line_unit()` (default `1.0`).
    pub line_width: f64,
}

impl CategoricalAxis {
    /// Create a categorical axis across `[x0, x1]` at baseline `y` with sensible publication defaults.
    pub fn new(x0: f64, x1: f64, y: f64, labels: Vec<String>) -> Self {
        Self {
            x0,
            x1,
            y,
            labels,
            angle: 0.0,
            label_size: 0.034,
            auto_shrink: true,
            tick_len: 8.0,
            tick_dir: TickDir::In,
            show_bin_edges: true,
            show_bin_centers: false,
            label_gap: 6.0,
            font: 42,
            color: Color::BLACK,
            line_width: 1.0,
        }
    }

    pub fn angle(mut self, angle: f64) -> Self {
        self.angle = angle;
        self
    }

    pub fn label_size(mut self, size: f64) -> Self {
        self.label_size = size;
        self
    }

    pub fn auto_shrink(mut self, enabled: bool) -> Self {
        self.auto_shrink = enabled;
        self
    }

    pub fn tick_len(mut self, len: f64) -> Self {
        self.tick_len = len;
        self
    }

    pub fn tick_dir(mut self, dir: TickDir) -> Self {
        self.tick_dir = dir;
        self
    }

    pub fn show_bin_edges(mut self, show: bool) -> Self {
        self.show_bin_edges = show;
        self
    }

    pub fn show_bin_centers(mut self, show: bool) -> Self {
        self.show_bin_centers = show;
        self
    }

    pub fn label_gap(mut self, gap: f64) -> Self {
        self.label_gap = gap;
        self
    }

    pub fn font(mut self, font: u16) -> Self {
        self.font = font;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub fn line_width(mut self, width: f64) -> Self {
        self.line_width = width;
        self
    }

    fn label_align(&self) -> (f64, u8) {
        let ang = normalize_angle(self.angle);
        if ang.abs() < 1e-3 {
            (0.0, 21)
        } else if ang > 0.0 {
            (ang, 32)
        } else {
            (ang, 12)
        }
    }

    fn outward_tick_clearance(&self) -> f64 {
        if self.tick_len <= 0.0 {
            return 0.0;
        }
        let (dy0, dy1) = tick_span(self.tick_dir, -1.0, self.tick_len);
        dy0.max(dy1).max(0.0)
    }

    /// Resolved label text size after applying [`Self::auto_shrink`] for dense bin counts.
    pub fn effective_label_size(&self, pad: Pad) -> f64 {
        if self.label_size <= 0.0 || self.labels.is_empty() {
            return self.label_size.max(0.0);
        }
        if !self.auto_shrink {
            return self.label_size;
        }
        let n = self.labels.len();
        let span = (self.x1 - self.x0).abs();
        if span <= 1.0 {
            return self.label_size;
        }
        let bin_w = span / n as f64;
        let (ang, align) = self.label_align();
        let floor = (self.label_size * 0.42).max(0.012);
        let mut size = self.label_size;

        if ang.abs() < 15.0 {
            let max_w = self
                .labels
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| {
                    Latex::new(s, 0.0, 0.0, size, self.font, align)
                        .size(&pad)
                        .width
                })
                .fold(0.0f64, f64::max);
            let avail = 0.90 * bin_w;
            if max_w > avail && max_w > 0.0 {
                size = (size * (avail / max_w)).max(floor);
            }
        } else {
            let sin_a = ang.to_radians().sin().abs().max(0.25);
            let pitch = bin_w * sin_a;
            let max_h = self
                .labels
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| {
                    Latex::new(s, 0.0, 0.0, size, self.font, align)
                        .size(&pad)
                        .height()
                })
                .fold(0.0f64, f64::max);
            let avail_h = 0.84 * pitch;
            if max_h > avail_h && max_h > 0.0 {
                size = (size * (avail_h / max_h)).max(floor);
            } else if n >= 30 {
                // Gentle density taper for 30–50+ bins even on wide canvases
                let factor = (30.0 / n as f64).powf(0.35).clamp(0.62, 1.0);
                size = (size * factor).max(floor);
            }
        }
        size
    }

    fn vertical_metrics(&self, pad: Pad) -> (f64, f64, f64) {
        let size = self.effective_label_size(pad);
        if size <= 0.0 || self.labels.is_empty() {
            return (size, 0.0, 0.0);
        }
        let (ang, align) = self.label_align();
        let mut shared_min_sy = f64::INFINITY;
        let mut max_sy = f64::NEG_INFINITY;
        for lbl in &self.labels {
            if lbl.is_empty() {
                continue;
            }
            let sz = Latex::new(lbl, 0.0, 0.0, size, self.font, align).size(&pad);
            let (lo, hi) = rotated_y_bounds(sz, align, ang);
            shared_min_sy = shared_min_sy.min(lo);
            max_sy = max_sy.max(hi);
        }
        if !shared_min_sy.is_finite() || !max_sy.is_finite() {
            return (size, 0.0, 0.0);
        }
        (size, shared_min_sy, (max_sy - shared_min_sy).max(0.0))
    }

    /// Exact vertical space in canvas pixels needed below `self.y` so rotated labels and any
    /// outward ticks never clip the bottom margin (includes a 6 px breathing pad below the lowest ink).
    pub fn needed_bottom_margin(&self, pad: Pad) -> f64 {
        let tick_clear = self.outward_tick_clearance();
        let (_, _, ink_span) = self.vertical_metrics(pad);
        if ink_span <= 0.0 {
            return tick_clear;
        }
        tick_clear + self.label_gap + ink_span + 6.0
    }

    /// Draw the baseline axis line, bin-edge and/or bin-center ticks, and rotated TLatex labels.
    pub fn draw(&self, c: &mut Canvas, pad: Pad) {
        let n = self.labels.len();
        if self.line_width > 0.0 {
            let pen = Stroke::solid(self.color, self.line_width * c.line_unit());
            c.line(self.x0, self.y, self.x1, self.y, &pen);
            if n > 0 && self.tick_len > 0.0 {
                let bin_w = (self.x1 - self.x0) / n as f64;
                let (dy0, dy1) = tick_span(self.tick_dir, -1.0, self.tick_len);
                if self.show_bin_edges {
                    for k in 0..=n {
                        let x = self.x0 + k as f64 * bin_w;
                        c.line(x, self.y + dy0, x, self.y + dy1, &pen);
                    }
                    if self.show_bin_centers {
                        let (cy0, cy1) = tick_span(self.tick_dir, -1.0, 0.55 * self.tick_len);
                        for k in 0..n {
                            let x = self.x0 + (k as f64 + 0.5) * bin_w;
                            c.line(x, self.y + cy0, x, self.y + cy1, &pen);
                        }
                    }
                } else {
                    for k in 0..n {
                        let x = self.x0 + (k as f64 + 0.5) * bin_w;
                        c.line(x, self.y + dy0, x, self.y + dy1, &pen);
                    }
                }
            }
        }
        if n == 0 {
            return;
        }
        let (size, shared_min_sy, ink_span) = self.vertical_metrics(pad);
        if size <= 0.0 || ink_span <= 0.0 {
            return;
        }
        let (ang, align) = self.label_align();
        let bin_w = (self.x1 - self.x0) / n as f64;
        let y_top = self.y + self.outward_tick_clearance() + self.label_gap;
        let anchor_y = pixel(y_top - shared_min_sy);
        for (k, lbl) in self.labels.iter().enumerate() {
            if lbl.is_empty() {
                continue;
            }
            let cx = pixel(self.x0 + (k as f64 + 0.5) * bin_w);
            let mut ltx = Latex::new(lbl, cx, anchor_y, size, self.font, align).color(self.color);
            if ang.abs() > 1e-6 {
                ltx = ltx.angle(ang);
            }
            ltx.draw(c, &pad);
        }
    }
}

/// One tier of horizontal grouping brackets drawn beneath a categorical x-axis.
#[derive(Debug, Clone, PartialEq)]
pub struct BracketTierSpec {
    /// Caption drawn to the left of the frame (e.g. `"p_{T}^{miss} [GeV]"` or `"Category"`).
    /// Left empty when no side caption is needed.
    pub caption: String,
    /// Bracket spans `(lo, hi, label)` using **1-based inclusive** bin indices `1 <= lo <= hi <= n_bins`.
    pub brackets: Vec<(usize, usize, String)>,
}

impl BracketTierSpec {
    pub fn new(caption: impl Into<String>, brackets: Vec<(usize, usize, String)>) -> Self {
        Self {
            caption: caption.into(),
            brackets,
        }
    }
}

struct TierGeometry {
    hook_h: f64,
    text_gap: f64,
    text_h: f64,
    tier_gap: f64,
}

impl TierGeometry {
    fn for_tier(tier: &BracketTierSpec, font_size: f64, font: u16, pad: Pad) -> Self {
        let em = (font_size * pad.height).max(8.0);
        let hook_h = (0.28 * em).clamp(4.0, 9.0);
        let text_gap = (0.18 * em).clamp(3.0, 6.0);
        let tier_gap = (0.30 * em).clamp(5.0, 10.0);
        let mut text_h = (em * 1.08).max(12.0);
        if !tier.caption.is_empty() {
            let h = Latex::new(&tier.caption, 0.0, 0.0, font_size, font, 32)
                .size(&pad)
                .height();
            text_h = text_h.max(h);
        }
        for (_, _, lbl) in &tier.brackets {
            if !lbl.is_empty() {
                let h = Latex::new(lbl, 0.0, 0.0, font_size, font, 22)
                    .size(&pad)
                    .height();
                text_h = text_h.max(h);
            }
        }
        Self {
            hook_h,
            text_gap,
            text_h,
            tier_gap,
        }
    }

    fn total_height(&self) -> f64 {
        self.hook_h + self.text_gap + self.text_h + self.tier_gap
    }
}

/// Exact vertical space in canvas pixels required by `tiers` rendered with `font_size` and `font`.
pub fn bracket_tiers_height_with_font(
    tiers: &[BracketTierSpec],
    font_size: f64,
    font: u16,
    pad: Pad,
) -> f64 {
    if tiers.is_empty() || font_size <= 0.0 {
        return 0.0;
    }
    tiers
        .iter()
        .map(|t| TierGeometry::for_tier(t, font_size, font, pad).total_height())
        .sum()
}

/// Exact vertical space in canvas pixels required by `tiers` rendered with default font `42`.
pub fn bracket_tiers_height(tiers: &[BracketTierSpec], font_size: f64, pad: Pad) -> f64 {
    bracket_tiers_height_with_font(tiers, font_size, 42, pad)
}

/// Draw generic multi-tier horizontal square brackets beneath `[x0, x1]` for `n_bins` equal bins,
/// starting at canvas y-coordinate `y_start`, with centered bracket labels and left-edge-safe tier
/// captions (`x >= 4.0`, auto-shrinking cleanly instead of clipping).
///
/// Returns the bottom y-coordinate (`y_start + bracket_tiers_height_with_font(...)`).
#[allow(clippy::too_many_arguments)]
pub fn draw_bracket_tiers_styled(
    c: &mut Canvas,
    x0: f64,
    x1: f64,
    n_bins: usize,
    tiers: &[BracketTierSpec],
    y_start: f64,
    font_size: f64,
    font: u16,
    bracket_color: Color,
    text_color: Color,
    pad: Pad,
) -> f64 {
    if tiers.is_empty() || n_bins == 0 || font_size <= 0.0 {
        return y_start;
    }
    let bin_w = (x1 - x0) / n_bins as f64;
    let inset = (0.08 * bin_w).clamp(2.0, 5.0);
    let pen = Stroke::solid(bracket_color, 1.0 * c.line_unit());
    let mut cur_y = y_start;

    for tier in tiers {
        let geom = TierGeometry::for_tier(tier, font_size, font, pad);
        let bar_y = cur_y + geom.hook_h;
        let label_cy = bar_y + geom.text_gap + 0.5 * geom.text_h;

        for &(lo, hi, ref label) in &tier.brackets {
            if lo == 0 || hi < lo || lo > n_bins {
                continue;
            }
            let hi_c = hi.min(n_bins);
            let mut bx0 = x0 + (lo - 1) as f64 * bin_w + inset;
            let mut bx1 = x0 + hi_c as f64 * bin_w - inset;
            if bx1 <= bx0 + 1.0 {
                bx0 = x0 + (lo - 1) as f64 * bin_w + 1.0;
                bx1 = x0 + hi_c as f64 * bin_w - 1.0;
            }
            if bx1 > bx0 {
                c.line(bx0, bar_y, bx1, bar_y, &pen);
                c.line(bx0, bar_y, bx0, bar_y - geom.hook_h, &pen);
                c.line(bx1, bar_y, bx1, bar_y - geom.hook_h, &pen);
            }
            if !label.is_empty() {
                let span_w = (bx1 - bx0).max(8.0);
                let mut draw_size = font_size;
                let tw = Latex::new(label, 0.0, 0.0, draw_size, font, 22)
                    .size(&pad)
                    .width;
                if tw > span_w + 2.0 && tw > 0.0 {
                    draw_size = (draw_size * (span_w / tw)).max(font_size * 0.55).max(0.012);
                }
                let xc = pixel(0.5 * (bx0 + bx1));
                Latex::new(label, xc, pixel(label_cy), draw_size, font, 22)
                    .color(text_color)
                    .draw(c, &pad);
            }
        }

        if !tier.caption.is_empty() {
            let anchor_x = pixel((x0 - 10.0).max(4.0));
            let avail = (anchor_x - 4.0).max(16.0);
            let mut cap_size = font_size;
            let tw = Latex::new(&tier.caption, 0.0, 0.0, cap_size, font, 32)
                .size(&pad)
                .width;
            if tw > avail && tw > 0.0 {
                cap_size = (cap_size * (avail / tw)).max(0.014);
            }
            let final_w = Latex::new(&tier.caption, 0.0, 0.0, cap_size, font, 32)
                .size(&pad)
                .width;
            let draw_x = if anchor_x - final_w < 4.0 {
                pixel(4.0 + final_w)
            } else {
                anchor_x
            };
            Latex::new(&tier.caption, draw_x, pixel(label_cy), cap_size, font, 32)
                .color(text_color)
                .draw(c, &pad);
        }

        cur_y += geom.total_height();
    }
    cur_y
}

/// Draw generic multi-tier horizontal square brackets beneath `[x0, x1]` for `n_bins` bins with
/// standard ROOT/CMS/ATLAS styling (font `42`, dark grey brackets, black labels and left-safe captions).
#[allow(clippy::too_many_arguments)]
pub fn draw_bracket_tiers(
    c: &mut Canvas,
    x0: f64,
    x1: f64,
    n_bins: usize,
    tiers: &[BracketTierSpec],
    y_start: f64,
    font_size: f64,
    pad: Pad,
) -> f64 {
    draw_bracket_tiers_styled(
        c,
        x0,
        x1,
        n_bins,
        tiers,
        y_start,
        font_size,
        42,
        Color(0.35, 0.35, 0.35),
        Color::BLACK,
        pad,
    )
}

/// The whole pixel a text is anchored at: the one at or below `v`, counting values a hair under a whole number as
/// that number.
pub fn pixel(v: f64) -> f64 {
    (v + 5e-5).floor()
}

/// The text of a number as C's `printf("%.<prec>g")` writes it.
pub fn format_g(v: f64, prec: usize) -> String {
    // no number has more digits than this, and trailing zeros are dropped
    let p = prec.clamp(1, 1100);
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".into()
        } else if v > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    // the exponent after rounding to p significant digits
    let e = format!("{:.*e}", p - 1, v);
    let (mantissa, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let x: i32 = exp.parse().unwrap_or(0);
    let strip = |s: String| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    if x < -4 || x >= p as i32 {
        let m = strip(mantissa.to_string());
        format!("{m}e{}{:02}", if x < 0 { '-' } else { '+' }, x.abs())
    } else {
        let decimals = (p as i32 - 1 - x).max(0) as usize;
        strip(format!("{v:.decimals$}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(d: &Divisions) -> Vec<&str> {
        d.labels.iter().map(|l| l.text.as_str()).collect()
    }

    fn ranks(d: &Divisions) -> [usize; 3] {
        let mut n = [0; 3];
        for t in &d.ticks {
            n[t.rank as usize] += 1;
        }
        n
    }

    #[test]
    fn nice_steps() {
        assert_eq!(optimize(0.0, 5.0, 10), (0.0, 5.0, 10, 0.5));
        assert_eq!(optimize(0.37, 1.83, 5), (0.5, 1.5, 2, 0.5));
        assert_eq!(optimize(1.0, 1000.0, 8), (200.0, 1000.0, 4, 200.0));
        let (lo, hi, n, step) = optimize(-0.13, 0.42, 4);
        assert_eq!((lo, n, step), (0.0, 2, 0.2));
        assert!((hi - 0.4).abs() < 1e-12);
        // reversed and empty ranges
        assert_eq!(optimize(5.0, 0.0, 10), (0.0, 5.0, 10, 0.5));
        assert_eq!(optimize(2.0, 2.0, 10).3, 0.1);
        // half the wanted steps is fine: 0..55 in tens, not fives
        assert_eq!(optimize(0.0, 55.0, 10), (0.0, 50.0, 5, 10.0));
        // half the wanted steps covering the range: the next smaller step (ROOT's choices, probed)
        let (_, hi, n, step) = optimize(0.0, 2.447, 10);
        assert_eq!((n, step), (12, 0.2));
        assert!((hi - 2.4).abs() < 1e-12);
        assert_eq!(optimize(0.0, 2.5, 10).3, 0.5);
        assert_eq!(optimize(0.0, 2.0257, 10).3, 0.2);
        assert_eq!(optimize(-8.4e-5, 2.0257, 10).3, 0.5);
        assert_eq!(optimize(0.3, 2.499, 10).3, 0.2);
        assert_eq!(optimize(0.3, 2.5, 10).3, 0.5);
        assert_eq!(optimize(0.0, 1.001, 10).3, 0.2);
        assert_eq!(optimize(0.0, 24.47, 10).3, 2.0);
        assert_eq!(optimize(0.0, 25.0, 10).3, 5.0);
        assert_eq!(optimize(0.0, 2.447, 5).3, 0.5);
        // nothing inside: the enclosing multiples
        let (lo, hi, n, _) = optimize(0.12, 0.13, 2);
        assert!(lo <= 0.12 && hi >= 0.13 && n >= 1);
    }

    #[test]
    fn linear_labels_and_ticks() {
        // the significance figure's y axis
        let d = linear(0.0, 5.0, 510);
        assert_eq!(
            texts(&d),
            ["0", "0.5", "1", "1.5", "2", "2.5", "3", "3.5", "4", "4.5", "5"]
        );
        assert_eq!(ranks(&d), [11, 40, 0]);
        assert_eq!((d.low, d.high, d.exponent), (0.0, 5.0, 0));
        // a colour scale, no secondary ticks
        let d = linear(0.00846, 0.1321, 10);
        assert_eq!(texts(&d), ["0.02", "0.04", "0.06", "0.08", "0.1", "0.12"]);
        assert_eq!(ranks(&d), [6, 0, 0]);
        assert!((d.labels[0].at - 0.0933).abs() < 1e-4);
        // negative values get a real minus sign
        let d = linear(-0.5, 1.0, 510);
        assert_eq!(texts(&d)[..3], ["#minus0.4", "#minus0.2", "0"]);
        assert_eq!(ranks(&d)[0], 8);
        // the impacts axes
        let d = linear(-2.9, 2.9, 506);
        assert_eq!(texts(&d), ["#minus2", "#minus1", "0", "1", "2"]);
        assert_eq!(ranks(&d), [5, 24, 0]);
        assert_eq!(texts(&linear(-3.9, 3.9, 505)), ["#minus2", "0", "2"]);
        // a range a hair longer than ten steps of 50 gets steps of 100 (the limits figures' x axis)
        assert_eq!(
            texts(&linear(0.0, 501.0, 510)),
            ["0", "100", "200", "300", "400", "500"]
        );
        assert_eq!(texts(&linear(21.0, 498.0, 510))[0], "50");
        assert_eq!(
            texts(&linear(3.0, 150.0, 510)),
            ["20", "40", "60", "80", "100", "120", "140"]
        );
        // steps split into round parts: 0.5 in quarters, 0.2 in quarters, 1 in fifths
        assert_eq!(ranks(&linear(0.0, 2.0, 405)), [5, 4, 0]);
        assert_eq!(ranks(&linear(0.6, 1.4, 505)), [5, 12, 0]);
        assert_eq!(ranks(&linear(100.0, 500.0, 510)), [9, 32, 0]);
        assert_eq!(texts(&linear(0.0025, 0.0041, 510))[0], "0.0026");
        assert_eq!(texts(&linear(0.0, 0.0, 510)).len(), 0);
        assert_eq!(texts(&linear(0.0, 1.0, 1)).len(), 0);
    }

    #[test]
    fn powers_of_ten_factored_out() {
        let d = linear(0.0, 0.00012, 510);
        assert_eq!(
            texts(&d),
            ["0", "0.02", "0.04", "0.06", "0.08", "0.1", "0.12"]
        );
        assert_eq!(d.exponent, -3);
        let d = linear(0.0, 250000.0, 510);
        assert_eq!(texts(&d), ["0", "50", "100", "150", "200", "250"]);
        assert_eq!(d.exponent, 3);
        let d = linear(0.0, 1e-7, 510);
        assert_eq!((texts(&d)[1], d.exponent), ("0.01", -6));
    }

    #[test]
    fn three_levels_of_ticks() {
        // 10 labelled steps of 1, each in 2, each in 5
        let d = linear(0.0, 10.0, 50210);
        assert_eq!(ranks(&d), [11, 10, 80]);
    }

    #[test]
    fn label_axis_ticks() {
        assert_eq!(label_ticks(24).len(), 25);
        assert!(label_ticks(24).iter().all(|t| t.rank == 0));
        assert_eq!(label_ticks(144).len(), 45);
        let t = label_ticks(250);
        assert_eq!(t.len(), 101);
        assert_eq!(t.iter().filter(|t| t.rank == 0).count(), 51);
        assert_eq!(label_ticks(200).len(), 201);
    }

    #[test]
    fn log_decades() {
        let d = log(0.206, 205.9, 10, 0.77);
        assert_eq!(texts(&d), ["1", "10", "10^{2}"]);
        assert_eq!(ranks(&d), [3, 24, 0]);
        assert!((d.labels[0].at - 0.2287).abs() < 1e-4);
        let d = log(0.0206, 2.0, 10, 0.77);
        assert_eq!(texts(&d), ["10^{#minus1}", "1"]);
        assert_eq!(ranks(&d), [2, 16, 0]);
        assert_eq!(ranks(&log(0.003, 0.7, 10, 0.77)), [2, 21, 0]);
        assert_eq!(ranks(&log(12.0, 40000.0, 10, 0.77)), [3, 27, 0]);
        let d = log(1.0, 1e5, 10, 0.77);
        assert_eq!(
            texts(&d),
            ["1", "10", "10^{2}", "10^{3}", "10^{4}", "10^{5}"]
        );
        // many decades: every other labelled, 5x ticks only
        let d = log(1.0, 1e30, 10, 0.77);
        assert_eq!(texts(&d).len(), 11);
        assert_eq!(ranks(&d)[1], 30);
        assert!(log(0.0, 1.0, 10, 0.77).ticks.is_empty());
    }

    #[test]
    fn drawing() {
        let d = linear(0.0, 500.0, 510);
        let mut c = Canvas::new(696.0, 572.0, 0.8);
        let pad = Pad {
            height: 572.0,
            ttf_height: 572.0,
        };
        let line = Stroke::solid(super::super::canvas::Color::BLACK, 1.0);
        VerticalAxis {
            x: 100.0,
            bottom: 500.0,
            top: 54.0,
            canvas: (696.0, 572.0),
            side: Side::Left,
            divisions: &d,
            log: false,
            tick_size: 0.03,
            label_size: 0.045,
            label_offset: 0.005,
            font: 42,
            grid_to: Some(600.0),
        }
        .draw(&mut c, &pad, &line, &line);
        let svg = c.svg();
        // the axis, the ticks and a grid line at each major one
        assert_eq!(
            svg.matches("<line").count(),
            1 + d.ticks.len() + d.labels.len()
        );
        assert!(
            svg.contains("x2=\"116.2"),
            "a 0.03 tick on a 446 px axis is about 16 px"
        );
        assert_eq!(svg.matches("<text").count(), d.labels.len());
    }

    #[test]
    fn origin_y_tick_clears_bottom_x_tick() {
        let yd = linear(0.0, 500.0, 510);
        let xd = linear(200.0, 1200.0, 510);
        let mut c = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let pad = Pad {
            height: 700.0,
            ttf_height: 700.0,
        };
        let line = Stroke::solid(super::super::canvas::Color::BLACK, 1.0);
        let bottom = 605.0;
        VerticalAxis {
            x: 126.0,
            bottom,
            top: 60.0,
            canvas: (900.0, 700.0),
            side: Side::Left,
            divisions: &yd,
            log: false,
            tick_size: 0.025,
            label_size: 0.038,
            label_offset: 0.008,
            font: 42,
            grid_to: None,
        }
        .draw(&mut c, &pad, &line, &line);
        HorizontalAxis {
            y: bottom,
            left: 126.0,
            right: 860.0,
            pad_w: 900.0,
            pad_h: 700.0,
            divisions: &xd,
            tick_size: 0.025,
            down: false,
            labels: true,
            label_size: 0.038,
            label_offset: 0.008,
            font: 42,
            grid_to: None,
        }
        .draw(&mut c, &pad, &line, &line);
        let svg = c.svg();
        // Extract y baseline of the bottom-most y-tick ("0") and the leftmost x-tick ("200", drawn last)
        let find_y = |label: &str, last: bool| -> f64 {
            let needle = format!(">{label}</text>");
            let ln = if last {
                svg.lines()
                    .rfind(|l| l.contains(&needle))
                    .expect("label present")
            } else {
                svg.lines()
                    .find(|l| l.contains(&needle))
                    .expect("label present")
            };
            let ys = ln.split("y=\"").nth(1).unwrap().split('"').next().unwrap();
            ys.parse::<f64>().unwrap()
        };
        let y_zero_baseline = find_y("0", false);
        let x_200_baseline = find_y("200", true);
        let ascent = Latex::new("200", 0.0, 0.0, 0.038, 42, 21).size(&pad).over;
        let x_200_top = x_200_baseline - ascent;
        assert!(
            y_zero_baseline <= bottom + 3.0 && y_zero_baseline + 3.0 < x_200_top,
            "origin y-tick baseline {y_zero_baseline} should sit clearly above x-tick top {x_200_top} (bottom={bottom})"
        );
    }

    #[test]
    fn printf_g() {
        assert_eq!(format_g(0.0139969, 2), "0.014");
        assert_eq!(format_g(110.4, 3), "110");
        assert_eq!(format_g(1.0, 3), "1");
        assert_eq!(format_g(4.9e-5, 2), "4.9e-05");
        assert_eq!(format_g(0.00004949, 2), "4.9e-05");
        assert_eq!(format_g(-0.13, 2), "-0.13");
        assert_eq!(format_g(1234.0, 3), "1.23e+03");
        assert_eq!(format_g(0.0, 2), "0");
        assert_eq!(format_g(0.0999, 2), "0.1");
        assert_eq!(format_g(99.96, 3), "100");
        assert_eq!(format_g(999.6, 3), "1e+03");
    }

    #[test]
    fn tick_dir_secondary_axes_and_bit_identical_defaults() {
        let d = linear(0.0, 100.0, 505);
        let pad = Pad {
            height: 700.0,
            ttf_height: 700.0,
        };
        let line = Stroke::solid(Color::BLACK, 1.0);

        // VerticalAxis::draw vs AxisOptions::default() must be byte-identical
        let va = VerticalAxis {
            x: 120.0,
            bottom: 600.0,
            top: 80.0,
            canvas: (900.0, 700.0),
            side: Side::Left,
            divisions: &d,
            log: false,
            tick_size: 0.025,
            label_size: 0.036,
            label_offset: 0.008,
            font: 42,
            grid_to: None,
        };
        let mut c1 = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let mut c2 = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        va.draw(&mut c1, &pad, &line, &line);
        va.draw_with_options(&mut c2, &pad, &line, &line, AxisOptions::default());
        assert_eq!(c1.svg(), c2.svg());

        // TickDir::Out flips left ticks leftward (x2 < 120) and TickDir::Both straddles x=120
        let mut c_out = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        va.draw_with_tick_dir(&mut c_out, &pad, &line, &line, TickDir::Out);
        let svg_out = c_out.svg();
        assert!(
            svg_out.contains("x1=\"120.0000\"") && svg_out.contains("x2=\"103."),
            "outward tick: {svg_out}"
        );

        let mut c_both = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        va.draw_with_tick_dir(&mut c_both, &pad, &line, &line, TickDir::Both);
        let svg_both = c_both.svg();
        assert!(
            svg_both.contains("x1=\"111.") && svg_both.contains("x2=\"128."),
            "straddling tick: {svg_both}"
        );

        // Right secondary Y-axis with color override colors spine, ticks, labels, and rotated title
        let va_right = VerticalAxis {
            side: Side::Right,
            x: 780.0,
            ..va
        };
        let red = Color::hex("#c01c28").unwrap();
        let opts = AxisOptions::new().color(red);
        let mut c_r = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        va_right.draw_with_options(&mut c_r, &pad, &line, &line, opts);
        va_right.draw_title_with_options(&mut c_r, &pad, "Efficiency [%]", 0.04, 1.4, opts);
        let svg_r = c_r.svg();
        assert!(
            svg_r.contains("stroke=\"#c01c28\""),
            "colored spine/ticks missing"
        );
        assert!(
            svg_r.contains("fill=\"#c01c28\""),
            "colored labels/title missing"
        );
        assert!(svg_r.contains("Efficiency [%]"), "right title missing");

        // HorizontalAxis::draw vs default options byte-identical, and draw_top_labels places labels above y
        let ha = HorizontalAxis {
            y: 100.0,
            left: 120.0,
            right: 780.0,
            pad_w: 900.0,
            pad_h: 700.0,
            divisions: &d,
            tick_size: 0.025,
            down: true,
            labels: false,
            label_size: 0.036,
            label_offset: 0.008,
            font: 42,
            grid_to: None,
        };
        let mut h1 = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let mut h2 = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        ha.draw(&mut h1, &pad, &line, &line);
        ha.draw_with_options(&mut h2, &pad, &line, &line, AxisOptions::default());
        assert_eq!(h1.svg(), h2.svg());

        let mut h_top = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        ha.draw_top_labels(&mut h_top, &pad, &line, &line);
        let svg_top = h_top.svg();
        assert_eq!(svg_top.matches("<text").count(), d.labels.len());
        let first_text = svg_top.lines().find(|l| l.contains("<text")).unwrap();
        let ty: f64 = first_text
            .split("y=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            ty < 96.0,
            "top axis label y={ty} must sit cleanly above y=100"
        );
    }

    #[test]
    fn categorical_axis_rotation_auto_shrink_and_margin() {
        let pad = Pad {
            height: 700.0,
            ttf_height: 700.0,
        };
        let labels: Vec<String> = vec![
            "SR_{0b}".into(),
            "SR_{1b}".into(),
            "CR_{t#bar{t}}".into(),
            "VR_{W+jets}".into(),
            "VR_{Z+jets}".into(),
        ];

        let ax0 = CategoricalAxis::new(120.0, 820.0, 500.0, labels.clone()).angle(0.0);
        let ax45 = CategoricalAxis::new(120.0, 820.0, 500.0, labels.clone()).angle(-45.0);
        let ax90 = CategoricalAxis::new(120.0, 820.0, 500.0, labels.clone()).angle(-90.0);

        let m0 = ax0.needed_bottom_margin(pad);
        let m45 = ax45.needed_bottom_margin(pad);
        let m90 = ax90.needed_bottom_margin(pad);
        assert!(
            m0 > 20.0 && m45 > m0 && m90 > m45,
            "margins should grow with rotation: m0={m0}, m45={m45}, m90={m90}"
        );

        // Dense 45-bin categorical axis auto-shrinks cleanly
        let dense_labels: Vec<String> = (1..=45).map(|i| format!("SR_{{{i}}}")).collect();
        let dense_auto = CategoricalAxis::new(100.0, 860.0, 500.0, dense_labels.clone())
            .angle(-90.0)
            .auto_shrink(true);
        let dense_fixed = CategoricalAxis::new(100.0, 860.0, 500.0, dense_labels)
            .angle(-90.0)
            .auto_shrink(false);
        assert!(
            dense_auto.effective_label_size(pad) < dense_fixed.effective_label_size(pad),
            "45 bins should auto-shrink: {} vs {}",
            dense_auto.effective_label_size(pad),
            dense_fixed.effective_label_size(pad)
        );

        // Edge + center ticks draw cleanly
        let mut c = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        ax45.clone()
            .show_bin_edges(true)
            .show_bin_centers(true)
            .draw(&mut c, pad);
        let svg = c.svg();
        // 1 spine + (N+1)=6 edge ticks + N=5 center ticks = 12 axis lines (+ possible bar line inside t#bar{t})
        assert!(svg.matches("<line").count() >= 1 + 6 + 5);
        assert!(
            svg.contains("rotate(45.0000"),
            "expected -45° CW rotation in SVG"
        );
    }

    #[test]
    fn bracket_tiers_height_and_left_edge_safety() {
        let pad = Pad {
            height: 700.0,
            ttf_height: 700.0,
        };
        let tiers = vec![
            BracketTierSpec::new(
                "p_{T}^{miss} [GeV]",
                vec![
                    (1, 2, "[250, 400]".into()),
                    (3, 4, "[400, 600]".into()),
                    (5, 6, "> 600".into()),
                ],
            ),
            BracketTierSpec::new(
                "Region Category (Very Long Caption)",
                vec![(1, 4, "Signal Regions".into()), (5, 6, "High-MET".into())],
            ),
        ];
        let h = bracket_tiers_height(&tiers, 0.028, pad);
        assert!(h > 40.0, "expected positive two-tier height, got {h}");

        let mut c = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        // Deliberately tight left margin x0 = 90.0 to force caption auto-shrink + x >= 4.0 clamp
        let end_y = draw_bracket_tiers(&mut c, 90.0, 840.0, 6, &tiers, 540.0, 0.028, pad);
        assert!((end_y - (540.0 + h)).abs() < 1e-9);
        let svg = c.svg();
        // 5 brackets × 3 lines each = 15 lines
        assert_eq!(svg.matches("<line").count(), 15);
        // Every <text> x coordinate must stay >= 4.0 (never clips left edge!)
        for ln in svg.lines().filter(|l| l.contains("<text ")) {
            let x: f64 = ln
                .split("x=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            assert!(x >= 3.9, "caption clipped left edge at x={x}: {ln}");
        }
    }
}
