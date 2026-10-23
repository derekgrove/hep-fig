//! Legends: rows of entries in one or more columns, a symbol at the left of each entry and the label after it;
//! with text size 0 the size is chosen to fit.
//!
//! Each column is a symbol area (`margin` of the box's width shared out evenly) followed by its labels; with
//! several columns the room for labels is shared in proportion to each column's widest label.

use super::axis::pixel;
use super::canvas::{Canvas, Color, Stroke};
use super::latex::{Latex, Pad};
use super::marker;
use super::pad::PadRect;

/// The size text is measured at before scaling it to fit.
const PROBE_SIZE: f64 = 0.05;

/// What an entry shows besides its label.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub label: String,
    /// Any of `l` (line), `p` (marker), `f` (filled box), `e` (error bar), case ignored; empty for a text-only row.
    pub option: String,
    pub line: Option<(Color, f64)>,
    /// Fill colour and opacity.
    pub fill: Option<(Color, f64)>,
    /// Marker style, size, colour.
    pub marker: Option<(i32, f64, Color)>,
    /// The entry stands for a graph (its error bar gets end bars).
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
    /// The symbol column's share of each column's width.
    pub margin: f64,
    /// Fraction of the pad; 0 picks the size that fits.
    pub text_size: f64,
    pub font: u16,
    /// Text alignment of the labels.
    pub align: u8,
    /// Box fill (solid), none for a hollow legend.
    pub fill: Option<Color>,
    /// Border width in pixels, 0 for none.
    pub border: f64,
    /// End-bar length of error-bar entries.
    pub end_error_size: f64,
    pub entries: Vec<Entry>,
}

impl Legend {
    /// A legend over (x1, y1)-(x2, y2) with the default look (one column, a quarter of it for the symbols, text
    /// sized to fit in font 42, labels left-aligned and centred on their rows, a white box with no border) and no
    /// entries.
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

    /// The widest label of each column at text size `size`, in pixels.
    fn widest(&self, size: f64, text: &Pad, columns: usize) -> Vec<f64> {
        let mut w = vec![0.0f64; columns];
        for (i, e) in self.entries.iter().enumerate() {
            let width = Latex::new(&e.label, 0.0, 0.0, size, self.font, self.align).size(text).width;
            w[i % columns] = w[i % columns].max(width);
        }
        w
    }

    /// The largest text size at most 90% of a row's height (`row_h` pixels) with which the widest labels of the
    /// columns fit in `room` pixels together.
    fn fitted_size(&self, text: &Pad, columns: usize, row_h: f64, room: f64) -> f64 {
        let by_height = 0.9 * row_h / text.height;
        let probe: f64 = self.widest(PROBE_SIZE, text, columns).iter().sum();
        let mut size = if probe > 0.0 { by_height.min(PROBE_SIZE * room / probe) } else { by_height };
        // text sizes come in whole pixels, so the scaled guess can be a little too wide
        for _ in 0..40 {
            if self.widest(size, text, columns).iter().sum::<f64>() <= room {
                break;
            }
            size *= 0.97;
        }
        size
    }

    /// Paint the box and the entries in `pad`.
    pub fn draw(&self, c: &mut Canvas, pad: &PadRect) {
        let (left, right, top, bottom) = (pad.x(self.x1), pad.x(self.x2), pad.y(self.y2), pad.y(self.y1));
        if let Some(fill) = self.fill {
            c.root_box(left, top, right, bottom, fill, 1.0);
        }
        if self.entries.is_empty() {
            return;
        }
        let text = pad.text();
        let columns = self.columns.max(1);
        let rows = self.entries.len().div_ceil(columns);
        let row_h = (bottom - top) / rows as f64;
        let width = right - left;
        let symbol_w = self.margin * width / columns as f64;
        let room = width - columns as f64 * symbol_w;

        let size = if self.text_size > 0.0 { self.text_size } else { self.fitted_size(&text, columns, row_h, room) };

        // the columns' label widths share the room in proportion to their widest labels
        let widest = self.widest(size, &text, columns);
        let total: f64 = widest.iter().sum();
        let mut starts = Vec::with_capacity(columns);
        let mut x = left;
        for w in &widest {
            let label_w = if total > 0.0 { room * w / total } else { room / columns as f64 };
            starts.push((x, label_w));
            x += symbol_w + label_w;
        }

        for (i, e) in self.entries.iter().enumerate() {
            let (col_x, label_w) = starts[i % columns];
            let mid = top + (i / columns) as f64 * row_h + 0.5 * row_h;
            self.symbol(c, e, col_x + 0.5 * symbol_w, mid, symbol_w, row_h);
            let label_x = match self.align / 10 {
                2 => col_x + symbol_w + 0.5 * label_w,
                3 => col_x + symbol_w + label_w,
                _ => col_x + symbol_w,
            };
            let label_y = match self.align % 10 {
                1 => mid + 0.5 * row_h,
                3 => mid - 0.5 * row_h,
                _ => mid,
            };
            Latex::new(&e.label, pixel(label_x), pixel(label_y), size, self.font, self.align).draw(c, &text);
        }
    }

