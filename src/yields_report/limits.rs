//! The exclusion contour: lines of r = 1 through the expected 95% CL limit points of a mass plane.

use crate::render::contour::{delaunay_to_grid, extract_contours, ContourPolyline};

/// Fewest and most grid lines per axis.
const GRID: (usize, usize) = (85, 480);
/// A closed ring shorter than this part of the longest line is noise around a single point.
const SMALL_RING: f64 = 0.35;
/// Points of a line are left out while it moves by less than this part of the axes.
const TOLERANCE: f64 = 0.0012;

/// The r = 1 lines through scattered points `[x, y, r]`, longest first; none if all points are on
/// the same side of r = 1.
///
/// The points are joined to triangles (Delaunay), r is interpolated in them along a regular grid,
/// and the lines are read off the grid. They end where the points end.
pub fn lines(points: &[[f64; 3]]) -> Vec<Vec<[f64; 2]>> {
    let mut points: Vec<_> = points.iter().map(|&[x, y, r]| (x, y, r)).collect();
    // Otherwise the last digits of the lines would depend on the order in the file.
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let x = Axis::new(points.iter().map(|p| p.0).collect());
    let y = Axis::new(points.iter().map(|p| p.1).collect());
    let (x_range, y_range) = (Some(x.range), Some(y.range));
    let grid = delaunay_to_grid(&points, x.lines, y.lines, x_range, y_range, false);
    let Ok(grid) = grid else {
        return Vec::new(); // fewer than three points, or all of them in a row
    };

    let (xs, ys) = (&grid.x_centers, &grid.y_centers);
    let mut found = extract_contours(xs, ys, &grid.values, 1.0, false);
    found.sort_by(|a, b| length(b).total_cmp(&length(a)));
    let longest = found.first().map_or(0.0, length);
    found.retain(|line| !line.closed || length(line) >= SMALL_RING * longest);

    let mut lines = Vec::new();
    for line in found {
        let mut kept = vec![line.points[0]];
        simplify(&line.points, (x.span, y.span), &mut kept);
        if kept.len() > 1 {
            let kept = kept.iter().map(|p| [round(p.0), round(p.1)]);
            lines.push(kept.collect());
        }
    }
    lines
}

/// `v` rounded to six significant digits, much finer than a line on the page.
fn round(v: f64) -> f64 {
    format!("{v:.5e}").parse().unwrap_or(v)
}

struct Axis {
    span: f64,
    /// Number of grid lines.
    lines: usize,
    /// Half a cell wider than the points on both sides. The grid lines run through the middle of
    /// the cells, so the outer ones run through the outer points.
    range: (f64, f64),
}

impl Axis {
    fn new(mut values: Vec<f64>) -> Axis {
        values.sort_by(f64::total_cmp);
        let low = values.first().copied().unwrap_or(0.0);
        let high = values.last().copied().unwrap_or(0.0);
        let span = high - low;
        // Two grid lines per smallest step between the points, or a narrow row of points could fall
        // between the lines. Steps below 1e-4 of the axis are rounding.
        let steps = values.windows(2).map(|v| v[1] - v[0]);
        let steps = steps.filter(|step| *step > 1e-4 * span);
        let lines = (2.0 * span / steps.fold(f64::INFINITY, f64::min)).ceil();
        let lines = (lines as usize).clamp(GRID.0, GRID.1);
        let half = 0.5 * span / (lines - 1) as f64;
        let range = (low - half, high + half);
        Axis { span, lines, range }
    }
}

fn length(line: &ContourPolyline) -> f64 {
    let steps = line.points.windows(2);
    steps
        .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
        .sum()
}

