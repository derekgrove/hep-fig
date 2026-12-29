//! 1D profile-likelihood (NLL) scan figure (`hep-fig nll`).
//!
//! Plots `-2 Delta ln L` versus a parameter of interest for one or more curves (e.g. observed,
//! expected, stat-only), with 68% CL (`y = 1.0`) and 95% CL (`y = 3.84`) reference lines and
//! optional best-fit interval annotation.

use std::path::Path;

use crate::files;
use crate::json::{self, Fields as _};
use crate::render::Color;

use super::binning::extent;
use super::sheet::{page, Sheet};
use super::{
    draw_header_above, json_f64_vec, rising_order, Canvas, LegendObstacles, LegendPos, LineStyle,
    Meta, RichLegendItem, H, W,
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

/// Default line styles cycled for curves that omit an explicit style.
const STYLES: [LineStyle; 4] = [
    LineStyle::Solid,
    LineStyle::Dashed,
    LineStyle::Dotted,
    LineStyle::DashDot,
];

impl NllSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v = json::parse(text)?;
        let meta = Meta::from_json(&v, "#mu", "#minus2 #Delta ln L", false);
        let items = v.array_at("curves").ok_or("missing \"curves\" array")?;
        if items.is_empty() {
            return Err("\"curves\" must contain at least one curve".into());
        }
        let mut curves = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            let label = item.str_at("label").unwrap_or("Scan").to_string();
            let x = json_f64_vec(item, "x")?;
            let y = json_f64_vec(item, "y")?;
            if x.len() < 2 || x.len() != y.len() {
                return Err(format!(
                    "curve \"{label}\": x and y must have equal length >= 2"
                ));
            }
            // Start with black for the first curve, then cycle the theme palette.
            let color = if i == 0 && item.get("color").is_none() {
                Color::BLACK
            } else {
                let index = i.saturating_sub(1);
                meta.theme.parse_color(item.str_at("color"), index)
            };
            let style = LineStyle::parse(item.str_at("style"), STYLES[i % STYLES.len()]);
            curves.push(NllCurve {
                label,
                x,
                y,
                color,
                style,
            });
        }
        Ok(NllSpec {
            meta,
            curves,
            show_cl_lines: v.bool_at("show_cl_lines").unwrap_or(true),
            best_fit_label: v.str_at("best_fit_label").map(String::from),
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::TopCenter),
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        files::read(path, Self::from_json)
    }
}

/// Render a 1D profile-likelihood scan figure.
pub fn draw(spec: &NllSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let (canvas, rect) = page(meta, (W, H));
    let (xmin, xmax) = meta.x_range.unwrap_or_else(|| {
        extent(spec.curves.iter().flat_map(|c| c.x.iter().copied()), false).unwrap_or((0.0, 1.0))
    });
    let (ymin, ymax) = meta.y_range.unwrap_or_else(|| {
        let values = spec.curves.iter().flat_map(|c| c.y.iter().copied());
        let highest = extent(values, false).map_or(0.0, |(_, hi)| hi);
        let least = if spec.show_cl_lines { 6.5 } else { 1.0 };
        (0.0, highest.min(10.0).max(least))
    });
    let frame = rect.frame(0.14, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);
    let mut fig = Sheet::with_frame(canvas, rect, meta, frame);
    fig.obstacles = LegendObstacles::with_prefer(&[
        LegendPos::TopCenter,
        LegendPos::TopRight,
        LegendPos::TopLeft,
        LegendPos::BottomRight,
        LegendPos::BottomLeft,
    ]);
    fig.axes(true, meta.grid);

    fig.begin_clip();
    if spec.show_cl_lines {
        for (level, name) in [(1.0, "68% CL"), (3.841, "95% CL")] {
            let f = fig.frame;
            if level > f.ymin && level < f.ymax {
                fig.level(level, (Color(0.45, 0.45, 0.45), 1.6, LineStyle::Dashed));
                let (x, y) = (f.x1 - 24.0, fig.py(level) - 7.0);
                fig.text(name, x, y, 0.030, 31)
                    .color(Color(0.35, 0.35, 0.35))
                    .draw(&mut fig.canvas, &fig.pad);
            }
        }
    }
    fig.ref_lines(&meta.vlines, &meta.hlines);
    for c in &spec.curves {
        let order = rising_order(&c.x);
        let pixels = order.iter().map(|&i| fig.at(c.x[i], c.y[i])).collect();
        fig.curve(pixels, (c.color, 2.8, c.style), 1.0);
    }
    fig.finish_frame();
    draw_header_above(&mut fig.canvas, &fig.pad, &fig.frame, meta, 0.042);

    let rows: Vec<RichLegendItem> = spec
        .curves
        .iter()
        .map(|c| RichLegendItem {
            line: Some((c.color, 2.6, c.style)),
            ..RichLegendItem::text(&c.label)
        })
        .collect();
    let f = fig.frame;
    let placed = fig.legend(f.top, spec.legend_pos, &rows, 0.033, 16.0);
    if let Some(label) = &spec.best_fit_label {
        let y = match placed {
            Some((LegendPos::TopCenter, legend)) => legend.3 + 22.0,
            _ => f.top + 30.0,
        };
        fig.text(label, 0.5 * (f.x0 + f.x1), y, 0.038, 22)
            .draw(&mut fig.canvas, &fig.pad);
    }
    Ok(fig.canvas)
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
