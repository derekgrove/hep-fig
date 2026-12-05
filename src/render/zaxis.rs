//! Gradient palettes (kViridis), the colour of a cell, and the colour bar (z axis) drawn beside a 2D map: the
//! colour boxes, its axis with labels, and its title.
//!
//! The viridis anchor colours below are data (matplotlib's viridis, CC0, as ROOT samples it; see NOTICE).
//!
//! A map is coloured in levels: its scale is cut into `ndivz` equal steps (equal in log10 on a log scale), and each
//! step takes a colour spread evenly over the palette.

use super::axis::{self, pixel, Side, VerticalAxis};
use super::canvas::{Canvas, Color, Stroke};
use super::latex::{Latex, Pad};

/// kViridis's anchor positions and colours (0..255 per component).
pub const VIRIDIS_STOPS: [f64; 9] = [0.0000, 0.1250, 0.2500, 0.3750, 0.5000, 0.6250, 0.7500, 0.8750, 1.0000];
pub const VIRIDIS_RED: [f64; 9] = [26.0, 51.0, 43.0, 33.0, 28.0, 35.0, 74.0, 144.0, 246.0];
pub const VIRIDIS_GREEN: [f64; 9] = [9.0, 24.0, 55.0, 87.0, 118.0, 150.0, 180.0, 200.0, 222.0];
pub const VIRIDIS_BLUE: [f64; 9] = [30.0, 96.0, 112.0, 114.0, 112.0, 101.0, 72.0, 35.0, 0.0];

/// A palette of `ncolors` colours through the anchors (`stops` in 0..1, components in 0..1). Anchor k sits at colour
/// slot `floor(ncolors x stops[k])`; each slot takes the straight-line mix of the anchors on either side of it, so a
/// stretch runs from its first anchor (included) towards the next (not included).
pub fn gradient(stops: &[f64], red: &[f64], green: &[f64], blue: &[f64], ncolors: usize) -> Vec<Color> {
    let slot: Vec<usize> = stops.iter().map(|s| (ncolors as f64 * s).floor() as usize).collect();
    let (start, end) = (slot[0], slot[slot.len() - 1]);
    (start..end)
        .map(|i| {
            // the anchor at or below slot i whose stretch holds it, and how far along that stretch i is
            let k = slot.partition_point(|&a| a <= i) - 1;
            let t = (i - slot[k]) as f64 / (slot[k + 1] - slot[k]) as f64;
            let mix = |c: &[f64]| c[k] + t * (c[k + 1] - c[k]);
            Color(mix(red), mix(green), mix(blue))
        })
        .collect()
}

/// The kViridis palette, 255 colours.
pub fn viridis() -> Vec<Color> {
    let unit = |c: [f64; 9]| c.map(|v| v / 255.0);
    gradient(&VIRIDIS_STOPS, &unit(VIRIDIS_RED), &unit(VIRIDIS_GREEN), &unit(VIRIDIS_BLUE), 255)
}

/// The palette index of level `level` of `ndivz` in a palette of `ncolors`: the levels sit evenly over the palette,
/// each at the top end of its share, and anything past the last level takes the last colour.
pub fn level_index(level: i32, ndivz: i32, ncolors: usize) -> usize {
    let at = (level as f64 + 0.99) * ncolors as f64 / ndivz.max(1) as f64;
    (at.max(0.0) as usize).min(ncolors.saturating_sub(1))
}

/// The level of value `z` on the scale [lo, hi] cut into `ndivz` steps (log10 of all three on a log scale). The
/// top of the scale gives `ndivz`, which [`level_index`] turns into the top colour.
pub fn level_of(z: f64, lo: f64, hi: f64, log: bool, ndivz: i32) -> i32 {
    let f = |v: f64| if log { v.log10() } else { v };
    (0.01 + (f(z) - f(lo)) * ndivz as f64 / (f(hi) - f(lo))).floor() as i32
}

/// A colour scale from [hmin, hmax]: an empty range widened by 10% each way, a log scale's minimum at or below 0
/// moved to min(hmax / 1000, 1); none when the result is not a usable range.
pub fn scale(hmin: f64, hmax: f64, log: bool) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (hmin, hmax);
    if hi <= lo {
        let d = if lo == 0.0 { 0.1 } else { 0.1 * lo.abs() };
        (lo, hi) = (lo - d, hi + d);
    }
    if log && lo <= 0.0 {
        lo = (0.001 * hi).min(1.0);
    }
    let usable = lo.is_finite() && hi.is_finite() && hi > lo && (!log || lo > 0.0);
    usable.then_some((lo, hi))
}

