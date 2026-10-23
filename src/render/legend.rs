// Derived from ROOT 6.30 graf2d/graf/src/TLegend.cxx (LGPL-2.1-or-later);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! `TLegend` as ROOT 6.30 paints it (`TLegend::PaintPrimitives`): rows of entries in one or more columns, a symbol
//! in the left `margin` of each column, the label after it; with text size 0 the size is chosen to fit, from the
//! labels' TLatex extents.

use super::canvas::{Canvas, Color, Stroke};
use super::latex::Latex;
use super::marker;
use super::pad::PadRect;

/// What an entry shows besides its label (ROOT's option letters).
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub label: String,
    /// ROOT's entry option, any of `l`, `p`, `f`, `e` (case ignored); empty for a text-only row.
    pub option: String,
    pub line: Option<(Color, f64)>,
    /// Fill colour and opacity.
    pub fill: Option<(Color, f64)>,
    /// Marker style, size, colour.
    pub marker: Option<(i32, f64, Color)>,
    /// The entry's object is a graph (error bars get end bars).
    pub graph: bool,
}

impl Entry {
    pub fn text(label: &str) -> Entry {
        Entry { label: label.to_string(), option: String::new(), line: None, fill: None, marker: None, graph: false }
    }
}

/// A legend in pad NDC.
#[derive(Debug, Clone, PartialEq)]
pub struct Legend {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub columns: usize,
    /// `fMargin` (0.25).
    pub margin: f64,
    /// Fraction of the pad; 0 picks the size that fits (ROOT's autosize).
    pub text_size: f64,
    pub font: u16,
    /// `TLegend` text alignment (12).
    pub align: u8,
    /// Box fill (solid), none for a hollow legend (fill style 0).
    pub fill: Option<Color>,
    /// Border width in pixels (`SetBorderSize`), 0 for none.
    pub border: f64,
    /// `gStyle->GetEndErrorSize()`.
    pub end_error_size: f64,
    pub entries: Vec<Entry>,
}

impl Legend {
    pub fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Legend {
        Legend {
            x1,
            y1,
            x2,
            y2,
            columns: 1,
            margin: 0.25,
            text_size: 0.0,
            font: 42,
            align: 12,
            fill: Some(Color::WHITE),
            border: 0.0,
            end_error_size: 2.0,
            entries: Vec::new(),
        }
    }

    fn rows(&self) -> usize {
        let n = self.entries.len();
        n.div_ceil(self.columns.max(1))
    }

