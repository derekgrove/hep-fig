//! 1D Brazil-band 95% CL upper-limit figure (`hep-fig brazil`).
//!
//! Draws ±2σ (yellow) and ±1σ (green) expected bands, dashed expected median curve, optional
//! observed curve with markers, optional theoretical cross-section curve (with optional ±1σ
//! theory uncertainty band), and optional reference line (e.g. `r = 1`).

use std::path::Path;

use serde_json::Value;

use crate::render::marker;
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color};

use super::{
    draw_axes_with_grid, draw_legend_box, draw_meta_header, json_f64_vec, json_opt_f64_vec, redraw_frame_ticks,
    LegendItem, LineStyle, Meta, H, PT, W,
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
    "obs": "number[] (optional) — observed 95% CL upper limit",
    "theory": "number[] (optional) — theoretical cross-section curve",
    "theory_down": "number[] (optional) — theory -1 sigma edge",
    "theory_up": "number[] (optional) — theory +1 sigma edge",
    "theory_label": "string (optional) — legend label for theory curve",
    "ref_line": "number (optional) — horizontal reference line (e.g. 1.0 for signal strength r)",
    "x_title": "string", "y_title": "string", "cms_label": "string", "lumi_label": "string",
    "log_y": "bool (default true)", "x_range": "[min, max]", "y_range": "[min, max]"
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
    pub obs: Option<Vec<f64>>,
    pub theory: Option<Vec<f64>>,
    pub theory_down: Option<Vec<f64>>,
    pub theory_up: Option<Vec<f64>>,
    pub theory_label: String,
    pub ref_line: Option<f64>,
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
                return Err(format!("\"{name}\" has {} points, expected {n} to match \"x\"", vec.len()));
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
        let theory_label = v.get("theory_label").and_then(Value::as_str).unwrap_or("Theory").to_string();
        let ref_line = v.get("ref_line").and_then(Value::as_f64);
        let meta = Meta::from_json(&v, "m [GeV]", "95% CL upper limit", true);
        Ok(BrazilSpec { meta, x, exp, exp_m1, exp_p1, exp_m2, exp_p2, obs, theory, theory_down, theory_up, theory_label, ref_line })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Render a 1D Brazil-band exclusion limit figure.
pub fn draw(spec: &BrazilSpec) -> Result<Canvas, String> {
    let green = Color::hex("#58C458").unwrap();
    let yellow = Color::hex("#F7D138").unwrap();
    let theory_col = Color::hex("#BD1F01").unwrap();
    let theory_band = Color::hex("#F49C93").unwrap();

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
    let (raw_lo, raw_hi) = all_y.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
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

    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).ceil(), (H * PT).ceil());
    let pad_rect = PadRect::canvas(W, H);
    let pad = pad_rect.text();
    let mut f = pad_rect.frame(0.145, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);
    f.logx = spec.meta.log_x;
    f.logy = spec.meta.log_y;

    let theme = spec.meta.theme;
    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, Some(Color::WHITE), None);
    draw_axes_with_grid(&mut c, &pad, &pad_rect, &f, &spec.meta.x_title, &spec.meta.y_title, true, theme, spec.meta.grid);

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

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);
    if let (Some(lo), Some(hi)) = (&m2, &p2) {
        c.fill(&band_poly(lo, hi), yellow);
    }
    c.fill(&band_poly(&m1, &p1), green);

    if let Some(y_ref) = spec.ref_line {
        let py = f.py(f.uy(y_ref));
        let s = LineStyle::Dotted.stroke(&c, Color(0.35, 0.35, 0.35), 1.8);
        c.line(f.x0, py, f.x1, py, &s);
    }

    if let (Some(lo), Some(hi)) = (&th_dn, &th_up) {
        c.fill_alpha(&band_poly(lo, hi), theory_band, 0.45);
    }
    if let Some(th) = &theory {
        let pts: Vec<(f64, f64)> = xs.iter().zip(th).map(|(&x, &y)| pt_xy(x, y)).collect();
        let s = LineStyle::Solid.stroke(&c, theory_col, 2.5);
        c.polyline(&pts, &s);
    }

    let exp_pts: Vec<(f64, f64)> = xs.iter().zip(&exp).map(|(&x, &y)| pt_xy(x, y)).collect();
    let exp_stroke = LineStyle::Dashed.stroke(&c, Color::BLACK, 2.5);
    c.polyline(&exp_pts, &exp_stroke);

    if let Some(ob) = &obs {
        let obs_pts: Vec<(f64, f64)> = xs.iter().zip(ob).map(|(&x, &y)| pt_xy(x, y)).collect();
        let obs_stroke = LineStyle::Solid.stroke(&c, Color::BLACK, 2.5);
        c.polyline(&obs_pts, &obs_stroke);
        for &(px, py) in &obs_pts {
            marker::draw(&mut c, 20, px, py, 0.9, Color::BLACK);
        }
    }
    c.end_clip();

    redraw_frame_ticks(&mut c, &pad_rect, &f, theme);
    draw_meta_header(&mut c, &pad, &f, &spec.meta, 0.042);

    let mut legend = Vec::new();
    if obs.is_some() {
        legend.push(LegendItem {
            label: "Observed".into(),
            fill: None,
            line: Some((Color::BLACK, 2.5, LineStyle::Solid)),
            marker: Some((20, 0.85, Color::BLACK)),
        });
    }
    legend.push(LegendItem {
        label: "Median expected".into(),
        fill: None,
        line: Some((Color::BLACK, 2.5, LineStyle::Dashed)),
        marker: None,
    });
    legend.push(LegendItem { label: "68% expected".into(), fill: Some((green, 1.0)), line: None, marker: None });
    if m2.is_some() && p2.is_some() {
        legend.push(LegendItem { label: "95% expected".into(), fill: Some((yellow, 1.0)), line: None, marker: None });
    }
    if theory.is_some() {
        let band = if th_dn.is_some() && th_up.is_some() { Some((theory_band, 0.45)) } else { None };
        legend.push(LegendItem {
            label: spec.theory_label.clone(),
            fill: band,
            line: Some((theory_col, 2.5, LineStyle::Solid)),
            marker: None,
        });
    }
    draw_legend_box(&mut c, &pad, &legend, f.x1 - 14.0, f.top + 14.0, true, 0.033, theme);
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
        assert!(!svg.contains("NaN") && svg.contains("Median expected") && svg.contains("Theory (NLO)"));
    }
}