    /// An entry's symbol centred on (x, y) in a symbol area `w` wide and a row `h` tall.
    fn symbol(&self, c: &mut Canvas, e: &Entry, x: f64, y: f64, w: f64, h: f64) {
        let option = e.option.to_ascii_lowercase();
        let unit = c.line_unit();
        let pen = e.line.map_or(Stroke::solid(Color::BLACK, unit), |(color, lw)| Stroke::solid(color, lw * unit));
        let (half_w, half_h) = (0.35 * w, 0.35 * h);
        if option.contains('f') {
            if let Some((color, alpha)) = e.fill {
                c.root_box(x - half_w, y - half_h, x + half_w, y + half_h, color, alpha);
            }
            if e.line.is_some() && !option.contains('l') {
                c.rect(x - half_w, y - half_h, 2.0 * half_w, 2.0 * half_h, None, Some(&pen));
            }
        }
        if option.contains('l') {
            c.line(x - half_w, y, x + half_w, y, &pen);
        }
        let shown = e.marker.filter(|_| option.contains('p'));
        if option.contains('e') {
            let gap = shown.map_or(0.0, |(style, size, _)| marker::error_gap(style, size).1);
            let reach = 0.3 * h;
            if reach > gap {
                c.line(x, y - gap, x, y - reach, &pen);
                c.line(x, y + gap, x, y + reach, &pen);
                if e.graph && self.end_error_size > 0.0 {
                    let end = self.end_error_size;
                    c.line(x - end, y - reach, x + end, y - reach, &pen);
                    c.line(x - end, y + reach, x + end, y + reach, &pen);
                }
            }
        }
        if let Some((style, size, color)) = shown {
            marker::draw(c, style, x, y, size, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_symbols_and_fitted_text() {
        let pad = PadRect::canvas(696.0, 572.0);
        let mut leg = Legend::new(0.0, 0.0, 0.5, 0.1);
        leg.columns = 2;
        let fill = Entry { option: "F".into(), fill: Some((Color::RED, 0.7)), ..Entry::text("+1#sigma Impact") };
        leg.entries = vec![
            Entry {
                option: "LP".into(),
                line: Some((Color::BLACK, 2.0)),
                marker: Some((20, 0.7, Color::BLACK)),
                ..Entry::text("Fit")
            },
            fill.clone(),
            Entry { option: "P".into(), marker: Some((5, 0.8, Color::BLACK)), ..Entry::text("Pull") },
            Entry { option: "e".into(), graph: true, ..Entry::text("err") },
        ];
        let mut c = Canvas::new(696.0, 572.0, 0.8);
        leg.draw(&mut c, &pad);
        let svg = c.svg();
        // the white box, then a line and a dot, a box, a cross, an error bar with end bars
        // (and the page)
        assert_eq!(svg.matches("<rect").count(), 2);
        assert_eq!(svg.matches("<polygon").count(), 1);
        assert_eq!(svg.matches("<circle").count(), 1);
        assert_eq!(svg.matches("<line").count(), 1 + 2 + 4);
        // the fitted size: limited by the row height for short labels, by the width for long ones
        let text = pad.text();
        let room = 0.75 * 0.5 * 696.0;
        let row_h = 0.05 * 572.0;
        let size = leg.fitted_size(&text, 2, row_h, room);
        assert!((size - 0.9 * row_h / 572.0).abs() < 1e-12);
        let size = leg.fitted_size(&text, 2, row_h, 60.0);
        assert!(size < 0.9 * row_h / 572.0);
        assert!(leg.widest(size, &text, 2).iter().sum::<f64>() <= 60.0);
        assert!(leg.widest(size / 0.9, &text, 2).iter().sum::<f64>() > 60.0);
    }
}
