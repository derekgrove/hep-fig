//! ROC / classifier performance curves (`hep-fig roc`).
//!
//! Plots signal efficiency against background efficiency (or background rejection `1 / ε_B`) on a
//! logarithmic y-axis, with automatic trapezoidal AUC calculation in the legend, optional random
//! classifier reference diagonal, and labelled working-point markers.

use std::path::Path;

use serde_json::Value;

use crate::files;
use crate::json::{self, Fields as _};
use crate::render::Color;

use super::binning::extent;
use super::sheet::{Margins, Marker, Sheet};
use super::{
    json_f64_vec, parse_marker, Canvas, LegendObstacles, LegendPos, LineStyle, Meta,
    RichLegendItem, Theme, H, W,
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
        let v = json::parse(text)?;
        let rejection = v.bool_at("rejection").unwrap_or(false);
        let (y_title, legend_pos) = if rejection {
            (
                "Background rejection (1 / #varepsilon_{B})",
                LegendPos::TopRight,
            )
        } else {
            ("Background efficiency #varepsilon_{B}", LegendPos::TopLeft)
        };
        let meta = Meta::from_json(&v, "Signal efficiency #varepsilon_{S}", y_title, true);
        let items = v.array_at("curves").ok_or("missing array \"curves\"")?;
        if items.is_empty() {
            return Err("\"curves\" cannot be empty".into());
        }
        let mut curves = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            let sig_eff = json_f64_vec(item, "sig_eff")?;
            let bkg_eff = json_f64_vec(item, "bkg_eff")?;
            if sig_eff.len() < 2 || sig_eff.len() != bkg_eff.len() {
                return Err(format!(
                    "curves[{i}] requires matching \"sig_eff\" and \"bkg_eff\" (>= 2 points)"
                ));
            }
            curves.push(RocCurve {
                label: item.str_at("label").unwrap_or("Classifier").to_string(),
                sig_eff,
                bkg_eff,
                color: meta.theme.parse_color(item.str_at("color"), i),
                style: LineStyle::parse(item.str_at("style"), LineStyle::Solid),
                working_points: item
                    .array_at("working_points")
                    .into_iter()
                    .flatten()
                    .filter_map(|wp| WorkingPoint::from_json(wp, meta.theme))
                    .collect(),
            });
        }
        Ok(RocSpec {
            meta,
            curves,
            rejection,
            show_auc: v.bool_at("show_auc").unwrap_or(true),
            show_random: v.bool_at("show_random").unwrap_or(true),
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), legend_pos),
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        files::read(path, Self::from_json)
    }

    /// Transforms a background efficiency value according to the active y-axis mode.
    fn y_of(&self, bkg_eff: f64) -> f64 {
        if self.rejection {
            1.0 / bkg_eff
        } else {
            bkg_eff
        }
    }

    /// Computes the y-axis range (whole decades on log-y, or `[0, 1]` on linear-y).
    fn y_range(&self) -> (f64, f64) {
        let values = self.curves.iter().flat_map(|c| &c.bkg_eff);
        let shown = values.filter(|&&b| b > 0.0).map(|&b| self.y_of(b));
        let (lo, hi) = extent(shown, false).unwrap_or((0.1, 10.0));
        if self.rejection {
            (1.0, 10f64.powf((hi.max(10.0) * 2.5).log10().ceil()))
        } else if self.meta.log_y {
            (10f64.powf(lo.clamp(1e-5, 0.1).log10().floor()), 1.0)
        } else {
            (0.0, 1.0)
        }
    }
}

