//! 1D continuous-axis histogram overlay & systematic shape comparison (`hep-fig overlay`).
//!
//! Draws stepped histograms with optional translucent uncertainty bands, optional unit-area
//! normalization, and an optional lower ratio panel comparing each series against a reference.

use std::path::Path;

use serde_json::Value;

use crate::json::Fields;
use crate::render::pad::Frame;
use crate::render::{Canvas, Color, Stroke};

use super::binning::rising;
use super::sheet::{title_tops_header, LowerAxes, LowerPad, Margins, Sheet};
use super::{
    json_f64_vec, json_opt_f64_vec, load_spec, LegendPos, LineStyle, Meta, RichLegendItem, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig overlay <spec.json> --out <file>",
  "fields": {
    "edges": "number[] — strictly increasing bin edges (length N + 1)",
    "series": [{
      "label": "string — legend label (ROOT TLatex supported)",
      "values": "number[] — bin contents (length N)",
      "errors": "number[] (optional) — per-bin symmetric uncertainties",
      "color": "#RRGGBB, named colour, or C0..C9 (optional; defaults to theme palette)",
      "style": "solid | dashed | dotted | dashdot (default: solid)",
      "fill_alpha": "number 0..1 (optional; translucent band or fill opacity)"
    }],
    "normalize": "bool (default: false) — scale each series to unit sum for shape comparison",
    "ratio": "bool (default: true when >= 2 series) — draw lower ratio pad",
    "ratio_ref": "integer (default: 0) — index of reference series in ratio denominator",
    "ratio_title": "string (default: Ratio)",
    "ratio_range": "[min, max] (optional)",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "top-right (default) | auto | top-left | bottom-right | bottom-left | top-center | none",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "legend_entries": "[{label, fill, fill_alpha, band_lines, line, style, line_width, marker, marker_size, marker_edge_color}]",
    "x_title": "string", "y_title": "string", "title": "string", "log_x": "bool", "log_y": "bool",
    "x_range": "[min, max]", "y_range": "[min, max]",
    "grid": "bool", "grid_x": "bool", "grid_y": "bool", "minor_grid": "bool",
    "grid_style": "dotted | dashed | solid | dashdot", "grid_color": "colour", "grid_width": "number", "grid_alpha": "number 0..1",
    "experiment": "cms | atlas | lhcb | alice | dune | none",
    "status": "string (e.g. Preliminary, Simulation, '')",
    "label_loc": "0..5 or above | top-left | top-right | atlas",
    "cms_label": "string", "lumi_label": "string", "extra_lines": "string[]",
    "width": "number 400..2400 (default: 900)", "height": "number 320..2000 (default: 780 with ratio, 700 without)"
  }
}"##;

#[derive(Debug, Clone)]
pub struct OverlaySeries {
    pub label: String,
    pub values: Vec<f64>,
    pub errors: Option<Vec<f64>>,
    pub color: Color,
    pub style: LineStyle,
    pub fill_alpha: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct OverlaySpec {
    pub meta: Meta,
    pub edges: Vec<f64>,
    pub series: Vec<OverlaySeries>,
    pub normalize: bool,
    pub ratio: bool,
    pub ratio_ref: usize,
    pub ratio_title: String,
    pub ratio_range: Option<(f64, f64)>,
    pub legend_pos: LegendPos,
}

/// Opacity of an uncertainty band whose series does not set one.
const BAND_ALPHA: f64 = 0.20;

impl OverlaySeries {
    /// Reads `series[i]` with `n` bins.
    fn from_json(item: &Value, i: usize, n: usize, meta: &Meta) -> Result<Self, String> {
        let check = |what: &str, numbers: &[f64]| match numbers.len() {
            len if len == n => Ok(()),
            len => Err(format!("series[{i}].{what} has length {len}, expected {n}")),
        };
        let values = json_f64_vec(item, "values")?;
        check("values", &values)?;
        let errors = json_opt_f64_vec(item, "errors")?;
        if let Some(errors) = &errors {
            check("errors", errors)?;
        }
        Ok(Self {
            label: item.str_at("label").unwrap_or("Series").to_string(),
            values,
            errors,
            color: meta.theme.parse_color(item.str_at("color"), i),
            style: LineStyle::parse(item.str_at("style"), LineStyle::Solid),
            fill_alpha: item.alpha_at("fill_alpha"),
        })
    }

    /// Opacity of the band, or of the filled bins if there are no errors.
    fn fill_opacity(&self) -> f64 {
        let default = if self.errors.is_some() {
            BAND_ALPHA
        } else {
            0.0
        };
        self.fill_alpha.unwrap_or(default)
    }

