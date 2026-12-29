//! A drawing surface kept as SVG and saved as PDF (`svg2pdf`), PNG (`resvg`) or SVG.
//!
//! Coordinates are pixels of the figure with y pointing down, like ROOT's canvas pixels; the page size is set
//! separately in points, so a 1196x672-pixel ROOT canvas becomes the same 566.9x318.5-point page ROOT writes.
//!
//! The save path follows combine-fit's plot engine (combine-fit/src/plots/canvas.rs, `Canvas::save`), copied here because
//! those modules are private to combine-fit.

use std::f64::consts::SQRT_2;
use std::fmt::Write as _;
use std::path::Path;

use resvg::{tiny_skia, usvg};

use super::fonts::{self, Face};

/// An RGB colour with components in 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color(pub f64, pub f64, pub f64);

impl Color {
    pub const BLACK: Color = Color(0.0, 0.0, 0.0);
    pub const WHITE: Color = Color(1.0, 1.0, 1.0);
    pub const RED: Color = Color(1.0, 0.0, 0.0);

    /// From `#rrggbb` or `#rgb`.
    pub fn hex(s: &str) -> Option<Color> {
        let digits: Option<Vec<u8>> = s
            .trim()
            .trim_start_matches('#')
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect();
        match digits?[..] {
            [r, g, b] => Some(Color::bytes([17 * r, 17 * g, 17 * b])),
            [r1, r0, g1, g0, b1, b0] => {
                Some(Color::bytes([16 * r1 + r0, 16 * g1 + g0, 16 * b1 + b0]))
            }
            _ => None,
        }
    }

    /// Constructs an RGB [`Color`] from 0..=255 channel bytes.
    pub(super) fn bytes(rgb: [u8; 3]) -> Color {
        let [r, g, b] = rgb.map(|v| v as f64 / 255.0);
        Color(r, g, b)
    }
}

/// Line end-cap style for stroked paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

impl LineCap {
    fn svg(self) -> &'static str {
        match self {
            LineCap::Butt => "butt",
            LineCap::Round => "round",
            LineCap::Square => "square",
        }
    }
}

/// Line corner-join style for stroked polylines and polygons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

impl LineJoin {
    fn svg(self) -> &'static str {
        match self {
            LineJoin::Miter => "miter",
            LineJoin::Round => "round",
            LineJoin::Bevel => "bevel",
        }
    }
}

/// How a line is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub color: Color,
    /// Width in pixels.
    pub width: f64,
    /// Dash pattern in pixels (`None`: solid).
    pub dash: Option<Vec<f64>>,
}

impl Stroke {
    pub fn solid(color: Color, width: f64) -> Stroke {
        Stroke {
            color,
            width,
            dash: None,
        }
    }

    pub fn dashed(color: Color, width: f64, dash: Vec<f64>) -> Stroke {
        Stroke {
            color,
            width,
            dash: Some(dash),
        }
    }

    /// Upgrade to a [`StrokeStyle`] with the given line cap.
    pub fn with_cap(&self, cap: LineCap) -> StrokeStyle {
        StrokeStyle::from(self).with_cap(cap)
    }

    /// Upgrade to a [`StrokeStyle`] with the given line join.
    pub fn with_join(&self, join: LineJoin) -> StrokeStyle {
        StrokeStyle::from(self).with_join(join)
    }

    /// Upgrade to a [`StrokeStyle`] with the given stroke opacity (`0..1`).
    pub fn with_alpha(&self, alpha: f64) -> StrokeStyle {
        StrokeStyle::from(self).with_alpha(alpha)
    }

    /// Upgrade to a [`StrokeStyle`] with `Round` cap and `Round` join (prevents spiky miter
    /// joints on thick exclusion contours).
    pub fn round(&self) -> StrokeStyle {
        StrokeStyle::from(self).round()
    }
}

/// Extended stroke specification adding configurable [`LineCap`], [`LineJoin`], and stroke opacity.
///
/// Converts cleanly from [`Stroke`] and `&Stroke` with default `Butt` cap, `Miter` join, and
/// `alpha = 1.0`.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeStyle {
    pub stroke: Stroke,
    pub cap: LineCap,
    pub join: LineJoin,
    pub alpha: f64,
}

impl From<Stroke> for StrokeStyle {
    fn from(stroke: Stroke) -> StrokeStyle {
        StrokeStyle {
            stroke,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            alpha: 1.0,
        }
    }
}

impl From<&Stroke> for StrokeStyle {
    fn from(stroke: &Stroke) -> StrokeStyle {
        StrokeStyle::from(stroke.clone())
    }
}

impl StrokeStyle {
    pub fn solid(color: Color, width: f64) -> StrokeStyle {
        StrokeStyle::from(Stroke::solid(color, width))
    }

    pub fn with_cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }

    pub fn with_join(mut self, join: LineJoin) -> Self {
        self.join = join;
        self
    }

    pub fn with_alpha(mut self, alpha: f64) -> Self {
        self.alpha = alpha;
        self
    }

    /// Set both `LineCap::Round` and `LineJoin::Round`.
    pub fn round(self) -> Self {
        self.with_cap(LineCap::Round).with_join(LineJoin::Round)
    }
}

/// Appends `v` formatted identically to `{v:.4}`.
/// Uses exact 64-bit integer arithmetic for `|v| < 1e12`, avoiding `std::fmt` overhead on hot SVG paths.
fn push_number(out: &mut String, v: f64) {
    if v.is_nan() || v.abs() >= 1e12 {
        let _ = write!(out, "{v:.4}");
        return;
    }
    // |v| * 10^4 = (mantissa * 5^4) / 2^shift = (mantissa * 625) / 2^(1071 - biased_exp).
    let bits = v.to_bits();
    let scaled = ((bits & ((1 << 52) - 1)) | (1 << 52)) * 625;
    let shift = 1071 - ((bits >> 52) & 0x7ff);
    let mut units = 0;
    if shift < 64 {
        units = scaled >> shift;
        let (rest, half) = (scaled & ((1 << shift) - 1), 1 << (shift - 1));
        // Round half to even.
        if rest > half || (rest == half && units % 2 == 1) {
            units += 1;
        }
    }
    if v.is_sign_negative() {
        out.push('-');
    }
    // Emit decimal digits right-to-left, ensuring at least one digit precedes the decimal point.
    let mut text = [0u8; 20];
    let mut start = text.len();
    while units > 0 || text.len() - start < 6 {
        if text.len() - start == 4 {
            start -= 1;
            text[start] = b'.';
        }
        start -= 1;
        text[start] = b'0' + (units % 10) as u8;
        units /= 10;
    }
    out.extend(text[start..].iter().map(|&b| b as char));
}

/// Returns whether `c` is a valid XML 1.0 character.
fn is_xml(c: char) -> bool {
    !matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
}

/// Returns whether `c` can trigger right-to-left shaping (RTL script letters or bidi control characters).
fn is_right_to_left(c: char) -> bool {
    matches!(c,
        '\u{590}'..='\u{8ff}'
        | '\u{200f}' | '\u{202b}' | '\u{202e}' | '\u{2067}'
        | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'
        | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
}

/// Returns whether `c` can participate in a multi-glyph cluster (combining marks, invisible format
/// chars, complex-script vowel signs, emoji flag/skin-tone modifiers, or decomposed negated symbols).
fn is_joining(c: char) -> bool {
    (c.escape_debug().len() > 2 && !c.is_whitespace())
        || matches!(c,
            '\u{900}'..='\u{1cff}' | '\u{a800}'..='\u{abff}' | '\u{d7b0}'..='\u{d7ff}' | '\u{11000}'..='\u{16fff}'
            | '\u{1f1e6}'..='\u{1f1ff}' | '\u{1f3fb}'..='\u{1f3ff}'
            | '↚' | '↛' | '↮' | '⇎' | '≉' | '≮'..='≱')
}

/// Appends `c` to `out`, escaping XML special characters.
fn push_escaped(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        c => out.push(c),
    }
}

