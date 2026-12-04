//! Efficiency / trigger turn-on curves with exact Clopper-Pearson intervals (`hep-fig eff`).
//!
//! Accepts either precomputed efficiencies with asymmetric uncertainties or raw `passed` / `total`
//! counts (computing exact 68.27% CL Clopper-Pearson intervals via [`super::clopper_pearson`]),
//! draws horizontal bin widths, plateau guide line, and an optional lower Data/MC scale-factor pad.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::{self, pixel as pix, HorizontalAxis, Side, VerticalAxis};
use crate::render::marker;
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Latex, Stroke};

use super::{
    clopper_pearson, dotted_grid, draw_axes_with_grid, draw_legend_box, draw_meta_header, json_opt_f64_vec,
    parse_color, redraw_frame_ticks, LegendItem, LineStyle, Meta, TitleAlign, PT, W,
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
      "color": "#RRGGBB (optional)",
      "marker": "integer ROOT marker style (default: 20, 24, 21, ...)"
    }],
    "plateau": "number (default: 1.0) — dashed horizontal reference line",
    "ratio": "bool (default: true when >= 2 series) — draw lower scale-factor ratio pad",
    "ratio_ref": "integer (default: 0) — denominator series index in ratio pad",
    "ratio_title": "string (default: Ratio)",
    "ratio_range": "[min, max] (optional)",
    "legend_pos": "bottom-right (default) | top-left | top-right | bottom-left",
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
    pub legend_pos: String,
}

const DEFAULT_MARKERS: [i32; 6] = [20, 24, 21, 22, 23, 33];

