//! 1D Brazil-band 95% CL upper-limit figure (`hep-fig brazil`).
//!
//! Draws ±2σ (yellow) and ±1σ (green) expected bands, dashed expected median curve, optional
//! observed curve with markers, optional theoretical cross-section curve (with optional ±1σ
//! theory uncertainty band), and optional reference line (e.g. `r = 1`).

use std::path::Path;

use crate::files;
use crate::json::{self, Fields as _};
use crate::render::Color;

use super::binning::extent;
use super::sheet::{Margins, Marker, Sheet};
use super::{
    hex, json_f64_vec, json_opt_f64_vec, parse_marker, rising_order, Canvas, LegendPos, LineStyle,
    Meta, RichLegendItem, H, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig brazil <spec.json> --out <file>",
  "fields": {
    "x": "number[] — x-axis points (e.g. mass in GeV), sorted ascending",
    "exp": "number[] — median expected 95% CL upper limit",
    "exp_m1": "number[] — expected -1 sigma band edge",
    "exp_p1": "number[] — expected +1 sigma band edge",
    "exp_m2": "number[] (optional) — expected -2 sigma band edge",
    "exp_p2": "number[] (optional) — expected +2 sigma band edge",
    "band_1s_color": "colour (default: #58C458) — 68% expected band colour (e.g. #85D1FB for CMS 2024+ colourblind)",
    "band_2s_color": "colour (default: #F7D138) — 95% expected band colour (e.g. #FFDF7F for CMS 2024+ colourblind)",
    "obs": "number[] (optional) — observed 95% CL upper limit",
    "obs_label": "string (default: Observed) — legend label for observed curve",
    "exp_label": "string (default: Median expected) — legend label for median expected curve",
    "band_1s_label": "string (default: 68% expected) — legend label for ±1σ band",
    "band_2s_label": "string (default: 95% expected) — legend label for ±2σ band",
    "obs_marker": "circle (o) | square (s) | diamond (d) | ... | ROOT code (default: 20)",
    "obs_marker_size": "number (default: 0.9)",
    "obs_marker_edge_color": "colour (optional contrasting outline around observed markers)",
    "clip_markers": "bool (default: true) — set false to keep frame-boundary markers unclipped",
    "theory": "number[] (optional) — theoretical cross-section curve",
    "theory_down": "number[] (optional) — theory -1 sigma edge",
    "theory_up": "number[] (optional) — theory +1 sigma edge",
    "theory_color": "colour (default: #BD1F01) — theory curve colour",
    "theory_style": "solid (default) | dashed | dotted | dashdot | longdash | none",
    "theory_band_color": "colour (default: #F49C93, or theory_color if customised) — theory ±1σ band colour",
    "theory_label": "string (default: Theory) — legend label for theory curve",
    "ref_line": "number (optional) — horizontal reference line (e.g. 1.0 for signal strength r)",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "top-right (default) | auto | top-left | bottom-right | bottom-left | top-center | none",
    "legend_title": "string (optional) — header line at top of legend box",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "legend_entries": "[{label, fill, fill_alpha, band_lines, line, style, line_width, marker, marker_size, marker_edge_color}]",
    "x_title": "string", "y_title": "string", "cms_label": "string", "lumi_label": "string",
    "experiment": "cms | atlas | lhcb | alice | dune | none", "status": "string", "label_loc": "0..5",
    "log_y": "bool (default true)", "x_range": "[min, max]", "y_range": "[min, max]",
    "width": "number 400..2400", "height": "number 320..2000"
  },
  "example": {
    "cms_label": "#bf{CMS} #it{Preliminary}",
    "lumi_label": "138 fb^{-1} (13 TeV)",
    "x_title": "m_{X} [GeV]",
    "y_title": "95% CL upper limit on #sigma #times B [fb]",
    "log_y": true,
    "x": [200, 300, 400, 500],
    "exp": [12.0, 6.5, 4.1, 3.0],
    "exp_m1": [8.6, 4.7, 3.0, 2.2],
    "exp_p1": [17.0, 9.2, 5.8, 4.3],
    "exp_m2": [6.4, 3.5, 2.2, 1.6],
    "exp_p2": [23.0, 12.6, 8.0, 6.0],
    "obs": [14.2, 6.0, 4.6, 2.8],
    "theory": [85.0, 24.0, 7.2, 2.3],
    "theory_label": "Theory (NLO)"
  }
}"##;

