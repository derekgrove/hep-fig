//! Delaunay triangulation and the linear interpolation `TGraph2D::Interpolate` does with it.
//!
//! Behaviour (as ROOT 6.30's `TGraph2D::Interpolate` behaves):
//! - `Interpolator::new(x, y, z)` uses the first n = min(len) points. With n = 0, or with all x equal or all y equal,
//!   there are no triangles and every interpolation is 0.
//! - Coordinates are normalised per axis before triangulating: v' = (v + o) * s, with o = -(max + min) / 2 and
//!   s = 1 / (max - min).
//! - The normalised points are Delaunay-triangulated. Where four or more points are cocircular (every cell of a
//!   regular grid), more than one triangulation is Delaunay, and the interpolated values inside such a cell depend on
//!   the diagonal; the choice below is ROOT's.
//! - `interpolate(x, y)`: normalise the query the same way; inside a triangle, the plane through its three
//!   (x', y', z) vertices; outside the triangulation, 0.
//!
//! The triangulation is the divide-and-conquer algorithm of Lee and Schachter (1980), with the edge structure and
//! merge step of Guibas and Stolfi (1985) and Dwyer's (1987) alternating cuts, on exact orientation and in-circle
//! predicates (the `robust` crate). It was written from those papers; the conventions that decide among equally
//! Delaunay triangulations were found by black-box comparison with the previous implementation (a port of ROOT's):
//! - the points are ordered by (x, y); of duplicated points the first given is kept;
//! - the whole set is cut by a vertical line, each half by a horizontal one, and so on alternately: n points are
//!   split after the first n / 2 (rounded down) in (x, y) order at a vertical cut, in (y, x) order at a horizontal
//!   one; two or three points are joined directly;
//! - halves are zipped together starting from their common tangent at the bottom (vertical cut) or on the right
//!   (horizontal cut: the same merge turned a quarter turn);
//! - while zipping, an edge is deleted only when the next point is strictly inside the circle, and when both
//!   candidate points are on the circle the one from the first half (left, or lower) is taken.
//!
//! A point is inside a triangle when its three barycentric weights are all above -2^-50, so points on an edge, or
//! outside it by a few units in the last place, are inside. Values are bit-identical to the previous
//! implementation's where both compute the weights from the same corner of the triangle; which corner it used
//! follows its internal bookkeeping, not geometry, so elsewhere values can differ in the last bits (relative
//! differences up to a few 1e-14 in the tests), and where a point lies on a line of three input points, which the
//! normalisation's rounding can turn into a sliver triangle, the two can disagree outright.

use robust::Coord;

/// Points closer to a triangle than this (in barycentric weight) count as inside it.
const INSIDE: f64 = -1.0 / (1u64 << 50) as f64;
/// Only triangles whose bounding box, widened by this (normalised units), holds the point are tried: wide enough for
/// every point the weights accept, except along a sliver (three points on a line, made a triangle by the rounding
/// of the normalisation), whose weights are meaningless far from it.
const BOX: f64 = 1e-12;

fn coord(p: [f64; 2]) -> Coord<f64> {
    Coord { x: p[0], y: p[1] }
}

/// > 0 when a, b, c turn counterclockwise, < 0 clockwise, 0 on a line (exact).
fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    robust::orient2d(coord(a), coord(b), coord(c))
}

/// > 0 when d is inside the circle through a, b, c (counterclockwise), 0 on it (exact).
fn in_circle(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> f64 {
    robust::incircle(coord(a), coord(b), coord(c), coord(d))
}

/// The direction a set is cut in.
#[derive(Clone, Copy, PartialEq)]
enum Cut {
    /// at a vertical line: left and right halves, ordered by (x, y)
    Vertical,
    /// at a horizontal line: lower and upper halves, ordered by (y, x)
    Horizontal,
}

impl Cut {
    fn key(self, p: [f64; 2]) -> (f64, f64) {
        match self {
            Cut::Vertical => (p[0], p[1]),
            Cut::Horizontal => (p[1], p[0]),
        }
    }
    fn other(self) -> Cut {
        match self {
            Cut::Vertical => Cut::Horizontal,
            Cut::Horizontal => Cut::Vertical,
        }
    }
}

fn by_key(a: (f64, f64), b: (f64, f64)) -> std::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
}

