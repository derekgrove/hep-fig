//! Data spectrum / nuclear modification factor R_AA with stat bars and syst boxes (`hep-fig spectrum`).
//!
//! Draws measured data points with vertical statistical error bars AND open/translucent rectangular
//! systematic uncertainty boxes (the canonical ALICE heavy-ion and ATLAS/CMS unfolded differential
//! cross-section representation), optional theory prediction bands, horizontal reference line, and
//! optional global normalization uncertainty box pinned to the reference line.

use std::path::Path;

use serde_json::Value;

use crate::json::Fields;
use crate::render::{Canvas, Color, Stroke};

use super::sheet::{Margins, MarkerLook, Sheet};
use super::{
    json_f64_vec, json_opt_f64_vec, load_spec, parse_marker, LegendObstacles, LegendPos, LineStyle,
    Meta, RichLegendItem, Theme, H, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig spectrum <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] --out <file>",
  "fields": {
    "series": [{
      "label": "string — legend label",
      "x": "number[] — x positions",
      "y": "number[] — measured y values",
      "stat": "number[] (optional) — symmetric statistical uncertainties",
      "stat_lo": "number[] (optional)", "stat_hi": "number[] (optional)",
      "syst": "number[] (optional) — symmetric systematic uncertainties (drawn as boxes)",
      "syst_lo": "number[] (optional)", "syst_hi": "number[] (optional)",
      "box_width": "number (optional) — systematic box width in x units (auto if omitted)",
      "color": "#RRGGBB, named colour, or C0..C9 (optional)",
      "marker": "circle (o) | square (s) | triangle (^) | ... | ROOT code (default: 20, 21, 22, 24, ...)",
      "marker_size": "number (default: 1.25)",
      "marker_edge_color": "colour (optional contrasting outline around filled markers)",
      "clip_markers": "bool (optional override of top-level clip_markers)"
    }],
    "theory": [{
      "label": "string — theory curve legend label",
      "x": "number[]", "y": "number[]",
      "err_lo": "number[] (optional)", "err_hi": "number[] (optional)",
      "color": "#RRGGBB, named colour, or C0..C9 (optional)",
      "style": "solid | dashed | dotted | dashdot (default: solid)",
      "fill_alpha": "number 0..1 (default: 0.22)"
    }],
    "ref_line": "number (optional) — horizontal guide line (e.g. 1.0 for R_{AA})",
    "norm_err": "number (optional) — global normalization uncertainty box pinned at ref_line",
    "norm_label": "string (optional) — legend entry for global normalization box",
    "clip_markers": "bool (default: true) — set false to keep frame-boundary markers unclipped",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "bottom-right (default) | auto | top-right | top-left | bottom-left | top-center | none",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "experiment": "cms | atlas | lhcb | alice | dune | none",
    "status": "string (e.g. Preliminary, Performance, Simulation)",
    "label_loc": "0..5 or above | top-left | top-right | atlas",
    "extra_lines": "string[] (optional annotations stacked under experiment label)",
    "x_title": "string", "y_title": "string", "log_x": "bool", "log_y": "bool",
    "x_range": "[min, max]", "y_range": "[min, max]", "lumi_label": "string"
  }
}"##;

const MARKERS: [i32; 6] = [20, 21, 22, 24, 25, 33];

