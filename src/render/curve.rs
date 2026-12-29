//! Smooth curves through a list of points (the limit contours), clipped to a frame. The result is a list of
//! polylines in pad (user) coordinates.
//!
//! The curve is a centripetal Catmull-Rom spline (each piece between two points is a cubic shaped by the points
//! either side, the parameter spacing the square root of the distance between points), worked out in coordinates
//! scaled to the points' ranges so it does not depend on the units of x and y. The centripetal spacing keeps the
//! curve from looping or overshooting where points crowd together.

use super::pad::clip;

/// How close to the frame (as a fraction of its size) a point counts as on it.
const EDGE: f64 = 1e-4;

/// The polylines of the line through `x`, `y` clipped to the frame (xmin, ymin, xmax, ymax), appended to `out`:
/// each stretch inside the frame is one polyline, cut where it crosses an edge.
pub fn clipped_polylines(
    x: &[f64],
    y: &[f64],
    frame: (f64, f64, f64, f64),
    out: &mut Vec<Vec<(f64, f64)>>,
) {
    let (xmin, ymin, xmax, ymax) = frame;
    let (ex, ey) = (EDGE * (xmax - xmin).abs(), EDGE * (ymax - ymin).abs());
    // points a hair outside are moved onto the edge
    let snap = |v: f64, lo: f64, hi: f64, e: f64| {
        if v < lo && v >= lo - e {
            lo
        } else if v > hi && v <= hi + e {
            hi
        } else {
            v
        }
    };
    let pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .map(|(&a, &b)| (snap(a, xmin, xmax, ex), snap(b, ymin, ymax, ey)))
        .collect();
    let mut run: Vec<(f64, f64)> = Vec::new();
    let mut flush = |run: &mut Vec<(f64, f64)>| {
        if run.len() >= 2 {
            out.push(std::mem::take(run));
        }
        run.clear();
    };
    for w in pts.windows(2) {
        match clip(w[0], w[1], frame) {
            None => flush(&mut run),
            Some((a, b)) => {
                if run.last() != Some(&a) {
                    flush(&mut run);
                    run.push(a);
                }
                run.push(b);
                if b != w[1] {
                    // left the frame
                    flush(&mut run);
                }
            }
        }
    }
    flush(&mut run);
}

/// A point of the centripetal Catmull-Rom piece from `p[1]` to `p[2]` at parameter `t` (knots `k`), by repeated
/// linear interpolation (Barry and Goldman).
fn catmull_rom(p: [(f64, f64); 4], k: [f64; 4], t: f64) -> (f64, f64) {
    let lerp = |a: (f64, f64), b: (f64, f64), ta: f64, tb: f64| {
        let s = (t - ta) / (tb - ta);
        (a.0 + s * (b.0 - a.0), a.1 + s * (b.1 - a.1))
    };
    let a1 = lerp(p[0], p[1], k[0], k[1]);
    let a2 = lerp(p[1], p[2], k[1], k[2]);
    let a3 = lerp(p[2], p[3], k[2], k[3]);
    let b1 = lerp(a1, a2, k[0], k[2]);
    let b2 = lerp(a2, a3, k[1], k[3]);
    lerp(b1, b2, k[1], k[2])
}

/// A smooth curve through `pts` (scaled coordinates, no two neighbours equal), sampled finely; closed when
/// `closed`. `norm` is the length of the vector (x, y).
pub(super) fn spline(
    pts: &[(f64, f64)],
    closed: bool,
    norm: fn(f64, f64) -> f64,
) -> Vec<(f64, f64)> {
    let n = pts.len();
    let dist = |a: (f64, f64), b: (f64, f64)| norm(a.0 - b.0, a.1 - b.1);
    let mirrored =
        |end: (f64, f64), inner: (f64, f64)| (2.0 * end.0 - inner.0, 2.0 * end.1 - inner.1);
    // the neighbours before the first and after the last point: the other end of a closed curve, or the points
    // mirrored through the ends
    let at = |i: isize| -> (f64, f64) {
        if closed {
            pts[i.rem_euclid(n as isize) as usize]
        } else if i < 0 {
            mirrored(pts[0], pts[1])
        } else if i as usize >= n {
            mirrored(pts[n - 1], pts[n - 2])
        } else {
            pts[i as usize]
        }
    };
    let pieces = if closed { n } else { n - 1 };
    let mut out = Vec::new();
    for i in 0..pieces as isize {
        let p = [at(i - 1), at(i), at(i + 1), at(i + 2)];
        let mut k = [0.0; 4];
        for j in 1..4 {
            k[j] = k[j - 1] + dist(p[j - 1], p[j]).sqrt().max(1e-12);
        }
        // samples about 1/400 of the range apart, at least 4 per piece
        let steps = ((dist(p[1], p[2]) * 400.0).ceil() as usize).clamp(4, 2000);
        out.push(p[1]);
        for s in 1..steps {
            let t = k[1] + (k[2] - k[1]) * s as f64 / steps as f64;
            out.push(catmull_rom(p, k, t));
        }
    }
    out.push(if closed { pts[0] } else { pts[n - 1] });
    out
}