impl WorkingPoint {
    /// Parses a working-point marker, returning `None` if either efficiency is missing.
    fn from_json(v: &Value, theme: Theme) -> Option<Self> {
        Some(WorkingPoint {
            label: v.string_at("label"),
            sig_eff: v.f64_at("sig_eff")?,
            bkg_eff: v.f64_at("bkg_eff")?,
            marker: parse_marker(v.get("marker"), Some(20)).unwrap_or(20),
            marker_size: v.clamped_at("marker_size", 1.45, 0.2, 4.0),
            marker_edge_color: v.color_at("marker_edge_color", theme),
            clip_markers: v.bool_at("clip_markers"),
        })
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
    if pts.first().is_none_or(|p| p.0 > 0.0) {
        pts.insert(0, (0.0, 0.0));
    }
    if pts.last().is_none_or(|p| p.0 < 1.0) {
        pts.push((1.0, 1.0));
    }
    pts.windows(2)
        .map(|w| 0.5 * ((1.0 - w[0].1) + (1.0 - w[1].1)) * (w[1].0 - w[0].0))
        .sum::<f64>()
        .clamp(0.0, 1.0)
}

/// Draws a working-point marker and places its label on whichever side has more room.
fn draw_working_point(fig: &mut Sheet, wp: &WorkingPoint, y: f64, color: Color) {
    let marker = Marker {
        style: wp.marker,
        size: wp.marker_size,
        color,
        edge: wp.marker_edge_color,
        clip: wp.clip_markers.unwrap_or(fig.meta.clip_markers),
    };
    let (px, py) = fig.at(wp.sig_eff, y);
    fig.obstacles.push_point(px, py, 1.2);
    fig.marker((wp.sig_eff, y), marker);
    if wp.label.is_empty() {
        return;
    }
    let width = fig.text_width(&wp.label, 0.028);
    let (x, y, align, left) = if px + 10.0 + width < fig.frame.x1 - 10.0 {
        (px + 10.0, py + 4.0, 12, px + 10.0)
    } else {
        (px - 10.0, py + 14.0, 32, px - 10.0 - width)
    };
    fig.text(&wp.label, x, y, 0.028, align)
        .color(color)
        .draw(&mut fig.canvas, &fig.pad);
    fig.obstacles
        .push_rect(left, y - 10.0, left + width, y + 10.0, 0.9);
}

/// Render ROC / classifier performance curves.
pub fn draw(spec: &RocSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let margins = Margins {
        left: 0.14,
        right: 0.04,
        bottom: 0.13,
        top: 0.08,
    };
    let x_range = meta.x_range.unwrap_or((0.0, 1.0));
    let y_range = meta.y_range.unwrap_or_else(|| spec.y_range());
    let mut fig = Sheet::new(meta, (W, H), margins, x_range, y_range);
    fig.obstacles = LegendObstacles::with_prefer(&if spec.rejection {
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
    });
    fig.axes(true, meta.grid);

    fig.begin_clip();
    fig.ref_lines(&meta.vlines, &meta.hlines);
    // Random-classifier diagonal where signal efficiency equals background efficiency.
    let random_line = (Color(0.55, 0.55, 0.55), 1.6, LineStyle::Dashed);
    if spec.show_random {
        let f = fig.frame;
        let start = f.xmin.max(1e-4);
        let pixels = (1..=200)
            .map(|i| {
                let eff = start + (f.xmax - start) * i as f64 / 200.0;
                fig.at(eff, spec.y_of(eff).max(f.ymin * 0.5))
            })
            .collect();
        fig.curve(pixels, random_line, 0.65);
    }
    for c in &spec.curves {
        let points = c.sig_eff.iter().zip(&c.bkg_eff).filter(|(_, &b)| b > 0.0);
        let pixels = points.map(|(&s, &b)| fig.at(s, spec.y_of(b))).collect();
        fig.curve(pixels, (c.color, 2.6, c.style), 1.0);
        for wp in c.working_points.iter().filter(|wp| wp.bkg_eff > 0.0) {
            draw_working_point(&mut fig, wp, spec.y_of(wp.bkg_eff), c.color);
        }
    }
    fig.finish_frame();
    let header_bottom = fig.header();

    let mut rows: Vec<RichLegendItem> = Vec::with_capacity(spec.curves.len() + 1);
    for c in &spec.curves {
        let label = if spec.show_auc {
            let auc = trapezoidal_auc(&c.sig_eff, &c.bkg_eff);
            format!("{}  (AUC = {auc:.3})", c.label)
        } else {
            c.label.clone()
        };
        rows.push(RichLegendItem {
            line: Some((c.color, 2.6, c.style)),
            ..RichLegendItem::text(&label)
        });
    }
    if spec.show_random {
        rows.push(RichLegendItem {
            line: Some(random_line),
            ..RichLegendItem::text("Random classifier")
        });
    }
    fig.legend(header_bottom, spec.legend_pos, &rows, 0.032, 18.0);
    Ok(fig.canvas)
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
