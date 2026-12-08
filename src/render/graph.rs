//! Graphs in a frame: points with asymmetric error bars (with end lines), error boxes, and markers.
//!
//! Only points inside the frame (edges included) are drawn. Bars stop at the marker's edge and at the frame; an
//! end line is drawn only where a bar really ends inside the frame.

use super::canvas::{Canvas, Color, Stroke};
use super::hist::bar_end;
use super::marker;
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

/// The pixel position of a point if it is inside the frame.
fn place(f: &Frame, p: &Point) -> Option<(f64, f64)> {
    let (u, v) = (f.ux(p.x), f.uy(p.y));
    f.contains(u, v).then(|| (f.px(u), f.py(v)))
}

/// Error bars with end lines, then the markers, for the points inside the frame.
pub fn asymm_errors(c: &mut Canvas, f: &Frame, points: &[Point], look: &Look) {
    let stroke = Stroke::solid(look.line_color, look.line_width * c.line_unit());
    let (gx, gy) = marker::error_gap(look.marker_style, look.marker_size);
    let end = look.end_error_size;
    for p in points {
        let Some((x, y)) = place(f, p) else { continue };
        let sides = [(p.exl, p.x - p.exl, f.x0), (p.exh, p.x + p.exh, f.x1)];
        for (e, to, limit) in sides {
            if e == 0.0 {
                continue;
            }
            if let Some((outer, own)) = bar_end(x, f.px(f.ux(to)), gx, limit) {
                c.line(x + (outer - x).signum() * gx, y, outer, y, &stroke);
                if own && end > 0.0 {
                    c.line(outer, y - end, outer, y + end, &stroke);
                }
            }
        }
        let sides = [(p.eyh, p.y + p.eyh, f.top), (p.eyl, p.y - p.eyl, f.bottom)];
        for (e, to, limit) in sides {
            if e == 0.0 {
                continue;
            }
            if let Some((outer, own)) = bar_end(y, f.py(f.uy(to)), gy, limit) {
                c.line(x, y + (outer - y).signum() * gy, x, outer, &stroke);
                if own && end > 0.0 {
                    c.line(x - end, outer, x + end, outer, &stroke);
                }
            }
        }
    }
    markers(c, f, points, look);
}

/// The markers of the points inside the frame.
pub fn markers(c: &mut Canvas, f: &Frame, points: &[Point], look: &Look) {
    for p in points {
        if let Some((x, y)) = place(f, p) {
            marker::draw(
                c,
                look.marker_style,
                x,
                y,
                look.marker_size,
                look.marker_color,
            );
        }
    }
}

/// One filled box per point whose centre is inside the frame, [x - exl, x + exh] x [y - eyl, y + eyh] cut to the
/// frame, in `color` at opacity `alpha`.
pub fn error_boxes(c: &mut Canvas, f: &Frame, points: &[Point], color: Color, alpha: f64) {
    let cx = |x: f64| f.px(f.ux(x).clamp(f.ux_min(), f.ux_max()));
    let cy = |y: f64| f.py(f.uy(y).clamp(f.uy_min(), f.uy_max()));
    for p in points {
        if place(f, p).is_none() {
            continue;
        }
        let (x1, x2) = (cx(p.x - p.exl), cx(p.x + p.exh));
        let (y1, y2) = (cy(p.y - p.eyl), cy(p.y + p.eyh));
        if x1 != x2 && y1 != y2 {
            c.root_box(x1, y2, x2, y1, color, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::pad::PadRect;

    #[test]
    fn points_bars_and_boxes() {
        let f = PadRect::canvas(400.0, 300.0).frame(0.1, 0.1, 0.1, 0.1, -3.0, 3.0, 0.0, 10.0);
        let look = Look {
            marker_style: 20,
            marker_size: 0.7,
            marker_color: Color::BLACK,
            line_color: Color::BLACK,
            line_width: 2.0,
            end_error_size: 2.0,
        };
        let points = [
            // horizontal bars, the right one cut at the frame (no end line there)
            Point {
                x: 0.5,
                y: 5.0,
                exl: 1.0,
                exh: 4.0,
                eyl: 0.0,
                eyh: 0.0,
            },
            // outside: nothing
            Point {
                x: 3.5,
                y: 5.0,
                exl: 1.0,
                exh: 1.0,
                eyl: 0.0,
                eyh: 0.0,
            },
            // vertical bars
            Point {
                x: 1.0,
                y: 2.0,
                exl: 0.0,
                exh: 0.0,
                eyl: 1.0,
                eyh: 1.0,
            },
        ];
        let mut c = Canvas::new(400.0, 300.0, 0.75);
        asymm_errors(&mut c, &f, &points, &look);
        let svg = c.svg();
        assert_eq!(svg.matches("<line").count(), 3 + 4);
        assert_eq!(svg.matches("<circle").count(), 2);
        // signed widths, one box cut to the frame, one outside
        let mut c = Canvas::new(400.0, 300.0, 0.75);
        let boxes = [
            Point {
                x: 0.0,
                y: 5.0,
                exl: 0.0,
                exh: -1.5,
                eyl: 0.5,
                eyh: 0.5,
            },
            Point {
                x: 0.0,
                y: 6.0,
                exl: 0.0,
                exh: 9.0,
                eyl: 0.5,
                eyh: 0.5,
            },
            Point {
                x: 0.0,
                y: 12.0,
                exl: 0.0,
                exh: 1.0,
                eyl: 0.5,
                eyh: 0.5,
            },
        ];
        error_boxes(&mut c, &f, &boxes, Color::RED, 0.7);
        let svg = c.svg();
        assert_eq!(svg.matches("<polygon").count(), 2);
        assert!(svg.contains(&format!("{:.4},", f.x1)));
    }
}