#[derive(Debug, Clone)]
pub struct SpectrumSeries {
    pub label: String,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub stat_lo: Vec<f64>,
    pub stat_hi: Vec<f64>,
    pub syst_lo: Vec<f64>,
    pub syst_hi: Vec<f64>,
    pub box_width: Option<f64>,
    pub color: Color,
    pub marker: i32,
    pub marker_size: f64,
    pub marker_edge_color: Option<Color>,
    pub clip_markers: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct TheoryCurve {
    pub label: String,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub err_lo: Option<Vec<f64>>,
    pub err_hi: Option<Vec<f64>>,
    pub color: Color,
    pub style: LineStyle,
    pub fill_alpha: f64,
}

#[derive(Debug, Clone)]
pub struct SpectrumSpec {
    pub meta: Meta,
    pub series: Vec<SpectrumSeries>,
    pub theory: Vec<TheoryCurve>,
    pub ref_line: Option<f64>,
    pub norm_err: Option<f64>,
    pub norm_label: String,
    pub legend_pos: LegendPos,
}

/// Colour of the box for the global normalization uncertainty.
const NORM_COLOR: Color = Color(0.65, 0.65, 0.65);

impl SpectrumSeries {
    /// Reads `series[i]`.
    fn from_json(item: &Value, i: usize, theme: Theme) -> Result<Self, String> {
        let x = json_f64_vec(item, "x")?;
        let y = json_f64_vec(item, "y")?;
        if x.is_empty() || x.len() != y.len() {
            return Err(format!(
                "series[{i}] requires non-empty equal-length \"x\" and \"y\""
            ));
        }
        let uncertainties = |both: &str, low: &str, high: &str| {
            let both = json_opt_f64_vec(item, both)?.unwrap_or_else(|| vec![0.0; x.len()]);
            let low = json_opt_f64_vec(item, low)?.unwrap_or_else(|| both.clone());
            let high = json_opt_f64_vec(item, high)?.unwrap_or(both);
            Ok::<_, String>((low, high))
        };
        let (stat_lo, stat_hi) = uncertainties("stat", "stat_lo", "stat_hi")?;
        let (syst_lo, syst_hi) = uncertainties("syst", "syst_lo", "syst_hi")?;
        if [&stat_lo, &stat_hi, &syst_lo, &syst_hi]
            .iter()
            .any(|errors| errors.len() != x.len())
        {
            return Err(format!("series[{i}] uncertainty array length mismatch"));
        }
        let marker = MARKERS[i % MARKERS.len()];
        Ok(Self {
            label: item.str_at("label").unwrap_or("Data").to_string(),
            x,
            y,
            stat_lo,
            stat_hi,
            syst_lo,
            syst_hi,
            box_width: item.f64_at("box_width").filter(|&w| w > 0.0),
            color: theme.parse_color(item.str_at("color"), i),
            marker: parse_marker(item.get("marker"), Some(marker)).unwrap_or(marker),
            marker_size: item.clamped_at("marker_size", 1.25, 0.2, 4.0),
            marker_edge_color: item.color_at("marker_edge_color", theme),
            clip_markers: item.bool_at("clip_markers"),
        })
    }

    fn legend_item(&self) -> RichLegendItem {
        let has_boxes = self.syst_lo.iter().chain(&self.syst_hi).any(|&v| v > 0.0);
        RichLegendItem {
            fill: has_boxes.then_some((self.color, 0.22)),
            line: Some((self.color, 1.8, LineStyle::Solid)),
            marker: Some((self.marker, self.marker_size.min(1.2), self.color)),
            marker_edge: self.marker_edge_color,
            ..RichLegendItem::text(&self.label)
        }
    }
}

impl TheoryCurve {
    /// Reads `theory[i]`, whose default colour is number `color` of the theme.
    fn from_json(item: &Value, i: usize, color: usize, theme: Theme) -> Result<Self, String> {
        let x = json_f64_vec(item, "x")?;
        let y = json_f64_vec(item, "y")?;
        if x.len() < 2 || x.len() != y.len() {
            return Err(format!(
                "theory[{i}] requires matching \"x\" and \"y\" (>= 2 points)"
            ));
        }
        Ok(Self {
            label: item.str_at("label").unwrap_or("Theory").to_string(),
            x,
            y,
            err_lo: json_opt_f64_vec(item, "err_lo")?,
            err_hi: json_opt_f64_vec(item, "err_hi")?,
            color: theme.parse_color(item.str_at("color"), color),
            style: LineStyle::parse(item.str_at("style"), LineStyle::Solid),
            fill_alpha: item.clamped_at("fill_alpha", 0.22, 0.0, 1.0),
        })
    }

    /// The lower and upper errors, if there are both: only then does the curve have a band.
    fn errors(&self) -> Option<(&[f64], &[f64])> {
        self.err_lo.as_deref().zip(self.err_hi.as_deref())
    }

