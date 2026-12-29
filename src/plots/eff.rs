//! Efficiency / trigger turn-on curves with exact Clopper-Pearson intervals (`hep-fig eff`).
//!
//! Accepts either precomputed efficiencies with asymmetric uncertainties or raw `passed` / `total`
//! counts (computing exact 68.27% CL Clopper-Pearson intervals via [`super::clopper_pearson`]),
//! draws horizontal bin widths, plateau guide line, and an optional lower Data/MC scale-factor pad.

use std::path::Path;

use serde_json::Value;

use crate::json::Fields as _;
use crate::render::axis::{self, Side, VerticalAxis};
use crate::render::pad::Frame;
use crate::render::{Color, Stroke};

use super::pads::{self, page, row, Figure, Marker};
use super::{
    clopper_pearson, dotted_grid, draw_ref_lines, json_opt_f64_vec, parse_marker, Canvas,
    LegendObstacles, LegendPos, LineStyle, Meta, RefLine, RichLegendItem, Theme, H, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig eff <spec.json> --out <file>",
  "fields": {
    "series": [{
      "label": "string — legend label",
      "edges": "number[] (optional) — bin edges (N+1) giving centers and horizontal error bars",
      "x": "number[] (optional) — point x positions (N), alternative to edges",
      "x_err": "number[] (optional) — symmetric horizontal half-widths",
      "passed": "number[] (optional) — passed counts (auto-computes exact Clopper-Pearson 68% CL)",
      "total": "number[] (optional) — total counts (paired with passed)",
      "eff": "number[] (optional) — precomputed efficiencies (alternative to passed/total)",
      "err": "number[] (optional) — symmetric efficiency error",
      "err_lo": "number[] (optional) — downward efficiency error",
      "err_hi": "number[] (optional) — upward efficiency error",
      "color": "#RRGGBB, named colour, or C0..C9 (optional)",
      "marker": "circle (o) | open_circle | square (s) | ... | ROOT code (default: 20, 24, 21, ...)",
      "marker_size": "number (default: 1.25)",
      "marker_edge_color": "colour (optional contrasting outline around filled markers)",
      "clip_markers": "bool (optional override of top-level clip_markers)"
    }],
    "plateau": "number (default: 1.0) — dashed horizontal reference line",
    "clip_markers": "bool (default: true) — set false so points at y=0 or y=1 are not clipped by frame edge",
    "ratio": "bool (default: true when >= 2 series) — draw lower scale-factor ratio pad",
    "ratio_ref": "integer (default: 0) — denominator series index in ratio pad",
    "ratio_title": "string (default: Ratio)",
    "ratio_range": "[min, max] (optional)",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "bottom-right (default) | auto | top-left | top-right | bottom-left | top-center | none",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "x_title": "string", "y_title": "string", "log_x": "bool",
    "x_range": "[min, max]", "y_range": "[min, max]",
    "cms_label": "string", "lumi_label": "string"
  }
}"##;