/// Builder that streams an SVG element and its attributes directly into a shared buffer.
struct Element<'a>(&'a mut String);

impl<'a> Element<'a> {
    fn new(out: &'a mut String, tag: &str) -> Element<'a> {
        out.push('<');
        out.push_str(tag);
        Element(out)
    }

    /// Terminates a self-closing SVG element (`/>\n`).
    fn end(self) {
        self.0.push_str("/>\n");
    }

    /// Appends raw SVG attribute text verbatim.
    fn raw(self, text: &str) -> Self {
        self.0.push_str(text);
        self
    }

    fn number(self, name: &str, value: f64) -> Self {
        let e = self.raw(" ").raw(name).raw("=\"");
        push_number(e.0, value);
        e.raw("\"")
    }

    /// Appends rectangle geometry attributes (`x`, `y`, `width`, `height`).
    fn place(self, x: f64, y: f64, w: f64, h: f64) -> Self {
        self.number("x", x)
            .number("y", y)
            .number("width", w)
            .number("height", h)
    }

    /// Appends `transform="rotate(-angle x y)"` (counter-clockwise by `angle` degrees about `(x, y)`).
    fn rotate(self, angle: f64, x: f64, y: f64) -> Self {
        let e = self.raw(" transform=\"rotate(");
        push_number(e.0, -angle);
        for v in [x, y] {
            e.0.push(' ');
            push_number(e.0, v);
        }
        e.raw(")\"")
    }

    fn points(self, pts: &[(f64, f64)]) -> Self {
        let e = self.raw(" points=\"");
        for (i, &(x, y)) in pts.iter().enumerate() {
            if i > 0 {
                e.0.push(' ');
            }
            push_number(e.0, x);
            e.0.push(',');
            push_number(e.0, y);
        }
        e.raw("\"")
    }

    fn color(self, name: &str, color: Color) -> Self {
        let e = self.raw(" ").raw(name).raw("=\"#");
        for v in [color.0, color.1, color.2] {
            let byte = (v.clamp(0.0, 1.0) * 255.0).round() as u32;
            let digits = [byte / 16, byte % 16];
            e.0.extend(digits.map(|d| char::from_digit(d, 16).unwrap_or('0')));
        }
        e.raw("\"")
    }

    fn fill(self, fill: Option<Color>) -> Self {
        match fill {
            Some(color) => self.color("fill", color),
            None => self.raw(" fill=\"none\""),
        }
    }

    /// Appends fill color and optional `fill-opacity` (omitted at `>= 1.0`, `fill="none"` at `<= 0.0`).
    fn fill_alpha(self, fill: Option<(Color, f64)>) -> Self {
        match fill {
            Some((color, alpha)) if alpha >= 1.0 => self.fill(Some(color)),
            Some((_, alpha)) if alpha <= 0.0 => self.fill(None),
            Some((color, alpha)) => self.fill(Some(color)).number("fill-opacity", alpha),
            None => self.fill(None),
        }
    }

    fn pen(self, stroke: &Stroke, cap: LineCap, join: LineJoin) -> Self {
        let mut e = self
            .color("stroke", stroke.color)
            .number("stroke-width", stroke.width)
            .raw(" stroke-linecap=\"")
            .raw(cap.svg())
            .raw("\" stroke-linejoin=\"")
            .raw(join.svg())
            .raw("\"");
        if let Some(dash) = &stroke.dash {
            e = e.raw(" stroke-dasharray=\"");
            for (i, &v) in dash.iter().enumerate() {
                if i > 0 {
                    e.0.push(' ');
                }
                push_number(e.0, v);
            }
            e = e.raw("\"");
        }
        e
    }

    /// Appends stroke attributes for a shape outline, or `stroke="none"`.
    fn outline(self, stroke: Option<&Stroke>) -> Self {
        match stroke {
            Some(stroke) => self.pen(stroke, LineCap::Butt, LineJoin::Miter),
            None => self.raw(" stroke=\"none\""),
        }
    }

    /// Appends `fill="none"` and stroke attributes for a stroked path.
    fn stroke(self, stroke: &Stroke) -> Self {
        self.fill(None).outline(Some(stroke))
    }

    fn style(self, style: &StrokeStyle) -> Self {
        self.fill(None)
            .pen(&style.stroke, style.cap, style.join)
            .opacity("stroke-opacity", style.alpha)
    }

    /// Appends an opacity attribute when `alpha < 1.0`.
    fn opacity(self, name: &str, alpha: f64) -> Self {
        if alpha < 1.0 {
            self.number(name, alpha)
        } else {
            self
        }
    }
}

/// Upper bound on rasterized image area in pixels (4 GiB RGBA).
const MOST_PIXELS: u64 = 1 << 30;

/// The figure being drawn.
pub struct Canvas {
    width: f64,
    height: f64,
    pt_per_px: f64,
    /// Page size in points (at least the drawing's); the drawing sits in its lower-left corner.
    page: (f64, f64),
    /// The page's top-left corner in drawing pixels, when the page is a crop of the drawing.
    view: Option<(f64, f64)>,
    body: String,
    clips: String,
    next_id: usize,
}

pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| chunk.get(i).copied().unwrap_or(0) as usize;
        let bits = (byte(0) << 16) | (byte(1) << 8) | byte(2);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= chunk.len() {
                TABLE[(bits >> shift) & 63] as char
            } else {
                '='
            });
        }
    }
    out
}

/// Appends a closed polygon subpath (`M ... L ... Z`); ignores rings with fewer than 3 vertices.
fn push_ring(out: &mut String, pts: &[(f64, f64)]) {
    if pts.len() < 3 {
        return;
    }
    if !out.is_empty() {
        out.push(' ');
    }
    for (i, &(x, y)) in pts.iter().enumerate() {
        out.push_str(if i == 0 { "M" } else { " L" });
        push_number(out, x);
        out.push(' ');
        push_number(out, y);
    }
    out.push('Z');
}

/// Yields `from, from + step, ...` while floating-point addition still strictly advances.
pub(super) fn steps(from: f64, step: f64) -> impl Iterator<Item = f64> {
    std::iter::successors(Some(from), move |v| Some(v + step).filter(|next| next > v))
}

/// Multiplicity of each line/dot primitive requested by a hatch pattern string.
struct Hatch {
    slash: usize,
    backslash: usize,
    vertical: usize,
    horizontal: usize,
    dot: usize,
    circle: usize,
    large_circle: bool,
}

impl Hatch {
    /// Parses hatch symbol counts, returning `None` if no supported symbols appear.
    fn parse(pattern: &str) -> Option<Hatch> {
        let count = |marks: &str| pattern.chars().filter(|&c| marks.contains(c)).count();
        (count("/\\xX|-+.oO") > 0).then(|| Hatch {
            slash: count("/xX"),
            backslash: count("\\xX"),
            vertical: count("|+"),
            horizontal: count("-+"),
            dot: count("."),
            circle: count("oO"),
            large_circle: count("O") > 0,
        })
    }
}

impl Canvas {
    /// A white figure `width` x `height` pixels, each pixel `pt_per_px` points on the page.
    pub fn new(width: f64, height: f64, pt_per_px: f64) -> Canvas {
        let page = (width * pt_per_px, height * pt_per_px);
        Canvas {
            width,
            height,
            pt_per_px,
            page,
            view: None,
            body: String::new(),
            clips: String::new(),
            next_id: 0,
        }
    }

    /// Put the drawing on a page of `w` x `h` points, in its lower-left corner (the rest white, or the drawing's
    /// top and right edges cut off when the page is smaller). ROOT's PDFs do this: a 566.9x318.5-point canvas on a
    /// 567x319-point page, a 566.9x406.25-point one on a 567x406-point page (whole points, rounded).
    pub fn set_page(&mut self, w: f64, h: f64) {
        self.page = (w, h);
        self.view = None;
    }

