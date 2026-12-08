//! 1D continuous-axis histogram overlay & systematic shape comparison (`hep-fig overlay`).
//!
//! Draws stepped histograms with optional translucent uncertainty bands, optional unit-area
//! normalization, and an optional lower ratio panel comparing each series against a reference.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::{self, pixel as pix, HorizontalAxis, Side, VerticalAxis};
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Latex, Stroke};

use super::{
    dotted_grid, draw_annotations, draw_axes_with_grid, draw_grid_lines, draw_meta_header,
    draw_ref_lines, json_f64_vec, json_opt_f64_vec, place_legend, redraw_frame_ticks, Experiment,
    LabelLoc, LegendObstacles, LegendPos, LineStyle, Meta, RichLegendItem, TitleAlign, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig overlay <spec.json> --out <file>",
  "fields": {
    "edges": "number[] — strictly increasing bin edges (length N + 1)",
    "series": [{
      "label": "string — legend label (ROOT TLatex supported)",
      "values": "number[] — bin contents (length N)",
      "errors": "number[] (optional) — per-bin symmetric uncertainties",
      "color": "#RRGGBB, named colour, or C0..C9 (optional; defaults to theme palette)",
      "style": "solid | dashed | dotted | dashdot (default: solid)",
      "fill_alpha": "number 0..1 (optional; translucent band or fill opacity)"
    }],
    "normalize": "bool (default: false) — scale each series to unit sum for shape comparison",
    "ratio": "bool (default: true when >= 2 series) — draw lower ratio pad",
    "ratio_ref": "integer (default: 0) — index of reference series in ratio denominator",
    "ratio_title": "string (default: Ratio)",
    "ratio_range": "[min, max] (optional)",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "top-right (default) | auto | top-left | bottom-right | bottom-left | top-center | none",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "legend_entries": "[{label, fill, fill_alpha, band_lines, line, style, line_width, marker, marker_size, marker_edge_color}]",
    "x_title": "string", "y_title": "string", "title": "string", "log_x": "bool", "log_y": "bool",
    "x_range": "[min, max]", "y_range": "[min, max]",
    "grid": "bool", "grid_x": "bool", "grid_y": "bool", "minor_grid": "bool",
    "grid_style": "dotted | dashed | solid | dashdot", "grid_color": "colour", "grid_width": "number", "grid_alpha": "number 0..1",
    "experiment": "cms | atlas | lhcb | alice | dune | none",
    "status": "string (e.g. Preliminary, Simulation, '')",
    "label_loc": "0..5 or above | top-left | top-right | atlas",
    "cms_label": "string", "lumi_label": "string", "extra_lines": "string[]",
    "width": "number 400..2400 (default: 900)", "height": "number 320..2000 (default: 780 with ratio, 700 without)"
  }
}"##;