#[derive(Debug, Clone)]
pub struct EffSeries {
    pub label: String,
    pub x: Vec<f64>,
    pub x_lo: Vec<f64>,
    pub x_hi: Vec<f64>,
    pub eff: Vec<f64>,
    pub err_lo: Vec<f64>,
    pub err_hi: Vec<f64>,
    pub color: Color,
    pub marker: i32,
    pub marker_size: f64,
    pub marker_edge_color: Option<Color>,
    pub clip_markers: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct EffSpec {
    pub meta: Meta,
    pub series: Vec<EffSeries>,
    pub plateau: Option<f64>,
    pub ratio: bool,
    pub ratio_ref: usize,
    pub ratio_title: String,
    pub ratio_range: Option<(f64, f64)>,
    pub legend_pos: LegendPos,
}

const DEFAULT_MARKERS: [i32; 6] = [20, 24, 21, 22, 23, 33];

impl EffSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v = pads::parse_json(text)?;
        let meta = Meta::from_json(&v, "p_{T} [GeV]", "Efficiency", false);
        let items = v.array_at("series").ok_or("missing array \"series\"")?;
        if items.is_empty() {
            return Err("\"series\" cannot be empty".into());
        }
        let series = (0..items.len())
            .map(|i| EffSeries::from_json(items, i, meta.theme))
            .collect::<Result<Vec<_>, _>>()?;
        let ratio = v.bool_at("ratio").unwrap_or(true) && series.len() >= 2;
        let ratio_ref = v.get("ratio_ref").and_then(Value::as_u64).unwrap_or(0) as usize;
        if ratio && ratio_ref >= series.len() {
            return Err(format!("ratio_ref {ratio_ref} out of range"));
        }
        Ok(EffSpec {
            meta,
            series,
            // an explicit null switches the line off
            plateau: v.get("plateau").map_or(Some(1.0), Value::as_f64),
            ratio,
            ratio_ref,
            ratio_title: v.str_at("ratio_title").unwrap_or("Ratio").to_string(),
            ratio_range: v.range_at("ratio_range"),
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::BottomRight),
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        pads::load(path, Self::from_json)
    }

    /// The x range from the left end of the first bin to the right end of the last. A log axis starts at 0.001, or a
    /// decade below its end if that is lower still.
    fn x_range(&self) -> (f64, f64) {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for s in &self.series {
            for i in 0..s.x.len() {
                lo = lo.min(s.x[i] - s.x_lo[i]);
                hi = hi.max(s.x[i] + s.x_hi[i]);
            }
        }
        if lo == f64::INFINITY {
            (lo, hi) = (0.0, 1.0);
        }
        if self.meta.log_x {
            lo = lo.max(if hi > 1e-3 { 1e-3 } else { 0.1 * hi });
        }
        (lo, hi)
    }

    /// Every other series divided by the reference, point by point, where both are above zero.
    fn ratios(&self) -> Vec<Ratio<'_>> {
        let reference = &self.series[self.ratio_ref];
        let mut out = Vec::new();
        for (k, s) in self.series.iter().enumerate() {
            if k == self.ratio_ref {
                continue;
            }
            for i in 0..s.eff.len().min(reference.eff.len()) {
                let (eff, ref_eff) = (s.eff[i], reference.eff[i]);
                if ref_eff > 0.0 && eff > 0.0 {
                    let value = eff / ref_eff;
                    let error =
                        |of_eff: f64, of_ref: f64| value * (of_eff / eff).hypot(of_ref / ref_eff);
                    out.push(Ratio {
                        series: s,
                        point: i,
                        value,
                        lo: value - error(s.err_lo[i], reference.err_hi[i]),
                        hi: value + error(s.err_hi[i], reference.err_lo[i]),
                    });
                }
            }
        }
        out
    }
}

/// A point of the ratio pad: point `point` of `series` over the reference, and the ends of its error bar.
struct Ratio<'a> {
    series: &'a EffSeries,
    point: usize,
    value: f64,
    lo: f64,
    hi: f64,
}

/// Values with their errors down and up.
type WithErrors = (Vec<f64>, Vec<f64>, Vec<f64>);

impl EffSeries {
    /// Series `i` of `items`.
    fn from_json(items: &[Value], i: usize, theme: Theme) -> Result<Self, String> {
        let item = &items[i];
        let (x, x_lo, x_hi) = Self::positions(item, i)?;
        let (eff, err_lo, err_hi) = Self::efficiencies(item, i, x.len())?;
        // two series are data in black and simulation in colour
        let color = match (items.len(), i) {
            (2, 0) => Color::BLACK,
            (2, _) => theme.color(0),
            _ => theme.color(i),
        };
        let marker = DEFAULT_MARKERS[i % DEFAULT_MARKERS.len()];
        Ok(EffSeries {
            label: item.str_at("label").unwrap_or("Series").to_string(),
            x,
            x_lo,
            x_hi,
            eff,
            err_lo,
            err_hi,
            color: item.color_at("color", theme).unwrap_or(color),
            marker: parse_marker(item.get("marker"), Some(marker)).unwrap_or(marker),
            marker_size: item.clamped_at("marker_size", 1.25, 0.2, 4.0),
            marker_edge_color: item.color_at("marker_edge_color", theme),
            clip_markers: item.bool_at("clip_markers"),
        })
    }

