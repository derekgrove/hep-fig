//! Marching-squares iso-contour extraction (chained, smoothed, and labeled) and scattered
//! Delaunay-to-regular-grid interpolation.
//!
//! Designed for 2D HEP exclusion contours, significance maps, acceptance×efficiency tables, and
//! arbitrary scattered `(x, y, z)` HEPData grids with masked/unpopulated kinematic corners.

use std::collections::{HashMap, HashSet};

use super::curve;
use super::delaunay;

/// A single extracted iso-contour polyline in data coordinates.
///
/// When `closed == true`, the last vertex repeats the first (`points.first() == points.last()`),
/// so passing `&poly.points` directly to [`crate::render::Canvas::polyline`] or
/// [`crate::render::Canvas::polyline_styled`] strokes the full closed loop with an unbroken dash
/// pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct ContourPolyline {
    pub points: Vec<(f64, f64)>,
    pub closed: bool,
}

/// A regular 2D grid produced by interpolating scattered `(x, y, z)` points via Delaunay
/// triangulation.
///
/// `values` is stored row-major bottom-to-top (`values[iy][ix]` at `(x_centers[ix], y_centers[iy])`),
/// with `f64::NAN` for grid centers outside the scattered points' convex hull.
#[derive(Debug, Clone, PartialEq)]
pub struct RegularGrid {
    pub x_edges: Vec<f64>,
    pub y_edges: Vec<f64>,
    pub x_centers: Vec<f64>,
    pub y_centers: Vec<f64>,
    pub values: Vec<Vec<f64>>,
}

/// Unique topological key for an edge of the `(ny x nx)` vertex grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum GridEdge {
    /// Horizontal edge between `(i, j)` and `(i + 1, j)`.
    Horiz(usize, usize),
    /// Vertical edge between `(i, j)` and `(i, j + 1)`.
    Vert(usize, usize),
}

/// Linearly interpolate the crossing coordinate along a grid edge in canonical orientation.
fn edge_crossing(
    edge: GridEdge,
    xs: &[f64],
    ys: &[f64],
    grid: &[Vec<f64>],
    level: f64,
) -> (f64, f64) {
    match edge {
        GridEdge::Horiz(i, j) => {
            let (va, vb) = (grid[j][i], grid[j][i + 1]);
            let d = vb - va;
            let t = if d.abs() > 1e-30 {
                ((level - va) / d).clamp(0.0, 1.0)
            } else {
                0.5
            };
            (xs[i] + t * (xs[i + 1] - xs[i]), ys[j])
        }
        GridEdge::Vert(i, j) => {
            let (va, vb) = (grid[j][i], grid[j + 1][i]);
            let d = vb - va;
            let t = if d.abs() > 1e-30 {
                ((level - va) / d).clamp(0.0, 1.0)
            } else {
                0.5
            };
            (xs[i], ys[j] + t * (ys[j + 1] - ys[j]))
        }
    }
}

/// Normalized Euclidean distance between two points given coordinate spans.
fn norm_dist(a: (f64, f64), b: (f64, f64), x_span: f64, y_span: f64) -> f64 {
    ((a.0 - b.0) / x_span).hypot((a.1 - b.1) / y_span)
}

/// Deduplicate consecutive near-coincident points along a polyline.
fn dedup_points(pts: Vec<(f64, f64)>, closed: bool, x_span: f64, y_span: f64) -> Vec<(f64, f64)> {
    const EPS: f64 = 1e-10;
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for p in pts {
        if out
            .last()
            .is_none_or(|&prev| norm_dist(prev, p, x_span, y_span) >= EPS)
        {
            out.push(p);
        }
    }
    if closed {
        // Drop trailing point if it duplicates the start, then re-append exact start for closure.
        while out.len() > 1 && norm_dist(out[0], *out.last().unwrap(), x_span, y_span) < EPS {
            out.pop();
        }
        if out.len() >= 3 {
            out.push(out[0]);
        }
    }
    out
}

