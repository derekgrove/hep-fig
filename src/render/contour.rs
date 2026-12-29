//! Marching-squares iso-contour extraction (chained, smoothed, and labeled) and scattered
//! Delaunay-to-regular-grid interpolation.
//!
//! Designed for 2D HEP exclusion contours, significance maps, acceptance×efficiency tables, and
//! arbitrary scattered `(x, y, z)` HEPData grids with masked/unpopulated kinematic corners.

use std::collections::{BTreeMap, BTreeSet};

use super::curve;
use super::delaunay::{self, bounds, cross, sub, Scale};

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum GridEdge {
    /// Horizontal edge between `(i, j)` and `(i + 1, j)`.
    Horiz(usize, usize),
    /// Vertical edge between `(i, j)` and `(i, j + 1)`.
    Vert(usize, usize),
}

/// Relative distance threshold below which two contour vertices are treated as coincident.
const SAME: f64 = 1e-10;

/// Scalar 2D grid and target iso-contour level.
struct Field<'a> {
    xs: &'a [f64],
    ys: &'a [f64],
    grid: &'a [Vec<f64>],
    level: f64,
    /// Grid `(x_span, y_span)` for normalized coincidence checks.
    span: (f64, f64),
}

impl Field<'_> {
    /// Linearly interpolates the contour crossing along `edge` from its lower/left endpoint.
    fn crossing(&self, edge: GridEdge) -> (f64, f64) {
        let along = |a: f64, b: f64| {
            let d = b - a;
            if d.abs() > 1e-30 {
                ((self.level - a) / d).clamp(0.0, 1.0)
            } else {
                0.5
            }
        };
        let (xs, ys, grid) = (self.xs, self.ys, self.grid);
        match edge {
            GridEdge::Horiz(i, j) => {
                let t = along(grid[j][i], grid[j][i + 1]);
                (xs[i] + t * (xs[i + 1] - xs[i]), ys[j])
            }
            GridEdge::Vert(i, j) => {
                let t = along(grid[j][i], grid[j + 1][i]);
                (xs[i], ys[j] + t * (ys[j + 1] - ys[j]))
            }
        }
    }

    /// Builds directed cell contour edges mapping each entry `GridEdge` to its exit `GridEdge`,
    /// oriented with values `>= level` on the left (at most one outgoing and incoming edge per crossing).
    fn segments(&self) -> BTreeMap<GridEdge, GridEdge> {
        let mut next = BTreeMap::new();
        for j in 0..self.ys.len() - 1 {
            for i in 0..self.xs.len() - 1 {
                // Corners ordered CCW from bottom-left; side k runs from corner k to corner (k + 1) % 4.
                let v = [
                    self.grid[j][i],
                    self.grid[j][i + 1],
                    self.grid[j + 1][i + 1],
                    self.grid[j + 1][i],
                ];
                let ends = [self.xs[i], self.xs[i + 1], self.ys[j], self.ys[j + 1]];
                if !v.iter().chain(&ends).all(|v| v.is_finite()) {
                    continue;
                }
                let sides = [
                    GridEdge::Horiz(i, j),
                    GridEdge::Vert(i + 1, j),
                    GridEdge::Horiz(i, j + 1),
                    GridEdge::Vert(i, j),
                ];
                let high = v.map(|v| v >= self.level);
                // Asymptotic decider: connect opposite high corners across a saddle when the
                // bilinear saddle value exceeds `level` (equivalent to the high-corner product exceeding the low-corner product).
                let product = |k: usize| (v[k] - self.level) * (v[k + 2] - self.level);
                let saddle = high[0] == high[2] && high[1] == high[3] && high[0] != high[1];
                let (above, below) = if high[0] { (0, 1) } else { (1, 0) };
                let apart = saddle && product(above) < product(below);
                for k in 0..4 {
                    // Enter on an edge transitioning high -> low; exit on the matching low -> high edge.
                    if high[k] && !high[(k + 1) % 4] {
                        let back = |n: &usize| high[(k + n + 1) % 4];
                        let turn = if apart {
                            3
                        } else {
                            (1..4).find(back).unwrap_or(3)
                        };
                        next.insert(sides[k], sides[(k + turn) % 4]);
                    }
                }
            }
        }
        next
    }

    /// Follows directed edge crossings starting at `start`, removing visited edges from `next`.
    fn trace(
        &self,
        start: GridEdge,
        next: &mut BTreeMap<GridEdge, GridEdge>,
        closed: bool,
    ) -> Vec<(f64, f64)> {
        let mut points = vec![self.crossing(start)];
        let mut edge = start;
        while let Some(following) = next.remove(&edge) {
            points.push(self.crossing(following));
            edge = following;
        }
        self.dedup(points, closed)
    }

    /// Returns whether `a` and `b` coincide within normalized tolerance [`SAME`].
    fn same(&self, a: (f64, f64), b: (f64, f64)) -> bool {
        ((a.0 - b.0) / self.span.0).hypot((a.1 - b.1) / self.span.1) < SAME
    }

    /// Deduplicates consecutive near-coincident points; closed loops repeat their first vertex at the end.
    fn dedup(&self, mut points: Vec<(f64, f64)>, closed: bool) -> Vec<(f64, f64)> {
        points.dedup_by(|p, previous| self.same(*previous, *p));
        if closed {
            while points.len() > 1 && self.same(points[0], points[points.len() - 1]) {
                points.pop();
            }
            if points.len() >= 3 {
                points.push(points[0]);
            }
        }
        points
    }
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
    let (xmin, xmax) = bounds(unique.iter().map(|p| p.0));
    let (ymin, ymax) = bounds(unique.iter().map(|p| p.1));
    let sx = if xmax > xmin { xmax - xmin } else { 1.0 };
    let sy = if ymax > ymin { ymax - ymin } else { 1.0 };
    let (first, last) = (pts[0], pts[pts.len() - 1]);

    // `curve::smooth_curve` auto-closes polylines whose endpoints are within 1% of span; smooth
    // nearly-closed open contours directly here to keep them open.
    if !closed && ((first.0 - last.0).abs() / sx) < 0.01 && ((first.1 - last.1).abs() / sy) < 0.01 {
        let scaled: Vec<(f64, f64)> = pts
            .iter()
            .map(|&(x, y)| ((x - xmin) / sx, (y - ymin) / sy))
            .collect();
        let mut out: Vec<(f64, f64)> = curve::spline(&scaled, false, f64::hypot)
            .into_iter()
            .map(|(x, y)| (xmin + x * sx, ymin + y * sy))
            .collect();
        out.pop();
        out.push(last);
        return out;
    }

    let (pad_x, pad_y) = (sx * 10.0, sy * 10.0);
    let frame = (xmin - pad_x, ymin - pad_y, xmax + pad_x, ymax + pad_y);
    let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().copied().unzip();
    let pieces = curve::smooth_curve(&xs, &ys, frame);
    let whole = pieces.len() == 1;
    let Some(mut out) = pieces.into_iter().max_by_key(Vec::len) else {
        return pts.to_vec();
    };
    if whole && closed && out.first() != out.last() {
        out.push(out[0]);
    }
    out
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

    let finite = |v: &[f64]| bounds(v.iter().copied().filter(|v| v.is_finite()));
    let ((x_min, x_max), (y_min, y_max)) = (finite(xs), finite(ys));
    if !(x_min.is_finite() && y_min.is_finite()) {
        return Vec::new();
    }
    let field = Field {
        xs,
        ys,
        grid,
        level,
        span: ((x_max - x_min).max(1e-12), (y_max - y_min).max(1e-12)),
    };
    let mut next = field.segments();

    // 1. Trace open chains starting from edges with in-degree 0.
    let reached: BTreeSet<GridEdge> = next.values().copied().collect();
    let starts: Vec<GridEdge> = next
        .keys()
        .copied()
        .filter(|e| !reached.contains(e))
        .collect();
    let mut chains: Vec<Vec<(f64, f64)>> = starts
        .into_iter()
        .map(|start| field.trace(start, &mut next, false))
        .filter(|points| points.len() >= 2)
        .collect();

    // 2. Stitch open chains that touch at an exact vertex crossing split by an adjacent masked cell.
    let (mut open, mut loops) = (Vec::new(), Vec::new());
    while !chains.is_empty() {
        let mut chain = chains.remove(0);
        loop {
            let (head, tail) = (chain[0], chain[chain.len() - 1]);
            if let Some(k) = chains.iter().position(|c| field.same(tail, c[0])) {
                chain.extend_from_slice(&chains.remove(k)[1..]);
            } else if let Some(k) = chains.iter().position(|c| field.same(c[c.len() - 1], head)) {
                let mut before = chains.remove(k);
                before.extend_from_slice(&chain[1..]);
                chain = before;
            } else {
                break;
            }
        }
        if chain.len() >= 4 && field.same(chain[0], chain[chain.len() - 1]) {
            loops.push(field.dedup(chain, true));
        } else {
            open.push(chain);
        }
    }

    // 3. Remaining unvisited edges form closed loops.
    while let Some((&start, _)) = next.first_key_value() {
        loops.push(field.trace(start, &mut next, true));
    }

    let mut out = Vec::with_capacity(open.len() + loops.len());
    for (chains, closed, least) in [(open, false, 2), (loops, true, 4)] {
        for mut points in chains.into_iter().filter(|points| points.len() >= least) {
            if smooth {
                points = smooth_polyline(&points, closed);
            }
            if points.len() >= least {
                out.push(ContourPolyline { points, closed });
            }
        }
    }
    out
}

