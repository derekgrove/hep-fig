//! 2D correlation, covariance, or migration matrix heatmap (`hep-fig matrix`).
//!
//! Renders a rectangular or square matrix with either a symmetric diverging blue–white–red
//! palette (default for correlations in `[-1, 1]`) or sequential kViridis/kBird palettes (for
//! response/migration matrices), with auto-contrasting cell numbers and colour bar.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::pixel as pix;
use crate::render::pad::PadRect;
use crate::render::palette;
use crate::render::zaxis::{gradient, viridis, PaletteAxis};
use crate::render::{Canvas, Color, Latex, Stroke};

use super::{draw_header_above, Meta};

pub const SCHEMA: &str = r#"{
  "command": "hep-fig matrix <spec.json> --out <file>",
  "fields": {
    "x_labels": "string[] — column labels (left to right)",
    "y_labels": "string[] (optional) — row labels (top to bottom; defaults to x_labels)",
    "values": "number[][] — rows top-to-bottom, each of length x_labels.len()",
    "palette": "rdbu (default, diverging) | viridis | bird",
    "z_range": "[min, max] (optional; defaults to [-1, 1] for rdbu or data [min, max])",
    "z_title": "string (default: Correlation coefficient)",
    "precision": "integer (default: 2) — decimal places printed in cells",
    "show_values": "bool (default: true)",
    "cms_label": "string", "lumi_label": "string"
  }
}"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixPalette {
    RdBu,
    Viridis,
    Bird,
}

#[derive(Debug, Clone)]
pub struct MatrixSpec {
    pub meta: Meta,
    pub x_labels: Vec<String>,
    pub y_labels: Vec<String>,
    /// Rows in top-to-bottom order (`values[row][col]`).
    pub values: Vec<Vec<f64>>,
    pub palette: MatrixPalette,
    pub z_range: Option<(f64, f64)>,
    pub z_title: String,
    pub precision: usize,
    pub show_values: bool,
}

