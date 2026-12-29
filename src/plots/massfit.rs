//! Invariant-mass / observable fit with component PDFs and lower pull pad (`hep-fig massfit`).
//!
//! Draws binned data points with Poisson error bars, a smooth total fit curve, optional shaded or
//! styled component PDFs (signal peak, combinatorial/peaking backgrounds), and a lower pull panel
//! `(Data - Fit) / σ` with ±1σ / ±2σ reference bands. Pairs naturally with `--experiment lhcb`,
//! `cms`, `atlas`, or `alice`.

use std::path::Path;

use serde_json::Value;

use crate::json::Fields;
use crate::render::{Canvas, Color, Stroke};

use super::binning::rising;
use super::sheet::{LowerAxes, LowerPad, Margins, MarkerLook, Sheet};
use super::{
    json_f64_vec, json_opt_f64_vec, load_spec, parse_marker, Experiment, LegendPos, LineStyle,
    Meta, RichLegendItem, Theme, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig massfit <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] --out <file>",
  "fields": {
    "edges": "number[] (optional) — bin edges (N + 1); alternative to x",
    "x": "number[] (optional) — bin centers (N); alternative to edges",
    "counts": "number[] — binned data counts (N)",
    "errors": "number[] (optional) — per-bin uncertainties (defaults to sqrt(max(counts, 1)))",
    "data_label": "string (default: Data)",
    "data_marker": "circle (o) | square (s) | ... | ROOT code (default: 20)",
    "data_marker_size": "number (default: 0.95)",
    "data_marker_edge_color": "colour (optional contrasting outline around data markers)",
    "clip_markers": "bool (default: true) — set false to keep frame-boundary markers unclipped",
    "fit_x": "number[] — x points for the smooth total fit curve",
    "fit_y": "number[] — total fit PDF evaluated at fit_x (in counts/bin units)",
    "fit_label": "string (default: Total fit)",
    "fit_color": "#RRGGBB, named colour, or C0..C9 (optional)",
    "components": [{
      "label": "string — component legend label",
      "x": "number[] (optional; defaults to fit_x)",
      "y": "number[] — component PDF values",
      "color": "#RRGGBB, named colour, or C0..C9 (optional)",
      "style": "solid | dashed | dotted | dashdot (default: dashed)",
      "fill_alpha": "number 0..1 (optional; translucent fill under the component)"
    }],
    "pulls": "number[] (optional) — explicit (Data - Fit)/sigma pulls (auto-computed if omitted)",
    "show_pulls": "bool (default: true)",
    "pull_style": "bars | points (default: bars for lhcb, points otherwise)",
    "pull_range": "[min, max] (default: [-4.5, 4.5])",
    "pull_title": "string (default: Pull)",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "top-right (default) | auto | top-left | bottom-right | bottom-left | top-center | none",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "experiment": "cms | atlas | lhcb | alice | dune | none",
    "status": "string (e.g. Preliminary, Simulation, Internal)",
    "label_loc": "0..5 or above | top-left | top-right | atlas",
    "extra_lines": "string[] (optional annotations stacked under experiment label)",
    "x_title": "string", "y_title": "string", "log_y": "bool",
    "x_range": "[min, max]", "y_range": "[min, max]", "lumi_label": "string"
  }
}"##;