/// A smooth curve through the points in a frame (xmin, ymin, xmax, ymax): the polylines to stroke, in pad
/// coordinates. The points are split into pieces at every point outside the frame's y range (that point ends one
/// piece and starts the next); pieces of three or more points are smoothed, two-point pieces drawn straight, and
/// everything is cut to the frame.
pub fn smooth_curve(x: &[f64], y: &[f64], frame: (f64, f64, f64, f64)) -> Vec<Vec<(f64, f64)>> {
    let (_, ymin, _, ymax) = frame;
    let ey = EDGE * (ymax - ymin).abs();
    let pts: Vec<(f64, f64)> = x.iter().copied().zip(y.iter().copied()).collect();
    let mut pieces: Vec<Vec<(f64, f64)>> = vec![Vec::new()];
    for &p in &pts {
        let piece = pieces.last_mut().expect("never empty");
        piece.push(p);
        if (p.1 < ymin - ey || p.1 > ymax + ey) && piece.len() > 1 {
            pieces.push(vec![p]);
        }
    }

    // scale to the points' ranges
    let range = |v: &mut dyn Iterator<Item = f64>| {
        let (lo, hi) = v.fold((f64::MAX, f64::MIN), |(lo, hi), a| (lo.min(a), hi.max(a)));
        (lo, if hi > lo { hi - lo } else { 1.0 })
    };
    let (x0, sx) = range(&mut pts.iter().map(|p| p.0));
    let (y0, sy) = range(&mut pts.iter().map(|p| p.1));

    let mut out = Vec::new();
    for piece in pieces {
        let mut scaled: Vec<(f64, f64)> = Vec::with_capacity(piece.len());
        for &(a, b) in &piece {
            let q = ((a - x0) / sx, (b - y0) / sy);
            if scaled.last() != Some(&q) {
                scaled.push(q);
            }
        }
        let line = match scaled.len() {
            0 | 1 => continue,
            2 => scaled,
            _ => {
                let (first, last) = (scaled[0], scaled[scaled.len() - 1]);
                let closed = (first.0 - last.0).abs() < 0.01 && (first.1 - last.1).abs() < 0.01;
                if closed {
                    scaled.pop();
                }
                if scaled.len() < 3 {
                    scaled
                } else {
                    spline(&scaled, closed, |x, y| (x.powi(2) + y.powi(2)).sqrt())
                }
            }
        };
        let (xs, ys): (Vec<f64>, Vec<f64>) = line
            .iter()
            .map(|&(a, b)| (x0 + a * sx, y0 + b * sy))
            .unzip();
        clipped_polylines(&xs, &ys, frame, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_splits_at_the_edges() {
        let mut out = Vec::new();
        clipped_polylines(
            &[0.5, 0.5, 0.5, 2.0, 0.5],
            &[0.2, 0.5, 0.8, 0.8, 0.9],
            (0.0, 0.0, 1.0, 1.0),
            &mut out,
        );
        // the run up to the exit, then the re-entering segment alone
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].len(), 4);
        assert_eq!(out[0][3], (1.0, 0.8));
        assert!(
            (out[1][0].0 - 1.0).abs() < 1e-12 && (out[1][0].1 - (0.8 + 0.1 / 1.5)).abs() < 1e-12
        );
        assert_eq!(out[1][1], (0.5, 0.9));
        // a point a hair outside counts as on the edge: one polyline
        let mut out = Vec::new();
        clipped_polylines(
            &[0.2, 1.00001, 0.2],
            &[0.5, 0.5, 0.6],
            (0.0, 0.0, 1.0, 1.0),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0][1], (1.0, 0.5));
        // all outside
        let mut out = Vec::new();
        clipped_polylines(&[2.0, 3.0], &[0.5, 0.5], (0.0, 0.0, 1.0, 1.0), &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn smooth_passes_through_the_points() {
        let x = [0.0, 1.0, 2.0, 3.0];
        let y = [0.0, 1.0, 0.0, 1.0];
        let lines = smooth_curve(&x, &y, (-1.0, -1.0, 4.0, 2.0));
        assert_eq!(lines.len(), 1);
        let pts: Vec<(f64, f64)> = lines.concat();
        for (&a, &b) in x.iter().zip(&y) {
            assert!(
                pts.iter()
                    .any(|p| (p.0 - a).abs() < 1e-9 && (p.1 - b).abs() < 1e-9),
                "{a} {b}"
            );
        }
        assert!(pts.len() > 10);
        // smooth: no sharp turn between neighbouring samples
        for w in pts.windows(3) {
            let (u, v) = (
                (w[1].0 - w[0].0, w[1].1 - w[0].1),
                (w[2].0 - w[1].0, w[2].1 - w[1].1),
            );
            let cos = (u.0 * v.0 + u.1 * v.1) / ((u.0.hypot(u.1)) * (v.0.hypot(v.1)));
            assert!(cos > 0.8, "{w:?}");
        }
    }

    #[test]
    fn smooth_pieces_and_closed_curves() {
        // a point above the frame splits the list: two pieces, each cut at the top
        let x = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let y = [0.0, 0.5, 0.8, 5.0, 0.8, 0.5, 0.0];
        let lines = smooth_curve(&x, &y, (-1.0, -1.0, 7.0, 1.0));
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.iter().all(|p| p.1 <= 1.0 + 1e-12)));
        // a closed loop comes back to its start smoothly
        let a: Vec<f64> = (0..8)
            .map(|k| k as f64 * std::f64::consts::PI / 4.0)
            .collect();
        let mut x: Vec<f64> = a.iter().map(|t| 100.0 * t.cos()).collect();
        let mut y: Vec<f64> = a.iter().map(|t| 0.01 * t.sin()).collect();
        x.push(x[0]);
        y.push(y[0]);
        let lines = smooth_curve(&x, &y, (-200.0, -1.0, 200.0, 1.0));
        assert_eq!(lines.len(), 1);
        let l = &lines[0];
        assert_eq!(l.first(), l.last());
        // the curve swells to about the circle between the points, in both units
        let top = l.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        assert!(top > 0.0099 && top < 0.0106, "{top}");
        // two points: a straight line
        assert_eq!(
            smooth_curve(&[0.0, 1.0], &[0.0, 1.0], (-1.0, -1.0, 2.0, 2.0)),
            vec![vec![(0.0, 0.0), (1.0, 1.0)]]
        );
    }
}