/// A planar subdivision as directed edges: edge `e` and its reverse `e ^ 1` are stored together. Around each point
/// the edges leaving it form a ring in counterclockwise order (`ccw`), with the inverse ring (`cw`).
struct Mesh<'a> {
    pts: &'a [[f64; 2]],
    from: Vec<usize>,
    ccw: Vec<usize>,
    cw: Vec<usize>,
    gone: Vec<bool>,
}

impl<'a> Mesh<'a> {
    fn to(&self, e: usize) -> usize {
        self.from[e ^ 1]
    }
    fn p(&self, v: usize) -> [f64; 2] {
        self.pts[v]
    }
    /// The next edge counterclockwise around the face to the left of `e`.
    fn left_next(&self, e: usize) -> usize {
        self.cw[e ^ 1]
    }
    /// The edge into the origin of `e`, clockwise around the face to its right.
    fn right_prev(&self, e: usize) -> usize {
        self.ccw[e ^ 1]
    }

    fn add_edge(&mut self, a: usize, b: usize) -> usize {
        let e = self.from.len();
        self.from.extend([a, b]);
        self.ccw.extend([e, e + 1]);
        self.cw.extend([e, e + 1]);
        self.gone.extend([false, false]);
        e
    }

    /// Guibas and Stolfi's splice on the rings of edges around points: joins the rings of `a` and `b` when they are
    /// different, splits them when they are the same.
    fn splice(&mut self, a: usize, b: usize) {
        let (na, nb) = (self.ccw[a], self.ccw[b]);
        self.ccw[a] = nb;
        self.ccw[b] = na;
        self.cw[nb] = a;
        self.cw[na] = b;
    }

    /// A new edge from the end of `a` to the start of `b`, inside the face left of both.
    fn join(&mut self, a: usize, b: usize) -> usize {
        let e = self.add_edge(self.to(a), self.from[b]);
        let next = self.left_next(a);
        self.splice(e, next);
        self.splice(e ^ 1, b);
        e
    }

    fn remove(&mut self, e: usize) {
        let (p, q) = (self.cw[e], self.cw[e ^ 1]);
        self.splice(e, p);
        self.splice(e ^ 1, q);
        self.gone[e] = true;
        self.gone[e ^ 1] = true;
    }

    /// `v` strictly to the right of the line along `e`.
    fn right_of(&self, v: usize, e: usize) -> bool {
        orient(self.p(v), self.p(self.to(e)), self.p(self.from[e])) > 0.0
    }
    fn left_of(&self, v: usize, e: usize) -> bool {
        orient(self.p(v), self.p(self.from[e]), self.p(self.to(e))) > 0.0
    }
    fn circle(&self, a: usize, b: usize, c: usize, d: usize) -> f64 {
        in_circle(self.p(a), self.p(b), self.p(c), self.p(d))
    }

    /// Triangulates `ids` (distinct points, in any order); returns an edge of the convex hull with the outside on its
    /// left.
    fn build(&mut self, ids: &mut [usize], cut: Cut) -> usize {
        let pts = self.pts;
        let order =
            |cut: Cut| move |a: &usize, b: &usize| by_key(cut.key(pts[*a]), cut.key(pts[*b]));
        match ids.len() {
            2 => self.add_edge(ids[0], ids[1]),
            3 => {
                ids.sort_by(order(Cut::Vertical));
                let (a, b, c) = (ids[0], ids[1], ids[2]);
                let ab = self.add_edge(a, b);
                let bc = self.add_edge(b, c);
                self.splice(ab ^ 1, bc);
                let turn = orient(pts[a], pts[b], pts[c]);
                if turn != 0.0 {
                    self.join(bc, ab);
                }
                if turn > 0.0 {
                    ab ^ 1
                } else {
                    ab
                }
            }
            n => {
                ids.sort_by(order(cut));
                let (first, second) = ids.split_at_mut(n / 2);
                let a = self.build(first, cut.other());
                let b = self.build(second, cut.other());
                self.merge(a, b, cut)
            }
        }
    }

