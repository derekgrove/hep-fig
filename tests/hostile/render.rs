//! The drawing engine: axes, text, colours, canvas.

use hep_fig::render::axis;

#[test]
fn a_log_axis_without_two_positive_finite_ends_has_no_ticks() {
    let nan = f64::NAN;
    for (low, high) in [
        (1.0, f64::INFINITY),
        (0.0, 1.0),
        (-1.0, 10.0),
        (10.0, 1.0),
        (5.0, 5.0),
        (nan, 1.0),
        (1.0, nan),
    ] {
        let divisions = axis::log(low, high, 6, 0.8);
        assert!(
            divisions.ticks.is_empty() && divisions.labels.is_empty(),
            "[{low}, {high}]"
        );
    }
}
