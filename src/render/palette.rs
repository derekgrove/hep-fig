//! The default colour palette of the 2D tables (kBird, 255 colours) and the colour of a contour level.
//!
//! The anchor colours below are data: ROOT's kBird palette (see NOTICE).

use std::sync::OnceLock;

use super::canvas::Color;
use super::zaxis::{gradient, level_index};

/// kBird's anchor positions (0..1) and their red, green and blue components.
pub const STOPS: [f64; 9] = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0];
pub const RED: [f64; 9] = [
    0.2082, 0.0592, 0.0780, 0.0232, 0.1802, 0.5301, 0.8186, 0.9956, 0.9764,
];
pub const GREEN: [f64; 9] = [
    0.1664, 0.3599, 0.5041, 0.6419, 0.7178, 0.7492, 0.7328, 0.7862, 0.9832,
];
pub const BLUE: [f64; 9] = [
    0.5293, 0.8684, 0.8385, 0.7914, 0.6425, 0.4662, 0.3499, 0.1968, 0.0539,
];

/// Number of colours in a palette.
pub const NCOLORS: usize = 255;

/// The `i`th colour of kBird (0..255; beyond the end, the last).
pub fn bird(i: usize) -> Color {
    static BIRD: OnceLock<Vec<Color>> = OnceLock::new();
    let colours = BIRD.get_or_init(|| gradient(&STOPS, &RED, &GREEN, &BLUE, NCOLORS));
    colours[i.min(NCOLORS - 1)]
}

/// The kBird colour of level `level` out of `ndivz`.
pub fn level_color(level: i32, ndivz: i32) -> Color {
    bird(level_index(level, ndivz, NCOLORS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_as_root_writes_them() {
        // reference kBird anchors: the top colour and the first of 20 levels
        let near = |c: Color, r: f64, g: f64, b: f64| {
            (c.0 - r).abs() < 1e-5 && (c.1 - g).abs() < 1e-5 && (c.2 - b).abs() < 1e-5
        };
        assert!(near(level_color(19, 20), 0.977, 0.977044, 0.0583656));
        assert!(near(level_color(0, 20), 0.150523, 0.241303, 0.660565));
        assert!(near(level_color(9, 20), 0.1802, 0.7178, 0.6425));
        assert!(near(bird(0), 0.2082, 0.1664, 0.5293));
        assert!(near(bird(31), 0.0592, 0.3599, 0.8684));
        assert!(near(bird(32), 0.059788, 0.364406, 0.867466));
        assert!(near(bird(63), 0.078, 0.5041, 0.8385));
        assert!(near(bird(254), 0.977, 0.977044, 0.058366));
    }
}
