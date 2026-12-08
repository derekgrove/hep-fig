//! 1D profile-likelihood (NLL) scan figure (`hep-fig nll`).
//!
//! Plots `-2 Delta ln L` versus a parameter of interest for one or more curves (e.g. observed,
//! expected, stat-only), with 68% CL (`y = 1.0`) and 95% CL (`y = 3.84`) reference lines and
//! optional best-fit interval annotation.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::pixel as pix;
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Latex};

use super::{
    draw_annotations, draw_axes_with_grid, draw_header_above, draw_ref_lines, json_f64_vec,
    place_legend, redraw_frame_ticks, LegendObstacles, LegendPos, LineStyle, Meta, RichLegendItem,
    H, W,
};

pub const SCHEMA: &str = r#"{
  "command": "hep-fig nll <spec.json> --out <file>",
  "fields": {
    "curves": [{
      "label": "string — legend label",
      "x": "number[] — parameter scan values",
      "y": "number[] — -2 Delta ln L values",
      "color": "string (optional hex, named colour, or C0..C9)",
      "style": "solid | dashed | dotted | dashdot (optional)"
    }],
    "show_cl_lines": "bool (default true: horizontal lines at 1.0 and 3.84)",
    "best_fit_label": "string (optional TLatex annotation, e.g. #hat{#mu} = 1.04^{+0.18}_{-0.16})",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "top-center (default) | auto | top-right | top-left | bottom-right | bottom-left | none",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "x_title": "string", "y_title": "string", "cms_label": "string", "lumi_label": "string",
    "x_range": "[min, max]", "y_range": "[min, max]"
  }
}"#;

#[derive(Debug, Clone)]
pub struct NllCurve {
    pub label: String,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub color: Color,
    pub style: LineStyle,
}

#[derive(Debug, Clone)]
pub struct NllSpec {
    pub meta: Meta,
    pub curves: Vec<NllCurve>,
    pub show_cl_lines: bool,
    pub best_fit_label: Option<String>,
    pub legend_pos: LegendPos,
}