    /// The points' x and half widths, from bin edges or as given.
    fn positions(item: &Value, i: usize) -> Result<WithErrors, String> {
        if let Some(edges) = json_opt_f64_vec(item, "edges")? {
            if edges.len() < 2 || !edges.is_sorted_by(|a, b| a < b) {
                return Err(format!(
                    "series[{i}].edges must be strictly increasing with >= 2 values"
                ));
            }
            let x = edges.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
            let half: Vec<f64> = edges.windows(2).map(|w| 0.5 * (w[1] - w[0])).collect();
            return Ok((x, half.clone(), half));
        }
        let x = json_opt_f64_vec(item, "x")?
            .ok_or_else(|| format!("series[{i}] requires either \"edges\" or \"x\""))?;
        let half = json_opt_f64_vec(item, "x_err")?.unwrap_or_else(|| vec![0.0; x.len()]);
        if half.len() != x.len() {
            return Err(format!("series[{i}].x_err length mismatch"));
        }
        Ok((x, half.clone(), half))
    }

    /// The `n` efficiencies with their errors, from counts or as given.
    fn efficiencies(item: &Value, i: usize, n: usize) -> Result<WithErrors, String> {
        let passed = json_opt_f64_vec(item, "passed")?;
        let total = json_opt_f64_vec(item, "total")?;
        if let (Some(passed), Some(total)) = (passed, total) {
            if passed.len() != n || total.len() != n {
                return Err(format!(
                    "series[{i}] passed/total length must match {n} bins"
                ));
            }
            let mut out = WithErrors::default();
            for (k, n) in passed.into_iter().zip(total) {
                let (eff, lo, hi) = clopper_pearson(k, n);
                out.0.push(eff);
                out.1.push(lo);
                out.2.push(hi);
            }
            return Ok(out);
        }
        let eff = json_opt_f64_vec(item, "eff")?
            .ok_or_else(|| format!("series[{i}] requires either (passed, total) or \"eff\""))?;
        if eff.len() != n {
            return Err(format!("series[{i}].eff length must match {n} bins"));
        }
        let symmetric = json_opt_f64_vec(item, "err")?.unwrap_or_else(|| vec![0.0; n]);
        let lo = json_opt_f64_vec(item, "err_lo")?.unwrap_or_else(|| symmetric.clone());
        let hi = json_opt_f64_vec(item, "err_hi")?.unwrap_or(symmetric);
        if lo.len() != n || hi.len() != n {
            return Err(format!("series[{i}] error array length mismatch"));
        }
        Ok((eff, lo, hi))
    }
}

/// Point `i` of `s` at height `y`: its bin width, its error bar from `lo` to `hi` and a marker of `size`.
fn draw_point(fig: &mut Figure, s: &EffSeries, i: usize, y: f64, (lo, hi): (f64, f64), size: f64) {
    let x = s.x[i];
    let least = if fig.frame.logx {
        1e-6
    } else {
        f64::NEG_INFINITY
    };
    let (px, py) = fig.at(x, y);
    let (left, _) = fig.at((x - s.x_lo[i]).max(least), y);
    let (right, _) = fig.at(x + s.x_hi[i], y);
    let (bottom, top) = (fig.at(x, lo).1, fig.at(x, hi).1);
    let pen = Stroke::solid(s.color, 1.8 * fig.canvas.line_unit());
    fig.canvas.line(left, py, right, py, &pen);
    fig.canvas.line(px, bottom, px, top, &pen);
    fig.obstacles.push_segment((left, py), (right, py), 0.7);
    fig.obstacles.push_segment((px, bottom), (px, top), 0.7);
    fig.obstacles.push_point(px, py, 1.0);
    let marker = Marker {
        style: s.marker,
        size,
        color: s.color,
        edge: s.marker_edge_color,
    };
    let clip = s.clip_markers.unwrap_or(fig.meta.clip_markers);
    fig.marker((x, y), marker, clip);
}