impl EffSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let arr = v.get("series").and_then(Value::as_array).ok_or("missing array \"series\"")?;
        if arr.is_empty() {
            return Err("\"series\" cannot be empty".into());
        }
        let mut series = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let label = item.get("label").and_then(Value::as_str).unwrap_or("Series").to_string();
            let (x, x_lo, x_hi) = if let Some(edges) = json_opt_f64_vec(item, "edges")? {
                if edges.len() < 2
                    || edges.windows(2).any(|w| w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater))
                {
                    return Err(format!("series[{i}].edges must be strictly increasing with >= 2 values"));
                }
                let x: Vec<f64> = edges.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
                let hw: Vec<f64> = edges.windows(2).map(|w| 0.5 * (w[1] - w[0])).collect();
                (x, hw.clone(), hw)
            } else if let Some(xv) = json_opt_f64_vec(item, "x")? {
                let hw = json_opt_f64_vec(item, "x_err")?.unwrap_or_else(|| vec![0.0; xv.len()]);
                if hw.len() != xv.len() {
                    return Err(format!("series[{i}].x_err length mismatch"));
                }
                (xv, hw.clone(), hw)
            } else {
                return Err(format!("series[{i}] requires either \"edges\" or \"x\""));
            };
            let n = x.len();
            let (eff, err_lo, err_hi) =
                if let (Some(passed), Some(total)) = (json_opt_f64_vec(item, "passed")?, json_opt_f64_vec(item, "total")?)
                {
                    if passed.len() != n || total.len() != n {
                        return Err(format!("series[{i}] passed/total length must match {n} bins"));
                    }
                    let mut ef = Vec::with_capacity(n);
                    let mut elo = Vec::with_capacity(n);
                    let mut ehi = Vec::with_capacity(n);
                    for (k, tot) in passed.into_iter().zip(total) {
                        let (e, lo, hi) = clopper_pearson(k, tot);
                        ef.push(e);
                        elo.push(lo);
                        ehi.push(hi);
                    }
                    (ef, elo, ehi)
                } else if let Some(ef) = json_opt_f64_vec(item, "eff")? {
                    if ef.len() != n {
                        return Err(format!("series[{i}].eff length must match {n} bins"));
                    }
                    let sym = json_opt_f64_vec(item, "err")?;
                    let elo = json_opt_f64_vec(item, "err_lo")?
                        .or_else(|| sym.clone())
                        .unwrap_or_else(|| vec![0.0; n]);
                    let ehi = json_opt_f64_vec(item, "err_hi")?.or(sym).unwrap_or_else(|| vec![0.0; n]);
                    if elo.len() != n || ehi.len() != n {
                        return Err(format!("series[{i}] error array length mismatch"));
                    }
                    (ef, elo, ehi)
                } else {
                    return Err(format!("series[{i}] requires either (passed, total) or \"eff\""));
                };
            let default_col = if i == 0 && arr.len() == 2 {
                Color::BLACK
            } else {
                super::palette_color(if arr.len() == 2 { i.saturating_sub(1) } else { i })
            };
            let color = item
                .get("color")
                .and_then(Value::as_str)
                .map(|s| parse_color(Some(s), i))
                .unwrap_or(default_col);
            let marker = item.get("marker").and_then(Value::as_i64).unwrap_or(DEFAULT_MARKERS[i % DEFAULT_MARKERS.len()] as i64) as i32;
            series.push(EffSeries { label, x, x_lo, x_hi, eff, err_lo, err_hi, color, marker });
        }
        let plateau = match v.get("plateau") {
            Some(Value::Null) => None,
            Some(x) => x.as_f64(),
            None => Some(1.0),
        };
        let ratio = v.get("ratio").and_then(Value::as_bool).unwrap_or(series.len() >= 2) && series.len() >= 2;
        let ratio_ref = v.get("ratio_ref").and_then(Value::as_u64).unwrap_or(0) as usize;
        if ratio && ratio_ref >= series.len() {
            return Err(format!("ratio_ref {ratio_ref} out of range"));
        }
        let ratio_title = v.get("ratio_title").and_then(Value::as_str).unwrap_or("Ratio").to_string();
        let ratio_range = v.get("ratio_range").and_then(Value::as_array).and_then(|a| {
            let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
            (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
        });
        let legend_pos = v.get("legend_pos").and_then(Value::as_str).unwrap_or("bottom-right").to_ascii_lowercase();
        let meta = Meta::from_json(&v, "p_{T} [GeV]", "Efficiency", false);
        Ok(EffSpec { meta, series, plateau, ratio, ratio_ref, ratio_title, ratio_range, legend_pos })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Render efficiency / trigger turn-on curves with optional lower scale-factor ratio pad.
pub fn draw(spec: &EffSpec) -> Result<Canvas, String> {
    let h = if spec.ratio { 780.0 } else { 700.0 };
    let mut c = Canvas::new(W, h, PT);
    c.set_page((W * PT).ceil(), (h * PT).ceil());
    let pad_rect = PadRect::canvas(W, h);
    let pad = pad_rect.text();

    let (xmin, xmax) = spec.meta.x_range.unwrap_or_else(|| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for s in &spec.series {
            for i in 0..s.x.len() {
                lo = lo.min(s.x[i] - s.x_lo[i]);
                hi = hi.max(s.x[i] + s.x_hi[i]);
            }
        }
        if spec.meta.log_x { (lo.max(1e-3), hi) } else { (lo, hi) }
    });
    let theme = spec.meta.theme;
    let (ymin, ymax) = spec.meta.y_range.unwrap_or((0.0, if theme.label_loc.is_inside() { 1.32 } else { 1.15 }));

    let bottom_margin = if spec.ratio { 0.34 } else { 0.13 };
    let mut f = pad_rect.frame(0.14, 0.04, bottom_margin, 0.08, xmin, xmax, ymin, ymax);
    f.logx = spec.meta.log_x;
    f.logy = spec.meta.log_y;

    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, Some(Color::WHITE), None);
    draw_axes_with_grid(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta.x_title,
        &spec.meta.y_title,
        !spec.ratio,
        theme,
        spec.meta.grid,
    );

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);

    if let Some(pl) = spec.plateau {
        let pen = LineStyle::Dashed.stroke(&c, Color(0.45, 0.45, 0.45), 1.5);
        let py = f.py(f.uy(pl));
        c.line(f.x0, py, f.x1, py, &pen);
    }

    // Draw series in reverse order so series[0] (typically Data) renders cleanly on top
    for s in spec.series.iter().rev() {
        let pen = Stroke::solid(s.color, 1.8 * c.line_unit());
        for i in 0..s.x.len() {
            let cx = f.px(f.ux(s.x[i]));
            let cy = f.py(f.uy(s.eff[i]));
            let xl = f.px(f.ux((s.x[i] - s.x_lo[i]).max(if f.logx { 1e-6 } else { f64::NEG_INFINITY })));
            let xr = f.px(f.ux(s.x[i] + s.x_hi[i]));
            let y_top = f.py(f.uy((s.eff[i] + s.err_hi[i]).min(1.0)));
            let y_bot = f.py(f.uy((s.eff[i] - s.err_lo[i]).max(0.0)));
            c.line(xl, cy, xr, cy, &pen);
            c.line(cx, y_bot, cx, y_top, &pen);
            marker::draw(&mut c, s.marker, cx, cy, 1.25, s.color);
        }
    }
    c.end_clip();
    redraw_frame_ticks(&mut c, &pad_rect, &f, theme);

    let header_bot = draw_meta_header(&mut c, &pad, &f, &spec.meta, 0.042);

    // Legend box
    let items: Vec<LegendItem> = spec
        .series
        .iter()
        .map(|s| LegendItem {
            label: s.label.clone(),
            fill: None,
            line: Some((s.color, 1.8, LineStyle::Solid)),
            marker: Some((s.marker, 1.2, s.color)),
        })
        .collect();
    let est_h = 18.0 + items.len() as f64 * (0.032 * pad.height * 1.48).max(24.0);
    let (lx, ly, right) = match spec.legend_pos.as_str() {
        "top-left" => (f.x0 + 18.0, if theme.label_loc.is_inside_left() { header_bot + 6.0 } else { f.top + 16.0 }, false),
        "top-right" => (f.x1 - 18.0, if theme.label_loc.is_inside_right() { header_bot + 6.0 } else { f.top + 16.0 }, true),
        "bottom-left" => (f.x0 + 18.0, f.bottom - 18.0 - est_h, false),
        _ => (f.x1 - 18.0, f.bottom - 18.0 - est_h, true),
    };
    draw_legend_box(&mut c, &pad, &items, lx, ly, right, 0.032, theme);

    // Optional lower scale-factor ratio pad
    if spec.ratio {
        let ref_s = &spec.series[spec.ratio_ref];
        let mut rmin = 1.0f64;
        let mut rmax = 1.0f64;
        for (idx, s) in spec.series.iter().enumerate() {
            if idx == spec.ratio_ref {
                continue;
            }
            let n = s.eff.len().min(ref_s.eff.len());
            for i in 0..n {
                if ref_s.eff[i] > 0.0 && s.eff[i] > 0.0 {
                    let r = s.eff[i] / ref_s.eff[i];
                    let dlo = r * (s.err_lo[i] / s.eff[i]).hypot(ref_s.err_hi[i] / ref_s.eff[i]);
                    let dhi = r * (s.err_hi[i] / s.eff[i]).hypot(ref_s.err_lo[i] / ref_s.eff[i]);
                    rmin = rmin.min(r - dlo);
                    rmax = rmax.max(r + dhi);
                }
            }
        }
        let (ry_lo, ry_hi) = spec.ratio_range.unwrap_or_else(|| {
            let dev = (1.0 - rmin).max(rmax - 1.0).max(0.08);
            let pad_dev = (dev * 1.25).clamp(0.12, 0.6);
            ((1.0 - pad_dev).max(0.0), 1.0 + pad_dev)
        });

        let mut rf = pad_rect.frame(0.14, 0.04, 0.12, 0.69, xmin, xmax, ry_lo, ry_hi);
        rf.logx = spec.meta.log_x;
        let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
        let grid = dotted_grid(&c);
        c.rect(rf.x0, rf.top, rf.x1 - rf.x0, rf.bottom - rf.top, Some(Color::WHITE), None);

        let xdiv = if rf.logx {
            axis::log(rf.xmin, rf.xmax, 6, (rf.x1 - rf.x0) / pad_rect.w)
        } else {
            axis::linear(rf.xmin, rf.xmax, 510)
        };
        let ydiv = axis::linear(rf.ymin, rf.ymax, 505);

        HorizontalAxis {
            y: rf.bottom,
            left: rf.x0,
            right: rf.x1,
            pad_w: pad_rect.w,
            pad_h: pad_rect.h,
            divisions: &xdiv,
            tick_size: theme.x_tick_size,
            down: false,
            labels: true,
            label_size: 0.036,
            label_offset: 0.008,
            font: theme.font,
            grid_to: theme.grid.then_some(rf.top),
        }
        .draw(&mut c, &pad, &black, &grid);

        VerticalAxis {
            x: rf.x0,
            bottom: rf.bottom,
            top: rf.top,
            canvas: (pad_rect.w, pad_rect.h),
            side: Side::Left,
            divisions: &ydiv,
            log: false,
            tick_size: theme.y_tick_size * 0.9,
            label_size: 0.034,
            label_offset: 0.008,
            font: theme.font,
            grid_to: theme.grid.then_some(rf.x1),
        }
        .draw(&mut c, &pad, &black, &grid);

        c.begin_clip(rf.x0, rf.top, rf.x1 - rf.x0, rf.bottom - rf.top);
        let unity = LineStyle::Dashed.stroke(&c, Color(0.35, 0.35, 0.35), 1.4);
        let y1 = rf.py(1.0);
        c.line(rf.x0, y1, rf.x1, y1, &unity);

        for (idx, s) in spec.series.iter().enumerate() {
            if idx == spec.ratio_ref {
                continue;
            }
            let pen = Stroke::solid(s.color, 1.8 * c.line_unit());
            let n = s.eff.len().min(ref_s.eff.len());
            for i in 0..n {
                if ref_s.eff[i] > 0.0 && s.eff[i] > 0.0 {
                    let r = s.eff[i] / ref_s.eff[i];
                    let dlo = r * (s.err_lo[i] / s.eff[i]).hypot(ref_s.err_hi[i] / ref_s.eff[i]);
                    let dhi = r * (s.err_hi[i] / s.eff[i]).hypot(ref_s.err_lo[i] / ref_s.eff[i]);
                    let cx = rf.px(rf.ux(s.x[i]));
                    let cy = rf.py(r);
                    let xl = rf.px(rf.ux((s.x[i] - s.x_lo[i]).max(if rf.logx { 1e-6 } else { f64::NEG_INFINITY })));
                    let xr = rf.px(rf.ux(s.x[i] + s.x_hi[i]));
                    c.line(xl, cy, xr, cy, &pen);
                    c.line(cx, rf.py(r - dlo), cx, rf.py(r + dhi), &pen);
                    marker::draw(&mut c, s.marker, cx, cy, 1.2, s.color);
                }
            }
        }
        c.end_clip();

        let xt = 0.020 * (rf.x1 - rf.x0) / pad_rect.w * pad_rect.h;
        for t in &xdiv.ticks {
            let x = rf.x0 + t.at * (rf.x1 - rf.x0);
            let len = xt * 0.5f64.powi(t.rank as i32);
            c.line(x, rf.bottom - len, x, rf.bottom, &black);
            c.line(x, rf.top, x, rf.top + len, &black);
        }
        let yt = 0.022 * (rf.bottom - rf.top) / pad_rect.h * pad_rect.w;
        for t in &ydiv.ticks {
            let y = rf.bottom - t.at * (rf.bottom - rf.top);
            let len = yt * 0.5f64.powi(t.rank as i32);
            c.line(rf.x0, y, rf.x0 + len, y, &black);
            c.line(rf.x1 - len, y, rf.x1, y, &black);
        }
        c.rect(rf.x0, rf.top, rf.x1 - rf.x0, rf.bottom - rf.top, None, Some(&black));

        if !spec.meta.x_title.is_empty() {
            let (tx, align) = match theme.title_align {
                TitleAlign::Center => (0.5 * (rf.x0 + rf.x1), 22),
                TitleAlign::End => (rf.x1, 32),
            };
            Latex::new(&spec.meta.x_title, pix(tx), pix(rf.bottom + 54.0), 0.042, theme.font, align)
                .draw(&mut c, &pad);
        }
        if !spec.ratio_title.is_empty() {
            Latex::new(&spec.ratio_title, pix(rf.x0 - 82.0), pix(0.5 * (rf.top + rf.bottom)), 0.036, theme.font, 22)
                .angle(90.0)
                .draw(&mut c, &pad);
        }
    }

    Ok(c)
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
}