#[derive(Debug, Clone)]
pub struct FitComponent {
    pub label: String,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub color: Color,
    pub style: LineStyle,
    pub fill_alpha: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct MassFitSpec {
    pub meta: Meta,
    pub x: Vec<f64>,
    pub x_hw: Vec<f64>,
    pub counts: Vec<f64>,
    pub errors: Vec<f64>,
    pub data_label: String,
    pub data_marker: i32,
    pub data_marker_size: f64,
    pub data_marker_edge_color: Option<Color>,
    pub fit_x: Vec<f64>,
    pub fit_y: Vec<f64>,
    pub fit_label: String,
    pub fit_color: Color,
    pub components: Vec<FitComponent>,
    pub pulls: Vec<f64>,
    pub show_pulls: bool,
    pub pull_bars: bool,
    pub pull_range: (f64, f64),
    pub pull_title: String,
    pub legend_pos: LegendPos,
}

/// The curve through the points (`xs`, `ys`) at `x`; level beyond its ends.
fn interp(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    let last = xs.len() - 1;
    if x <= xs[0] {
        return ys[0];
    }
    if x >= xs[last] {
        return ys[last];
    }
    let i = xs.partition_point(|&v| v < x).clamp(1, last);
    let (x0, x1) = (xs[i - 1], xs[i]);
    let t = if x1 > x0 { (x - x0) / (x1 - x0) } else { 0.0 };
    ys[i - 1] + t * (ys[i] - ys[i - 1])
}

/// The centres and half widths of the bins, from their edges or else from points in their middle.
fn read_bins(v: &Value) -> Result<(Vec<f64>, Vec<f64>), String> {
    if let Some(edges) = json_opt_f64_vec(v, "edges")? {
        if !rising(&edges) {
            return Err("\"edges\" must be strictly increasing with >= 2 values".into());
        }
        return Ok(edges
            .windows(2)
            .map(|w| (0.5 * (w[0] + w[1]), 0.5 * (w[1] - w[0])))
            .unzip());
    }
    let x = json_f64_vec(v, "x")?;
    if x.len() < 2 {
        return Err("\"x\" requires at least 2 points".into());
    }
    let mut half_widths: Vec<f64> = x.windows(2).map(|w| 0.5 * (w[1] - w[0]).abs()).collect();
    half_widths.extend(half_widths.last().copied());
    Ok((x, half_widths))
}

impl FitComponent {
    /// Reads `components[i]`, which has its own `x` or that of the fit.
    fn from_json(item: &Value, i: usize, fit_x: &[f64], theme: Theme) -> Result<Self, String> {
        let x = json_opt_f64_vec(item, "x")?.unwrap_or_else(|| fit_x.to_vec());
        let y = json_f64_vec(item, "y")?;
        if x.len() != y.len() || x.len() < 2 {
            return Err(format!("components[{i}] x/y length mismatch"));
        }
        Ok(Self {
            label: item.str_at("label").unwrap_or("Component").to_string(),
            x,
            y,
            color: theme.parse_color(item.str_at("color"), i + 1),
            style: LineStyle::parse(item.str_at("style"), LineStyle::Dashed),
            fill_alpha: item.alpha_at("fill_alpha"),
        })
    }

    /// Colour and opacity of the area below the curve, if it is filled.
    fn fill(&self) -> Option<(Color, f64)> {
        let alpha = self.fill_alpha.filter(|&a| a > 0.0)?;
        Some((self.color, alpha))
    }
}

impl MassFitSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "Invariant mass [GeV]", "Candidates / bin", false);
        let theme = meta.theme;

        let (x, x_hw) = read_bins(&v)?;
        let n = x.len();
        let one_per_bin = |key: &str, numbers: &[f64]| match numbers.len() {
            len if len == n => Ok(()),
            len => Err(format!("\"{key}\" length {len} does not match {n} bins")),
        };
        let counts = json_f64_vec(&v, "counts")?;
        one_per_bin("counts", &counts)?;
        let errors = json_opt_f64_vec(&v, "errors")?
            .unwrap_or_else(|| counts.iter().map(|&c| c.max(1.0).sqrt()).collect());
        one_per_bin("errors", &errors)?;

        let fit_x = json_f64_vec(&v, "fit_x")?;
        let fit_y = json_f64_vec(&v, "fit_y")?;
        if fit_x.len() < 2 || fit_x.len() != fit_y.len() {
            return Err("\"fit_x\" and \"fit_y\" must have equal length >= 2".into());
        }
        let components = v
            .array_at("components")
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, item)| FitComponent::from_json(item, i, &fit_x, theme))
            .collect::<Result<Vec<_>, _>>()?;

        let pull = |i: usize| {
            if errors[i] > 0.0 {
                (counts[i] - interp(&fit_x, &fit_y, x[i])) / errors[i]
            } else {
                0.0
            }
        };
        let pulls = json_opt_f64_vec(&v, "pulls")?.unwrap_or_else(|| (0..n).map(pull).collect());
        one_per_bin("pulls", &pulls)?;
        let pull_style = v.str_at("pull_style").map(str::to_ascii_lowercase);
        let pull_bars = match pull_style.as_deref() {
            Some("bars" | "bar") => true,
            Some("points" | "dots") => false,
            _ => theme.experiment == Experiment::Lhcb,
        };
        let marker = v.first_of(&["data_marker", "marker"]);
        let marker_size = v.f64_of(&["data_marker_size", "marker_size"]);
        Ok(MassFitSpec {
            x,
            x_hw,
            counts,
            errors,
            data_label: v.str_at("data_label").unwrap_or("Data").to_string(),
            data_marker: parse_marker(marker, Some(20)).unwrap_or(20),
            data_marker_size: marker_size.unwrap_or(0.95).clamp(0.2, 4.0),
            data_marker_edge_color: v
                .color_of(&["data_marker_edge_color", "marker_edge_color"], theme),
            fit_x,
            fit_y,
            fit_label: v.str_at("fit_label").unwrap_or("Total fit").to_string(),
            fit_color: theme.parse_color(v.str_at("fit_color"), 0),
            components,
            pulls,
            show_pulls: v.bool_at("show_pulls").unwrap_or(true),
            pull_bars,
            pull_range: v.range_at("pull_range").unwrap_or((-4.5, 4.5)),
            pull_title: v.str_at("pull_title").unwrap_or("Pull").to_string(),
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::TopRight),
            meta,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        load_spec(path, Self::from_json)
    }

    fn x_range(&self) -> (f64, f64) {
        let last = self.x.len() - 1;
        let (left, right) = (self.x_hw[0], self.x_hw[last]);
        (self.x[0] - left, self.x[last] + right)
    }

    /// The y range with the data, its errors and the fit in it, and room above for the labels and the legend.
    fn y_range(&self) -> (f64, f64) {
        let bars = self.counts.iter().zip(&self.errors).map(|(y, e)| y + e);
        let highest = bars
            .chain(self.fit_y.iter().copied())
            .filter(|v| v.is_finite())
            .fold(1.0, f64::max);
        let inside = self.meta.theme.label_loc.is_inside();
        if self.meta.log_y {
            (0.5, highest * if inside { 30.0 } else { 15.0 })
        } else {
            (0.0, highest * if inside { 1.32 } else { 1.24 })
        }
    }

    fn marker(&self, size: f64) -> MarkerLook {
        MarkerLook {
            style: self.data_marker,
            size,
            color: Color::BLACK,
            edge: self.data_marker_edge_color,
            clip: self.meta.clip_markers,
        }
    }

    fn legend_items(&self) -> Vec<RichLegendItem> {
        let size = self.data_marker_size.min(1.1);
        let mut items = vec![
            RichLegendItem {
                line: Some((Color::BLACK, 1.8, LineStyle::Solid)),
                marker: Some((self.data_marker, size, Color::BLACK)),
                marker_edge: self.data_marker_edge_color,
                ..RichLegendItem::text(&self.data_label)
            },
            RichLegendItem {
                line: Some((self.fit_color, 2.8, LineStyle::Solid)),
                ..RichLegendItem::text(&self.fit_label)
            },
        ];
        items.extend(self.components.iter().map(|component| RichLegendItem {
            fill: component.fill(),
            line: Some((component.color, 2.2, component.style)),
            ..RichLegendItem::text(&component.label)
        }));
        items
    }
}

