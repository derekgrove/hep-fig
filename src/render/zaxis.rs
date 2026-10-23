// Derived from ROOT 6.30 hist/histpainter/src/TPaletteAxis.cxx, hist/hist/src/TH1.cxx and
// core/base/src/TColor.cxx (LGPL-2.1-or-later); translated to Rust and modified for hepfig, 2026. See NOTICE.

//! Colour maps beyond kBird and the palette (z axis) THistPainter draws beside a `COLZ` histogram:
//! `TColor::CreateGradientColorTable` palettes (kViridis), the colour of a cell (`PaintColorLevels`), and
//! `TPaletteAxis::Paint` (the colour boxes, the axis with its labels, the title).

use super::axis::{self, pixel as pix, Side, VerticalAxis};
use super::canvas::{Canvas, Color, Stroke};
use super::latex::{Latex, Pad};

/// `TColor::CreateGradientColorTable(stops, red, green, blue, ncolors)`: the palette's colours (Float_t).
pub fn gradient(stops: &[f64], red: &[f64], green: &[f64], blue: &[f64], ncolors: usize) -> Vec<Color> {
    let mut out = Vec::with_capacity(ncolors);
    for g in 1..stops.len() {
        let count = ((ncolors as f64 * stops[g]).floor() - (ncolors as f64 * stops[g - 1]).floor()) as usize;
        for c in 0..count {
            let mix = |v: &[f64]| (v[g - 1] + c as f64 * (v[g] - v[g - 1]) / count as f64) as f32 as f64;
            out.push(Color(mix(red), mix(green), mix(blue)));
        }
    }
    out
}

/// ROOT's `kViridis` palette (`TColor::SetPalette(kViridis)`, 255 colours; ROOT's stops and RGB of matplotlib's
/// viridis, which is CC0).
pub fn viridis() -> Vec<Color> {
    let stops = [0.0000, 0.1250, 0.2500, 0.3750, 0.5000, 0.6250, 0.7500, 0.8750, 1.0000];
    let s = |v: [f64; 9]| v.map(|x| x / 255.0);
    let red = s([26.0, 51.0, 43.0, 33.0, 28.0, 35.0, 74.0, 144.0, 246.0]);
    let green = s([9.0, 24.0, 55.0, 87.0, 118.0, 150.0, 180.0, 200.0, 222.0]);
    let blue = s([30.0, 96.0, 112.0, 114.0, 112.0, 101.0, 72.0, 35.0, 0.0]);
    gradient(&stops, &red, &green, &blue, 255)
}

/// The palette index of contour level `level` of `ndivz` (`THistPainter::PaintColorLevels`).
pub fn level_index(level: i32, ndivz: i32, ncolors: usize) -> usize {
    let i = ((level as f64 + 0.99) * ncolors as f32 as f64 / ndivz as f32 as f64) as i64;
    i.clamp(0, ncolors as i64 - 1) as usize
}

/// A `TPaletteAxis` beside a frame.
pub struct PaletteAxis<'a> {
    /// The colour boxes' left and right edges and the frame's bottom and top, canvas pixels.
    pub x1: f64,
    pub x2: f64,
    pub bottom: f64,
    pub top: f64,
    pub canvas: (f64, f64),
    pub colors: &'a [Color],
    pub ndivz: i32,
    /// The histogram's minimum and maximum (`GetMinimum`, `GetMaximum`).
    pub hmin: f64,
    pub hmax: f64,
    pub log: bool,
    /// The z axis's label size, offset and font, tick length, title (size, offset).
    pub label_size: f64,
    pub label_offset: f64,
    pub font: u16,
    pub tick_size: f64,
    pub title: &'a str,
    pub title_size: f64,
    pub title_offset: f64,
}

impl PaletteAxis<'_> {
    /// The boxes, then the axis (labels on the right, ticks to the left), then the centred title.
    pub fn draw(&self, c: &mut Canvas, pad: &Pad) {
        let (w, h) = self.canvas;
        let black = Stroke::solid(Color::BLACK, c.line_unit());
        let (mut wmin, mut wmax) = (self.hmin, self.hmax);
        let (mut wlmin, mut wlmax) = (wmin, wmax);
        if wlmax - wlmin <= 0.0 {
            let mz = if wlmin * 0.1 == 0.0 { 0.1 } else { wlmin * 0.1 };
            wlmin -= mz;
            wlmax += mz;
            wmin = wlmin;
            wmax = wlmax;
        }
        if self.log {
            if wmin <= 0.0 && wmax > 0.0 {
                wmin = (0.001 * wmax).min(1.0);
            }
            wlmin = wmin.log10();
            wlmax = wmax.log10();
        }
        // the contour levels (TH1::SetContour)
        let (mut cl, mut ch) = (self.hmin, self.hmax);
        if cl == ch && cl != 0.0 {
            ch += 0.01 * ch.abs();
            cl -= 0.01 * cl.abs();
        }
        if self.log {
            if cl <= 0.0 {
                cl = 0.001 * ch;
            }
            cl = cl.log10();
            ch = ch.log10();
        }
        let n = self.ndivz;
        let dzc = (ch - cl) / n as f64;
        let ws = wlmax - wlmin;
        if !(ws > 0.0 && ws.is_finite()) {
            return;
        }
        let pscale = n as f64 / ws;
        let py = |v: f64| self.bottom - (v - wlmin) / ws * (self.bottom - self.top);
        for i in 0..n {
            let w1 = (cl + dzc * i as f64).max(wlmin);
            let w2 = if i < n - 1 { cl + dzc * (i + 1) as f64 } else { wlmax };
            if w2 <= wlmin {
                continue;
            }
            let level = (0.01 + (w1 - wlmin) * pscale) as i32;
            let color = self.colors[level_index(level, n, self.colors.len())];
            c.root_box(self.x1, py(w2), self.x2, py(w1), color, 1.0);
        }
        let (aw0, aw1) = if self.log { (10f64.powf(wlmin), 10f64.powf(wlmax)) } else { (wmin, wmax) };
        let div = if self.log { axis::log(aw0, aw1, 10, (self.bottom - self.top) / h) } else { axis::linear(aw0, aw1, 510) };
        VerticalAxis {
            x: self.x2,
            bottom: self.bottom,
            top: self.top,
            canvas: (w, h),
            side: Side::Right,
            divisions: &div,
            log: self.log,
            tick_size: self.tick_size,
            label_size: self.label_size,
            label_offset: self.label_offset,
            font: self.font,
            grid_to: None,
        }
        .draw(c, pad, &black, &black);
        if !self.title.is_empty() {
            let x = self.x2 + 1.6 * self.title_size * self.title_offset * w;
            Latex::new(self.title, pix(x), pix(0.5 * (self.top + self.bottom)), self.title_size, self.font, 22).angle(90.0).draw(c, pad);
        }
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
