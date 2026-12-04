//! Data spectrum / nuclear modification factor R_AA with stat bars and syst boxes (`hep-fig spectrum`).
//!
//! Draws measured data points with vertical statistical error bars AND open/translucent rectangular
//! systematic uncertainty boxes (the canonical ALICE heavy-ion and ATLAS/CMS unfolded differential
//! cross-section representation), optional theory prediction bands, horizontal reference line, and
//! optional global normalization uncertainty box pinned to the reference line.

use std::path::Path;

use serde_json::Value;

use crate::render::marker;
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Stroke};

use super::{
    draw_axes_with_grid, draw_legend_box, draw_meta_header, json_f64_vec, json_opt_f64_vec, redraw_frame_ticks,
    LegendItem, LineStyle, Meta, H, PT, W,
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
      "color": "#RRGGBB (optional)",
      "marker": "integer ROOT marker style (default: 20, 21, 22, 24, ...)"
    }],
    "theory": [{
      "label": "string — theory curve legend label",
      "x": "number[]", "y": "number[]",
      "err_lo": "number[] (optional)", "err_hi": "number[] (optional)",
      "color": "#RRGGBB (optional)",
      "style": "solid | dashed | dotted | dashdot (default: solid)",
      "fill_alpha": "number 0..1 (default: 0.22)"
    }],
    "ref_line": "number (optional) — horizontal guide line (e.g. 1.0 for R_{AA})",
    "norm_err": "number (optional) — global normalization uncertainty box pinned at ref_line",
    "norm_label": "string (optional) — legend entry for global normalization box",
    "legend_pos": "top-right | bottom-right | top-left | bottom-left (default: bottom-right)",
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
    pub legend_pos: String,
}

impl SpectrumSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "p_{T} [GeV/c]", "R_{AA}", false);
        let theme = meta.theme;

        let arr = v.get("series").and_then(Value::as_array).ok_or("missing array \"series\"")?;
        if arr.is_empty() {
            return Err("\"series\" cannot be empty".into());
        }
        let mut series = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let label = item.get("label").and_then(Value::as_str).unwrap_or("Data").to_string();
            let x = json_f64_vec(item, "x")?;
            let y = json_f64_vec(item, "y")?;
            if x.is_empty() || x.len() != y.len() {
                return Err(format!("series[{i}] requires non-empty equal-length \"x\" and \"y\""));
            }
            let n = x.len();
            let stat = json_opt_f64_vec(item, "stat")?;
            let stat_lo = json_opt_f64_vec(item, "stat_lo")?.or_else(|| stat.clone()).unwrap_or_else(|| vec![0.0; n]);
            let stat_hi = json_opt_f64_vec(item, "stat_hi")?.or(stat).unwrap_or_else(|| vec![0.0; n]);
            let syst = json_opt_f64_vec(item, "syst")?;
            let syst_lo = json_opt_f64_vec(item, "syst_lo")?.or_else(|| syst.clone()).unwrap_or_else(|| vec![0.0; n]);
            let syst_hi = json_opt_f64_vec(item, "syst_hi")?.or(syst).unwrap_or_else(|| vec![0.0; n]);
            if stat_lo.len() != n || stat_hi.len() != n || syst_lo.len() != n || syst_hi.len() != n {
                return Err(format!("series[{i}] uncertainty array length mismatch"));
            }
            let box_width = item.get("box_width").and_then(Value::as_f64).filter(|&w| w > 0.0);
            let color = theme.parse_color(item.get("color").and_then(Value::as_str), i);
            let marker = item.get("marker").and_then(Value::as_i64).unwrap_or(MARKERS[i % MARKERS.len()] as i64) as i32;
            series.push(SpectrumSeries { label, x, y, stat_lo, stat_hi, syst_lo, syst_hi, box_width, color, marker });
        }

        let mut theory = Vec::new();
        if let Some(tarr) = v.get("theory").and_then(Value::as_array) {
            for (i, item) in tarr.iter().enumerate() {
                let label = item.get("label").and_then(Value::as_str).unwrap_or("Theory").to_string();
                let x = json_f64_vec(item, "x")?;
                let y = json_f64_vec(item, "y")?;
                if x.len() < 2 || x.len() != y.len() {
                    return Err(format!("theory[{i}] requires matching \"x\" and \"y\" (>= 2 points)"));
                }
                let err_lo = json_opt_f64_vec(item, "err_lo")?;
                let err_hi = json_opt_f64_vec(item, "err_hi")?;
                let color = theme.parse_color(item.get("color").and_then(Value::as_str), series.len() + i);
                let style = LineStyle::parse(item.get("style").and_then(Value::as_str), LineStyle::Solid);
                let fill_alpha = item.get("fill_alpha").and_then(Value::as_f64).unwrap_or(0.22).clamp(0.0, 1.0);
                theory.push(TheoryCurve { label, x, y, err_lo, err_hi, color, style, fill_alpha });
            }
        }

        let ref_line = v.get("ref_line").and_then(Value::as_f64);
        let norm_err = v.get("norm_err").and_then(Value::as_f64).map(f64::abs).filter(|&e| e > 0.0);
        let norm_label = v
            .get("norm_label")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| {
                norm_err.map(|e| format!("Global norm. (#pm {:.1}%)", e * 100.0)).unwrap_or_default()
            });
        let legend_pos = v.get("legend_pos").and_then(Value::as_str).unwrap_or("bottom-right").to_ascii_lowercase();
        Ok(SpectrumSpec { meta, series, theory, ref_line, norm_err, norm_label, legend_pos })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Render a spectrum / R_AA figure with stat bars, syst boxes, and optional theory/norm bands.
