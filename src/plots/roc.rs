//! ROC / classifier performance curves (`hep-fig roc`).
//!
//! Plots signal efficiency against background efficiency (or background rejection `1 / ε_B`) on a
//! logarithmic y-axis, with automatic trapezoidal AUC calculation in the legend, optional random
//! classifier reference diagonal, and labelled working-point markers.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::pixel as pix;
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Latex};

use super::{
    draw_annotations, draw_axes_with_grid, draw_marker_with_edge, draw_meta_header, draw_ref_lines,
    json_f64_vec, parse_marker, place_legend, redraw_frame_ticks, resolve_color, LegendObstacles,
    LegendPos, LineStyle, Meta, RichLegendItem, H, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig roc <spec.json> --out <file>",
  "fields": {
    "curves": [{
      "label": "string — legend label",
      "sig_eff": "number[] — signal efficiency values in [0, 1]",
      "bkg_eff": "number[] — background efficiency values in (0, 1]",
      "color": "#RRGGBB, named colour, or C0..C9 (optional)",
      "style": "solid | dashed | dotted | dashdot (default: solid)",
      "working_points": [{
        "label": "string (optional) — short callout label (e.g. Tight, Medium)",
        "sig_eff": "number", "bkg_eff": "number",
        "marker": "circle (o) | star (*) | diamond (d) | ... | ROOT code (default: 20)",
        "marker_size": "number (default: 1.45)",
        "marker_edge_color": "colour (optional contrasting outline)",
        "clip_markers": "bool (optional override of top-level clip_markers)"
      }]
    }],
    "rejection": "bool (default: false) — plot background rejection 1 / #varepsilon_{B} instead of #varepsilon_{B}",
    "show_auc": "bool (default: true) — append trapezoidal AUC to each curve label",
    "show_random": "bool (default: true) — draw random-classifier diagonal",
    "clip_markers": "bool (default: true) — set false so boundary working points are not clipped",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "top-left | top-right | auto | bottom-left | bottom-right | top-center | none (optional)",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "x_title": "string", "y_title": "string", "log_y": "bool (default: true)",
    "x_range": "[min, max]", "y_range": "[min, max]",
    "cms_label": "string", "lumi_label": "string"
  }
}"##;

