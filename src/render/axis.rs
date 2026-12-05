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

use super::canvas::{Canvas, Stroke};
use super::latex::{Latex, Pad};

/// How close to the range (in steps) a multiple must be to count as inside.
const INSIDE: f64 = 1e-4;

/// The round step for an interval of about `want`: the smallest 1, 2 or 5 times a power of ten not below it.
fn round_step(want: f64) -> f64 {
    let mut decade = 10f64.powf(want.log10().floor());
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
        [1.0, 2.0, 2.5, 5.0, 10.0].iter().any(|r| (m - r).abs() < 1e-6 * r)
    };
    (2..=n.max(1) as i64).rev().find(|&k| round(step / k as f64)).unwrap_or(1)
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

/// The decimal places a step of `step` needs.
fn decimals_for(step: f64) -> usize {
    (-(step.log10() + 1e-9).floor()).max(0.0) as usize
}

/// A linear axis over [wmin, wmax] with divisions `ndiv` (e.g. 510): labels at round values, major ticks at the
/// labels and shorter ticks between them and out to the ends.
pub fn linear(wmin: f64, wmax: f64, ndiv: i32) -> Divisions {
    let (n1, n2, n3) = unpack(ndiv);
    if n1 <= 1 || wmax.partial_cmp(&wmin) != Some(std::cmp::Ordering::Greater) {
        return Divisions::default();
    }
    let (_, _, _, step) = optimize(wmin, wmax, n1);
    let (first, last, count) = multiples(wmin, wmax, step);
    if count < 0 {
        return Divisions::default();
    }
    let span = wmax - wmin;
    let at = |v: f64| (v - wmin) / span;

    // ticks: walk the finest spacing over the whole axis, ranking each by what it divides
    let (sub2, sub3) = (parts(step, n2), if n2 > 1 { parts(step / parts(step, n2) as f64, n3) } else { 1 });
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
            Tick { at: at(first + j as f64 * fine), rank }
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
            Label { at: at(v), text: label_text(v / scale, decimals) }
        })
        .collect();
    Divisions { ticks, labels, exponent, low: first, high: last }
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
        .map(|k| Tick { at: k as f64 / total.max(1) as f64, rank: if k % minor == 0 { 0 } else { 1 } })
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
    if !(wmin > 0.0 && wmax > wmin) {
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
                ticks.push(Tick { at: a.clamp(0.0, 1.0), rank: if m == 1 { 0 } else { 1 } });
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
        .map(|(_, &(d, a))| Label { at: a, text: decade_text(d) })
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
                        format!("{m}#times10^{{{}}}", if d < 0 { format!("#minus{}", -d) } else { d.to_string() })
                    };
                    sub_labels.push((ac, Label { at: ac, text: txt }));
                }
            }
        }
        sub_labels.sort_by(|a, b| a.0.total_cmp(&b.0));
        labels = sub_labels.into_iter().map(|(_, l)| l).collect();
    }
    Divisions { ticks, labels, exponent: 0, low: 0.0, high: 0.0 }
}

/// Where a vertical axis's labels go and which way its ticks point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    /// A frame's left axis: ticks into the frame (right), labels on the left, right-aligned.
    Left,
    /// A colour-bar axis: ticks to the left, labels on the right, left-aligned.
    Right,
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

impl VerticalAxis<'_> {
    /// The axis line, ticks (with grid lines at the major ticks) and labels.
    pub fn draw(&self, c: &mut Canvas, pad: &Pad, line: &Stroke, grid: &Stroke) {
        let (w, h) = self.canvas;
        let len = self.bottom - self.top;
        // the tick length is a fraction of the axis, measured across the canvas so both axes' ticks match
        let major = self.tick_size * len / h * w;
        let inward = if self.side == Side::Left { 1.0 } else { -1.0 };
        let y_of = |at: f64| self.bottom - at * len;
        c.line(self.x, self.bottom, self.x, self.top, line);
        // grid lines run from the far side to the axis
        for t in &self.divisions.ticks {
            let y = y_of(t.at);
            c.line(self.x, y, self.x + inward * tick_length(major, t.rank), y, line);
            if let (0, Some(to)) = (t.rank, self.grid_to) {
                c.line(to, y, self.x, y, grid);
            }
        }
        if self.label_size <= 0.0 {
            return;
        }
        let mut gap = self.label_offset * w;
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
            Latex::new(&l.text, pixel(x), pixel(y), self.label_size, self.font, align).draw(c, pad);
        }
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
        let len = self.right - self.left;
        let major = self.tick_size * len / self.pad_w * self.pad_h;
        let dir = if self.down { 1.0 } else { -1.0 };
        let x_of = |at: f64| self.left + at * len;
        c.line(self.left, self.y, self.right, self.y, line);
        for t in &self.divisions.ticks {
            let x = x_of(t.at);
            c.line(x, self.y, x, self.y + dir * tick_length(major, t.rank), line);
            if let (0, Some(to)) = (t.rank, self.grid_to) {
                c.line(x, to, x, self.y, grid);
            }
        }
        if !self.labels || self.label_size <= 0.0 {
            return;
        }
        let has_sup = self.divisions.labels.iter().any(|l| l.text.contains('^'));
        let sup_extra = if has_sup { 0.18 * self.label_size } else { 0.0 };
        let baseline = pixel(self.y + (self.label_offset + sup_extra + 0.8 * self.label_size) * self.pad_h);
        for l in &self.divisions.labels {
            Latex::new(&l.text, pixel(x_of(l.at)), baseline, self.label_size, self.font, 21).draw(c, pad);
        }
    }
}

/// The whole pixel a text is anchored at: the one at or below `v`, counting values a hair under a whole number as
/// that number.
pub fn pixel(v: f64) -> f64 {
    (v + 5e-5).floor()
}

/// The text of a number as C's `printf("%.<prec>g")` writes it.
pub fn format_g(v: f64, prec: usize) -> String {
    let p = prec.max(1);
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    if !v.is_finite() {
        return if v.is_nan() { "nan".into() } else if v > 0.0 { "inf".into() } else { "-inf".into() };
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
        assert_eq!(texts(&d), ["0", "0.5", "1", "1.5", "2", "2.5", "3", "3.5", "4", "4.5", "5"]);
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
        assert_eq!(texts(&linear(0.0, 501.0, 510)), ["0", "100", "200", "300", "400", "500"]);
        assert_eq!(texts(&linear(21.0, 498.0, 510))[0], "50");
        assert_eq!(texts(&linear(3.0, 150.0, 510)), ["20", "40", "60", "80", "100", "120", "140"]);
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
        assert_eq!(texts(&d), ["0", "0.02", "0.04", "0.06", "0.08", "0.1", "0.12"]);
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
        assert_eq!(texts(&d), ["1", "10", "10^{2}", "10^{3}", "10^{4}", "10^{5}"]);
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
        let pad = Pad { height: 572.0, ttf_height: 572.0 };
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
        assert_eq!(svg.matches("<line").count(), 1 + d.ticks.len() + d.labels.len());
        assert!(svg.contains("x2=\"116.2"), "a 0.03 tick on a 446 px axis is about 16 px");
        assert_eq!(svg.matches("<text").count(), d.labels.len());
    }

    #[test]
    fn origin_y_tick_clears_bottom_x_tick() {
        let yd = linear(0.0, 500.0, 510);
        let xd = linear(200.0, 1200.0, 510);
        let mut c = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let pad = Pad { height: 700.0, ttf_height: 700.0 };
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
                svg.lines().rfind(|l| l.contains(&needle)).expect("label present")
            } else {
                svg.lines().find(|l| l.contains(&needle)).expect("label present")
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
}
