//! 2D correlation, covariance, or migration matrix heatmap (`hep-fig matrix`).
//!
//! Renders a rectangular or square matrix with any of the 19 built-in colourmaps (all reversible
//! via `_r`, defaulting to diverging `rdbu`), custom `palette` / `palette_stops`, discrete
//! `n_levels` / `z_levels` (`BoundaryNorm`) quantization, optional logarithmic colour scale,
//! auto-contrasting cell numbers, colour bar, reference dividers, and rotated annotations.

use std::path::Path;

use serde_json::Value;

use crate::files;
use crate::json::{self, Fields as _};
use crate::render::pad::{Frame, PadRect};
use crate::render::zaxis::PaletteAxis;
use crate::render::{Color, Latex, Stroke};

use super::cmap::{
    color_index_for, luminance, parse_custom_palette, quantize_colors, resolve_palette_colors,
    NamedPalette,
};
use super::sheet::{page, Sheet};
use super::{draw_header_above, extremes, json_opt_f64_vec, precision, Canvas, Meta};

pub const SCHEMA: &str = r#"{
  "command": "hep-fig matrix <spec.json> --out <file>",
  "fields": {
    "x_labels": "string[] — column labels (left to right)",
    "y_labels": "string[] (optional) — row labels (top to bottom; defaults to x_labels)",
    "x_label_angle": "number -90..90 (optional; defaults to -90 when ncols >= 15 or labels would collide at -45, else -45)",
    "x_label_size": "number 0.006..0.06 (optional; auto-scaled to prevent collision)",
    "y_label_size": "number 0.006..0.06 (optional; auto-scaled to prevent collision)",
    "values": "number[][] — rows top-to-bottom, each of length x_labels.len()",
    "palette": "rdbu (default, diverging) | viridis | bird | plasma | inferno | magma | cividis | turbo | coolwarm | ylgnbu | ylorrd | pubu | pubugn | bupu | spectral | blues | reds | greens | greys (append `_r` to reverse) OR string[] of hex/named colours",
    "palette_stops": "[[stop_0_to_1, colour], ...] (optional) — arbitrary custom colourmap stops",
    "n_levels": "integer (optional, e.g. 20) — quantize colour map and colour bar into N discrete levels",
    "z_levels": "number[] (optional) — explicit BoundaryNorm interval boundaries (strictly increasing)",
    "log_z": "bool (default: false; or z_scale: 'linear'|'log')",
    "z_range": "[min, max] (optional; defaults to [-1, 1] for rdbu or data [min, max])",
    "z_title": "string (default: Correlation coefficient)",
    "precision": "integer (default: 2) — decimal places printed in cells",
    "show_values": "bool (default: true)",
    "vlines": "[number | {x, label, color, style, width}] — column-index dividers (0..nx)",
    "hlines": "[number | {y, label, color, style, width}] — row-index dividers (0..ny)",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "cms_label": "string", "lumi_label": "string",
    "width": "number 400..2400 (default: 920)", "height": "number 320..2000 (default: 780)"
  }
}"#;

/// Alias for the shared 19-palette [`NamedPalette`] enum.
pub type MatrixPalette = NamedPalette;

#[derive(Debug, Clone)]
pub struct MatrixSpec {
    pub meta: Meta,
    pub x_labels: Vec<String>,
    pub y_labels: Vec<String>,
    pub x_label_angle: Option<f64>,
    pub x_label_size: Option<f64>,
    pub y_label_size: Option<f64>,
    /// Rows in top-to-bottom order (`values[row][col]`).
    pub values: Vec<Vec<f64>>,
    pub palette: MatrixPalette,
    pub palette_reversed: bool,
    pub custom_palette: Vec<(f64, Color)>,
    pub n_levels: Option<usize>,
    pub z_levels: Option<Vec<f64>>,
    pub log_z: bool,
    pub z_range: Option<(f64, f64)>,
    pub z_title: String,
    pub precision: usize,
    pub show_values: bool,
}