    /// Cut the page down to what is drawn, `margin` points around it, as `pdfcrop --margins <margin>` does: the
    /// bounding box of every non-white mark, widened to whole points measured from the drawing's lower-left corner.
    pub fn crop_to_ink(&mut self, margin: f64) -> Result<(), String> {
        // the whole drawing, rasterised at 4 pixels per point
        let (w_pt, h_pt) = (self.width * self.pt_per_px, self.height * self.pt_per_px);
        self.set_page(w_pt, h_pt);
        let per_pt = 4.0;
        let pixmap = self.raster(per_pt * self.pt_per_px)?;
        let (pw, ph) = (pixmap.width() as usize, pixmap.height() as usize);
        let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
        for (i, px) in pixmap.pixels().iter().enumerate() {
            let px = px.demultiply();
            if px.alpha() > 0 && (px.red() < 255 || px.green() < 255 || px.blue() < 255) {
                let (x, y) = (i % pw, i / pw);
                (x0, x1, y0, y1) = (x0.min(x), x1.max(x + 1), y0.min(y), y1.max(y + 1));
            }
        }
        if x0 > x1 {
            return Ok(());
        }
        // whole points, y up from the drawing's bottom edge
        let pt = |v: usize| v as f64 / per_pt;
        let (left, right) = (pt(x0).floor(), pt(x1).ceil());
        let (low, high) = ((h_pt - pt(y1.min(ph))).floor(), (h_pt - pt(y0)).ceil());
        self.page = (right - left + 2.0 * margin, high - low + 2.0 * margin);
        self.view = Some((
            (left - margin) / self.pt_per_px,
            (h_pt - high - margin) / self.pt_per_px,
        ));
        Ok(())
    }

    /// The page in pixels.
    fn page_px(&self) -> (f64, f64) {
        (self.page.0 / self.pt_per_px, self.page.1 / self.pt_per_px)
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    /// Points per pixel on the page.
    pub fn pt_per_px(&self) -> f64 {
        self.pt_per_px
    }

    /// A ROOT line width of 1 in this canvas's pixels: ROOT's PDF draws line width w as 0.75 w points.
    pub fn line_unit(&self) -> f64 {
        0.75 / self.pt_per_px
    }

    fn element(&mut self, tag: &str) -> Element<'_> {
        Element::new(&mut self.body, tag)
    }