/// Render an invariant-mass fit plot with optional lower pull pad.
pub fn draw(spec: &MassFitSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let (height, bottom) = if spec.show_pulls {
        (780.0, 0.34)
    } else {
        (700.0, 0.13)
    };
    let margins = Margins {
        left: 0.145,
        right: 0.04,
        bottom,
        top: 0.08,
    };
    let x_range = meta.x_range.unwrap_or_else(|| spec.x_range());
    let y_range = meta.y_range.unwrap_or_else(|| spec.y_range());
    let mut s = Sheet::new(meta, (W, height), margins, x_range, y_range);
    // the x axis of a mass fit is always linear
    s.f.logx = false;
    s.axes(!spec.show_pulls, meta.grid);
    s.begin_clip();
    s.ref_lines(&meta.vlines, &meta.hlines);

    for component in &spec.components {
        if let Some((color, alpha)) = component.fill() {
            let mut area = s.curve(&component.x, &component.y);
            if let (Some(&(left, _)), Some(&(right, _))) = (area.first(), area.last()) {
                area.insert(0, (left, s.f.bottom));
                area.push((right, s.f.bottom));
            }
            s.c.fill_alpha(&area, color, alpha);
        }
    }
    for component in &spec.components {
        let points = s.curve(&component.x, &component.y);
        let pen = component.style.stroke(&s.c, component.color, 2.2);
        s.c.polyline(&points, &pen);
        s.obstacles.push_polyline(points, 0.7);
    }
    let points = s.curve(&spec.fit_x, &spec.fit_y);
    let pen = LineStyle::Solid.stroke(&s.c, spec.fit_color, 2.8);
    s.c.polyline(&points, &pen);
    s.obstacles.push_polyline(points, 1.0);

    let pen = Stroke::solid(Color::BLACK, 1.8 * s.c.line_unit());
    for (i, &x) in spec.x.iter().enumerate() {
        let (y, error) = (spec.counts[i], spec.errors[i]);
        if !s.f.logy || y > 0.0 {
            let look = spec.marker(spec.data_marker_size);
            s.data_point((x, y), (y - error, y + error), &pen, look);
        }
    }
    s.end_clip();

    let header_bottom = s.header();
    let items = spec.legend_items();
    s.legend(header_bottom, spec.legend_pos, &items, 0.032, 20.0);
    if spec.show_pulls {
        draw_pulls(&mut s, spec);
    }
    Ok(s.c)
}