/// Fallback open centripetal Catmull-Rom spline for the rare case where an *open* polyline's
/// endpoints lie within 1% of its bounding box (so `curve::smooth_curve`'s auto-close check
/// would otherwise turn it into a closed loop).
fn open_catmull_rom(pts: &[(f64, f64)], x0: f64, sx: f64, y0: f64, sy: f64) -> Vec<(f64, f64)> {
    let scaled: Vec<(f64, f64)> = pts
        .iter()
        .map(|&(x, y)| ((x - x0) / sx, (y - y0) / sy))
        .collect();
    let n = scaled.len();
    if n < 3 {
        return pts.to_vec();
    }
    let dist = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    let at = |i: isize| -> (f64, f64) {
        if i < 0 {
            (
                2.0 * scaled[0].0 - scaled[1].0,
                2.0 * scaled[0].1 - scaled[1].1,
            )
        } else if i as usize >= n {
            (
                2.0 * scaled[n - 1].0 - scaled[n - 2].0,
                2.0 * scaled[n - 1].1 - scaled[n - 2].1,
            )
        } else {
            scaled[i as usize]
        }
    };
    let mut out = Vec::with_capacity(n * 8);
    for i in 0..(n - 1) as isize {
        let p = [at(i - 1), at(i), at(i + 1), at(i + 2)];
        let mut k = [0.0; 4];
        for j in 1..4 {
            k[j] = k[j - 1] + dist(p[j - 1], p[j]).sqrt().max(1e-12);
        }
        let steps = ((dist(p[1], p[2]) * 400.0).ceil() as usize).clamp(4, 2000);
        out.push((x0 + p[1].0 * sx, y0 + p[1].1 * sy));
        for s in 1..steps {
            let t = k[1] + (k[2] - k[1]) * s as f64 / steps as f64;
            let lerp = |a: (f64, f64), b: (f64, f64), ta: f64, tb: f64| {
                let u = (t - ta) / (tb - ta);
                (a.0 + u * (b.0 - a.0), a.1 + u * (b.1 - a.1))
            };
            let a1 = lerp(p[0], p[1], k[0], k[1]);
            let a2 = lerp(p[1], p[2], k[1], k[2]);
            let a3 = lerp(p[2], p[3], k[2], k[3]);
            let b1 = lerp(a1, a2, k[0], k[2]);
            let b2 = lerp(a2, a3, k[1], k[3]);
            let q = lerp(b1, b2, k[1], k[2]);
            out.push((x0 + q.0 * sx, y0 + q.1 * sy));
        }
    }
    out.push(*pts.last().unwrap());
    out
}

/// Apply centripetal Catmull-Rom smoothing (reusing [`crate::render::curve::smooth_curve`]),
/// preserving open vs. closed topology seamlessly without boundary kinks.
fn smooth_polyline(pts: &[(f64, f64)], closed: bool) -> Vec<(f64, f64)> {
    let unique = if closed {
        &pts[..pts.len().saturating_sub(1)]
    } else {
        pts
    };
    if unique.len() < 3 {
        return pts.to_vec();
    }
    let (mut xmin, mut xmax) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut ymin, mut ymax) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(x, y) in unique {
        xmin = xmin.min(x);
        xmax = xmax.max(x);
        ymin = ymin.min(y);
        ymax = ymax.max(y);
    }
    let sx = if xmax > xmin { xmax - xmin } else { 1.0 };
    let sy = if ymax > ymin { ymax - ymin } else { 1.0 };

    // Prevent `curve::smooth_curve`'s 1%-distance auto-close heuristic from accidentally closing an
    // open contour whose endpoints happen to lie very close together.
    if !closed
        && ((pts[0].0 - pts[pts.len() - 1].0).abs() / sx) < 0.01
        && ((pts[0].1 - pts[pts.len() - 1].1).abs() / sy) < 0.01
    {
        return open_catmull_rom(pts, xmin, sx, ymin, sy);
    }

    let pad_x = sx * 10.0;
    let pad_y = sy * 10.0;
    let frame = (xmin - pad_x, ymin - pad_y, xmax + pad_x, ymax + pad_y);
    let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().copied().unzip();
    let mut pieces = curve::smooth_curve(&xs, &ys, frame);
    if pieces.len() == 1 {
        let mut out = pieces.swap_remove(0);
        if closed && out.first() != out.last() {
            if let Some(&first) = out.first() {
                out.push(first);
            }
        }
        out
    } else if !pieces.is_empty() {
        pieces
            .into_iter()
            .max_by_key(Vec::len)
            .unwrap_or_else(|| pts.to_vec())
    } else {
        pts.to_vec()
    }
}