#[derive(Debug, Clone)]
pub struct OverlaySeries {
    pub label: String,
    pub values: Vec<f64>,
    pub errors: Option<Vec<f64>>,
    pub color: Color,
    pub style: LineStyle,
    pub fill_alpha: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct OverlaySpec {
    pub meta: Meta,
    pub edges: Vec<f64>,
    pub series: Vec<OverlaySeries>,
    pub normalize: bool,
    pub ratio: bool,
    pub ratio_ref: usize,
    pub ratio_title: String,
    pub ratio_range: Option<(f64, f64)>,
    pub legend_pos: LegendPos,
}

impl OverlaySpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let normalize = v.get("normalize").and_then(Value::as_bool).unwrap_or(false);
        let default_y = if normalize {
            "Normalized events"
        } else {
            "Events"
        };
        let meta = Meta::from_json(&v, "Observable", default_y, false);
        let theme = meta.theme;
        let edges = json_f64_vec(&v, "edges")?;
        if edges.len() < 2 {
            return Err("\"edges\" must have at least 2 entries".into());
        }
        if edges
            .windows(2)
            .any(|w| w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater))
        {
            return Err("\"edges\" must be strictly increasing".into());
        }
        let n = edges.len() - 1;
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
                .unwrap_or("Series")
                .to_string();
            let values = json_f64_vec(item, "values")?;
            if values.len() != n {
                return Err(format!(
                    "series[{i}].values has length {}, expected {n}",
                    values.len()
                ));
            }
            let errors = json_opt_f64_vec(item, "errors")?;
            if let Some(ref e) = errors {
                if e.len() != n {
                    return Err(format!(
                        "series[{i}].errors has length {}, expected {n}",
                        e.len()
                    ));
                }
            }
            let color = theme.parse_color(item.get("color").and_then(Value::as_str), i);
            let style =
                LineStyle::parse(item.get("style").and_then(Value::as_str), LineStyle::Solid);
            let fill_alpha = item
                .get("fill_alpha")
                .and_then(Value::as_f64)
                .map(|a| a.clamp(0.0, 1.0));
            series.push(OverlaySeries {
                label,
                values,
                errors,
                color,
                style,
                fill_alpha,
            });
        }
        let ratio = v
            .get("ratio")
            .and_then(Value::as_bool)
            .unwrap_or(series.len() >= 2)
            && series.len() >= 2;
        let ratio_ref = v.get("ratio_ref").and_then(Value::as_u64).unwrap_or(0) as usize;
        if ratio && ratio_ref >= series.len() {
            return Err(format!(
                "ratio_ref {ratio_ref} out of range (0..{})",
                series.len()
            ));
        }
        let ratio_title = v
            .get("ratio_title")
            .and_then(Value::as_str)
            .unwrap_or("Ratio")
            .to_string();
        let ratio_range = v
            .get("ratio_range")
            .and_then(Value::as_array)
            .and_then(|a| {
                let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
                (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
            });
        let legend_pos = LegendPos::parse(
            v.get("legend_pos").and_then(Value::as_str),
            LegendPos::TopRight,
        );
        Ok(OverlaySpec {
            meta,
            edges,
            series,
            normalize,
            ratio,
            ratio_ref,
            ratio_title,
            ratio_range,
            legend_pos,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Build the step-histogram polyline vertices across `edges` and `vals` in canvas pixels.
fn step_points(
    edges: &[f64],
    vals: &[f64],
    f: &crate::render::pad::Frame,
    clamp_lo: f64,
) -> Vec<(f64, f64)> {
    let mut pts = Vec::with_capacity(2 * vals.len());
    for (i, &v) in vals.iter().enumerate() {
        let y = if f.logy { v.max(clamp_lo) } else { v };
        let py = f.py(f.uy(y));
        pts.push((f.px(f.ux(edges[i])), py));
        pts.push((f.px(f.ux(edges[i + 1])), py));
    }
    pts
}

/// Render a 1D histogram overlay with optional lower ratio pad.
pub fn draw(spec: &OverlaySpec) -> Result<Canvas, String> {
    let w = spec.meta.width.unwrap_or(W);
    let h = spec
        .meta
        .height
        .unwrap_or(if spec.ratio { 780.0 } else { 700.0 });
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();

    // Optionally normalize every series to unit sum
    let scaled: Vec<(Vec<f64>, Option<Vec<f64>>)> = spec
        .series
        .iter()
        .map(|s| {
            let sum: f64 = s.values.iter().copied().filter(|v| v.is_finite()).sum();
            let k = if spec.normalize && sum > 0.0 {
                1.0 / sum
            } else {
                1.0
            };
            let vals = s.values.iter().map(|v| v * k).collect();
            let errs = s.errors.as_ref().map(|e| e.iter().map(|v| v * k).collect());
            (vals, errs)
        })
        .collect();

    let (xmin, xmax) = spec
        .meta
        .x_range
        .unwrap_or((spec.edges[0], *spec.edges.last().unwrap()));
    let mut yhi = f64::NEG_INFINITY;
    let mut ylo_pos = f64::INFINITY;
    for (vals, errs) in &scaled {
        for (i, &v) in vals.iter().enumerate() {
            let e = errs.as_ref().map(|er| er[i]).unwrap_or(0.0);
            if v.is_finite() {
                yhi = yhi.max(v + e);
                if v > 0.0 {
                    ylo_pos = ylo_pos.min((v - e).max(v * 0.5));
                }
            }
        }
    }
    if !yhi.is_finite() || yhi <= 0.0 {
        yhi = 1.0;
    }
    let theme = spec.meta.theme;
    let (ymin, ymax) = spec.meta.y_range.unwrap_or_else(|| {
        if spec.meta.log_y {
            let lo = if ylo_pos.is_finite() && ylo_pos > 0.0 {
                10f64.powf((ylo_pos * 0.4).log10().floor())
            } else {
                1e-3 * yhi
            };
            (
                lo,
                yhi * if theme.label_loc.is_inside() {
                    35.0
                } else {
                    20.0
                },
            )
        } else {
            (
                0.0,
                yhi * if theme.label_loc.is_inside() {
                    1.48
                } else {
                    1.38
                },
            )
        }
    });

    let has_above_header = match theme.label_loc {
        LabelLoc::AboveLeft | LabelLoc::Split => {
            !spec.meta.cms_label.is_empty() || !spec.meta.lumi_label.is_empty()
        }
        LabelLoc::InsideTopLeft if theme.experiment == Experiment::Cms => {
            !spec.meta.lumi_label.is_empty()
        }
        _ => false,
    };
    let title_above_header = !spec.meta.title.is_empty() && has_above_header;
    let top_margin = if title_above_header { 0.135 } else { 0.08 };
    let bottom_margin = if spec.ratio { 0.34 } else { 0.13 };
    let mut f = pad_rect.frame(
        0.14,
        0.04,
        bottom_margin,
        top_margin,
        xmin,
        xmax,
        ymin,
        ymax,
    );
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
        !spec.ratio,
        theme,
        spec.meta.grid,
    );

    let clamp_lo = if f.logy { f.ymin * 0.5 } else { f.ymin };
    let mut obstacles = LegendObstacles::default();
    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);

    draw_ref_lines(
        &mut c,
        &pad,
        &f,
        &spec.meta.vlines,
        &spec.meta.hlines,
        theme,
    );

    // 1. Optional fills or translucent uncertainty bands
    for (s, (vals, errs)) in spec.series.iter().zip(&scaled) {
        if let Some(errs) = errs {
            let alpha = s.fill_alpha.unwrap_or(0.20);
            if alpha > 0.0 {
                for i in 0..vals.len() {
                    let lo = (vals[i] - errs[i]).max(clamp_lo);
                    let hi = (vals[i] + errs[i]).max(clamp_lo);
                    if hi > lo {
                        let (x0, x1) = (f.px(f.ux(spec.edges[i])), f.px(f.ux(spec.edges[i + 1])));
                        let (py0, py1) = (f.py(f.uy(hi)), f.py(f.uy(lo)));
                        c.root_box(x0, py0, x1, py1, s.color, alpha);
                        obstacles.push_rect(x0, py0, x1, py1, 0.7);
                    }
                }
            }
        } else if let Some(alpha) = s.fill_alpha {
            if alpha > 0.0 {
                for (i, &v) in vals.iter().enumerate() {
                    let y = v.max(clamp_lo);
                    if y > clamp_lo {
                        let (x0, x1) = (f.px(f.ux(spec.edges[i])), f.px(f.ux(spec.edges[i + 1])));
                        let py = f.py(f.uy(y));
                        c.root_box(x0, py, x1, f.bottom, s.color, alpha);
                        obstacles.push_rect(x0, py, x1, f.bottom, 0.65);
                    }
                }
            }
        }
    }

    // 2. Step histogram outlines
    for (s, (vals, _)) in spec.series.iter().zip(&scaled) {
        let pts = step_points(&spec.edges, vals, &f, clamp_lo);
        let pen = s.style.stroke(&c, s.color, 2.4);
        c.polyline(&pts, &pen);
        obstacles.push_polyline(pts, 1.0);
        for (i, &v) in vals.iter().enumerate() {
            let y = v.max(clamp_lo);
            if y > clamp_lo {
                obstacles.push_rect(
                    f.px(f.ux(spec.edges[i])),
                    f.py(f.uy(y)),
                    f.px(f.ux(spec.edges[i + 1])),
                    f.bottom,
                    0.15,
                );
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

    if !spec.meta.title.is_empty() {
        let title_size = if title_above_header { 0.038 } else { 0.040 };
        let title_y = if title_above_header {
            let header_h = (0.042 * pad.height * 1.10).max(24.0);
            (f.top - 10.0 - header_h - 8.0).max(title_size * pad.height + 6.0)
        } else {
            f.top - 12.0
        };
        Latex::new(
            &spec.meta.title,
            pix(0.5 * (f.x0 + f.x1)),
            pix(title_y),
            title_size,
            theme.font,
            21,
        )
        .draw(&mut c, &pad);
    }

    // Legend box
    let items: Vec<RichLegendItem> = spec
        .series
        .iter()
        .map(|s| {
            let fill = if s.errors.is_some() {
                Some((s.color, s.fill_alpha.unwrap_or(0.20)))
            } else {
                s.fill_alpha.filter(|&a| a > 0.0).map(|a| (s.color, a))
            };
            RichLegendItem {
                label: s.label.clone(),
                fill,
                band_lines: None,
                line: Some((s.color, 2.4, s.style)),
                marker: None,
                marker_edge: None,
            }
        })
        .collect();
    place_legend(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta,
        header_bot,
        spec.legend_pos,
        &items,
        0.032,
        18.0,
        &obstacles,
    );

    // Lower ratio pad
    if spec.ratio {
        let (ref_vals, ref_errs) = &scaled[spec.ratio_ref];
        let mut rmin = 1.0f64;
        let mut rmax = 1.0f64;
        for (idx, (vals, errs)) in scaled.iter().enumerate() {
            if idx == spec.ratio_ref {
                if let Some(re) = ref_errs {
                    for (i, &rv) in ref_vals.iter().enumerate() {
                        if rv > 0.0 {
                            let rel = (re[i] / rv).abs();
                            rmin = rmin.min(1.0 - rel);
                            rmax = rmax.max(1.0 + rel);
                        }
                    }
                }
                continue;
            }
            for (i, &v) in vals.iter().enumerate() {
                let rv = ref_vals[i];
                if rv > 0.0 && v.is_finite() {
                    let r = v / rv;
                    let dr = errs.as_ref().map(|e| e[i] / rv).unwrap_or(0.0);
                    rmin = rmin.min(r - dr);
                    rmax = rmax.max(r + dr);
                }
            }
        }
        let (ry_lo, ry_hi) = spec.ratio_range.unwrap_or_else(|| {
            let dev = (1.0 - rmin).max(rmax - 1.0).max(0.12);
            let pad_dev = (dev * 1.25).clamp(0.15, 0.95);
            ((1.0 - pad_dev).max(0.0), 1.0 + pad_dev)
        });

        let mut rf = pad_rect.frame(0.14, 0.04, 0.12, 0.69, xmin, xmax, ry_lo, ry_hi);
        rf.logx = spec.meta.log_x;
        let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
        let no_grid = dotted_grid(&c);
        c.rect(
            rf.x0,
            rf.top,
            rf.x1 - rf.x0,
            rf.bottom - rf.top,
            Some(Color::WHITE),
            None,
        );

        let xdiv = if rf.logx {
            axis::log(rf.xmin, rf.xmax, 6, (rf.x1 - rf.x0) / pad_rect.w)
        } else {
            axis::linear(rf.xmin, rf.xmax, 510)
        };
        let ydiv = axis::linear(rf.ymin, rf.ymax, 505);

        draw_grid_lines(
            &mut c,
            &rf,
            &xdiv,
            &ydiv,
            spec.meta.grid,
            Color(0.75, 0.75, 0.75),
            1.0,
        );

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
            grid_to: None,
        }
        .draw(&mut c, &pad, &black, &no_grid);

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
            grid_to: None,
        }
        .draw(&mut c, &pad, &black, &no_grid);

        c.begin_clip(rf.x0, rf.top, rf.x1 - rf.x0, rf.bottom - rf.top);

        // Continue any vertical cut lines into the ratio pad (without repeating labels)
        for rl in &spec.meta.vlines {
            if rf.logx && rl.pos <= 0.0 {
                continue;
            }
            let u = rf.ux(rl.pos);
            if u >= rf.ux_min() && u <= rf.ux_max() && !rl.style.is_none() {
                let x = rf.px(u);
                let pen = rl.style.stroke(&c, rl.color, rl.width);
                c.line(x, rf.top, x, rf.bottom, &pen);
            }
        }

        // Reference relative uncertainty band around 1.0
        if let Some(re) = ref_errs {
            let ref_col = spec.series[spec.ratio_ref].color;
            for (i, &rv) in ref_vals.iter().enumerate() {
                if rv > 0.0 && re[i] > 0.0 {
                    let rel = re[i] / rv;
                    c.root_box(
                        rf.px(rf.ux(spec.edges[i])),
                        rf.py(1.0 + rel),
                        rf.px(rf.ux(spec.edges[i + 1])),
                        rf.py(1.0 - rel),
                        ref_col,
                        0.22,
                    );
                }
            }
        }
        // Dashed unity line
        let unity = LineStyle::Dashed.stroke(&c, Color(0.35, 0.35, 0.35), 1.4);
        let y1 = rf.py(1.0);
        c.line(rf.x0, y1, rf.x1, y1, &unity);

        // Ratio curves for every non-reference series
        for (idx, (s, (vals, errs))) in spec.series.iter().zip(&scaled).enumerate() {
            if idx == spec.ratio_ref {
                continue;
            }
            let pen = s.style.stroke(&c, s.color, 2.2);
            let mut seg = Vec::new();
            for (i, &v) in vals.iter().enumerate() {
                let rv = ref_vals[i];
                if rv > 0.0 && v.is_finite() {
                    let r = v / rv;
                    let py = rf.py(r);
                    let x0 = rf.px(rf.ux(spec.edges[i]));
                    let x1 = rf.px(rf.ux(spec.edges[i + 1]));
                    seg.push((x0, py));
                    seg.push((x1, py));
                    if let Some(er) = errs {
                        if er[i] > 0.0 {
                            let dr = er[i] / rv;
                            let xm = 0.5 * (x0 + x1);
                            let ep = Stroke::solid(s.color, 1.4 * c.line_unit());
                            c.line(xm, rf.py(r - dr), xm, rf.py(r + dr), &ep);
                        }
                    }
                } else if !seg.is_empty() {
                    c.polyline(&seg, &pen);
                    seg.clear();
                }
            }
            if !seg.is_empty() {
                c.polyline(&seg, &pen);
            }
        }
        c.end_clip();

        // Crisp ticks & border on ratio frame matching theme proportions
        let xt = theme.x_tick_size * (rf.x1 - rf.x0) / pad_rect.w * pad_rect.h;
        for t in &xdiv.ticks {
            let x = rf.x0 + t.at * (rf.x1 - rf.x0);
            let len = xt * 0.5f64.powi(t.rank as i32);
            c.line(x, rf.bottom - len, x, rf.bottom, &black);
            c.line(x, rf.top, x, rf.top + len, &black);
        }
        let yt = (theme.y_tick_size * 0.9) * (rf.bottom - rf.top) / pad_rect.h * pad_rect.w;
        for t in &ydiv.ticks {
            let y = rf.bottom - t.at * (rf.bottom - rf.top);
            let len = yt * 0.5f64.powi(t.rank as i32);
            c.line(rf.x0, y, rf.x0 + len, y, &black);
            c.line(rf.x1 - len, y, rf.x1, y, &black);
        }
        c.rect(
            rf.x0,
            rf.top,
            rf.x1 - rf.x0,
            rf.bottom - rf.top,
            None,
            Some(&black),
        );

        if !spec.meta.x_title.is_empty() {
            let (tx, align) = match theme.title_align {
                TitleAlign::Center => (0.5 * (rf.x0 + rf.x1), 22),
                TitleAlign::End => (rf.x1, 32),
            };
            let ty = (rf.bottom + 54.0 * (h / 780.0).clamp(0.75, 1.15)).min(h - 14.0);
            Latex::new(
                &spec.meta.x_title,
                pix(tx),
                pix(ty),
                0.042,
                theme.font,
                align,
            )
            .draw(&mut c, &pad);
        }
        if !spec.ratio_title.is_empty() {
            let rx = (rf.x0 - (82.0 * (w / W).clamp(0.75, 1.15))).max(18.0);
            Latex::new(
                &spec.ratio_title,
                pix(rx),
                pix(0.5 * (rf.top + rf.bottom)),
                0.036,
                theme.font,
                22,
            )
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
    fn draws_overlay_with_ratio_pad() {
        let json = r#"{
            "edges": [0, 50, 100, 150, 200],
            "x_title": "Leading jet p_{T} [GeV]",
            "y_title": "Normalized events",
            "normalize": true,
            "series": [
                {"label": "Nominal", "values": [100, 240, 130, 50], "errors": [10, 15, 11, 7]},
                {"label": "JES up", "values": [88, 228, 145, 62], "style": "dashed"},
                {"label": "JES down", "values": [114, 248, 118, 41], "style": "dotted"}
            ]
        }"#;
        let spec = OverlaySpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Nominal") && svg.contains("JES up"));
    }

    #[test]
    fn auto_legend_dodges_right_peak_with_vlines_and_annotations() {
        let json = r#"{
            "experiment": "none",
            "edges": [0, 50, 100, 150, 200],
            "y_range": [0.0, 260.0],
            "legend_pos": "auto",
            "legend_alpha": 0.82,
            "vlines": [{"x": 100, "label": "Cut", "color": "crimson"}],
            "annotations": [{"text": "High pT tail", "x": 160, "y": 180, "color": "navy"}],
            "series": [
                {"label": "Nominal", "values": [10, 20, 190, 240], "errors": [3, 4, 14, 15]},
                {"label": "Alt", "values": [12, 18, 175, 225], "style": "dashed"}
            ]
        }"#;
        let spec = OverlaySpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Cut") && svg.contains("High pT tail"));
        let tag_pos = svg.find("Nominal").unwrap();
        let snippet = &svg[tag_pos.saturating_sub(140)..tag_pos];
        let x_val: f64 = snippet
            .rsplit("x=\"")
            .next()
            .and_then(|s| s.split('"').next())
            .and_then(|s| s.parse().ok())
            .unwrap();
        assert!(
            x_val < 450.0,
            "expected auto-legend on left away from right peak, got x={x_val}"
        );
    }

    #[test]
    fn honors_custom_width_height_and_experiment_theme_on_both_pads() {
        let json = r#"{
            "experiment": "atlas",
            "status": "Internal",
            "title": "ATLAS Shape Comparison",
            "width": 1100,
            "height": 620,
            "edges": [0, 50, 100, 150, 200],
            "x_title": "p_{T} [GeV]",
            "y_title": "Events",
            "ratio_title": "Alt / Nom",
            "series": [
                {"label": "Nominal", "values": [100, 200, 150, 80], "errors": [10, 14, 12, 9]},
                {"label": "Var", "values": [95, 210, 142, 86], "style": "dashed"}
            ]
        }"#;
        let spec = OverlaySpec::from_json(json).unwrap();
        let canvas = draw(&spec).unwrap();
        assert!((canvas.width() - 1100.0).abs() < 1e-6 && (canvas.height() - 620.0).abs() < 1e-6);
        let svg = canvas.svg();
        assert!(!svg.contains("NaN"));
        assert!(
            svg.contains("ATLAS")
                && svg.contains("ATLAS Shape Comparison")
                && svg.contains("Alt / Nom")
        );
        // ATLAS default grid is false -> neither main nor ratio pad should emit dotted grid lines
        assert!(!svg.contains("stroke=\"#bfbfbf\""));

        // LHCb serif font should apply to both pads (including ratio_title)
        let lhcb = json.replace("\"atlas\"", "\"lhcb\"");
        let svg_l = draw(&OverlaySpec::from_json(&lhcb).unwrap()).unwrap().svg();
        assert!(svg_l.contains("TeX Gyre Termes") && svg_l.contains("LHCb"));
    }
}
