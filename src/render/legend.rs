//! Legends: rows of entries in one or more columns, a symbol at the left of each entry and the label after it;
//! with text size 0 the size is chosen to fit.
//!
//! Each column is a symbol area (`margin` of the box's width shared out evenly) followed by its labels; with
//! several columns the room for labels is shared in proportion to each column's widest label.

use super::axis::{measure, pixel};
use super::canvas::{steps, Canvas, Color, Stroke};
use super::latex::{Latex, Pad};
use super::marker;
use super::pad::PadRect;
pub use crate::plots::LineStyle;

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
        Entry {
            label: label.to_string(),
            option: String::new(),
            line: None,
            fill: None,
            marker: None,
            graph: false,
        }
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
            let width = measure(&e.label, size, self.font, self.align, text).width;
            w[i % columns] = w[i % columns].max(width);
        }
        w
    }

    /// The largest text size at most 90% of a row's height (`row_h` pixels) with which the widest labels of the
    /// columns fit in `room` pixels together.
    fn fitted_size(&self, text: &Pad, columns: usize, row_h: f64, room: f64) -> f64 {
        let by_height = 0.9 * row_h / text.height;
        let probe: f64 = self.widest(PROBE_SIZE, text, columns).iter().sum();
        let mut size = if probe > 0.0 {
            by_height.min(PROBE_SIZE * room / probe)
        } else {
            by_height
        };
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
        let (left, right, top, bottom) = (
            pad.x(self.x1),
            pad.x(self.x2),
            pad.y(self.y2),
            pad.y(self.y1),
        );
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

        let size = if self.text_size > 0.0 {
            self.text_size
        } else {
            self.fitted_size(&text, columns, row_h, room)
        };

        // the columns' label widths share the room in proportion to their widest labels
        let widest = self.widest(size, &text, columns);
        let total: f64 = widest.iter().sum();
        let mut starts = Vec::with_capacity(columns);
        let mut x = left;
        for w in &widest {
            let label_w = if total > 0.0 {
                room * w / total
            } else {
                room / columns as f64
            };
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
            let (x, y) = (pixel(label_x), pixel(label_y));
            Latex::new(&e.label, x, y, size, self.font, self.align).draw(c, &text);
        }
    }

    /// An entry's symbol centred on (x, y) in a symbol area `w` wide and a row `h` tall.
    fn symbol(&self, c: &mut Canvas, e: &Entry, x: f64, y: f64, w: f64, h: f64) {
        let option = e.option.to_ascii_lowercase();
        let unit = c.line_unit();
        let (color, width) = e.line.unwrap_or((Color::BLACK, 1.0));
        let pen = Stroke::solid(color, width * unit);
        let (half_w, half_h) = (0.35 * w, 0.35 * h);
        if option.contains('f') {
            let (left, top) = (x - half_w, y - half_h);
            if let Some((color, alpha)) = e.fill {
                c.root_box(left, top, x + half_w, y + half_h, color, alpha);
            }
            if e.line.is_some() && !option.contains('l') {
                c.rect(left, top, 2.0 * half_w, 2.0 * half_h, None, Some(&pen));
            }
        }
        if option.contains('l') {
            c.line(x - half_w, y, x + half_w, y, &pen);
        }
        let shown = e.marker.filter(|_| option.contains('p'));
        if option.contains('e') {
            let reach = 0.3 * h;
            if error_bar(c, x, y, shown, reach, &pen) && e.graph && self.end_error_size > 0.0 {
                let end = self.end_error_size;
                c.line(x - end, y - reach, x + end, y - reach, &pen);
                c.line(x - end, y + reach, x + end, y + reach, &pen);
            }
        }
        if let Some((style, size, color)) = shown {
            marker::draw(c, style, x, y, size, color);
        }
    }
}