pub fn draw(spec: &SpectrumSpec) -> Result<Canvas, String> {
    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).ceil(), (H * PT).ceil());
    let pad_rect = PadRect::canvas(W, H);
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
            (lo.min(0.0), hi + if theme.label_loc.is_inside() { 0.42 * span } else { 0.25 * span })
        }
    });

    let mut f = pad_rect.frame(0.145, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);
    f.logx = spec.meta.log_x;
    f.logy = spec.meta.log_y;

    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, Some(Color::WHITE), None);
    draw_axes_with_grid(&mut c, &pad, &pad_rect, &f, &spec.meta.x_title, &spec.meta.y_title, true, theme, spec.meta.grid);

    let clamp_lo = if f.logy { f.ymin * 0.5 } else { f.ymin };
    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);

    // 1. Optional horizontal reference line + global normalization uncertainty box
    let norm_col = Color(0.65, 0.65, 0.65);
    if let Some(rl) = spec.ref_line {
        let rpen = LineStyle::Dashed.stroke(&c, Color(0.42, 0.42, 0.42), 1.6);
        let ry = f.py(f.uy(rl));
        c.line(f.x0, ry, f.x1, ry, &rpen);
        if let Some(ne) = spec.norm_err {
            let bw = 18.0;
            c.root_box(
                f.x1 - bw - 6.0,
                f.py(f.uy(rl + ne)),
                f.x1 - 6.0,
                f.py(f.uy((rl - ne).max(clamp_lo))),
                norm_col,
                0.55,
            );
            let outline = Stroke::solid(Color(0.35, 0.35, 0.35), 1.0 * c.line_unit());
            c.rect(
                f.x1 - bw - 6.0,
                f.py(f.uy(rl + ne)),
                bw,
                f.py(f.uy((rl - ne).max(clamp_lo))) - f.py(f.uy(rl + ne)),
                None,
                Some(&outline),
            );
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
        }
        let pts: Vec<(f64, f64)> =
            th.x.iter().zip(&th.y).map(|(&x, &y)| (f.px(f.ux(x)), f.py(f.uy(y.max(clamp_lo))))).collect();
        let pen = th.style.stroke(&c, th.color, 2.3);
        c.polyline(&pts, &pen);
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
                Some(w) if !f.logx => 0.5 * w / (f.xmax - f.xmin) * (f.x1 - f.x0),
                _ => 6.5,
            };
            let y_top = f.py(f.uy((s.y[i] + s.syst_hi[i]).max(clamp_lo)));
            let y_bot = f.py(f.uy((s.y[i] - s.syst_lo[i]).max(clamp_lo)));
            c.root_box(cx - half_px, y_top, cx + half_px, y_bot, s.color, 0.16);
            c.rect(cx - half_px, y_top, 2.0 * half_px, (y_bot - y_top).abs(), None, Some(&box_outline));
        }
    }

    // 4. Statistical error bars + markers
    for s in &spec.series {
        let pen = Stroke::solid(s.color, 1.9 * c.line_unit());
        for i in 0..s.x.len() {
            let cx = f.px(f.ux(s.x[i]));
            let cy = f.py(f.uy(s.y[i].max(clamp_lo)));
            let y_top = f.py(f.uy((s.y[i] + s.stat_hi[i]).max(clamp_lo)));
            let y_bot = f.py(f.uy((s.y[i] - s.stat_lo[i]).max(clamp_lo)));
            c.line(cx, y_bot, cx, y_top, &pen);
            marker::draw(&mut c, s.marker, cx, cy, 1.25, s.color);
        }
    }

    c.end_clip();
    redraw_frame_ticks(&mut c, &pad_rect, &f, theme);

    let header_bot = draw_meta_header(&mut c, &pad, &f, &spec.meta, 0.042);

    // Legend
    let mut items: Vec<LegendItem> = spec
        .series
        .iter()
        .map(|s| {
            let has_syst = s.syst_lo.iter().chain(&s.syst_hi).any(|&v| v > 0.0);
            LegendItem {
                label: s.label.clone(),
                fill: has_syst.then_some((s.color, 0.22)),
                line: Some((s.color, 1.8, LineStyle::Solid)),
                marker: Some((s.marker, 1.2, s.color)),
            }
        })
        .collect();
    for th in &spec.theory {
        items.push(LegendItem {
            label: th.label.clone(),
            fill: (th.err_lo.is_some() && th.err_hi.is_some()).then_some((th.color, th.fill_alpha)),
            line: Some((th.color, 2.3, th.style)),
            marker: None,
        });
    }
    if spec.norm_err.is_some() && !spec.norm_label.is_empty() {
        items.push(LegendItem {
            label: spec.norm_label.clone(),
            fill: Some((norm_col, 0.55)),
            line: None,
            marker: None,
        });
    }

    let est_h = 16.0 + items.len() as f64 * (0.031 * pad.height * 1.48).max(24.0);
    let (lx, ly, right) = match spec.legend_pos.as_str() {
        "top-left" => (f.x0 + 20.0, if theme.label_loc.is_inside_left() { header_bot + 6.0 } else { f.top + 16.0 }, false),
        "top-right" => (f.x1 - 20.0, if theme.label_loc.is_inside_right() { header_bot + 6.0 } else { f.top + 16.0 }, true),
        "bottom-left" => (f.x0 + 20.0, f.bottom - 18.0 - est_h, false),
        _ => (f.x1 - 20.0, f.bottom - 18.0 - est_h, true),
    };
    draw_legend_box(&mut c, &pad, &items, lx, ly, right, 0.031, theme);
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
}
