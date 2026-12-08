//! Goodness-of-fit test-statistic distribution with observed arrow and p-value (`hep-fig gof`).
//!
//! Renders the toy-experiment test-statistic histogram, shades the tail beyond the observed value,
//! marks the observed statistic with a bold downward arrow, overlays an optional scaled χ² PDF,
//! and displays the goodness-of-fit p-value.

use std::path::Path;

use serde_json::Value;

use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Stroke};
use crate::stats::ln_gamma;

use super::{
    draw_annotations, draw_axes_with_grid, draw_meta_header, draw_ref_lines, json_f64_vec,
    json_opt_f64_vec, place_legend, redraw_frame_ticks, LegendObstacles, LegendPos, LineStyle,
    Meta, RichLegendItem, H, W,
};

pub const SCHEMA: &str = r#"{
  "command": "hep-fig gof <spec.json> --out <file>",
  "fields": {
    "observed": "number — observed goodness-of-fit test statistic (e.g. saturated -2 ln #lambda)",
    "toys": "number[] (optional) — raw toy test-statistic values (auto-binned)",
    "bins": "integer (default: 30) — number of histogram bins when using \"toys\"",
    "edges": "number[] (optional) — pre-binned histogram edges (alternative to \"toys\")",
    "counts": "number[] (optional) — pre-binned histogram counts (length edges.len() - 1)",
    "p_value": "number (optional) — explicit p-value (auto-computed if omitted)",
    "ndof": "number (optional) — degrees of freedom for an overlaid scaled #chi^{2} PDF",
    "stat_label": "string (default: t_{obs}) — label for the observed arrow",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "top-right (default) | auto | top-left | bottom-right | bottom-left | top-center | none",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "x_title": "string", "y_title": "string",
    "x_range": "[min, max]", "y_range": "[min, max]",
    "cms_label": "string", "lumi_label": "string"
  }
}"#;

#[derive(Debug, Clone)]
pub struct GofSpec {
    pub meta: Meta,
    pub edges: Vec<f64>,
    pub counts: Vec<f64>,
    pub observed: f64,
    pub p_value: f64,
    pub ndof: Option<f64>,
    pub stat_label: String,
    pub n_toys: usize,
    pub legend_pos: LegendPos,
}