/// Extract chained iso-contour polylines at scalar `level` from a `(ny × nx)` grid `grid[j][i]`
/// evaluated at coordinates `(xs[i], ys[j])`.
///
/// - Any cell with one or more `NaN` / non-finite corner values is skipped cleanly (masked region),
///   so contours terminate cleanly along masked kinematic boundaries.
/// - Saddle cells (cases 5 and 10) are resolved with the exact bilinear asymptotic decider
///   (Nielson & Hamann 1991).
/// - Segments are chained topologically across shared grid edges with consistent orientation
///   (values `>= level` on the left), producing continuous open polylines and closed loops so dash
///   patterns never break across cell boundaries.
/// - When `smooth == true`, each polyline with 3+ unique vertices is smoothed with centripetal
///   Catmull-Rom interpolation via [`crate::render::curve::smooth_curve`], wrapping seamlessly on
///   closed loops.
pub fn extract_contours(
    xs: &[f64],
    ys: &[f64],
    grid: &[Vec<f64>],
    level: f64,
    smooth: bool,
) -> Vec<ContourPolyline> {
    let ny = grid.len();
    let nx = xs.len();
    if nx < 2
        || ny < 2
        || ys.len() != ny
        || !level.is_finite()
        || grid.iter().any(|r| r.len() != nx)
    {
        return Vec::new();
    }

    let (x_min, x_max) = xs
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
    let (y_min, y_max) = ys
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
    if !(x_min.is_finite() && x_max.is_finite() && y_min.is_finite() && y_max.is_finite()) {
        return Vec::new();
    }
    let x_span = (x_max - x_min).abs().max(1e-12);
    let y_span = (y_max - y_min).abs().max(1e-12);

    // Directed edge-to-edge adjacency: each edge has at most one outgoing and one incoming edge
    // under the "high values (>= level) on the left" orientation convention.
    let mut next_edge: HashMap<GridEdge, GridEdge> = HashMap::new();
    let mut has_in: HashSet<GridEdge> = HashSet::new();

    let mut add_seg = |from: GridEdge, to: GridEdge| {
        next_edge.insert(from, to);
        has_in.insert(to);
    };

    for j in 0..ny - 1 {
        if !(ys[j].is_finite() && ys[j + 1].is_finite()) {
            continue;
        }
        for i in 0..nx - 1 {
            if !(xs[i].is_finite() && xs[i + 1].is_finite()) {
                continue;
            }
            let (v0, v1, v2, v3) = (
                grid[j][i],
                grid[j][i + 1],
                grid[j + 1][i + 1],
                grid[j + 1][i],
            );
            if !(v0.is_finite() && v1.is_finite() && v2.is_finite() && v3.is_finite()) {
                continue;
            }
            let mask = (u8::from(v0 >= level))
                | (u8::from(v1 >= level) << 1)
                | (u8::from(v2 >= level) << 2)
                | (u8::from(v3 >= level) << 3);

            let e_bot = GridEdge::Horiz(i, j);
            let e_right = GridEdge::Vert(i + 1, j);
            let e_top = GridEdge::Horiz(i, j + 1);
            let e_left = GridEdge::Vert(i, j);

            match mask {
                0 | 15 => {}
                1 => add_seg(e_bot, e_left),
                2 => add_seg(e_right, e_bot),
                3 => add_seg(e_right, e_left),
                4 => add_seg(e_top, e_right),
                5 => {
                    // Saddle: BL & TR >= level. Exact bilinear saddle value >= level iff
                    // (v0 - level) * (v2 - level) >= (v1 - level) * (v3 - level).
                    if (v0 - level) * (v2 - level) >= (v1 - level) * (v3 - level) {
                        add_seg(e_bot, e_right);
                        add_seg(e_top, e_left);
                    } else {
                        add_seg(e_bot, e_left);
                        add_seg(e_top, e_right);
                    }
                }
                6 => add_seg(e_top, e_bot),
                7 => add_seg(e_top, e_left),
                8 => add_seg(e_left, e_top),
                9 => add_seg(e_bot, e_top),
                10 => {
                    // Saddle: BR & TL >= level. Exact bilinear saddle value >= level iff
                    // (v1 - level) * (v3 - level) >= (v0 - level) * (v2 - level).
                    if (v1 - level) * (v3 - level) >= (v0 - level) * (v2 - level) {
                        add_seg(e_right, e_top);
                        add_seg(e_left, e_bot);
                    } else {
                        add_seg(e_right, e_bot);
                        add_seg(e_left, e_top);
                    }
                }
                11 => add_seg(e_right, e_top),
                12 => add_seg(e_left, e_right),
                13 => add_seg(e_bot, e_right),
                14 => add_seg(e_left, e_bot),
                _ => unreachable!(),
            }
        }
    }

    if next_edge.is_empty() {
        return Vec::new();
    }

    let mut visited: HashSet<GridEdge> = HashSet::with_capacity(next_edge.len());
    let mut open_chains: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut closed_chains: Vec<Vec<(f64, f64)>> = Vec::new();

    // 1. Trace all open chains (edges with no incoming segment), in deterministic order.
    let mut starts: Vec<GridEdge> = next_edge
        .keys()
        .copied()
        .filter(|e| !has_in.contains(e))
        .collect();
    starts.sort_unstable();

    for start in starts {
        if !visited.insert(start) {
            continue;
        }
        let mut pts = vec![edge_crossing(start, xs, ys, grid, level)];
        let mut cur = start;
        while let Some(&nxt) = next_edge.get(&cur) {
            pts.push(edge_crossing(nxt, xs, ys, grid, level));
            if !visited.insert(nxt) {
                break;
            }
            cur = nxt;
        }
        let pts = dedup_points(pts, false, x_span, y_span);
        if pts.len() >= 2 {
            open_chains.push(pts);
        }
    }

    // 2. Stitch open chains that touch at an exact vertex crossing split by an adjacent masked cell.
    let mut stitched_open: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut active = open_chains;
    while !active.is_empty() {
        let mut chain = active.remove(0);
        let mut grew = true;
        while grew {
            grew = false;
            let tail = *chain.last().unwrap();
            if let Some(pos) = active
                .iter()
                .position(|other| norm_dist(tail, other[0], x_span, y_span) < 1e-10)
            {
                let other = active.remove(pos);
                chain.extend_from_slice(&other[1..]);
                grew = true;
                continue;
            }
            let head = chain[0];
            if let Some(pos) = active
                .iter()
                .position(|other| norm_dist(*other.last().unwrap(), head, x_span, y_span) < 1e-10)
            {
                let mut other = active.remove(pos);
                other.extend_from_slice(&chain[1..]);
                chain = other;
                grew = true;
            }
        }
        if chain.len() >= 4 && norm_dist(chain[0], *chain.last().unwrap(), x_span, y_span) < 1e-10 {
            let closed_pts = dedup_points(chain, true, x_span, y_span);
            if closed_pts.len() >= 4 {
                closed_chains.push(closed_pts);
            }
        } else if chain.len() >= 2 {
            stitched_open.push(chain);
        }
    }

    // 3. Trace all remaining unvisited edges — every remaining component is a closed loop.
    let mut remaining: Vec<GridEdge> = next_edge
        .keys()
        .copied()
        .filter(|e| !visited.contains(e))
        .collect();
    remaining.sort_unstable();

    for start in remaining {
        if !visited.insert(start) {
            continue;
        }
        let mut pts = vec![edge_crossing(start, xs, ys, grid, level)];
        let mut cur = start;
        while let Some(&nxt) = next_edge.get(&cur) {
            if nxt == start {
                break;
            }
            pts.push(edge_crossing(nxt, xs, ys, grid, level));
            if !visited.insert(nxt) {
                break;
            }
            cur = nxt;
        }
        let pts = dedup_points(pts, true, x_span, y_span);
        if pts.len() >= 4 {
            closed_chains.push(pts);
        }
    }

    let mut out = Vec::with_capacity(stitched_open.len() + closed_chains.len());
    for pts in stitched_open {
        let points = if smooth {
            smooth_polyline(&pts, false)
        } else {
            pts
        };
        if points.len() >= 2 {
            out.push(ContourPolyline {
                points,
                closed: false,
            });
        }
    }
    for pts in closed_chains {
        let points = if smooth {
            smooth_polyline(&pts, true)
        } else {
            pts
        };
        if points.len() >= 4 {
            out.push(ContourPolyline {
                points,
                closed: true,
            });
        }
    }
    out
}