/// The bar's boxes: `ndivz` equal boxes from `bottom` up to `top` between `x1` and `x2`, each in its level's colour.
pub fn paint_boxes(c: &mut Canvas, (x1, x2): (f64, f64), (bottom, top): (f64, f64), colors: &[Color], ndivz: i32) {
    let step = (bottom - top) / ndivz as f64;
    for l in 0..ndivz {
        let colour = colors[level_index(l, ndivz, colors.len())];
        let y0 = bottom - l as f64 * step;
        c.root_box(x1, y0 - step, x2, y0, colour, 1.0);
    }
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
    /// The boxes, then the axis (labels on the right, ticks to the left), then the title.
    pub fn draw(&self, c: &mut Canvas, pad: &Pad) {
        let Some((lo, hi)) = scale(self.hmin, self.hmax, self.log) else { return };
        if self.colors.is_empty() || self.ndivz < 1 {
            return;
        }
        paint_boxes(c, (self.x1, self.x2), (self.bottom, self.top), self.colors, self.ndivz);
        let (w, h) = self.canvas;
        let divisions =
            if self.log { axis::log(lo, hi, 10, (self.bottom - self.top) / h) } else { axis::linear(lo, hi, 510) };
        let line = Stroke::solid(Color::BLACK, c.line_unit());
        VerticalAxis {
            x: self.x2,
            bottom: self.bottom,
            top: self.top,
            canvas: self.canvas,
            side: Side::Right,
            divisions: &divisions,
            log: self.log,
            tick_size: self.tick_size,
            label_size: self.label_size,
            label_offset: self.label_offset,
            font: self.font,
            grid_to: None,
        }
        .draw(c, pad, &line, &line);
        if !self.log && divisions.exponent != 0 {
            let exp_txt = axis::exponent_text(divisions.exponent);
            let exp_size = self.label_size * 0.92;
            let top_tick_near_edge = divisions.labels.last().is_some_and(|l| l.at > 0.94);
            let clear = if top_tick_near_edge {
                (0.55 * self.label_size * pad.height + 6.0).max(14.0)
            } else {
                (0.010 * h).max(8.0)
            };
            let exp_y = (self.top - clear).max(exp_size * pad.height + 2.0);
            Latex::new(&exp_txt, pixel(self.x1), pixel(exp_y), exp_size, self.font, 11).draw(c, pad);
        }
        if !self.title.is_empty() {
            let x = self.x2 + 1.6 * self.title_size * self.title_offset * w;
            let y = 0.5 * (self.bottom + self.top);
            Latex::new(self.title, pixel(x), pixel(y), self.title_size, self.font, 22).angle(90.0).draw(c, pad);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viridis_as_root_writes_it() {
        // reference kViridis samples: the first and the last palette box of 20
        let v = viridis();
        assert_eq!(v.len(), 255);
        let near = |c: Color, r: f64, g: f64, b: f64| (c.0 - r).abs() < 1e-5 && (c.1 - g).abs() < 1e-5 && (c.2 - b).abs() < 1e-5;
        assert!(near(v[level_index(0, 20, 255)], 0.139911, 0.0580645, 0.217837));
        assert!(near(v[level_index(19, 20, 255)], 0.952206, 0.867892, 0.00428922));
        let levels: Vec<usize> = (0..20).map(|l| level_index(l, 20, 255)).collect();
        assert_eq!(levels[..4], [12, 25, 38, 50]);
        assert_eq!(levels[19], 254);
        assert_eq!(level_index(20, 20, 255), 254);
        assert_eq!(level_of(10.0, 1.0, 100.0, true, 20), 10);
        assert_eq!(level_of(100.0, 1.0, 100.0, true, 20), 20);
        assert_eq!(scale(0.0, 0.0, false), Some((-0.1, 0.1)));
        assert_eq!(scale(-1.0, 50.0, true), Some((0.05, 50.0)));
        assert_eq!(scale(0.0, -1.0, true), None);
    }

    #[test]
    fn linear_palette_renders_exponent() {
        let colors = viridis();
        let mut c = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let pad = Pad { height: 700.0, ttf_height: 700.0 };
        PaletteAxis {
            x1: 780.0,
            x2: 808.0,
            bottom: 605.0,
            top: 60.0,
            canvas: (900.0, 700.0),
            colors: &colors,
            ndivz: 20,
            hmin: 0.0,
            hmax: 3.0e5,
            log: false,
            label_size: 0.034,
            label_offset: 0.008,
            font: 42,
            tick_size: 0.024,
            title: "Events",
            title_size: 0.04,
            title_offset: 1.2,
        }
        .draw(&mut c, &pad);
        let svg = c.svg();
        assert!(svg.contains(">×<") && svg.contains(">10<") && svg.contains(">3<"), "missing ×10^3 in {svg}");

        // Negative exponent (small values)
        let mut c_neg = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        PaletteAxis {
            x1: 780.0,
            x2: 808.0,
            bottom: 605.0,
            top: 60.0,
            canvas: (900.0, 700.0),
            colors: &colors,
            ndivz: 20,
            hmin: 0.0,
            hmax: 1.2e-4,
            log: false,
            label_size: 0.034,
            label_offset: 0.008,
            font: 42,
            tick_size: 0.024,
            title: "",
            title_size: 0.04,
            title_offset: 1.2,
        }
        .draw(&mut c_neg, &pad);
        let svg_neg = c_neg.svg();
        assert!(svg_neg.contains(">×<") && svg_neg.contains(">10<") && svg_neg.contains(">−<") && svg_neg.contains(">3<"), "{svg_neg}");
    }
}