    /// The edges around the outside of a triangulation, from `h` (outside on its left).
    fn hull(&self, h: usize) -> Vec<usize> {
        let mut out = vec![h];
        let mut e = self.left_next(h);
        while e != h {
            out.push(e);
            e = self.left_next(e);
        }
        out
    }

    /// Joins two triangulations separated by the cut, `a` before `b` in its order (hull edges, outside on the left).
    fn merge(&mut self, a: usize, b: usize, cut: Cut) -> usize {
        let key = |m: &Self, v: usize| cut.key(m.p(v));
        // start from the hull edge leaving the last point of `a` and the one leaving the first point of `b`, and walk
        // both down to the common tangent
        let mut from_a = a;
        for e in self.hull(a) {
            if by_key(key(self, self.from[e]), key(self, self.from[from_a])).is_gt() {
                from_a = e;
            }
        }
        let mut into_b = b;
        for e in self.hull(b) {
            if by_key(key(self, self.to(e)), key(self, self.to(into_b))).is_lt() {
                into_b = e;
            }
        }
        let mut from_b = into_b ^ 1;
        loop {
            if self.left_of(self.from[from_b], from_a) {
                from_a = self.left_next(from_a);
            } else if self.right_of(self.from[from_a], from_b) {
                from_b = self.right_prev(from_b);
            } else {
                break;
            }
        }
        // the cross edge from `b` to `a`; zip upwards
        let mut base = self.join(from_b ^ 1, from_a);
        let tangent = base;
        loop {
            let valid = |m: &Self, e: usize, base: usize| m.right_of(m.to(e), base);
            let mut lc = self.ccw[base ^ 1];
            if valid(self, lc, base) {
                while self.circle(
                    self.to(base),
                    self.from[base],
                    self.to(lc),
                    self.to(self.ccw[lc]),
                ) > 0.0
                {
                    let next = self.ccw[lc];
                    self.remove(lc);
                    lc = next;
                }
            }
            let mut rc = self.cw[base];
            if valid(self, rc, base) {
                while self.circle(
                    self.to(base),
                    self.from[base],
                    self.to(rc),
                    self.to(self.cw[rc]),
                ) > 0.0
                {
                    let next = self.cw[rc];
                    self.remove(rc);
                    rc = next;
                }
            }
            let (l_ok, r_ok) = (valid(self, lc, base), valid(self, rc, base));
            if !l_ok && !r_ok {
                break;
            }
            let take_right = !l_ok
                || (r_ok
                    && self.circle(self.to(lc), self.from[lc], self.from[rc], self.to(rc)) > 0.0);
            base = if take_right {
                self.join(rc, base ^ 1)
            } else {
                self.join(base ^ 1, lc ^ 1)
            };
        }
        tangent
    }

    /// The triangles, counterclockwise from their lowest point in (x, y) order, sorted.
    fn triangles(&self) -> Vec<[usize; 3]> {
        let mut out = Vec::new();
        for e in 0..self.from.len() {
            let (f, g) = (self.left_next(e), self.left_next(self.left_next(e)));
            if self.gone[e] || self.left_next(g) != e {
                continue;
            }
            let t = [self.from[e], self.from[f], self.from[g]];
            let lowest = (0..3).min_by(|&i, &j| {
                by_key(
                    Cut::Vertical.key(self.p(t[i])),
                    Cut::Vertical.key(self.p(t[j])),
                )
            });
            if lowest == Some(0) && orient(self.p(t[0]), self.p(t[1]), self.p(t[2])) > 0.0 {
                out.push(t);
            }
        }
        out.sort_unstable();
        out
    }
}

