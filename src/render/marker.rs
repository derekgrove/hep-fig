//! Markers: the shapes and sizes of the point markers the figures use, and the gap error bars leave around them.
//!
//! To be rewritten from the behaviour brief `primitives.md`.

use super::canvas::{Canvas, Color};

/// Draw marker `style` of size `size` centred on (x, y) (canvas pixels). Brief: primitives.md, "Markers".
pub fn draw(c: &mut Canvas, style: i32, x: f64, y: f64, size: f64, color: Color) {
    let _ = (c, style, x, y, size, color);
    todo!("primitives.md: Markers")
}

/// Half the gap (x, y), in pixels, that error bars leave around a marker of `style` and `size`. Brief:
/// primitives.md, "Markers".
pub fn error_gap(style: i32, size: f64) -> (f64, f64) {
    let _ = (style, size);
    todo!("primitives.md: Markers")
}
