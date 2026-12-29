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

    /// From components in 0..=255.
    pub(super) fn bytes(rgb: [u8; 3]) -> Color {
        let [r, g, b] = rgb.map(|v| v as f64 / 255.0);
        Color(r, g, b)
    }

    fn svg(self) -> String {
        let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", c(self.0), c(self.1), c(self.2))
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

    fn svg(&self) -> String {
        let mut s = format!(
            "fill=\"none\" stroke=\"{}\" stroke-width=\"{:.4}\" stroke-linecap=\"butt\" stroke-linejoin=\"miter\"",
            self.color.svg(),
            self.width
        );
        if let Some(d) = &self.dash {
            let d: Vec<String> = d.iter().map(|v| format!("{v:.4}")).collect();
            let _ = write!(s, " stroke-dasharray=\"{}\"", d.join(" "));
        }
        s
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
        StrokeStyle {
            stroke: stroke.clone(),
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            alpha: 1.0,
        }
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
    pub fn round(mut self) -> Self {
        self.cap = LineCap::Round;
        self.join = LineJoin::Round;
        self
    }

    fn svg(&self) -> String {
        let mut s = format!(
            "fill=\"none\" stroke=\"{}\" stroke-width=\"{:.4}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\"",
            self.stroke.color.svg(),
            self.stroke.width,
            self.cap.svg(),
            self.join.svg(),
        );
        if let Some(d) = &self.stroke.dash {
            let d: Vec<String> = d.iter().map(|v| format!("{v:.4}")).collect();
            let _ = write!(s, " stroke-dasharray=\"{}\"", d.join(" "));
        }
        if self.alpha < 1.0 {
            let _ = write!(s, " stroke-opacity=\"{:.4}\"", self.alpha.clamp(0.0, 1.0));
        }
        s
    }
}

/// The largest image made, in pixels: 4 GiB of memory.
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

/// Whether an XML document may hold `c` at all.
fn is_xml(c: char) -> bool {
    !matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
}

/// Whether `c` can make a stretch of text run from right to left: the letters of such scripts and the controls.
fn is_right_to_left(c: char) -> bool {
    matches!(c,
        '\u{590}'..='\u{8ff}'
        | '\u{200f}' | '\u{202b}' | '\u{202e}' | '\u{2067}'
        | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'
        | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
}

/// Whether `c` can be one of several glyphs in a cluster: a combining accent or an invisible character (what the
/// standard library does not print as it is), a letter of a script with vowel signs, half a flag, a skin colour, or a
/// negated sign, which is drawn as the sign and a stroke when a font lacks it.
fn is_joining(c: char) -> bool {
    (c.escape_debug().len() > 2 && !c.is_whitespace())
        || matches!(c,
            '\u{900}'..='\u{1cff}' | '\u{a800}'..='\u{abff}' | '\u{d7b0}'..='\u{d7ff}' | '\u{11000}'..='\u{16fff}'
            | '\u{1f1e6}'..='\u{1f1ff}' | '\u{1f3fb}'..='\u{1f3ff}'
            | '↚' | '↛' | '↮' | '⇎' | '≉' | '≮'..='≱')
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn points(pts: &[(f64, f64)]) -> String {
    let mut s = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let _ = write!(s, "{}{:.4},{:.4}", if i == 0 { "" } else { " " }, x, y);
    }
    s
}

/// Build an SVG closed-ring subpath (`M ... L ... Z`) from a polygon ring with at least 3 vertices.
fn append_ring_path(out: &mut String, pts: &[(f64, f64)]) {
    if pts.len() < 3 {
        return;
    }
    if !out.is_empty() {
        out.push(' ');
    }
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i == 0 {
            let _ = write!(out, "M{x:.4} {y:.4}");
        } else {
            let _ = write!(out, " L{x:.4} {y:.4}");
        }
    }
    out.push('Z');
}

/// Build an SVG path `d` combining one or more closed polygon rings.
fn polygons_path(rings: &[Vec<(f64, f64)>]) -> String {
    let mut d = String::new();
    for ring in rings {
        append_ring_path(&mut d, ring);
    }
    d
}

/// Parsed hatch pattern counts (repeated characters scale spacing cleanly by count).
#[derive(Default)]
struct HatchCounts {
    slash: usize,
    bslash: usize,
    vert: usize,
    horiz: usize,
    dot: usize,
    circle: usize,
    large_circle: bool,
}

impl HatchCounts {
    fn parse(pattern: &str) -> HatchCounts {
        let mut h = HatchCounts::default();
        for ch in pattern.chars() {
            match ch {
                '/' => h.slash += 1,
                '\\' => h.bslash += 1,
                'x' | 'X' => {
                    h.slash += 1;
                    h.bslash += 1;
                }
                '|' => h.vert += 1,
                '-' => h.horiz += 1,
                '+' => {
                    h.vert += 1;
                    h.horiz += 1;
                }
                '.' => h.dot += 1,
                'o' => h.circle += 1,
                'O' => {
                    h.circle += 1;
                    h.large_circle = true;
                }
                _ => {}
            }
        }
        h
    }

    fn is_empty(&self) -> bool {
        self.slash == 0
            && self.bslash == 0
            && self.vert == 0
            && self.horiz == 0
            && self.dot == 0
            && self.circle == 0
    }
}

/// `from`, `from + step`, ... for as long as adding a step still makes a larger number.
pub(super) fn steps(from: f64, step: f64) -> impl Iterator<Item = f64> {
    std::iter::successors(Some(from), move |v| Some(v + step).filter(|next| next > v))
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

    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, stroke: &Stroke) {
        let _ = writeln!(
            self.body,
            "<line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\" {}/>",
            stroke.svg()
        );
    }

    /// A line drawn with stroke opacity `alpha` (`0..1`).
    pub fn line_alpha(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, stroke: &Stroke, alpha: f64) {
        if alpha >= 1.0 {
            self.line(x1, y1, x2, y2, stroke);
            return;
        }
        if alpha <= 0.0 {
            return;
        }
        let _ = writeln!(
            self.body,
            "<line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\" {} stroke-opacity=\"{alpha:.4}\"/>",
            stroke.svg()
        );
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
        let _ = writeln!(
            self.body,
            "<line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\" {}/>",
            style.svg()
        );
    }

    pub fn polyline(&mut self, pts: &[(f64, f64)], stroke: &Stroke) {
        if pts.len() < 2 {
            return;
        }
        let _ = writeln!(
            self.body,
            "<polyline points=\"{}\" {}/>",
            points(pts),
            stroke.svg()
        );
    }

    /// A polyline drawn with stroke opacity `alpha` (`0..1`).
    pub fn polyline_alpha(&mut self, pts: &[(f64, f64)], stroke: &Stroke, alpha: f64) {
        if pts.len() < 2 || alpha <= 0.0 {
            return;
        }
        if alpha >= 1.0 {
            self.polyline(pts, stroke);
            return;
        }
        let _ = writeln!(
            self.body,
            "<polyline points=\"{}\" {} stroke-opacity=\"{alpha:.4}\"/>",
            points(pts),
            stroke.svg()
        );
    }

    /// A polyline drawn with extended [`StrokeStyle`] (configurable cap, join, and opacity).
    pub fn polyline_styled(&mut self, pts: &[(f64, f64)], style: impl Into<StrokeStyle>) {
        let style = style.into();
        if pts.len() < 2 || style.alpha <= 0.0 {
            return;
        }
        let _ = writeln!(
            self.body,
            "<polyline points=\"{}\" {}/>",
            points(pts),
            style.svg()
        );
    }

    /// A filled polygon (even-odd rule, no outline).
    pub fn fill(&mut self, pts: &[(f64, f64)], color: Color) {
        if pts.len() < 3 {
            return;
        }
        let _ = writeln!(
            self.body,
            "<polygon points=\"{}\" fill=\"{}\" fill-rule=\"evenodd\" stroke=\"none\"/>",
            points(pts),
            color.svg()
        );
    }

    /// A filled polygon drawn with opacity `alpha` (ROOT's transparent colours, `TColor::GetColorTransparent`).
    pub fn fill_alpha(&mut self, pts: &[(f64, f64)], color: Color, alpha: f64) {
        if pts.len() < 3 {
            return;
        }
        let _ = writeln!(
            self.body,
            "<polygon points=\"{}\" fill=\"{}\" fill-opacity=\"{alpha:.4}\" fill-rule=\"evenodd\" stroke=\"none\"/>",
            points(pts),
            color.svg()
        );
    }

    /// A closed outline (ROOT's `PaintPolyLine` of a closed shape, e.g. a marker).
    pub fn polygon(&mut self, pts: &[(f64, f64)], stroke: &Stroke) {
        if pts.len() < 2 {
            return;
        }
        let _ = writeln!(
            self.body,
            "<polygon points=\"{}\" {}/>",
            points(pts),
            stroke.svg()
        );
    }

    /// A closed outline drawn with extended [`StrokeStyle`] (configurable cap, join, and opacity).
    pub fn polygon_styled(&mut self, pts: &[(f64, f64)], style: impl Into<StrokeStyle>) {
        let style = style.into();
        if pts.len() < 2 || style.alpha <= 0.0 {
            return;
        }
        let _ = writeln!(
            self.body,
            "<polygon points=\"{}\" {}/>",
            points(pts),
            style.svg()
        );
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
        let fill = fill.map_or("none".to_string(), |c| c.svg());
        let stroke = stroke.map_or("stroke=\"none\"".to_string(), |s| {
            s.svg().replacen("fill=\"none\" ", "", 1)
        });
        let _ = writeln!(
            self.body,
            "<rect x=\"{x:.4}\" y=\"{y:.4}\" width=\"{w:.4}\" height=\"{h:.4}\" fill=\"{fill}\" {stroke}/>"
        );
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
        let fill_attr = match fill {
            None => "fill=\"none\"".to_string(),
            Some((c, a)) if a >= 1.0 => format!("fill=\"{}\"", c.svg()),
            Some((_, a)) if a <= 0.0 => "fill=\"none\"".to_string(),
            Some((c, a)) => format!("fill=\"{}\" fill-opacity=\"{a:.4}\"", c.svg()),
        };
        let stroke = stroke.map_or("stroke=\"none\"".to_string(), |s| {
            s.svg().replacen("fill=\"none\" ", "", 1)
        });
        let _ = writeln!(
            self.body,
            "<rect x=\"{x:.4}\" y=\"{y:.4}\" width=\"{w:.4}\" height=\"{h:.4}\" {fill_attr} {stroke}/>"
        );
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
        let fill_attr = match fill {
            None => "fill=\"none\"".to_string(),
            Some(_) if fill_alpha <= 0.0 => "fill=\"none\"".to_string(),
            Some(c) if fill_alpha >= 1.0 => format!("fill=\"{}\"", c.svg()),
            Some(c) => format!("fill=\"{}\" fill-opacity=\"{fill_alpha:.4}\"", c.svg()),
        };
        let stroke_attr = stroke.map_or("stroke=\"none\"".to_string(), |s| {
            s.svg().replacen("fill=\"none\" ", "", 1)
        });
        let _ = writeln!(
            self.body,
            "<rect x=\"{x:.4}\" y=\"{y:.4}\" width=\"{w:.4}\" height=\"{h:.4}\" rx=\"{r:.4}\" ry=\"{r:.4}\" {fill_attr} {stroke_attr}/>"
        );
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
        let (nx, ny) = (-uy, ux);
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
        let total_trim = if both_ends { 2.0 * trim } else { trim };
        if len > total_trim + 1e-6 {
            let (sx1, sy1) = if both_ends && hl > 0.0 {
                (x1 + ux * trim, y1 + uy * trim)
            } else {
                (x1, y1)
            };
            let (sx2, sy2) = if hl > 0.0 {
                (x2 - ux * trim, y2 - uy * trim)
            } else {
                (x2, y2)
            };
            self.line_styled(sx1, sy1, sx2, sy2, style.clone());
        }

        if hl > 0.0 && hw > 0.0 {
            let col = style.stroke.color;
            let alpha = style.alpha;
            let end_head = [
                (x2, y2),
                (x2 - ux * hl + nx * hw, y2 - uy * hl + ny * hw),
                (x2 - ux * hl - nx * hw, y2 - uy * hl - ny * hw),
            ];
            if alpha >= 1.0 {
                self.fill(&end_head, col);
            } else {
                self.fill_alpha(&end_head, col, alpha);
            }
            if both_ends {
                let start_head = [
                    (x1, y1),
                    (x1 + ux * hl + nx * hw, y1 + uy * hl + ny * hw),
                    (x1 + ux * hl - nx * hw, y1 + uy * hl - ny * hw),
                ];
                if alpha >= 1.0 {
                    self.fill(&start_head, col);
                } else {
                    self.fill_alpha(&start_head, col, alpha);
                }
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
        let pts = [
            (cx + half_len * fx, cy + half_len * fy),
            (
                cx - half_len * fx + half_w * px,
                cy - half_len * fy + half_w * py,
            ),
            (
                cx - half_len * fx - half_w * px,
                cy - half_len * fy - half_w * py,
            ),
        ];
        let fill_attr = fill.map_or("none".to_string(), |c| c.svg());
        let stroke_attr = stroke.map_or("stroke=\"none\"".to_string(), |s| {
            s.svg().replacen("fill=\"none\" ", "", 1)
        });
        let _ = writeln!(
            self.body,
            "<polygon points=\"{}\" fill=\"{fill_attr}\" {stroke_attr}/>",
            points(&pts)
        );
    }

    /// An SVG path (`d` in canvas pixels), filled and/or stroked: ROOT's markers and curves.
    pub fn path(&mut self, d: &str, fill: Option<Color>, stroke: Option<&Stroke>) {
        let fill = fill.map_or("none".to_string(), |c| c.svg());
        let stroke = stroke.map_or("stroke=\"none\"".to_string(), |s| {
            s.svg().replacen("fill=\"none\" ", "", 1)
        });
        let _ = writeln!(self.body, "<path d=\"{d}\" fill=\"{fill}\" {stroke}/>");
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
        let fill_attr = match fill {
            None => "fill=\"none\"".to_string(),
            Some((c, a)) if a >= 1.0 => format!("fill=\"{}\"", c.svg()),
            Some((_, a)) if a <= 0.0 => "fill=\"none\"".to_string(),
            Some((c, a)) => format!("fill=\"{}\" fill-opacity=\"{a:.4}\"", c.svg()),
        };
        let rule = if even_odd {
            " fill-rule=\"evenodd\""
        } else {
            ""
        };
        let stroke = stroke.map_or("stroke=\"none\"".to_string(), |s| {
            s.svg().replacen("fill=\"none\" ", "", 1)
        });
        let _ = writeln!(self.body, "<path d=\"{d}\" {fill_attr}{rule} {stroke}/>");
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
        let png_bytes = pixmap
            .encode_png()
            .map_err(|e| format!("raster PNG encode failed: {e}"))?;
        let b64 = base64_encode(&png_bytes);
        let _ = writeln!(
            self.body,
            "<image x=\"{x:.4}\" y=\"{y:.4}\" width=\"{w:.4}\" height=\"{h:.4}\" preserveAspectRatio=\"none\" image-rendering=\"pixelated\" href=\"data:image/png;base64,{b64}\"/>"
        );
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

    pub fn circle(&mut self, cx: f64, cy: f64, r: f64, color: Color) {
        let _ = writeln!(
            self.body,
            "<circle cx=\"{cx:.4}\" cy=\"{cy:.4}\" r=\"{r:.4}\" fill=\"{}\" stroke=\"none\"/>",
            color.svg()
        );
    }

    /// Text with its baseline starting at (x, y), turned `angle` degrees counter-clockwise about that point.
    /// Characters an XML document cannot hold are left out.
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
        let rotate = if angle != 0.0 {
            format!(" transform=\"rotate({:.4} {x:.4} {y:.4})\"", -angle)
        } else {
            String::new()
        };
        let needs_liberation = |c: char| -> bool {
            (face.is_sans() && matches!(c, '<' | '>'))
                || (!fonts::has_glyph(c, face) && fonts::has_liberation_glyph(c))
        };
        // usvg loses letters, or panics, when a span after the first has a cluster of several glyphs. A text that
        // may have one there is a single span, for which usvg picks the fonts itself.
        let in_spans = text
            .find(needs_liberation)
            .is_some_and(|start| !text[start..].contains(is_joining));
        let body = if in_spans {
            let reset_style = matches!(
                face,
                Face::SansBold | Face::SansItalic | Face::SansBoldItalic
            );
            let tspan_open = if reset_style {
                "<tspan font-family=\"Liberation Sans\" font-weight=\"normal\" font-style=\"normal\">"
            } else {
                "<tspan font-family=\"Liberation Sans\">"
            };
            let mut out = String::with_capacity(text.len() + 32);
            let mut buf = String::new();
            let mut in_lib = false;
            for ch in text.chars() {
                let lib = needs_liberation(ch);
                if lib != in_lib && !buf.is_empty() {
                    if in_lib {
                        out.push_str(tspan_open);
                        out.push_str(&escape(&buf));
                        out.push_str("</tspan>");
                    } else {
                        out.push_str(&escape(&buf));
                    }
                    buf.clear();
                }
                in_lib = lib;
                buf.push(ch);
            }
            if !buf.is_empty() {
                if in_lib {
                    out.push_str(tspan_open);
                    out.push_str(&escape(&buf));
                    out.push_str("</tspan>");
                } else {
                    out.push_str(&escape(&buf));
                }
            }
            out
        } else {
            escape(&text)
        };
        // rustybuzz leaves a right-to-left run in the wrong order when it must not kern, and usvg then panics
        let kerning = if text.contains(is_right_to_left) {
            ""
        } else {
            " style=\"font-kerning:none\""
        };
        let _ = writeln!(
            self.body,
            "<text x=\"{x:.4}\" y=\"{y:.4}\" {} font-size=\"{size:.4}\"{kerning} fill=\"{}\"{rotate}>{body}</text>",
            face.svg_attributes(),
            color.svg(),
        );
    }

    /// Begin an SVG group rotated `angle` degrees counter-clockwise about `(cx, cy)`.
    pub fn begin_rotate(&mut self, angle: f64, cx: f64, cy: f64) {
        let _ = writeln!(
            self.body,
            "<g transform=\"rotate({:.4} {cx:.4} {cy:.4})\">",
            -angle
        );
    }

    /// Close the innermost SVG `<g>` group.
    pub fn end_group(&mut self) {
        self.body.push_str("</g>\n");
    }

    /// Clip what follows to a rectangle until `end_clip`.
    pub fn begin_clip(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let id = format!("c{}", self.next_id);
        self.next_id += 1;
        let _ = writeln!(
            self.clips,
            "<clipPath id=\"{id}\"><rect x=\"{x:.4}\" y=\"{y:.4}\" width=\"{w:.4}\" height=\"{h:.4}\"/></clipPath>"
        );
        let _ = writeln!(self.body, "<g clip-path=\"url(#{id})\">");
    }

    /// Clip what follows to an arbitrary SVG path `d` until `end_clip`.
    ///
    /// Sets both `fill-rule` and `clip-rule` (`evenodd` or `nonzero`) so `resvg`, `svg2pdf`, and
    /// all standalone SVG viewers respect multi-ring holes identically.
    pub fn begin_clip_path(&mut self, d: &str, even_odd: bool) {
        let id = format!("c{}", self.next_id);
        self.next_id += 1;
        let rule = if even_odd { "evenodd" } else { "nonzero" };
        if d.trim().is_empty() {
            let _ = writeln!(
                self.clips,
                "<clipPath id=\"{id}\"><rect x=\"0\" y=\"0\" width=\"0\" height=\"0\"/></clipPath>"
            );
        } else {
            let _ = writeln!(
                self.clips,
                "<clipPath id=\"{id}\"><path d=\"{d}\" fill-rule=\"{rule}\" clip-rule=\"{rule}\"/></clipPath>"
            );
        }
        let _ = writeln!(self.body, "<g clip-path=\"url(#{id})\">");
    }

    /// Clip what follows to a single polygon ring until `end_clip`.
    pub fn begin_clip_polygon(&mut self, pts: &[(f64, f64)]) {
        let mut d = String::new();
        append_ring_path(&mut d, pts);
        self.begin_clip_path(&d, false);
    }

    /// Clip what follows to one or more polygon rings (e.g., an annulus or exclusion band with
    /// holes when `even_odd == true`) until `end_clip`.
    pub fn begin_clip_polygons(&mut self, rings: &[Vec<(f64, f64)>], even_odd: bool) {
        let d = polygons_path(rings);
        self.begin_clip_path(&d, even_odd);
    }

    pub fn end_clip(&mut self) {
        self.body.push_str("</g>\n");
    }

    /// Emit pure-vector hatch strokes and/or stipple dots covering bounding box
    /// `[xmin, xmax] × [ymin, ymax]` (intended to run inside an active clip group).
    #[allow(clippy::too_many_arguments)]
    fn draw_hatch_in_bbox(
        &mut self,
        xmin: f64,
        ymin: f64,
        xmax: f64,
        ymax: f64,
        counts: &HatchCounts,
        color: Color,
        line_width: f64,
        spacing: f64,
        alpha: f64,
    ) {
        let pad = line_width + 1.0;
        // what lies a hundred canvases away is not worth hatching
        let far = 100.0 * (self.width + self.height);
        let (x0, y0) = ((xmin - pad).max(-far), (ymin - pad).max(-far));
        let (x1, y1) = ((xmax + pad).min(far), (ymax + pad).min(far));
        let diag = (x1 - x0).hypot(y1 - y0);
        let min_step = (diag / 2000.0).max(0.5);
        let col_svg = color.svg();
        let stroke_op = if alpha < 1.0 {
            format!(" stroke-opacity=\"{:.4}\"", alpha.clamp(0.0, 1.0))
        } else {
            String::new()
        };

        // each family of lines at the spacing its count asks for, none finer than `min_step`
        let step = |count: usize| (spacing / count as f64).max(min_step);
        // the multiples of a step from the one at or below `from` up to `to`
        let multiples = |from: f64, to: f64, step: f64| {
            steps((from / step).floor() * step, step).take_while(move |&v| v <= to + 1e-9)
        };
        let mut lines_d = String::new();
        if counts.slash > 0 {
            // up to the right: x + y = c
            for c in multiples(x0 + y0, x1 + y1, step(counts.slash) * SQRT_2) {
                let (xa, xb) = (x0.max(c - y1), x1.min(c - y0));
                if xb > xa + 1e-6 {
                    let _ = write!(lines_d, "M{xa:.4} {:.4}L{xb:.4} {:.4}", c - xa, c - xb);
                }
            }
        }
        if counts.bslash > 0 {
            // down to the right: y - x = c
            for c in multiples(y0 - x1, y1 - x0, step(counts.bslash) * SQRT_2) {
                let (xa, xb) = (x0.max(y0 - c), x1.min(y1 - c));
                if xb > xa + 1e-6 {
                    let _ = write!(lines_d, "M{xa:.4} {:.4}L{xb:.4} {:.4}", xa + c, xb + c);
                }
            }
        }
        if counts.vert > 0 {
            for x in multiples(x0, x1, step(counts.vert)).filter(|&x| x >= x0 - 1e-6) {
                let _ = write!(lines_d, "M{x:.4} {y0:.4}L{x:.4} {y1:.4}");
            }
        }
        if counts.horiz > 0 {
            for y in multiples(y0, y1, step(counts.horiz)).filter(|&y| y >= y0 - 1e-6) {
                let _ = write!(lines_d, "M{x0:.4} {y:.4}L{x1:.4} {y:.4}");
            }
        }

        if !lines_d.is_empty() {
            let _ = writeln!(
                self.body,
                "<path d=\"{lines_d}\" fill=\"none\" stroke=\"{col_svg}\" stroke-width=\"{line_width:.4}\" stroke-linecap=\"butt\"{stroke_op}/>"
            );
        }

        // at most about a million dots
        let lattice = ((x1 - x0) * (y1 - y0) / 1e6).sqrt();
        if counts.dot > 0 {
            let step = step(counts.dot).max(lattice);
            let r = (line_width * 0.9).max(0.9).min(0.32 * step);
            let fill_op = if alpha < 1.0 {
                format!(" fill-opacity=\"{:.4}\"", alpha.clamp(0.0, 1.0))
            } else {
                String::new()
            };
            let _ = writeln!(self.body, "<g fill=\"{col_svg}\"{fill_op} stroke=\"none\">");
            self.stipple((x0, y0, x1, y1), step, r);
        }
        if counts.circle > 0 {
            let step = step(counts.circle).max(lattice);
            let scale = if counts.large_circle { 0.28 } else { 0.20 };
            let r = (step * scale).max(line_width * 1.1).min(0.40 * step);
            let _ = writeln!(
                self.body,
                "<g fill=\"none\" stroke=\"{col_svg}\" stroke-width=\"{line_width:.4}\"{stroke_op}>"
            );
            self.stipple((x0, y0, x1, y1), step, r);
        }
    }

    /// Circles of radius `r` that reach into the box (x0, y0, x1, y1), on a lattice of spacing `step` with every
    /// other row moved half a step; closes the group they are in.
    fn stipple(&mut self, (x0, y0, x1, y1): (f64, f64, f64, f64), step: f64, r: f64) {
        // the lattice lines around lo..hi
        let around = |lo: f64, hi: f64| {
            let (first, last) = ((lo / step).floor() as i64, (hi / step).ceil() as i64);
            first.saturating_sub(1)..=last.saturating_add(1)
        };
        for j in around(y0, y1) {
            let y = j as f64 * step;
            if y < y0 - r || y > y1 + r {
                continue;
            }
            let shift = if j.rem_euclid(2) == 1 {
                0.5 * step
            } else {
                0.0
            };
            for i in around(x0, x1) {
                let x = i as f64 * step + shift;
                if x >= x0 - r && x <= x1 + r {
                    let _ = writeln!(
                        self.body,
                        "<circle cx=\"{x:.4}\" cy=\"{y:.4}\" r=\"{r:.4}\"/>"
                    );
                }
            }
        }
        self.body.push_str("</g>\n");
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
        let counts = HatchCounts::parse(pattern);
        if counts.is_empty() {
            return;
        }
        let (mut xmin, mut ymin) = (f64::INFINITY, f64::INFINITY);
        let (mut xmax, mut ymax) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut any_ring = false;
        for ring in rings {
            if ring.len() < 3 {
                continue;
            }
            any_ring = true;
            for &(x, y) in ring {
                if x.is_finite() && y.is_finite() {
                    xmin = xmin.min(x);
                    ymin = ymin.min(y);
                    xmax = xmax.max(x);
                    ymax = ymax.max(y);
                }
            }
        }
        if !(any_ring && xmin < xmax && ymin < ymax) {
            return;
        }
        self.begin_clip_polygons(rings, even_odd);
        self.draw_hatch_in_bbox(
            xmin, ymin, xmax, ymax, &counts, color, line_width, spacing, alpha,
        );
        self.end_clip();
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
        if pts.len() < 3 {
            return;
        }
        self.hatch_polygons(
            &[pts.to_vec()],
            false,
            pattern,
            color,
            line_width,
            spacing,
            alpha,
        );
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
        let counts = HatchCounts::parse(pattern);
        if counts.is_empty() {
            return;
        }
        self.begin_clip(x, y, w, h);
        self.draw_hatch_in_bbox(
            x,
            y,
            x + w,
            y + h,
            &counts,
            color,
            line_width,
            spacing,
            alpha,
        );
        self.end_clip();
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

    /// The page as an image, `scale` image pixels per canvas pixel.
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
        let tree = self.tree()?;
        svg2pdf::to_pdf(
            &tree,
            svg2pdf::ConversionOptions::default(),
            svg2pdf::PageOptions {
                dpi: (72.0 / self.pt_per_px) as f32,
            },
        )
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
        // The page size in points (so viewers show it at the PDF's size), with a viewBox
        // mapping the pixel coordinates onto that page.
        let s = tree.to_string(&options);
        let size = tree.size();
        let header = svg_header(size.width() as f64, size.height() as f64, self.page);
        let end = s.find('>').ok_or("usvg wrote no SVG element")?;
        let keep: String = s[..end]
            .split(' ')
            .skip(1)
            .filter(|a| {
                !a.starts_with("width=") && !a.starts_with("height=") && !a.starts_with("viewBox=")
            })
            .map(|a| format!(" {a}"))
            .collect();
        Ok(format!("{header}{keep}{}", &s[end..]))
    }

    /// Save as PDF, PNG (`dpi` pixels per inch of the page) or SVG, by the file extension.
    pub fn save(&self, path: &Path, dpi: f64) -> Result<(), String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let bytes = match ext.as_str() {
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
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if pages.len() == 1 {
        pages[0].save(path, dpi)?;
        return Ok(vec![path.to_path_buf()]);
    }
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

/// The opening of an SVG element `w` x `h` user units shown at `page` points.
fn svg_header(w: f64, h: f64, page: (f64, f64)) -> String {
    format!(
        "<svg width=\"{:.3}pt\" height=\"{:.3}pt\" viewBox=\"0 0 {w} {h}\"",
        page.0, page.1
    )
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
        assert_eq!(StrokeStyle::from(&base).svg(), base.svg());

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