/// The Delaunay triangles of `pts` (indices into `pts`), each counterclockwise from its lowest point in (x, y)
/// order; for duplicated points, the first.
pub fn triangulate(pts: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let mut ids: Vec<usize> = (0..pts.len()).collect();
    ids.sort_by(|&a, &b| {
        by_key(Cut::Vertical.key(pts[a]), Cut::Vertical.key(pts[b])).then(a.cmp(&b))
    });
    ids.dedup_by(|b, a| pts[*a] == pts[*b]);
    if ids.len() < 3 {
        return Vec::new();
    }
    let mut mesh = Mesh {
        pts,
        from: Vec::new(),
        ccw: Vec::new(),
        cw: Vec::new(),
        gone: Vec::new(),
    };
    mesh.build(&mut ids, Cut::Vertical);
    mesh.triangles()
}

/// Returns `(min, max)` over `values`, or `(INFINITY, NEG_INFINITY)` if empty.
pub(super) fn bounds(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    })
}

/// v' = (v + o) * s, mapping [min, max] onto [-0.5, 0.5].
#[derive(Clone, Copy)]
pub(super) struct Scale {
    o: f64,
    s: f64,
}

impl Scale {
    pub fn of((lo, hi): (f64, f64)) -> Scale {
        Scale {
            o: -(hi + lo) / 2.0,
            s: 1.0 / (hi - lo),
        }
    }
    pub fn apply(self, v: f64) -> f64 {
        (v + self.o) * self.s
    }
}

pub(super) fn cross(u: [f64; 2], v: [f64; 2]) -> f64 {
    u[0] * v[1] - u[1] * v[0]
}

pub(super) fn sub(u: [f64; 2], v: [f64; 2]) -> [f64; 2] {
    [u[0] - v[0], u[1] - v[1]]
}

/// Barycentric weights of `q` in triangle `(a, b, c)`: `wa` and `wb` are cross products relative
/// to `c` divided by twice the signed area, and `wc = 1 - wa - wb`.
pub(super) fn weights(q: [f64; 2], [a, b, c]: [[f64; 2]; 3]) -> [f64; 3] {
    let inv = 1.0 / cross(sub(a, c), sub(b, c));
    let wa = cross(sub(q, c), sub(b, c)) * inv;
    let wb = cross(sub(a, c), sub(q, c)) * inv;
    [wa, wb, 1.0 - wa - wb]
}

/// Delaunay surface interpolator matching ROOT's `TGraph2D`.
pub struct Interpolator {
    pts: Vec<[f64; 2]>,
    z: Vec<f64>,
    tris: Vec<[usize; 3]>,
    /// Per-triangle bounding boxes along x and y, padded by [`BOX`].
    boxes: Vec<[(f64, f64); 2]>,
    sx: Scale,
    sy: Scale,
}

impl Interpolator {
    /// The points (x, y, z) of a TGraph2D, in its order.
    pub fn new(x: &[f64], y: &[f64], z: &[f64]) -> Interpolator {
        let n = x.len().min(y.len()).min(z.len());
        let (x, y, z) = (&x[..n], &y[..n], &z[..n]);
        let flat = |v: &[f64]| v.iter().all(|&a| a == v[0]);
        let scale = |v: &[f64]| Scale::of(bounds(v.iter().copied()));
        let (sx, sy) = (scale(x), scale(y));
        let pts: Vec<[f64; 2]> = x
            .iter()
            .zip(y)
            .map(|(&a, &b)| [sx.apply(a), sy.apply(b)])
            .collect();
        let tris = if flat(x) || flat(y) {
            Vec::new()
        } else {
            triangulate(&pts)
        };
        let extent = |t: &[usize; 3], axis: usize| {
            let (lo, hi) = bounds(t.iter().map(|&k| pts[k][axis]));
            (lo - BOX, hi + BOX)
        };
        let boxes = tris.iter().map(|t| [extent(t, 0), extent(t, 1)]);
        Interpolator {
            boxes: boxes.collect(),
            pts,
            z: z.to_vec(),
            tris,
            sx,
            sy,
        }
    }

