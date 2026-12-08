//! Invariant-mass / observable fit with component PDFs and lower pull pad (`hep-fig massfit`).
//!
//! Draws binned data points with Poisson error bars, a smooth total fit curve, optional shaded or
//! styled component PDFs (signal peak, combinatorial/peaking backgrounds), and a lower pull panel
//! `(Data - Fit) / σ` with ±1σ / ±2σ reference bands. Pairs naturally with `--experiment lhcb`,
//! `cms`, `atlas`, or `alice`.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::{self, pixel as pix, HorizontalAxis, Side, VerticalAxis};
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Latex, Stroke};

use super::{
    dotted_grid, draw_annotations, draw_axes_with_grid, draw_marker_with_edge, draw_meta_header,
    draw_ref_lines, json_f64_vec, json_opt_f64_vec, parse_marker, place_legend, redraw_frame_ticks,
    resolve_color, Experiment, LegendObstacles, LegendPos, LineStyle, Meta, RichLegendItem,
    TitleAlign, W,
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

fn interp(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    if x <= xs[0] {
        return ys[0];
    }
    if x >= *xs.last().unwrap() {
        return *ys.last().unwrap();
    }
    let idx = xs.partition_point(|&v| v < x).clamp(1, xs.len() - 1);
    let (x0, x1) = (xs[idx - 1], xs[idx]);
    let t = if x1 > x0 { (x - x0) / (x1 - x0) } else { 0.0 };
    ys[idx - 1] + t * (ys[idx] - ys[idx - 1])
}

impl MassFitSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "Invariant mass [GeV]", "Candidates / bin", false);
        let theme = meta.theme;

        let (x, x_hw) = if let Some(edges) = json_opt_f64_vec(&v, "edges")? {
            if edges.len() < 2
                || edges
                    .windows(2)
                    .any(|w| w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater))
            {
                return Err("\"edges\" must be strictly increasing with >= 2 values".into());
            }
            let x = edges.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
            let hw = edges.windows(2).map(|w| 0.5 * (w[1] - w[0])).collect();
            (x, hw)
        } else {
            let x = json_f64_vec(&v, "x")?;
            if x.len() < 2 {
                return Err("\"x\" requires at least 2 points".into());
            }
            let hw = (0..x.len())
                .map(|i| {
                    if i + 1 < x.len() {
                        0.5 * (x[i + 1] - x[i]).abs()
                    } else {
                        0.5 * (x[i] - x[i - 1]).abs()
                    }
                })
                .collect();
            (x, hw)
        };
        let n = x.len();
        let counts = json_f64_vec(&v, "counts")?;
        if counts.len() != n {
            return Err(format!(
                "\"counts\" length {} does not match {n} bins",
                counts.len()
            ));
        }
        let errors = match json_opt_f64_vec(&v, "errors")? {
            Some(e) => {
                if e.len() != n {
                    return Err(format!(
                        "\"errors\" length {} does not match {n} bins",
                        e.len()
                    ));
                }
                e
            }
            None => counts.iter().map(|&c| c.max(1.0).sqrt()).collect(),
        };
        let data_label = v
            .get("data_label")
            .and_then(Value::as_str)
            .unwrap_or("Data")
            .to_string();
        let data_marker =
            parse_marker(v.get("data_marker").or_else(|| v.get("marker")), Some(20)).unwrap_or(20);
        let data_marker_size = v
            .get("data_marker_size")
            .or_else(|| v.get("marker_size"))
            .and_then(Value::as_f64)
            .unwrap_or(0.95)
            .clamp(0.2, 4.0);
        let data_marker_edge_color = v
            .get("data_marker_edge_color")
            .or_else(|| v.get("marker_edge_color"))
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)));

        let fit_x = json_f64_vec(&v, "fit_x")?;
        let fit_y = json_f64_vec(&v, "fit_y")?;
        if fit_x.len() < 2 || fit_x.len() != fit_y.len() {
            return Err("\"fit_x\" and \"fit_y\" must have equal length >= 2".into());
        }
        let fit_label = v
            .get("fit_label")
            .and_then(Value::as_str)
            .unwrap_or("Total fit")
            .to_string();
        let fit_color = theme.parse_color(v.get("fit_color").and_then(Value::as_str), 0);

        let mut components = Vec::new();
        if let Some(arr) = v.get("components").and_then(Value::as_array) {
            for (i, item) in arr.iter().enumerate() {
                let label = item
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("Component")
                    .to_string();
                let cx = json_opt_f64_vec(item, "x")?.unwrap_or_else(|| fit_x.clone());
                let cy = json_f64_vec(item, "y")?;
                if cx.len() != cy.len() || cx.len() < 2 {
                    return Err(format!("components[{i}] x/y length mismatch"));
                }
                let color = theme.parse_color(item.get("color").and_then(Value::as_str), i + 1);
                let style =
                    LineStyle::parse(item.get("style").and_then(Value::as_str), LineStyle::Dashed);
                let fill_alpha = item
                    .get("fill_alpha")
                    .and_then(Value::as_f64)
                    .map(|a| a.clamp(0.0, 1.0));
                components.push(FitComponent {
                    label,
                    x: cx,
                    y: cy,
                    color,
                    style,
                    fill_alpha,
                });
            }
        }

        let pulls = match json_opt_f64_vec(&v, "pulls")? {
            Some(p) => {
                if p.len() != n {
                    return Err(format!(
                        "\"pulls\" length {} does not match {n} bins",
                        p.len()
                    ));
                }
                p
            }
            None => (0..n)
                .map(|i| {
                    let pred = interp(&fit_x, &fit_y, x[i]);
                    let e = errors[i];
                    if e > 0.0 {
                        (counts[i] - pred) / e
                    } else {
                        0.0
                    }
                })
                .collect(),
        };
        let show_pulls = v.get("show_pulls").and_then(Value::as_bool).unwrap_or(true);
        let default_bars = theme.experiment == Experiment::Lhcb;
        let pull_bars = match v
            .get("pull_style")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("bars" | "bar") => true,
            Some("points" | "dots") => false,
            _ => default_bars,
        };
        let pull_range = v
            .get("pull_range")
            .and_then(Value::as_array)
            .and_then(|a| {
                let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
                (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
            })
            .unwrap_or((-4.5, 4.5));
        let pull_title = v
            .get("pull_title")
            .and_then(Value::as_str)
            .unwrap_or("Pull")
            .to_string();
        let legend_pos = LegendPos::parse(
            v.get("legend_pos").and_then(Value::as_str),
            LegendPos::TopRight,
        );
        Ok(MassFitSpec {
            meta,
            x,
            x_hw,
            counts,
            errors,
            data_label,
            data_marker,
            data_marker_size,
            data_marker_edge_color,
            fit_x,
            fit_y,
            fit_label,
            fit_color,
            components,
            pulls,
            show_pulls,
            pull_bars,
            pull_range,
            pull_title,
            legend_pos,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Render an invariant-mass fit plot with optional lower pull pad.
pub fn draw(spec: &MassFitSpec) -> Result<Canvas, String> {
    let w = spec.meta.width.unwrap_or(W);
    let h = spec
        .meta
        .height
        .unwrap_or(if spec.show_pulls { 780.0 } else { 700.0 });
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();
    let theme = spec.meta.theme;

    let (xmin, xmax) = spec.meta.x_range.unwrap_or_else(|| {
        let lo = spec.x[0] - spec.x_hw[0];
        let hi = *spec.x.last().unwrap() + *spec.x_hw.last().unwrap();
        (lo, hi)
    });
    let yhi_data = spec
        .counts
        .iter()
        .zip(&spec.errors)
        .map(|(&y, &e)| y + e)
        .chain(spec.fit_y.iter().copied())
        .filter(|v| v.is_finite())
        .fold(1.0f64, f64::max);
    let (ymin, ymax) = spec.meta.y_range.unwrap_or_else(|| {
        if spec.meta.log_y {
            (
                0.5,
                yhi_data
                    * if theme.label_loc.is_inside() {
                        30.0
                    } else {
                        15.0
                    },
            )
        } else {
            (
                0.0,
                yhi_data
                    * if theme.label_loc.is_inside() {
                        1.32
                    } else {
                        1.24
                    },
            )
        }
    });

    let bottom_margin = if spec.show_pulls { 0.34 } else { 0.13 };
    let mut f = pad_rect.frame(0.145, 0.04, bottom_margin, 0.08, xmin, xmax, ymin, ymax);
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
        !spec.show_pulls,
        theme,
        spec.meta.grid,
    );

    let clamp_lo = if f.logy { f.ymin * 0.5 } else { f.ymin };
    let mut obstacles = LegendObstacles::default();
    let mut unclipped_data: Vec<(f64, f64)> = Vec::new();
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

    // 1. Shaded component fills
    for comp in &spec.components {
        if let Some(alpha) = comp.fill_alpha {
            if alpha > 0.0 {
                let mut poly = Vec::with_capacity(comp.x.len() + 2);
                poly.push((f.px(comp.x[0]), f.bottom));
                for (&x, &y) in comp.x.iter().zip(&comp.y) {
                    poly.push((f.px(x), f.py(f.uy(y.max(clamp_lo)))));
                }
                poly.push((f.px(*comp.x.last().unwrap()), f.bottom));
                c.fill_alpha(&poly, comp.color, alpha);
            }
        }
    }

    // 2. Component PDF outlines
    for comp in &spec.components {
        let pts: Vec<(f64, f64)> = comp
            .x
            .iter()
            .zip(&comp.y)
            .map(|(&x, &y)| (f.px(x), f.py(f.uy(y.max(clamp_lo)))))
            .collect();
        let pen = comp.style.stroke(&c, comp.color, 2.2);
        c.polyline(&pts, &pen);
        obstacles.push_polyline(pts, 0.7);
    }

    // 3. Smooth total fit curve
    let fit_pts: Vec<(f64, f64)> = spec
        .fit_x
        .iter()
        .zip(&spec.fit_y)
        .map(|(&x, &y)| (f.px(x), f.py(f.uy(y.max(clamp_lo)))))
        .collect();
    let fit_pen = LineStyle::Solid.stroke(&c, spec.fit_color, 2.8);
    c.polyline(&fit_pts, &fit_pen);
    obstacles.push_polyline(fit_pts, 1.0);

    // 4. Binned data points with Poisson error bars
    let data_pen = Stroke::solid(Color::BLACK, 1.8 * c.line_unit());
    for i in 0..spec.x.len() {
        let cx = f.px(spec.x[i]);
        let y = spec.counts[i];
        if f.logy && y <= 0.0 {
            continue;
        }
        let cy = f.py(f.uy(y.max(clamp_lo)));
        let ylo = f.py(f.uy((y - spec.errors[i]).max(clamp_lo)));
        let yhi = f.py(f.uy((y + spec.errors[i]).max(clamp_lo)));
        c.line(cx, ylo, cx, yhi, &data_pen);
        obstacles.push_segment((cx, ylo), (cx, yhi), 0.7);
        obstacles.push_point(cx, cy, 1.0);
        if spec.meta.clip_markers {
            draw_marker_with_edge(
                &mut c,
                spec.data_marker,
                cx,
                cy,
                spec.data_marker_size,
                Color::BLACK,
                spec.data_marker_edge_color,
            );
        } else if spec.x[i] >= xmin - eps_x
            && spec.x[i] <= xmax + eps_x
            && y >= ymin - eps_y
            && y <= ymax + eps_y
        {
            unclipped_data.push((cx, cy));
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
    for (cx, cy) in unclipped_data {
        draw_marker_with_edge(
            &mut c,
            spec.data_marker,
            cx,
            cy,
            spec.data_marker_size,
            Color::BLACK,
            spec.data_marker_edge_color,
        );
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
    let mut items = vec![
        RichLegendItem {
            label: spec.data_label.clone(),
            fill: None,
            band_lines: None,
            line: Some((Color::BLACK, 1.8, LineStyle::Solid)),
            marker: Some((
                spec.data_marker,
                spec.data_marker_size.min(1.1),
                Color::BLACK,
            )),
            marker_edge: spec.data_marker_edge_color,
        },
        RichLegendItem {
            label: spec.fit_label.clone(),
            fill: None,
            band_lines: None,
            line: Some((spec.fit_color, 2.8, LineStyle::Solid)),
            marker: None,
            marker_edge: None,
        },
    ];
    for comp in &spec.components {
        items.push(RichLegendItem {
            label: comp.label.clone(),
            fill: comp
                .fill_alpha
                .filter(|&a| a > 0.0)
                .map(|a| (comp.color, a)),
            band_lines: None,
            line: Some((comp.color, 2.2, comp.style)),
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
        0.032,
        20.0,
        &obstacles,
    );

    // Lower pull panel
    if spec.show_pulls {
        let (plo, phi) = spec.pull_range;
        let rf = pad_rect.frame(0.145, 0.04, 0.12, 0.69, xmin, xmax, plo, phi);
        let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
        let grid = dotted_grid(&c);
        c.rect(
            rf.x0,
            rf.top,
            rf.x1 - rf.x0,
            rf.bottom - rf.top,
            Some(Color::WHITE),
            None,
        );

        let xdiv = axis::linear(rf.xmin, rf.xmax, 510);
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
            tick_size: theme.y_tick_size * 0.85,
            label_size: 0.033,
            label_offset: 0.008,
            font: theme.font,
            grid_to: None,
        }
        .draw(&mut c, &pad, &black, &grid);

        let mut unclipped_pulls: Vec<(f64, f64)> = Vec::new();
        let eps_py = (phi - plo).abs() * 1e-6 + 1e-9;

        c.begin_clip(rf.x0, rf.top, rf.x1 - rf.x0, rf.bottom - rf.top);
        // ±2σ and ±1σ reference bands + zero line + ±3σ guides
        if phi >= 2.0 && plo <= -2.0 {
            c.root_box(
                rf.x0,
                rf.py(2.0),
                rf.x1,
                rf.py(-2.0),
                Color(0.92, 0.92, 0.92),
                1.0,
            );
        }
        if phi >= 1.0 && plo <= -1.0 {
            c.root_box(
                rf.x0,
                rf.py(1.0),
                rf.x1,
                rf.py(-1.0),
                Color(0.84, 0.86, 0.90),
                1.0,
            );
        }
        for rl in &spec.meta.vlines {
            let u = rf.ux(rl.pos);
            if u >= rf.ux_min() && u <= rf.ux_max() && !rl.style.is_none() {
                let x = rf.px(u);
                let pen = rl.style.stroke(&c, rl.color, rl.width);
                c.line(x, rf.top, x, rf.bottom, &pen);
            }
        }
        let guide = LineStyle::Dashed.stroke(&c, Color(0.55, 0.55, 0.55), 1.1);
        for level in [-3.0, 3.0] {
            if level > plo && level < phi {
                let y = rf.py(level);
                c.line(rf.x0, y, rf.x1, y, &guide);
            }
        }
        let zero_pen = Stroke::solid(Color(0.35, 0.35, 0.35), 1.2 * c.line_unit());
        let y0 = rf.py(0.0);
        c.line(rf.x0, y0, rf.x1, y0, &zero_pen);

        let bar_col = Color(0.45, 0.48, 0.54);
        let ppen = Stroke::solid(Color::BLACK, 1.5 * c.line_unit());
        let pull_msz = (spec.data_marker_size * 0.9).clamp(0.2, 4.0);
        for i in 0..spec.x.len() {
            let p = spec.pulls[i];
            if !p.is_finite() {
                continue;
            }
            if spec.pull_bars {
                let x0 = rf.px(spec.x[i] - 0.82 * spec.x_hw[i]);
                let x1 = rf.px(spec.x[i] + 0.82 * spec.x_hw[i]);
                let yp = rf.py(p);
                c.root_box(x0, yp.min(y0), x1, yp.max(y0), bar_col, 0.85);
            } else {
                let cx = rf.px(spec.x[i]);
                let yp = rf.py(p);
                c.line(cx, rf.py(p - 1.0), cx, rf.py(p + 1.0), &ppen);
                if spec.meta.clip_markers {
                    draw_marker_with_edge(
                        &mut c,
                        spec.data_marker,
                        cx,
                        yp,
                        pull_msz,
                        Color::BLACK,
                        spec.data_marker_edge_color,
                    );
                } else if spec.x[i] >= xmin - eps_x
                    && spec.x[i] <= xmax + eps_x
                    && p >= plo - eps_py
                    && p <= phi + eps_py
                {
                    unclipped_pulls.push((cx, yp));
                }
            }
        }
        c.end_clip();

        let xt = theme.x_tick_size * 0.85 * (rf.x1 - rf.x0) / pad_rect.w * pad_rect.h;
        for t in &xdiv.ticks {
            let x = rf.x0 + t.at * (rf.x1 - rf.x0);
            let len = xt * 0.5f64.powi(t.rank as i32);
            c.line(x, rf.bottom - len, x, rf.bottom, &black);
            c.line(x, rf.top, x, rf.top + len, &black);
        }
        let yt = theme.y_tick_size * 0.85 * (rf.bottom - rf.top) / pad_rect.h * pad_rect.w;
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
        for (cx, yp) in unclipped_pulls {
            draw_marker_with_edge(
                &mut c,
                spec.data_marker,
                cx,
                yp,
                pull_msz,
                Color::BLACK,
                spec.data_marker_edge_color,
            );
        }

        if !spec.meta.x_title.is_empty() {
            let (tx, align) = match theme.title_align {
                TitleAlign::Center => (0.5 * (rf.x0 + rf.x1), 22),
                TitleAlign::End => (rf.x1, 32),
            };
            Latex::new(
                &spec.meta.x_title,
                pix(tx),
                pix(rf.bottom + 54.0),
                0.042,
                theme.font,
                align,
            )
            .draw(&mut c, &pad);
        }
        if !spec.pull_title.is_empty() {
            Latex::new(
                &spec.pull_title,
                pix(rf.x0 - 82.0),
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
