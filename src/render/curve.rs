//! Smooth curves through a list of points (the limit contours), clipped to a frame. The result is a list of
//! polylines in pad (user) coordinates.
//!
//! To be rewritten from the behaviour brief `primitives.md`.

/// The polylines of the line through `x`, `y` clipped to the frame (xmin, ymin, xmax, ymax), appended to `out`.
/// Brief: primitives.md, "Clipping".
pub fn clipped_polylines(x: &[f64], y: &[f64], frame: (f64, f64, f64, f64), out: &mut Vec<Vec<(f64, f64)>>) {
    let _ = (x, y, frame, out);
    todo!("primitives.md: Clipping")
}

/// A smooth curve through the points in a frame (xmin, ymin, xmax, ymax): the polylines to stroke, in pad
/// coordinates. Brief: primitives.md, "Smooth curves".
pub fn smooth_curve(x: &[f64], y: &[f64], frame: (f64, f64, f64, f64)) -> Vec<Vec<(f64, f64)>> {
    let _ = (x, y, frame);
    todo!("primitives.md: Smooth curves")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_like_tpad() {
        let mut out = Vec::new();
        clipped_polylines(&[0.5, 0.5, 0.5, 2.0, 0.5], &[0.2, 0.5, 0.8, 0.8, 0.9], (0.0, 0.0, 1.0, 1.0), &mut out);
        // the run up to the exit, then the re-entering segment alone
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].len(), 4);
        assert_eq!(out[0][3], (1.0, 0.8));
        assert_eq!(out[1][0], (1.0, 0.8 + 0.1 * 1.0 / 1.5));
    }

    #[test]
    fn smooth_passes_through_the_points() {
        let x = [0.0, 1.0, 2.0, 3.0];
        let y = [0.0, 1.0, 0.0, 1.0];
        let lines = smooth_curve(&x, &y, (-1.0, -1.0, 4.0, 2.0));
        let pts: Vec<(f64, f64)> = lines.concat();
        for (&a, &b) in x.iter().zip(&y) {
            assert!(pts.iter().any(|p| (p.0 - a).abs() < 1e-9 && (p.1 - b).abs() < 1e-9), "{a} {b}");
        }
        assert!(pts.len() > 10);
    }
}