/// Sample a point at normalized arc length `s` along `pts` given cumulative normalized arc lengths
/// `cum_s` (`cum_s[0] == 0.0`, `cum_s.last() == total_len`).
fn sample_at_arc_length(pts: &[(f64, f64)], cum_s: &[f64], s: f64) -> (f64, f64) {
    let total = *cum_s.last().unwrap_or(&0.0);
    let s = s.clamp(0.0, total);
    let idx = cum_s.partition_point(|&v| v < s);
    if idx == 0 {
        return pts[0];
    }
    if idx >= pts.len() {
        return *pts.last().unwrap();
    }
    let s0 = cum_s[idx - 1];
    let s1 = cum_s[idx];
    let ds = s1 - s0;
    let t = if ds > 1e-18 {
        ((s - s0) / ds).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (
        pts[idx - 1].0 + t * (pts[idx].0 - pts[idx - 1].0),
        pts[idx - 1].1 + t * (pts[idx].1 - pts[idx - 1].1),
    )
}

/// Pick a clean interior point along `poly` suitable for an inline contour value label.
///
/// Returns `Some((x, y, angle_deg))` where `(x, y)` is in data coordinates inside
/// `x_range × y_range` (favoring the arc-length midpoint for open contours, smooth low-curvature
/// stretches away from frame borders, and gently horizontal segments for closed loops), and
/// `angle_deg` is the tangent angle in degrees counter-clockwise in normalized
/// `(x_range, y_range)` coordinates, folded into `(-90°, 90°]` so label text always reads upright
/// left-to-right.
///
/// Returns `None` if `poly` is degenerate or lies entirely outside `x_range × y_range`.
pub fn contour_label_placement(
    poly: &ContourPolyline,
    x_range: (f64, f64),
    y_range: (f64, f64),
) -> Option<(f64, f64, f64)> {
    let pts = &poly.points;
    if pts.len() < 2 {
        return None;
    }
    let (xmin, xmax) = (x_range.0.min(x_range.1), x_range.0.max(x_range.1));
    let (ymin, ymax) = (y_range.0.min(y_range.1), y_range.0.max(y_range.1));
    let dx = xmax - xmin;
    let dy = ymax - ymin;
    if !(dx.is_finite() && dy.is_finite() && dx > 0.0 && dy > 0.0) {
        return None;
    }

    let to_uv = |p: (f64, f64)| ((p.0 - xmin) / dx, (p.1 - ymin) / dy);
    let mut cum_s = Vec::with_capacity(pts.len());
    cum_s.push(0.0);
    for w in pts.windows(2) {
        let a = to_uv(w[0]);
        let b = to_uv(w[1]);
        let seg = (b.0 - a.0).hypot(b.1 - a.1);
        cum_s.push(cum_s.last().unwrap() + if seg.is_finite() { seg } else { 0.0 });
    }
    let total_len = *cum_s.last()?;
    if total_len < 1e-6 {
        return None;
    }

    let sample_wrapped = |s: f64| -> (f64, f64) {
        let s_eff = if poly.closed {
            s.rem_euclid(total_len)
        } else {
            s.clamp(0.0, total_len)
        };
        sample_at_arc_length(pts, &cum_s, s_eff)
    };

    let n_samples: usize = 65;
    let delta = (0.04 * total_len).clamp(1e-4, 0.05);
    let mut best: Option<(f64, (f64, f64, f64))> = None;

    let range = if poly.closed {
        0..n_samples
    } else {
        1..(n_samples - 1)
    };
    for k in range {
        let frac = if poly.closed {
            k as f64 / n_samples as f64
        } else {
            k as f64 / (n_samples - 1) as f64
        };
        let s = frac * total_len;
        let cur = sample_wrapped(s);
        if !(cur.0.is_finite() && cur.1.is_finite()) {
            continue;
        }
        let (u, v) = to_uv(cur);
        let margin = u.min(1.0 - u).min(v).min(1.0 - v);
        if margin <= 0.0 {
            continue;
        }

        let prev = sample_wrapped(s - delta);
        let next = sample_wrapped(s + delta);
        let (u0, v0) = to_uv(prev);
        let (u2, v2) = to_uv(next);
        let (du, dv) = (u2 - u0, v2 - v0);
        let tan_len = du.hypot(dv);
        if tan_len < 1e-12 {
            continue;
        }

        let mut angle = dv.atan2(du).to_degrees();
        if angle > 90.0 {
            angle -= 180.0;
        } else if angle <= -90.0 {
            angle += 180.0;
        }

        // Local turning estimate in [0, 2]
        let v1 = (u - u0, v - v0);
        let v2_vec = (u2 - u, v2 - v);
        let l1 = v1.0.hypot(v1.1);
        let l2 = v2_vec.0.hypot(v2_vec.1);
        let turn = if l1 > 1e-12 && l2 > 1e-12 {
            let cos_t = ((v1.0 * v2_vec.0 + v1.1 * v2_vec.1) / (l1 * l2)).clamp(-1.0, 1.0);
            1.0 - cos_t
        } else {
            0.0
        };

        let border_score = (margin / 0.12).min(1.0);
        let straight_score = 1.0 / (1.0 + 8.0 * turn);
        let horiz_score = 1.0 - 0.25 * (angle.abs() / 90.0);

        let score = if poly.closed {
            border_score * (0.60 * straight_score + 0.25 * horiz_score + 0.15 * margin.min(0.5))
        } else {
            let mid_score = 1.0 - (2.0 * (frac - 0.5)).powi(2);
            border_score * (0.50 * mid_score + 0.35 * straight_score + 0.15 * horiz_score)
        };

        if best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, (cur.0, cur.1, angle)));
        }
    }

    best.map(|(_, res)| res)
}

