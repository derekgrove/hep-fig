// Derived from ROOT 6.30 hist/histpainter/src/TGraphPainter.cxx (LGPL-2.1-or-later);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! Graphs as `TGraphPainter` (ROOT 6.30) paints them in a frame: points with asymmetric error bars (`P`, with end
//! lines), error boxes (`2`), and the markers on top.

use super::canvas::{Canvas, Color, Stroke};
use super::marker;
use super::pad::Frame;

/// One point of a `TGraphAsymmErrors`: x, y and the low/high errors.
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
    /// ROOT line width (1 = 0.75 pt).
    pub line_width: f64,
    /// `gStyle->GetEndErrorSize()` in pixels (0: no end lines).
    pub end_error_size: f64,
}

/// `PaintGraphAsymmErrors` with option `P`: for each point inside the frame, the error bars (stopping short of the
/// marker, clipped to the frame) with their end lines; then the markers inside the frame.
pub fn asymm_errors(c: &mut Canvas, f: &Frame, points: &[Point], look: &Look) {
    let s = Stroke::solid(look.line_color, look.line_width * c.line_unit());
    let (gx, gy) = marker::error_gap(look.marker_style, look.marker_size);
    let end = look.end_error_size.trunc();
    let line = |c: &mut Canvas, a: (f64, f64), b: (f64, f64)| {
        if let Some((p, q)) = f.clip(a, b) {
            c.line(f.px(p.0), f.py(p.1), f.px(q.0), f.py(q.1), &s);
        }
    };
    // pixel offsets turned into pad units
    let sx = |px: f64| px * (f.ux_max() - f.ux_min()) / (f.x1 - f.x0);
    let sy = |px: f64| px * (f.uy_max() - f.uy_min()) / (f.bottom - f.top);
    for p in points {
        let (x, y) = (f.ux(p.x), f.uy(p.y));
        if !f.contains(x, y) {
            continue;
        }
        let (xl1, xl2, xr1, xr2) = (x - sx(gx), f.ux(p.x - p.exl), x + sx(gx), f.ux(p.x + p.exh));
        let (yup1, ylow1) = (y + sy(gy), y - sy(gy));
        let yup2 = f.uy(p.y + p.eyh).min(f.uy_max());
        let ylow2 = f.uy(p.y - p.eyl).max(f.uy_min());
        let (tx, ty) = (sx(end), sy(end));
        if p.exl != 0.0 || p.exh != 0.0 {
            if p.exl != 0.0 {
                line(c, (xl1, y), (xl2, y));
            }
            if p.exh != 0.0 {
                line(c, (xr1, y), (xr2, y));
            }
            if end > 0.0 {
                line(c, (xl2, y - ty), (xl2, y + ty));
                line(c, (xr2, y - ty), (xr2, y + ty));
            }
        }
        if p.eyl != 0.0 || p.eyh != 0.0 {
            if p.eyh != 0.0 {
                line(c, (x, yup1), (x, yup2));
            }
            if p.eyl != 0.0 {
                line(c, (x, ylow1), (x, ylow2));
            }
            if end > 0.0 {
                if p.eyh != 0.0 {
                    line(c, (x - tx, yup2), (x + tx, yup2));
                }
                if p.eyl != 0.0 {
                    line(c, (x - tx, ylow2), (x + tx, ylow2));
                }
            }
        }
    }
    markers(c, f, points, look);
}

/// The markers of the points inside the frame (`TPad::PaintPolyMarker` with frame clipping).
pub fn markers(c: &mut Canvas, f: &Frame, points: &[Point], look: &Look) {
    for p in points {
        let (x, y) = (f.ux(p.x), f.uy(p.y));
        if f.contains(x, y) {
            marker::draw(c, look.marker_style, f.px(x), f.py(y), look.marker_size, look.marker_color);
        }
    }
}

/// `PaintGraphAsymmErrors` with option `2`: one filled box per point, [x - exl, x + exh] x [y - eyl, y + eyh]
/// clamped to the frame (points outside the frame are skipped).
pub fn error_boxes(c: &mut Canvas, f: &Frame, points: &[Point], color: Color, alpha: f64) {
    for p in points {
        let (x, y) = (f.ux(p.x), f.uy(p.y));
        if !f.contains(x, y) {
            continue;
        }
        let cx = |v: f64| v.clamp(f.ux_min(), f.ux_max());
        let cy = |v: f64| v.clamp(f.uy_min(), f.uy_max());
        let (x1, x2) = (cx(f.ux(p.x - p.exl)), cx(f.ux(p.x + p.exh)));
        let (y1, y2) = (cy(f.uy(p.y - p.eyl).max(f.uy_min())), cy(f.uy(p.y + p.eyh).min(f.uy_max())));
        c.root_box(f.px(x1), f.py(y2), f.px(x2), f.py(y1), color, alpha);
    }
}