    fn legend_item(&self) -> RichLegendItem {
        let alpha = self.fill_opacity();
        RichLegendItem {
            fill: (self.errors.is_some() || alpha > 0.0).then_some((self.color, alpha)),
            line: Some((self.color, 2.4, self.style)),
            ..RichLegendItem::text(&self.label)
        }
    }

    /// The contents and errors to draw: with `normalize`, for a sum of one.
    fn contents(&self, normalize: bool) -> Contents {
        let sum: f64 = self.values.iter().filter(|v| v.is_finite()).sum();
        let k = if normalize && sum > 0.0 {
            1.0 / sum
        } else {
            1.0
        };
        let scale = |numbers: &Vec<f64>| numbers.iter().map(|v| v * k).collect();
        Contents {
            values: scale(&self.values),
            errors: self.errors.as_ref().map(scale),
        }
    }
}

struct Contents {
    values: Vec<f64>,
    errors: Option<Vec<f64>>,
}

impl Contents {
    fn error(&self, bin: usize) -> f64 {
        self.errors.as_ref().map_or(0.0, |errors| errors[bin])
    }
}

impl OverlaySpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let normalize = v.bool_at("normalize").unwrap_or(false);
        let default_y = if normalize {
            "Normalized events"
        } else {
            "Events"
        };
        let meta = Meta::from_json(&v, "Observable", default_y, false);
        let edges = json_f64_vec(&v, "edges")?;
        if edges.len() < 2 {
            return Err("\"edges\" must have at least 2 entries".into());
        }
        if !rising(&edges) {
            return Err("\"edges\" must be strictly increasing".into());
        }
        let items = v.array_at("series").ok_or("missing array \"series\"")?;
        if items.is_empty() {
            return Err("\"series\" cannot be empty".into());
        }
        let series = items
            .iter()
            .enumerate()
            .map(|(i, item)| OverlaySeries::from_json(item, i, edges.len() - 1, &meta))
            .collect::<Result<Vec<_>, _>>()?;
        let ratio = series.len() >= 2 && v.bool_at("ratio").unwrap_or(true);
        let ratio_ref = v.get("ratio_ref").and_then(Value::as_u64).unwrap_or(0) as usize;
        if ratio && ratio_ref >= series.len() {
            return Err(format!(
                "ratio_ref {ratio_ref} out of range (0..{})",
                series.len()
            ));
        }
        Ok(OverlaySpec {
            meta,
            edges,
            series,
            normalize,
            ratio,
            ratio_ref,
            ratio_title: v.str_at("ratio_title").unwrap_or("Ratio").to_string(),
            ratio_range: v.range_at("ratio_range"),
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::TopRight),
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        load_spec(path, Self::from_json)
    }

    /// The y range with all contents and errors in it, and room above them for the labels and the legend.
    fn y_range(&self, contents: &[Contents]) -> (f64, f64) {
        let mut highest = f64::NEG_INFINITY;
        let mut lowest = f64::INFINITY;
        for series in contents {
            for (bin, &v) in series.values.iter().enumerate() {
                if v.is_finite() {
                    highest = highest.max(v + series.error(bin));
                    if v > 0.0 {
                        lowest = lowest.min((v - series.error(bin)).max(v * 0.5));
                    }
                }
            }
        }
        if !highest.is_finite() || highest <= 0.0 {
            highest = 1.0;
        }
        let inside = self.meta.theme.label_loc.is_inside();
        if !self.meta.log_y {
            return (0.0, highest * if inside { 1.48 } else { 1.38 });
        }
        let low = if lowest.is_finite() && lowest > 0.0 {
            10f64.powf((lowest * 0.4).log10().floor())
        } else {
            1e-3 * highest
        };
        (low, highest * if inside { 35.0 } else { 20.0 })
    }

    /// The range of the ratio axis: around one, with all ratios and their errors in it.
    fn auto_ratio_range(&self, contents: &[Contents]) -> (f64, f64) {
        let reference = &contents[self.ratio_ref];
        let mut farthest: f64 = 0.12;
        for (i, series) in contents.iter().enumerate() {
            for (bin, &v) in series.values.iter().enumerate() {
                let base = reference.values[bin];
                if base > 0.0 && v.is_finite() {
                    let ratio = v / base;
                    let mut error = series.error(bin) / base;
                    if i == self.ratio_ref {
                        error = error.abs();
                    }
                    farthest = farthest
                        .max(1.0 - (ratio - error))
                        .max((ratio + error) - 1.0);
                }
            }
        }
        let room = (farthest * 1.25).clamp(0.15, 0.95);
        ((1.0 - room).max(0.0), 1.0 + room)
    }
}

