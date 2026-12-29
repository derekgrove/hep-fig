//! One-dimensional histograms and functions in a frame: grid lines at the major ticks, error bars with markers,
//! the outline of a histogram, and a function drawn through sampled points.
//!
//! Error bars stop at the edge of the marker and at the frame; the end lines across a bar are drawn only where
//! the bar really ends inside the frame.

use super::axis::{self, Divisions};
use super::canvas::{Canvas, Color, Stroke};
use super::curve::clipped_polylines;
use super::marker;
use super::pad::Frame;

/// The axis lines of a frame and dotted grid lines across it at the major ticks (the axes' ticks and labels are
/// drawn later by the axis painters). Grid lines start at the far side (the top, the right), which sets where their
/// dots fall.
pub fn grid_only(
    c: &mut Canvas,
    f: &Frame,
    xdiv: &Divisions,
    ydiv: &Divisions,
    line: &Stroke,
    grid: &Stroke,
) {
    c.line(f.x0, f.bottom, f.x1, f.bottom, line);
    for t in xdiv.ticks.iter().filter(|t| t.rank == 0) {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        c.line(x, f.top, x, f.bottom, grid);
    }
    c.line(f.x0, f.bottom, f.x0, f.top, line);
    for t in ydiv.ticks.iter().filter(|t| t.rank == 0) {
        let y = f.bottom - t.at * (f.bottom - f.top);
        c.line(f.x1, y, f.x0, y, grid);
    }
}

/// The user range of a whole pad along one axis whose frame shows [amin, amax] with margins `lo` and `hi`
/// (fractions of the pad). The margins are single-precision numbers, and the frame's share of the pad is worked
/// out in single precision too.
pub fn pad_range(amin: f64, amax: f64, lo: f32, hi: f32) -> (f64, f64) {
    let share = (1.0f32 - lo - hi) as f64;
    let d = (amax - amin) / share;
    (amin - d * lo as f64, amax + d * hi as f64)
}

/// The bins an x zoom to [lo, hi] shows, as (first, last): every cell whose extent overlaps the open interval
/// (lo, hi). The cells are the underflow 0 (everything below `edge(1)`), the bins 1..=n, and the overflow n + 1
/// (everything from `edge(n + 1)` on), where `edge(i)` is the lower edge of bin i. A zoom that reaches no regular
/// bin shows all of them.
pub fn zoom_bins(n: usize, edge: impl Fn(usize) -> f64, lo: f64, hi: f64) -> (usize, usize) {
    let below = |cell: usize| {
        if cell == 0 {
            f64::NEG_INFINITY
        } else {
            edge(cell)
        }
    };
    let above = |cell: usize| {
        if cell > n {
            f64::INFINITY
        } else {
            edge(cell + 1)
        }
    };
    let first = (0..=n + 1).find(|&cell| above(cell) > lo);
    let last = (0..=n + 1).rev().find(|&cell| below(cell) < hi);
    match (first, last) {
        (Some(a), Some(b)) if a <= b && a <= n && b >= 1 => (a, b),
        _ => (1, n),
    }
}

