//! 1D Brazil-band 95% CL upper-limit figure (`hep-fig brazil`).
//!
//! Draws ±2σ (yellow) and ±1σ (green) expected bands, dashed expected median curve, optional
//! observed curve with markers, optional theoretical cross-section curve (with optional ±1σ
//! theory uncertainty band), and optional reference line (e.g. `r = 1`).

use std::path::Path;

use serde_json::Value;

use crate::render::pad::PadRect;
use crate::render::{Canvas, Color};

use super::{
    draw_annotations, draw_axes_with_grid, draw_marker_with_edge, draw_meta_header, draw_ref_lines,
    json_f64_vec, json_opt_f64_vec, parse_marker, place_legend, redraw_frame_ticks, resolve_color,
    LegendObstacles, LegendPos, LineStyle, Meta, RichLegendItem, H, W,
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
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let x = json_f64_vec(&v, "x")?;
        if x.len() < 2 {
            return Err("brazil plot needs at least 2 points in \"x\"".into());
        }
        let n = x.len();
        let check = |name: &str, vec: &Vec<f64>| -> Result<(), String> {
            if vec.len() != n {
                return Err(format!(
                    "\"{name}\" has {} points, expected {n} to match \"x\"",
                    vec.len()
                ));
            }
            Ok(())
        };
        let exp = json_f64_vec(&v, "exp")?;
        let exp_m1 = json_f64_vec(&v, "exp_m1")?;
        let exp_p1 = json_f64_vec(&v, "exp_p1")?;
        check("exp", &exp)?;
        check("exp_m1", &exp_m1)?;
        check("exp_p1", &exp_p1)?;
        let exp_m2 = json_opt_f64_vec(&v, "exp_m2")?;
        let exp_p2 = json_opt_f64_vec(&v, "exp_p2")?;
        if let Some(a) = &exp_m2 {
            check("exp_m2", a)?;
        }
        if let Some(a) = &exp_p2 {
            check("exp_p2", a)?;
        }
        let obs = json_opt_f64_vec(&v, "obs")?;
        if let Some(a) = &obs {
            check("obs", a)?;
        }
        let theory = json_opt_f64_vec(&v, "theory")?;
        let theory_down = json_opt_f64_vec(&v, "theory_down")?;
        let theory_up = json_opt_f64_vec(&v, "theory_up")?;
        if let Some(a) = &theory {
            check("theory", a)?;
        }
        if let Some(a) = &theory_down {
            check("theory_down", a)?;
        }
        if let Some(a) = &theory_up {
            check("theory_up", a)?;
        }
        let meta = Meta::from_json(&v, "m [GeV]", "95% CL upper limit", true);
        let theme = meta.theme;
        let band_1s_color = v
            .get("band_1s_color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .unwrap_or_else(|| Color::hex("#58C458").unwrap());
        let band_2s_color = v
            .get("band_2s_color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .unwrap_or_else(|| Color::hex("#F7D138").unwrap());
        let explicit_theory_color = v
            .get("theory_color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)));
        let theory_color = explicit_theory_color.unwrap_or_else(|| Color::hex("#BD1F01").unwrap());
        let theory_style = LineStyle::parse(
            v.get("theory_style").and_then(Value::as_str),
            LineStyle::Solid,
        );
        let theory_band_color = v
            .get("theory_band_color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .unwrap_or_else(|| {
                explicit_theory_color.unwrap_or_else(|| Color::hex("#F49C93").unwrap())
            });
        let obs_label = v
            .get("obs_label")
            .and_then(Value::as_str)
            .unwrap_or("Observed")
            .to_string();
        let exp_label = v
            .get("exp_label")
            .and_then(Value::as_str)
            .unwrap_or("Median expected")
            .to_string();
        let band_1s_label = v
            .get("band_1s_label")
            .and_then(Value::as_str)
            .unwrap_or("68% expected")
            .to_string();
        let band_2s_label = v
            .get("band_2s_label")
            .and_then(Value::as_str)
            .unwrap_or("95% expected")
            .to_string();
        let theory_label = v
            .get("theory_label")
            .and_then(Value::as_str)
            .unwrap_or("Theory")
            .to_string();
        let legend_title = v
            .get("legend_title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let ref_line = v.get("ref_line").and_then(Value::as_f64);
        let obs_marker = parse_marker(v.get("obs_marker").or_else(|| v.get("marker")), Some(20));
        let obs_marker_size = v
            .get("obs_marker_size")
            .or_else(|| v.get("marker_size"))
            .and_then(Value::as_f64)
            .unwrap_or(0.9)
            .clamp(0.2, 4.0);
        let obs_marker_edge_color = v
            .get("obs_marker_edge_color")
            .or_else(|| v.get("marker_edge_color"))
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)));
        let legend_pos = LegendPos::parse(
            v.get("legend_pos").and_then(Value::as_str),
            LegendPos::TopRight,
        );
        Ok(BrazilSpec {
            meta,
            x,
            exp,
            exp_m1,
            exp_p1,
            exp_m2,
            exp_p2,
            band_1s_color,
            band_2s_color,
            obs,
            obs_label,
            exp_label,
            band_1s_label,
            band_2s_label,
            obs_marker,
            obs_marker_size,
            obs_marker_edge_color,
            theory,
            theory_down,
            theory_up,
            theory_color,
            theory_style,
            theory_band_color,
            theory_label,
            legend_title,
            ref_line,
            legend_pos,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Render a 1D Brazil-band exclusion limit figure.
pub fn draw(spec: &BrazilSpec) -> Result<Canvas, String> {
    let green = spec.band_1s_color;
    let yellow = spec.band_2s_color;
    let theory_col = spec.theory_color;
    let theory_band = spec.theory_band_color;

    // Sort indices by x ascending so bands never fold
    let mut order: Vec<usize> = (0..spec.x.len()).collect();
    order.sort_by(|&a, &b| spec.x[a].total_cmp(&spec.x[b]));
    let pick = |v: &[f64]| -> Vec<f64> { order.iter().map(|&i| v[i]).collect() };
    let xs = pick(&spec.x);
    let exp = pick(&spec.exp);
    let m1 = pick(&spec.exp_m1);
    let p1 = pick(&spec.exp_p1);
    let m2 = spec.exp_m2.as_deref().map(pick);
    let p2 = spec.exp_p2.as_deref().map(pick);
    let obs = spec.obs.as_deref().map(pick);
    let theory = spec.theory.as_deref().map(pick);
    let th_dn = spec.theory_down.as_deref().map(pick);
    let th_up = spec.theory_up.as_deref().map(pick);

    let (xmin, xmax) = spec.meta.x_range.unwrap_or((xs[0], *xs.last().unwrap()));
    let all_y = exp
        .iter()
        .chain(&m1)
        .chain(&p1)
        .chain(m2.iter().flatten())
        .chain(p2.iter().flatten())
        .chain(obs.iter().flatten())
        .chain(theory.iter().flatten())
        .chain(th_dn.iter().flatten())
        .chain(th_up.iter().flatten())
        .chain(spec.ref_line.iter())
        .copied()
        .filter(|v| v.is_finite() && (!spec.meta.log_y || *v > 0.0));
    let (raw_lo, raw_hi) = all_y.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
        (a.min(v), b.max(v))
    });
    let (ymin, ymax) = spec.meta.y_range.unwrap_or_else(|| {
        let inside = spec.meta.theme.label_loc.is_inside();
        if spec.meta.log_y {
            let lo = (raw_lo * 0.5).max(1e-6);
            let hi = (raw_hi * if inside { 45.0 } else { 8.0 }).max(lo * 10.0);
            (lo, hi)
        } else {
            let lo = (raw_lo * 0.85).min(0.0);
            let hi = raw_hi * if inside { 1.55 } else { 1.40 };
            (lo, if hi > lo { hi } else { lo + 1.0 })
        }
    });

    let w = spec.meta.width.unwrap_or(W);
    let h = spec.meta.height.unwrap_or(H);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();
    let mut f = pad_rect.frame(0.145, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);
    f.logx = spec.meta.log_x;
    f.logy = spec.meta.log_y;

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

    let pt_xy = |x: f64, y: f64| (f.px(f.ux(x)), f.py(f.uy(y)));
    let band_poly = |lo: &[f64], hi: &[f64]| -> Vec<(f64, f64)> {
        let mut pts = Vec::with_capacity(2 * xs.len());
        for (&x, &y) in xs.iter().zip(hi) {
            pts.push(pt_xy(x, y));
        }
        for (&x, &y) in xs.iter().zip(lo).rev() {
            pts.push(pt_xy(x, y));
        }
        pts
    };

    let mut obstacles = LegendObstacles::default();
    let mut add_band_obstacles = |lo: &[f64], hi: &[f64], weight: f64| {
        for i in 0..xs.len().saturating_sub(1) {
            let p_hi0 = pt_xy(xs[i], hi[i]);
            let p_hi1 = pt_xy(xs[i + 1], hi[i + 1]);
            let p_lo0 = pt_xy(xs[i], lo[i]);
            let p_lo1 = pt_xy(xs[i + 1], lo[i + 1]);
            obstacles.push_rect(
                p_hi0.0,
                p_hi0.1.min(p_hi1.1),
                p_hi1.0,
                p_lo0.1.max(p_lo1.1),
                weight,
            );
        }
    };

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);
    if let (Some(lo), Some(hi)) = (&m2, &p2) {
        c.fill(&band_poly(lo, hi), yellow);
        add_band_obstacles(lo, hi, 0.50);
    }
    c.fill(&band_poly(&m1, &p1), green);
    add_band_obstacles(&m1, &p1, 0.60);

    if let Some(y_ref) = spec.ref_line {
        let py = f.py(f.uy(y_ref));
        let s = LineStyle::Dotted.stroke(&c, Color(0.35, 0.35, 0.35), 1.8);
        c.line(f.x0, py, f.x1, py, &s);
    }
    draw_ref_lines(
        &mut c,
        &pad,
        &f,
        &spec.meta.vlines,
        &spec.meta.hlines,
        theme,
    );

    if let (Some(lo), Some(hi)) = (&th_dn, &th_up) {
        c.fill_alpha(&band_poly(lo, hi), theory_band, 0.45);
        add_band_obstacles(lo, hi, 0.40);
    }
    if let Some(th) = &theory {
        if !spec.theory_style.is_none() {
            let pts: Vec<(f64, f64)> = xs.iter().zip(th).map(|(&x, &y)| pt_xy(x, y)).collect();
            let s = spec.theory_style.stroke(&c, theory_col, 2.5);
            c.polyline(&pts, &s);
            obstacles.push_polyline(pts, 1.0);
        }
    }

    let exp_pts: Vec<(f64, f64)> = xs.iter().zip(&exp).map(|(&x, &y)| pt_xy(x, y)).collect();
    let exp_stroke = LineStyle::Dashed.stroke(&c, Color::BLACK, 2.5);
    c.polyline(&exp_pts, &exp_stroke);
    obstacles.push_polyline(exp_pts, 1.0);

    let mut unclipped_obs: Vec<(f64, f64)> = Vec::new();
    let eps_x = (xmax - xmin).abs() * 1e-6 + 1e-9;
    let eps_y = (ymax - ymin).abs() * 1e-6 + 1e-9;
    if let Some(ob) = &obs {
        let obs_pts: Vec<(f64, f64)> = xs.iter().zip(ob).map(|(&x, &y)| pt_xy(x, y)).collect();
        let obs_stroke = LineStyle::Solid.stroke(&c, Color::BLACK, 2.5);
        c.polyline(&obs_pts, &obs_stroke);
        if let Some(m) = spec.obs_marker {
            for ((&x, &y), &(px, py)) in xs.iter().zip(ob).zip(&obs_pts) {
                obstacles.push_point(px, py, 1.0);
                if spec.meta.clip_markers {
                    draw_marker_with_edge(
                        &mut c,
                        m,
                        px,
                        py,
                        spec.obs_marker_size,
                        Color::BLACK,
                        spec.obs_marker_edge_color,
                    );
                } else if x >= xmin - eps_x
                    && x <= xmax + eps_x
                    && y >= ymin - eps_y
                    && y <= ymax + eps_y
                {
                    unclipped_obs.push((px, py));
                }
            }
        }
        obstacles.push_polyline(obs_pts, 1.0);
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
    if let Some(m) = spec.obs_marker {
        for (px, py) in unclipped_obs {
            draw_marker_with_edge(
                &mut c,
                m,
                px,
                py,
                spec.obs_marker_size,
                Color::BLACK,
                spec.obs_marker_edge_color,
            );
        }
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

    let mut legend = Vec::new();
    if let Some(ref title) = spec.legend_title {
        legend.push(RichLegendItem {
            label: title.clone(),
            fill: None,
            band_lines: None,
            line: None,
            marker: None,
            marker_edge: None,
        });
    }
    if let Some(ref explicit) = spec.meta.legend_entries {
        legend.extend(explicit.iter().cloned());
    } else {
        if obs.is_some() && !spec.obs_label.is_empty() {
            legend.push(RichLegendItem {
                label: spec.obs_label.clone(),
                fill: None,
                band_lines: None,
                line: Some((Color::BLACK, 2.5, LineStyle::Solid)),
                marker: spec
                    .obs_marker
                    .map(|m| (m, spec.obs_marker_size.min(1.0), Color::BLACK)),
                marker_edge: spec.obs_marker_edge_color,
            });
        }
        if !spec.exp_label.is_empty() {
            legend.push(RichLegendItem {
                label: spec.exp_label.clone(),
                fill: None,
                band_lines: None,
                line: Some((Color::BLACK, 2.5, LineStyle::Dashed)),
                marker: None,
                marker_edge: None,
            });
        }
        if !spec.band_1s_label.is_empty() {
            legend.push(RichLegendItem {
                label: spec.band_1s_label.clone(),
                fill: Some((green, 1.0)),
                band_lines: None,
                line: None,
                marker: None,
                marker_edge: None,
            });
        }
        if m2.is_some() && p2.is_some() && !spec.band_2s_label.is_empty() {
            legend.push(RichLegendItem {
                label: spec.band_2s_label.clone(),
                fill: Some((yellow, 1.0)),
                band_lines: None,
                line: None,
                marker: None,
                marker_edge: None,
            });
        }
        if theory.is_some() && !spec.theory_label.is_empty() {
            let band = if th_dn.is_some() && th_up.is_some() {
                Some((theory_band, 0.45))
            } else {
                None
            };
            let line =
                (!spec.theory_style.is_none()).then_some((theory_col, 2.5, spec.theory_style));
            legend.push(RichLegendItem {
                label: spec.theory_label.clone(),
                fill: band,
                band_lines: None,
                line,
                marker: None,
                marker_edge: None,
            });
        }
    }
    let mut leg_meta = spec.meta.clone();
    leg_meta.legend_entries = None;
    place_legend(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &leg_meta,
        header_bot,
        spec.legend_pos,
        &legend,
        0.033,
        14.0,
        &obstacles,
    );
    Ok(c)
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