/// Render a 1D histogram overlay with optional lower ratio pad.
pub fn draw(spec: &OverlaySpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let contents: Vec<Contents> = spec
        .series
        .iter()
        .map(|series| series.contents(spec.normalize))
        .collect();
    let edges = &spec.edges;
    let x_range = meta.x_range.unwrap_or((edges[0], edges[edges.len() - 1]));
    let y_range = meta.y_range.unwrap_or_else(|| spec.y_range(&contents));
    let (height, bottom) = if spec.ratio {
        (780.0, 0.34)
    } else {
        (700.0, 0.13)
    };
    let margins = Margins {
        left: 0.14,
        right: 0.04,
        bottom,
        top: if title_tops_header(meta) { 0.135 } else { 0.08 },
    };
    let mut s = Sheet::new(meta, (W, height), margins, x_range, y_range);
    s.axes(!spec.ratio, meta.grid);
    s.begin_clip();
    s.ref_lines(&meta.vlines, &meta.hlines);

    let columns = columns(&s.f, edges);
    let floor = s.floor();
    // 1. Uncertainty bands, or filled bins for series without errors
    for (series, contents) in spec.series.iter().zip(&contents) {
        let alpha = series.fill_opacity();
        if alpha <= 0.0 {
            continue;
        }
        for (bin, &(x0, x1)) in columns.iter().enumerate() {
            let v = contents.values[bin];
            let error = contents.error(bin);
            let (low, bottom, weight) = if contents.errors.is_some() {
                let low = (v - error).max(floor);
                (low, s.y_above_floor(low), 0.7)
            } else {
                (floor, s.f.bottom, 0.65)
            };
            let high = (v + error).max(floor);
            if high > low {
                let top = s.y_above_floor(high);
                s.c.root_box(x0, top, x1, bottom, series.color, alpha);
                s.obstacles.push_rect(x0, top, x1, bottom, weight);
            }
        }
    }
    // 2. Outlines
    for (series, contents) in spec.series.iter().zip(&contents) {
        let mut outline = Vec::with_capacity(2 * columns.len());
        for (&v, &(x0, x1)) in contents.values.iter().zip(&columns) {
            let y = if s.f.logy {
                s.y_above_floor(v)
            } else {
                s.f.py(v)
            };
            outline.extend([(x0, y), (x1, y)]);
            if v > floor {
                s.obstacles.push_rect(x0, y, x1, s.f.bottom, 0.15);
            }
        }
        let pen = series.style.stroke(&s.c, series.color, 2.4);
        s.c.polyline(&outline, &pen);
        s.obstacles.push_polyline(outline, 1.0);
    }
    s.end_clip();

    let header_bottom = s.header();
    s.title();
    let items: Vec<RichLegendItem> = spec.series.iter().map(OverlaySeries::legend_item).collect();
    s.legend(header_bottom, spec.legend_pos, &items, 0.032, 18.0);
    if spec.ratio {
        draw_ratios(&mut s, spec, &contents, &columns);
    }
    Ok(s.c)
}

/// The left and right pixel of every bin.
fn columns(f: &Frame, edges: &[f64]) -> Vec<(f64, f64)> {
    let x = |edge: f64| f.px(f.ux(edge));
    edges.windows(2).map(|w| (x(w[0]), x(w[1]))).collect()
}