impl MatrixSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v = json::parse(text)?;
        let meta = Meta::from_json(&v, "", "", false);
        let strings = |key: &str| -> Result<Vec<String>, String> {
            v.array_at(key)
                .ok_or_else(|| format!("missing string array \"{key}\""))?
                .iter()
                .map(|x| {
                    let text = x.as_str().map(String::from);
                    text.ok_or_else(|| format!("\"{key}\" must contain strings"))
                })
                .collect()
        };
        let x_labels = strings("x_labels")?;
        if x_labels.is_empty() {
            return Err("\"x_labels\" cannot be empty".into());
        }
        let y_labels = match v.get("y_labels") {
            Some(_) => strings("y_labels")?,
            None => x_labels.clone(),
        };
        let values = cell_values(&v, x_labels.len(), y_labels.len())?;
        let custom_palette = parse_custom_palette(&v, meta.theme)?;
        let (palette, palette_reversed) =
            NamedPalette::parse(v.str_at("palette"), NamedPalette::RdBu);
        let z_levels = json_opt_f64_vec(&v, "z_levels")?;
        if let Some(levels) = &z_levels {
            let finite = levels.iter().all(|z| z.is_finite());
            if levels.len() < 2 || !finite || !levels.is_sorted_by(|a, b| a < b) {
                return Err(
                    "\"z_levels\" must be finite and strictly increasing with >= 2 values".into(),
                );
            }
        }
        let clamped = |key: &str, lo: f64, hi: f64| v.f64_at(key).map(|x| x.clamp(lo, hi));
        Ok(MatrixSpec {
            meta,
            x_labels,
            y_labels,
            x_label_angle: clamped("x_label_angle", -90.0, 90.0),
            x_label_size: clamped("x_label_size", 0.006, 0.06),
            y_label_size: clamped("y_label_size", 0.006, 0.06),
            values,
            palette,
            palette_reversed,
            custom_palette,
            n_levels: v
                .get("n_levels")
                .and_then(Value::as_u64)
                .map(|n| n.clamp(2, 255) as usize),
            z_levels,
            log_z: v
                .bool_at("log_z")
                .or(v.log_scale_at("z_scale"))
                .unwrap_or(false),
            z_range: v.range_at("z_range"),
            z_title: v
                .str_at("z_title")
                .unwrap_or("Correlation coefficient")
                .to_string(),
            precision: precision(&v),
            show_values: v.bool_at("show_values").unwrap_or(true),
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        files::read(path, Self::from_json)
    }

    /// The range of the colour scale: as given, or what holds all the values.
    fn z_range(&self) -> (f64, f64) {
        if let Some(levels) = &self.z_levels {
            return (levels[0], levels[levels.len() - 1]);
        }
        if let Some(range) = self.z_range {
            return range;
        }
        let values = self.values.iter().flatten().copied();
        let range = extremes(values.filter(|&z| !self.log_z || z > 0.0));
        if self.log_z {
            let (lo, hi) = range.unwrap_or((1.0, 100.0));
            let (floor, hi) = (lo.max(1e-6), hi.max(lo * 10.0));
            // values that all lie below the floor share its lowest colour
            (floor, if hi > floor { hi } else { floor * 10.0 })
        } else if self.custom_palette.is_empty() && self.palette.is_diverging() {
            // white is zero; correlations always show the whole of -1 to 1
            match range.map_or(1.0, |(lo, hi)| lo.abs().max(hi.abs())) {
                largest if largest <= 1.001 => (-1.0, 1.0),
                largest => (-largest, largest),
            }
        } else {
            match range {
                Some((lo, hi)) if hi > lo => (lo, hi),
                Some((lo, _)) => (lo, lo + 1.0),
                None => (0.0, 1.0),
            }
        }
    }
}

/// The `ny` rows of `nx` numbers under "values".
fn cell_values(v: &Value, nx: usize, ny: usize) -> Result<Vec<Vec<f64>>, String> {
    let rows = v.array_at("values").ok_or("missing 2D array \"values\"")?;
    if rows.len() != ny {
        return Err(format!(
            "\"values\" has {} rows, expected {ny} to match y_labels",
            rows.len()
        ));
    }
    let mut out = Vec::with_capacity(ny);
    for (r, row) in rows.iter().enumerate() {
        let cells = row
            .as_array()
            .ok_or_else(|| format!("values[{r}] is not an array"))?;
        if cells.len() != nx {
            return Err(format!(
                "values[{r}] has {} columns, expected {nx}",
                cells.len()
            ));
        }
        let mut numbers = Vec::with_capacity(nx);
        for (c, cell) in cells.iter().enumerate() {
            let number = cell.as_f64();
            numbers.push(number.ok_or_else(|| format!("values[{r}][{c}] is not a number"))?);
        }
        out.push(numbers);
    }
    Ok(out)
}