/// Draws a vertical error bar extending `reach` pixels above and below `(x, y)`, split around the
/// marker. Returns `true` if any part of the bar extends beyond the marker gap.
fn error_bar(
    c: &mut Canvas,
    x: f64,
    y: f64,
    marker: Option<(i32, f64, Color)>,
    reach: f64,
    pen: &Stroke,
) -> bool {
    let gap = marker.map_or(0.0, |(style, size, _)| marker::error_gap(style, size).1);
    let shown = reach > gap;
    if shown {
        c.line(x, y - gap, x, y - reach, pen);
        c.line(x, y + gap, x, y + reach, pen);
    }
    shown
}

/// Where a [`UnifiedLegend`] should be placed relative to a plot frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LegendPlacement {
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
    TopCenter,
    BottomCenter,
    Auto,
    /// Explicit top-left anchor `(fx, fy)` in axes-relative coordinates (`(0, 0)` bottom-left,
    /// `(1, 1)` top-right; values `> 1.0` naturally place outside the frame).
    Anchor(f64, f64),
    /// Outside the frame on the right sidebar (ideal for dense multi-experiment plots).
    OutsideRight,
    None,
}

impl LegendPlacement {
    /// Parse a human-friendly placement string (e.g. `"auto"`, `"top_right"`, `"bottom_center"`,
    /// `"outside_right"`, `"none"`), falling back to `default`.
    pub fn parse(s: Option<&str>, default: Self) -> Self {
        match s
            .map(|v| v.trim().to_ascii_lowercase().replace(['_', ' '], "-"))
            .as_deref()
        {
            Some("auto" | "best") => Self::Auto,
            Some("top-right" | "upper-right" | "right") => Self::TopRight,
            Some("top-left" | "upper-left" | "left") => Self::TopLeft,
            Some("bottom-right" | "lower-right") => Self::BottomRight,
            Some("bottom-left" | "lower-left") => Self::BottomLeft,
            Some("top-center" | "upper-center" | "center" | "top") => Self::TopCenter,
            Some("bottom-center" | "lower-center" | "bottom") => Self::BottomCenter,
            Some("outside-right" | "outside" | "sidebar" | "right-sidebar" | "right-outside") => {
                Self::OutsideRight
            }
            Some("none" | "off" | "hide") => Self::None,
            _ => default,
        }
    }
}

/// One row or section heading inside a [`UnifiedLegend`].
#[derive(Debug, Clone, PartialEq)]
pub struct UnifiedLegendEntry {
    /// Entry label (supports full ROOT TLatex markup).
    pub label: String,
    /// Render as a section heading spanning swatch + label with no swatch glyph
    /// (e.g. `"Line Conventions"` or `"95% CL upper limits"`).
    pub is_header: bool,
    /// Filled swatch box `(color, alpha)`.
    pub fill: Option<(Color, f64)>,
    /// Optional border outline `(color, width_units)` drawn around a filled/hatched swatch rectangle.
    pub fill_edge: Option<(Color, f64)>,
    /// Clipped hatch pattern `(pattern, color, alpha)` drawn inside the swatch rectangle.
    /// Supports `"/"`, `"\\"`, `"x"`, `"|"`, `"-"`, `"+"`, `"."`, `"o"` and dense repeats (`"///"`, `"xxx"`).
    pub hatch: Option<(String, Color, f64)>,
    /// Top & bottom flanking lines `(color, width_units, style)` for composite `±1σ` band swatches.
    pub band_lines: Option<(Color, f64, LineStyle)>,
    /// Center horizontal line `(color, width_units, style)`.
    pub line: Option<(Color, f64, LineStyle)>,
    /// Centered marker `(style, size, color)`.
    pub marker: Option<(i32, f64, Color)>,
    /// Optional contrasting outline colour for filled markers (via [`marker::open_counterpart`]).
    pub marker_edge: Option<Color>,
    /// Draw a vertical error bar through the marker (standard HEP Data swatch).
    pub error_bar: bool,
}

