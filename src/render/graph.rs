//! Graphs in a frame: points with asymmetric error bars (with end lines), error boxes, and markers.
//!
//! To be rewritten from the behaviour brief `primitives.md`.

use super::canvas::{Canvas, Color};
use super::pad::Frame;

/// One point of a graph with asymmetric errors: x, y and the low/high errors.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub exl: f64,
    pub exh: f64,
    pub eyl: f64,
    pub eyh: f64,
}

/// How a graph is drawn: its marker and line attributes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub marker_style: i32,
    pub marker_size: f64,
    pub marker_color: Color,
    pub line_color: Color,
    /// Line width (1 = 0.75 pt).
    pub line_width: f64,
    /// Length of the end lines in pixels (0: no end lines).
    pub end_error_size: f64,
}

/// Error bars with end lines, then the markers, for the points inside the frame. Brief: primitives.md, "Graphs
/// with asymmetric errors".
pub fn asymm_errors(c: &mut Canvas, f: &Frame, points: &[Point], look: &Look) {
    let _ = (c, f, points, look);
    todo!("primitives.md: Graphs with asymmetric errors")
}

/// The markers of the points inside the frame. Brief: primitives.md, "Graphs with asymmetric errors".
pub fn markers(c: &mut Canvas, f: &Frame, points: &[Point], look: &Look) {
    let _ = (c, f, points, look);
    todo!("primitives.md: Graphs with asymmetric errors")
}

/// One filled box per point, [x - exl, x + exh] x [y - eyl, y + eyh] within the frame. Brief: primitives.md, "Error
/// boxes".
pub fn error_boxes(c: &mut Canvas, f: &Frame, points: &[Point], color: Color, alpha: f64) {
    let _ = (c, f, points, color, alpha);
    todo!("primitives.md: Error boxes")
}