impl NllSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "#mu", "#minus2 #Delta ln L", false);
        let theme = meta.theme;
        let arr = v
            .get("curves")
            .and_then(Value::as_array)
            .ok_or("missing \"curves\" array")?;
        if arr.is_empty() {
            return Err("\"curves\" must contain at least one curve".into());
        }
        let default_styles = [
            LineStyle::Solid,
            LineStyle::Dashed,
            LineStyle::Dotted,
            LineStyle::DashDot,
        ];
        let mut curves = Vec::new();
        for (i, item) in arr.iter().enumerate() {
            let label = item
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("Scan")
                .to_string();
            let x = json_f64_vec(item, "x")?;
            let y = json_f64_vec(item, "y")?;
            if x.len() < 2 || x.len() != y.len() {
                return Err(format!(
                    "curve \"{label}\": x and y must have equal length >= 2"
                ));
            }
            let color = if i == 0 && item.get("color").is_none() {
                Color::BLACK
            } else {
                theme.parse_color(
                    item.get("color").and_then(Value::as_str),
                    i.saturating_sub(1),
                )
            };
            let style = LineStyle::parse(
                item.get("style").and_then(Value::as_str),
                default_styles[i % default_styles.len()],
            );
            curves.push(NllCurve {
                label,
                x,
                y,
                color,
                style,
            });
        }
        let show_cl_lines = v
            .get("show_cl_lines")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let best_fit_label = v
            .get("best_fit_label")
            .and_then(Value::as_str)
            .map(String::from);
        let legend_pos = LegendPos::parse(
            v.get("legend_pos").and_then(Value::as_str),
            LegendPos::TopCenter,
        );
        Ok(NllSpec {
            meta,
            curves,
            show_cl_lines,
            best_fit_label,
            legend_pos,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Render a 1D profile-likelihood scan figure.
pub fn draw(spec: &NllSpec) -> Result<Canvas, String> {
    let (xmin, xmax) = spec.meta.x_range.unwrap_or_else(|| {
        spec.curves
            .iter()
            .flat_map(|c| c.x.iter().copied())
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            })
    });
    let (ymin, ymax) = spec.meta.y_range.unwrap_or_else(|| {
        let raw_hi = spec
            .curves
            .iter()
            .flat_map(|c| c.y.iter().copied())
            .filter(|v| v.is_finite())
            .fold(0.0f64, f64::max);
        let hi = raw_hi
            .min(10.0)
            .max(if spec.show_cl_lines { 6.5 } else { 1.0 });
        (0.0, hi)
    });

    let w = spec.meta.width.unwrap_or(W);
    let h = spec.meta.height.unwrap_or(H);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();
    let f = pad_rect.frame(0.14, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);

    let theme = spec.meta.theme;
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

    let mut obstacles = LegendObstacles::with_prefer(&[
        LegendPos::TopCenter,
        LegendPos::TopRight,
        LegendPos::TopLeft,
        LegendPos::BottomRight,
        LegendPos::BottomLeft,
    ]);

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);
    if spec.show_cl_lines {
        let cl_stroke = LineStyle::Dashed.stroke(&c, Color(0.45, 0.45, 0.45), 1.6);
        for (level, tag) in [(1.0, "68% CL"), (3.841, "95% CL")] {
            if level > ymin && level < ymax {
                let py = f.py(level);
                c.line(f.x0, py, f.x1, py, &cl_stroke);
                Latex::new(tag, pix(f.x1 - 24.0), pix(py - 7.0), 0.030, theme.font, 31)
                    .color(Color(0.35, 0.35, 0.35))
                    .draw(&mut c, &pad);
            }
        }
    }
    draw_ref_lines(
        &mut c,
        &pad,
        &f,
        &spec.meta.vlines,
        &spec.meta.hlines,
        theme,
    );

    for curve in &spec.curves {
        let mut order: Vec<usize> = (0..curve.x.len()).collect();
        order.sort_by(|&a, &b| curve.x[a].total_cmp(&curve.x[b]));
        let pts: Vec<(f64, f64)> = order
            .iter()
            .map(|&i| (f.px(curve.x[i]), f.py(curve.y[i])))
            .collect();
        let s = curve.style.stroke(&c, curve.color, 2.8);
        c.polyline(&pts, &s);
        obstacles.push_polyline(pts, 1.0);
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
    draw_annotations(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta.annotations,
        theme.font,
        false,
    );
    draw_header_above(&mut c, &pad, &f, &spec.meta, 0.042);

    let items: Vec<RichLegendItem> = spec
        .curves
        .iter()
        .map(|cv| RichLegendItem {
            label: cv.label.clone(),
            fill: None,
            band_lines: None,
            line: Some((cv.color, 2.6, cv.style)),
            marker: None,
            marker_edge: None,
        })
        .collect();
    let placed = place_legend(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta,
        f.top,
        spec.legend_pos,
        &items,
        0.033,
        16.0,
        &obstacles,
    );

    if let Some(bf) = &spec.best_fit_label {
        let cx = 0.5 * (f.x0 + f.x1);
        let y_bf = match placed {
            Some((LegendPos::TopCenter, rect)) => rect.3 + 22.0,
            _ => f.top + 30.0,
        };
        Latex::new(bf, pix(cx), pix(y_bf), 0.038, theme.font, 22).draw(&mut c, &pad);
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_nll_scan_with_cl_lines() {
        let json = r##"{
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "best_fit_label": "#hat{#mu} = 1.04^{+0.18}_{-0.16}",
            "curves": [
                {"label": "Observed (stat + syst)", "x": [0.6, 0.8, 1.0, 1.2, 1.4], "y": [6.4, 1.9, 0.0, 1.1, 4.8]},
                {"label": "Observed (stat only)", "x": [0.6, 0.8, 1.0, 1.2, 1.4], "y": [9.0, 2.8, 0.0, 1.8, 7.2], "style": "dashed"}
            ]
        }"##;
        let spec = NllSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("68% CL") && svg.contains("95% CL"));
    }

    #[test]
    fn supports_auto_legend_annotations_and_ref_lines() {
        let json = r##"{
            "legend_pos": "auto",
            "legend_alpha": 0.8,
            "vlines": [{"x": 1.0, "label": "SM", "color": "seagreen"}],
            "annotations": [{"text": "Global min", "x": 1.0, "y": 0.6, "color": "crimson"}],
            "curves": [
                {"label": "Total", "x": [0.6, 0.8, 1.0, 1.2, 1.4], "y": [6.4, 1.9, 0.0, 1.1, 4.8]}
            ]
        }"##;
        let spec = NllSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Global min") && svg.contains("SM"));
    }
}
