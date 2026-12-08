//! 2D correlation, covariance, or migration matrix heatmap (`hep-fig matrix`).
//!
//! Renders a rectangular or square matrix with any of the 19 built-in colourmaps (all reversible
//! via `_r`, defaulting to diverging `rdbu`), custom `palette` / `palette_stops`, discrete
//! `n_levels` / `z_levels` (`BoundaryNorm`) quantization, optional logarithmic colour scale,
//! auto-contrasting cell numbers, colour bar, reference dividers, and rotated annotations.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::pixel as pix;
use crate::render::pad::PadRect;
use crate::render::zaxis::PaletteAxis;
use crate::render::{Canvas, Color, Latex, Stroke};

use super::cmap::{
    color_index_for, luminance, parse_custom_palette, quantize_colors, resolve_palette_colors,
    NamedPalette,
};
use super::{draw_annotations, draw_header_above, draw_ref_lines, json_opt_f64_vec, Meta};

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
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "", "", false);
        let theme = meta.theme;
        let strings = |key: &str| -> Result<Vec<String>, String> {
            v.get(key)
                .and_then(Value::as_array)
                .ok_or_else(|| format!("missing string array \"{key}\""))?
                .iter()
                .map(|x| {
                    x.as_str()
                        .map(String::from)
                        .ok_or_else(|| format!("\"{key}\" must contain strings"))
                })
                .collect()
        };
        let x_labels = strings("x_labels")?;
        if x_labels.is_empty() {
            return Err("\"x_labels\" cannot be empty".into());
        }
        let y_labels = if v.get("y_labels").is_some() {
            strings("y_labels")?
        } else {
            x_labels.clone()
        };
        let rows_v = v
            .get("values")
            .and_then(Value::as_array)
            .ok_or("missing 2D array \"values\"")?;
        if rows_v.len() != y_labels.len() {
            return Err(format!(
                "\"values\" has {} rows, expected {} to match y_labels",
                rows_v.len(),
                y_labels.len()
            ));
        }
        let mut values = Vec::with_capacity(rows_v.len());
        for (r, row) in rows_v.iter().enumerate() {
            let arr = row
                .as_array()
                .ok_or_else(|| format!("values[{r}] is not an array"))?;
            if arr.len() != x_labels.len() {
                return Err(format!(
                    "values[{r}] has {} columns, expected {}",
                    arr.len(),
                    x_labels.len()
                ));
            }
            let nums: Result<Vec<f64>, String> = arr
                .iter()
                .enumerate()
                .map(|(c, x)| {
                    x.as_f64()
                        .ok_or_else(|| format!("values[{r}][{c}] is not a number"))
                })
                .collect();
            values.push(nums?);
        }
        let custom_palette = parse_custom_palette(&v, theme)?;
        let (pal, palette_reversed) =
            NamedPalette::parse(v.get("palette").and_then(Value::as_str), NamedPalette::RdBu);
        let n_levels = v
            .get("n_levels")
            .and_then(Value::as_u64)
            .map(|n| (n as usize).clamp(2, 255));
        let z_levels = match json_opt_f64_vec(&v, "z_levels")? {
            Some(lv) => {
                if lv.len() < 2
                    || lv.windows(2).any(|w| {
                        !w[0].is_finite()
                            || !w[1].is_finite()
                            || w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater)
                    })
                {
                    return Err(
                        "\"z_levels\" must be finite and strictly increasing with >= 2 values"
                            .into(),
                    );
                }
                Some(lv)
            }
            None => None,
        };
        let z_scale_log = v.get("z_scale").and_then(Value::as_str).and_then(|s| {
            match s.trim().to_ascii_lowercase().as_str() {
                "log" | "log10" | "logarithmic" => Some(true),
                "lin" | "linear" => Some(false),
                _ => None,
            }
        });
        let log_z = v
            .get("log_z")
            .and_then(Value::as_bool)
            .or(z_scale_log)
            .unwrap_or(false);
        let z_range = v.get("z_range").and_then(Value::as_array).and_then(|a| {
            let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
            (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
        });
        let x_label_angle = v
            .get("x_label_angle")
            .and_then(Value::as_f64)
            .filter(|a| a.is_finite())
            .map(|a| a.clamp(-90.0, 90.0));
        let x_label_size = v
            .get("x_label_size")
            .and_then(Value::as_f64)
            .filter(|s| s.is_finite())
            .map(|s| s.clamp(0.006, 0.06));
        let y_label_size = v
            .get("y_label_size")
            .and_then(Value::as_f64)
            .filter(|s| s.is_finite())
            .map(|s| s.clamp(0.006, 0.06));
        let z_title = v
            .get("z_title")
            .and_then(Value::as_str)
            .unwrap_or("Correlation coefficient")
            .to_string();
        let precision = v.get("precision").and_then(Value::as_u64).unwrap_or(2) as usize;
        let show_values = v
            .get("show_values")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        Ok(MatrixSpec {
            meta,
            x_labels,
            y_labels,
            x_label_angle,
            x_label_size,
            y_label_size,
            values,
            palette: pal,
            palette_reversed,
            custom_palette,
            n_levels,
            z_levels,
            log_z,
            z_range,
            z_title,
            precision,
            show_values,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Render a 2D correlation / migration matrix heatmap.
pub fn draw(spec: &MatrixSpec) -> Result<Canvas, String> {
    let (nx, ny) = (spec.x_labels.len(), spec.y_labels.len());
    let w = spec.meta.width.unwrap_or(920.0);
    let h = spec.meta.height.unwrap_or(780.0);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();

    let base_colors =
        resolve_palette_colors(spec.palette, spec.palette_reversed, &spec.custom_palette);
    let discrete_n = spec
        .z_levels
        .as_ref()
        .map(|lv| lv.len().saturating_sub(1).max(2))
        .or(spec.n_levels);
    let colors = match discrete_n {
        Some(n) => quantize_colors(&base_colors, n),
        None => base_colors,
    };

    let (zmin, zmax) = if let Some(ref lv) = spec.z_levels {
        (lv[0], *lv.last().unwrap())
    } else {
        spec.z_range.unwrap_or_else(|| {
            let (lo, hi) = spec
                .values
                .iter()
                .flatten()
                .copied()
                .filter(|v| v.is_finite() && (!spec.log_z || *v > 0.0))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(v), b.max(v))
                });
            if spec.log_z {
                if lo.is_finite() && hi.is_finite() {
                    (lo.max(1e-6), hi.max(lo * 10.0))
                } else {
                    (1.0, 100.0)
                }
            } else if spec.custom_palette.is_empty() && spec.palette.is_diverging() {
                let m = if lo.is_finite() && hi.is_finite() {
                    lo.abs().max(hi.abs())
                } else {
                    1.0
                };
                if m <= 1.001 {
                    (-1.0, 1.0)
                } else {
                    (-m, m)
                }
            } else if hi > lo {
                (lo, hi)
            } else if lo.is_finite() {
                (lo, lo + 1.0)
            } else {
                (0.0, 1.0)
            }
        })
    };
    let log_lo = zmin.max(1e-12).log10();
    let log_hi = zmax.max(zmin * 1.01).log10();

    let theme = spec.meta.theme;
    let right_m = 0.19;
    let top_m = 0.08;

    // Pass 1: estimate x-label angle, adaptive bottom margin, and adaptive left margin so even 35x35 matrices
    // have zero label collision and zero canvas clipping.
    let est_fw = w * (1.0 - 0.20 - right_m);
    let est_cell_w = est_fw / nx as f64;
    let base_xsize = spec
        .x_label_size
        .unwrap_or_else(|| (0.032 * (8.0 / nx.max(8) as f64).sqrt()).clamp(0.009, 0.032));
    let (est_max_xw, est_max_xh) = spec
        .x_labels
        .iter()
        .fold((0.0f64, 0.0f64), |(mw, mh), lbl| {
            let sz = Latex::new(lbl, 0.0, 0.0, base_xsize, theme.font, 12).size(&pad);
            (mw.max(sz.width), mh.max(sz.height()))
        });
    let x_angle = spec.x_label_angle.unwrap_or_else(|| {
        let diag = std::f64::consts::FRAC_1_SQRT_2;
        if nx >= 15
            || est_max_xh > 0.72 * est_cell_w * diag
            || est_max_xw * diag > (w * right_m - 12.0).max(20.0)
        {
            -90.0
        } else {
            -45.0
        }
    });
    let mut xsize = if let Some(explicit) = spec.x_label_size {
        explicit
    } else {
        let mut sz = base_xsize;
        if x_angle.abs() >= 10.0 {
            let perp = est_cell_w * x_angle.abs().to_radians().sin();
            let max_sz = (0.80 * perp) / (pad.height * 1.05).max(1.0);
            sz = sz.min(max_sz).max(0.007);
        } else if est_max_xw > 0.88 * est_cell_w && est_max_xw > 0.0 {
            sz = (sz * (0.88 * est_cell_w / est_max_xw)).max(0.007);
        }
        sz
    };
    let (mut max_xw, mut max_xh) = spec
        .x_labels
        .iter()
        .fold((0.0f64, 0.0f64), |(mw, mh), lbl| {
            let sz = Latex::new(lbl, 0.0, 0.0, xsize, theme.font, 12).size(&pad);
            (mw.max(sz.width), mh.max(sz.height()))
        });
    let x_rad = x_angle.abs().to_radians();
    let x_title_pad = if !spec.meta.x_title.is_empty() {
        34.0
    } else {
        10.0
    };
    let needed_bot = 12.0 + max_xw * x_rad.sin() + max_xh * x_rad.cos() + x_title_pad;
    let bot_m = (needed_bot / h).clamp(0.16, 0.40);
    if spec.x_label_size.is_none() && needed_bot > bot_m * h {
        let avail_depth = (bot_m * h - 12.0 - x_title_pad).max(24.0);
        let cur_depth = (max_xw * x_rad.sin() + max_xh * x_rad.cos()).max(1.0);
        xsize = (xsize * (avail_depth / cur_depth)).max(0.006);
        let m = spec
            .x_labels
            .iter()
            .fold((0.0f64, 0.0f64), |(mw, mh), lbl| {
                let sz = Latex::new(lbl, 0.0, 0.0, xsize, theme.font, 12).size(&pad);
                (mw.max(sz.width), mh.max(sz.height()))
            });
        max_xw = m.0;
        max_xh = m.1;
    }

    // Y-label size and adaptive left margin
    let est_fh = h * (1.0 - top_m - bot_m);
    let est_cell_h = est_fh / ny as f64;
    let mut ysize = if let Some(explicit) = spec.y_label_size {
        explicit
    } else {
        let base_y = (0.032 * (8.0 / ny.max(8) as f64).sqrt()).clamp(0.008, 0.032);
        let max_y = (0.82 * est_cell_h) / (pad.height * 1.05).max(1.0);
        base_y.min(max_y).max(0.007)
    };
    let max_yw = spec
        .y_labels
        .iter()
        .map(|l| {
            Latex::new(l, 0.0, 0.0, ysize, theme.font, 32)
                .size(&pad)
                .width
        })
        .fold(0.0f64, f64::max);
    let left_m = ((max_yw + 24.0) / w).clamp(0.16, 0.34);

    let f = pad_rect.frame(
        left_m, right_m, bot_m, top_m, 0.0, nx as f64, 0.0, ny as f64,
    );
    let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
    let cell_w = (f.x1 - f.x0) / nx as f64;
    let cell_h = (f.bottom - f.top) / ny as f64;
    // Refine xsize if adaptive left_m narrowed cell_w
    if spec.x_label_size.is_none() {
        if x_angle.abs() >= 10.0 {
            let perp = cell_w * x_rad.sin();
            let max_sz = (0.80 * perp) / (pad.height * 1.05).max(1.0);
            if xsize > max_sz {
                xsize = max_sz.max(0.006);
            }
        } else if max_xw > 0.88 * cell_w && max_xw > 0.0 {
            xsize = (xsize * (0.88 * cell_w / max_xw)).max(0.006);
        }
    }
    let _ = max_xh;
    let ndivz = discrete_n.map(|n| n as i32).unwrap_or(50);

    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        Some(Color::WHITE),
        None,
    );

    // Draw coloured cells (row 0 = top, row ny-1 = bottom)
    for r in 0..ny {
        let y0 = f.top + r as f64 * cell_h;
        for col in 0..nx {
            let x0 = f.x0 + col as f64 * cell_w;
            let val = spec.values[r][col];
            let fill = if !val.is_finite() || (spec.log_z && val <= 0.0) {
                Color::WHITE
            } else {
                let idx = color_index_for(
                    val,
                    zmin,
                    zmax,
                    spec.log_z,
                    log_lo,
                    log_hi,
                    spec.z_levels.as_deref(),
                    colors.len(),
                );
                colors[idx]
            };
            c.root_box(x0, y0, x0 + cell_w, y0 + cell_h, fill, 1.0);

            if spec.show_values {
                let mut txt = format!("{val:.*}", spec.precision);
                if txt == "-0.00" || txt == "-0.0" || txt == "-0" {
                    txt = txt.trim_start_matches('-').to_string();
                }
                let ink = if luminance(fill) < 0.48 {
                    Color::WHITE
                } else {
                    Color::BLACK
                };
                let mut sz = (0.34 * cell_h / pad.height).min(0.036);
                let tw = Latex::new(&txt, 0.0, 0.0, sz, theme.font, 22)
                    .size(&pad)
                    .width;
                if tw > 0.84 * cell_w && tw > 0.0 {
                    sz *= 0.84 * cell_w / tw;
                }
                Latex::new(
                    &txt,
                    pix(x0 + 0.5 * cell_w),
                    pix(y0 + 0.5 * cell_h),
                    sz,
                    theme.font,
                    22,
                )
                .color(ink)
                .draw(&mut c, &pad);
            }
        }
    }

    // Subtle cell separators, optional reference dividers & clipped annotations, plus crisp outer border
    let sep = Stroke::solid(Color(0.85, 0.85, 0.85), 0.5 * c.line_unit());
    for col in 1..nx {
        let x = f.x0 + col as f64 * cell_w;
        c.line(x, f.top, x, f.bottom, &sep);
    }
    for r in 1..ny {
        let y = f.top + r as f64 * cell_h;
        c.line(f.x0, y, f.x1, y, &sep);
    }
    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);
    draw_ref_lines(
        &mut c,
        &pad,
        &f,
        &spec.meta.vlines,
        &spec.meta.hlines,
        theme,
    );
    draw_annotations(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta.annotations,
        theme.font,
        true,
    );
    c.end_clip();
    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        None,
        Some(&black),
    );
    draw_annotations(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta.annotations,
        theme.font,
        false,
    );

    // X-axis tick labels with exact alignment for the resolved rotation angle
    let x_align: u8 = if x_angle <= -75.0 {
        12
    } else if x_angle < -1.0 {
        13
    } else if x_angle <= 1.0 {
        23
    } else if x_angle < 75.0 {
        33
    } else {
        32
    };
    for (col, lbl) in spec.x_labels.iter().enumerate() {
        let cx = f.x0 + (col as f64 + 0.5) * cell_w;
        Latex::new(
            lbl,
            pix(cx),
            pix(f.bottom + 8.0),
            xsize,
            theme.font,
            x_align,
        )
        .angle(x_angle)
        .draw(&mut c, &pad);
    }
    // Y-axis tick labels (top to bottom)
    let y_avail = (f.x0 - 16.0).max(40.0);
    if spec.y_label_size.is_none() && max_yw > y_avail && max_yw > 0.0 {
        ysize = (ysize * (y_avail / max_yw)).max(0.006);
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
        log: spec.log_z,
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
        Latex::new(
            &spec.meta.x_title,
            pix(0.5 * (f.x0 + f.x1)),
            pix(h - 18.0),
            0.038,
            theme.font,
            22,
        )
        .draw(&mut c, &pad);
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
