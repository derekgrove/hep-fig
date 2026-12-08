//! Data spectrum / nuclear modification factor R_AA with stat bars and syst boxes (`hep-fig spectrum`).
//!
//! Draws measured data points with vertical statistical error bars AND open/translucent rectangular
//! systematic uncertainty boxes (the canonical ALICE heavy-ion and ATLAS/CMS unfolded differential
//! cross-section representation), optional theory prediction bands, horizontal reference line, and
//! optional global normalization uncertainty box pinned to the reference line.

use std::path::Path;

use serde_json::Value;

use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Stroke};

use super::{
    draw_annotations, draw_axes_with_grid, draw_marker_with_edge, draw_meta_header, draw_ref_lines,
    json_f64_vec, json_opt_f64_vec, parse_marker, place_legend, redraw_frame_ticks, resolve_color,
    LegendObstacles, LegendPos, LineStyle, Meta, RichLegendItem, H, W,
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

impl SpectrumSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "p_{T} [GeV/c]", "R_{AA}", false);
        let theme = meta.theme;

        let arr = v
            .get("series")
            .and_then(Value::as_array)
            .ok_or("missing array \"series\"")?;
        if arr.is_empty() {
            return Err("\"series\" cannot be empty".into());
        }
        let mut series = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let label = item
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("Data")
                .to_string();
            let x = json_f64_vec(item, "x")?;
            let y = json_f64_vec(item, "y")?;
            if x.is_empty() || x.len() != y.len() {
                return Err(format!(
                    "series[{i}] requires non-empty equal-length \"x\" and \"y\""
                ));
            }
            let n = x.len();
            let stat = json_opt_f64_vec(item, "stat")?;
            let stat_lo = json_opt_f64_vec(item, "stat_lo")?
                .or_else(|| stat.clone())
                .unwrap_or_else(|| vec![0.0; n]);
            let stat_hi = json_opt_f64_vec(item, "stat_hi")?
                .or(stat)
                .unwrap_or_else(|| vec![0.0; n]);
            let syst = json_opt_f64_vec(item, "syst")?;
            let syst_lo = json_opt_f64_vec(item, "syst_lo")?
                .or_else(|| syst.clone())
                .unwrap_or_else(|| vec![0.0; n]);
            let syst_hi = json_opt_f64_vec(item, "syst_hi")?
                .or(syst)
                .unwrap_or_else(|| vec![0.0; n]);
            if stat_lo.len() != n || stat_hi.len() != n || syst_lo.len() != n || syst_hi.len() != n
            {
                return Err(format!("series[{i}] uncertainty array length mismatch"));
            }
            let box_width = item
                .get("box_width")
                .and_then(Value::as_f64)
                .filter(|&w| w > 0.0);
            let color = theme.parse_color(item.get("color").and_then(Value::as_str), i);
            let marker = parse_marker(item.get("marker"), Some(MARKERS[i % MARKERS.len()]))
                .unwrap_or(MARKERS[i % MARKERS.len()]);
            let marker_size = item
                .get("marker_size")
                .and_then(Value::as_f64)
                .unwrap_or(1.25)
                .clamp(0.2, 4.0);
            let marker_edge_color = item
                .get("marker_edge_color")
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)));
            let clip_markers = item.get("clip_markers").and_then(Value::as_bool);
            series.push(SpectrumSeries {
                label,
                x,
                y,
                stat_lo,
                stat_hi,
                syst_lo,
                syst_hi,
                box_width,
                color,
                marker,
                marker_size,
                marker_edge_color,
                clip_markers,
            });
        }

        let mut theory = Vec::new();
        if let Some(tarr) = v.get("theory").and_then(Value::as_array) {
            for (i, item) in tarr.iter().enumerate() {
                let label = item
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("Theory")
                    .to_string();
                let x = json_f64_vec(item, "x")?;
                let y = json_f64_vec(item, "y")?;
                if x.len() < 2 || x.len() != y.len() {
                    return Err(format!(
                        "theory[{i}] requires matching \"x\" and \"y\" (>= 2 points)"
                    ));
                }
                let err_lo = json_opt_f64_vec(item, "err_lo")?;
                let err_hi = json_opt_f64_vec(item, "err_hi")?;
                let color =
                    theme.parse_color(item.get("color").and_then(Value::as_str), series.len() + i);
                let style =
                    LineStyle::parse(item.get("style").and_then(Value::as_str), LineStyle::Solid);
                let fill_alpha = item
                    .get("fill_alpha")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.22)
                    .clamp(0.0, 1.0);
                theory.push(TheoryCurve {
                    label,
                    x,
                    y,
                    err_lo,
                    err_hi,
                    color,
                    style,
                    fill_alpha,
                });
            }
        }

        let ref_line = v.get("ref_line").and_then(Value::as_f64);
        let norm_err = v
            .get("norm_err")
            .and_then(Value::as_f64)
            .map(f64::abs)
            .filter(|&e| e > 0.0);
        let norm_label = v
            .get("norm_label")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| {
                norm_err
                    .map(|e| format!("Global norm. (#pm {:.1}%)", e * 100.0))
                    .unwrap_or_default()
            });
        let legend_pos = LegendPos::parse(
            v.get("legend_pos").and_then(Value::as_str),
            LegendPos::BottomRight,
        );
        Ok(SpectrumSpec {
            meta,
            series,
            theory,
            ref_line,
            norm_err,
            norm_label,
            legend_pos,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Render a spectrum / R_AA figure with stat bars, syst boxes, and optional theory/norm bands.
pub fn draw(spec: &SpectrumSpec) -> Result<Canvas, String> {
    let w = spec.meta.width.unwrap_or(W);
    let h = spec.meta.height.unwrap_or(H);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();
    let theme = spec.meta.theme;

    let (xmin, xmax) = spec.meta.x_range.unwrap_or_else(|| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for s in &spec.series {
            for &x in &s.x {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        if spec.meta.log_x {
            ((lo * 0.75).max(1e-3), hi * 1.35)
        } else {
            let span = (hi - lo).max(1.0);
            ((lo - 0.08 * span).max(0.0), hi + 0.10 * span)
        }
    });
    let (ymin, ymax) = spec.meta.y_range.unwrap_or_else(|| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for s in &spec.series {
            for i in 0..s.y.len() {
                let d_lo = s.stat_lo[i].max(s.syst_lo[i]);
                let d_hi = s.stat_hi[i].max(s.syst_hi[i]);
                lo = lo.min(s.y[i] - d_lo);
                hi = hi.max(s.y[i] + d_hi);
            }
        }
        if let Some(rl) = spec.ref_line {
            let ne = spec.norm_err.unwrap_or(0.0);
            lo = lo.min(rl - ne);
            hi = hi.max(rl + ne);
        }
        if spec.meta.log_y {
            ((lo.max(1e-6) * 0.3), hi.max(1e-3) * 15.0)
        } else {
            let span = (hi - lo.min(0.0)).max(0.5);
            (
                lo.min(0.0),
                hi + if theme.label_loc.is_inside() {
                    0.42 * span
                } else {
                    0.25 * span
                },
            )
        }
    });

    let mut f = pad_rect.frame(0.145, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);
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

    let clamp_lo = if f.logy { f.ymin * 0.5 } else { f.ymin };
    let mut obstacles = LegendObstacles::with_prefer(&[
        LegendPos::BottomRight,
        LegendPos::TopRight,
        LegendPos::TopLeft,
        LegendPos::BottomLeft,
    ]);
    let mut unclipped_markers: Vec<(i32, f64, f64, f64, Color, Option<Color>)> = Vec::new();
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

    // 1. Optional horizontal reference line + global normalization uncertainty box
    let norm_col = Color(0.65, 0.65, 0.65);
    if let Some(rl) = spec.ref_line {
        let rpen = LineStyle::Dashed.stroke(&c, Color(0.42, 0.42, 0.42), 1.6);
        let ry = f.py(f.uy(rl));
        c.line(f.x0, ry, f.x1, ry, &rpen);
        if let Some(ne) = spec.norm_err {
            let bw = 18.0;
            let yt = f.py(f.uy(rl + ne));
            let yb = f.py(f.uy((rl - ne).max(clamp_lo)));
            c.root_box(f.x1 - bw - 6.0, yt, f.x1 - 6.0, yb, norm_col, 0.55);
            let outline = Stroke::solid(Color(0.35, 0.35, 0.35), 1.0 * c.line_unit());
            c.rect(
                f.x1 - bw - 6.0,
                yt,
                bw,
                (yb - yt).abs(),
                None,
                Some(&outline),
            );
            obstacles.push_rect(f.x1 - bw - 6.0, yt, f.x1 - 6.0, yb, 0.9);
        }
    }

    // 2. Theory prediction bands & curves
    for th in &spec.theory {
        if let (Some(elo), Some(ehi)) = (&th.err_lo, &th.err_hi) {
            let mut poly = Vec::with_capacity(2 * th.x.len());
            for ((&x, &y), &hi) in th.x.iter().zip(&th.y).zip(ehi) {
                poly.push((f.px(f.ux(x)), f.py(f.uy((y + hi).max(clamp_lo)))));
            }
            for ((&x, &y), &lo) in th.x.iter().zip(&th.y).zip(elo).rev() {
                poly.push((f.px(f.ux(x)), f.py(f.uy((y - lo).max(clamp_lo)))));
            }
            c.fill_alpha(&poly, th.color, th.fill_alpha);
            for i in 0..th.x.len().saturating_sub(1) {
                let x0 = f.px(f.ux(th.x[i]));
                let x1 = f.px(f.ux(th.x[i + 1]));
                let yt = f
                    .py(f.uy((th.y[i] + ehi[i]).max(clamp_lo)))
                    .min(f.py(f.uy((th.y[i + 1] + ehi[i + 1]).max(clamp_lo))));
                let yb = f
                    .py(f.uy((th.y[i] - elo[i]).max(clamp_lo)))
                    .max(f.py(f.uy((th.y[i + 1] - elo[i + 1]).max(clamp_lo))));
                obstacles.push_rect(x0, yt, x1, yb, 0.5);
            }
        }
        let pts: Vec<(f64, f64)> =
            th.x.iter()
                .zip(&th.y)
                .map(|(&x, &y)| (f.px(f.ux(x)), f.py(f.uy(y.max(clamp_lo)))))
                .collect();
        let pen = th.style.stroke(&c, th.color, 2.3);
        c.polyline(&pts, &pen);
        obstacles.push_polyline(pts, 0.9);
    }

    // 3. Systematic uncertainty boxes (behind stat bars & markers)
    for s in &spec.series {
        let box_outline = Stroke::solid(s.color, 1.15 * c.line_unit());
        for i in 0..s.x.len() {
            if s.syst_lo[i] <= 0.0 && s.syst_hi[i] <= 0.0 {
                continue;
            }
            let cx = f.px(f.ux(s.x[i]));
            let half_px = match s.box_width {
                Some(bw) if !f.logx => 0.5 * bw / (f.xmax - f.xmin) * (f.x1 - f.x0),
                _ => 6.5,
            };
            let y_top = f.py(f.uy((s.y[i] + s.syst_hi[i]).max(clamp_lo)));
            let y_bot = f.py(f.uy((s.y[i] - s.syst_lo[i]).max(clamp_lo)));
            c.root_box(cx - half_px, y_top, cx + half_px, y_bot, s.color, 0.16);
            c.rect(
                cx - half_px,
                y_top,
                2.0 * half_px,
                (y_bot - y_top).abs(),
                None,
                Some(&box_outline),
            );
            obstacles.push_rect(cx - half_px, y_top, cx + half_px, y_bot, 0.8);
        }
    }

    // 4. Statistical error bars + markers
    for s in &spec.series {
        let pen = Stroke::solid(s.color, 1.9 * c.line_unit());
        let cm = s.clip_markers.unwrap_or(spec.meta.clip_markers);
        for i in 0..s.x.len() {
            let cx = f.px(f.ux(s.x[i]));
            let cy = f.py(f.uy(s.y[i].max(clamp_lo)));
            let y_top = f.py(f.uy((s.y[i] + s.stat_hi[i]).max(clamp_lo)));
            let y_bot = f.py(f.uy((s.y[i] - s.stat_lo[i]).max(clamp_lo)));
            c.line(cx, y_bot, cx, y_top, &pen);
            obstacles.push_segment((cx, y_bot), (cx, y_top), 0.7);
            obstacles.push_point(cx, cy, 1.0);
            if cm {
                draw_marker_with_edge(
                    &mut c,
                    s.marker,
                    cx,
                    cy,
                    s.marker_size,
                    s.color,
                    s.marker_edge_color,
                );
            } else if s.x[i] >= xmin - eps_x
                && s.x[i] <= xmax + eps_x
                && s.y[i] >= ymin - eps_y
                && s.y[i] <= ymax + eps_y
            {
                unclipped_markers.push((
                    s.marker,
                    cx,
                    cy,
                    s.marker_size,
                    s.color,
                    s.marker_edge_color,
                ));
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
    for (m, cx, cy, msz, col, edge) in unclipped_markers {
        draw_marker_with_edge(&mut c, m, cx, cy, msz, col, edge);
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

    // Legend
    let mut items: Vec<RichLegendItem> = spec
        .series
        .iter()
        .map(|s| {
            let has_syst = s.syst_lo.iter().chain(&s.syst_hi).any(|&v| v > 0.0);
            RichLegendItem {
                label: s.label.clone(),
                fill: has_syst.then_some((s.color, 0.22)),
                band_lines: None,
                line: Some((s.color, 1.8, LineStyle::Solid)),
                marker: Some((s.marker, s.marker_size.min(1.2), s.color)),
                marker_edge: s.marker_edge_color,
            }
        })
        .collect();
    for th in &spec.theory {
        items.push(RichLegendItem {
            label: th.label.clone(),
            fill: (th.err_lo.is_some() && th.err_hi.is_some()).then_some((th.color, th.fill_alpha)),
            band_lines: None,
            line: Some((th.color, 2.3, th.style)),
            marker: None,
            marker_edge: None,
        });
    }
    if spec.norm_err.is_some() && !spec.norm_label.is_empty() {
        items.push(RichLegendItem {
            label: spec.norm_label.clone(),
            fill: Some((norm_col, 0.55)),
            band_lines: None,
            line: None,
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
        0.031,
        20.0,
        &obstacles,
    );
    Ok(c)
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
