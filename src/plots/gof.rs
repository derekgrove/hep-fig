//! Goodness-of-fit test-statistic distribution with observed arrow and p-value (`hep-fig gof`).
//!
//! Renders the toy-experiment test-statistic histogram, shades the tail beyond the observed value,
//! marks the observed statistic with a bold downward arrow, overlays an optional scaled χ² PDF,
//! and displays the goodness-of-fit p-value.

use std::path::Path;

use serde_json::Value;

use crate::files;
use crate::json::{self, Fields as _};
use crate::render::{Color, Stroke};
use crate::stats::ln_gamma;

use super::sheet::{page, Pen, Sheet};
use super::{
    hex, json_f64_vec, json_opt_f64_vec, Canvas, LegendPos, LineStyle, Meta, RichLegendItem, H, W,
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
        let v = json::parse(text)?;
        let observed = v.f64_at("observed").ok_or("missing numeric \"observed\"")?;
        let meta = Meta::from_json(&v, "Test statistic t", "Toy experiments", false);
        let (edges, counts, tail, n_toys) = match json_opt_f64_vec(&v, "toys")? {
            Some(toys) => {
                if toys.is_empty() {
                    return Err("\"toys\" cannot be empty".into());
                }
                let bins = v.get("bins").and_then(Value::as_u64).unwrap_or(30) as usize;
                let (edges, counts) = bin_toys(&toys, observed, bins.clamp(5, 200), meta.x_range);
                let above = toys.iter().filter(|&&t| t >= observed).count();
                let tail = above as f64 / toys.len() as f64;
                (edges, counts, tail, toys.len())
            }
            None => {
                let edges = json_f64_vec(&v, "edges")?;
                let counts = json_f64_vec(&v, "counts")?;
                if edges.len() < 2 || counts.len() + 1 != edges.len() {
                    return Err(
                        "provide either \"toys\" or matching \"edges\" (N+1) and \"counts\" (N)"
                            .into(),
                    );
                }
                let total: f64 = counts.iter().sum();
                let tail = tail_fraction(&edges, &counts, observed);
                (edges, counts, tail, total.round() as usize)
            }
        };
        Ok(GofSpec {
            edges,
            counts,
            observed,
            p_value: v.clamped_at("p_value", tail, 0.0, 1.0),
            ndof: v.f64_at("ndof").filter(|&d| d > 0.0),
            stat_label: v.str_at("stat_label").unwrap_or("t_{obs}").to_string(),
            n_toys,
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::TopRight),
            meta,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        files::read(path, Self::from_json)
    }
}

/// Bins `toys` into a histogram over `range` (or over all toys and the observed value if omitted).
fn bin_toys(
    toys: &[f64],
    observed: f64,
    bins: usize,
    range: Option<(f64, f64)>,
) -> (Vec<f64>, Vec<f64>) {
    let (lo, hi) = range.unwrap_or_else(|| {
        let lowest = toys.iter().copied().fold(observed, f64::min);
        let highest = toys.iter().copied().fold(observed, f64::max);
        let span = (highest - lowest).max(1.0);
        ((lowest - 0.06 * span).max(0.0), highest + 0.10 * span)
    });
    let width = (hi - lo) / bins as f64;
    let mut counts = vec![0.0; bins];
    for t in toys.iter().filter(|&&t| t >= lo && t <= hi) {
        let bin = ((t - lo) / width).floor() as usize;
        counts[bin.min(bins - 1)] += 1.0;
    }
    ((0..=bins).map(|i| lo + i as f64 * width).collect(), counts)
}

/// Iterates `(left_edge, right_edge, count)` for every histogram bin.
fn bins<'a>(edges: &'a [f64], counts: &'a [f64]) -> impl Iterator<Item = (f64, f64, f64)> + 'a {
    let edges = edges.windows(2);
    edges.zip(counts).map(|(edge, &n)| (edge[0], edge[1], n))
}

/// Computes the upper-tail p-value fraction above `observed`, splitting its containing bin proportionally.
fn tail_fraction(edges: &[f64], counts: &[f64], observed: f64) -> f64 {
    let total: f64 = counts.iter().sum();
    if total <= 0.0 {
        return 0.0;
    }
    let mut tail = 0.0;
    for (left, right, count) in bins(edges, counts) {
        if left >= observed {
            tail += count;
        } else if right > observed {
            tail += count * (right - observed) / (right - left);
        }
    }
    tail / total
}

/// Probability density of χ²(k) evaluated at `x > 0`.
fn chi2_pdf(x: f64, k: f64) -> f64 {
    if x <= 0.0 || k <= 0.0 {
        return 0.0;
    }
    let half_k = 0.5 * k;
    ((half_k - 1.0) * x.ln() - 0.5 * x - half_k * 2.0f64.ln() - ln_gamma(half_k)).exp()
}

