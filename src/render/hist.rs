// Derived from ROOT 6.30 hist/histpainter/src/THistPainter.cxx and graf2d/graf/src/TGaxis.cxx (LGPL-2.1-or-later);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! One-dimensional histograms and functions as `THistPainter` (ROOT 6.30) paints them in a frame: the grid-only
//! pass of the axes (each axis line with dotted lines at its major ticks), error bars with end lines (`E1`,
//! `PaintErrors`), the outline of a histogram, and a `TF1` drawn through its `Npx` sampling points
//! (`TF1::Paint` -> `PaintGrapHist` option `L`).

use super::axis::{self, Divisions, Tick};
use super::canvas::{Canvas, Color, Stroke};
use super::marker;
use super::pad::Frame;

/// `THistPainter::PaintAxis(kTRUE)`: the x axis line and a grid line from it to the frame top at each major tick,
/// then the y axis line and a grid line to the frame right at each major tick.
pub fn grid_only(c: &mut Canvas, f: &Frame, xdiv: &Divisions, ydiv: &Divisions, line: &Stroke, grid: &Stroke) {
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

/// The pad range THistPainter sets along one axis for a frame [amin, amax] with margins `lo` and `hi` (pad
/// fractions, `Float_t` as TPad keeps them): `TPad::Range(amin - d*lo, ..., amax + d*hi)` with
/// d = (amax - amin)/(1 - lo - hi), the denominator in single precision as C++ computes it.
pub fn pad_range(amin: f64, amax: f64, lo: f32, hi: f32) -> (f64, f64) {
    let d = (amax - amin) / ((1.0f32 - lo - hi) as f64);
    (amin - d * lo as f64, amax + d * hi as f64)
}

/// A linear axis over the whole frame [amin, amax] (`ndiv` divisions) with its ticks placed as `TGaxis::PaintAxis`
/// places them: in pad NDC (pad range r1..r2 along the axis), the tick spacing the labelled span over the number of
/// ticks, and the ticks beyond the first and last labels counted from the NDC lengths. ROOT's rounding there
/// decides whether a tick falling on the frame edge is drawn.
pub fn pad_linear(amin: f64, amax: f64, ndiv: i32, r1: f64, r2: f64) -> Divisions {
    let mut d = axis::linear(amin, amax, ndiv);
    if d.labels.is_empty() || amin == amax {
        return d;
    }
    let ndiv = ndiv.abs();
    let n1a = ndiv % 100;
    let n2a = (ndiv % 10000 - n1a) / 100;
    let n3a = (ndiv % 1_000_000 - n2a * 100 - n1a) / 10000;
    let (bin_low, bin_high) = (d.low, d.high);
    let nbins = d.labels.len() as i32 - 1;
    let bw = if nbins > 0 { (bin_high - bin_low) / nbins as f64 } else { 0.0 };
    let (mut nb2, mut bw2) = (n2a, 0.0);
    if n2a > 1 && bw > 0.0 {
        let o = axis::optimize(bin_low, bin_low + bw, n2a);
        nb2 = o.2;
        bw2 = o.3;
    }
    let mut nb3 = n3a;
    if n3a > 1 && bw2 > 0.0 {
        nb3 = axis::optimize(bin_low, bin_low + bw2, n3a).2;
    }
    let nn3 = nb3.max(1);
    let nn2 = nb2.max(1) * nn3;
    let nticks = nbins.max(1) * nn2 + 1;
    let rank = |k: i32| -> u8 {
        if k % nn2 == 0 {
            0
        } else if k % nn3 == 0 {
            1
        } else {
            2
        }
    };
    // TGaxis: user -> NDC of the pad, the labelled span [xx0, xx1] inside the axis [x0, x1]
    // rtxw * (binLow - wmin) + xmin, with rtxw = 1: the axis spans the frame, its user and value ranges the same
    let (xxmin, xxmax) = ((bin_low - amin) + amin, (bin_high - amin) + amin);
    let ratio = 1.0 / (r2 - r1);
    let (x0, x1) = (ratio * (amin - r1), ratio * (amax - r1));
    let (xx0, xx1) = (ratio * (xxmin - r1), ratio * (xxmax - r1));
    let length_n = ((xx1 - xx0) * (xx1 - xx0)).sqrt();
    let length0 = ((xx0 - x0) * (xx0 - x0)).sqrt();
    let length1 = ((x1 - xx1) * (x1 - xx1)).sqrt();
    let at = |ndc: f64| (ndc - x0) / (x1 - x0);
    let mut ticks = Vec::new();
    let dxtick = length_n / (nticks - 1) as f64;
    let mut xtick = 0.0;
    for k in 0..nticks {
        xtick = k as f64 * dxtick;
        ticks.push(Tick { at: at(xx0 + xtick), rank: rank(k) });
    }
    if length0 != 0.0 && dxtick > 0.0 {
        let n0 = ((length0 / dxtick) as i32).min(1000);
        let mut xtick0 = 0.0;
        for k in 0..=n0 {
            ticks.push(Tick { at: at(xx0 + xtick0), rank: rank(k) });
            xtick0 -= dxtick;
        }
    }
    if length1 != 0.0 && dxtick > 0.0 {
        let n1 = ((length1 / dxtick) as i32).min(1000);
        let mut xtick1 = xtick;
        for k in 0..=n1 {
            ticks.push(Tick { at: at(xx0 + xtick1), rank: rank(k) });
            xtick1 += dxtick;
        }
    }
    d.ticks = ticks;
    d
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
    /// ROOT line width.
    pub line_width: f64,
    /// `gStyle->GetEndErrorSize()` in pixels.
    pub end_error_size: f64,
    /// `gStyle->GetErrorX()`: the x error as a fraction of the bin width.
    pub error_x: f64,
}

/// `THistPainter::PaintErrors` with option `E1` (bins already restricted to the axis range): for each bin whose
/// centre is in the frame, the vertical bar split around the marker and the horizontal bar, both clipped to the
/// frame, end lines on the ends inside the frame, then the marker. A bin with no content and no error draws
/// nothing.
pub fn errors_e1(c: &mut Canvas, f: &Frame, bins: &[Bin], look: &ErrorLook) {
    let s = Stroke::solid(look.color, look.line_width * c.line_unit());
    let sx_px = |px: f64| px * (f.xmax - f.xmin) / (f.x1 - f.x0);
    let sy_px = |px: f64| px * (f.ymax - f.ymin) / (f.bottom - f.top);
    let (gx, gy) = marker::error_gap(look.marker_style, look.marker_size);
    let (s2x, s2y) = (sx_px(gx), sy_px(gy));
    let end = look.end_error_size.trunc();
    let (bxsize, bysize) = (sx_px(end), sy_px(end));
    let (xmin, xmax, ymin, ymax) = (f.xmin, f.xmax, f.ymin, f.ymax);
    let line = |c: &mut Canvas, x1: f64, y1: f64, x2: f64, y2: f64| {
        c.line(f.px(x1), f.py(y1), f.px(x2), f.py(y2), &s);
    };
    for b in bins {
        let xp = (b.low + b.high) / 2.0;
        if xp < xmin {
            continue;
        }
        if xp > xmax {
            break;
        }
        let yp = b.content;
        let ex = look.error_x * (b.high - b.low);
        let (ey1, ey2) = (b.error, b.error);
        let (xi3, xi4) = (xp, xp);
        let xi1 = (xp - ex).max(xmin);
        let xi2 = (xp + ex).min(xmax);
        let yi1 = yp;
        let yi3 = (yp - ey1).max(ymin);
        let yi4 = (yp + ey2).min(ymax);
        if yi1 < ymin || yi1 > ymax {
            continue;
        }
        let mut drawmarker = !(yp == 0.0 && ey1 <= 0.0);
        if look.marker_size == 0.0 || look.marker_style == 0 {
            drawmarker = false;
        }
        if drawmarker {
            if yi3 < yi1 - s2y && yi3 < ymax {
                line(c, xi3, yi3, xi4, (yi1 - s2y).min(ymax));
            }
            if yi1 + s2y < yi4 && yi4 > ymin {
                line(c, xi3, (yi1 + s2y).max(ymin), xi4, yi4);
            }
            if yi1 < ymax && yi1 > ymin {
                if xi1 < xi3 - s2x {
                    line(c, xi1, yi1, xi3 - s2x, yi1);
                }
                if xi3 + s2x < xi2 {
                    line(c, xi3 + s2x, yi1, xi2, yi1);
                }
            }
            if yi3 < yi1 - s2y && yi3 < ymax && yi3 > ymin {
                line(c, xi3 - bxsize, yi3, xi3 + bxsize, yi3);
            }
            if yi4 > yi1 + s2y && yi4 < ymax && yi4 > ymin {
                line(c, xi3 - bxsize, yi4, xi3 + bxsize, yi4);
            }
            if yi1 <= ymax && yi1 >= ymin {
                if xi1 < xi3 - s2x {
                    line(c, xi1, yi1 - bysize, xi1, yi1 + bysize);
                }
                if xi2 > xi3 + s2x {
                    line(c, xi2, yi1 - bysize, xi2, yi1 + bysize);
                }
            }
            marker::draw(c, look.marker_style, f.px(xi3), f.py(yi1), look.marker_size, look.color);
        } else if ey1 != 0.0 || ey2 != 0.0 {
            if yi3 < yi1 && yi3 < ymax {
                line(c, xi3, yi3, xi4, yi1.min(ymax));
            }
            if yi1 < yi4 && yi4 > ymin {
                line(c, xi3, yi1.max(ymin), xi4, yi4);
            }
            if yi1 < ymax && yi1 > ymin {
                if xi1 < xi3 {
                    line(c, xi1, yi1, xi3, yi1);
                }
                if xi3 < xi2 {
                    line(c, xi3, yi1, xi2, yi1);
                }
            }
        }
    }
}

/// The outline of a histogram (`PaintGrapHist` option `H` without fill): from the low edge of the first bin along
/// each bin's content to the high edge of the last, contents clamped to the frame.
pub fn outline(c: &mut Canvas, f: &Frame, bins: &[Bin], stroke: &Stroke) {
    let mut pts = Vec::new();
    for b in bins {
        let y = f.py(b.content.clamp(f.ymin, f.ymax));
        pts.push((f.px(b.low), y));
        pts.push((f.px(b.high), y));
    }
    c.polyline(&pts, stroke);
}

/// A `TF1` over [xmin, xmax] painted with `npx` points (the centres of `TF1::DoCreateHistogram`'s bins), as
/// `PaintGrapHist` option `L` draws them: points outside the frame's x range dropped, the line broken at points
/// below or above the frame, and clipped to the frame. A value that is not a number is drawn on the frame's
/// lower edge, where ROOT's PDF output puts it.
pub fn function(c: &mut Canvas, f: &Frame, xmin: f64, xmax: f64, npx: usize, func: &dyn Fn(f64) -> f64, stroke: &Stroke) {
    if npx == 0 {
        return;
    }
    // the TF1's histogram: bin centres for the values, PaintGrapHist's own positions for the points
    let bw = (xmax - xmin) / npx as f64;
    let center = |i: usize| xmin + (i - 1) as f64 * bw + 0.5 * bw;
    let (wmin, wmax) = (xmin, xmin + (npx - 1) as f64 * bw + bw);
    let delta = (wmax - wmin) / npx as f64;
    let (uxmin, uxmax) = (f.xmin, f.xmax);
    let mut runs: Vec<Vec<(f64, f64)>> = vec![Vec::new()];
    for i in 1..=npx {
        let x = wmin + (i - 1) as f64 * delta + 0.5 * delta;
        if x < uxmin || x > uxmax {
            continue;
        }
        let mut y = func(center(i));
        if y.is_nan() {
            y = f.ymin;
        }
        let last = runs.last_mut().expect("a run");
        last.push((x, y));
        if y < f.ymin || y > f.ymax {
            // ROOT paints what it has (more than two points) and restarts from this point
            let restart = vec![(x, y)];
            if last.len() <= 2 {
                last.clear();
                last.push((x, y));
            } else {
                runs.push(restart);
            }
        }
    }
    for run in runs.iter().filter(|r| r.len() > 1) {
        // clip each segment to the frame, joining consecutive visible pieces
        let mut piece: Vec<(f64, f64)> = Vec::new();
        for w in run.windows(2) {
            match f.clip(w[0], w[1]) {
                Some((p, q)) => {
                    let (pp, qp) = ((f.px(p.0), f.py(p.1)), (f.px(q.0), f.py(q.1)));
                    if piece.last() != Some(&pp) {
                        if piece.len() > 1 {
                            c.polyline(&piece, stroke);
                        }
                        piece = vec![pp];
                    }
                    piece.push(qp);
                }
                None => {
                    if piece.len() > 1 {
                        c.polyline(&piece, stroke);
                    }
                    piece.clear();
                }
            }
        }
        if piece.len() > 1 {
            c.polyline(&piece, stroke);
        }
    }
}