/// The lower pad: every other series divided by the reference.
fn draw_ratio(fig: &mut Figure, spec: &EffSpec) {
    let (meta, theme) = (fig.meta, fig.meta.theme);
    let ratios = spec.ratios();
    let (ymin, ymax) = spec.ratio_range.unwrap_or_else(|| {
        let lowest = ratios.iter().map(|r| r.lo).fold(1.0, f64::min);
        let highest = ratios.iter().map(|r| r.hi).fold(1.0, f64::max);
        let reach = (1.0 - lowest).max(highest - 1.0).max(0.08);
        let reach = (reach * 1.25).clamp(0.12, 0.6);
        ((1.0 - reach).max(0.0), 1.0 + reach)
    });
    fig.open_frame(Frame {
        top: fig.rect.y(1.0 - 0.69),
        bottom: fig.rect.y(0.12),
        ymin,
        ymax,
        logy: false,
        ..fig.frame
    });
    let f = fig.frame;

    let xdiv = if f.logx {
        axis::log(f.xmin, f.xmax, 6, (f.x1 - f.x0) / fig.rect.w)
    } else {
        axis::linear(f.xmin, f.xmax, 510)
    };
    let ydiv = axis::linear(f.ymin, f.ymax, 505);
    let pen = fig.frame_pen();
    fig.x_axis(&xdiv, 0.008, f.top);
    let grid = dotted_grid(&fig.canvas);
    VerticalAxis {
        x: f.x0,
        bottom: f.bottom,
        top: f.top,
        canvas: (fig.rect.w, fig.rect.h),
        side: Side::Left,
        divisions: &ydiv,
        log: false,
        tick_size: theme.y_tick_size * 0.9,
        label_size: 0.034,
        label_offset: 0.008,
        font: theme.font,
        grid_to: theme.grid.then_some(f.x1),
    }
    .draw(&mut fig.canvas, &fig.pad, &pen, &grid);

    fig.begin_clip();
    // the vertical lines go on through this pad, without their labels
    let vlines: Vec<RefLine> = meta
        .vlines
        .iter()
        .map(|line| RefLine {
            label: String::new(),
            ..line.clone()
        })
        .collect();
    draw_ref_lines(&mut fig.canvas, &fig.pad, &f, &vlines, &[], theme);
    fig.level(1.0, (Color(0.35, 0.35, 0.35), 1.4, LineStyle::Dashed));
    for r in &ratios {
        let size = (r.series.marker_size * 0.96).max(0.2);
        draw_point(fig, r.series, r.point, r.value, (r.lo, r.hi), size);
    }
    fig.canvas.end_clip();

    fig.x_ticks(&xdiv, 0.020, 1.0);
    let longest = 0.022 * (f.bottom - f.top) / fig.rect.h * fig.rect.w;
    for t in &ydiv.ticks {
        let y = f.bottom - t.at * (f.bottom - f.top);
        let len = longest * 0.5f64.powi(t.rank as i32);
        fig.canvas.line(f.x0, y, f.x0 + len, y, &pen);
        fig.canvas.line(f.x1 - len, y, f.x1, y, &pen);
    }
    fig.box_frame(None, Some(&pen));
    fig.unclipped_markers();
    fig.x_title();
    let middle = 0.5 * (f.top + f.bottom);
    fig.text(&spec.ratio_title, f.x0 - 82.0, middle, 0.036, 22)
        .angle(90.0)
        .draw(&mut fig.canvas, &fig.pad);
}

