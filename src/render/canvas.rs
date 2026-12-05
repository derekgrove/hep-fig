//! A drawing surface kept as SVG and saved as PDF (`svg2pdf`), PNG (`resvg`) or SVG.
//!
//! Coordinates are pixels of the figure with y pointing down, like ROOT's canvas pixels; the page size is set
//! separately in points, so a 1196x672-pixel ROOT canvas becomes the same 566.9x318.5-point page ROOT writes.
//!
//! The save path follows combine-fit's plot engine (combine-fit/src/plots/canvas.rs, `Canvas::save`), copied here because
//! those modules are private to combine-fit.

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
        let s = s.trim().trim_start_matches('#');
        match s.len() {
            6 => {
                let c = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok().map(|v| v as f64 / 255.0);
                Some(Color(c(0)?, c(2)?, c(4)?))
            }
            3 => {
                let c = |i: usize| u8::from_str_radix(&s[i..i + 1], 16).ok().map(|v| (v * 17) as f64 / 255.0);
                Some(Color(c(0)?, c(1)?, c(2)?))
            }
            _ => None,
        }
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
    /// The page's top-left corner in drawing pixels, when the page is a crop of the drawing.
    view: Option<(f64, f64)>,
    body: String,
    clips: String,
    next_id: usize,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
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

impl Canvas {
    /// A white figure `width` x `height` pixels, each pixel `pt_per_px` points on the page.
    pub fn new(width: f64, height: f64, pt_per_px: f64) -> Canvas {
        let page = (width * pt_per_px, height * pt_per_px);
        Canvas { width, height, pt_per_px, page, view: None, body: String::new(), clips: String::new(), next_id: 0 }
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
        let tree = self.tree()?;
        let scale = (per_pt * self.pt_per_px) as f32;
        let size = tree.size().to_int_size().scale_by(scale).ok_or("the figure has no area")?;
        let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("the figure has no area")?;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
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
        self.view = Some(((left - margin) / self.pt_per_px, (h_pt - high - margin) / self.pt_per_px));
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
        let _ = writeln!(self.body, "<polygon points=\"{}\" {}/>", points(pts), stroke.svg());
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

    /// An SVG path (`d` in canvas pixels), filled and/or stroked: ROOT's markers and curves.
    pub fn path(&mut self, d: &str, fill: Option<Color>, stroke: Option<&Stroke>) {
        let fill = fill.map_or("none".to_string(), |c| c.svg());
        let stroke = stroke.map_or("stroke=\"none\"".to_string(), |s| s.svg().replacen("fill=\"none\" ", "", 1));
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
        let rule = if even_odd { " fill-rule=\"evenodd\"" } else { "" };
        let stroke = stroke.map_or("stroke=\"none\"".to_string(), |s| s.svg().replacen("fill=\"none\" ", "", 1));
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
        let expected = (px_w as usize).saturating_mul(px_h as usize).saturating_mul(4);
        if rgba.len() != expected || px_w == 0 || px_h == 0 {
            return Err(format!("invalid raster buffer: {px_w}x{px_h}, {} bytes", rgba.len()));
        }
        let mut pixmap = tiny_skia::Pixmap::new(px_w, px_h).ok_or("failed to allocate raster pixmap")?;
        pixmap.data_mut().copy_from_slice(rgba);
        let png_bytes = pixmap.encode_png().map_err(|e| format!("raster PNG encode failed: {e}"))?;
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
            self.fill_alpha(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], color, alpha);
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
        let needs_liberation = |c: char| -> bool {
            (face.is_sans() && matches!(c, '<' | '>'))
                || (!fonts::has_glyph(c, face) && fonts::has_liberation_glyph(c))
        };
        let body = if text.chars().any(needs_liberation) {
            let reset_style = matches!(face, Face::SansBold | Face::SansItalic | Face::SansBoldItalic);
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
            escape(text)
        };
        let _ = writeln!(
            self.body,
            "<text x=\"{x:.4}\" y=\"{y:.4}\" {} font-size=\"{size:.4}\" style=\"font-kerning:none\" fill=\"{}\"{rotate}>{body}</text>",
            face.svg_attributes(),
            color.svg(),
        );
    }