/// Douglas-Peucker: adds `line` without its first point to `kept`. Left out are points closer than
/// `TOLERANCE` to the straight line between their neighbours in `kept`, in parts of the axes.
fn simplify(line: &[(f64, f64)], spans: (f64, f64), kept: &mut Vec<(f64, f64)>) {
    let (first, last) = (line[0], line[line.len() - 1]);
    let from_first = |p: (f64, f64)| ((p.0 - first.0) / spans.0, (p.1 - first.1) / spans.1);
    let (dx, dy) = from_first(last);
    let length = dx.hypot(dy);
    let (mut far, mut distance) = (0, 0.0);
    for (i, &p) in line.iter().enumerate() {
        let (px, py) = from_first(p);
        // A closed ring ends where it starts. The distance to that point splits it on the far side.
        let from_line = (px * dy - py * dx).abs() / length;
        let d = if length > 1e-12 {
            from_line
        } else {
            px.hypot(py)
        };
        if d > distance {
            (far, distance) = (i, d);
        }
    }
    if distance > TOLERANCE {
        simplify(&line[..=far], spans, kept);
        simplify(&line[far..], spans, kept);
    } else if length > 1e-12 {
        kept.push(last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points on every crossing of the given columns and rows.
    fn plane(xs: &[f64], ys: &[f64], r: impl Fn(f64, f64) -> f64) -> Vec<[f64; 3]> {
        let row = |y: f64| xs.iter().map(move |&x| (x, y));
        let points = ys.iter().flat_map(|&y| row(y));
        points.map(|(x, y)| [x, y, r(x, y)]).collect()
    }

    const MASSES: [f64; 6] = [100.0, 125.0, 150.0, 175.0, 200.0, 225.0];
    const SPLITTINGS: [f64; 5] = [5.0, 10.0, 20.0, 30.0, 50.0];

    #[test]
    fn the_line_lies_where_r_is_1() {
        let found = lines(&plane(&MASSES, &SPLITTINGS, |x, _| x / 160.0));
        assert_eq!(found.len(), 1);
        // A straight line keeps its two ends, on the lowest and the highest row.
        let mut ends = found[0].clone();
        ends.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert_eq!(ends, [[160.0, 5.0], [160.0, 50.0]]);
    }

    #[test]
    fn a_curve_takes_few_points_in_any_order_of_the_file() {
        let mut points = plane(&MASSES, &SPLITTINGS, |x, y| x * y / 2700.0);
        let found = lines(&points);
        assert_eq!(found.len(), 1);
        assert!((3..30).contains(&found[0].len()), "{}", found[0].len());
        for [x, y] in &found[0] {
            assert!((x * y / 2700.0 - 1.0).abs() < 0.05, "({x}, {y})");
        }
        points.reverse();
        assert_eq!(lines(&points), found);
    }

    #[test]
    fn no_line_without_points_on_both_sides() {
        assert!(lines(&plane(&MASSES, &SPLITTINGS, |x, _| x / 300.0)).is_empty());
        assert!(lines(&plane(&MASSES, &SPLITTINGS, |x, _| x / 50.0)).is_empty());
        // One row, one point and nothing make no plane.
        assert!(lines(&plane(&MASSES, &[5.0], |x, _| x / 160.0)).is_empty());
        assert!(lines(&[[100.0, 5.0, 0.5]]).is_empty());
        assert!(lines(&[]).is_empty());
    }

    #[test]
    fn a_ring_around_one_point_is_noise_unless_it_is_all_there_is() {
        let noisy = |x, y| {
            if (x, y) == (125.0, 20.0) {
                1.02
            } else {
                x / 200.5
            }
        };
        let found = lines(&plane(&MASSES, &SPLITTINGS, noisy));
        assert_eq!(found.len(), 1);
        assert!(found[0].iter().all(|p| p[0] > 175.0), "{found:?}");

        let island = |x, y| if (x, y) == (150.0, 20.0) { 0.5 } else { 2.0 };
        let found = lines(&plane(&MASSES, &SPLITTINGS, island));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].first(), found[0].last());
        let inside = |p: &[f64; 2]| (125.0..175.0).contains(&p[0]) && (10.0..30.0).contains(&p[1]);
        assert!(found[0].iter().all(inside), "{found:?}");
    }

    #[test]
    fn a_line_between_two_close_rows_is_found() {
        let rows = [0.6, 1.0, 1.5, 2.0, 50.0, 220.0];
        let found = lines(&plane(
            &MASSES,
            &rows,
            |_, y| if y < 1.2 { 2.0 } else { 0.5 },
        ));
        assert_eq!(found.len(), 1);
        assert!(
            found[0].iter().all(|p| p[1] > 1.0 && p[1] < 1.6),
            "{found:?}"
        );
    }

    #[test]
    fn numbers_are_rounded_to_six_significant_digits() {
        let numbers = [0.01234567, 123.4567, 9876543.0, 1.0, 0.0];
        assert_eq!(
            numbers.map(round),
            [0.0123457, 123.457, 9876540.0, 1.0, 0.0]
        );
    }
}