    fn legend_item(&self) -> RichLegendItem {
        RichLegendItem {
            fill: self.errors().map(|_| (self.color, self.fill_alpha)),
            line: Some((self.color, 2.3, self.style)),
            ..RichLegendItem::text(&self.label)
        }
    }
}

impl SpectrumSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "p_{T} [GeV/c]", "R_{AA}", false);
        let theme = meta.theme;
        let items = v.array_at("series").ok_or("missing array \"series\"")?;
        if items.is_empty() {
            return Err("\"series\" cannot be empty".into());
        }
        let series = items
            .iter()
            .enumerate()
            .map(|(i, item)| SpectrumSeries::from_json(item, i, theme))
            .collect::<Result<Vec<_>, _>>()?;
        let theory = v
            .array_at("theory")
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, item)| TheoryCurve::from_json(item, i, series.len() + i, theme))
            .collect::<Result<Vec<_>, _>>()?;
        for (i, curve) in theory.iter().enumerate() {
            let points = curve.x.len();
            if matches!(curve.errors(), Some((low, high)) if low.len().min(high.len()) < points) {
                return Err(format!(
                    "theory[{i}] requires \"err_lo\" and \"err_hi\" for every point"
                ));
            }
        }
        let norm_err = v.f64_at("norm_err").map(f64::abs).filter(|&e| e > 0.0);
        let norm_label = match (v.str_at("norm_label"), norm_err) {
            (Some(label), _) => label.to_string(),
            (None, Some(e)) => format!("Global norm. (#pm {:.1}%)", e * 100.0),
            (None, None) => String::new(),
        };
        Ok(SpectrumSpec {
            meta,
            series,
            theory,
            ref_line: v.f64_at("ref_line"),
            norm_err,
            norm_label,
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::BottomRight),
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        load_spec(path, Self::from_json)
    }

    fn x_range(&self) -> (f64, f64) {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &x in self.series.iter().flat_map(|s| &s.x) {
            (lo, hi) = (lo.min(x), hi.max(x));
        }
        if self.meta.log_x {
            ((lo * 0.75).max(1e-3), hi * 1.35)
        } else {
            let span = (hi - lo).max(1.0);
            ((lo - 0.08 * span).max(0.0), hi + 0.10 * span)
        }
    }

    /// The y range with all points, their uncertainties and the reference line in it, and room above for the labels.
    fn y_range(&self) -> (f64, f64) {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for s in &self.series {
            for (i, &y) in s.y.iter().enumerate() {
                lo = lo.min(y - s.stat_lo[i].max(s.syst_lo[i]));
                hi = hi.max(y + s.stat_hi[i].max(s.syst_hi[i]));
            }
        }
        if let Some(line) = self.ref_line {
            let error = self.norm_err.unwrap_or(0.0);
            (lo, hi) = (lo.min(line - error), hi.max(line + error));
        }
        if self.meta.log_y {
            return (lo.max(1e-6) * 0.3, hi.max(1e-3) * 15.0);
        }
        let inside = self.meta.theme.label_loc.is_inside();
        let span = (hi - lo.min(0.0)).max(0.5);
        (lo.min(0.0), hi + if inside { 0.42 } else { 0.25 } * span)
    }
}

/// Render a spectrum / R_AA figure with stat bars, syst boxes, and optional theory/norm bands.
pub fn draw(spec: &SpectrumSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let margins = Margins {
        left: 0.145,
        right: 0.04,
        bottom: 0.13,
        top: 0.08,
    };
    let x_range = meta.x_range.unwrap_or_else(|| spec.x_range());
    let y_range = meta.y_range.unwrap_or_else(|| spec.y_range());
    let mut s = Sheet::new(meta, (W, H), margins, x_range, y_range);
    s.obstacles = LegendObstacles::with_prefer(&[
        LegendPos::BottomRight,
        LegendPos::TopRight,
        LegendPos::TopLeft,
        LegendPos::BottomLeft,
    ]);
    s.axes(true, meta.grid);
    s.begin_clip();
    s.ref_lines(&meta.vlines, &meta.hlines);
    if let Some(line) = spec.ref_line {
        draw_reference(&mut s, line, spec.norm_err);
    }
    for curve in &spec.theory {
        draw_theory(&mut s, curve);
    }
    // the boxes of all series go behind all bars and markers
    for series in &spec.series {
        draw_boxes(&mut s, series);
    }
    for series in &spec.series {
        let pen = Stroke::solid(series.color, 1.9 * s.c.line_unit());
        let look = MarkerLook {
            style: series.marker,
            size: series.marker_size,
            color: series.color,
            edge: series.marker_edge_color,
            clip: series.clip_markers.unwrap_or(meta.clip_markers),
        };
        for (i, (&x, &y)) in series.x.iter().zip(&series.y).enumerate() {
            let bar = (y - series.stat_lo[i], y + series.stat_hi[i]);
            s.data_point((x, y), bar, &pen, look);
        }
    }
    s.end_clip();
    let header_bottom = s.header();

    let mut items: Vec<RichLegendItem> = spec
        .series
        .iter()
        .map(SpectrumSeries::legend_item)
        .collect();
    items.extend(spec.theory.iter().map(TheoryCurve::legend_item));
    if spec.norm_err.is_some() && !spec.norm_label.is_empty() {
        items.push(RichLegendItem {
            fill: Some((NORM_COLOR, 0.55)),
            ..RichLegendItem::text(&spec.norm_label)
        });
    }
    s.legend(header_bottom, spec.legend_pos, &items, 0.031, 20.0);
    Ok(s.c)
}

/// The dashed line at `y`, with a box for the normalization uncertainty at its right end.
fn draw_reference(s: &mut Sheet, y: f64, norm_err: Option<f64>) {
    let f = s.f;
    let pen = LineStyle::Dashed.stroke(&s.c, Color(0.42, 0.42, 0.42), 1.6);
    let pixel = f.py(f.uy(y));
    s.c.line(f.x0, pixel, f.x1, pixel, &pen);
    if let Some(error) = norm_err {
        let (x, half_width) = (f.x1 - 15.0, 9.0);
        let (top, bottom) = (f.py(f.uy(y + error)), s.y_above_floor(y - error));
        let outline = Stroke::solid(Color(0.35, 0.35, 0.35), 1.0 * s.c.line_unit());
        let fill = (NORM_COLOR, 0.55);
        outlined_box(&mut s.c, x, half_width, (top, bottom), fill, &outline);
        s.obstacles
            .push_rect(x - half_width, top, x + half_width, bottom, 0.9);
    }
}