#[derive(Debug, Clone)]
pub struct BrazilSpec {
    pub meta: Meta,
    pub x: Vec<f64>,
    pub exp: Vec<f64>,
    pub exp_m1: Vec<f64>,
    pub exp_p1: Vec<f64>,
    pub exp_m2: Option<Vec<f64>>,
    pub exp_p2: Option<Vec<f64>>,
    pub band_1s_color: Color,
    pub band_2s_color: Color,
    pub obs: Option<Vec<f64>>,
    pub obs_label: String,
    pub exp_label: String,
    pub band_1s_label: String,
    pub band_2s_label: String,
    pub obs_marker: Option<i32>,
    pub obs_marker_size: f64,
    pub obs_marker_edge_color: Option<Color>,
    pub theory: Option<Vec<f64>>,
    pub theory_down: Option<Vec<f64>>,
    pub theory_up: Option<Vec<f64>>,
    pub theory_color: Color,
    pub theory_style: LineStyle,
    pub theory_band_color: Color,
    pub theory_label: String,
    pub legend_title: Option<String>,
    pub ref_line: Option<f64>,
    pub legend_pos: LegendPos,
}

impl BrazilSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v = json::parse(text)?;
        let x = json_f64_vec(&v, "x")?;
        if x.len() < 2 {
            return Err("brazil plot needs at least 2 points in \"x\"".into());
        }
        let check = |name: &str, column: Option<&Vec<f64>>| match column {
            Some(c) if c.len() != x.len() => Err(format!(
                "\"{name}\" has {} points, expected {} to match \"x\"",
                c.len(),
                x.len()
            )),
            _ => Ok(()),
        };
        let exp = json_f64_vec(&v, "exp")?;
        let exp_m1 = json_f64_vec(&v, "exp_m1")?;
        let exp_p1 = json_f64_vec(&v, "exp_p1")?;
        check("exp", Some(&exp))?;
        check("exp_m1", Some(&exp_m1))?;
        check("exp_p1", Some(&exp_p1))?;
        let exp_m2 = json_opt_f64_vec(&v, "exp_m2")?;
        let exp_p2 = json_opt_f64_vec(&v, "exp_p2")?;
        check("exp_m2", exp_m2.as_ref())?;
        check("exp_p2", exp_p2.as_ref())?;
        let obs = json_opt_f64_vec(&v, "obs")?;
        check("obs", obs.as_ref())?;
        let theory = json_opt_f64_vec(&v, "theory")?;
        let theory_down = json_opt_f64_vec(&v, "theory_down")?;
        let theory_up = json_opt_f64_vec(&v, "theory_up")?;
        check("theory", theory.as_ref())?;
        check("theory_down", theory_down.as_ref())?;
        check("theory_up", theory_up.as_ref())?;

        let meta = Meta::from_json(&v, "m [GeV]", "95% CL upper limit", true);
        let color = |key: &str| v.color_at(key, meta.theme);
        let text = |key: &str, default: &str| v.str_at(key).unwrap_or(default).to_string();
        let theory_color = color("theory_color");
        Ok(BrazilSpec {
            exp,
            exp_m1,
            exp_p1,
            exp_m2,
            exp_p2,
            band_1s_color: color("band_1s_color").unwrap_or(hex("#58C458")),
            band_2s_color: color("band_2s_color").unwrap_or(hex("#F7D138")),
            obs,
            obs_label: text("obs_label", "Observed"),
            exp_label: text("exp_label", "Median expected"),
            band_1s_label: text("band_1s_label", "68% expected"),
            band_2s_label: text("band_2s_label", "95% expected"),
            obs_marker: parse_marker(v.first_of(&["obs_marker", "marker"]), Some(20)),
            obs_marker_size: v
                .f64_of(&["obs_marker_size", "marker_size"])
                .unwrap_or(0.9)
                .clamp(0.2, 4.0),
            obs_marker_edge_color: v
                .color_of(&["obs_marker_edge_color", "marker_edge_color"], meta.theme),
            theory,
            theory_down,
            theory_up,
            theory_color: theory_color.unwrap_or(hex("#BD1F01")),
            theory_style: LineStyle::parse(v.str_at("theory_style"), LineStyle::Solid),
            theory_band_color: color("theory_band_color")
                .or(theory_color)
                .unwrap_or(hex("#F49C93")),
            theory_label: text("theory_label", "Theory"),
            legend_title: v
                .str_at("legend_title")
                .map(|title| title.trim().to_string())
                .filter(|title| !title.is_empty()),
            ref_line: v.f64_at("ref_line"),
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::TopRight),
            meta,
            x,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        files::read(path, Self::from_json)
    }

    /// Sorts all series by ascending `x` so shaded bands never fold back on themselves.
    fn sorted(&self) -> Self {
        let order = rising_order(&self.x);
        let sort = |column: &Vec<f64>| order.iter().map(|&i| column[i]).collect::<Vec<f64>>();
        BrazilSpec {
            x: sort(&self.x),
            exp: sort(&self.exp),
            exp_m1: sort(&self.exp_m1),
            exp_p1: sort(&self.exp_p1),
            exp_m2: self.exp_m2.as_ref().map(sort),
            exp_p2: self.exp_p2.as_ref().map(sort),
            obs: self.obs.as_ref().map(sort),
            theory: self.theory.as_ref().map(sort),
            theory_down: self.theory_down.as_ref().map(sort),
            theory_up: self.theory_up.as_ref().map(sort),
            ..self.clone()
        }
    }

    /// Computes a y-axis range spanning all curves and bands with headroom for header and legend.
    fn y_range(&self) -> (f64, f64) {
        let optional = [
            &self.exp_m2,
            &self.exp_p2,
            &self.obs,
            &self.theory,
            &self.theory_down,
            &self.theory_up,
        ];
        let log = self.meta.log_y;
        let values = [&self.exp, &self.exp_m1, &self.exp_p1]
            .into_iter()
            .chain(optional.into_iter().flatten())
            .flatten()
            .chain(&self.ref_line)
            .copied();
        let (lowest, highest) = extent(values, log).unwrap_or((1.0, 1.0));
        let inside = self.meta.theme.label_loc.is_inside();
        if log {
            let lo = (lowest * 0.5).max(1e-6);
            let hi = (highest * if inside { 45.0 } else { 8.0 }).max(lo * 10.0);
            (lo, hi)
        } else {
            let lo = (lowest * 0.85).min(0.0);
            let hi = highest * if inside { 1.55 } else { 1.40 };
            (lo, if hi > lo { hi } else { lo + 1.0 })
        }
    }

    /// Builds legend rows for enabled series, omitting any entry with an empty label.
    fn legend_rows(&self) -> Vec<RichLegendItem> {
        let band = |label: &str, color: Color| RichLegendItem {
            fill: Some((color, 1.0)),
            ..RichLegendItem::text(label)
        };
        let mut rows = Vec::new();
        if self.obs.is_some() {
            rows.push(RichLegendItem {
                line: Some((Color::BLACK, 2.5, LineStyle::Solid)),
                marker: self
                    .obs_marker
                    .map(|m| (m, self.obs_marker_size.min(1.0), Color::BLACK)),
                marker_edge: self.obs_marker_edge_color,
                ..RichLegendItem::text(&self.obs_label)
            });
        }
        rows.push(RichLegendItem {
            line: Some((Color::BLACK, 2.5, LineStyle::Dashed)),
            ..RichLegendItem::text(&self.exp_label)
        });
        rows.push(band(&self.band_1s_label, self.band_1s_color));
        if self.exp_m2.is_some() && self.exp_p2.is_some() {
            rows.push(band(&self.band_2s_label, self.band_2s_color));
        }
        if self.theory.is_some() {
            let has_band = self.theory_down.is_some() && self.theory_up.is_some();
            let style = self.theory_style;
            rows.push(RichLegendItem {
                fill: has_band.then_some((self.theory_band_color, 0.45)),
                line: (!style.is_none()).then_some((self.theory_color, 2.5, style)),
                ..RichLegendItem::text(&self.theory_label)
            });
        }
        rows.retain(|r| !r.label.is_empty());
        rows
    }
}

