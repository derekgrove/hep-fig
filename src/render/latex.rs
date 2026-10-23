//! Text layout for the `#` markup of analysis labels (sub- and superscripts, Greek letters and symbols, fractions,
//! roots, accents, bold and italic, colour and scale): measuring a label and drawing it on a canvas.
//!
//! To be rewritten from the behaviour brief `text.md`.

use super::canvas::{Canvas, Color};

/// The pad a text is drawn in, in canvas pixels.
#[derive(Debug, Clone, Copy)]
pub struct Pad {
    /// The smaller of the pad's width and height, in pixels (not rounded): text sizes are fractions of it.
    pub height: f64,
    /// The pad height in whole pixels, which the pixel size of text is taken from.
    pub ttf_height: f64,
}

impl Pad {
    /// The whole-pixel size of text of size `size` (a fraction of the pad height). Brief: text.md, "Sizes".
    pub fn px(&self, size: f64) -> f64 {
        let _ = size;
        todo!("text.md: Sizes")
    }

    /// How large a pixel of text is drawn, in canvas pixels. Brief: text.md, "Sizes".
    pub fn draw_scale(&self) -> f64 {
        todo!("text.md: Sizes")
    }
}

/// A formula's extent: width, height above the baseline (`over`) and below it (`under`), in pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FormSize {
    pub width: f64,
    pub over: f64,
    pub under: f64,
}

impl FormSize {
    pub fn height(&self) -> f64 {
        self.over + self.under
    }
}

/// A label: text, position (canvas pixels, y down), alignment (11..33: tens horizontal, units vertical), angle
/// (degrees, counter-clockwise), size (fraction of the pad height), font number and colour.
#[derive(Debug, Clone)]
pub struct Latex<'a> {
    pub text: &'a str,
    pub x: f64,
    pub y: f64,
    pub align: u8,
    pub angle: f64,
    pub size: f64,
    pub font: u16,
    pub color: Color,
}

impl<'a> Latex<'a> {
    pub fn new(text: &'a str, x: f64, y: f64, size: f64, font: u16, align: u8) -> Self {
        Latex { text, x, y, align, angle: 0.0, size, font, color: Color::BLACK }
    }

    pub fn angle(mut self, angle: f64) -> Self {
        self.angle = angle;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// The formula's extent in pixels. Brief: text.md, "Measuring".
    pub fn size(&self, pad: &Pad) -> FormSize {
        let _ = pad;
        todo!("text.md: Measuring")
    }

    /// Paint the formula. Brief: text.md, "Drawing" and "Alignment".
    pub fn draw(&self, canvas: &mut Canvas, pad: &Pad) {
        let _ = (canvas, pad);
        todo!("text.md: Drawing")
    }
}

/// A line width of 1 in canvas pixels of a 1196-pixel-wide figure on a 20 cm page (566.929/1196 points per pixel):
/// width w is drawn 0.75*w points wide. Other canvases: [`Canvas::line_unit`].
pub const LINE_UNIT: f64 = 0.75 / (566.929_133_858_267_7 / 1196.0);