/// Where the cells go, and how the labels around them fit in.
struct Layout {
    frame: Frame,
    cell_w: f64,
    cell_h: f64,
    x_angle: f64,
    x_size: f64,
    y_size: f64,
}

impl Layout {
    /// Make the labels small and the left and bottom margins wide enough that no label meets its neighbour or the
    /// edge of the page.
    fn new(spec: &MatrixSpec, rect: &PadRect) -> Layout {
        let (nx, ny) = (spec.x_labels.len(), spec.y_labels.len());
        let (w, h, pad) = (rect.w, rect.h, rect.text());
        let (right, top) = (0.19, 0.08);
        // the largest text in rows `step` pixels apart, `share` of which it may take
        let row_size = |step: f64, share: f64| (share * step) / (pad.height * 1.05).max(1.0);
        // the widest and the highest of the labels
        let extent = |labels: &[String], size: f64| {
            labels.iter().fold((0.0f64, 0.0f64), |(w, h), label| {
                let font = spec.meta.theme.font;
                let label = Latex::new(label, 0.0, 0.0, size, font, 12).size(&pad);
                (w.max(label.width), h.max(label.height()))
            })
        };

        // the column labels, for a left margin that is not known yet
        let cell_w = w * (1.0 - 0.20 - right) / nx as f64;
        let mut x_size = spec
            .x_label_size
            .unwrap_or_else(|| (0.032 * (8.0 / nx.max(8) as f64).sqrt()).clamp(0.009, 0.032));
        let (widest, highest) = extent(&spec.x_labels, x_size);
        let x_angle = spec.x_label_angle.unwrap_or_else(|| {
            let diagonal = std::f64::consts::FRAC_1_SQRT_2;
            let collide = highest > 0.72 * cell_w * diagonal;
            let stick_out = widest * diagonal > (w * right - 12.0).max(20.0);
            if nx >= 15 || collide || stick_out {
                -90.0
            } else {
                -45.0
            }
        });
        let (sin, cos) = x_angle.abs().to_radians().sin_cos();
        // `size`, or less if labels `widest` pixels wide do not fit into columns of `cell_w`
        let fitted = |size: f64, widest: f64, cell_w: f64, least: f64| {
            if x_angle.abs() >= 10.0 {
                size.min(row_size(cell_w * sin, 0.80)).max(least)
            } else if widest > 0.88 * cell_w {
                (size * (0.88 * cell_w / widest)).max(least)
            } else {
                size
            }
        };
        if spec.x_label_size.is_none() {
            x_size = fitted(x_size, widest, cell_w, 0.007);
        }
        let (mut widest, highest) = extent(&spec.x_labels, x_size);
        let title = if spec.meta.x_title.is_empty() {
            10.0
        } else {
            34.0
        };
        let needed = 12.0 + widest * sin + highest * cos + title;
        let bottom = (needed / h).clamp(0.16, 0.40);
        if spec.x_label_size.is_none() && needed > bottom * h {
            let room = (bottom * h - 12.0 - title).max(24.0);
            let depth = (widest * sin + highest * cos).max(1.0);
            x_size = (x_size * (room / depth)).max(0.006);
            widest = extent(&spec.x_labels, x_size).0;
        }

        let cell_h = h * (1.0 - top - bottom) / ny as f64;
        let mut y_size = spec.y_label_size.unwrap_or_else(|| {
            let size = (0.032 * (8.0 / ny.max(8) as f64).sqrt()).clamp(0.008, 0.032);
            size.min(row_size(cell_h, 0.82)).max(0.007)
        });
        let (y_widest, _) = extent(&spec.y_labels, y_size);
        let left = ((y_widest + 24.0) / w).clamp(0.16, 0.34);

        let frame = rect.frame(left, right, bottom, top, 0.0, nx as f64, 0.0, ny as f64);
        let cell_w = (frame.x1 - frame.x0) / nx as f64;
        if spec.x_label_size.is_none() {
            x_size = fitted(x_size, widest, cell_w, 0.006);
        }
        let room = (frame.x0 - 16.0).max(40.0);
        if spec.y_label_size.is_none() && y_widest > room {
            y_size = (y_size * (room / y_widest)).max(0.006);
        }
        Layout {
            frame,
            cell_w,
            cell_h: (frame.bottom - frame.top) / ny as f64,
            x_angle,
            x_size,
            y_size,
        }
    }

