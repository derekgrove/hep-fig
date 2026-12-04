//! ROC / classifier performance curves (`hep-fig roc`).
//!
//! Plots signal efficiency against background efficiency (or background rejection `1 / ε_B`) on a
//! logarithmic y-axis, with automatic trapezoidal AUC calculation in the legend, optional random
//! classifier reference diagonal, and labelled working-point markers.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::pixel as pix;
use crate::render::marker;
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Latex};

use super::{
    draw_axes_with_grid, draw_legend_box, draw_meta_header, json_f64_vec, parse_color, redraw_frame_ticks,
    LegendItem, LineStyle, Meta, H, PT, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig roc <spec.json> --out <file>",
  "fields": {
    "curves": [{
      "label": "string — legend label",
      "sig_eff": "number[] — signal efficiency values in [0, 1]",
      "bkg_eff": "number[] — background efficiency values in (0, 1]",
      "color": "#RRGGBB (optional)",
      "style": "solid | dashed | dotted | dashdot (default: solid)",
      "working_points": [{
        "label": "string (optional) — short callout label (e.g. Tight, Medium)",
        "sig_eff": "number", "bkg_eff": "number",
        "marker": "integer ROOT marker style (default: 20)"
      }]
    }],
    "rejection": "bool (default: false) — plot background rejection 1 / #varepsilon_{B} instead of #varepsilon_{B}",
    "show_auc": "bool (default: true) — append trapezoidal AUC to each curve label",
    "show_random": "bool (default: true) — draw random-classifier diagonal",
    "legend_pos": "top-left | top-right | bottom-left | bottom-right (optional)",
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
    pub legend_pos: Option<String>,
}

impl RocSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let arr = v.get("curves").and_then(Value::as_array).ok_or("missing array \"curves\"")?;
        if arr.is_empty() {
            return Err("\"curves\" cannot be empty".into());
        }
        let mut curves = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let label = item.get("label").and_then(Value::as_str).unwrap_or("Classifier").to_string();
            let sig_eff = json_f64_vec(item, "sig_eff")?;
            let bkg_eff = json_f64_vec(item, "bkg_eff")?;
            if sig_eff.len() < 2 || sig_eff.len() != bkg_eff.len() {
                return Err(format!("curves[{i}] requires matching \"sig_eff\" and \"bkg_eff\" (>= 2 points)"));
            }
            let color = parse_color(item.get("color").and_then(Value::as_str), i);
            let style = LineStyle::parse(item.get("style").and_then(Value::as_str), LineStyle::Solid);
            let mut working_points = Vec::new();
            if let Some(wps) = item.get("working_points").and_then(Value::as_array) {
                for wp in wps {
                    let (Some(se), Some(be)) =
                        (wp.get("sig_eff").and_then(Value::as_f64), wp.get("bkg_eff").and_then(Value::as_f64))
                    else {
                        continue;
                    };
                    working_points.push(WorkingPoint {
                        label: wp.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                        sig_eff: se,
                        bkg_eff: be,
                        marker: wp.get("marker").and_then(Value::as_i64).unwrap_or(20) as i32,
                    });
                }
            }
            curves.push(RocCurve { label, sig_eff, bkg_eff, color, style, working_points });
        }
        let rejection = v.get("rejection").and_then(Value::as_bool).unwrap_or(false);
        let show_auc = v.get("show_auc").and_then(Value::as_bool).unwrap_or(true);
        let show_random = v.get("show_random").and_then(Value::as_bool).unwrap_or(true);
        let legend_pos = v.get("legend_pos").and_then(Value::as_str).map(str::to_ascii_lowercase);
        let default_y = if rejection { "Background rejection (1 / #varepsilon_{B})" } else { "Background efficiency #varepsilon_{B}" };
        let meta = Meta::from_json(&v, "Signal efficiency #varepsilon_{S}", default_y, true);
        Ok(RocSpec { meta, curves, rejection, show_auc, show_random, legend_pos })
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
    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).ceil(), (H * PT).ceil());
    let pad_rect = PadRect::canvas(W, H);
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

    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, Some(Color::WHITE), None);
    draw_axes_with_grid(&mut c, &pad, &pad_rect, &f, &spec.meta.x_title, &spec.meta.y_title, true, theme, spec.meta.grid);

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);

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

        for wp in &cv.working_points {
            if wp.bkg_eff > 0.0 {
                let wx = f.px(f.ux(wp.sig_eff));
                let wy = f.py(f.uy(if spec.rejection { 1.0 / wp.bkg_eff } else { wp.bkg_eff }));
                marker::draw(&mut c, wp.marker, wx, wy, 1.45, cv.color);
                if !wp.label.is_empty() {
                    let tw = Latex::new(&wp.label, 0.0, 0.0, 0.028, theme.font, 12).size(&pad).width;
                    let (dx, dy, align) = if wx + 10.0 + tw < f.x1 - 10.0 {
                        (10.0, 4.0, 12)
                    } else {
                        (-10.0, 14.0, 32)
                    };
                    Latex::new(&wp.label, pix(wx + dx), pix(wy + dy), 0.028, theme.font, align)
                        .color(cv.color)
                        .draw(&mut c, &pad);
                }
            }
        }
    }

    c.end_clip();
    redraw_frame_ticks(&mut c, &pad_rect, &f, theme);

    let header_bot = draw_meta_header(&mut c, &pad, &f, &spec.meta, 0.042);

    let mut items: Vec<LegendItem> = spec
        .curves
        .iter()
        .map(|cv| {
            let lbl = if spec.show_auc {
                format!("{}  (AUC = {:.3})", cv.label, trapezoidal_auc(&cv.sig_eff, &cv.bkg_eff))
            } else {
                cv.label.clone()
            };
            LegendItem { label: lbl, fill: None, line: Some((cv.color, 2.6, cv.style)), marker: None }
        })
        .collect();
    if spec.show_random {
        items.push(LegendItem {
            label: "Random classifier".into(),
            fill: None,
            line: Some((rand_col, 1.6, LineStyle::Dashed)),
            marker: None,
        });
    }

    let pos = spec
        .legend_pos
        .as_deref()
        .unwrap_or(if spec.rejection { "top-right" } else { "top-left" });
    let est_h = 18.0 + items.len() as f64 * (0.032 * pad.height * 1.48).max(24.0);
    let (lx, ly, right) = match pos {
        "top-right" => (f.x1 - 18.0, if theme.label_loc.is_inside_right() { header_bot + 6.0 } else { f.top + 16.0 }, true),
        "bottom-left" => (f.x0 + 18.0, f.bottom - 18.0 - est_h, false),
        "bottom-right" => (f.x1 - 18.0, f.bottom - 18.0 - est_h, true),
        _ => (f.x0 + 18.0, if theme.label_loc.is_inside_left() { header_bot + 6.0 } else { f.top + 16.0 }, false),
    };
    draw_legend_box(&mut c, &pad, &items, lx, ly, right, 0.032, theme);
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
}