impl UnifiedLegendEntry {
    /// Create a plain entry with no swatch glyphs yet (compose via builder methods).
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            is_header: false,
            fill: None,
            fill_edge: None,
            hatch: None,
            band_lines: None,
            line: None,
            marker: None,
            marker_edge: None,
            error_bar: false,
        }
    }

    /// Create a section heading entry (`is_header = true`, no swatch glyph).
    pub fn header(label: impl Into<String>) -> Self {
        Self {
            is_header: true,
            ..Self::new(label)
        }
    }

    /// Create a standard HEP Data entry (black filled circle marker + vertical error bar).
    pub fn data(label: impl Into<String>) -> Self {
        Self::new(label)
            .with_marker(20, 1.0, Color::BLACK)
            .with_error_bar(true)
    }

    /// Create a line-only entry.
    pub fn line_entry(
        label: impl Into<String>,
        color: Color,
        width: f64,
        style: LineStyle,
    ) -> Self {
        Self::new(label).with_line(color, width, style)
    }

    /// Create a filled-box entry.
    pub fn fill_entry(label: impl Into<String>, color: Color, alpha: f64) -> Self {
        Self::new(label).with_fill(color, alpha)
    }

    pub fn as_header(mut self) -> Self {
        self.is_header = true;
        self
    }

    pub fn with_fill(mut self, color: Color, alpha: f64) -> Self {
        self.fill = Some((color, alpha));
        self
    }

    pub fn with_fill_edge(mut self, color: Color, width: f64) -> Self {
        self.fill_edge = Some((color, width));
        self
    }

    pub fn with_hatch(mut self, pattern: impl Into<String>, color: Color, alpha: f64) -> Self {
        self.hatch = Some((pattern.into(), color, alpha));
        self
    }

    pub fn with_band_lines(mut self, color: Color, width: f64, style: LineStyle) -> Self {
        self.band_lines = Some((color, width, style));
        self
    }

    pub fn with_line(mut self, color: Color, width: f64, style: LineStyle) -> Self {
        self.line = Some((color, width, style));
        self
    }

    pub fn with_marker(mut self, style: i32, size: f64, color: Color) -> Self {
        self.marker = Some((style, size, color));
        self
    }

    pub fn with_marker_edge(mut self, color: Color) -> Self {
        self.marker_edge = Some(color);
        self
    }

    pub fn with_error_bar(mut self, enabled: bool) -> Self {
        self.error_bar = enabled;
        self
    }
}

/// First-class multi-column rich legend engine supporting optional titles, full-width section
/// headers, filled/hatched/composite `±1σ` band swatches, lines, markers with outlines, error bars,
/// exact pixel measurement ([`UnifiedLegend::measure`]), and pixel-exact positioning ([`UnifiedLegend::draw_at`]).
#[derive(Debug, Clone, PartialEq)]
pub struct UnifiedLegend {
    pub entries: Vec<UnifiedLegendEntry>,
    pub title: Option<String>,
    /// Number of columns (`>= 1`). Automatic per-column measured width prevents truncation/overlap.
    pub ncol: usize,
    /// Label text size as a fraction of `pad.height`.
    pub font_size: f64,
    /// ROOT font code (default `42`).
    pub font: u16,
    /// Optional fixed row height in pixels (`None` auto-sizes cleanly to tallest TLatex entry).
    pub row_height: Option<f64>,
    /// Horizontal gap between adjacent columns in pixels.
    pub col_gap: f64,
    /// Swatch rectangle width in pixels.
    pub swatch_w: f64,
    /// Swatch rectangle height in pixels.
    pub swatch_h: f64,
    /// Horizontal gap between swatch and label text in pixels.
    pub swatch_gap: f64,
    /// Draw a rectangular frame around the legend box.
    pub frame: bool,
    /// Box background colour (drawn when `bg_alpha > 0.0`).
    pub bg_color: Color,
    /// Box background opacity (`0.0` = transparent, `1.0` = opaque).
    pub bg_alpha: f64,
    /// Border colour (drawn when `frame == true`).
    pub border_color: Color,
    /// Border width in `Canvas::line_unit()` units.
    pub border_width: f64,
    /// Optional explicit inner horizontal padding in pixels (`None` uses automatic framed/frameless default).
    pub pad_x: Option<f64>,
    /// Optional explicit inner vertical padding in pixels (`None` uses automatic framed/frameless default).
    pub pad_y: Option<f64>,
}