/// Builds a closed polygon between `lo` and `hi` in canvas pixels and registers it as a legend obstacle.
fn band(fig: &mut Sheet, x: &[f64], lo: &[f64], hi: &[f64], weight: f64) -> Vec<(f64, f64)> {
    let below: Vec<_> = x.iter().zip(lo).map(|(&x, &y)| fig.at(x, y)).collect();
    let mut outline: Vec<_> = x.iter().zip(hi).map(|(&x, &y)| fig.at(x, y)).collect();
    for (b, a) in below.windows(2).zip(outline.windows(2)) {
        let (top, bottom) = (a[0].1.min(a[1].1), b[0].1.max(b[1].1));
        fig.obstacles.push_rect(a[0].0, top, a[1].0, bottom, weight);
    }
    outline.extend(below.into_iter().rev());
    outline
}

/// Render a 1D Brazil-band exclusion limit figure.
pub fn draw(spec: &BrazilSpec) -> Result<Canvas, String> {
    let mut spec = spec.sorted();
    let mut rows: Vec<RichLegendItem> = spec
        .legend_title
        .iter()
        .map(|title| RichLegendItem::text(title))
        .collect();
    // Pull legend metadata out so explicit legend entries are not overwritten by the title.
    match spec.meta.legend_entries.take() {
        Some(entries) => rows.extend(entries),
        None => rows.extend(spec.legend_rows()),
    }
    let (spec, meta, x) = (&spec, &spec.meta, &spec.x);

    let margins = Margins {
        left: 0.145,
        right: 0.04,
        bottom: 0.13,
        top: 0.08,
    };
    let x_range = meta.x_range.unwrap_or((x[0], x[x.len() - 1]));
    let y_range = meta.y_range.unwrap_or_else(|| spec.y_range());
    let mut fig = Sheet::new(meta, (W, H), margins, x_range, y_range);
    fig.axes(true, meta.grid);

    fig.begin_clip();
    if let (Some(lo), Some(hi)) = (&spec.exp_m2, &spec.exp_p2) {
        let outline = band(&mut fig, x, lo, hi, 0.50);
        fig.canvas.fill(&outline, spec.band_2s_color);
    }
    let outline = band(&mut fig, x, &spec.exp_m1, &spec.exp_p1, 0.60);
    fig.canvas.fill(&outline, spec.band_1s_color);
    if let Some(y) = spec.ref_line {
        fig.level(y, (Color(0.35, 0.35, 0.35), 1.8, LineStyle::Dotted));
    }
    fig.ref_lines(&meta.vlines, &meta.hlines);
    if let (Some(lo), Some(hi)) = (&spec.theory_down, &spec.theory_up) {
        let outline = band(&mut fig, x, lo, hi, 0.40);
        fig.canvas
            .fill_alpha(&outline, spec.theory_band_color, 0.45);
    }

    let curve = |fig: &mut Sheet, y: &[f64], color: Color, style: LineStyle| {
        let pixels = x.iter().zip(y).map(|(&x, &y)| fig.at(x, y)).collect();
        fig.curve(pixels, (color, 2.5, style), 1.0);
    };
    if let Some(theory) = spec
        .theory
        .as_ref()
        .filter(|_| !spec.theory_style.is_none())
    {
        curve(&mut fig, theory, spec.theory_color, spec.theory_style);
    }
    curve(&mut fig, &spec.exp, Color::BLACK, LineStyle::Dashed);
    if let Some(obs) = &spec.obs {
        curve(&mut fig, obs, Color::BLACK, LineStyle::Solid);
        if let Some(style) = spec.obs_marker {
            let marker = Marker {
                style,
                size: spec.obs_marker_size,
                color: Color::BLACK,
                edge: spec.obs_marker_edge_color,
                clip: meta.clip_markers,
            };
            for (&x, &y) in x.iter().zip(obs) {
                let (px, py) = fig.at(x, y);
                fig.obstacles.push_point(px, py, 1.0);
                fig.marker((x, y), marker);
            }
        }
    }
    fig.finish_frame();

    let header_bottom = fig.header();
    fig.legend(header_bottom, spec.legend_pos, &rows, 0.033, 14.0);
    Ok(fig.canvas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_brazil_band_cleanly() {
        let json = r#"{
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "x_title": "m_{X} [GeV]",
            "y_title": "95% CL upper limit [fb]",
            "x": [200, 300, 400, 500],
            "exp": [12.0, 6.5, 4.1, 3.0],
            "exp_m1": [8.6, 4.7, 3.0, 2.2],
            "exp_p1": [17.0, 9.2, 5.8, 4.3],
            "exp_m2": [6.4, 3.5, 2.2, 1.6],
            "exp_p2": [23.0, 12.6, 8.0, 6.0],
            "obs": [14.2, 6.0, 4.6, 2.8],
            "theory": [85.0, 24.0, 7.2, 2.3],
            "theory_label": "Theory (NLO)"
        }"#;
        let spec = BrazilSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(
            !svg.contains("NaN") && svg.contains("Median expected") && svg.contains("Theory (NLO)")
        );
    }

    #[test]
    fn supports_auto_legend_annotations_ref_lines_and_unclipped_outlined_markers() {
        let json = r#"{
            "experiment": "none",
            "log_y": false,
            "y_range": [0.0, 15.5],
            "x": [100, 200, 300, 400],
            "exp": [1.0, 2.0, 7.0, 12.0],
            "exp_m1": [0.7, 1.5, 5.5, 9.5],
            "exp_p1": [1.4, 2.8, 9.0, 15.0],
            "obs": [1.1, 2.2, 6.8, 12.5],
            "obs_marker": "diamond",
            "obs_marker_edge_color": "white",
            "clip_markers": false,
            "legend_pos": "auto",
            "legend_frame": false,
            "legend_alpha": 0.75,
            "vlines": [{"x": 250, "label": "Threshold", "color": "crimson"}],
            "hlines": [5.0],
            "annotations": [{"text": "Rising limit", "x": 0.5, "y": 0.15, "coords": "axes", "angle": 12.0}]
        }"#;
        let spec = BrazilSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Threshold") && svg.contains("Rising limit"));
        // Rising band fills top-right -> auto legend should pick top-left (x < 450)
        let tag_pos = svg.find("Median expected").unwrap();
        let snippet = &svg[tag_pos.saturating_sub(140)..tag_pos];
        let x_val: f64 = snippet
            .rsplit("x=\"")
            .next()
            .and_then(|s| s.split('"').next())
            .and_then(|s| s.parse().ok())
            .unwrap();
        assert!(
            x_val < 450.0,
            "expected auto-legend on left away from rising limit, got x={x_val}"
        );
    }

    #[test]
    fn supports_configurable_colors_styles_labels_legend_title_and_explicit_entries() {
        let json = r##"{
            "experiment": "atlas",
            "x": [200, 300, 400, 500],
            "exp": [12.0, 6.5, 4.1, 3.0],
            "exp_m1": [8.6, 4.7, 3.0, 2.2],
            "exp_p1": [17.0, 9.2, 5.8, 4.3],
            "exp_m2": [6.4, 3.5, 2.2, 1.6],
            "exp_p2": [23.0, 12.6, 8.0, 6.0],
            "obs": [14.2, 6.0, 4.6, 2.8],
            "theory": [85.0, 24.0, 7.2, 2.3],
            "theory_down": [75.0, 21.0, 6.2, 2.0],
            "theory_up": [95.0, 27.0, 8.2, 2.6],
            "band_1s_color": "#85D1FB",
            "band_2s_color": "#FFDF7F",
            "theory_color": "#0072B2",
            "theory_style": "dashed",
            "theory_band_color": "#A6CEE3",
            "obs_label": "Observed (95% CL)",
            "exp_label": "Expected limit",
            "band_1s_label": "Expected #pm 1#sigma",
            "band_2s_label": "Expected #pm 2#sigma",
            "theory_label": "NLO+NLL",
            "legend_title": "95% CL upper limits"
        }"##;
        let spec = BrazilSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        assert!(
            svg.contains("#85d1fb")
                && svg.contains("#ffdf7f")
                && svg.contains("#0072b2")
                && svg.contains("#a6cee3")
        );
        assert!(!svg.contains("#58c458") && !svg.contains("#f7d138"));
        assert!(
            svg.contains("95% CL upper limits")
                && svg.contains("Observed (95% CL)")
                && svg.contains("Expected limit")
                && svg.contains("NLO+NLL")
        );

        // Explicit `legend_entries` override
        let explicit = r##"{
            "x": [100, 200],
            "exp": [2.0, 1.0],
            "exp_m1": [1.5, 0.7],
            "exp_p1": [2.8, 1.4],
            "legend_entries": [
                {"label": "Custom Row A", "line": "#000000", "style": "solid"},
                {"label": "Custom Row B", "fill": "#85D1FB", "fill_alpha": 1.0}
            ]
        }"##;
        let svg2 = draw(&BrazilSpec::from_json(explicit).unwrap())
            .unwrap()
            .svg();
        assert!(
            svg2.contains("Custom Row A")
                && svg2.contains("Custom Row B")
                && !svg2.contains("Median expected")
        );
    }
}