/// The lower pad with every series divided by the reference.
fn draw_ratios(s: &mut Sheet, spec: &OverlaySpec, contents: &[Contents], columns: &[(f64, f64)]) {
    let (theme, reference) = (s.meta.theme, &contents[spec.ratio_ref]);
    let range = spec
        .ratio_range
        .unwrap_or_else(|| spec.auto_ratio_range(contents));
    let pad = LowerPad::new(s, range);
    let f = pad.f;
    pad.grid(s);
    pad.axes(
        s,
        LowerAxes {
            y_label_size: 0.034,
            y_tick_size: theme.y_tick_size * 0.9,
            x_grid: false,
        },
    );
    pad.begin_clip(s);
    pad.vlines(s);

    // the reference's own relative uncertainty
    for (bin, &(x0, x1)) in columns.iter().enumerate() {
        let (base, error) = (reference.values[bin], reference.error(bin));
        if base > 0.0 && error > 0.0 {
            let relative = error / base;
            let (top, bottom) = (f.py(1.0 + relative), f.py(1.0 - relative));
            let color = spec.series[spec.ratio_ref].color;
            s.c.root_box(x0, top, x1, bottom, color, 0.22);
        }
    }
    let unity = LineStyle::Dashed.stroke(&s.c, Color(0.35, 0.35, 0.35), 1.4);
    s.c.line(f.x0, f.py(1.0), f.x1, f.py(1.0), &unity);

    for (i, (series, contents)) in spec.series.iter().zip(contents).enumerate() {
        if i == spec.ratio_ref {
            continue;
        }
        let pen = series.style.stroke(&s.c, series.color, 2.2);
        let bar = Stroke::solid(series.color, 1.4 * s.c.line_unit());
        // the outline breaks where there is no ratio
        let mut outline = Vec::new();
        for (bin, &(x0, x1)) in columns.iter().enumerate() {
            let (v, base) = (contents.values[bin], reference.values[bin]);
            if !(base > 0.0 && v.is_finite()) {
                s.c.polyline(&outline, &pen);
                outline.clear();
                continue;
            }
            let ratio = v / base;
            outline.extend([(x0, f.py(ratio)), (x1, f.py(ratio))]);
            let error = contents.error(bin);
            if error > 0.0 {
                let (x, error) = (0.5 * (x0 + x1), error / base);
                s.c.line(x, f.py(ratio - error), x, f.py(ratio + error), &bar);
            }
        }
        s.c.polyline(&outline, &pen);
    }
    pad.end_clip(s, theme.x_tick_size, theme.y_tick_size * 0.9);

    let (w, h) = (s.pad_rect.w, s.pad_rect.h);
    let x_title_y = f.bottom + 54.0 * (h / 780.0).clamp(0.75, 1.15);
    let title_x = f.x0 - 82.0 * (w / W).clamp(0.75, 1.15);
    pad.titles(
        s,
        x_title_y.min(h - 14.0),
        &spec.ratio_title,
        title_x.max(18.0),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_overlay_with_ratio_pad() {
        let json = r#"{
            "edges": [0, 50, 100, 150, 200],
            "x_title": "Leading jet p_{T} [GeV]",
            "y_title": "Normalized events",
            "normalize": true,
            "series": [
                {"label": "Nominal", "values": [100, 240, 130, 50], "errors": [10, 15, 11, 7]},
                {"label": "JES up", "values": [88, 228, 145, 62], "style": "dashed"},
                {"label": "JES down", "values": [114, 248, 118, 41], "style": "dotted"}
            ]
        }"#;
        let spec = OverlaySpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Nominal") && svg.contains("JES up"));
    }

    #[test]
    fn auto_legend_dodges_right_peak_with_vlines_and_annotations() {
        let json = r#"{
            "experiment": "none",
            "edges": [0, 50, 100, 150, 200],
            "y_range": [0.0, 260.0],
            "legend_pos": "auto",
            "legend_alpha": 0.82,
            "vlines": [{"x": 100, "label": "Cut", "color": "crimson"}],
            "annotations": [{"text": "High pT tail", "x": 160, "y": 180, "color": "navy"}],
            "series": [
                {"label": "Nominal", "values": [10, 20, 190, 240], "errors": [3, 4, 14, 15]},
                {"label": "Alt", "values": [12, 18, 175, 225], "style": "dashed"}
            ]
        }"#;
        let spec = OverlaySpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Cut") && svg.contains("High pT tail"));
        let tag_pos = svg.find("Nominal").unwrap();
        let snippet = &svg[tag_pos.saturating_sub(140)..tag_pos];
        let x_val: f64 = snippet
            .rsplit("x=\"")
            .next()
            .and_then(|s| s.split('"').next())
            .and_then(|s| s.parse().ok())
            .unwrap();
        assert!(
            x_val < 450.0,
            "expected auto-legend on left away from right peak, got x={x_val}"
        );
    }

    #[test]
    fn honors_custom_width_height_and_experiment_theme_on_both_pads() {
        let json = r#"{
            "experiment": "atlas",
            "status": "Internal",
            "title": "ATLAS Shape Comparison",
            "width": 1100,
            "height": 620,
            "edges": [0, 50, 100, 150, 200],
            "x_title": "p_{T} [GeV]",
            "y_title": "Events",
            "ratio_title": "Alt / Nom",
            "series": [
                {"label": "Nominal", "values": [100, 200, 150, 80], "errors": [10, 14, 12, 9]},
                {"label": "Var", "values": [95, 210, 142, 86], "style": "dashed"}
            ]
        }"#;
        let spec = OverlaySpec::from_json(json).unwrap();
        let canvas = draw(&spec).unwrap();
        assert!((canvas.width() - 1100.0).abs() < 1e-6 && (canvas.height() - 620.0).abs() < 1e-6);
        let svg = canvas.svg();
        assert!(!svg.contains("NaN"));
        assert!(
            svg.contains("ATLAS")
                && svg.contains("ATLAS Shape Comparison")
                && svg.contains("Alt / Nom")
        );
        // ATLAS default grid is false -> neither main nor ratio pad should emit dotted grid lines
        assert!(!svg.contains("stroke=\"#bfbfbf\""));

        // LHCb serif font should apply to both pads (including ratio_title)
        let lhcb = json.replace("\"atlas\"", "\"lhcb\"");
        let svg_l = draw(&OverlaySpec::from_json(&lhcb).unwrap()).unwrap().svg();
        assert!(svg_l.contains("TeX Gyre Termes") && svg_l.contains("LHCb"));
    }
}