/// Render efficiency / trigger turn-on curves with optional lower scale-factor ratio pad.
pub fn draw(spec: &EffSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let (height, bottom_margin) = if spec.ratio { (780.0, 0.34) } else { (H, 0.13) };
    let (canvas, rect) = page(meta, W, height);
    let (xmin, xmax) = meta.x_range.unwrap_or_else(|| spec.x_range());
    let highest = if meta.theme.label_loc.is_inside() {
        1.32
    } else {
        1.15
    };
    let (ymin, ymax) = meta.y_range.unwrap_or((0.0, highest));
    let mut frame = rect.frame(0.14, 0.04, bottom_margin, 0.08, xmin, xmax, ymin, ymax);
    (frame.logx, frame.logy) = (meta.log_x, meta.log_y);
    let mut fig = Figure::new(canvas, rect, meta, frame);
    fig.obstacles = LegendObstacles::with_prefer(&[
        LegendPos::BottomRight,
        LegendPos::TopLeft,
        LegendPos::TopRight,
        LegendPos::BottomLeft,
    ]);
    fig.axes(!spec.ratio);

    fig.begin_clip();
    if let Some(y) = spec.plateau {
        fig.level(y, (Color(0.45, 0.45, 0.45), 1.5, LineStyle::Dashed));
    }
    fig.ref_lines();
    // the first series, usually data, ends up on top
    for s in spec.series.iter().rev() {
        for i in 0..s.x.len() {
            let ends = (
                (s.eff[i] - s.err_lo[i]).max(0.0),
                (s.eff[i] + s.err_hi[i]).min(1.0),
            );
            draw_point(&mut fig, s, i, s.eff[i], ends, s.marker_size);
        }
    }
    fig.finish_frame();
    let header_bottom = fig.header();

    let rows: Vec<RichLegendItem> = spec
        .series
        .iter()
        .map(|s| RichLegendItem {
            line: Some((s.color, 1.8, LineStyle::Solid)),
            marker: Some((s.marker, s.marker_size.min(1.2), s.color)),
            marker_edge: s.marker_edge_color,
            ..row(&s.label)
        })
        .collect();
    fig.legend(spec.legend_pos, &rows, 0.032, 18.0, header_bottom);
    if spec.ratio {
        draw_ratio(&mut fig, spec);
    }
    Ok(fig.canvas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_clopper_pearson_turnon_with_ratio() {
        let json = r#"{
            "x_title": "Leading lepton p_{T} [GeV]",
            "ratio_ref": 1,
            "ratio_title": "Data / MC",
            "series": [
                {"label": "Data", "edges": [15, 25, 35, 50, 80], "passed": [18, 86, 188, 198], "total": [200, 200, 200, 200]},
                {"label": "Simulation", "edges": [15, 25, 35, 50, 80], "passed": [22, 92, 191, 199], "total": [200, 200, 200, 200]}
            ]
        }"#;
        let spec = EffSpec::from_json(json).unwrap();
        assert!((spec.series[0].eff[3] - 0.99).abs() < 1e-12);
        assert!(spec.series[0].err_hi[3] < spec.series[0].err_lo[3]);
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Data / MC"));
    }

    #[test]
    fn supports_auto_legend_unclipped_boundary_markers_and_annotations() {
        let json = r#"{
            "experiment": "none",
            "y_range": [0.0, 1.0],
            "clip_markers": false,
            "legend_pos": "auto",
            "legend_frame": false,
            "vlines": [{"x": 30.0, "label": "Turn-on", "color": "gray"}],
            "annotations": [{"text": "Plateau = 1.0", "x": 65.0, "y": 0.90, "color": "steelblue"}],
            "series": [
                {"label": "Data", "edges": [15, 25, 35, 50, 80], "eff": [0.0, 0.5, 0.96, 1.0], "err": [0.0, 0.04, 0.02, 0.0], "marker": "diamond", "marker_edge_color": "white"},
                {"label": "MC", "edges": [15, 25, 35, 50, 80], "eff": [0.02, 0.52, 0.97, 1.0], "err": [0.01, 0.03, 0.01, 0.0], "marker": "open_circle"}
            ]
        }"#;
        let spec = EffSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Turn-on") && svg.contains("Plateau = 1.0"));
    }
}