fn draw_theory(s: &mut Sheet, curve: &TheoryCurve) {
    if let Some((low, high)) = curve.errors() {
        let upper: Vec<f64> = curve.y.iter().zip(high).map(|(y, e)| y + e).collect();
        let lower: Vec<f64> = curve.y.iter().zip(low).map(|(y, e)| y - e).collect();
        let upper = s.curve(&curve.x, &upper);
        let lower = s.curve(&curve.x, &lower);
        let band: Vec<_> = upper.iter().chain(lower.iter().rev()).copied().collect();
        s.c.fill_alpha(&band, curve.color, curve.fill_alpha);
        for (upper, lower) in upper.windows(2).zip(lower.windows(2)) {
            let top = upper[0].1.min(upper[1].1);
            let bottom = lower[0].1.max(lower[1].1);
            s.obstacles
                .push_rect(upper[0].0, top, upper[1].0, bottom, 0.5);
        }
    }
    let points = s.curve(&curve.x, &curve.y);
    let pen = curve.style.stroke(&s.c, curve.color, 2.3);
    s.c.polyline(&points, &pen);
    s.obstacles.push_polyline(points, 0.9);
}

/// The boxes of the systematic uncertainties.
fn draw_boxes(s: &mut Sheet, series: &SpectrumSeries) {
    let f = s.f;
    let outline = Stroke::solid(series.color, 1.15 * s.c.line_unit());
    let half_width = match series.box_width {
        Some(width) if !f.logx => 0.5 * width / (f.xmax - f.xmin) * (f.x1 - f.x0),
        _ => 6.5,
    };
    for (i, (&x, &y)) in series.x.iter().zip(&series.y).enumerate() {
        let (low, high) = (series.syst_lo[i], series.syst_hi[i]);
        if low <= 0.0 && high <= 0.0 {
            continue;
        }
        let x = f.px(f.ux(x));
        let (top, bottom) = (s.y_above_floor(y + high), s.y_above_floor(y - low));
        let fill = (series.color, 0.16);
        outlined_box(&mut s.c, x, half_width, (top, bottom), fill, &outline);
        s.obstacles
            .push_rect(x - half_width, top, x + half_width, bottom, 0.8);
    }
}

/// A translucent box around `x` with a solid outline.
fn outlined_box(
    c: &mut Canvas,
    x: f64,
    half_width: f64,
    (top, bottom): (f64, f64),
    (color, alpha): (Color, f64),
    outline: &Stroke,
) {
    let left = x - half_width;
    c.root_box(left, top, x + half_width, bottom, color, alpha);
    let height = (bottom - top).abs();
    c.rect(left, top, 2.0 * half_width, height, None, Some(outline));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_alice_raa_spectrum() {
        let json = r##"{
            "experiment": "alice",
            "status": "Preliminary",
            "extra_lines": ["Pb#minusPb, #sqrt{s_{NN}} = 5.02 TeV"],
            "x_title": "p_{T} [GeV/c]",
            "y_title": "R_{AA}",
            "ref_line": 1.0,
            "norm_err": 0.05,
            "series": [{
                "label": "0#minus10% central",
                "x": [2.0, 5.0, 10.0, 20.0],
                "y": [0.42, 0.18, 0.26, 0.45],
                "stat": [0.02, 0.015, 0.025, 0.04],
                "syst": [0.04, 0.025, 0.035, 0.05]
            }]
        }"##;
        let spec = SpectrumSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("ALICE") && svg.contains("Global norm."));
    }

    #[test]
    fn supports_auto_legend_unclipped_outlined_markers_and_annotations() {
        let json = r##"{
            "experiment": "alice",
            "x_range": [2.0, 20.0],
            "y_range": [0.0, 1.2],
            "clip_markers": false,
            "legend_pos": "auto",
            "legend_alpha": 0.8,
            "vlines": [{"x": 10.0, "label": "High p_{T}"}],
            "annotations": [{"text": "Suppression dip", "x": 5.0, "y": 0.35, "angle": -10.0}],
            "series": [{
                "label": "Central",
                "x": [2.0, 5.0, 10.0, 20.0],
                "y": [0.42, 0.18, 0.26, 0.45],
                "stat": [0.02, 0.015, 0.025, 0.04],
                "syst": [0.04, 0.025, 0.035, 0.05],
                "marker": "square",
                "marker_edge_color": "white"
            }]
        }"##;
        let spec = SpectrumSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Suppression dip"));
    }
}
