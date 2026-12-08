//! Horizontal measurement summary / forest plot (`hep-fig forest`).
//!
//! Displays a list of independent measurements (signal strengths, cross sections, or physics
//! parameters) with inner statistical and outer total uncertainty bars, an optional vertical
//! reference prediction band, horizontal section dividers, and right-aligned numeric readouts.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::{self, pixel as pix, HorizontalAxis};
use crate::render::marker;
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Latex, Stroke};

use super::{
    dotted_grid, draw_annotations, draw_marker_with_edge, draw_ref_lines, parse_marker,
    resolve_color, LineStyle, Meta, TitleAlign,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig forest <spec.json> --out <file>",
  "fields": {
    "entries": [{
      "label": "string — row label (ROOT TLatex supported)",
      "value": "number — central measured value",
      "stat": "number (optional) — symmetric statistical uncertainty",
      "stat_lo": "number (optional) — downward stat uncertainty (overrides stat)",
      "stat_hi": "number (optional) — upward stat uncertainty (overrides stat)",
      "syst": "number (optional) — symmetric systematic uncertainty (added in quadrature)",
      "syst_lo": "number (optional)", "syst_hi": "number (optional)",
      "tot": "number (optional) — symmetric total uncertainty",
      "tot_lo": "number (optional)", "tot_hi": "number (optional)",
      "color": "#RRGGBB, named colour, or C0..C9 (optional)",
      "marker": "circle (o) | square (s) | diamond (d) | ... | ROOT code (default: 20, or 21 for bold)",
      "marker_edge_color": "colour (optional contrasting outline around markers)",
      "clip_markers": "bool (optional override of top-level clip_markers)",
      "bold": "bool (default: false) — highlight summary/combined row",
      "divider_above": "bool (default: false) — draw horizontal divider above this row"
    }],
    "ref_value": "number (optional) — vertical theory/SM reference value",
    "ref_err": "number (optional) — symmetric uncertainty band around ref_value",
    "ref_label": "string (optional) — legend label for the reference line/band",
    "clip_markers": "bool (default: true)",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "show_values": "bool (default: true) — print numeric values on the right",
    "precision": "integer (default: 2) — decimal places in right-hand column",
    "unit": "string (optional) — unit suffix for right-hand values",
    "x_title": "string", "x_range": "[min, max]",
    "cms_label": "string", "lumi_label": "string"
  }
}"##;

#[derive(Debug, Clone)]
pub struct ForestEntry {
    pub label: String,
    pub value: f64,
    pub stat_lo: Option<f64>,
    pub stat_hi: Option<f64>,
    pub tot_lo: f64,
    pub tot_hi: f64,
    pub color: Color,
    pub marker: i32,
    pub marker_edge_color: Option<Color>,
    pub clip_markers: Option<bool>,
    pub bold: bool,
    pub divider_above: bool,
}

#[derive(Debug, Clone)]
pub struct ForestSpec {
    pub meta: Meta,
    pub entries: Vec<ForestEntry>,
    pub ref_value: Option<f64>,
    pub ref_err: Option<f64>,
    pub ref_label: String,
    pub show_values: bool,
    pub precision: usize,
    pub unit: String,
}