impl Default for UnifiedLegend {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            title: None,
            ncol: 1,
            font_size: 0.030,
            font: 42,
            row_height: None,
            col_gap: 18.0,
            swatch_w: 32.0,
            swatch_h: 14.0,
            swatch_gap: 9.0,
            frame: true,
            bg_color: Color::WHITE,
            bg_alpha: 1.0,
            border_color: Color(0.78, 0.78, 0.78),
            border_width: 1.0,
            pad_x: None,
            pad_y: None,
        }
    }
}

impl UnifiedLegend {
    pub fn new(entries: Vec<UnifiedLegendEntry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    pub fn push(&mut self, entry: UnifiedLegendEntry) -> &mut Self {
        self.entries.push(entry);
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn ncol(mut self, ncol: usize) -> Self {
        self.ncol = ncol.max(1);
        self
    }

    pub fn font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }

    pub fn font(mut self, font: u16) -> Self {
        self.font = font;
        self
    }

    pub fn row_height(mut self, height: Option<f64>) -> Self {
        self.row_height = height;
        self
    }

    pub fn col_gap(mut self, gap: f64) -> Self {
        self.col_gap = gap;
        self
    }

    pub fn swatch_w(mut self, w: f64) -> Self {
        self.swatch_w = w;
        self
    }

    pub fn swatch_h(mut self, h: f64) -> Self {
        self.swatch_h = h;
        self
    }

    pub fn swatch_gap(mut self, gap: f64) -> Self {
        self.swatch_gap = gap;
        self
    }

    pub fn frame(mut self, frame: bool) -> Self {
        self.frame = frame;
        self
    }

    pub fn bg_color(mut self, color: Color) -> Self {
        self.bg_color = color;
        self
    }

    pub fn bg_alpha(mut self, alpha: f64) -> Self {
        self.bg_alpha = alpha.clamp(0.0, 1.0);
        self
    }

    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = color;
        self
    }

    pub fn border_width(mut self, width: f64) -> Self {
        self.border_width = width;
        self
    }

    pub fn pad_x(mut self, px: f64) -> Self {
        self.pad_x = Some(px);
        self
    }

    pub fn pad_y(mut self, py: f64) -> Self {
        self.pad_y = Some(py);
        self
    }

    /// Returns whether the legend draws a border frame or opaque background.
    fn has_box(&self) -> bool {
        self.frame || self.bg_alpha > 0.0
    }

    /// Computes legend dimensions and column/row positions, or `None` if empty.
    fn layout(&self, pad: &Pad) -> Option<LegendLayout<'_>> {
        let title = self.title.as_deref().filter(|s| !s.is_empty());
        if self.entries.is_empty() && title.is_none() {
            return None;
        }
        let (pad_x, pad_y) = if self.has_box() {
            (12.0, 9.0)
        } else {
            (6.0, 4.0)
        };
        let pad_x = self.pad_x.unwrap_or(pad_x);
        let pad_y = self.pad_y.unwrap_or(pad_y);
        // Row height fitting `text` with padding, at least `least` px (or explicit `row_height`).
        let row_height = |text: f64, least: f64| {
            let height = (text + 6.0).max(least).max(20.0);
            self.row_height.unwrap_or(height)
        };
        let mut height = 2.0 * pad_y;
        // Maximum width of title/section headers and per-column entry widths.
        let mut widest = 0.0f64;
        let mut column_widths: Vec<f64> = Vec::new();

        let title = title.map(|text| {
            let size = self.font_size * 1.04;
            let extent = measure(text, size, heading_font(self.font, text), 12, pad);
            let title_h = row_height(extent.height(), size * pad.height * 1.38);
            widest = extent.width;
            height += title_h;
            if !self.entries.is_empty() {
                height += 4.0;
            }
            (text, size, title_h)
        });