impl GofSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let observed = v
            .get("observed")
            .and_then(Value::as_f64)
            .ok_or("missing numeric \"observed\"")?;
        let explicit_p = v.get("p_value").and_then(Value::as_f64);
        let ndof = v.get("ndof").and_then(Value::as_f64).filter(|&d| d > 0.0);
        let stat_label = v
            .get("stat_label")
            .and_then(Value::as_str)
            .unwrap_or("t_{obs}")
            .to_string();
        let meta = Meta::from_json(&v, "Test statistic t", "Toy experiments", false);

        let (edges, counts, computed_p, n_toys) = if let Some(toys) = json_opt_f64_vec(&v, "toys")?
        {
            if toys.is_empty() {
                return Err("\"toys\" cannot be empty".into());
            }
            let bins = (v.get("bins").and_then(Value::as_u64).unwrap_or(30) as usize).clamp(5, 200);
            let tmin = toys.iter().copied().fold(observed, f64::min);
            let tmax = toys.iter().copied().fold(observed, f64::max);
            let span = (tmax - tmin).max(1.0);
            let (lo, hi) = meta
                .x_range
                .unwrap_or(((tmin - 0.06 * span).max(0.0), tmax + 0.10 * span));
            let bw = (hi - lo) / bins as f64;
            let edges: Vec<f64> = (0..=bins).map(|i| lo + i as f64 * bw).collect();
            let mut counts = vec![0.0; bins];
            let mut above = 0usize;
            for &t in &toys {
                if t >= observed {
                    above += 1;
                }
                if t >= lo && t <= hi {
                    let b = (((t - lo) / bw).floor() as usize).min(bins - 1);
                    counts[b] += 1.0;
                }
            }
            (edges, counts, above as f64 / toys.len() as f64, toys.len())
        } else {
            let edges = json_f64_vec(&v, "edges")?;
            let counts = json_f64_vec(&v, "counts")?;
            if edges.len() < 2 || counts.len() + 1 != edges.len() {
                return Err(
                    "provide either \"toys\" or matching \"edges\" (N+1) and \"counts\" (N)".into(),
                );
            }
            let total: f64 = counts.iter().sum();
            let mut tail = 0.0;
            for (i, &cnt) in counts.iter().enumerate() {
                let (e0, e1) = (edges[i], edges[i + 1]);
                if e0 >= observed {
                    tail += cnt;
                } else if e1 > observed {
                    tail += cnt * (e1 - observed) / (e1 - e0);
                }
            }
            let p = if total > 0.0 { tail / total } else { 0.0 };
            (edges, counts, p, total.round() as usize)
        };

        let p_value = explicit_p.unwrap_or(computed_p).clamp(0.0, 1.0);
        let legend_pos = LegendPos::parse(
            v.get("legend_pos").and_then(Value::as_str),
            LegendPos::TopRight,
        );
        Ok(GofSpec {
            meta,
            edges,
            counts,
            observed,
            p_value,
            ndof,
            stat_label,
            n_toys,
            legend_pos,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Probability density of χ²(k) evaluated at `x > 0`.
fn chi2_pdf(x: f64, k: f64) -> f64 {
    if x <= 0.0 || k <= 0.0 {
        return 0.0;
    }
    let half_k = 0.5 * k;
    ((half_k - 1.0) * x.ln() - 0.5 * x - half_k * 2.0f64.ln() - ln_gamma(half_k)).exp()
}

/// Render a goodness-of-fit test-statistic distribution with shaded tail and observed arrow.
pub fn draw(spec: &GofSpec) -> Result<Canvas, String> {
    let w = spec.meta.width.unwrap_or(W);
    let h = spec.meta.height.unwrap_or(H);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();

    let (xmin, xmax) = spec.meta.x_range.unwrap_or_else(|| {
        let e0 = spec.edges[0];
        let e1 = *spec.edges.last().unwrap();
        let span = (e1 - e0).max(1.0);
        (
            e0.min(spec.observed - 0.05 * span),
            e1.max(spec.observed + 0.08 * span),
        )
    });
    let total_area: f64 = spec
        .counts
        .iter()
        .enumerate()
        .map(|(i, &n)| n * (spec.edges[i + 1] - spec.edges[i]))
        .sum();
    let max_bin = spec.counts.iter().copied().fold(0.0f64, f64::max);
    let max_chi2 = spec
        .ndof
        .map(|k| {
            let mode = (k - 2.0).max(0.5);
            let mean_bw = (spec.edges.last().unwrap() - spec.edges[0]) / spec.counts.len() as f64;
            let n_tot: f64 = spec.counts.iter().sum();
            n_tot * mean_bw * chi2_pdf(mode, k)
        })
        .unwrap_or(0.0);
    let theme = spec.meta.theme;
    let ytop_data = max_bin.max(max_chi2).max(1.0);
    let (ymin, ymax) = spec.meta.y_range.unwrap_or((
        0.0,
        ytop_data
            * if theme.label_loc.is_inside() {
                1.45
            } else {
                1.32
            },
    ));

    let mut f = pad_rect.frame(0.14, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);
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

    let blue_fill = Color::hex("#3F90DA").unwrap();
    let blue_line = Color::hex("#1B4F8A").unwrap();
    let tail_col = Color::hex("#D9483B").unwrap();
    let obs_col = Color::hex("#BD1F01").unwrap();
    let chi2_col = Color::hex("#333333").unwrap();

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

    // 1. Toy histogram fill (light blue) and tail shading (crimson) for t >= observed
    for (i, &cnt) in spec.counts.iter().enumerate() {
        if cnt <= 0.0 {
            continue;
        }
        let (e0, e1) = (spec.edges[i], spec.edges[i + 1]);
        let yt = f.py(f.uy(cnt));
        let (x0, x1) = (f.px(e0), f.px(e1));
        c.root_box(x0, yt, x1, f.bottom, blue_fill, 0.30);
        obstacles.push_rect(x0, yt, x1, f.bottom, 0.75);
        if e1 > spec.observed {
            let x_start = e0.max(spec.observed);
            c.root_box(f.px(x_start), yt, x1, f.bottom, tail_col, 0.42);
        }
    }

    // 2. Crisp step outline of toy histogram
    let mut step = Vec::with_capacity(2 * spec.counts.len() + 2);
    step.push((f.px(spec.edges[0]), f.bottom));
    for (i, &cnt) in spec.counts.iter().enumerate() {
        let py = f.py(f.uy(cnt.max(f.ymin)));
        step.push((f.px(spec.edges[i]), py));
        step.push((f.px(spec.edges[i + 1]), py));
    }
    step.push((f.px(*spec.edges.last().unwrap()), f.bottom));
    let outline = Stroke::solid(blue_line, 2.0 * c.line_unit());
    c.polyline(&step, &outline);
    obstacles.push_polyline(step, 1.0);

    // 3. Optional scaled χ² PDF overlay
    if let Some(k) = spec.ndof {
        let samples = 240;
        let pts: Vec<(f64, f64)> = (0..=samples)
            .map(|i| {
                let x = xmin + (xmax - xmin) * i as f64 / samples as f64;
                let y = total_area * chi2_pdf(x, k);
                (f.px(x), f.py(f.uy(y.max(f.ymin))))
            })
            .collect();
        let pen = LineStyle::Dashed.stroke(&c, chi2_col, 2.2);
        c.polyline(&pts, &pen);
        obstacles.push_polyline(pts, 1.0);
    }

    // 4. Observed vertical arrow pointing down onto (observed, 0)
    let ox = f.px(spec.observed);
    let arrow_top = f.py(f.uy(ytop_data * 0.44));
    let arrow_tip = f.bottom - 3.0;
    let arrow_pen = Stroke::solid(obs_col, 3.0 * c.line_unit());
    c.line(ox, arrow_top, ox, arrow_tip - 10.0, &arrow_pen);
    c.fill(
        &[
            (ox, arrow_tip),
            (ox - 8.0, arrow_tip - 15.0),
            (ox + 8.0, arrow_tip - 15.0),
        ],
        obs_col,
    );
    obstacles.push_segment((ox, arrow_top), (ox, arrow_tip), 1.0);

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

    // Legend + p-value callout
    let mut items = vec![
        RichLegendItem {
            label: format!("Toys (N = {})", spec.n_toys),
            fill: Some((blue_fill, 0.30)),
            band_lines: None,
            line: Some((blue_line, 2.0, LineStyle::Solid)),
            marker: None,
            marker_edge: None,
        },
        RichLegendItem {
            label: format!(
                "{} = {:.2}  (p = {:.3})",
                spec.stat_label, spec.observed, spec.p_value
            ),
            fill: Some((tail_col, 0.42)),
            band_lines: None,
            line: Some((obs_col, 2.8, LineStyle::Solid)),
            marker: None,
            marker_edge: None,
        },
    ];
    if let Some(k) = spec.ndof {
        let k_str = if (k - k.round()).abs() < 1e-6 {
            format!("{:.0}", k)
        } else {
            format!("{k:.1}")
        };
        items.push(RichLegendItem {
            label: format!("#chi^{{2}} (n_{{dof}} = {k_str})"),
            fill: None,
            band_lines: None,
            line: Some((chi2_col, 2.2, LineStyle::Dashed)),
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
        18.0,
        &obstacles,
    );
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_pvalue_and_draws_gof() {
        let json = r#"{
            "observed": 14.5,
            "ndof": 12,
            "toys": [8.2, 9.5, 10.1, 11.4, 12.0, 12.8, 13.5, 14.9, 16.2, 18.4]
        }"#;
        let spec = GofSpec::from_json(json).unwrap();
        assert!((spec.p_value - 0.3).abs() < 1e-12);
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("0.300"));
    }

    #[test]
    fn supports_auto_legend_annotations_and_vlines() {
        let json = r#"{
            "observed": 14.5,
            "ndof": 12,
            "legend_pos": "auto",
            "legend_alpha": 0.85,
            "vlines": [{"x": 12.0, "label": "n_{dof}", "color": "gray"}],
            "annotations": [{"text": "Good fit", "x": 0.15, "y": 0.8, "coords": "axes"}],
            "toys": [8.2, 9.5, 10.1, 11.4, 12.0, 12.8, 13.5, 14.9, 16.2, 18.4]
        }"#;
        let spec = GofSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Good fit"));
    }
}