/// Interpolate arbitrary scattered `(x, y, z)` points onto a regular `(nx × ny)` grid using
/// exact Delaunay triangulation ([`crate::render::delaunay::triangulate`]).
///
/// - Grid centers outside the convex hull of the scattered points receive `f64::NAN`, keeping
///   unpopulated kinematic corners cleanly masked (rather than zero-filled).
/// - When `log_z == true` and all finite input `z` values are strictly positive, linear
///   barycentric interpolation is performed in `ln(z)` and exponentiated back so exponential
///   cross-section / upper-limit surfaces are reconstructed accurately.
/// - Non-finite input points are ignored; returns `Err` if fewer than 3 unique non-collinear
///   points remain or grid parameters are invalid.
pub fn delaunay_to_grid(
    points: &[(f64, f64, f64)],
    nx: usize,
    ny: usize,
    x_range: Option<(f64, f64)>,
    y_range: Option<(f64, f64)>,
    log_z: bool,
) -> Result<RegularGrid, String> {
    if nx == 0 || ny == 0 {
        return Err("delaunay_to_grid: nx and ny must both be positive".into());
    }

    let valid: Vec<(f64, f64, f64)> = points
        .iter()
        .copied()
        .filter(|&(x, y, z)| x.is_finite() && y.is_finite() && z.is_finite())
        .collect();
    if valid.len() < 3 {
        return Err(format!(
            "delaunay_to_grid: need at least 3 finite scattered points, got {}",
            valid.len()
        ));
    }

    let (data_xmin, data_xmax) = valid.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(lo, hi), &(x, _, _)| (lo.min(x), hi.max(x)),
    );
    let (data_ymin, data_ymax) = valid.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(lo, hi), &(_, y, _)| (lo.min(y), hi.max(y)),
    );

    if !(data_xmax > data_xmin && data_ymax > data_ymin) {
        return Err("delaunay_to_grid: scattered points have zero x or y span".into());
    }

    let (xmin, xmax) = match x_range {
        Some((lo, hi)) if lo.is_finite() && hi.is_finite() && hi > lo => (lo, hi),
        Some((lo, hi)) => return Err(format!("delaunay_to_grid: invalid x_range ({lo}, {hi})")),
        None => (data_xmin, data_xmax),
    };
    let (ymin, ymax) = match y_range {
        Some((lo, hi)) if lo.is_finite() && hi.is_finite() && hi > lo => (lo, hi),
        Some((lo, hi)) => return Err(format!("delaunay_to_grid: invalid y_range ({lo}, {hi})")),
        None => (data_ymin, data_ymax),
    };

    // Normalize input points onto [-0.5, 0.5]^2 just like `delaunay::Interpolator`.
    let ox = -0.5 * (data_xmin + data_xmax);
    let sx = 1.0 / (data_xmax - data_xmin);
    let oy = -0.5 * (data_ymin + data_ymax);
    let sy = 1.0 / (data_ymax - data_ymin);

    let norm_pts: Vec<[f64; 2]> = valid
        .iter()
        .map(|&(x, y, _)| [(x + ox) * sx, (y + oy) * sy])
        .collect();
    let tris = delaunay::triangulate(&norm_pts);
    if tris.is_empty() {
        return Err("delaunay_to_grid: scattered points are collinear or degenerate".into());
    }

    let use_log = log_z && valid.iter().all(|&(_, _, z)| z > 0.0);
    let z_work: Vec<f64> = if use_log {
        valid.iter().map(|&(_, _, z)| z.ln()).collect()
    } else {
        valid.iter().map(|&(_, _, z)| z).collect()
    };

    let x_edges: Vec<f64> = (0..=nx)
        .map(|i| {
            if i == nx {
                xmax
            } else {
                xmin + (xmax - xmin) * i as f64 / nx as f64
            }
        })
        .collect();
    let y_edges: Vec<f64> = (0..=ny)
        .map(|j| {
            if j == ny {
                ymax
            } else {
                ymin + (ymax - ymin) * j as f64 / ny as f64
            }
        })
        .collect();
    let x_centers: Vec<f64> = (0..nx)
        .map(|i| 0.5 * (x_edges[i] + x_edges[i + 1]))
        .collect();
    let y_centers: Vec<f64> = (0..ny)
        .map(|j| 0.5 * (y_edges[j] + y_edges[j + 1]))
        .collect();

    let norm_xc: Vec<f64> = x_centers.iter().map(|&x| (x + ox) * sx).collect();
    let norm_yc: Vec<f64> = y_centers.iter().map(|&y| (y + oy) * sy).collect();

    let mut values = vec![vec![f64::NAN; nx]; ny];

    const BOX_EPS: f64 = 1e-12;
    const INSIDE_EPS: f64 = -1e-12;
    let cross = |u: [f64; 2], v: [f64; 2]| u[0] * v[1] - u[1] * v[0];
    let sub = |u: [f64; 2], v: [f64; 2]| [u[0] - v[0], u[1] - v[1]];

    // Rasterize each Delaunay triangle onto only the grid cells inside its bounding box:
    // O(nx*ny + n_tris) instead of O(nx*ny*n_tris), preserving first-triangle-wins order.
    for &[a, b, c] in &tris {
        let (pa, pb, pc) = (norm_pts[a], norm_pts[b], norm_pts[c]);
        let det = cross(sub(pa, pc), sub(pb, pc));
        if det.abs() <= 1e-30 {
            continue;
        }
        let inv = 1.0 / det;

        let tx_min = pa[0].min(pb[0]).min(pc[0]) - BOX_EPS;
        let tx_max = pa[0].max(pb[0]).max(pc[0]) + BOX_EPS;
        let ty_min = pa[1].min(pb[1]).min(pc[1]) - BOX_EPS;
        let ty_max = pa[1].max(pb[1]).max(pc[1]) + BOX_EPS;

        let i_lo = norm_xc.partition_point(|&v| v < tx_min);
        let i_hi = norm_xc.partition_point(|&v| v <= tx_max);
        let j_lo = norm_yc.partition_point(|&v| v < ty_min);
        let j_hi = norm_yc.partition_point(|&v| v <= ty_max);

        let (za, zb, zc) = (z_work[a], z_work[b], z_work[c]);
        let e_ac = sub(pa, pc);
        let e_bc = sub(pb, pc);

        for j in j_lo..j_hi {
            let qy = norm_yc[j];
            for i in i_lo..i_hi {
                if !values[j][i].is_nan() {
                    continue;
                }
                let q = [norm_xc[i], qy];
                let d_qc = sub(q, pc);
                let wa = cross(d_qc, e_bc) * inv;
                let wb = cross(e_ac, d_qc) * inv;
                let wc = 1.0 - wa - wb;
                if wa >= INSIDE_EPS && wb >= INSIDE_EPS && wc >= INSIDE_EPS {
                    let v = wa * za + wb * zb + wc * zc;
                    values[j][i] = if use_log { v.exp() } else { v };
                }
            }
        }
    }

    Ok(RegularGrid {
        x_edges,
        y_edges,
        x_centers,
        y_centers,
        values,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytic_circle_extracts_single_closed_loop_raw_and_smoothed() {
        let n = 41;
        let xs: Vec<f64> = (0..n)
            .map(|i| -2.0 + 4.0 * i as f64 / (n - 1) as f64)
            .collect();
        let ys = xs.clone();
        let grid: Vec<Vec<f64>> = ys
            .iter()
            .map(|&y| xs.iter().map(|&x| x * x + y * y).collect())
            .collect();
        let r = 1.15;
        let level = r * r;

        let raw = extract_contours(&xs, &ys, &grid, level, false);
        assert_eq!(
            raw.len(),
            1,
            "expected a single closed loop, got {}",
            raw.len()
        );
        assert!(raw[0].closed);
        assert_eq!(raw[0].points.first(), raw[0].points.last());
        assert!(raw[0].points.len() > 20);
        for &(x, y) in &raw[0].points {
            let rad = x.hypot(y);
            assert!((rad - r).abs() < 0.02, "raw radius {rad} deviated from {r}");
        }

        let smoothed = extract_contours(&xs, &ys, &grid, level, true);
        assert_eq!(smoothed.len(), 1);
        assert!(smoothed[0].closed);
        assert_eq!(smoothed[0].points.first(), smoothed[0].points.last());
        assert!(smoothed[0].points.len() > raw[0].points.len());
        // Smoothness check across the entire closed loop INCLUDING across the wrap seam!
        let pts = &smoothed[0].points;
        let m = pts.len() - 1; // exclude duplicate closing vertex
        for k in 0..m {
            let p0 = pts[(k + m - 1) % m];
            let p1 = pts[k];
            let p2 = pts[(k + 1) % m];
            let u = (p1.0 - p0.0, p1.1 - p0.1);
            let v = (p2.0 - p1.0, p2.1 - p1.1);
            let cos_t = (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1));
            assert!(cos_t > 0.95, "kink at index {k}: cos={cos_t}");
            let rad = p1.0.hypot(p1.1);
            assert!(
                (rad - r).abs() < 0.015,
                "smoothed radius {rad} deviated from {r}"
            );
        }

        // Inline label placement should sit cleanly on the circle interior with shallow angle.
        let (lx, ly, ang) = contour_label_placement(&smoothed[0], (-2.0, 2.0), (-2.0, 2.0))
            .expect("label placement should succeed");
        assert!(
            (lx.hypot(ly) - r).abs() < 0.02,
            "label ({lx}, {ly}) not on circle"
        );
        assert!(ang > -90.0 && ang <= 90.0, "angle {ang} out of (-90, 90]");
    }

    #[test]
    fn masked_nan_corners_produce_clean_open_contour() {
        let n = 25;
        let xs: Vec<f64> = (0..n)
            .map(|i| -2.0 + 4.0 * i as f64 / (n - 1) as f64)
            .collect();
        let ys = xs.clone();
        // Circle x^2 + y^2 = 1.0^2 with upper-right quadrant (x > 0.2 && y > 0.2) masked to NaN!
        let grid: Vec<Vec<f64>> = ys
            .iter()
            .map(|&y| {
                xs.iter()
                    .map(|&x| {
                        if x > 0.2 && y > 0.2 {
                            f64::NAN
                        } else {
                            x * x + y * y
                        }
                    })
                    .collect()
            })
            .collect();

        let contours = extract_contours(&xs, &ys, &grid, 1.0, true);
        assert_eq!(
            contours.len(),
            1,
            "masked quadrant should open the circle into 1 open polyline"
        );
        assert!(!contours[0].closed);
        assert!(contours[0]
            .points
            .iter()
            .all(|&(x, y)| x.is_finite() && y.is_finite()));
        // Must NOT draw through the masked upper-right corner!
        assert!(contours[0]
            .points
            .iter()
            .all(|&(x, y)| !(x > 0.35 && y > 0.35)));
    }

    #[test]
    fn saddle_cell_asymptotic_decider_is_consistent() {
        // 2x2 grid with saddle: BL=2, BR=0, TR=2, TL=0
        let xs = [0.0, 1.0];
        let ys = [0.0, 1.0];
        let grid = vec![vec![2.0, 0.0], vec![0.0, 2.0]];
        // At level = 0.5, saddle value is (2*2 - 0*0)/(2+2-0-0) = 1.0 >= 0.5 -> separates low corners
        let c_low = extract_contours(&xs, &ys, &grid, 0.5, false);
        assert_eq!(c_low.len(), 2);
        // At level = 1.5, saddle value 1.0 < 1.5 -> separates high corners
        let c_high = extract_contours(&xs, &ys, &grid, 1.5, false);
        assert_eq!(c_high.len(), 2);
    }

    #[test]
    fn exact_vertex_equality_contour_stays_connected() {
        // Diamond |x| + |y| = 1 hits grid vertices exactly at (±1, 0) and (0, ±1)
        let xs: [f64; 5] = [-2.0, -1.0, 0.0, 1.0, 2.0];
        let ys: [f64; 5] = [-2.0, -1.0, 0.0, 1.0, 2.0];
        let grid: Vec<Vec<f64>> = ys
            .iter()
            .map(|&y| xs.iter().map(|&x| x.abs() + y.abs()).collect())
            .collect();
        let c = extract_contours(&xs, &ys, &grid, 1.0, false);
        assert_eq!(c.len(), 1);
        assert!(c[0].closed);
        assert_eq!(c[0].points.len(), 5); // 4 corners + closing copy
    }

    #[test]
    fn contour_label_placement_straight_diagonal_and_outside() {
        let diag = ContourPolyline {
            points: vec![(0.0, 0.0), (100.0, 10.0)],
            closed: false,
        };
        let (x, y, ang) = contour_label_placement(&diag, (0.0, 100.0), (0.0, 10.0)).unwrap();
        assert!((x - 50.0).abs() < 1e-6);
        assert!((y - 5.0).abs() < 1e-6);
        assert!(
            (ang - 45.0).abs() < 1e-6,
            "expected 45 deg in normalized axes, got {ang}"
        );

        // Completely outside range returns None
        let outside = ContourPolyline {
            points: vec![(200.0, 20.0), (300.0, 30.0)],
            closed: false,
        };
        assert!(contour_label_placement(&outside, (0.0, 100.0), (0.0, 10.0)).is_none());
    }

    #[test]
    fn delaunay_to_grid_recovers_exact_linear_plane_and_masks_outside_hull() {
        // Triangle hull: vertices at (0, 0), (10, 0), (10, 10) -> upper-left corner (x < y) is outside!
        // Exact plane z = 2.0 * x - 3.0 * y + 5.0 (note z crosses 0.0 inside/near edges too!)
        let f = |x: f64, y: f64| 2.0 * x - 3.0 * y + 5.0;
        let pts = vec![
            (0.0, 0.0, f(0.0, 0.0)),
            (10.0, 0.0, f(10.0, 0.0)),
            (10.0, 10.0, f(10.0, 10.0)),
            (5.0, 0.0, f(5.0, 0.0)),
            (10.0, 5.0, f(10.0, 5.0)),
            (7.0, 3.0, f(7.0, 3.0)),
            (3.0, 1.0, f(3.0, 1.0)),
        ];
        let g =
            delaunay_to_grid(&pts, 20, 20, Some((0.0, 10.0)), Some((0.0, 10.0)), false).unwrap();
        assert_eq!(g.x_edges.len(), 21);
        assert_eq!(g.y_edges.len(), 21);
        assert_eq!(g.x_centers.len(), 20);
        assert_eq!(g.y_centers.len(), 20);
        assert_eq!(g.values.len(), 20);

        let mut inside_count = 0usize;
        let mut nan_count = 0usize;
        for (j, &y) in g.y_centers.iter().enumerate() {
            for (i, &x) in g.x_centers.iter().enumerate() {
                let v = g.values[j][i];
                if y > x + 1e-9 {
                    assert!(
                        v.is_nan(),
                        "expected NaN outside triangle at ({x}, {y}), got {v}"
                    );
                    nan_count += 1;
                } else if y < x - 1e-9 {
                    assert!(
                        (v - f(x, y)).abs() < 1e-10,
                        "exact linear recovery failed at ({x}, {y}): got {v}, expected {}",
                        f(x, y)
                    );
                    inside_count += 1;
                }
            }
        }
        assert!(inside_count > 150 && nan_count > 150);
    }

    #[test]
    fn delaunay_to_grid_preserves_exact_zero_inside_hull() {
        // Plane z = x - y hits exact 0.0 inside the square [0, 10] x [0, 10]; must NOT become NaN!
        let pts = vec![
            (0.0, 0.0, 0.0),
            (10.0, 0.0, 10.0),
            (10.0, 10.0, 0.0),
            (0.0, 10.0, -10.0),
            (5.0, 5.0, 0.0),
        ];
        let g = delaunay_to_grid(&pts, 11, 11, None, None, false).unwrap();
        // Center cell (i=5, j=5) has x=5.0, y=5.0 -> exact z = 0.0
        let center = g.values[5][5];
        assert!(center.is_finite() && center.abs() < 1e-12, "got {center}");
    }

    #[test]
    fn delaunay_to_grid_log_z_recovers_exponential_surface() {
        // z(x, y) = exp(0.2*x - 0.1*y + 1.0)
        let f = |x: f64, y: f64| (0.2 * x - 0.1 * y + 1.0).exp();
        let pts = vec![
            (0.0, 0.0, f(0.0, 0.0)),
            (10.0, 0.0, f(10.0, 0.0)),
            (10.0, 10.0, f(10.0, 10.0)),
            (0.0, 10.0, f(0.0, 10.0)),
            (4.0, 6.0, f(4.0, 6.0)),
        ];
        let g = delaunay_to_grid(&pts, 10, 10, None, None, true).unwrap();
        for (j, &y) in g.y_centers.iter().enumerate() {
            for (i, &x) in g.x_centers.iter().enumerate() {
                let expected = f(x, y);
                let got = g.values[j][i];
                let rel = (got - expected).abs() / expected;
                assert!(
                    rel < 1e-10,
                    "log_z recovery failed at ({x}, {y}): got {got}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn delaunay_to_grid_rejects_degenerate_inputs() {
        assert!(delaunay_to_grid(&[], 10, 10, None, None, false).is_err());
        assert!(delaunay_to_grid(
            &[(0.0, 0.0, 1.0), (1.0, 1.0, 2.0), (2.0, 2.0, 3.0)],
            10,
            10,
            None,
            None,
            false
        )
        .is_err());
        assert!(delaunay_to_grid(
            &[(0.0, 0.0, 1.0), (1.0, 0.0, 2.0), (0.0, 1.0, 3.0)],
            0,
            10,
            None,
            None,
            false
        )
        .is_err());
    }
}