        let least = (self.font_size * pad.height * 1.48).max(self.swatch_h + 6.0);
        let mut rows: Vec<LegendRow> = Vec::new();
        for group in self.entries.chunk_by(|a, b| !a.is_header && !b.is_header) {
            for entries in group.chunks(self.ncol.max(1)) {
                let mut tallest = 0.0f64;
                for (column, e) in entries.iter().enumerate() {
                    let font = self.label_font(e);
                    let extent = measure(&e.label, self.font_size, font, 12, pad);
                    tallest = tallest.max(extent.height());
                    if e.is_header {
                        widest = widest.max(extent.width);
                        continue;
                    }
                    let width = self.swatch_w + self.swatch_gap + extent.width;
                    match column_widths.get_mut(column) {
                        Some(w) => *w = w.max(width),
                        None => column_widths.push(width.max(0.0)),
                    }
                }
                let spaced = entries[0].is_header && (!rows.is_empty() || title.is_some());
                let row = LegendRow {
                    entries,
                    gap: if spaced { 4.0 } else { 0.0 },
                    height: row_height(tallest, least),
                };
                height += row.height + row.gap;
                rows.push(row);
            }
        }

        let gaps = column_widths.len().saturating_sub(1) as f64 * self.col_gap;
        let grid_w = column_widths.iter().sum::<f64>() + gaps;
        let mut x = 0.0;
        let columns = column_widths.iter().map(|w| {
            let start = x;
            x += w + self.col_gap;
            start
        });
        Some(LegendLayout {
            columns: columns.collect(),
            width: 2.0 * pad_x + grid_w.max(widest),
            height,
            pad_x,
            pad_y,
            title,
            rows,
        })
    }

    /// Exact rendered `(width, height)` in canvas pixels for sidebar layout and collision scoring.
    pub fn measure(&self, pad: Pad) -> (f64, f64) {
        self.layout(&pad)
            .map_or((0.0, 0.0), |lay| (lay.width, lay.height))
    }

    /// Draw the legend with its top-left corner at `(x, y)` in canvas pixels.
    pub fn draw_at(&self, c: &mut Canvas, pad: Pad, x: f64, y: f64) {
        let Some(lay) = self.layout(&pad) else {
            return;
        };
        if self.has_box() {
            let fill = (self.bg_alpha > 0.0).then_some((self.bg_color, self.bg_alpha));
            let border = (self.frame && self.border_width > 0.0)
                .then(|| Stroke::solid(self.border_color, self.border_width * c.line_unit()));
            c.rect_alpha(x, y, lay.width, lay.height, fill, border.as_ref());
        }

        let left = x + lay.pad_x;
        let mut y = y + lay.pad_y;
        let label = |c: &mut Canvas, text: &str, x: f64, y: f64, size: f64, font: u16| {
            Latex::new(text, pixel(x), pixel(y), size, font, 12).draw(c, &pad);
        };
        if let Some((text, size, height)) = lay.title {
            let font = heading_font(self.font, text);
            label(c, text, left, y + 0.5 * height, size, font);
            y += height;
            if !lay.rows.is_empty() {
                y += 4.0;
            }
        }
        for row in &lay.rows {
            y += row.gap;
            let middle = y + 0.5 * row.height;
            for (column, e) in row.entries.iter().enumerate() {
                let mut x = left;
                if !e.is_header {
                    x += lay.columns[column];
                    self.draw_swatch(c, e, x, middle, row.height);
                    x = x + self.swatch_w + self.swatch_gap;
                }
                label(c, &e.label, x, middle, self.font_size, self.label_font(e));
            }
            y += row.height;
        }
    }

    fn label_font(&self, e: &UnifiedLegendEntry) -> u16 {
        if e.is_header {
            heading_font(self.font, &e.label)
        } else {
            self.font
        }
    }

    fn draw_swatch(&self, c: &mut Canvas, e: &UnifiedLegendEntry, sx0: f64, cy: f64, row_h: f64) {
        let sx1 = sx0 + self.swatch_w;
        let sxm = 0.5 * (sx0 + sx1);
        let hh = 0.5 * self.swatch_h.min(row_h * 0.78);
        let sy0 = cy - hh;
        let sy1 = cy + hh;

        if let Some((col, alpha)) = e.fill {
            c.root_box(sx0, sy0, sx1, sy1, col, alpha);
        }
        let height = 2.0 * hh;
        if let Some((ref pat, col, alpha)) = e.hatch {
            draw_swatch_hatch(c, (sx0, sy0, self.swatch_w, height), pat, col, alpha);
        }
        if let Some((col, w)) = e.fill_edge.filter(|&(_, w)| w > 0.0) {
            let stroke = Stroke::solid(col, w * c.line_unit());
            c.rect(sx0, sy0, self.swatch_w, height, None, Some(&stroke));
        }
        for (line, ys) in [(e.band_lines, &[sy0, sy1][..]), (e.line, &[cy][..])] {
            if let Some((col, w, style)) = line.filter(|(_, _, style)| !style.is_none()) {
                let stroke = style.stroke(c, col, w);
                for &y in ys {
                    c.line(sx0, y, sx1, y, &stroke);
                }
            }
        }
        if e.error_bar {
            let (col, w) = match (e.line, e.marker) {
                (Some((col, w, _)), _) => (col, w),
                (None, Some((_, _, col))) => (col, 1.35),
                (None, None) => (Color::BLACK, 1.35),
            };
            let pen = Stroke::solid(col, w * c.line_unit());
            let reach = (0.42 * row_h).max(hh).min(0.46 * row_h);
            error_bar(c, sxm, cy, e.marker, reach, &pen);
        }
        if let Some((m_style, m_size, col)) = e.marker {
            marker::draw(c, m_style, sxm, cy, m_size, col);
            if let (Some(edge), Some(open)) = (e.marker_edge, marker::open_counterpart(m_style)) {
                marker::draw(c, open, sxm, cy, m_size, edge);
            }
        }
    }
}