    fn line_element(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) -> Element<'_> {
        self.element("line")
            .number("x1", x1)
            .number("y1", y1)
            .number("x2", x2)
            .number("y2", y2)
    }

    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, stroke: &Stroke) {
        self.line_element(x1, y1, x2, y2).stroke(stroke).end();
    }

    /// A line drawn with stroke opacity `alpha` (`0..1`).
    pub fn line_alpha(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, stroke: &Stroke, alpha: f64) {
        if alpha >= 1.0 {
            return self.line(x1, y1, x2, y2, stroke);
        }
        if alpha <= 0.0 {
            return;
        }
        self.line_element(x1, y1, x2, y2)
            .stroke(stroke)
            .number("stroke-opacity", alpha)
            .end();
    }

    /// A line drawn with extended [`StrokeStyle`] (configurable cap, join, and opacity).
    pub fn line_styled(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        style: impl Into<StrokeStyle>,
    ) {
        let style = style.into();
        if style.alpha <= 0.0 {
            return;
        }
        self.line_element(x1, y1, x2, y2).style(&style).end();
    }

    pub fn polyline(&mut self, pts: &[(f64, f64)], stroke: &Stroke) {
        if pts.len() < 2 {
            return;
        }
        self.element("polyline").points(pts).stroke(stroke).end();
    }

    /// A polyline drawn with stroke opacity `alpha` (`0..1`).
    pub fn polyline_alpha(&mut self, pts: &[(f64, f64)], stroke: &Stroke, alpha: f64) {
        if alpha >= 1.0 {
            return self.polyline(pts, stroke);
        }
        if pts.len() < 2 || alpha <= 0.0 {
            return;
        }
        self.element("polyline")
            .points(pts)
            .stroke(stroke)
            .number("stroke-opacity", alpha)
            .end();
    }

    /// A polyline drawn with extended [`StrokeStyle`] (configurable cap, join, and opacity).
    pub fn polyline_styled(&mut self, pts: &[(f64, f64)], style: impl Into<StrokeStyle>) {
        let style = style.into();
        if pts.len() < 2 || style.alpha <= 0.0 {
            return;
        }
        self.element("polyline").points(pts).style(&style).end();
    }

    /// A filled polygon (even-odd rule, no outline).
    pub fn fill(&mut self, pts: &[(f64, f64)], color: Color) {
        if pts.len() < 3 {
            return;
        }
        self.element("polygon")
            .points(pts)
            .fill(Some(color))
            .raw(" fill-rule=\"evenodd\" stroke=\"none\"")
            .end();
    }

    /// A filled polygon drawn with opacity `alpha` (ROOT's transparent colours, `TColor::GetColorTransparent`).
    pub fn fill_alpha(&mut self, pts: &[(f64, f64)], color: Color, alpha: f64) {
        if pts.len() < 3 {
            return;
        }
        self.element("polygon")
            .points(pts)
            .fill(Some(color))
            .number("fill-opacity", alpha)
            .raw(" fill-rule=\"evenodd\" stroke=\"none\"")
            .end();
    }

    /// A closed outline (ROOT's `PaintPolyLine` of a closed shape, e.g. a marker).
    pub fn polygon(&mut self, pts: &[(f64, f64)], stroke: &Stroke) {
        if pts.len() < 2 {
            return;
        }
        self.element("polygon").points(pts).stroke(stroke).end();
    }

    /// A closed outline drawn with extended [`StrokeStyle`] (configurable cap, join, and opacity).
    pub fn polygon_styled(&mut self, pts: &[(f64, f64)], style: impl Into<StrokeStyle>) {
        let style = style.into();
        if pts.len() < 2 || style.alpha <= 0.0 {
            return;
        }
        self.element("polygon").points(pts).style(&style).end();
    }

    /// A rectangle (x, y is the top-left corner), filled and/or outlined.
    pub fn rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        fill: Option<Color>,
        stroke: Option<&Stroke>,
    ) {
        self.element("rect")
            .place(x, y, w, h)
            .fill(fill)
            .outline(stroke)
            .end();
    }

    /// A rectangle with optional translucent fill `(color, alpha)` and optional outline.
    pub fn rect_alpha(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        fill: Option<(Color, f64)>,
        stroke: Option<&Stroke>,
    ) {
        self.element("rect")
            .place(x, y, w, h)
            .fill_alpha(fill)
            .outline(stroke)
            .end();
    }

    /// A rounded rectangle (`rx` corner radius in pixels) with optional translucent fill and
    /// optional outline, suitable for callout and footnote boxes.
    #[allow(clippy::too_many_arguments)]
    pub fn rounded_rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        rx: f64,
        fill: Option<Color>,
        fill_alpha: f64,
        stroke: Option<&Stroke>,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = rx.max(0.0).min(0.5 * w).min(0.5 * h);
        self.element("rect")
            .place(x, y, w, h)
            .number("rx", r)
            .number("ry", r)
            .fill_alpha(fill.map(|color| (color, fill_alpha)))
            .outline(stroke)
            .end();
    }

    /// Draw an arrow from `(x1, y1)` to `(x2, y2)` with filled triangular arrowhead(s) of length
    /// `head_len` and full base width `head_w`.
    ///
    /// The shaft is trimmed cleanly to the base of each arrowhead so thick strokes never poke
    /// through the sharp tip. When `both_ends == true`, arrowheads are drawn at both ends.
    #[allow(clippy::too_many_arguments)]
    pub fn arrow(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        stroke: impl Into<StrokeStyle>,
        head_len: f64,
        head_w: f64,
        both_ends: bool,
    ) {
        let style = stroke.into();
        let dx = x2 - x1;
        let dy = y2 - y1;
        let len = dx.hypot(dy);
        if len < 1e-9 || style.alpha <= 0.0 {
            return;
        }
        let (ux, uy) = (dx / len, dy / len);
        let max_hl = if both_ends { 0.45 * len } else { 0.90 * len };
        let hl = head_len.max(0.0).min(max_hl);
        let hw = 0.5 * head_w.max(0.0);

        // Trim the shaft back to the arrowhead base (with tiny inward tuck to avoid anti-aliasing
        // gaps on Butt caps, while respecting Round/Square cap overhang).
        let cap_overhang = match style.cap {
            LineCap::Butt => 0.0,
            LineCap::Round | LineCap::Square => 0.5 * style.stroke.width,
        };
        let trim = if hl > 0.0 {
            (hl - (0.08 * hl).min(0.5)).max(cap_overhang).min(hl)
        } else {
            0.0
        };
        let (xa, ya, start_trim) = if both_ends {
            (x1 + ux * trim, y1 + uy * trim, trim)
        } else {
            (x1, y1, 0.0)
        };
        if len > trim + start_trim + 1e-6 {
            self.line_element(xa, ya, x2 - ux * trim, y2 - uy * trim)
                .style(&style)
                .end();
        }
        if hl > 0.0 && hw > 0.0 {
            let (color, alpha) = (style.stroke.color, style.alpha);
            // Tip position and unit vector pointing back along the shaft.
            let mut head = |x: f64, y: f64, bx: f64, by: f64| {
                let points = [
                    (x, y),
                    (x + bx * hl - uy * hw, y + by * hl + ux * hw),
                    (x + bx * hl + uy * hw, y + by * hl - ux * hw),
                ];
                if alpha >= 1.0 {
                    self.fill(&points, color);
                } else {
                    self.fill_alpha(&points, color, alpha);
                }
            };
            head(x2, y2, -ux, -uy);
            if both_ends {
                head(x1, y1, ux, uy);
            }
        }
    }

    /// Draw a directional triangular marker centered at `(cx, cy)` pointing at `dir_deg` degrees
    /// counter-clockwise from `+x` (`0°` right, `90°` up, `180°` left, `-90°`/`270°` down).
    ///
    /// Useful for off-scale ratio panel arrows and N-1 kinematic cut indicators.
    #[allow(clippy::too_many_arguments)]
    pub fn triangle_marker(
        &mut self,
        cx: f64,
        cy: f64,
        dir_deg: f64,
        size: f64,
        fill: Option<Color>,
        stroke: Option<&Stroke>,
    ) {
        if size <= 0.0 {
            return;
        }
        let rad = dir_deg.to_radians();
        let (fx, fy) = (rad.cos(), -rad.sin());
        let (px, py) = (-fy, fx);
        let half_len = 0.5 * size;
        let half_w = 0.42 * size;
        let (back_x, back_y) = (cx - half_len * fx, cy - half_len * fy);
        self.element("polygon")
            .points(&[
                (cx + half_len * fx, cy + half_len * fy),
                (back_x + half_w * px, back_y + half_w * py),
                (back_x - half_w * px, back_y - half_w * py),
            ])
            .fill(fill)
            .outline(stroke)
            .end();
    }

    /// An SVG path (`d` in canvas pixels), filled and/or stroked: ROOT's markers and curves.
    pub fn path(&mut self, d: &str, fill: Option<Color>, stroke: Option<&Stroke>) {
        self.path_element(d).fill(fill).outline(stroke).end();
    }

    /// An SVG path with optional translucent fill `(color, alpha)`, optional even-odd fill rule
    /// (for multi-ring polygons / bands with holes), and optional outline.
    pub fn path_alpha(
        &mut self,
        d: &str,
        fill: Option<(Color, f64)>,
        stroke: Option<&Stroke>,
        even_odd: bool,
    ) {
        let rule = if even_odd {
            " fill-rule=\"evenodd\""
        } else {
            ""
        };
        self.path_element(d)
            .fill_alpha(fill)
            .raw(rule)
            .outline(stroke)
            .end();
    }

    fn path_element(&mut self, d: &str) -> Element<'_> {
        self.element("path").raw(" d=\"").raw(d).raw("\"")
    }

    /// Embed a lossless zlib-compressed PNG image inside the SVG/PDF at `(x, y, w, h)` canvas pixels.
    /// `rgba` holds `px_w * px_h * 4` premultiplied RGBA bytes (row-major, top-to-bottom).
    /// Renders pixel-sharp in PNG (`image-rendering="pixelated"`) and as a single compressed
    /// `FlateDecode` PDF `ImageXObject` in PDF output, keeping dense 2D heatmaps compact.
    #[allow(clippy::too_many_arguments)]
    pub fn raster_rgba(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        px_w: u32,
        px_h: u32,
        rgba: &[u8],
    ) -> Result<(), String> {
        let expected = (px_w as usize)
            .saturating_mul(px_h as usize)
            .saturating_mul(4);
        if rgba.len() != expected || px_w == 0 || px_h == 0 {
            return Err(format!(
                "invalid raster buffer: {px_w}x{px_h}, {} bytes",
                rgba.len()
            ));
        }
        let mut pixmap =
            tiny_skia::Pixmap::new(px_w, px_h).ok_or("failed to allocate raster pixmap")?;
        pixmap.data_mut().copy_from_slice(rgba);
        let png = pixmap
            .encode_png()
            .map_err(|e| format!("raster PNG encode failed: {e}"))?;
        self.element("image")
            .place(x, y, w, h)
            .raw(" preserveAspectRatio=\"none\" image-rendering=\"pixelated\"")
            .raw(" href=\"data:image/png;base64,")
            .raw(&base64_encode(&png))
            .raw("\"")
            .end();
        Ok(())
    }

    /// A box as ROOT's PDF output fills one (`TPDF::DrawBox`, solid fill): an opaque colour is filled and outlined
    /// 0.4 points wide in the same colour; a transparent one (`alpha` < 1) only filled.
    pub fn root_box(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, color: Color, alpha: f64) {
        let (x, y, w, h) = (x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs());
        if alpha >= 1.0 {
            let edge = Stroke::solid(color, 0.4 / self.pt_per_px);
            self.rect(x, y, w, h, Some(color), Some(&edge));
        } else {
            self.fill_alpha(
                &[(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
                color,
                alpha,
            );
        }
    }

    fn circle_element(&mut self, cx: f64, cy: f64, r: f64) -> Element<'_> {
        self.element("circle")
            .number("cx", cx)
            .number("cy", cy)
            .number("r", r)
    }

    pub fn circle(&mut self, cx: f64, cy: f64, r: f64, color: Color) {
        self.circle_element(cx, cy, r)
            .fill(Some(color))
            .outline(None)
            .end();
    }

    /// Draws text with baseline starting at `(x, y)`, rotated `angle` degrees counter-clockwise.
    /// Characters disallowed in XML 1.0 are stripped.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        x: f64,
        y: f64,
        text: &str,
        face: Face,
        size: f64,
        color: Color,
        angle: f64,
    ) {
        let text: String = text.chars().filter(|&c| is_xml(c)).collect();
        if text.trim().is_empty() {
            return;
        }
        // Borrow Helvetica-shaped angle brackets and missing glyphs from Liberation Sans.
        let borrowed = |c: char| {
            (face.is_sans() && matches!(c, '<' | '>'))
                || (!fonts::has_glyph(c, face) && fonts::has_liberation_glyph(c))
        };
        // usvg can drop glyphs or panic when a secondary `<tspan>` contains multi-glyph clusters;
        // emit a single span in that case and let usvg handle fallback font selection.
        let in_spans = text
            .find(borrowed)
            .is_some_and(|start| !text[start..].contains(is_joining));

        let mut e = self
            .element("text")
            .number("x", x)
            .number("y", y)
            .raw(" ")
            .raw(face.svg_attributes())
            .number("font-size", size);
        // Disable kerning only for LTR text; rustybuzz misorders RTL runs with font-kerning:none, causing usvg panics.
        if !text.contains(is_right_to_left) {
            e = e.raw(" style=\"font-kerning:none\"");
        }
        e = e.color("fill", color);
        if angle != 0.0 {
            e = e.rotate(angle, x, y);
        }
        let out = e.raw(">").0;
        let upright = match face {
            Face::SansBold | Face::SansItalic | Face::SansBoldItalic => {
                " font-weight=\"normal\" font-style=\"normal\""
            }
            _ => "",
        };
        let mut inside = false;
        for c in text.chars() {
            if in_spans && borrowed(c) != inside {
                inside = !inside;
                if inside {
                    out.push_str("<tspan font-family=\"Liberation Sans\"");
                    out.push_str(upright);
                    out.push('>');
                } else {
                    out.push_str("</tspan>");
                }
            }
            push_escaped(out, c);
        }
        if inside {
            out.push_str("</tspan>");
        }
        out.push_str("</text>\n");
    }

    /// Begin an SVG group rotated `angle` degrees counter-clockwise about `(cx, cy)`.
    pub fn begin_rotate(&mut self, angle: f64, cx: f64, cy: f64) {
        self.element("g").rotate(angle, cx, cy).raw(">\n");
    }

    /// Close the innermost SVG `<g>` group.
    pub fn end_group(&mut self) {
        self.body.push_str("</g>\n");
    }

    /// Opens a clip group using the clip element written by `write`, closed by `end_clip`.
    fn begin_clip_to(&mut self, write: impl FnOnce(&mut String)) {
        let id = self.next_id;
        self.next_id += 1;
        let _ = write!(self.clips, "<clipPath id=\"c{id}\">");
        write(&mut self.clips);
        self.clips.push_str("/></clipPath>\n");
        let _ = writeln!(self.body, "<g clip-path=\"url(#c{id})\">");
    }

    /// Clip what follows to a rectangle until `end_clip`.
    pub fn begin_clip(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.begin_clip_to(|out| {
            Element::new(out, "rect").place(x, y, w, h);
        });
    }

    /// Clip what follows to an arbitrary SVG path `d` until `end_clip`.
    ///
    /// Sets both `fill-rule` and `clip-rule` (`evenodd` or `nonzero`) so `resvg`, `svg2pdf`, and
    /// all standalone SVG viewers respect multi-ring holes identically.
    pub fn begin_clip_path(&mut self, d: &str, even_odd: bool) {
        let rule = if even_odd { "evenodd" } else { "nonzero" };
        self.begin_clip_to(|out| {
            let _ = if d.trim().is_empty() {
                write!(out, "<rect x=\"0\" y=\"0\" width=\"0\" height=\"0\"")
            } else {
                write!(
                    out,
                    "<path d=\"{d}\" fill-rule=\"{rule}\" clip-rule=\"{rule}\""
                )
            };
        });
    }

    /// Clip what follows to a single polygon ring until `end_clip`.
    pub fn begin_clip_polygon(&mut self, pts: &[(f64, f64)]) {
        let mut d = String::new();
        push_ring(&mut d, pts);
        self.begin_clip_path(&d, false);
    }

    /// Clip what follows to one or more polygon rings (e.g., an annulus or exclusion band with
    /// holes when `even_odd == true`) until `end_clip`.
    pub fn begin_clip_polygons(&mut self, rings: &[Vec<(f64, f64)>], even_odd: bool) {
        let mut d = String::new();
        for ring in rings {
            push_ring(&mut d, ring);
        }
        self.begin_clip_path(&d, even_odd);
    }

    pub fn end_clip(&mut self) {
        self.end_group();
    }

    /// Emit pure-vector hatch strokes and/or stipple dots covering the box (x0, y0, x1, y1)
    /// (intended to run inside an active clip group).
    fn draw_hatch(
        &mut self,
        (x0, y0, x1, y1): (f64, f64, f64, f64),
        hatch: &Hatch,
        color: Color,
        line_width: f64,
        spacing: f64,
        alpha: f64,
    ) {
        let pad = line_width + 1.0;
        // Clamp huge off-canvas boxes so hatching stays bounded.
        let far = 100.0 * (self.width + self.height);
        let (x0, y0) = ((x0 - pad).max(-far), (y0 - pad).max(-far));
        let (x1, y1) = ((x1 + pad).min(far), (y1 + pad).min(far));
        // Scale spacing by pattern repetition count while capping at ~2,000 lines or ~1M dots.
        let min_step = ((x1 - x0).hypot(y1 - y0) / 2000.0).max(0.5);
        let step = |count: usize| (spacing / count as f64).max(min_step);
        let min_lattice = ((x1 - x0) * (y1 - y0) / 1e6).sqrt();
        // Multiples of `step` spanning `[floor(from / step) * step, to]`.
        let multiples = |from: f64, to: f64, step: f64| {
            steps((from / step).floor() * step, step).take_while(move |&v| v <= to + 1e-9)
        };

        let mut lines = String::new();
        let mut segment = |xa: f64, ya: f64, xb: f64, yb: f64| {
            for (mark, v) in [('M', xa), (' ', ya), ('L', xb), (' ', yb)] {
                lines.push(mark);
                push_number(&mut lines, v);
            }
        };
        if hatch.slash > 0 {
            // 45-deg up-right diagonals: x + y = c.
            for c in multiples(x0 + y0, x1 + y1, step(hatch.slash) * SQRT_2) {
                let (xa, xb) = (x0.max(c - y1), x1.min(c - y0));
                if xb > xa + 1e-6 {
                    segment(xa, c - xa, xb, c - xb);
                }
            }
        }
        if hatch.backslash > 0 {
            // 45-deg down-right diagonals: y - x = c.
            for c in multiples(y0 - x1, y1 - x0, step(hatch.backslash) * SQRT_2) {
                let (xa, xb) = (x0.max(y0 - c), x1.min(y1 - c));
                if xb > xa + 1e-6 {
                    segment(xa, xa + c, xb, xb + c);
                }
            }
        }
        if hatch.vertical > 0 {
            for x in multiples(x0, x1, step(hatch.vertical)).filter(|&x| x >= x0 - 1e-6) {
                segment(x, y0, x, y1);
            }
        }
        if hatch.horizontal > 0 {
            for y in multiples(y0, y1, step(hatch.horizontal)).filter(|&y| y >= y0 - 1e-6) {
                segment(x0, y, x1, y);
            }
        }
        if !lines.is_empty() {
            self.path_element(&lines)
                .fill(None)
                .color("stroke", color)
                .number("stroke-width", line_width)
                .raw(" stroke-linecap=\"butt\"")
                .opacity("stroke-opacity", alpha)
                .end();
        }

        if hatch.dot > 0 {
            let step = step(hatch.dot).max(min_lattice);
            let r = (line_width * 0.9).max(0.9).min(0.32 * step);
            self.element("g")
                .fill(Some(color))
                .opacity("fill-opacity", alpha)
                .raw(" stroke=\"none\">\n");
            self.stipple((x0, y0, x1, y1), step, r);
        }
        if hatch.circle > 0 {
            let step = step(hatch.circle).max(min_lattice);
            let scale = if hatch.large_circle { 0.28 } else { 0.20 };
            let r = (step * scale).max(line_width * 1.1).min(0.40 * step);
            self.element("g")
                .fill(None)
                .color("stroke", color)
                .number("stroke-width", line_width)
                .opacity("stroke-opacity", alpha)
                .raw(">\n");
            self.stipple((x0, y0, x1, y1), step, r);
        }
    }

    /// Emits circles of radius `r` on a staggered lattice of spacing `step` intersecting
    /// `(x0, y0, x1, y1)`, then closes the enclosing `<g>` group.
    fn stipple(&mut self, (x0, y0, x1, y1): (f64, f64, f64, f64), step: f64, r: f64) {
        // Lattice indices covering [lo, hi] with a 1-cell margin.
        let around = |lo: f64, hi: f64| {
            let (first, last) = ((lo / step).floor() as i64, (hi / step).ceil() as i64);
            first.saturating_sub(1)..=last.saturating_add(1)
        };
        for j in around(y0, y1) {
            let y = j as f64 * step;
            if y < y0 - r || y > y1 + r {
                continue;
            }
            let shift = if j % 2 == 0 { 0.0 } else { 0.5 * step };
            for i in around(x0, x1) {
                let x = i as f64 * step + shift;
                if x >= x0 - r && x <= x1 + r {
                    self.circle_element(x, y, r).end();
                }
            }
        }
        self.end_group();
    }

    /// Fill one or more polygon rings with a pure-vector `<clipPath>`-clipped hatch pattern.
    ///
    /// Supported pattern tokens (combinable, and repeating a character increases density by its
    /// count, e.g. `"///"`, `"\\\\\\"`, `"xxx"`):
    /// - `"/"`: 45° up-right diagonal lines
    /// - `"\\"`: 45° down-right diagonal lines
    /// - `"x"` / `"X"`: cross-hatch (`/` + `\`)
    /// - `"|"`: vertical lines
    /// - `"-"`: horizontal lines
    /// - `"+"`: orthogonal grid (`|` + `-`)
    /// - `"."`: filled stipple dots
    /// - `"o"` / `"O"`: open stipple circles
    ///
    /// Pure vector in SVG, PNG (`resvg`), and PDF (`svg2pdf`), with full even-odd hole support.
    #[allow(clippy::too_many_arguments)]
    pub fn hatch_polygons(
        &mut self,
        rings: &[Vec<(f64, f64)>],
        even_odd: bool,
        pattern: &str,
        color: Color,
        line_width: f64,
        spacing: f64,
        alpha: f64,
    ) {
        if alpha <= 0.0 || spacing <= 0.0 || line_width <= 0.0 {
            return;
        }
        let Some(hatch) = Hatch::parse(pattern) else {
            return;
        };
        let mut bbox = (f64::INFINITY, f64::INFINITY, -f64::INFINITY, -f64::INFINITY);
        for &(x, y) in rings.iter().filter(|ring| ring.len() >= 3).flatten() {
            if x.is_finite() && y.is_finite() {
                bbox = (bbox.0.min(x), bbox.1.min(y), bbox.2.max(x), bbox.3.max(y));
            }
        }
        if bbox.0 < bbox.2 && bbox.1 < bbox.3 {
            self.begin_clip_polygons(rings, even_odd);
            self.draw_hatch(bbox, &hatch, color, line_width, spacing, alpha);
            self.end_clip();
        }
    }

    /// Fill a single polygon with a pure-vector `<clipPath>`-clipped hatch pattern.
    #[allow(clippy::too_many_arguments)]
    pub fn hatch_polygon(
        &mut self,
        pts: &[(f64, f64)],
        pattern: &str,
        color: Color,
        line_width: f64,
        spacing: f64,
        alpha: f64,
    ) {
        let ring = [pts.to_vec()];
        self.hatch_polygons(&ring, false, pattern, color, line_width, spacing, alpha);
    }

    /// Fill a rectangle `(x, y, w, h)` with a pure-vector `<clipPath>`-clipped hatch pattern.
    #[allow(clippy::too_many_arguments)]
    pub fn hatch_rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        pattern: &str,
        color: Color,
        line_width: f64,
        spacing: f64,
        alpha: f64,
    ) {
        if w <= 0.0 || h <= 0.0 || alpha <= 0.0 || spacing <= 0.0 || line_width <= 0.0 {
            return;
        }
        if let Some(hatch) = Hatch::parse(pattern) {
            self.begin_clip(x, y, w, h);
            let bbox = (x, y, x + w, y + h);
            self.draw_hatch(bbox, &hatch, color, line_width, spacing, alpha);
            self.end_clip();
        }
    }

    /// The figure as an SVG document (text as text), sized to the page in pixels.
    pub fn svg(&self) -> String {
        let (pw, ph) = self.page_px();
        let (vx, vy) = self.view.unwrap_or((0.0, self.height - ph));
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{pw:.4}\" height=\"{ph:.4}\" viewBox=\"{vx:.4} {vy:.4} {pw:.4} {ph:.4}\" xml:space=\"preserve\">\n<defs>{}</defs>\n<rect x=\"{vx:.4}\" y=\"{vy:.4}\" width=\"{pw:.4}\" height=\"{ph:.4}\" fill=\"white\"/>\n{}</svg>\n",
            self.clips,
            self.body,
        )
    }

    fn tree(&self) -> Result<usvg::Tree, String> {
        let options = usvg::Options {
            fontdb: fonts::database(),
            font_family: "TeX Gyre Heros".into(),
            ..usvg::Options::default()
        };
        usvg::Tree::from_str(&self.svg(), &options).map_err(|e| e.to_string())
    }

    /// Rasterizes the page at `scale` image pixels per canvas pixel.
    fn raster(&self, scale: f64) -> Result<tiny_skia::Pixmap, String> {
        let tree = self.tree()?;
        let scale = scale as f32;
        let size = tree
            .size()
            .to_int_size()
            .scale_by(scale)
            .ok_or("the figure has no area")?;
        let (width, height) = (size.width(), size.height());
        if width as u64 * height as u64 > MOST_PIXELS {
            return Err(format!(
                "an image of {width} x {height} pixels is too large"
            ));
        }
        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or("the figure has no area")?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        Ok(pixmap)
    }

    /// Render this single canvas to PDF bytes.
    pub fn to_pdf(&self) -> Result<Vec<u8>, String> {
        let page = svg2pdf::PageOptions {
            dpi: (72.0 / self.pt_per_px) as f32,
        };
        svg2pdf::to_pdf(&self.tree()?, svg2pdf::ConversionOptions::default(), page)
            .map_err(|e| format!("{e:?}"))
    }

    /// Render this single canvas to PNG bytes at `dpi` pixels per inch of the page.
    pub fn to_png(&self, dpi: f64) -> Result<Vec<u8>, String> {
        let pixmap = self.raster(self.pt_per_px * dpi / 72.0)?;
        pixmap.encode_png().map_err(|e| e.to_string())
    }

    /// Render this single canvas to a self-contained SVG string with glyphs converted to paths
    /// using the embedded fonts (identical across all SVG viewers and browsers).
    pub fn to_svg_outlined(&self) -> Result<String, String> {
        let tree = self.tree()?;
        let options = usvg::WriteOptions {
            indent: usvg::Indent::None,
            attributes_indent: usvg::Indent::None,
            coordinates_precision: 3,
            ..usvg::WriteOptions::default()
        };
        let s = tree.to_string(&options);
        // The page size in points (so viewers show it at the PDF's size), with a viewBox
        // mapping the pixel coordinates onto that page.
        let (size, page) = (tree.size(), self.page);
        let mut out = format!(
            "<svg width=\"{:.3}pt\" height=\"{:.3}pt\" viewBox=\"0 0 {} {}\"",
            page.0,
            page.1,
            size.width() as f64,
            size.height() as f64
        );
        let end = s.find('>').ok_or("usvg wrote no SVG element")?;
        for attribute in s[..end].split(' ').skip(1) {
            if !["width=", "height=", "viewBox="]
                .iter()
                .any(|name| attribute.starts_with(name))
            {
                out.push(' ');
                out.push_str(attribute);
            }
        }
        out.push_str(&s[end..]);
        Ok(out)
    }

    /// Save as PDF, PNG (`dpi` pixels per inch of the page) or SVG, by the file extension.
    pub fn save(&self, path: &Path, dpi: f64) -> Result<(), String> {
        let bytes = match extension(path).as_str() {
            "pdf" => self.to_pdf()?,
            "png" => self.to_png(dpi)?,
            "svg" => self.to_svg_outlined()?.into_bytes(),
            other => {
                return Err(format!(
                    "{}: unknown figure format '{other}'; use .pdf, .png or .svg",
                    path.display()
                ))
            }
        };
        write(path, &bytes)
    }
}

