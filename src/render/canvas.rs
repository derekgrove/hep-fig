//! A drawing surface kept as SVG and saved as PDF (`svg2pdf`), PNG (`resvg`) or SVG.
//!
//! Coordinates are pixels of the figure with y pointing down, like ROOT's canvas pixels; the page size is set
//! separately in points, so a 1196x672-pixel ROOT canvas becomes the same 566.9x318.5-point page ROOT writes.
//!
//! The save path follows cardfit's plot engine (cardfit/src/plots/canvas.rs, `Canvas::save`), copied here because
//! those modules are private to cardfit.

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

    /// From `#rrggbb`.
    pub fn hex(s: &str) -> Option<Color> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 {
            return None;
        }
        let c = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok().map(|v| v as f64 / 255.0);
        Some(Color(c(0)?, c(2)?, c(4)?))
    }

    fn svg(self) -> String {
        let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", c(self.0), c(self.1), c(self.2))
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
        Stroke { color, width, dash: None }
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

/// The figure being drawn.
pub struct Canvas {
    width: f64,
    height: f64,
    pt_per_px: f64,
    /// Page size in points (at least the drawing's); the drawing sits in its lower-left corner.
    page: (f64, f64),
    body: String,
    clips: String,
    next_id: usize,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn points(pts: &[(f64, f64)]) -> String {
    let mut s = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let _ = write!(s, "{}{:.4},{:.4}", if i == 0 { "" } else { " " }, x, y);
    }
    s
}

impl Canvas {
    /// A white figure `width` x `height` pixels, each pixel `pt_per_px` points on the page.
    pub fn new(width: f64, height: f64, pt_per_px: f64) -> Canvas {
        let page = (width * pt_per_px, height * pt_per_px);
        Canvas { width, height, pt_per_px, page, body: String::new(), clips: String::new(), next_id: 0 }
    }

    /// Put the drawing on a larger page (`w` x `h` points), in its lower-left corner, the rest white.
    /// ROOT's PDFs do this: a 566.9x318.5-point canvas on a 567x319-point page.
    pub fn set_page(&mut self, w: f64, h: f64) {
        self.page = (w.max(self.width * self.pt_per_px), h.max(self.height * self.pt_per_px));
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

    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, stroke: &Stroke) {
        let _ = writeln!(
            self.body,
            "<line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\" {}/>",
            stroke.svg()
        );
    }

    pub fn polyline(&mut self, pts: &[(f64, f64)], stroke: &Stroke) {
        if pts.len() < 2 {
            return;
        }
        let _ = writeln!(self.body, "<polyline points=\"{}\" {}/>", points(pts), stroke.svg());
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

    /// A rectangle (x, y is the top-left corner), filled and/or outlined.
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Option<Color>, stroke: Option<&Stroke>) {
        let fill = fill.map_or("none".to_string(), |c| c.svg());
        let stroke = stroke.map_or("stroke=\"none\"".to_string(), |s| {
            s.svg().replacen("fill=\"none\" ", "", 1)
        });
        let _ = writeln!(
            self.body,
            "<rect x=\"{x:.4}\" y=\"{y:.4}\" width=\"{w:.4}\" height=\"{h:.4}\" fill=\"{fill}\" {stroke}/>"
        );
    }

    pub fn circle(&mut self, cx: f64, cy: f64, r: f64, color: Color) {
        let _ = writeln!(
            self.body,
            "<circle cx=\"{cx:.4}\" cy=\"{cy:.4}\" r=\"{r:.4}\" fill=\"{}\" stroke=\"none\"/>",
            color.svg()
        );
    }

    /// Text with its baseline starting at (x, y), turned `angle` degrees counter-clockwise about that point.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, x: f64, y: f64, text: &str, face: Face, size: f64, color: Color, angle: f64) {
        if text.trim().is_empty() {
            return;
        }
        let rotate = if angle != 0.0 {
            format!(" transform=\"rotate({:.4} {x:.4} {y:.4})\"", -angle)
        } else {
            String::new()
        };
        let mut body = escape(text);
        if face.is_sans() {
            // Helvetica-shaped angle brackets (see fonts::ANGLES)
            body = body
                .replace("&lt;", "<tspan font-family=\"Liberation Sans\">&lt;</tspan>")
                .replace("&gt;", "<tspan font-family=\"Liberation Sans\">&gt;</tspan>");
        }
        let _ = writeln!(
            self.body,
            "<text x=\"{x:.4}\" y=\"{y:.4}\" {} font-size=\"{size:.4}\" font-kerning=\"none\" fill=\"{}\"{rotate}>{body}</text>",
            face.svg_attributes(),
            color.svg(),
        );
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

    pub fn end_clip(&mut self) {
        self.body.push_str("</g>\n");
    }

    /// The figure as an SVG document (text as text), sized to the page in pixels.
    pub fn svg(&self) -> String {
        let (pw, ph) = self.page_px();
        let dy = ph - self.height;
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{pw:.4}\" height=\"{ph:.4}\" viewBox=\"0 {:.4} {pw:.4} {ph:.4}\" xml:space=\"preserve\">\n<defs>{}</defs>\n<rect x=\"0\" y=\"{:.4}\" width=\"{pw:.4}\" height=\"{ph:.4}\" fill=\"white\"/>\n{}</svg>\n",
            -dy,
            self.clips,
            -dy,
            self.body,
        )
    }

    /// Save as PDF, PNG (`dpi` pixels per inch of the page) or SVG, by the file extension.
    pub fn save(&self, path: &Path, dpi: f64) -> Result<(), String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let options = usvg::Options {
            fontdb: fonts::database(),
            font_family: "TeX Gyre Heros".into(),
            ..usvg::Options::default()
        };
        let tree = usvg::Tree::from_str(&self.svg(), &options).map_err(|e| e.to_string())?;
        let bytes = match ext.as_str() {
            "pdf" => svg2pdf::to_pdf(
                &tree,
                svg2pdf::ConversionOptions::default(),
                svg2pdf::PageOptions { dpi: (72.0 / self.pt_per_px) as f32 },
            )
            .map_err(|e| format!("{e:?}"))?,
            "png" => {
                let scale = (self.pt_per_px * dpi / 72.0) as f32;
                let size = tree.size().to_int_size().scale_by(scale).ok_or("the figure has no area")?;
                let mut pixmap =
                    tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("the figure has no area")?;
                resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
                pixmap.encode_png().map_err(|e| e.to_string())?
            }
            "svg" => {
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
                    .filter(|a| !a.starts_with("width=") && !a.starts_with("height=") && !a.starts_with("viewBox="))
                    .map(|a| format!(" {a}"))
                    .collect();
                format!("{header}{keep}{}", &s[end..]).into_bytes()
            }
            other => {
                return Err(format!(
                    "{}: unknown figure format '{other}'; use .pdf, .png or .svg",
                    path.display()
                ))
            }
        };
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// The opening of an SVG element `w` x `h` user units shown at `page` points.
fn svg_header(w: f64, h: f64, page: (f64, f64)) -> String {
    format!("<svg width=\"{:.3}pt\" height=\"{:.3}pt\" viewBox=\"0 0 {w} {h}\"", page.0, page.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_shows_the_whole_page() {
        // the drawing is 100 x 50 px at 0.5 pt/px on a 51 x 26 pt page: every viewer must see all of it
        let mut c = Canvas::new(100.0, 50.0, 0.5);
        c.set_page(51.0, 26.0);
        c.line(0.0, 0.0, 100.0, 50.0, &Stroke::solid(Color::BLACK, 1.0));
        let path = std::env::temp_dir().join(format!("hepfig_test_{}.svg", std::process::id()));
        c.save(&path, 72.0).unwrap();
        let s = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(s.starts_with("<svg width=\"51.000pt\" height=\"26.000pt\" viewBox=\"0 0 102 52\""), "{}", &s[..200]);
        assert!(s.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    }
}
