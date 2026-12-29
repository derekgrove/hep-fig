//! In-frame text annotations, numeric formatters, and multi-line callout boxes.

use crate::render::axis::{format_g, pixel};
use crate::render::latex::FormSize;
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Stroke};
use crate::scene::layout::Lettering;

use super::Painter;

#[derive(Clone, Copy)]
pub(super) struct TextStyle {
    pub size: f64,
    /// ROOT alignment code (`11..33`: tens = left/center/right, units = bottom/middle/top).
    pub align: u8,
    pub color: Color,
    /// Rotation angle in degrees counter-clockwise.
    pub angle: f64,
}

impl TextStyle {
    pub fn new(size: f64, align: u8, color: Color) -> Self {
        Self {
            size,
            align,
            color,
            angle: 0.0,
        }
    }

    pub fn turned(self, angle: f64) -> Self {
        Self { angle, ..self }
    }

    fn is_turned(&self) -> bool {
        self.angle.abs() > 1e-6
    }
}

/// Text callout with optional rounded background box and border (rotation supported for single lines).
#[derive(Clone, Copy)]
pub(super) struct TextBox<'t> {
    pub text: &'t str,
    pub style: TextStyle,
    pub ground: Option<(Color, f64)>,
    pub border: Option<Color>,
    pub radius: f64,
}

/// Pre-measured lines of a text callout.
struct Block<'t> {
    lines: Vec<(&'t str, FormSize)>,
    /// Minimum line height and inter-line gap in pixels.
    least: f64,
    gap: f64,
    width: f64,
    height: f64,
}

impl<'t> Block<'t> {
    fn measure(text: &'t str, size: f64, letters: Lettering) -> Self {
        let em = size * letters.pad.height;
        let (least, gap) = (em * 0.95, (em * 0.28).max(4.0));
        let lines: Vec<_> = (text.split('\n'))
            .map(|line| (line, letters.measure(line, size)))
            .collect();
        let heights = lines.iter().map(|(_, extent)| extent.height().max(least));
        Self {
            least,
            gap,
            width: lines
                .iter()
                .map(|(_, extent)| extent.width)
                .fold(0.0, f64::max),
            height: heights.sum::<f64>() + gap * (lines.len() - 1) as f64,
            lines,
        }
    }

    /// Padding in pixels between text and the box border.
    fn padding(&self) -> (f64, f64) {
        if self.lines.len() == 1 {
            (7.0, 4.5)
        } else {
            (8.0, 6.0)
        }
    }
}

/// Top-left corner of a `w × h` box aligned to `(x, y)`.
fn corner(align: u8, (x, y): (f64, f64), w: f64, h: f64) -> (f64, f64) {
    let left = match align / 10 {
        1 => x,
        3 => x - w,
        _ => x - 0.5 * w,
    };
    let top = match align % 10 {
        1 => y - h,
        3 => y,
        _ => y - 0.5 * h,
    };
    (left, top)
}

/// Draws the rounded background/border box if either fill or stroke is enabled.
pub(super) fn rounded_box(
    c: &mut Canvas,
    rect: PadRect,
    radius: f64,
    ground: Option<(Color, f64)>,
    border: Option<Color>,
) {
    if ground.is_none() && border.is_none() {
        return;
    }
    let pen = border.map(|color| Stroke::solid(color, c.line_unit()));
    let PadRect { x, y, w, h } = rect;
    let (color, alpha) = (ground.map(|g| g.0), ground.map_or(0.0, |g| g.1));
    c.rounded_rect(x, y, w, h, radius, color, alpha, pen.as_ref());
}