#[derive(Debug, Clone)]
pub struct WorkingPoint {
    pub label: String,
    pub sig_eff: f64,
    pub bkg_eff: f64,
    pub marker: i32,
    pub marker_size: f64,
    pub marker_edge_color: Option<Color>,
    pub clip_markers: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct RocCurve {
    pub label: String,
    pub sig_eff: Vec<f64>,
    pub bkg_eff: Vec<f64>,
    pub color: Color,
    pub style: LineStyle,
    pub working_points: Vec<WorkingPoint>,
}

#[derive(Debug, Clone)]
pub struct RocSpec {
    pub meta: Meta,
    pub curves: Vec<RocCurve>,
    pub rejection: bool,
    pub show_auc: bool,
    pub show_random: bool,
    pub legend_pos: LegendPos,
}

impl RocSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let rejection = v.get("rejection").and_then(Value::as_bool).unwrap_or(false);
        let default_y = if rejection {
            "Background rejection (1 / #varepsilon_{B})"
        } else {
            "Background efficiency #varepsilon_{B}"
        };
        let meta = Meta::from_json(&v, "Signal efficiency #varepsilon_{S}", default_y, true);
        let theme = meta.theme;
        let arr = v
            .get("curves")
            .and_then(Value::as_array)
            .ok_or("missing array \"curves\"")?;
        if arr.is_empty() {
            return Err("\"curves\" cannot be empty".into());
        }
        let mut curves = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let label = item
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("Classifier")
                .to_string();
            let sig_eff = json_f64_vec(item, "sig_eff")?;
            let bkg_eff = json_f64_vec(item, "bkg_eff")?;
            if sig_eff.len() < 2 || sig_eff.len() != bkg_eff.len() {
                return Err(format!(
                    "curves[{i}] requires matching \"sig_eff\" and \"bkg_eff\" (>= 2 points)"
                ));
            }
            let color = theme.parse_color(item.get("color").and_then(Value::as_str), i);
            let style =
                LineStyle::parse(item.get("style").and_then(Value::as_str), LineStyle::Solid);
            let mut working_points = Vec::new();
            if let Some(wps) = item.get("working_points").and_then(Value::as_array) {
                for wp in wps {
                    let (Some(se), Some(be)) = (
                        wp.get("sig_eff").and_then(Value::as_f64),
                        wp.get("bkg_eff").and_then(Value::as_f64),
                    ) else {
                        continue;
                    };
                    working_points.push(WorkingPoint {
                        label: wp
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        sig_eff: se,
                        bkg_eff: be,
                        marker: parse_marker(wp.get("marker"), Some(20)).unwrap_or(20),
                        marker_size: wp
                            .get("marker_size")
                            .and_then(Value::as_f64)
                            .unwrap_or(1.45)
                            .clamp(0.2, 4.0),
                        marker_edge_color: wp
                            .get("marker_edge_color")
                            .and_then(Value::as_str)
                            .and_then(|s| resolve_color(s, Some(theme))),
                        clip_markers: wp.get("clip_markers").and_then(Value::as_bool),
                    });
                }
            }
            curves.push(RocCurve {
                label,
                sig_eff,
                bkg_eff,
                color,
                style,
                working_points,
            });
        }
        let show_auc = v.get("show_auc").and_then(Value::as_bool).unwrap_or(true);
        let show_random = v
            .get("show_random")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let default_leg = if rejection {
            LegendPos::TopRight
        } else {
            LegendPos::TopLeft
        };
        let legend_pos = LegendPos::parse(v.get("legend_pos").and_then(Value::as_str), default_leg);
        Ok(RocSpec {
            meta,
            curves,
            rejection,
            show_auc,
            show_random,
            legend_pos,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Trapezoidal Area Under the ROC Curve `∫ (1 - bkg_eff) d(sig_eff)` on `[0, 1]`.
pub fn trapezoidal_auc(sig_eff: &[f64], bkg_eff: &[f64]) -> f64 {
    let mut pts: Vec<(f64, f64)> = sig_eff
        .iter()
        .zip(bkg_eff)
        .map(|(&s, &b)| (s.clamp(0.0, 1.0), b.clamp(0.0, 1.0)))
        .collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    if pts.first().map(|p| p.0 > 0.0).unwrap_or(true) {
        pts.insert(0, (0.0, 0.0));
    }
    if pts.last().map(|p| p.0 < 1.0).unwrap_or(true) {
        pts.push((1.0, 1.0));
    }
    pts.windows(2)
        .map(|w| 0.5 * ((1.0 - w[0].1) + (1.0 - w[1].1)) * (w[1].0 - w[0].0))
        .sum::<f64>()
        .clamp(0.0, 1.0)
}

/// Render ROC / classifier performance curves.
pub fn draw(spec: &RocSpec) -> Result<Canvas, String> {
    let w = spec.meta.width.unwrap_or(W);
    let h = spec.meta.height.unwrap_or(H);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();

    let (xmin, xmax) = spec.meta.x_range.unwrap_or((0.0, 1.0));
    let (ymin, ymax) = spec.meta.y_range.unwrap_or_else(|| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for cv in &spec.curves {
            for &b in &cv.bkg_eff {
                if b > 0.0 && b.is_finite() {
                    let y = if spec.rejection { 1.0 / b } else { b };
                    lo = lo.min(y);
                    hi = hi.max(y);
                }
            }
        }
        if spec.rejection {
            (1.0, 10f64.powf((hi.max(10.0) * 2.5).log10().ceil()))
        } else if spec.meta.log_y {
            let dec_lo = 10f64.powf(lo.clamp(1e-5, 0.1).log10().floor());
            (dec_lo, 1.0)
        } else {
            (0.0, 1.0)
        }
    });

    let theme = spec.meta.theme;
    let mut f = pad_rect.frame(0.14, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);
    f.logx = spec.meta.log_x;
    f.logy = spec.meta.log_y;

    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        Some(Color::WHITE),
        None,
    );
    draw_axes_with_grid(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta.x_title,
        &spec.meta.y_title,
        true,
        theme,
        spec.meta.grid,
    );

    let prefer = if spec.rejection {
        [
            LegendPos::TopRight,
            LegendPos::BottomLeft,
            LegendPos::TopLeft,
            LegendPos::BottomRight,
        ]
    } else {
        [
            LegendPos::TopLeft,
            LegendPos::BottomRight,
            LegendPos::TopRight,
            LegendPos::BottomLeft,
        ]
    };
    let mut obstacles = LegendObstacles::with_prefer(&prefer);
    let mut unclipped_wps: Vec<(i32, f64, f64, f64, Color, Option<Color>)> = Vec::new();
    let eps_x = (xmax - xmin).abs() * 1e-6 + 1e-9;
    let eps_y = (ymax - ymin).abs() * 1e-6 + 1e-9;

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);

    draw_ref_lines(
        &mut c,
        &pad,
        &f,
        &spec.meta.vlines,
        &spec.meta.hlines,
        theme,
    );

    // Optional random-guess baseline (ε_B = ε_S)
    let rand_col = Color(0.55, 0.55, 0.55);
    if spec.show_random {
        let pts: Vec<(f64, f64)> = (1..=200)
            .map(|i| {
                let s = xmin.max(1e-4) + (xmax - xmin.max(1e-4)) * i as f64 / 200.0;
                let y = if spec.rejection { 1.0 / s } else { s };
                (f.px(f.ux(s)), f.py(f.uy(y.max(f.ymin * 0.5))))
            })
            .collect();
        let rpen = LineStyle::Dashed.stroke(&c, rand_col, 1.6);
        c.polyline(&pts, &rpen);
        obstacles.push_polyline(pts, 0.65);
    }

    // Classifier curves + working points
    for cv in &spec.curves {
        let pts: Vec<(f64, f64)> = cv
            .sig_eff
            .iter()
            .zip(&cv.bkg_eff)
            .filter(|(_, &b)| b > 0.0)
            .map(|(&s, &b)| {
                let y = if spec.rejection { 1.0 / b } else { b };
                (f.px(f.ux(s)), f.py(f.uy(y)))
            })
            .collect();
        let pen = cv.style.stroke(&c, cv.color, 2.6);
        c.polyline(&pts, &pen);
        obstacles.push_polyline(pts, 1.0);

        for wp in &cv.working_points {
            if wp.bkg_eff > 0.0 {
                let wy_val = if spec.rejection {
                    1.0 / wp.bkg_eff
                } else {
                    wp.bkg_eff
                };
                let wx = f.px(f.ux(wp.sig_eff));
                let wy = f.py(f.uy(wy_val));
                let cm = wp.clip_markers.unwrap_or(spec.meta.clip_markers);
                obstacles.push_point(wx, wy, 1.2);
                if cm {
                    draw_marker_with_edge(
                        &mut c,
                        wp.marker,
                        wx,
                        wy,
                        wp.marker_size,
                        cv.color,
                        wp.marker_edge_color,
                    );
                } else if wp.sig_eff >= xmin - eps_x
                    && wp.sig_eff <= xmax + eps_x
                    && wy_val >= ymin - eps_y
                    && wy_val <= ymax + eps_y
                {
                    unclipped_wps.push((
                        wp.marker,
                        wx,
                        wy,
                        wp.marker_size,
                        cv.color,
                        wp.marker_edge_color,
                    ));
                }
                if !wp.label.is_empty() {
                    let tw = Latex::new(&wp.label, 0.0, 0.0, 0.028, theme.font, 12)
                        .size(&pad)
                        .width;
                    let (dx, dy, align) = if wx + 10.0 + tw < f.x1 - 10.0 {
                        (10.0, 4.0, 12)
                    } else {
                        (-10.0, 14.0, 32)
                    };
                    Latex::new(
                        &wp.label,
                        pix(wx + dx),
                        pix(wy + dy),
                        0.028,
                        theme.font,
                        align,
                    )
                    .color(cv.color)
                    .draw(&mut c, &pad);
                    let lx0 = if align == 12 { wx + dx } else { wx + dx - tw };
                    obstacles.push_rect(lx0, wy + dy - 10.0, lx0 + tw, wy + dy + 10.0, 0.9);
                }
            }
        }
    }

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
    redraw_frame_ticks(&mut c, &pad_rect, &f, theme);
    for (m, wx, wy, msz, col, edge) in unclipped_wps {
        draw_marker_with_edge(&mut c, m, wx, wy, msz, col, edge);
    }
    draw_annotations(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta.annotations,
        theme.font,
        false,
    );

    let header_bot = draw_meta_header(&mut c, &pad, &f, &spec.meta, 0.042);

    let mut items: Vec<RichLegendItem> = spec
        .curves
        .iter()
        .map(|cv| {
            let lbl = if spec.show_auc {
                format!(
                    "{}  (AUC = {:.3})",
                    cv.label,
                    trapezoidal_auc(&cv.sig_eff, &cv.bkg_eff)
                )
            } else {
                cv.label.clone()
            };
            RichLegendItem {
                label: lbl,
                fill: None,
                band_lines: None,
                line: Some((cv.color, 2.6, cv.style)),
                marker: None,
                marker_edge: None,
            }
        })
        .collect();
    if spec.show_random {
        items.push(RichLegendItem {
            label: "Random classifier".into(),
            fill: None,
            band_lines: None,
            line: Some((rand_col, 1.6, LineStyle::Dashed)),
            marker: None,
            marker_edge: None,
        });
    }

    place_legend(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta,
        header_bot,
        spec.legend_pos,
        &items,
        0.032,
        18.0,
        &obstacles,
    );
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auc_and_roc_draw() {
        assert!((trapezoidal_auc(&[0.0, 0.5, 1.0], &[0.0, 0.5, 1.0]) - 0.5).abs() < 1e-12);
        let auc = trapezoidal_auc(&[0.0, 0.5, 0.8, 1.0], &[0.0, 0.05, 0.15, 1.0]);
        assert!((auc - 0.8425).abs() < 1e-12);

        let json = r#"{
            "curves": [
                {"label": "BDT", "sig_eff": [0.2, 0.5, 0.8, 0.95], "bkg_eff": [0.002, 0.015, 0.08, 0.35]},
                {"label": "GNN", "sig_eff": [0.2, 0.5, 0.8, 0.95], "bkg_eff": [0.0008, 0.006, 0.035, 0.19]}
            ]
        }"#;
        let spec = RocSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("AUC ="));
    }

    #[test]
    fn supports_auto_legend_unclipped_working_points_and_annotations() {
        let json = r#"{
            "experiment": "none",
            "clip_markers": false,
            "legend_pos": "auto",
            "legend_alpha": 0.85,
            "vlines": [{"x": 0.8, "label": "WP", "color": "gray"}],
            "annotations": [{"text": "Better", "x": 0.7, "y": 0.004, "angle": -25.0}],
            "curves": [
                {
                    "label": "GNN",
                    "sig_eff": [0.2, 0.5, 0.8, 1.0],
                    "bkg_eff": [0.0008, 0.006, 0.035, 1.0],
                    "working_points": [{"label": "Edge", "sig_eff": 1.0, "bkg_eff": 1.0, "marker": "star", "marker_edge_color": "white"}]
                }
            ]
        }"#;
        let spec = RocSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Better") && svg.contains("Edge"));
    }
}