/// Samples `pts` at arc length `s` given cumulative arc lengths `lengths`.
fn sample_at_arc_length(pts: &[(f64, f64)], lengths: &[f64], s: f64) -> (f64, f64) {
    let k = lengths.partition_point(|&v| v < s);
    if k == 0 || k >= pts.len() {
        return pts[k.min(pts.len() - 1)];
    }
    let (a, b) = (pts[k - 1], pts[k]);
    let (from, ds) = (lengths[k - 1], lengths[k] - lengths[k - 1]);
    let t = if ds > 1e-18 {
        ((s - from) / ds).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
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
    let mut lengths = vec![0.0];
    let mut total_len = 0.0;
    for w in pts.windows(2) {
        let (a, b) = (to_uv(w[0]), to_uv(w[1]));
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        if length.is_finite() {
            total_len += length;
        }
        lengths.push(total_len);
    }
    if total_len < 1e-6 {
        return None;
    }
    let sample = |s: f64| {
        let s = if poly.closed {
            s.rem_euclid(total_len)
        } else {
            s
        };
        sample_at_arc_length(pts, &lengths, s.clamp(0.0, total_len))
    };

    let delta = (0.04 * total_len).clamp(1e-4, 0.05);
    let mut best: Option<(f64, (f64, f64, f64))> = None;

    // Sample evenly along the contour, excluding the two endpoints on open curves.
    let (samples, parts) = if poly.closed {
        (0..65, 65.0)
    } else {
        (1..64, 64.0)
    };
    for k in samples {
        let frac = f64::from(k) / parts;
        let s = frac * total_len;
        let cur = sample(s);
        if !(cur.0.is_finite() && cur.1.is_finite()) {
            continue;
        }
        let (u, v) = to_uv(cur);
        let margin = u.min(1.0 - u).min(v).min(1.0 - v);
        if margin <= 0.0 {
            continue;
        }

        let (u0, v0) = to_uv(sample(s - delta));
        let (u2, v2) = to_uv(sample(s + delta));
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
        let (a, b) = ((u - u0, v - v0), (u2 - u, v2 - v));
        let (l1, l2) = (a.0.hypot(a.1), b.0.hypot(b.1));
        let turn = if l1 > 1e-12 && l2 > 1e-12 {
            1.0 - ((a.0 * b.0 + a.1 * b.1) / (l1 * l2)).clamp(-1.0, 1.0)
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

    let data_x = bounds(valid.iter().map(|p| p.0));
    let data_y = bounds(valid.iter().map(|p| p.1));
    if !(data_x.1 > data_x.0 && data_y.1 > data_y.0) {
        return Err("delaunay_to_grid: scattered points have zero x or y span".into());
    }
    let range = |asked: Option<(f64, f64)>, name: &str, data: (f64, f64)| match asked {
        None => Ok(data),
        Some((lo, hi)) if lo.is_finite() && hi.is_finite() && hi > lo => Ok((lo, hi)),
        Some((lo, hi)) => Err(format!(
            "delaunay_to_grid: invalid {name}_range ({lo}, {hi})"
        )),
    };
    let x_range = range(x_range, "x", data_x)?;
    let y_range = range(y_range, "y", data_y)?;

    let (scale_x, scale_y) = (Scale::of(data_x), Scale::of(data_y));
    let norm_pts: Vec<[f64; 2]> = valid
        .iter()
        .map(|&(x, y, _)| [scale_x.apply(x), scale_y.apply(y)])
        .collect();
    let tris = delaunay::triangulate(&norm_pts);
    if tris.is_empty() {
        return Err("delaunay_to_grid: scattered points are collinear or degenerate".into());
    }

    let use_log = log_z && valid.iter().all(|&(_, _, z)| z > 0.0);
    let z_work: Vec<f64> = valid
        .iter()
        .map(|&(_, _, z)| if use_log { z.ln() } else { z })
        .collect();

    let edges = |(lo, hi): (f64, f64), n: usize| -> Vec<f64> {
        let mut edges: Vec<f64> = (0..n)
            .map(|i| lo + (hi - lo) * i as f64 / n as f64)
            .collect();
        edges.push(hi);
        edges
    };
    let centers = |edges: &[f64]| -> Vec<f64> {
        let middle = |w: &[f64]| 0.5 * (w[0] + w[1]);
        edges.windows(2).map(middle).collect()
    };
    let (x_edges, y_edges) = (edges(x_range, nx), edges(y_range, ny));
    let (x_centers, y_centers) = (centers(&x_edges), centers(&y_edges));
    let norm_xc: Vec<f64> = x_centers.iter().map(|&x| scale_x.apply(x)).collect();
    let norm_yc: Vec<f64> = y_centers.iter().map(|&y| scale_y.apply(y)).collect();

    let mut values = vec![vec![f64::NAN; nx]; ny];

    const BOX_EPS: f64 = 1e-12;
    const INSIDE_EPS: f64 = -1e-12;

    // Rasterize each Delaunay triangle onto only the grid cells inside its bounding box:
    // O(nx*ny + n_tris) instead of O(nx*ny*n_tris), preserving first-triangle-wins order.
    for t in &tris {
        let corners = t.map(|k| norm_pts[k]);
        let [pa, pb, pc] = corners;
        if cross(sub(pa, pc), sub(pb, pc)).abs() <= 1e-30 {
            continue;
        }
        // Grid cell center indices covered by the triangle's bounding box along one axis.
        let within = |centers: &[f64], axis: usize| {
            let (lo, hi) = bounds(corners.iter().map(|p| p[axis]));
            let first = centers.partition_point(|&v| v < lo - BOX_EPS);
            first..centers.partition_point(|&v| v <= hi + BOX_EPS)
        };
        for j in within(&norm_yc, 1) {
            for i in within(&norm_xc, 0) {
                if !values[j][i].is_nan() {
                    continue;
                }
                let w = delaunay::weights([norm_xc[i], norm_yc[j]], corners);
                if w.iter().all(|&w| w >= INSIDE_EPS) {
                    let v = w[0] * z_work[t[0]] + w[1] * z_work[t[1]] + w[2] * z_work[t[2]];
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