impl Painter<'_> {
    /// Draws a single line of text snapped to integer canvas pixels.
    pub(super) fn write(&mut self, text: &str, (x, y): (f64, f64), style: TextStyle) {
        let mut label = (self.text)
            .label(text, x, y, style.size, style.align)
            .color(style.color);
        if style.is_turned() {
            label = label.angle(style.angle);
        }
        label.draw(self.c, &self.text.pad);
    }

    pub(super) fn text_box(&mut self, text: &TextBox, at: (f64, f64)) {
        let TextBox {
            text,
            style,
            ground,
            border,
            radius,
        } = *text;
        if text.trim().is_empty() {
            return;
        }
        let is_boxed = ground.is_some() || border.is_some();
        if !is_boxed && !text.contains('\n') {
            return self.write(text, at, style);
        }
        let grown = |(x, y): (f64, f64), w: f64, h: f64, (dx, dy): (f64, f64)| PadRect {
            x: x - dx,
            y: y - dy,
            w: w + 2.0 * dx,
            h: h + 2.0 * dy,
        };
        let block = Block::measure(text, style.size, self.text);
        if let [(line, extent)] = block.lines[..] {
            let (w, h) = (extent.width, extent.height());
            if style.is_turned() {
                // Rotate the background box about the anchor to match `Latex::draw` text rotation.
                let anchor = (pixel(at.0), pixel(at.1));
                let left = match style.align / 10 {
                    2 => -(0.5 * w).floor(),
                    3 => -w,
                    _ => 0.0,
                };
                let baseline = match style.align % 10 {
                    0 => -extent.under,
                    2 => 0.5 * (extent.over - extent.under) + 1.0,
                    3 => extent.over,
                    _ => 0.0,
                };
                let corner = (anchor.0 + left, anchor.1 + baseline - extent.over);
                let rect = grown(corner, w, h, (5.0, 2.5));
                self.c.begin_rotate(style.angle, anchor.0, anchor.1);
                rounded_box(self.c, rect, radius.min(4.0), ground, border);
                self.c.end_group();
            } else {
                let rect = grown(corner(style.align, at, w, h), w, h, block.padding());
                rounded_box(self.c, rect, radius, ground, border);
            }
            return self.write(line, at, style);
        }

        let (left, top) = corner(style.align, at, block.width, block.height);
        let rect = grown((left, top), block.width, block.height, block.padding());
        rounded_box(self.c, rect, radius, ground, border);
        let x = match style.align / 10 {
            1 => left,
            3 => left + block.width,
            _ => left + 0.5 * block.width,
        };
        let style = TextStyle::new(style.size, style.align / 10 * 10 + 2, style.color);
        let mut y = top;
        for (line, extent) in &block.lines {
            let height = extent.height().max(block.least);
            if !line.trim().is_empty() {
                self.write(line, (x, y + 0.5 * height), style);
            }
            y += height + block.gap;
        }
    }

    /// Clamps a callout anchor `at` so its bounding box remains at least 6 px inside the frame.
    pub(super) fn moved_inside(&self, text: &TextBox, at: (f64, f64)) -> (f64, f64) {
        let Frame {
            x0,
            x1,
            top,
            bottom,
            ..
        } = self.frames.y1;
        let block = Block::measure(text.text, text.style.size, self.text);
        let (dx, dy) = block.padding();
        let (left, upper) = corner(text.style.align, at, block.width, block.height);
        let shift = |from: f64, size: f64, least: f64, most: f64| {
            if from < least + 6.0 {
                (least + 6.0) - from
            } else if from + size > most - 6.0 {
                (most - 6.0) - (from + size)
            } else {
                0.0
            }
        };
        (
            at.0 + shift(left - dx, block.width + 2.0 * dx, x0, x1),
            at.1 + shift(upper - dy, block.height + 2.0 * dy, top, bottom),
        )
    }
}

/// Formats `v` using Python-style specs (`.2f`, `.1e`, `.3g`, `.0%`, `d`), defaulting to 3 significant digits.
pub(super) fn format_num(v: f64, format: &str) -> String {
    if !v.is_finite() {
        return String::new();
    }
    let format = (format.trim())
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim_start_matches(':')
        .trim_start_matches('%');
    let digits = |kind: char| {
        let digits = format.strip_prefix('.')?.strip_suffix(kind)?;
        // Cap precision at 1074 digits (maximum decimal places of an `f64` subnormal).
        Some(digits.parse::<usize>().ok()?.min(1100))
    };
    if format == "d" || format == "i" {
        format!("{:.0}", v.round())
    } else if let Some(n) = digits('f') {
        format!("{v:.n$}")
    } else if let Some(n) = digits('e') {
        format!("{v:.n$e}")
    } else if let Some(n) = digits('%') {
        format!("{:.n$}%", v * 100.0)
    } else {
        format_g(v, digits('g').map_or(3, |n| n.max(1)))
    }
}