    /// The number of triangles.
    pub fn triangles(&self) -> usize {
        self.tris.len()
    }

    /// Evaluates `TGraph2D::Interpolate(x, y)`: linear barycentric interpolation inside the first
    /// Delaunay triangle (in sorted order) containing `(x, y)`, or `0.0` outside the hull.
    ///
    /// Computes `(wa * za + wb * zb) + wc * zc` using barycentric `weights` over vertices `(a, b, c)` ordered
    /// counter-clockwise from the lowest vertex.
    pub fn interpolate(&self, x: f64, y: f64) -> f64 {
        let q = [self.sx.apply(x), self.sy.apply(y)];
        for (t, [(left, right), (low, high)]) in self.tris.iter().zip(&self.boxes) {
            if q[0] < *left || q[0] > *right || q[1] < *low || q[1] > *high {
                continue;
            }
            let w = weights(q, t.map(|k| self.pts[k]));
            if w.iter().all(|&w| w > INSIDE) {
                return w[0] * self.z[t[0]] + w[1] * self.z[t[1]] + w[2] * self.z[t[2]];
            }
        }
        0.0
    }

    /// Evaluates the interpolator on a regular `(xs × ys)` grid, returning `values[ix][iy]` with
    /// cells where `!include(xs[ix], ys[iy])` left as `0.0`.
    ///
    /// Rasterizes each triangle only over cells inside its padded bounding box, producing
    /// bit-identical results to calling [`Self::interpolate`] on every grid cell while avoiding
    /// `O(nx * ny * n_tris)` scans.
    pub(crate) fn interpolate_grid(
        &self,
        xs: &[f64],
        ys: &[f64],
        include: impl Fn(f64, f64) -> bool,
    ) -> Vec<Vec<f64>> {
        let (nx, ny) = (xs.len(), ys.len());
        let mut out = vec![vec![0.0; ny]; nx];
        if self.tris.is_empty() || nx == 0 || ny == 0 {
            return out;
        }
        let qx: Vec<f64> = xs.iter().map(|&x| self.sx.apply(x)).collect();
        let qy: Vec<f64> = ys.iter().map(|&y| self.sy.apply(y)).collect();
        let is_ordered =
            |coords: &[f64]| coords.iter().all(|v| v.is_finite()) && coords.is_sorted();
        let (x_sorted, y_sorted) = (is_ordered(&qx), is_ordered(&qy));

        let mut filled = vec![false; nx * ny];
        for (t, &[(left, right), (low, high)]) in self.tris.iter().zip(&self.boxes) {
            let [a, b, c] = t.map(|k| self.pts[k]);
            let ac = sub(a, c);
            let bc = sub(b, c);
            let inv = 1.0 / cross(ac, bc);
            let (za, zb, zc) = (self.z[t[0]], self.z[t[1]], self.z[t[2]]);

            let x_range = if x_sorted {
                let start = qx.partition_point(|&v| v < left);
                let end = qx.partition_point(|&v| v <= right);
                start..end
            } else {
                0..nx
            };
            let y_range = if y_sorted {
                let start = qy.partition_point(|&v| v < low);
                let end = qy.partition_point(|&v| v <= high);
                start..end
            } else {
                0..ny
            };

            for i in x_range {
                let q0 = qx[i];
                if !x_sorted && (q0 < left || q0 > right) {
                    continue;
                }
                let cx = xs[i];
                let col = &mut out[i];
                let base = i * ny;
                for j in y_range.clone() {
                    let q1 = qy[j];
                    if (!y_sorted && (q1 < low || q1 > high))
                        || filled[base + j]
                        || !include(cx, ys[j])
                    {
                        continue;
                    }
                    let qc = [q0 - c[0], q1 - c[1]];
                    let wa = cross(qc, bc) * inv;
                    let wb = cross(ac, qc) * inv;
                    let wc = 1.0 - wa - wb;
                    if wa > INSIDE && wb > INSIDE && wc > INSIDE {
                        col[j] = wa * za + wb * zb + wc * zc;
                        filled[base + j] = true;
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(nx: usize, ny: usize) -> Vec<[f64; 2]> {
        (0..ny)
            .flat_map(|j| (0..nx).map(move |i| [i as f64, j as f64]))
            .collect()
    }

    #[test]
    fn square_with_centre() {
        let it = Interpolator::new(
            &[0.0, 1.0, 1.0, 0.0, 0.5],
            &[0.0, 0.0, 1.0, 1.0, 0.5],
            &[0.0, 1.0, 2.0, 1.0, 1.0],
        );
        assert_eq!(it.triangles(), 4);
        assert_eq!(it.interpolate(0.25, 0.5), 0.75);
        assert_eq!(it.interpolate(2.0, 0.5), 0.0);
    }

    #[test]
    fn interpolate_grid_matches_pointwise_interpolate_bit_for_bit() {
        let it = Interpolator::new(
            &[0.0, 1.0, 2.0, 0.0, 1.0, 2.0, 0.5, 1.5],
            &[0.0, 0.0, 0.0, 1.5, 1.5, 1.5, 0.7, 0.8],
            &[0.0, 1.2, 0.0, 2.5, 0.0, 3.1, 1.7, 0.9],
        );
        let xs: Vec<f64> = (-2..=22).map(|i| i as f64 * 0.1).collect();
        let ys: Vec<f64> = (-2..=17).map(|j| j as f64 * 0.1).collect();
        let grid = it.interpolate_grid(&xs, &ys, |x, y| x - y >= -0.5);
        for (i, &x) in xs.iter().enumerate() {
            for (j, &y) in ys.iter().enumerate() {
                let expected = if x - y >= -0.5 {
                    it.interpolate(x, y)
                } else {
                    0.0
                };
                assert_eq!(
                    grid[i][j].to_bits(),
                    expected.to_bits(),
                    "mismatch at ({x}, {y}): grid={} vs pointwise={}",
                    grid[i][j],
                    expected
                );
            }
        }
    }

    #[test]
    fn grid_cells_split_like_root() {
        // every cell of a 3 x 3 grid is split from its lower right to its upper left corner
        let t = triangulate(&grid(3, 3));
        let mut sorted: Vec<[usize; 3]> = t
            .iter()
            .map(|t| {
                let mut t = *t;
                t.sort();
                t
            })
            .collect();
        sorted.sort();
        assert_eq!(
            sorted,
            vec![
                [0, 1, 3],
                [1, 2, 4],
                [1, 3, 4],
                [2, 4, 5],
                [3, 4, 6],
                [4, 5, 7],
                [4, 6, 7],
                [5, 7, 8]
            ]
        );
    }

    #[test]
    fn degenerate_inputs() {
        assert_eq!(Interpolator::new(&[], &[], &[]).interpolate(0.0, 0.0), 0.0);
        let line = Interpolator::new(&[1.0, 1.0, 1.0], &[0.0, 1.0, 2.0], &[1.0, 2.0, 3.0]);
        assert_eq!((line.triangles(), line.interpolate(1.0, 1.0)), (0, 0.0));
        let diagonal = Interpolator::new(&[0.0, 1.0, 2.0], &[0.0, 1.0, 2.0], &[1.0, 2.0, 3.0]);
        assert_eq!(diagonal.triangles(), 0);
        assert!(triangulate(&[[0.0, 0.0], [0.0, 0.0], [1.0, 1.0]]).is_empty());
    }
}