/// Render one or more canvases as a single (possibly multi-page) PDF in memory.
pub fn pages_to_pdf(pages: &[Canvas]) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("no pages to encode".into());
    }
    if pages.len() == 1 {
        return pages[0].to_pdf();
    }
    use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref};
    let mut alloc = Ref::new(1);
    let catalog = alloc.bump();
    let tree_ref = alloc.bump();
    let page_refs: Vec<(Ref, Ref)> = pages.iter().map(|_| (alloc.bump(), alloc.bump())).collect();
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree_ref);
    pdf.pages(tree_ref)
        .kids(page_refs.iter().map(|p| p.0))
        .count(pages.len() as i32);
    for (canvas, &(page_ref, content_ref)) in pages.iter().zip(&page_refs) {
        let tree = canvas.tree()?;
        let (chunk, svg_ref) = svg2pdf::to_chunk(&tree, svg2pdf::ConversionOptions::default())
            .map_err(|e| format!("{e:?}"))?;
        let mut map = std::collections::HashMap::new();
        let chunk = chunk.renumber(|old| *map.entry(old).or_insert_with(|| alloc.bump()));
        let svg_ref = map[&svg_ref];
        // the page in points; the SVG (pixels) scaled onto it
        let (w, h) = (
            tree.size().width() as f64 * canvas.pt_per_px,
            tree.size().height() as f64 * canvas.pt_per_px,
        );
        let mut page = pdf.page(page_ref);
        page.media_box(Rect::new(0.0, 0.0, w as f32, h as f32));
        page.parent(tree_ref);
        page.contents(content_ref);
        page.resources().x_objects().pair(Name(b"S1"), svg_ref);
        page.finish();
        let mut content = Content::new();
        content
            .transform([w as f32, 0.0, 0.0, h as f32, 0.0, 0.0])
            .x_object(Name(b"S1"));
        pdf.stream(content_ref, &content.finish());
        pdf.extend(&chunk);
    }
    Ok(pdf.finish())
}

