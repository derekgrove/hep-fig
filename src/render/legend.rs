//! Legends: rows of entries in one or more columns, a symbol at the left of each entry and the label after it;
//! with text size 0 the size is chosen to fit.
//!
//! To be rewritten from the behaviour brief `primitives.md`.

use super::canvas::{Canvas, Color};
use super::pad::PadRect;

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
    /// A legend over (x1, y1)-(x2, y2) with the default look and no entries. Brief: primitives.md, "Legends".
    pub fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Legend {
        let _ = (x1, y1, x2, y2);
        todo!("primitives.md: Legends")
    }

    /// Paint the box and the entries in `pad`. Brief: primitives.md, "Legends".
    pub fn draw(&self, c: &mut Canvas, pad: &PadRect) {
        let _ = (c, pad);
        todo!("primitives.md: Legends")
    }
}
