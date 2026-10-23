// Derived from ROOT 6.30 core/base/src/TColor.cxx (LGPL-2.1-or-later);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! ROOT's default colour palette (`kBird`, 255 colours from `TColor::CreateGradientColorTable`) and how
//! `THistPainter` picks a palette colour for a contour level.

use super::canvas::Color;

// the kBird stops and RGB of `TColor::SetPalette` (TColor.cxx)
const STOPS: [f64; 9] = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0];
const RED: [f64; 9] = [0.2082, 0.0592, 0.0780, 0.0232, 0.1802, 0.5301, 0.8186, 0.9956, 0.9764];
const GREEN: [f64; 9] = [0.1664, 0.3599, 0.5041, 0.6419, 0.7178, 0.7492, 0.7328, 0.7862, 0.9832];
const BLUE: [f64; 9] = [0.5293, 0.8684, 0.8385, 0.7914, 0.6425, 0.4662, 0.3499, 0.1968, 0.0539];

/// Number of colours in the palette (`gStyle->GetNumberOfColors()`).
pub const NCOLORS: usize = 255;

/// The `i`th colour of kBird (0..255).
pub fn bird(i: usize) -> Color {
    let mut n = 0usize;
    for g in 1..STOPS.len() {
        let count = ((NCOLORS as f64 * STOPS[g]).floor() - (NCOLORS as f64 * STOPS[g - 1]).floor()) as usize;
        if i < n + count {
            let c = (i - n) as f64;
            // TColor stores Float_t components
            let mix = |v: &[f64; 9]| (v[g - 1] + c * (v[g] - v[g - 1]) / count as f64) as f32 as f64;
            return Color(mix(&RED), mix(&GREEN), mix(&BLUE));
        }
        n += count;
    }
    Color(RED[8], GREEN[8], BLUE[8])
}

/// The palette colour of contour level `level` out of `ndivz` (`THistPainter::PaintColorLevels`).
pub fn level_color(level: i32, ndivz: i32) -> Color {
    let i = ((level as f64 + 0.99) * NCOLORS as f32 as f64 / ndivz as f32 as f64) as i64;
    bird(i.clamp(0, NCOLORS as i64 - 1) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_as_root_writes_them() {
        // from CascadesCombine's Cutflow2D PDFs: the top colour and the first of 20 levels
        let near = |c: Color, r: f64, g: f64, b: f64| (c.0 - r).abs() < 1e-5 && (c.1 - g).abs() < 1e-5 && (c.2 - b).abs() < 1e-5;
        assert!(near(level_color(19, 20), 0.977, 0.977044, 0.0583656));
        assert!(near(level_color(0, 20), 0.150523, 0.241303, 0.660565));
        assert!(near(level_color(9, 20), 0.1802, 0.7178, 0.6425));
    }
}