/// Returns the lowercase file extension, or an empty string if none is present.
fn extension(path: &Path) -> String {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.unwrap_or("").to_ascii_lowercase()
}

/// Create the parent directory and write the file.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Save several figures as one document: a PDF with one page per figure (as ROOT's `Print("x.pdf(")` ...
/// `Print("x.pdf)")` writes them); for PNG and SVG one file per figure, `<name>_page<i>.<ext>` (counting from 0, the
/// names Combine gives its canvases), or just `path` when there is one figure. Returns the files written.
pub fn save_pages(
    pages: &[Canvas],
    path: &Path,
    dpi: f64,
) -> Result<Vec<std::path::PathBuf>, String> {
    if pages.len() == 1 {
        pages[0].save(path, dpi)?;
        return Ok(vec![path.to_path_buf()]);
    }
    let ext = extension(path);
    if ext != "pdf" {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("figure");
        let mut out = Vec::new();
        for (i, p) in pages.iter().enumerate() {
            let file = path.with_file_name(format!("{stem}_page{i}.{ext}"));
            p.save(&file, dpi)?;
            out.push(file);
        }
        return Ok(out);
    }
    write(path, &pages_to_pdf(pages)?)?;
    Ok(vec![path.to_path_buf()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_fills_up_with_equal_signs() {
        let texts = ["", "M", "Ma", "Man", "Many"].map(|text| base64_encode(text.as_bytes()));
        assert_eq!(texts, ["", "TQ==", "TWE=", "TWFu", "TWFueQ=="]);
    }

    #[test]
    fn numbers_as_the_formatter_writes_them() {
        let same = |v: f64| {
            let mut text = String::new();
            push_number(&mut text, v);
            assert_eq!(text, format!("{v:.4}"), "{v:e}");
        };
        // every kind of bit pattern, and numbers of the size figures have: smooth, near ties and on them
        let mut bits = 1u64;
        for i in 0..200_000u64 {
            bits = bits
                .wrapping_mul(0x5851_f42d_4c95_7f2d)
                .wrapping_add(0x1405_7b7e_f767_814f);
            same(f64::from_bits(bits));
            let v = (bits >> 11) as f64 / (1u64 << 53) as f64 * 2000.0 - 1000.0;
            same(v);
            same((v * 1e4).round() / 1e4);
            same((v * 1e5).round() / 1e5);
            same((v * 32.0).round() / 32.0);
            same(i as f64 / 32.0 * 1e-3);
            same(v * 1e9);
        }
        for v in [
            0.0,
            5e-5,
            0.03125,
            0.09375,
            1e12,
            999_999_999_999.999_9,
            f64::MIN_POSITIVE,
            5e-324,
        ] {
            for v in [v, v.next_up(), v.next_down()] {
                same(v);
                same(-v);
            }
        }
        for v in [f64::MAX, f64::INFINITY, f64::NAN] {
            same(v);
            same(-v);
        }
    }

    #[test]
    fn crop_to_ink_keeps_the_marks_and_a_margin() {
        // a 100 x 50 px drawing at 1 pt/px with one black box from (20, 10) to (40, 30)
        let mut c = Canvas::new(100.0, 50.0, 1.0);
        c.rect(20.0, 10.0, 20.0, 20.0, Some(Color::BLACK), None);
        c.crop_to_ink(6.0).unwrap();
        assert_eq!(c.page, (32.0, 32.0));
        assert_eq!(c.view, Some((14.0, 4.0)));
        assert!(c
            .svg()
            .contains("viewBox=\"14.0000 4.0000 32.0000 32.0000\""));
    }

    #[test]
    fn svg_shows_the_whole_page() {
        // the drawing is 100 x 50 px at 0.5 pt/px on a 51 x 26 pt page: every viewer must see all of it
        let mut c = Canvas::new(100.0, 50.0, 0.5);
        c.set_page(51.0, 26.0);
        c.line(0.0, 0.0, 100.0, 50.0, &Stroke::solid(Color::BLACK, 1.0));
        let path = std::env::temp_dir().join(format!("hep_fig_test_{}.svg", std::process::id()));
        c.save(&path, 72.0).unwrap();
        let s = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(
            s.starts_with("<svg width=\"51.000pt\" height=\"26.000pt\" viewBox=\"0 0 102 52\""),
            "{}",
            &s[..200]
        );
        assert!(s.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    }

    #[test]
    fn annular_even_odd_hatch_renders_clean_hole_in_png_and_pdf() {
        // Both rings wound clockwise so ONLY true even-odd clipping leaves the center hole white!
        let outer = vec![(10.0, 10.0), (110.0, 10.0), (110.0, 110.0), (10.0, 110.0)];
        let inner = vec![(35.0, 35.0), (85.0, 35.0), (85.0, 85.0), (35.0, 85.0)];
        let mut c = Canvas::new(120.0, 120.0, 1.0);
        c.hatch_polygons(&[outer, inner], true, "x", Color::RED, 2.0, 8.0, 0.9);

        let svg = c.svg();
        assert!(svg.contains("<clipPath id=\"c0\"><path d="));
        assert!(svg.contains("fill-rule=\"evenodd\""));
        assert!(svg.contains("clip-rule=\"evenodd\""));

        // Verify PNG export at 150 DPI and PDF export both succeed
        let png = c.to_png(150.0).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let pdf = c.to_pdf().unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() > 400);

        // Pixel-level check via resvg at 1:1 scale: ink in the ring, pure white inside the hole
        let tree = c.tree().unwrap();
        let mut pixmap = tiny_skia::Pixmap::new(120, 120).unwrap();
        resvg::render(
            &tree,
            tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let pixel = |x: u32, y: u32| pixmap.pixel(x, y).unwrap().demultiply();

        // Inside the inner hole [40..80] x [40..80]: every pixel MUST be pure white!
        for y in 40..80 {
            for x in 40..80 {
                let px = pixel(x, y);
                assert_eq!(
                    (px.red(), px.green(), px.blue()),
                    (255, 255, 255),
                    "hatch leaked into even-odd hole at ({x}, {y})"
                );
            }
        }
        // Outside the outer square [0..6] x [0..6]: every pixel MUST be pure white!
        for y in 0..6 {
            for x in 0..6 {
                let px = pixel(x, y);
                assert_eq!((px.red(), px.green(), px.blue()), (255, 255, 255));
            }
        }
        // Inside the annular band [15..30] x [15..105]: MUST have red hatch ink!
        let mut inked = 0usize;
        for y in 15..105 {
            for x in 15..30 {
                let px = pixel(x, y);
                if px.green() < 200 && px.red() > 200 {
                    inked += 1;
                }
            }
        }
        assert!(
            inked > 200,
            "expected visible red hatch ink inside annulus, got {inked} pixels"
        );
    }

    #[test]
    fn hatch_patterns_and_density_scaling() {
        let mut c1 = Canvas::new(100.0, 100.0, 1.0);
        c1.hatch_rect(10.0, 10.0, 80.0, 80.0, "/", Color::BLACK, 1.0, 12.0, 1.0);
        let mut c3 = Canvas::new(100.0, 100.0, 1.0);
        c3.hatch_rect(10.0, 10.0, 80.0, 80.0, "///", Color::BLACK, 1.0, 12.0, 1.0);

        let segs1 = c1.svg().matches('L').count();
        let segs3 = c3.svg().matches('L').count();
        assert!(
            segs3 >= segs1 * 2 + 2,
            "expected /// ({segs3}) to be ~3x denser than / ({segs1})"
        );

        // Exercise every supported hatch token and verify PNG + PDF render cleanly
        let mut all = Canvas::new(360.0, 120.0, 1.0);
        let patterns = [
            "/", "\\", "x", "X", "///", "\\\\\\", "xxx", "|", "-", "+", ".", "o",
        ];
        for (idx, pat) in patterns.iter().enumerate() {
            let col = idx % 6;
            let row = idx / 6;
            let x = 10.0 + col as f64 * 56.0;
            let y = 10.0 + row as f64 * 52.0;
            all.hatch_rect(x, y, 48.0, 42.0, pat, Color(0.1, 0.3, 0.7), 1.0, 10.0, 0.75);
        }
        all.hatch_polygon(
            &[(20.0, 20.0), (50.0, 10.0), (45.0, 45.0)],
            "+",
            Color::RED,
            1.0,
            8.0,
            0.6,
        );
        assert!(all.to_png(100.0).unwrap().starts_with(b"\x89PNG"));
        assert!(all.to_pdf().unwrap().starts_with(b"%PDF-"));
    }

    #[test]
    fn stroke_style_caps_joins_and_polyline_alpha() {
        let base = Stroke::solid(Color::BLACK, 2.5);
        let line = |draw: &dyn Fn(&mut Canvas)| {
            let mut c = Canvas::new(100.0, 100.0, 1.0);
            draw(&mut c);
            c.svg()
        };
        assert_eq!(
            line(&|c| c.line_styled(1.0, 2.0, 3.0, 4.0, StrokeStyle::from(&base))),
            line(&|c| c.line(1.0, 2.0, 3.0, 4.0, &base))
        );

        let rounded = base.round().with_alpha(0.6);
        let mut c = Canvas::new(100.0, 100.0, 1.0);
        c.polyline_styled(&[(10.0, 10.0), (50.0, 80.0), (90.0, 20.0)], rounded);
        c.line_styled(
            5.0,
            5.0,
            95.0,
            5.0,
            Stroke::solid(Color::RED, 3.0).with_cap(LineCap::Square),
        );
        c.polygon_styled(
            &[(20.0, 20.0), (40.0, 20.0), (30.0, 40.0)],
            Stroke::dashed(Color::BLACK, 1.5, vec![4.0, 2.0]).with_join(LineJoin::Bevel),
        );
        c.polyline_alpha(&[(10.0, 90.0), (90.0, 90.0)], &base, 0.35);

        let svg = c.svg();
        assert!(svg.contains("stroke-linecap=\"round\" stroke-linejoin=\"round\""));
        assert!(svg.contains("stroke-opacity=\"0.6000\""));
        assert!(svg.contains("stroke-linecap=\"square\""));
        assert!(svg.contains("stroke-linejoin=\"bevel\""));
        assert!(svg.contains("stroke-dasharray=\"4.0000 2.0000\""));
        assert!(svg.contains("stroke-opacity=\"0.3500\""));
        assert!(c.to_png(72.0).is_ok());
        assert!(c.to_pdf().is_ok());
    }

    #[test]
    fn rounded_rect_arrows_and_triangle_markers() {
        let mut c = Canvas::new(200.0, 120.0, 1.0);
        let border = Stroke::solid(Color(0.2, 0.2, 0.2), 1.5);
        c.rounded_rect(
            10.0,
            10.0,
            80.0,
            40.0,
            8.0,
            Some(Color(0.95, 0.95, 0.98)),
            0.85,
            Some(&border),
        );
        // Radius larger than half height is clamped cleanly
        c.rounded_rect(
            100.0,
            10.0,
            80.0,
            20.0,
            50.0,
            Some(Color::WHITE),
            1.0,
            Some(&border),
        );

        // Single-ended and double-ended arrows
        c.arrow(
            20.0,
            75.0,
            100.0,
            75.0,
            Stroke::solid(Color::RED, 2.5),
            12.0,
            8.0,
            false,
        );
        c.arrow(
            20.0,
            98.0,
            120.0,
            98.0,
            Stroke::solid(Color::BLACK, 2.0).round(),
            10.0,
            7.0,
            true,
        );

        // Directional triangle markers: up (90), down (-90), right (0), left (180)
        c.triangle_marker(150.0, 75.0, 90.0, 12.0, Some(Color::RED), Some(&border));
        c.triangle_marker(170.0, 75.0, -90.0, 12.0, Some(Color::BLACK), None);
        c.triangle_marker(150.0, 98.0, 0.0, 10.0, None, Some(&border));
        c.triangle_marker(170.0, 98.0, 180.0, 10.0, Some(Color(0.1, 0.5, 0.2)), None);

        let svg = c.svg();
        assert!(svg.contains("rx=\"8.0000\" ry=\"8.0000\""));
        assert!(svg.contains("rx=\"10.0000\" ry=\"10.0000\""));
        // Single-ended arrow shaft from x=20 to x=100 with head_len=12 stops before x=100
        assert!(svg.contains("x1=\"20.0000\" y1=\"75.0000\" x2=\"88.5000\" y2=\"75.0000\""));
        // Upward triangle marker at (150, 75) size 12 has apex at (150, 69)
        assert!(svg.contains("150.0000,69.0000"));
        // Downward triangle marker at (170, 75) size 12 has apex at (170, 81)
        assert!(svg.contains("170.0000,81.0000"));

        assert!(c.to_png(120.0).unwrap().starts_with(b"\x89PNG"));
        assert!(c.to_pdf().unwrap().starts_with(b"%PDF-"));
    }
}