/// The lower pad with the pull of every bin, on bands for one and two standard deviations.
fn draw_pulls(s: &mut Sheet, spec: &MassFitSpec) {
    let theme = s.meta.theme;
    let pad = LowerPad::new(s, spec.pull_range);
    let f = pad.f;
    pad.axes(
        s,
        LowerAxes {
            y_label_size: 0.033,
            y_tick_size: theme.y_tick_size * 0.85,
            x_grid: theme.grid,
        },
    );
    pad.begin_clip(s);
    for (sigmas, color) in [
        (2.0, Color(0.92, 0.92, 0.92)),
        (1.0, Color(0.84, 0.86, 0.90)),
    ] {
        if f.ymax >= sigmas && f.ymin <= -sigmas {
            let (top, bottom) = (f.py(sigmas), f.py(-sigmas));
            s.c.root_box(f.x0, top, f.x1, bottom, color, 1.0);
        }
    }
    pad.vlines(s);
    let guide = LineStyle::Dashed.stroke(&s.c, Color(0.55, 0.55, 0.55), 1.1);
    for level in [-3.0, 3.0] {
        if level > f.ymin && level < f.ymax {
            s.c.line(f.x0, f.py(level), f.x1, f.py(level), &guide);
        }
    }
    let zero = f.py(0.0);
    let pen = Stroke::solid(Color(0.35, 0.35, 0.35), 1.2 * s.c.line_unit());
    s.c.line(f.x0, zero, f.x1, zero, &pen);

    let pen = Stroke::solid(Color::BLACK, 1.5 * s.c.line_unit());
    let look = spec.marker((spec.data_marker_size * 0.9).clamp(0.2, 4.0));
    for ((&x, &half_width), &pull) in spec.x.iter().zip(&spec.x_hw).zip(&spec.pulls) {
        if !pull.is_finite() {
            continue;
        }
        let y = f.py(pull);
        if spec.pull_bars {
            let (x0, x1) = (f.px(x - 0.82 * half_width), f.px(x + 0.82 * half_width));
            let color = Color(0.45, 0.48, 0.54);
            s.c.root_box(x0, y.min(zero), x1, y.max(zero), color, 0.85);
        } else {
            let pixel_x = f.px(x);
            s.c.line(pixel_x, f.py(pull - 1.0), pixel_x, f.py(pull + 1.0), &pen);
            s.marker(&f, (pixel_x, y), (x, pull), look);
        }
    }
    pad.end_clip(s, theme.x_tick_size * 0.85, theme.y_tick_size * 0.85);
    pad.titles(s, f.bottom + 54.0, &spec.pull_title, f.x0 - 82.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_lhcb_massfit_with_pulls() {
        let json = r##"{
            "experiment": "lhcb",
            "status": "Preliminary",
            "x_title": "m(J/#psi K^{+}) [MeV/c^{2}]",
            "y_title": "Candidates / (10 MeV/c^{2})",
            "edges": [5200, 5240, 5280, 5320, 5360],
            "counts": [42, 185, 310, 48],
            "fit_x": [5200, 5240, 5280, 5320, 5360],
            "fit_y": [40, 175, 315, 50, 38],
            "components": [
                {"label": "Signal", "y": [0, 135, 278, 14, 0], "fill_alpha": 0.25, "style": "solid"},
                {"label": "Background", "y": [40, 40, 37, 36, 38], "style": "dashed"}
            ]
        }"##;
        let spec = MassFitSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(
            !svg.contains("NaN")
                && svg.contains("TeX Gyre Termes")
                && svg.contains("LHCb Preliminary")
        );
    }

    #[test]
    fn supports_auto_legend_unclipped_markers_vlines_and_annotations() {
        let json = r##"{
            "experiment": "cms",
            "edges": [5200, 5240, 5280, 5320, 5360],
            "counts": [42, 185, 310, 48],
            "fit_x": [5200, 5240, 5280, 5320, 5360],
            "fit_y": [40, 175, 315, 50, 38],
            "data_marker": "circle",
            "data_marker_edge_color": "white",
            "clip_markers": false,
            "pull_style": "points",
            "legend_pos": "auto",
            "vlines": [{"x": 5279, "label": "m_{B}", "color": "crimson"}],
            "annotations": [{"text": "Signal window", "x": 5280, "y": 330, "color": "navy"}]
        }"##;
        let spec = MassFitSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Signal window"));
    }
}