/// Draws histogram bars filled with `fill`, highlighting the upper tail above `observed` with `tail_fill`.
fn draw_toys(
    fig: &mut Sheet,
    spec: &GofSpec,
    fill: (Color, f64),
    tail_fill: (Color, f64),
    outline: Pen,
) {
    let (ymin, bottom) = (fig.frame.ymin, fig.frame.bottom);
    let (first, last) = (spec.edges[0], spec.edges[spec.edges.len() - 1]);
    let mut pixels = vec![(fig.px(first), bottom)];
    for (left, right, count) in bins(&spec.edges, &spec.counts) {
        pixels.extend([left, right].map(|x| fig.at(x, count.max(ymin))));
        if count > 0.0 {
            let ((x0, top), x1) = (fig.at(left, count), fig.px(right));
            fig.canvas.root_box(x0, top, x1, bottom, fill.0, fill.1);
            fig.obstacles.push_rect(x0, top, x1, bottom, 0.75);
            if right > spec.observed {
                let x0 = fig.px(left.max(spec.observed));
                fig.canvas
                    .root_box(x0, top, x1, bottom, tail_fill.0, tail_fill.1);
            }
        }
    }
    pixels.push((fig.px(last), bottom));
    fig.curve(pixels, outline, 1.0);
}

/// Samples the χ² density for `ndof` degrees of freedom scaled to the toy histogram's total area.
fn draw_chi2(fig: &mut Sheet, spec: &GofSpec, ndof: f64, line: Pen) {
    let f = fig.frame;
    let area: f64 = bins(&spec.edges, &spec.counts)
        .map(|(left, right, count)| count * (right - left))
        .sum();
    let samples = 240;
    let pixels = (0..=samples)
        .map(|i| {
            let x = f.xmin + (f.xmax - f.xmin) * i as f64 / samples as f64;
            fig.at(x, (area * chi2_pdf(x, ndof)).max(f.ymin))
        })
        .collect();
    fig.curve(pixels, line, 1.0);
}

/// Draws a vertical indicator arrow pointing down from `(x, y)` onto the x-axis.
fn draw_arrow(fig: &mut Sheet, x: f64, y: f64, color: Color) {
    let (x, top) = fig.at(x, y);
    let tip = fig.frame.bottom - 3.0;
    let shaft = Stroke::solid(color, 3.0 * fig.canvas.line_unit());
    fig.canvas.line(x, top, x, tip - 10.0, &shaft);
    let head = [(x, tip), (x - 8.0, tip - 15.0), (x + 8.0, tip - 15.0)];
    fig.canvas.fill(&head, color);
    fig.obstacles.push_segment((x, top), (x, tip), 1.0);
}

/// Render a goodness-of-fit test-statistic distribution with shaded tail and observed arrow.
pub fn draw(spec: &GofSpec) -> Result<Canvas, String> {
    let (meta, edges, counts, observed) = (&spec.meta, &spec.edges, &spec.counts, spec.observed);
    let (canvas, rect) = page(meta, (W, H));
    let (first, last) = (edges[0], edges[edges.len() - 1]);
    let (xmin, xmax) = meta.x_range.unwrap_or_else(|| {
        let span = (last - first).max(1.0);
        (
            first.min(observed - 0.05 * span),
            last.max(observed + 0.08 * span),
        )
    });
    let highest_bin = counts.iter().copied().fold(0.0f64, f64::max);
    let chi2_peak = spec.ndof.map_or(0.0, |k| {
        let mean_width = (last - first) / counts.len() as f64;
        counts.iter().sum::<f64>() * mean_width * chi2_pdf((k - 2.0).max(0.5), k)
    });
    let highest = highest_bin.max(chi2_peak).max(1.0);
    let headroom = if meta.theme.label_loc.is_inside() {
        1.45
    } else {
        1.32
    };
    let (ymin, ymax) = meta.y_range.unwrap_or((0.0, highest * headroom));
    let mut frame = rect.frame(0.14, 0.04, 0.13, 0.08, xmin, xmax, ymin, ymax);
    frame.logy = meta.log_y;
    let mut fig = Sheet::with_frame(canvas, rect, meta, frame);
    fig.axes(true, meta.grid);

    let toy_fill = (hex("#3F90DA"), 0.30);
    let toy_outline = (hex("#1B4F8A"), 2.0, LineStyle::Solid);
    let tail_fill = (hex("#D9483B"), 0.42);
    let observed_color = hex("#BD1F01");
    let chi2_line = (hex("#333333"), 2.2, LineStyle::Dashed);
    let mut rows = vec![
        RichLegendItem {
            fill: Some(toy_fill),
            line: Some(toy_outline),
            ..RichLegendItem::text(&format!("Toys (N = {})", spec.n_toys))
        },
        RichLegendItem {
            fill: Some(tail_fill),
            line: Some((observed_color, 2.8, LineStyle::Solid)),
            ..RichLegendItem::text(&format!(
                "{} = {observed:.2}  (p = {:.3})",
                spec.stat_label, spec.p_value
            ))
        },
    ];

    fig.begin_clip();
    fig.ref_lines(&meta.vlines, &meta.hlines);
    draw_toys(&mut fig, spec, toy_fill, tail_fill, toy_outline);
    if let Some(ndof) = spec.ndof {
        draw_chi2(&mut fig, spec, ndof, chi2_line);
        let decimals = usize::from((ndof - ndof.round()).abs() >= 1e-6);
        rows.push(RichLegendItem {
            line: Some(chi2_line),
            ..RichLegendItem::text(&format!("#chi^{{2}} (n_{{dof}} = {ndof:.decimals$})"))
        });
    }
    draw_arrow(&mut fig, observed, highest * 0.44, observed_color);
    fig.finish_frame();

    let header_bottom = fig.header();
    fig.legend(header_bottom, spec.legend_pos, &rows, 0.032, 18.0);
    Ok(fig.canvas)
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
