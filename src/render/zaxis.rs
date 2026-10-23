//! Gradient palettes (kViridis), the colour of a cell, and the colour bar (z axis) drawn beside a 2D map: the
//! colour boxes, its axis with labels, and its title.
//!
//! The viridis anchor colours below are data (matplotlib's viridis, CC0, as ROOT samples it; see NOTICE). The
//! functions are to be rewritten from the behaviour brief `colour.md`.

use super::canvas::{Canvas, Color};
use super::latex::Pad;

/// kViridis's anchor positions and colours (0..255 per component).
pub const VIRIDIS_STOPS: [f64; 9] = [0.0000, 0.1250, 0.2500, 0.3750, 0.5000, 0.6250, 0.7500, 0.8750, 1.0000];
pub const VIRIDIS_RED: [f64; 9] = [26.0, 51.0, 43.0, 33.0, 28.0, 35.0, 74.0, 144.0, 246.0];
pub const VIRIDIS_GREEN: [f64; 9] = [9.0, 24.0, 55.0, 87.0, 118.0, 150.0, 180.0, 200.0, 222.0];
pub const VIRIDIS_BLUE: [f64; 9] = [30.0, 96.0, 112.0, 114.0, 112.0, 101.0, 72.0, 35.0, 0.0];

/// A palette of `ncolors` colours through the anchors (`stops` in 0..1, components in 0..1). Brief: colour.md,
/// "Palettes".
pub fn gradient(stops: &[f64], red: &[f64], green: &[f64], blue: &[f64], ncolors: usize) -> Vec<Color> {
    let _ = (stops, red, green, blue, ncolors);
    todo!("colour.md: Palettes")
}

/// The kViridis palette, 255 colours. Brief: colour.md, "Palettes".
pub fn viridis() -> Vec<Color> {
    todo!("colour.md: Palettes")
}

/// The palette index of contour level `level` of `ndivz` in a palette of `ncolors`. Brief: colour.md, "Colour
/// levels".
pub fn level_index(level: i32, ndivz: i32, ncolors: usize) -> usize {
    let _ = (level, ndivz, ncolors);
    todo!("colour.md: Colour levels")
}

/// A colour bar beside a frame.
pub struct PaletteAxis<'a> {
    /// The colour boxes' left and right edges and the frame's bottom and top, canvas pixels.
    pub x1: f64,
    pub x2: f64,
    pub bottom: f64,
    pub top: f64,
    pub canvas: (f64, f64),
    pub colors: &'a [Color],
    pub ndivz: i32,
    /// The map's minimum and maximum.
    pub hmin: f64,
    pub hmax: f64,
    pub log: bool,
    /// The axis's label size, offset and font, tick length, title (size, offset).
    pub label_size: f64,
    pub label_offset: f64,
    pub font: u16,
    pub tick_size: f64,
    pub title: &'a str,
    pub title_size: f64,
    pub title_offset: f64,
}

impl PaletteAxis<'_> {
    /// The boxes, then the axis (labels on the right, ticks to the left), then the title. Brief: colour.md, "The
    /// colour bar".
    pub fn draw(&self, c: &mut Canvas, pad: &Pad) {
        let _ = (c, pad);
        todo!("colour.md: The colour bar")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viridis_as_root_writes_it() {
        // colours from PlotLimitJSON.C's PDFs: the first and the last palette box of 20
        let v = viridis();
        assert_eq!(v.len(), 255);
        let near = |c: Color, r: f64, g: f64, b: f64| (c.0 - r).abs() < 1e-5 && (c.1 - g).abs() < 1e-5 && (c.2 - b).abs() < 1e-5;
        assert!(near(v[level_index(0, 20, 255)], 0.139911, 0.0580645, 0.217837));
        assert!(near(v[level_index(19, 20, 255)], 0.952206, 0.867892, 0.00428922));
    }
}