    /// Paint the box and the entries in `pad`.
    pub fn draw(&self, c: &mut Canvas, pad: &PadRect) {
        let rows = self.rows();
        if rows == 0 {
            return;
        }
        let text = pad.text();
        if let Some(fill) = self.fill {
            c.root_box(pad.x(self.x1), pad.y(self.y2), pad.x(self.x2), pad.y(self.y1), fill, 1.0);
        }
        let ncol = self.columns.max(1);
        let (x1, y1, x2, y2) = (self.x1, self.y1, self.x2, self.y2);
        let margin = self.margin * (x2 - x1) / ncol as f64;
        let boxw = margin * 0.35;
        let yspace = (y2 - y1) / rows as f64;
        let yspace2 = yspace / 2.0;
        let entry_sep = 0.1;
        // label extents as TLatex::GetXsize/GetYsize give them: whole pixels
        let width = |label: &str, size: f64| Latex::new(label, 0.0, 0.0, size, self.font, 11).size(&text).width.trunc();
        let height = |label: &str, size: f64| Latex::new(label, 0.0, 0.0, size, self.font, 11).size(&text).height().trunc();
        let mut textsize = self.text_size;
        if textsize == 0.0 {
            textsize = (1.0 - entry_sep) * yspace;
            let (mut max_w, mut max_h) = (0.0f64, 0.0f64);
            let mut cols = vec![0.0f64; ncol];
            for (k, e) in self.entries.iter().enumerate() {
                max_h = max_h.max(height(&e.label, textsize));
                let col = k % ncol;
                cols[col] = cols[col].max(width(&e.label, textsize));
                max_w = max_w.max(cols.iter().sum());
            }
            textsize = textsize.min(max_h / pad.h);
            // 1 - margin (- column separation, 0)
            let room = 1.0 - self.margin;
            if max_w > 0.0 {
                textsize = textsize.min(textsize * (x2 - x1) * pad.w * room / max_w);
            }
        }
        // column widths (NDC)
        let mut cols = vec![0.0f64; ncol];
        for (k, e) in self.entries.iter().enumerate() {
            let col = k % ncol;
            cols[col] = cols[col].max(width(&e.label, textsize));
        }
        let total: f64 = cols.iter().sum::<f64>() / (1.0 - self.margin);
        let cols: Vec<f64> = cols.iter().map(|w| if total > 0.0 { w / total * (x2 - x1) + margin } else { margin }).collect();

        let mut ytext = y2 + 0.5 * yspace;
        let line_unit = c.line_unit();
        for (k, e) in self.entries.iter().enumerate() {
            let col = k % ncol;
            if col == 0 {
                ytext -= yspace;
            }
            let (mut ex1, mut ex2) = (x1, x2);
            if ncol > 1 {
                for w in &cols[..col] {
                    ex1 += w;
                }
                ex2 = ex1 + cols[col];
            }
            let halign = self.align / 10;
            let mut valign = self.align % 10;
            let x = match halign {
                2 => 0.5 * ((ex1 + margin) + ex2),
                3 => ex2 - margin / 10.0,
                _ => ex1 + margin,
            };
            let mut y = ytext;
            match valign {
                1 => y = ytext - (1.0 - entry_sep) * yspace2,
                3 => y = ytext + (1.0 - entry_sep) * yspace2,
                _ => {
                    if yspace2 < textsize {
                        valign = 1;
                        y = ytext - (1.0 - entry_sep) * yspace2 / 2.0;
                    }
                }
            }
            if !e.label.is_empty() {
                Latex::new(&e.label, pix(pad.x(x)), pix(pad.y(y)), textsize, self.font, halign * 10 + valign).draw(c, &text);
            }
            let xsym = ex1 + margin / 2.0;
            let ysym = ytext;
            let opt = e.option.to_ascii_lowercase();
            let (sx0, sx1) = (pad.x(xsym - boxw), pad.x(xsym + boxw));
            let (sy0, sy1) = (pad.y(ysym - yspace * 0.35), pad.y(ysym + yspace * 0.35));
            if opt.contains('f') {
                if let Some((color, alpha)) = e.fill {
                    let pts = [(sx0, sy0), (sx1, sy0), (sx1, sy1), (sx0, sy1)];
                    if alpha >= 1.0 {
                        c.fill(&pts, color);
                    } else {
                        c.fill_alpha(&pts, color, alpha);
                    }
                }
            }
            let line = e.line.map(|(color, w)| Stroke::solid(color, w * line_unit));
            if opt.contains('l') || opt.contains('f') {
                if let Some(s) = &line {
                    if opt.contains('f') && !opt.contains('l') {
                        c.line(sx0, sy1, sx1, sy1, s);
                        c.line(sx0, sy0, sx1, sy0, s);
                        c.line(sx1, sy0, sx1, sy1, s);
                        c.line(sx0, sy0, sx0, sy1, s);
                    } else {
                        c.line(sx0, pad.y(ysym), sx1, pad.y(ysym), s);
                        if opt.contains('e') {
                            self.error_bar(c, pad, e, xsym, ysym, yspace, boxw, s);
                        }
                    }
                }
            }
            if opt.contains('e') && !(opt.contains('l') || opt.contains('f')) {
                if let Some(s) = &line {
                    self.error_bar(c, pad, e, xsym, ysym, yspace, boxw, s);
                }
            }
            if opt.contains('p') {
                if let Some((style, size, color)) = e.marker {
                    marker::draw(c, style, pad.x(xsym), pad.y(ysym), size, color);
                }
            }
        }
    }

    /// The vertical error bar of an `e` entry, split around the marker, with end bars for graphs.
    #[allow(clippy::too_many_arguments)]
    fn error_bar(&self, c: &mut Canvas, pad: &PadRect, e: &Entry, xsym: f64, ysym: f64, yspace: f64, boxw: f64, s: &Stroke) {
        let x = pad.x(xsym);
        let opt = e.option.to_ascii_lowercase();
        if !opt.contains('p') {
            c.line(x, pad.y(ysym - yspace * 0.30), x, pad.y(ysym + yspace * 0.30), s);
        } else {
            // half the marker (whole pixels) in pad NDC
            let size = e.marker.map_or(0.0, |m| if m.0 >= 5 { m.1 } else { 0.0 });
            let sy = 0.5 * (size * 8.0).trunc() / pad.h;
            c.line(x, pad.y(ysym + sy), x, pad.y(ysym + yspace * 0.30), s);
            c.line(x, pad.y(ysym - sy), x, pad.y(ysym - yspace * 0.30), s);
        }
        if e.graph {
            let barw = boxw * 0.1 * self.end_error_size;
            let (a, b) = (pad.x(xsym - barw), pad.x(xsym + barw));
            c.line(a, pad.y(ysym + yspace * 0.30), b, pad.y(ysym + yspace * 0.30), s);
            c.line(a, pad.y(ysym - yspace * 0.30), b, pad.y(ysym - yspace * 0.30), s);
        }
    }
}

use super::axis::pixel as pix;