/// Selects bold Helvetica for titles/headers unless the font or TLatex markup already overrides styling.
fn heading_font(base_font: u16, label: &str) -> u16 {
    let styled = ["#mbox", "#bf{", "#it{"].iter().any(|m| label.contains(m));
    if base_font == 42 && !styled {
        62
    } else {
        base_font
    }
}

/// One visual legend row: either a section header or up to `ncol` side-by-side entries.
struct LegendRow<'a> {
    entries: &'a [UnifiedLegendEntry],
    /// Vertical gap above this row.
    gap: f64,
    height: f64,
}

struct LegendLayout<'a> {
    width: f64,
    height: f64,
    pad_x: f64,
    pad_y: f64,
    /// Optional legend title with its font size and row height.
    title: Option<(&'a str, f64, f64)>,
    rows: Vec<LegendRow<'a>>,
    /// X offset for the start of each column.
    columns: Vec<f64>,
}

/// Draw crisp clipped vector hatch lines/dots inside a swatch rectangle `(x, y, w, h)`.
fn draw_swatch_hatch(
    c: &mut Canvas,
    (x, y, w, h): (f64, f64, f64, f64),
    pattern: &str,
    color: Color,
    alpha: f64,
) {
    if w <= 0.5 || h <= 0.5 || alpha <= 0.0 {
        return;
    }
    let pattern = pattern.trim().to_ascii_lowercase();
    let (mark, density) = match pattern.as_str() {
        "slash" | "diag" | "diagonal" => ('/', 1),
        "backslash" | "rdiag" => ('\\', 1),
        "cross" | "crosshatch" => ('x', 1),
        "vert" | "vertical" => ('|', 1),
        "horiz" | "horizontal" => ('-', 1),
        "plus" | "grid" => ('+', 1),
        "dots" | "dot" | "stipple" => ('.', 1),
        // Repeated single hatch symbol scales line density (up to 4x).
        marks => match marks.chars().next() {
            Some(m) if "/\\x|-+.o".contains(m) && marks.chars().all(|c| c == m) => {
                (m, marks.len().min(4))
            }
            _ => return,
        },
    };

    // Cap swatch hatch density at ~2,000 lines across regardless of swatch dimensions.
    let step = (5.6 / (1.0 + 0.45 * (density - 1) as f64))
        .clamp(2.4, 7.0)
        .max(w.hypot(h) / 2000.0);
    let pen = Stroke::solid(color, 0.95 * c.line_unit());
    let (rx, by) = (x + w, y + h);
    let columns = |from: f64| steps(x + from, step).take_while(move |&px| px < rx);
    let rows = || steps(y + 0.5 * step, step).take_while(move |&py| py < by);

    c.begin_clip(x, y, w, h);
    for (marks, from, to) in [("/x", by, y), ("\\x", y, by)] {
        if marks.contains(mark) {
            for d in steps(-h, step).take_while(|&d| d <= w + h) {
                c.line_alpha(x + d, from, x + d + h, to, &pen, alpha);
            }
        }
    }
    if "|+".contains(mark) {
        for px in columns(0.5 * step) {
            c.line_alpha(px, y, px, by, &pen, alpha);
        }
    }
    if "-+".contains(mark) {
        for py in rows() {
            c.line_alpha(x, py, rx, py, &pen, alpha);
        }
    }
    if ".o".contains(mark) {
        let r = if mark == 'o' { 1.35 } else { 0.85 };
        for (row, py) in rows().enumerate() {
            let first = if row.is_multiple_of(2) {
                0.5 * step
            } else {
                step
            };
            for px in columns(first) {
                c.circle(px, py, r, color);
            }
        }
    }
    c.end_clip();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_symbols_and_fitted_text() {
        let pad = PadRect::canvas(696.0, 572.0);
        let mut leg = Legend::new(0.0, 0.0, 0.5, 0.1);
        leg.columns = 2;
        let fill = Entry {
            option: "F".into(),
            fill: Some((Color::RED, 0.7)),
            ..Entry::text("+1#sigma Impact")
        };
        leg.entries = vec![
            Entry {
                option: "LP".into(),
                line: Some((Color::BLACK, 2.0)),
                marker: Some((20, 0.7, Color::BLACK)),
                ..Entry::text("Fit")
            },
            fill.clone(),
            Entry {
                option: "P".into(),
                marker: Some((5, 0.8, Color::BLACK)),
                ..Entry::text("Pull")
            },
            Entry {
                option: "e".into(),
                graph: true,
                ..Entry::text("err")
            },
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

    #[test]
    fn unified_legend_multicolumn_swatches_and_measure() {
        let pad = Pad {
            height: 700.0,
            ttf_height: 700.0,
        };
        let entries = vec![
            UnifiedLegendEntry::header("Line Conventions"),
            UnifiedLegendEntry::data("Data (138 fb^{-1})"),
            UnifiedLegendEntry::new("Expected #pm 1#sigma")
                .with_fill(Color::hex("#85D1FB").unwrap(), 0.45)
                .with_band_lines(Color::hex("#0072B2").unwrap(), 1.5, LineStyle::Dotted)
                .with_line(Color::hex("#0072B2").unwrap(), 2.2, LineStyle::Dashed),
            UnifiedLegendEntry::new("Total bkg. unc.")
                .with_fill(Color(0.85, 0.85, 0.85), 0.35)
                .with_hatch("///", Color(0.25, 0.25, 0.25), 0.85),
            UnifiedLegendEntry::new("Signal m_{#tilde{#chi}} = 250 GeV")
                .with_line(Color::hex("#BD1F01").unwrap(), 2.2, LineStyle::LongDash)
                .with_marker(21, 0.9, Color::hex("#BD1F01").unwrap())
                .with_marker_edge(Color::BLACK),
        ];

        let leg1 = UnifiedLegend::new(entries.clone())
            .title("95% CL upper limits")
            .ncol(1);
        let leg2 = UnifiedLegend::new(entries)
            .title("95% CL upper limits")
            .ncol(2);
        let (w1, h1) = leg1.measure(pad);
        let (w2, h2) = leg2.measure(pad);
        assert!(
            w2 > w1,
            "2-column legend ({w2}) should be wider than 1-column ({w1})"
        );
        assert!(
            h2 < h1,
            "2-column legend ({h2}) should be shorter than 1-column ({h1})"
        );

        let mut c = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        leg2.draw_at(&mut c, pad, 50.0, 40.0);
        let svg = c.svg();
        assert!(svg.contains("<clipPath"), "expected clipped hatch swatch");
        assert!(svg.contains("<circle"), "expected Data marker circle");
        assert!(svg.contains("95% CL upper limits"), "expected legend title");
        assert!(svg.contains("Line Conventions"), "expected section header");
        // Drawn outer box width/height matches measure() exactly
        let box_line = svg
            .lines()
            .find(|l| l.contains("x=\"50.0000\" y=\"40.0000\""))
            .unwrap();
        assert!(
            box_line.contains(&format!("width=\"{w2:.4}\"")),
            "width mismatch: {box_line}"
        );
        assert!(
            box_line.contains(&format!("height=\"{h2:.4}\"")),
            "height mismatch: {box_line}"
        );

        // Empty legend measures (0, 0) and draws nothing
        let empty = UnifiedLegend::default();
        assert_eq!(empty.measure(pad), (0.0, 0.0));
        let mut c_empty = Canvas::new(400.0, 300.0, 0.75);
        empty.draw_at(&mut c_empty, pad, 10.0, 10.0);
        assert_eq!(c_empty.svg().matches("<text").count(), 0);
    }

    #[test]
    fn legend_placement_parses_all_variants() {
        assert_eq!(
            LegendPlacement::parse(Some("outside_right"), LegendPlacement::Auto),
            LegendPlacement::OutsideRight
        );
        assert_eq!(
            LegendPlacement::parse(Some("sidebar"), LegendPlacement::Auto),
            LegendPlacement::OutsideRight
        );
        assert_eq!(
            LegendPlacement::parse(Some("bottom-center"), LegendPlacement::Auto),
            LegendPlacement::BottomCenter
        );
        assert_eq!(
            LegendPlacement::parse(Some("none"), LegendPlacement::TopRight),
            LegendPlacement::None
        );
    }

    #[test]
    fn unified_legend_uses_per_column_widths_and_draws_fill_edge() {
        let pad = Pad {
            height: 680.0,
            ttf_height: 680.0,
        };
        let orange = Color::hex("#FF8C00").unwrap();
        let entries = vec![
            UnifiedLegendEntry::fill_entry("WZ", Color(0.82, 0.82, 0.82), 1.0)
                .with_fill_edge(orange, 1.8),
            UnifiedLegendEntry::fill_entry(
                "Very long signal m(#tilde{#chi}_{1}^{0}) = 600 GeV",
                Color(0.1, 0.4, 0.8),
                0.5,
            ),
            UnifiedLegendEntry::fill_entry("ZZ", Color(0.2, 0.7, 0.3), 0.8),
            UnifiedLegendEntry::fill_entry("Short", Color::RED, 0.8),
        ];
        let leg_2col = UnifiedLegend::new(entries.clone())
            .ncol(2)
            .frame(false)
            .bg_alpha(0.0);
        let (w_2col, _) = leg_2col.measure(pad);
        let wide_only = UnifiedLegend::new(vec![entries[1].clone(), entries[1].clone()])
            .ncol(2)
            .frame(false)
            .bg_alpha(0.0);
        let (w_both_wide, _) = wide_only.measure(pad);
        assert!(
            w_2col + 80.0 < w_both_wide,
            "2-col legend must use tight per-column widths ({w_2col:.1} vs global-max {w_both_wide:.1})"
        );

        let mut c = Canvas::new(800.0, 500.0, 566.9 / 800.0);
        leg_2col.draw_at(&mut c, pad, 20.0, 20.0);
        let svg = c.svg();
        assert!(
            svg.contains("stroke=\"#ff8c00\""),
            "expected orange fill_edge rect stroke on swatch in SVG: {svg}"
        );
    }
}
