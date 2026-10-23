//! One-dimensional histograms and functions in a frame: grid lines at the major ticks, error bars with markers,
//! the outline of a histogram, and a function drawn through sampled points.
//!
//! To be rewritten from the behaviour briefs `primitives.md` and `axes.md`.

use super::axis::Divisions;
use super::canvas::{Canvas, Color, Stroke};
use super::pad::Frame;

/// The axis lines of a frame and dotted grid lines across it at the major ticks. Brief: axes.md, "Grid lines".
pub fn grid_only(c: &mut Canvas, f: &Frame, xdiv: &Divisions, ydiv: &Divisions, line: &Stroke, grid: &Stroke) {
    let _ = (c, f, xdiv, ydiv, line, grid);
    todo!("axes.md: Grid lines")
}

/// The user range of a whole pad along one axis whose frame shows [amin, amax] with margins `lo` and `hi`
/// (fractions of the pad). Brief: axes.md, "Axes measured in the pad".
pub fn pad_range(amin: f64, amax: f64, lo: f32, hi: f32) -> (f64, f64) {
    let _ = (amin, amax, lo, hi);
    todo!("axes.md: Axes measured in the pad")
}

/// A linear axis over the whole frame [amin, amax] (`ndiv` divisions) in a pad whose range along the axis is
/// r1..r2. Brief: axes.md, "Axes measured in the pad".
pub fn pad_linear(amin: f64, amax: f64, ndiv: i32, r1: f64, r2: f64) -> Divisions {
    let _ = (amin, amax, ndiv, r1, r2);
    todo!("axes.md: Axes measured in the pad")
}

/// A bin of a histogram: its edges, content and (symmetric) error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bin {
    pub low: f64,
    pub high: f64,
    pub content: f64,
    pub error: f64,
}

/// How error bars and markers look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ErrorLook {
    pub marker_style: i32,
    pub marker_size: f64,
    pub color: Color,
    /// Line width.
    pub line_width: f64,
    /// Length of the end lines in pixels.
    pub end_error_size: f64,
    /// The x error as a fraction of the bin width.
    pub error_x: f64,
}

/// Error bars with end lines and markers for the bins whose centre is in the frame. Brief: primitives.md,
/// "Histograms with error bars".
pub fn errors_e1(c: &mut Canvas, f: &Frame, bins: &[Bin], look: &ErrorLook) {
    let _ = (c, f, bins, look);
    todo!("primitives.md: Histograms with error bars")
}

/// The outline of a histogram, contents clamped to the frame. Brief: primitives.md, "Histogram outlines".
pub fn outline(c: &mut Canvas, f: &Frame, bins: &[Bin], stroke: &Stroke) {
    let _ = (c, f, bins, stroke);
    todo!("primitives.md: Histogram outlines")
}

/// A function over [xmin, xmax] drawn through `npx` sampled points, clipped to the frame. Brief: primitives.md,
/// "Functions".
pub fn function(c: &mut Canvas, f: &Frame, xmin: f64, xmax: f64, npx: usize, func: &dyn Fn(f64) -> f64, stroke: &Stroke) {
    let _ = (c, f, xmin, xmax, npx, func, stroke);
    todo!("primitives.md: Functions")
}