impl MatrixSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let strings = |key: &str| -> Result<Vec<String>, String> {
            v.get(key)
                .and_then(Value::as_array)
                .ok_or_else(|| format!("missing string array \"{key}\""))?
                .iter()
                .map(|x| x.as_str().map(String::from).ok_or_else(|| format!("\"{key}\" must contain strings")))
                .collect()
        };
        let x_labels = strings("x_labels")?;
        if x_labels.is_empty() {
            return Err("\"x_labels\" cannot be empty".into());
        }
        let y_labels = if v.get("y_labels").is_some() { strings("y_labels")? } else { x_labels.clone() };
        let rows_v = v.get("values").and_then(Value::as_array).ok_or("missing 2D array \"values\"")?;
        if rows_v.len() != y_labels.len() {
            return Err(format!("\"values\" has {} rows, expected {} to match y_labels", rows_v.len(), y_labels.len()));
        }
        let mut values = Vec::with_capacity(rows_v.len());
        for (r, row) in rows_v.iter().enumerate() {
            let arr = row.as_array().ok_or_else(|| format!("values[{r}] is not an array"))?;
            if arr.len() != x_labels.len() {
                return Err(format!("values[{r}] has {} columns, expected {}", arr.len(), x_labels.len()));
            }
            let nums: Result<Vec<f64>, String> = arr
                .iter()
                .enumerate()
                .map(|(c, x)| x.as_f64().ok_or_else(|| format!("values[{r}][{c}] is not a number")))
                .collect();
            values.push(nums?);
        }
        let pal = match v.get("palette").and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref() {
            Some("viridis") => MatrixPalette::Viridis,
            Some("bird" | "kbird") => MatrixPalette::Bird,
            _ => MatrixPalette::RdBu,
        };
        let z_range = v.get("z_range").and_then(Value::as_array).and_then(|a| {
            let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
            (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
        });
        let z_title = v.get("z_title").and_then(Value::as_str).unwrap_or("Correlation coefficient").to_string();
        let precision = v.get("precision").and_then(Value::as_u64).unwrap_or(2) as usize;
        let show_values = v.get("show_values").and_then(Value::as_bool).unwrap_or(true);
        let meta = Meta::from_json(&v, "", "", false);
        Ok(MatrixSpec { meta, x_labels, y_labels, values, palette: pal, z_range, z_title, precision, show_values })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// ColorBrewer RdBu diverging palette (255 colours: deep blue -> white -> deep crimson).
fn rdbu_palette() -> Vec<Color> {
    let stops = [0.0, 0.25, 0.5, 0.75, 1.0];
    let r = [0.129, 0.404, 0.985, 0.937, 0.698];
    let g = [0.400, 0.663, 0.985, 0.541, 0.094];
    let b = [0.675, 0.812, 0.985, 0.384, 0.169];
    gradient(&stops, &r, &g, &b, 255)
}

fn bird_palette() -> Vec<Color> {
    (0..palette::NCOLORS).map(palette::bird).collect()
}

/// Perceived luminance in [0, 1] for picking readable black vs. white cell text.
fn luminance(c: Color) -> f64 {
    0.299 * c.0 + 0.587 * c.1 + 0.114 * c.2
}

/// Render a 2D correlation / migration matrix heatmap.
pub fn draw(spec: &MatrixSpec) -> Result<Canvas, String> {
    let (nx, ny) = (spec.x_labels.len(), spec.y_labels.len());
    let (w, h) = (920.0, 780.0);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();

    let colors = match spec.palette {
        MatrixPalette::RdBu => rdbu_palette(),
        MatrixPalette::Viridis => viridis(),
        MatrixPalette::Bird => bird_palette(),
    };
    let (zmin, zmax) = spec.z_range.unwrap_or_else(|| match spec.palette {
        MatrixPalette::RdBu => (-1.0, 1.0),
        _ => {
            let (lo, hi) = spec
                .values
                .iter()
                .flatten()
                .copied()
                .filter(|v| v.is_finite())
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
            if hi > lo { (lo, hi) } else { (lo, lo + 1.0) }
        }
    });

    let theme = spec.meta.theme;
    let f = pad_rect.frame(0.20, 0.19, 0.18, 0.08, 0.0, nx as f64, 0.0, ny as f64);
    let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
    let cell_w = (f.x1 - f.x0) / nx as f64;
    let cell_h = (f.bottom - f.top) / ny as f64;
    let ndivz = 50;

    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, Some(Color::WHITE), None);

    // Draw coloured cells (row 0 = top, row ny-1 = bottom)
    for r in 0..ny {
        let y0 = f.top + r as f64 * cell_h;
        for col in 0..nx {
            let x0 = f.x0 + col as f64 * cell_w;
            let val = spec.values[r][col];
            let clamped = val.clamp(zmin, zmax);
            let t = ((clamped - zmin) / (zmax - zmin)).clamp(0.0, 1.0);
            let idx = ((t * (colors.len() - 1) as f64).round() as usize).min(colors.len() - 1);
            let fill = colors[idx];
            c.root_box(x0, y0, x0 + cell_w, y0 + cell_h, fill, 1.0);

            if spec.show_values {
                let mut txt = format!("{val:.*}", spec.precision);
                if txt == "-0.00" || txt == "-0.0" || txt == "-0" {
                    txt = txt.trim_start_matches('-').to_string();
                }
                let ink = if luminance(fill) < 0.50 { Color::WHITE } else { Color::BLACK };
                let mut sz = (0.34 * cell_h / pad.height).min(0.036);
                let tw = Latex::new(&txt, 0.0, 0.0, sz, theme.font, 22).size(&pad).width;
                if tw > 0.84 * cell_w && tw > 0.0 {
                    sz *= 0.84 * cell_w / tw;
                }
                Latex::new(&txt, pix(x0 + 0.5 * cell_w), pix(y0 + 0.5 * cell_h), sz, theme.font, 22)
                    .color(ink)
                    .draw(&mut c, &pad);
            }
        }
    }

    // Subtle cell separators + crisp outer border
    let sep = Stroke::solid(Color(0.85, 0.85, 0.85), 0.5 * c.line_unit());
    for col in 1..nx {
        let x = f.x0 + col as f64 * cell_w;
        c.line(x, f.top, x, f.bottom, &sep);
    }
    for r in 1..ny {
        let y = f.top + r as f64 * cell_h;
        c.line(f.x0, y, f.x1, y, &sep);
    }
    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, None, Some(&black));

    // X-axis tick labels (tilted 35 degrees for clean readability)
    let xsize = (0.032 * (8.0 / nx.max(8) as f64).sqrt()).clamp(0.018, 0.032);
    for (col, lbl) in spec.x_labels.iter().enumerate() {
        let cx = f.x0 + (col as f64 + 0.5) * cell_w;
        Latex::new(lbl, pix(cx), pix(f.bottom + 10.0), xsize, theme.font, 33).angle(35.0).draw(&mut c, &pad);
    }
    // Y-axis tick labels (top to bottom)
    let y_avail = (f.x0 - 16.0).max(40.0);
    let mut ysize = (0.032 * (8.0 / ny.max(8) as f64).sqrt()).clamp(0.018, 0.032);
    let max_yw = spec
        .y_labels
        .iter()
        .map(|l| Latex::new(l, 0.0, 0.0, ysize, theme.font, 32).size(&pad).width)
        .fold(0.0f64, f64::max);
    if max_yw > y_avail && max_yw > 0.0 {
        ysize *= y_avail / max_yw;
    }
    for (r, lbl) in spec.y_labels.iter().enumerate() {
        let cy = f.top + (r as f64 + 0.5) * cell_h;
        Latex::new(lbl, pix(f.x0 - 10.0), pix(cy), ysize, theme.font, 32).draw(&mut c, &pad);
    }

    // Colour bar
    let (px1, px2) = (f.x1 + 14.0, f.x1 + 42.0);
    PaletteAxis {
        x1: px1,
        x2: px2,
        bottom: f.bottom,
        top: f.top,
        canvas: (w, h),
        colors: &colors,
        ndivz,
        hmin: zmin,
        hmax: zmax,
        log: false,
        label_size: 0.034,
        label_offset: 0.008,
        font: theme.font,
        tick_size: 0.025,
        title: &spec.z_title,
        title_size: 0.038,
        title_offset: 1.55,
    }
    .draw(&mut c, &pad);

    draw_header_above(&mut c, &pad, &f, &spec.meta, 0.040);
    if !spec.meta.x_title.is_empty() {
        Latex::new(&spec.meta.x_title, pix(0.5 * (f.x0 + f.x1)), pix(h - 18.0), 0.038, theme.font, 22).draw(&mut c, &pad);
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_correlation_matrix_with_contrast() {
        let json = r##"{
            "x_labels": ["#mu", "JES", "b-tag"],
            "values": [
                [1.0, -0.42, 0.25],
                [-0.42, 1.0, -0.15],
                [0.25, -0.15, 1.0]
            ]
        }"##;
        let spec = MatrixSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("1.00") && svg.contains("-0.42"));
    }
}