    /// The alignment that puts the end of a turned column label below its column.
    fn x_align(&self) -> u8 {
        match self.x_angle {
            a if a <= -75.0 => 12,
            a if a < -1.0 => 13,
            a if a <= 1.0 => 23,
            a if a < 75.0 => 33,
            _ => 32,
        }
    }
}

/// The number printed in a cell; zero has no sign.
fn cell_text(value: f64, precision: usize) -> String {
    let text = format!("{value:.precision$}");
    match text.as_str() {
        "-0" | "-0.0" | "-0.00" => text[1..].to_string(),
        _ => text,
    }
}

/// The colour of every cell, and its value if wanted, as large as it fits.
fn draw_cells(
    fig: &mut Sheet,
    spec: &MatrixSpec,
    layout: &Layout,
    colors: &[Color],
    (zmin, zmax): (f64, f64),
) {
    let log_range = (zmin.max(1e-12).log10(), zmax.max(zmin * 1.01).log10());
    let (cell_w, cell_h) = (layout.cell_w, layout.cell_h);
    let largest = (0.34 * cell_h / fig.pad.height).min(0.036);
    for (r, row) in spec.values.iter().enumerate() {
        let y = fig.frame.top + r as f64 * cell_h;
        for (c, &value) in row.iter().enumerate() {
            let x = fig.frame.x0 + c as f64 * cell_w;
            let fill = if !value.is_finite() || (spec.log_z && value <= 0.0) {
                Color::WHITE
            } else {
                colors[color_index_for(
                    value,
                    zmin,
                    zmax,
                    spec.log_z,
                    log_range.0,
                    log_range.1,
                    spec.z_levels.as_deref(),
                    colors.len(),
                )]
            };
            fig.canvas.root_box(x, y, x + cell_w, y + cell_h, fill, 1.0);
            if !spec.show_values {
                continue;
            }
            let text = cell_text(value, spec.precision);
            let mut size = largest;
            let width = fig.text_width(&text, size);
            if width > 0.84 * cell_w {
                size *= 0.84 * cell_w / width;
            }
            let ink = if luminance(fill) < 0.48 {
                Color::WHITE
            } else {
                Color::BLACK
            };
            fig.text(&text, x + 0.5 * cell_w, y + 0.5 * cell_h, size, 22)
                .color(ink)
                .draw(&mut fig.canvas, &fig.pad);
        }
    }

    let f = fig.frame;
    let line = Stroke::solid(Color(0.85, 0.85, 0.85), 0.5 * fig.canvas.line_unit());
    for c in 1..spec.x_labels.len() {
        let x = f.x0 + c as f64 * cell_w;
        fig.canvas.line(x, f.top, x, f.bottom, &line);
    }
    for r in 1..spec.y_labels.len() {
        let y = f.top + r as f64 * cell_h;
        fig.canvas.line(f.x0, y, f.x1, y, &line);
    }
}

