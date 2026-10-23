//! Numeric axes: nice tick values for linear and logarithmic ranges, their labels, the ticks of bin-label axes,
//! and drawing vertical and horizontal axes with ticks, grid lines and labels.
//!
//! Positions are canvas pixels (y down). To be rewritten from the behaviour brief `axes.md`.

use super::canvas::{Canvas, Stroke};
use super::latex::Pad;

/// A round step and the multiples of it inside [a1, a2], for about `n` steps. Returns (low, high, nbins, step).
/// Brief: axes.md, "Nice steps".
pub fn optimize(a1: f64, a2: f64, n: i32) -> (f64, f64, i32, f64) {
    let _ = (a1, a2, n);
    todo!("axes.md: Nice steps")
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

/// A linear axis over [wmin, wmax] with divisions `ndiv` (e.g. 510). Brief: axes.md, "Linear axes".
pub fn linear(wmin: f64, wmax: f64, ndiv: i32) -> Divisions {
    let _ = (wmin, wmax, ndiv);
    todo!("axes.md: Linear axes")
}

/// The ticks of an axis with one label per bin (`nbins` bins). Brief: axes.md, "Bin-label axes".
pub fn label_ticks(nbins: usize) -> Vec<Tick> {
    let _ = nbins;
    todo!("axes.md: Bin-label axes")
}

/// A logarithmic axis over [wmin, wmax] (both > 0), about `n1` labelled decades; `length` is the axis length as a
/// fraction of the pad. Brief: axes.md, "Logarithmic axes".
pub fn log(wmin: f64, wmax: f64, n1: i32, length: f64) -> Divisions {
    let _ = (wmin, wmax, n1, length);
    todo!("axes.md: Logarithmic axes")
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

impl VerticalAxis<'_> {
    /// The axis line, ticks (with grid lines at the major ticks) and labels. Brief: axes.md, "Drawing an axis".
    pub fn draw(&self, c: &mut Canvas, pad: &Pad, line: &Stroke, grid: &Stroke) {
        let _ = (c, pad, line, grid);
        todo!("axes.md: Drawing an axis")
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
    /// The axis line, ticks (with grid lines at the major ticks) and labels. Brief: axes.md, "Drawing an axis".
    pub fn draw(&self, c: &mut Canvas, pad: &Pad, line: &Stroke, grid: &Stroke) {
        let _ = (c, pad, line, grid);
        todo!("axes.md: Drawing an axis")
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

    #[test]
    fn linear_like_root() {
        // PlotSignificances' y axis: 0..5, 510 divisions
        let d = linear(0.0, 5.0, 510);
        assert_eq!(texts(&d), ["0", "0.5", "1", "1.5", "2", "2.5", "3", "3.5", "4", "4.5", "5"]);
        assert_eq!(d.ticks.iter().filter(|t| t.rank == 0).count(), 11);
        assert_eq!(d.ticks.len(), 51);
        // a Zbi palette: 0.0085..0.1321, 10 divisions: labels 0.02..0.12, a tick at each (the first and last twice,
        // as TGaxis draws them, no room for more beyond)
        let d = linear(0.00846, 0.1321, 10);
        assert_eq!(texts(&d), ["0.02", "0.04", "0.06", "0.08", "0.1", "0.12"]);
        assert_eq!(d.ticks.len(), 8);
        assert!(d.ticks.iter().all(|t| t.rank == 0));
        // negative values use ROOT's minus sign
        let d = linear(-0.5, 1.0, 510);
        assert_eq!(texts(&d)[0], "#minus0.4");
    }

    #[test]
    fn label_axis_ticks() {
        assert_eq!(label_ticks(24).len(), 25);
        assert!(label_ticks(24).iter().all(|t| t.rank == 0));
        assert_eq!(label_ticks(144).len(), 45);
    }

    #[test]
    fn log_like_root() {
        // a yield palette 0.206..205.9: decades 1, 10, 10^2 labelled, 2..9 ticks, the first 0.3
        let d = log(0.206, 205.9, 10, 0.77);
        assert_eq!(texts(&d), ["1", "10", "10^{2}"]);
        assert_eq!(d.ticks.len(), 3 + 7 + 8 + 8 + 1);
        let d = log(0.0206, 2.0, 10, 0.77);
        assert_eq!(texts(&d), ["10^{#minus1}", "1"]);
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