/// A linear axis over the whole frame [amin, amax] (`ndiv` divisions) in a pad whose range along the axis is
/// r1..r2. The ticks are those of [`axis::linear`] over the frame: ticks past the frame never show, so the pad
/// range does not change anything.
pub fn pad_linear(amin: f64, amax: f64, ndiv: i32, r1: f64, r2: f64) -> Divisions {
    let _ = (r1, r2);
    axis::linear(amin, amax, ndiv)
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

/// Styling for histogram and graph error bars.
pub(super) struct ErrorBars {
    /// `(dx, dy)` clearance gap left around the central marker.
    pub gap: (f64, f64),
    /// Half-length of end caps in pixels (`0.0` disables caps).
    pub end: f64,
    pub pen: Stroke,
}

impl ErrorBars {
    /// Draws horizontal (`across`) and vertical (`along`) error bars around `(x, y)`.
    /// Each entry is `(target_px, frame_edge_px)`; caps are drawn only when a bar terminates inside the frame.
    pub fn draw(
        &self,
        c: &mut Canvas,
        (x, y): (f64, f64),
        across: [Option<(f64, f64)>; 2],
        along: [Option<(f64, f64)>; 2],
    ) {
        let (end, pen) = (self.end, &self.pen);
        for (to, limit) in across.into_iter().flatten() {
            if let Some((outer, own)) = bar_end(x, to, self.gap.0, limit) {
                c.line(x + (outer - x).signum() * self.gap.0, y, outer, y, pen);
                if own && end > 0.0 {
                    c.line(outer, y - end, outer, y + end, pen);
                }
            }
        }
        for (to, limit) in along.into_iter().flatten() {
            if let Some((outer, own)) = bar_end(y, to, self.gap.1, limit) {
                c.line(x, y + (outer - y).signum() * self.gap.1, x, outer, pen);
                if own && end > 0.0 {
                    c.line(x - end, outer, x + end, outer, pen);
                }
            }
        }
    }
}

/// The pieces of an error bar from a marker at `centre` out to `end` (pixels along one direction), stopping `gap`
/// short of the centre and at `limit` (the frame edge on that side). Returns the bar's outer end and whether it is
/// the bar's own end (not cut by the frame), or none when nothing is left outside the gap.
fn bar_end(centre: f64, end: f64, gap: f64, limit: f64) -> Option<(f64, bool)> {
    let dir = (end - centre).signum();
    let cut = (limit - end) * dir < 0.0;
    let outer = if cut { limit } else { end };
    ((outer - centre) * dir > gap).then_some((outer, !cut))
}

/// Error bars with end lines and markers for the bins whose centre is in the frame: a horizontal bar over
/// `error_x` of the bin width each side, a vertical bar of the error, both split around the marker.
pub fn errors_e1(c: &mut Canvas, f: &Frame, bins: &[Bin], look: &ErrorLook) {
    let with_marker = look.marker_size > 0.0 && look.marker_style > 0;
    let mut bars = ErrorBars {
        gap: (0.0, 0.0),
        end: 0.0,
        pen: Stroke::solid(look.color, look.line_width * c.line_unit()),
    };
    if with_marker {
        bars.gap = marker::error_gap(look.marker_style, look.marker_size);
        bars.end = look.end_error_size;
    }
    let mut drawn = Vec::new();
    for b in bins {
        let centre = 0.5 * (b.low + b.high);
        let (u, v) = (f.ux(centre), f.uy(b.content));
        if !f.contains(u, v) || (b.content == 0.0 && b.error == 0.0) {
            continue;
        }
        let (x, y) = (f.px(u), f.py(v));
        let half = look.error_x * (b.high - b.low);
        let (px, py) = (|x| f.px(f.ux(x)), |y| f.py(f.uy(y)));
        let across = [(px(centre - half), f.x0), (px(centre + half), f.x1)];
        let along = [
            (py(b.content + b.error), f.top),
            (py(b.content - b.error), f.bottom),
        ];
        bars.draw(c, (x, y), across.map(Some), along.map(Some));
        drawn.push((x, y));
    }
    if with_marker {
        for (x, y) in drawn {
            marker::draw(c, look.marker_style, x, y, look.marker_size, look.color);
        }
    }
}

/// The outline of a histogram: one step line along the bin contents, clamped to the frame.
pub fn outline(c: &mut Canvas, f: &Frame, bins: &[Bin], stroke: &Stroke) {
    let mut pts = Vec::with_capacity(2 * bins.len());
    for b in bins {
        let y = f.py_inside(b.content);
        pts.push((f.px_inside(b.low), y));
        pts.push((f.px_inside(b.high), y));
    }
    c.polyline(&pts, stroke);
}

/// A function over [xmin, xmax] drawn through `npx` points (the centres of `npx` equal steps), clipped to the
/// frame: points outside the frame's x range are left out, a value that is not a number sits on the frame's lower
/// edge, and the line breaks where it leaves the frame.
pub fn function(
    c: &mut Canvas,
    f: &Frame,
    xmin: f64,
    xmax: f64,
    npx: usize,
    func: &dyn Fn(f64) -> f64,
    stroke: &Stroke,
) {
    let step = (xmax - xmin) / npx.max(1) as f64;
    let (mut us, mut vs) = (Vec::new(), Vec::new());
    for i in 0..npx {
        let x = xmin + (i as f64 + 0.5) * step;
        let u = f.ux(x);
        if u < f.ux_min() || u > f.ux_max() {
            continue;
        }
        let y = func(x);
        us.push(u);
        vs.push(if y.is_nan() { f.uy_min() } else { f.uy(y) });
    }
    let mut lines = Vec::new();
    clipped_polylines(
        &us,
        &vs,
        (f.ux_min(), f.uy_min(), f.ux_max(), f.uy_max()),
        &mut lines,
    );
    for l in lines {
        let px: Vec<(f64, f64)> = l.iter().map(|&(u, v)| (f.px(u), f.py(v))).collect();
        c.polyline(&px, stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::pad::PadRect;

    fn frame() -> Frame {
        PadRect::canvas(400.0, 300.0).frame(0.1, 0.1, 0.1, 0.1, 0.0, 10.0, 0.0, 10.0)
    }

    #[test]
    fn pad_ranges() {
        let (a, b) = pad_range(0.0, 8.0, 0.1, 0.1);
        assert!((a + 1.0).abs() < 1e-6 && (b - 9.0).abs() < 1e-6);
        assert_eq!(
            pad_linear(0.0, 5.0, 510, -1.0, 6.0),
            axis::linear(0.0, 5.0, 510)
        );
    }

    #[test]
    fn zooms() {
        // ten bins of width 1 from -5 to 5
        let edge = |i: usize| -6.0 + i as f64;
        assert_eq!(zoom_bins(10, edge, -2.5, 2.5), (3, 8));
        // a zoom ending on bin edges stops at them
        assert_eq!(zoom_bins(10, edge, -2.0, 2.0), (4, 7));
        // past the axis: underflow and overflow cells come in
        assert_eq!(zoom_bins(10, edge, -7.0, 9.0), (0, 11));
        // a point inside a bin shows that bin; a point on an edge, or a zoom outside the bins, shows them all
        assert_eq!(zoom_bins(10, edge, 0.5, 0.5), (6, 6));
        assert_eq!(zoom_bins(10, edge, 0.0, 0.0), (1, 10));
        assert_eq!(zoom_bins(10, edge, -9.0, -8.0), (1, 10));
        assert_eq!(zoom_bins(10, edge, 8.0, 9.0), (1, 10));
    }

    #[test]
    fn bars_stop_at_the_marker_and_the_frame() {
        assert_eq!(bar_end(100.0, 80.0, 4.0, 40.0), Some((80.0, true)));
        assert_eq!(bar_end(100.0, 20.0, 4.0, 40.0), Some((40.0, false)));
        assert_eq!(bar_end(100.0, 97.0, 4.0, 40.0), None);
        assert_eq!(bar_end(100.0, 100.0, 0.0, 40.0), None);
    }

    #[test]
    fn error_bars_and_markers() {
        let f = frame();
        let look = ErrorLook {
            marker_style: 20,
            marker_size: 1.0,
            color: Color::BLACK,
            line_width: 1.0,
            end_error_size: 2.0,
            error_x: 0.5,
        };
        let bins = [
            Bin {
                low: 0.0,
                high: 1.0,
                content: 5.0,
                error: 1.0,
            },
            Bin {
                low: 1.0,
                high: 2.0,
                content: 0.0,
                error: 0.0,
            },
            Bin {
                low: 2.0,
                high: 3.0,
                content: 12.0,
                error: 1.0,
            },
            Bin {
                low: 3.0,
                high: 4.0,
                content: 9.5,
                error: 2.0,
            },
        ];
        let mut c = Canvas::new(400.0, 300.0, 0.75);
        errors_e1(&mut c, &f, &bins, &look);
        let svg = c.svg();
        // bin 1: four bars and four end lines; bin 4: the upper bar cut at the frame, no end line there
        assert_eq!(svg.matches("<line").count(), 8 + 7);
        assert_eq!(svg.matches("<circle").count(), 2);
    }

    #[test]
    fn outlines_and_functions() {
        let f = frame();
        let bins = [
            Bin {
                low: 0.0,
                high: 5.0,
                content: 3.0,
                error: 0.0,
            },
            Bin {
                low: 5.0,
                high: 10.0,
                content: 20.0,
                error: 0.0,
            },
        ];
        let mut c = Canvas::new(400.0, 300.0, 0.75);
        outline(&mut c, &f, &bins, &Stroke::solid(Color::BLACK, 1.0));
        assert!(c.svg().contains(&format!("{:.4},{:.4}", f.px(10.0), f.top)));
        // a step up out of the frame and back: two pieces
        let mut c = Canvas::new(400.0, 300.0, 0.75);
        let step = |x: f64| if (4.0..6.0).contains(&x) { 15.0 } else { 5.0 };
        function(
            &mut c,
            &f,
            -1.0,
            11.0,
            120,
            &step,
            &Stroke::solid(Color::BLACK, 1.0),
        );
        assert_eq!(c.svg().matches("<polyline").count(), 2);
    }
}