impl ForestSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "Measured value", "", false);
        let theme = meta.theme;
        let arr = v
            .get("entries")
            .and_then(Value::as_array)
            .ok_or("missing array \"entries\"")?;
        if arr.is_empty() {
            return Err("\"entries\" cannot be empty".into());
        }
        let mut entries = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let label = item
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("Entry")
                .to_string();
            let value = item
                .get("value")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("entries[{i}] missing numeric \"value\""))?;
            let f = |k: &str| item.get(k).and_then(Value::as_f64).map(f64::abs);
            let stat = f("stat");
            let stat_lo = f("stat_lo").or(stat);
            let stat_hi = f("stat_hi").or(stat);
            let syst = f("syst");
            let syst_lo = f("syst_lo").or(syst);
            let syst_hi = f("syst_hi").or(syst);
            let tot = f("tot");
            let tot_lo = f("tot_lo")
                .or(tot)
                .unwrap_or_else(|| match (stat_lo, syst_lo) {
                    (Some(a), Some(b)) => a.hypot(b),
                    (Some(a), None) => a,
                    (None, Some(b)) => b,
                    (None, None) => 0.0,
                });
            let tot_hi = f("tot_hi")
                .or(tot)
                .unwrap_or_else(|| match (stat_hi, syst_hi) {
                    (Some(a), Some(b)) => a.hypot(b),
                    (Some(a), None) => a,
                    (None, Some(b)) => b,
                    (None, None) => 0.0,
                });
            let bold = item.get("bold").and_then(Value::as_bool).unwrap_or(false);
            let default_col = if bold {
                Color::BLACK
            } else {
                Color::hex("#1F5A99").unwrap()
            };
            let color = item
                .get("color")
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .unwrap_or(default_col);
            let def_m = if bold { 21 } else { 20 };
            let marker = parse_marker(item.get("marker"), Some(def_m)).unwrap_or(def_m);
            let marker_edge_color = item
                .get("marker_edge_color")
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)));
            let clip_markers = item.get("clip_markers").and_then(Value::as_bool);
            let divider_above = item
                .get("divider_above")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            entries.push(ForestEntry {
                label,
                value,
                stat_lo,
                stat_hi,
                tot_lo,
                tot_hi,
                color,
                marker,
                marker_edge_color,
                clip_markers,
                bold,
                divider_above,
            });
        }
        let ref_value = v.get("ref_value").and_then(Value::as_f64);
        let ref_err = v.get("ref_err").and_then(Value::as_f64).map(f64::abs);
        let ref_label = v
            .get("ref_label")
            .and_then(Value::as_str)
            .unwrap_or("SM prediction")
            .to_string();
        let show_values = v
            .get("show_values")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let precision = v.get("precision").and_then(Value::as_u64).unwrap_or(2) as usize;
        let unit = v
            .get("unit")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(ForestSpec {
            meta,
            entries,
            ref_value,
            ref_err,
            ref_label,
            show_values,
            precision,
            unit,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn format_value(e: &ForestEntry, prec: usize, unit: &str) -> String {
    let eps = 0.5 * 10f64.powi(-(prec as i32));
    let base = if (e.tot_lo - e.tot_hi).abs() <= eps {
        format!("{:.*} #pm {:.*}", prec, e.value, prec, e.tot_hi)
    } else {
        format!(
            "{:.*} ^{{+{:.*}}}_{{-{:.*}}}",
            prec, e.value, prec, e.tot_hi, prec, e.tot_lo
        )
    };
    let with_unit = if unit.is_empty() {
        base
    } else {
        format!("{base} {unit}")
    };
    if e.bold {
        format!("#bf{{{with_unit}}}")
    } else {
        with_unit
    }
}

/// Render a horizontal measurement summary / forest plot.
pub fn draw(spec: &ForestSpec) -> Result<Canvas, String> {
    let n = spec.entries.len();
    let w = spec.meta.width.unwrap_or(960.0);
    let row_h = 46.0;
    let key_band = 42.0;
    let top_px = 58.0;
    let bot_px = 86.0;
    let frame_h = key_band + n as f64 * row_h;
    let h = spec
        .meta
        .height
        .unwrap_or((top_px + frame_h + bot_px).max(400.0));
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();

    let (xmin, xmax) = spec.meta.x_range.unwrap_or_else(|| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for e in &spec.entries {
            lo = lo.min(e.value - e.tot_lo);
            hi = hi.max(e.value + e.tot_hi);
        }
        if let Some(rv) = spec.ref_value {
            let re = spec.ref_err.unwrap_or(0.0);
            lo = lo.min(rv - re);
            hi = hi.max(rv + re);
        }
        let span = (hi - lo).max(0.2);
        (lo - 0.16 * span, hi + 0.16 * span)
    });

    let theme = spec.meta.theme;
    let left_frac = 0.23;
    let right_frac = if spec.show_values { 0.23 } else { 0.04 };
    let f = pad_rect.frame(
        left_frac,
        right_frac,
        bot_px / h,
        top_px / h,
        xmin,
        xmax,
        0.0,
        n as f64,
    );
    let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
    let grid = dotted_grid(&c);
    let xdiv = axis::linear(f.xmin, f.xmax, 508);

    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        Some(Color::WHITE),
        None,
    );

    // X-axis & vertical grid
    HorizontalAxis {
        y: f.bottom,
        left: f.x0,
        right: f.x1,
        pad_w: pad_rect.w,
        pad_h: pad_rect.h,
        divisions: &xdiv,
        tick_size: theme.x_tick_size,
        down: false,
        labels: true,
        label_size: 0.036,
        label_offset: 0.010,
        font: theme.font,
        grid_to: theme.grid.then_some(f.top + key_band),
    }
    .draw(&mut c, &pad, &black, &grid);

    // Clip vertical reference band & points inside the data region (below key_band)
    let data_top = f.top + key_band;
    let data_frame = crate::render::pad::Frame { top: data_top, ..f };
    let mut unclipped_markers: Vec<(i32, f64, f64, f64, Color, Option<Color>)> = Vec::new();
    let eps_x = (xmax - xmin).abs() * 1e-6 + 1e-9;
    c.begin_clip(f.x0, data_top, f.x1 - f.x0, f.bottom - data_top);

    draw_ref_lines(
        &mut c,
        &pad,
        &data_frame,
        &spec.meta.vlines,
        &spec.meta.hlines,
        theme,
    );

    // Optional reference prediction vertical band + line
    let ref_col = Color::hex("#3D9350").unwrap();
    if let Some(rv) = spec.ref_value {
        if let Some(re) = spec.ref_err {
            if re > 0.0 {
                c.root_box(
                    f.px(rv - re),
                    data_top,
                    f.px(rv + re),
                    f.bottom,
                    ref_col,
                    0.20,
                );
            }
        }
        let rpen = LineStyle::Dashed.stroke(&c, ref_col, 1.8);
        let rx = f.px(rv);
        c.line(rx, data_top, rx, f.bottom, &rpen);
    }

    // Alternating subtle row tinting & optional section dividers
    let has_stat = spec
        .entries
        .iter()
        .any(|e| e.stat_lo.is_some() || e.stat_hi.is_some());
    for (i, e) in spec.entries.iter().enumerate() {
        let cy = data_top + (i as f64 + 0.5) * row_h;
        if e.bold {
            c.root_box(
                f.x0,
                cy - 0.5 * row_h,
                f.x1,
                cy + 0.5 * row_h,
                Color(0.94, 0.96, 0.99),
                1.0,
            );
        }
        if e.divider_above {
            let div_y = cy - 0.5 * row_h;
            let div = Stroke::solid(Color(0.55, 0.55, 0.55), 1.3 * c.line_unit());
            c.line(f.x0, div_y, f.x1, div_y, &div);
        }

        // Outer total uncertainty bar with end caps
        let x_val = f.px(e.value);
        let x_lo = f.px(e.value - e.tot_lo);
        let x_hi = f.px(e.value + e.tot_hi);
        let outer_pen = Stroke::solid(e.color, 1.9 * c.line_unit());
        c.line(x_lo, cy, x_hi, cy, &outer_pen);
        let cap = 5.5;
        if e.tot_lo > 0.0 {
            c.line(x_lo, cy - cap, x_lo, cy + cap, &outer_pen);
        }
        if e.tot_hi > 0.0 {
            c.line(x_hi, cy - cap, x_hi, cy + cap, &outer_pen);
        }

        // Inner statistical uncertainty bar (thicker stroke)
        if let (Some(slo), Some(shi)) = (e.stat_lo, e.stat_hi) {
            if slo > 0.0 || shi > 0.0 {
                let inner_pen = Stroke::solid(e.color, 4.4 * c.line_unit());
                c.line(f.px(e.value - slo), cy, f.px(e.value + shi), cy, &inner_pen);
            }
        }

        // Point marker
        let msz = if e.bold { 1.45 } else { 1.3 };
        let cm = e.clip_markers.unwrap_or(spec.meta.clip_markers);
        if cm {
            draw_marker_with_edge(
                &mut c,
                e.marker,
                x_val,
                cy,
                msz,
                e.color,
                e.marker_edge_color,
            );
        } else if e.value >= xmin - eps_x && e.value <= xmax + eps_x {
            unclipped_markers.push((e.marker, x_val, cy, msz, e.color, e.marker_edge_color));
        }
    }
    draw_annotations(
        &mut c,
        &pad,
        &pad_rect,
        &data_frame,
        &spec.meta.annotations,
        theme.font,
        true,
    );
    c.end_clip();

    // Horizontal legend strip inside top of frame (guaranteed zero overlap with points)
    let sep = Stroke::solid(Color(0.82, 0.82, 0.82), c.line_unit());
    c.line(f.x0, data_top, f.x1, data_top, &sep);
    let key_y = f.top + 0.5 * key_band;
    let key_sz = 0.032;
    let mut kx = f.x0 + 16.0;
    let ex_col = Color::hex("#1F5A99").unwrap();
    if has_stat {
        let outer = Stroke::solid(ex_col, 1.9 * c.line_unit());
        let inner = Stroke::solid(ex_col, 4.4 * c.line_unit());
        c.line(kx, key_y, kx + 32.0, key_y, &outer);
        c.line(kx + 8.0, key_y, kx + 24.0, key_y, &inner);
        marker::draw(&mut c, 20, kx + 16.0, key_y, 1.2, ex_col);
        let lbl = "Stat. (thick) / Total (thin)";
        Latex::new(lbl, pix(kx + 40.0), pix(key_y), key_sz, theme.font, 12).draw(&mut c, &pad);
        kx += 56.0
            + Latex::new(lbl, 0.0, 0.0, key_sz, theme.font, 12)
                .size(&pad)
                .width;
    } else {
        let outer = Stroke::solid(ex_col, 1.9 * c.line_unit());
        c.line(kx, key_y, kx + 28.0, key_y, &outer);
        marker::draw(&mut c, 20, kx + 14.0, key_y, 1.2, ex_col);
        let lbl = "Measurement #pm Total";
        Latex::new(lbl, pix(kx + 36.0), pix(key_y), key_sz, theme.font, 12).draw(&mut c, &pad);
        kx += 52.0
            + Latex::new(lbl, 0.0, 0.0, key_sz, theme.font, 12)
                .size(&pad)
                .width;
    }
    if spec.ref_value.is_some() {
        if spec.ref_err.unwrap_or(0.0) > 0.0 {
            c.root_box(kx, key_y - 8.0, kx + 24.0, key_y + 8.0, ref_col, 0.22);
        }
        let rpen = LineStyle::Dashed.stroke(&c, ref_col, 1.8);
        c.line(kx + 12.0, key_y - 9.0, kx + 12.0, key_y + 9.0, &rpen);
        Latex::new(
            &spec.ref_label,
            pix(kx + 32.0),
            pix(key_y),
            key_sz,
            theme.font,
            12,
        )
        .draw(&mut c, &pad);
    }

    // Frame outline + top/bottom x-ticks
    let xt = theme.x_tick_size * (f.x1 - f.x0) / pad_rect.w * pad_rect.h;
    for t in &xdiv.ticks {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        let len = xt * 0.5f64.powi(t.rank as i32);
        c.line(x, f.bottom - len, x, f.bottom, &black);
        c.line(x, f.top, x, f.top + len * 0.65, &black);
    }
    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        None,
        Some(&black),
    );
    for (m, x_val, cy, msz, col, edge) in unclipped_markers {
        draw_marker_with_edge(&mut c, m, x_val, cy, msz, col, edge);
    }
    draw_annotations(
        &mut c,
        &pad,
        &pad_rect,
        &data_frame,
        &spec.meta.annotations,
        theme.font,
        false,
    );

    // Left-hand row labels (auto-fitted into left margin)
    let left_avail = (f.x0 - 24.0).max(80.0);
    let mut lsz = 0.036;
    let max_lw = spec
        .entries
        .iter()
        .map(|e| {
            let txt = if e.bold {
                format!("#bf{{{}}}", e.label)
            } else {
                e.label.clone()
            };
            Latex::new(&txt, 0.0, 0.0, lsz, theme.font, 32)
                .size(&pad)
                .width
        })
        .fold(0.0f64, f64::max);
    if max_lw > left_avail && max_lw > 0.0 {
        lsz *= left_avail / max_lw;
    }
    for (i, e) in spec.entries.iter().enumerate() {
        let cy = data_top + (i as f64 + 0.5) * row_h;
        let txt = if e.bold {
            format!("#bf{{{}}}", e.label)
        } else {
            e.label.clone()
        };
        Latex::new(&txt, pix(f.x0 - 12.0), pix(cy), lsz, theme.font, 32).draw(&mut c, &pad);
        if e.divider_above {
            let div_y = cy - 0.5 * row_h;
            let div = Stroke::solid(Color(0.75, 0.75, 0.75), c.line_unit());
            c.line(18.0, div_y, f.x0 - 6.0, div_y, &div);
            if spec.show_values {
                c.line(f.x1 + 6.0, div_y, w - 16.0, div_y, &div);
            }
        }
    }

    // Right-hand numeric column
    if spec.show_values {
        let right_avail = (w - f.x1 - 24.0).max(80.0);
        let formatted: Vec<String> = spec
            .entries
            .iter()
            .map(|e| format_value(e, spec.precision, &spec.unit))
            .collect();
        let mut rsz = 0.034;
        let max_rw = formatted
            .iter()
            .map(|s| {
                Latex::new(s, 0.0, 0.0, rsz, theme.font, 12)
                    .size(&pad)
                    .width
            })
            .fold(0.0f64, f64::max);
        if max_rw > right_avail && max_rw > 0.0 {
            rsz *= right_avail / max_rw;
        }
        for (i, txt) in formatted.iter().enumerate() {
            let cy = data_top + (i as f64 + 0.5) * row_h;
            Latex::new(txt, pix(f.x1 + 14.0), pix(cy), rsz, theme.font, 12).draw(&mut c, &pad);
        }
    }

    // Header aligned across full plot area (left of frame to right of value column)
    let hdr_y = pix(f.top - 10.0);
    if !spec.meta.cms_label.is_empty() {
        Latex::new(
            &spec.meta.cms_label,
            pix(f.x0),
            hdr_y,
            0.042,
            theme.font,
            11,
        )
        .draw(&mut c, &pad);
    }
    if !spec.meta.lumi_label.is_empty() {
        let rx = if spec.show_values { w - 18.0 } else { f.x1 };
        Latex::new(&spec.meta.lumi_label, pix(rx), hdr_y, 0.040, theme.font, 31).draw(&mut c, &pad);
    }
    if !spec.meta.x_title.is_empty() {
        let (tx, align) = match theme.title_align {
            TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
            TitleAlign::End => (f.x1, 32),
        };
        Latex::new(
            &spec.meta.x_title,
            pix(tx),
            pix(f.bottom + 54.0),
            0.042,
            theme.font,
            align,
        )
        .draw(&mut c, &pad);
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_forest_summary_with_ref_band() {
        let json = r#"{
            "x_title": "Signal strength #mu",
            "ref_value": 1.0,
            "ref_err": 0.05,
            "entries": [
                {"label": "Channel A", "value": 1.08, "stat": 0.14, "syst": 0.10},
                {"label": "Channel B", "value": 0.94, "stat": 0.16, "syst": 0.09},
                {"label": "Combined", "value": 1.02, "stat": 0.10, "syst": 0.07, "bold": true, "divider_above": true}
            ]
        }"#;
        let spec = ForestSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Combined") && svg.contains("SM prediction"));
    }

    #[test]
    fn supports_named_markers_outlines_vlines_and_annotations() {
        let json = r#"{
            "x_title": "Signal strength #mu",
            "clip_markers": false,
            "vlines": [{"x": 1.0, "label": "SM", "color": "seagreen"}],
            "annotations": [{"text": "Run 2 + Run 3", "x": 0.85, "y": 0.88, "coords": "axes"}],
            "entries": [
                {"label": "Channel A", "value": 1.08, "stat": 0.14, "syst": 0.10, "marker": "diamond", "marker_edge_color": "white"},
                {"label": "Combined", "value": 1.02, "stat": 0.10, "syst": 0.07, "bold": true, "marker": "square"}
            ]
        }"#;
        let spec = ForestSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Run 2 + Run 3"));
    }
}