    /// Begin an SVG group rotated `angle` degrees counter-clockwise about `(cx, cy)`.
    pub fn begin_rotate(&mut self, angle: f64, cx: f64, cy: f64) {
        let _ = writeln!(self.body, "<g transform=\"rotate({:.4} {cx:.4} {cy:.4})\">", -angle);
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

    pub fn end_clip(&mut self) {
        self.body.push_str("</g>\n");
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

    /// Render this single canvas to PDF bytes.
    pub fn to_pdf(&self) -> Result<Vec<u8>, String> {
        let tree = self.tree()?;
        svg2pdf::to_pdf(
            &tree,
            svg2pdf::ConversionOptions::default(),
            svg2pdf::PageOptions { dpi: (72.0 / self.pt_per_px) as f32 },
        )
        .map_err(|e| format!("{e:?}"))
    }

    /// Render this single canvas to PNG bytes at `dpi` pixels per inch of the page.
    pub fn to_png(&self, dpi: f64) -> Result<Vec<u8>, String> {
        let tree = self.tree()?;
        let scale = (self.pt_per_px * dpi / 72.0) as f32;
        let size = tree.size().to_int_size().scale_by(scale).ok_or("the figure has no area")?;
        let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("the figure has no area")?;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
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
            .filter(|a| !a.starts_with("width=") && !a.starts_with("height=") && !a.starts_with("viewBox="))
            .map(|a| format!(" {a}"))
            .collect();
        Ok(format!("{header}{keep}{}", &s[end..]))
    }

    /// Save as PDF, PNG (`dpi` pixels per inch of the page) or SVG, by the file extension.
    pub fn save(&self, path: &Path, dpi: f64) -> Result<(), String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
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
    pdf.pages(tree_ref).kids(page_refs.iter().map(|p| p.0)).count(pages.len() as i32);
    for (canvas, &(page_ref, content_ref)) in pages.iter().zip(&page_refs) {
        let tree = canvas.tree()?;
        let (chunk, svg_ref) =
            svg2pdf::to_chunk(&tree, svg2pdf::ConversionOptions::default()).map_err(|e| format!("{e:?}"))?;
        let mut map = std::collections::HashMap::new();
        let chunk = chunk.renumber(|old| *map.entry(old).or_insert_with(|| alloc.bump()));
        let svg_ref = map[&svg_ref];
        // the page in points; the SVG (pixels) scaled onto it
        let (w, h) = (tree.size().width() as f64 * canvas.pt_per_px, tree.size().height() as f64 * canvas.pt_per_px);
        let mut page = pdf.page(page_ref);
        page.media_box(Rect::new(0.0, 0.0, w as f32, h as f32));
        page.parent(tree_ref);
        page.contents(content_ref);
        page.resources().x_objects().pair(Name(b"S1"), svg_ref);
        page.finish();
        let mut content = Content::new();
        content.transform([w as f32, 0.0, 0.0, h as f32, 0.0, 0.0]).x_object(Name(b"S1"));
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
pub fn save_pages(pages: &[Canvas], path: &Path, dpi: f64) -> Result<Vec<std::path::PathBuf>, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if pages.len() == 1 {
        pages[0].save(path, dpi)?;
        return Ok(vec![path.to_path_buf()]);
    }
    if ext != "pdf" {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("figure");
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
    format!("<svg width=\"{:.3}pt\" height=\"{:.3}pt\" viewBox=\"0 0 {w} {h}\"", page.0, page.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_to_ink_keeps_the_marks_and_a_margin() {
        // a 100 x 50 px drawing at 1 pt/px with one black box from (20, 10) to (40, 30)
        let mut c = Canvas::new(100.0, 50.0, 1.0);
        c.rect(20.0, 10.0, 20.0, 20.0, Some(Color::BLACK), None);
        c.crop_to_ink(6.0).unwrap();
        assert_eq!(c.page, (32.0, 32.0));
        assert_eq!(c.view, Some((14.0, 4.0)));
        assert!(c.svg().contains("viewBox=\"14.0000 4.0000 32.0000 32.0000\""));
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
        assert!(s.starts_with("<svg width=\"51.000pt\" height=\"26.000pt\" viewBox=\"0 0 102 52\""), "{}", &s[..200]);
        assert!(s.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    }
}