/// Render a 2D correlation / migration matrix heatmap.
pub fn draw(spec: &MatrixSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let mut colors =
        resolve_palette_colors(spec.palette, spec.palette_reversed, &spec.custom_palette);
    let bands = match &spec.z_levels {
        Some(levels) => Some((levels.len() - 1).max(2)),
        None => spec.n_levels,
    };
    if let Some(n) = bands {
        colors = quantize_colors(&colors, n);
    }

    let (canvas, rect) = page(meta, (920.0, 780.0));
    let layout = Layout::new(spec, &rect);
    let mut fig = Sheet::with_frame(canvas, rect, meta, layout.frame);
    let (zmin, zmax) = spec.z_range();
    draw_cells(&mut fig, spec, &layout, &colors, (zmin, zmax));
    fig.begin_clip();
    fig.ref_lines(&meta.vlines, &meta.hlines);
    fig.annotations(true);
    fig.canvas.end_clip();
    fig.outline_frame();
    fig.annotations(false);

    let f = fig.frame;
    for (c, label) in spec.x_labels.iter().enumerate() {
        let x = f.x0 + (c as f64 + 0.5) * layout.cell_w;
        fig.text(label, x, f.bottom + 8.0, layout.x_size, layout.x_align())
            .angle(layout.x_angle)
            .draw(&mut fig.canvas, &fig.pad);
    }
    for (r, label) in spec.y_labels.iter().enumerate() {
        let y = f.top + (r as f64 + 0.5) * layout.cell_h;
        fig.text(label, f.x0 - 10.0, y, layout.y_size, 32)
            .draw(&mut fig.canvas, &fig.pad);
    }

    PaletteAxis {
        x1: f.x1 + 14.0,
        x2: f.x1 + 42.0,
        bottom: f.bottom,
        top: f.top,
        canvas: (rect.w, rect.h),
        colors: &colors,
        ndivz: bands.map_or(50, |n| n as i32),
        hmin: zmin,
        hmax: zmax,
        log: spec.log_z,
        label_size: 0.034,
        label_offset: 0.008,
        font: meta.theme.font,
        tick_size: 0.025,
        title: &spec.z_title,
        title_size: 0.038,
        title_offset: 1.55,
    }
    .draw(&mut fig.canvas, &fig.pad);

    draw_header_above(&mut fig.canvas, &fig.pad, &f, meta, 0.040);
    let middle = 0.5 * (f.x0 + f.x1);
    fig.text(&meta.x_title, middle, rect.h - 18.0, 0.038, 22)
        .draw(&mut fig.canvas, &fig.pad);
    Ok(fig.canvas)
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

    #[test]
    fn supports_shared_palettes_custom_stops_quantization_logz_and_annotations() {
        let json = r##"{
            "x_labels": ["Bin 1", "Bin 2", "Bin 3"],
            "palette": "ylgnbu_r",
            "n_levels": 10,
            "log_z": true,
            "z_title": "Migration",
            "vlines": [{"x": 2.0, "color": "crimson", "style": "--"}],
            "annotations": [{"text": "Diagonal", "x": 1.5, "y": 1.5, "angle": -45.0, "color": "crimson"}],
            "values": [
                [0.85, 0.12, 0.03],
                [0.10, 0.80, 0.10],
                [0.02, 0.14, 0.84]
            ]
        }"##;
        let spec = MatrixSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Diagonal") && svg.contains("0.85"));

        let custom = r##"{
            "x_labels": ["A", "B"],
            "palette_stops": [[0.0, "#ffffff"], [0.5, "#3f90da"], [1.0, "#0b3c5d"]],
            "z_levels": [0.0, 0.25, 0.5, 0.75, 1.0],
            "values": [[0.9, 0.1], [0.2, 0.8]]
        }"##;
        let spec2 = MatrixSpec::from_json(custom).unwrap();
        let svg2 = draw(&spec2).unwrap().svg();
        assert!(!svg2.contains("NaN") && svg2.contains("0.90"));
    }

    #[test]
    fn auto_vertical_x_labels_and_adaptive_margins_for_35x35_matrix() {
        let n = 35usize;
        let labels: Vec<String> = (0..n).map(|i| format!("CMS_jes_Absolute_{i:02}")).collect();
        let vals: Vec<Vec<f64>> = (0..n)
            .map(|r| {
                (0..n)
                    .map(|c| {
                        if r == c {
                            1.0
                        } else {
                            0.35 / (1.0 + (r as f64 - c as f64).abs())
                        }
                    })
                    .collect()
            })
            .collect();
        let spec_val = serde_json::json!({
            "x_labels": labels,
            "values": vals,
            "show_values": false,
            "z_title": "Correlation"
        });
        let spec = MatrixSpec::from_json(&spec_val.to_string()).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        // 35 >= 15 => auto -90 deg (Canvas::text emits `rotate(90.0000 ...)` for -90 deg)
        assert!(
            svg.contains("rotate(90.0000"),
            "expected -90 deg x labels for 35x35 matrix"
        );
        assert!(svg.contains("CMS_jes_Absolute_00") && svg.contains("CMS_jes_Absolute_34"));

        // Explicit angle & sizes override
        let custom = r##"{
            "x_labels": ["A", "B", "C"],
            "x_label_angle": 0.0,
            "x_label_size": 0.025,
            "y_label_size": 0.025,
            "values": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
        }"##;
        let svg_c = draw(&MatrixSpec::from_json(custom).unwrap()).unwrap().svg();
        assert!(!svg_c.contains("NaN") && !svg_c.contains("rotate(45.0000"));
    }
}
