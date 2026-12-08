//! Generic, flexible 1D histogram (`hep-fig hist`, alias `hist1d`).
//!
//! Supports both dead-simple single histograms (pre-binned `edges` + `values`, or raw unbinned
//! `samples` + `bins` + optional `weights`) and multi-histogram overlays or stacks (`histograms`
//! or `series`), with full linear/logarithmic scaling on both axes, independent major/minor x/y
//! grid lines, rich line/fill/hatch/bar/marker styles, named/hex/theme colours, optional error
//! bars or shaded/hatched uncertainty bands, normalization, cumulative curves, reference lines,
//! statistics box, and cross-experiment themes (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::render::axis::{format_g, pixel as pix};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::{
    draw_annotations, draw_axes_with_grid, draw_hatch_rect, draw_marker_with_edge,
    draw_meta_header, draw_ref_lines, json_f64_vec, json_opt_f64_vec, parse_marker, place_legend,
    redraw_frame_ticks, resolve_color, Experiment, HatchStyle, LabelLoc, LegendObstacles,
    LegendPos, LineStyle, Meta, RefLine, RichLegendItem, H, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig hist <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] --out <file>",
  "fields": {
    "edges": "number[] (optional) — strictly increasing bin edges (length N + 1); auto-generated if omitted",
    "values": "number[] (single-histogram shorthand) — bin contents (length N)",
    "samples": "number[] (single-histogram unbinned shorthand) — raw values binned automatically via `bins`",
    "weights": "number[] (optional) — per-sample weights matching `samples`",
    "bins": "integer (default: 20) or number[] — bin count or explicit bin edges when using `samples`",
    "bin_scale": "auto (default: log if log_x else linear) | linear | log — bin spacing for integer `bins`",
    "flow": "ignore (default) | clamp — fold underflow/overflow samples into edge bins",
    "histograms": [{
      "label": "string (optional) — legend entry (ROOT TLatex supported)",
      "edges": "number[] (optional) — per-histogram bin edges (defaults to top-level edges/bins)",
      "values": "number[] (optional) — pre-binned contents",
      "samples": "number[] (optional) — raw unbinned samples",
      "weights": "number[] (optional) — per-sample weights",
      "errors": "number[] (optional) — symmetric per-bin uncertainties",
      "errors_lo": "number[] (optional) — asymmetric downward uncertainties",
      "errors_hi": "number[] (optional) — asymmetric upward uncertainties",
      "poisson_errors": "bool (default: false) — compute sqrt(N) / sqrt(sum w^2) bin errors",
      "poisson": "bool (default: false) — compute exact 68% CL Garwood asymmetric Poisson errors",
      "error_mode": "auto | garwood | sqrt | none — error computation mode ('garwood' for exact 68% CL Poisson intervals)",
      "draw": "step (default) | stepfilled | bar | points | errorbar | line | none",
      "stacked": "bool (optional per-series override of top-level stacked; draw='points' never stacks)",
      "stack_group": "string (optional named stack group, e.g. 'bkg', allowing mixed stacked + unstacked series)",
      "color": "#RRGGBB, #RGB, named colour (e.g. steelblue, crimson, kBlue), or C0..C9",
      "fill_color": "colour override for fill / hatch (optional)",
      "fill_alpha": "number 0..1 (optional; fill opacity; alias: alpha)",
      "hatch": "none (default) | / | \\ | x | | | - | + (hatches the bar/histogram body only)",
      "style": "solid (-) | dashed (--) | dotted (:) | dashdot (-.) | longdash | dashdotdot | loosely_dashed | densely_dotted | none",
      "line_width": "number (default: 2.2)",
      "marker": "circle (o) | square (s) | triangle (^) | triangle_down (v) | diamond (d) | star (*) | cross (x) | plus (+) | open_circle | open_square | open_triangle | open_diamond | none | ROOT code",
      "marker_size": "number (default: 1.05)",
      "marker_edge_color": "colour (optional contrasting outline around filled markers)",
      "clip_markers": "bool (optional override of top-level clip_markers)",
      "bar_width": "number 0.1..1.0 (default: 0.82; used when draw='bar')",
      "error_style": "bars | band | hatch | none (auto: bars for points, band for step/stepfilled)",
      "error_hatch": "/ (default) | \\ | x | | | - | + (hatch pattern exclusively for error_style='hatch')",
      "error_color": "colour (optional override for error bars/bands/hatch; defaults to #333333 for hatched bands on stepfilled/bar)",
      "x_err": "bool (default: true for points/errorbar) — draw horizontal half-bin error bars"
    }],
    "stacked": "bool (default: false) — stack histograms cumulatively (points never stack; override per-series with stacked/stack_group)",
    "poisson": "bool (default: false) — default exact 68% CL Garwood Poisson errors",
    "error_mode": "auto | garwood | sqrt | none — default error computation mode",
    "normalize": "false (default) | true / unit | density | width | peak",
    "cumulative": "false (default) | true / forward | reverse",
    "stats_box": "bool (default: false) — show ROOT-style Entries / Mean / Std Dev summary box",
    "clip_markers": "bool (default: true) — set false to keep frame-boundary markers unclipped",
    "vlines": "[number | {x, label, color, style, width}] — vertical reference/cut lines",
    "hlines": "[number | {y, label, color, style, width}] — horizontal reference lines",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "legend_pos": "top-right (default) | auto | top-left | bottom-right | bottom-left | top-center | none",
    "legend_frame": "bool (optional)", "legend_alpha": "number 0..1", "legend_bg": "colour", "legend_size": "number",
    "legend_entries": "[{label, fill, fill_alpha, band_lines, line, style, line_width, marker, marker_size, marker_edge_color}]",
    "x_title": "string", "y_title": "string", "title": "string",
    "log_x": "bool (or x_scale: 'linear'|'log')", "log_y": "bool (or y_scale: 'linear'|'log')",
    "x_range": "[min, max]", "y_range": "[min, max]",
    "grid": "bool", "grid_x": "bool", "grid_y": "bool", "minor_grid": "bool",
    "grid_style": "dotted | dashed | solid | dashdot", "grid_color": "colour", "grid_width": "number", "grid_alpha": "number 0..1",
    "width": "number 400..2400 (default: 900)", "height": "number 320..2000 (default: 700)",
    "experiment": "cms | atlas | lhcb | alice | dune | none",
    "status": "string (e.g. Preliminary, Simulation, '')",
    "label_loc": "0..5 or above | top-left | top-right | atlas",
    "lumi_label": "string", "extra_lines": "string[]"
  }
}"##;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawMode {
    Step,
    StepFilled,
    Bar,
    Points,
    Line,
    None,
}

impl DrawMode {
    fn parse(s: Option<&str>, default: Self) -> Self {
        match s
            .map(|v| v.trim().to_ascii_lowercase().replace(['-', '_', ' '], ""))
            .as_deref()
        {
            Some("step" | "hist" | "outline") => Self::Step,
            Some("stepfilled" | "filled" | "fill" | "area") => Self::StepFilled,
            Some("bar" | "bars") => Self::Bar,
            Some("points" | "point" | "errorbar" | "errorbars" | "markers" | "data") => {
                Self::Points
            }
            Some("line" | "curve" | "polyline") => Self::Line,
            Some("none" | "off") => Self::None,
            _ => default,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorMode {
    Auto,
    Garwood,
    Sqrt,
    None,
}

impl ErrorMode {
    fn parse(item: &Value, root: &Value) -> Self {
        if let Some(raw) = item
            .get("error_mode")
            .or_else(|| root.get("error_mode"))
            .and_then(Value::as_str)
        {
            match raw
                .trim()
                .to_ascii_lowercase()
                .replace(['-', '_', ' '], "")
                .as_str()
            {
                "garwood" | "poissongarwood" | "asymmetric" | "exact" => return Self::Garwood,
                "sqrt" | "sumw2" | "gaussian" | "symmetric" => return Self::Sqrt,
                "none" | "off" => return Self::None,
                _ => {}
            }
        }
        if item
            .get("poisson")
            .or_else(|| root.get("poisson"))
            .and_then(Value::as_bool)
            == Some(true)
        {
            return Self::Garwood;
        }
        if item
            .get("poisson_errors")
            .or_else(|| root.get("poisson_errors"))
            .and_then(Value::as_bool)
            == Some(true)
        {
            return Self::Sqrt;
        }
        Self::Auto
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorStyle {
    Bars,
    Band,
    Hatch,
    None,
}

impl ErrorStyle {
    fn parse(s: Option<&str>, draw: DrawMode) -> Self {
        match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("bars" | "bar" | "errorbar" | "errorbars") => Self::Bars,
            Some("band" | "shade" | "shaded" | "fill") => Self::Band,
            Some("hatch" | "hatched") => Self::Hatch,
            Some("none" | "off") => Self::None,
            _ => match draw {
                DrawMode::Points => Self::Bars,
                _ => Self::Band,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NormMode {
    None,
    Unit,
    Density,
    Width,
    Peak,
}

impl NormMode {
    fn parse(v: Option<&Value>) -> Self {
        let Some(v) = v else {
            return Self::None;
        };
        if let Some(b) = v.as_bool() {
            return if b { Self::Unit } else { Self::None };
        }
        match v.as_str().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("unit" | "area" | "sum" | "prob" | "probability" | "true") => Self::Unit,
            Some("density" | "pdf") => Self::Density,
            Some("width" | "binwidth" | "bin_width" | "dndx") => Self::Width,
            Some("peak" | "max") => Self::Peak,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CumulativeMode {
    None,
    Forward,
    Reverse,
}

impl CumulativeMode {
    fn parse(v: Option<&Value>) -> Self {
        let Some(v) = v else {
            return Self::None;
        };
        if let Some(b) = v.as_bool() {
            return if b { Self::Forward } else { Self::None };
        }
        match v.as_str().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("forward" | "true" | "asc" | "ascending") => Self::Forward,
            Some("reverse" | "backward" | "desc" | "descending" | "-1") => Self::Reverse,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HistStats {
    pub entries: f64,
    pub mean: f64,
    pub std_dev: f64,
}

#[derive(Debug, Clone)]
pub struct HistSeries {
    pub label: String,
    pub edges: Vec<f64>,
    pub values: Vec<f64>,
    pub err_lo: Option<Vec<f64>>,
    pub err_hi: Option<Vec<f64>>,
    pub draw: DrawMode,
    pub stacked: bool,
    pub stack_group: Option<String>,
    pub color: Color,
    pub fill_color: Color,
    pub fill_alpha: Option<f64>,
    pub hatch: HatchStyle,
    pub style: LineStyle,
    pub line_width: f64,
    pub marker: Option<i32>,
    pub marker_size: f64,
    pub marker_edge_color: Option<Color>,
    pub clip_markers: Option<bool>,
    pub bar_width: f64,
    pub error_style: ErrorStyle,
    pub error_hatch: HatchStyle,
    pub error_color: Option<Color>,
    pub explicit_error_style: bool,
    pub x_err: bool,
    pub stats: HistStats,
}

#[derive(Debug, Clone)]
pub struct HistSpec {
    pub meta: Meta,
    pub series: Vec<HistSeries>,
    pub stacked: bool,
    pub normalize: NormMode,
    pub cumulative: CumulativeMode,
    pub stats_box: bool,
    pub legend_pos: LegendPos,
    pub vlines: Vec<RefLine>,
    pub hlines: Vec<RefLine>,
}

fn validate_edges(edges: &[f64], label: &str) -> Result<(), String> {
    if edges.len() < 2
        || edges.windows(2).any(|w| {
            !w[0].is_finite()
                || !w[1].is_finite()
                || w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater)
        })
    {
        return Err(format!(
            "{label} must be finite and strictly increasing with >= 2 values"
        ));
    }
    Ok(())
}

fn make_edges(lo: f64, hi: f64, nbins: usize, log_bins: bool) -> Result<Vec<f64>, String> {
    let n = nbins.max(1);
    if !lo.is_finite() || !hi.is_finite() || hi <= lo {
        return Err(format!("invalid binning range [{lo}, {hi}]"));
    }
    if log_bins {
        if lo <= 0.0 {
            return Err("logarithmic bin edges require strictly positive lower bound".into());
        }
        let (a, b) = (lo.log10(), hi.log10());
        Ok((0..=n)
            .map(|i| 10f64.powf(a + (b - a) * (i as f64 / n as f64)))
            .collect())
    } else {
        Ok((0..=n)
            .map(|i| lo + (hi - lo) * (i as f64 / n as f64))
            .collect())
    }
}

fn bin_samples(
    samples: &[f64],
    weights: Option<&[f64]>,
    edges: &[f64],
    clamp_flow: bool,
) -> (Vec<f64>, Vec<f64>, HistStats) {
    let n = edges.len() - 1;
    let mut counts = vec![0.0; n];
    let mut sumw2 = vec![0.0; n];
    let mut sum_w = 0.0;
    let mut sum_wx = 0.0;
    let mut sum_wx2 = 0.0;
    let lo = edges[0];
    let hi = edges[n];

    for (i, &x) in samples.iter().enumerate() {
        if !x.is_finite() {
            continue;
        }
        let w = weights.map(|ws| ws[i]).unwrap_or(1.0);
        if !w.is_finite() {
            continue;
        }
        let idx = if x < lo {
            if clamp_flow {
                Some(0)
            } else {
                None
            }
        } else if x > hi {
            if clamp_flow {
                Some(n - 1)
            } else {
                None
            }
        } else if x == hi {
            Some(n - 1)
        } else {
            let pos = edges.partition_point(|&e| e <= x);
            Some(pos.saturating_sub(1).min(n - 1))
        };
        if let Some(b) = idx {
            counts[b] += w;
            sumw2[b] += w * w;
            sum_w += w;
            sum_wx += w * x;
            sum_wx2 += w * x * x;
        }
    }
    let errs: Vec<f64> = sumw2.into_iter().map(f64::sqrt).collect();
    let (mean, std_dev) = if sum_w > 0.0 {
        let m = sum_wx / sum_w;
        let var = (sum_wx2 / sum_w - m * m).max(0.0);
        (m, var.sqrt())
    } else {
        (0.0, 0.0)
    };
    (
        counts,
        errs,
        HistStats {
            entries: sum_w,
            mean,
            std_dev,
        },
    )
}

fn stats_from_binned(edges: &[f64], values: &[f64]) -> HistStats {
    let mut sum_w = 0.0;
    let mut sum_wx = 0.0;
    let mut sum_wx2 = 0.0;
    for (i, &v) in values.iter().enumerate() {
        if v.is_finite() && v > 0.0 {
            let xc = 0.5 * (edges[i] + edges[i + 1]);
            sum_w += v;
            sum_wx += v * xc;
            sum_wx2 += v * xc * xc;
        }
    }
    if sum_w > 0.0 {
        let m = sum_wx / sum_w;
        let var = (sum_wx2 / sum_w - m * m).max(0.0);
        HistStats {
            entries: sum_w,
            mean: m,
            std_dev: var.sqrt(),
        }
    } else {
        HistStats {
            entries: 0.0,
            mean: 0.0,
            std_dev: 0.0,
        }
    }
}

/// Resolve bin edges for an item (either explicit array or integer count + range).
fn parse_bins_spec(
    item: &Value,
    root: &Value,
    samples_hint: Option<&[f64]>,
    log_x: bool,
    x_range: Option<(f64, f64)>,
) -> Result<Option<Vec<f64>>, String> {
    if let Some(edges) = json_opt_f64_vec(item, "edges")? {
        validate_edges(&edges, "\"edges\"")?;
        return Ok(Some(edges));
    }
    if let Some(bv) = item.get("bins").or_else(|| root.get("bins")) {
        if bv.is_array() {
            let edges = json_f64_vec(
                if item.get("bins").is_some() {
                    item
                } else {
                    root
                },
                "bins",
            )?;
            validate_edges(&edges, "\"bins\"")?;
            return Ok(Some(edges));
        }
    }
    if let Some(edges) = json_opt_f64_vec(root, "edges")? {
        validate_edges(&edges, "\"edges\"")?;
        return Ok(Some(edges));
    }
    let Some(samples) = samples_hint else {
        return Ok(None);
    };
    let nbins = item
        .get("bins")
        .or_else(|| root.get("bins"))
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 2000) as usize;
    let bin_scale = item
        .get("bin_scale")
        .or_else(|| root.get("bin_scale"))
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);
    let (lo, hi) = if let Some(r) = x_range {
        r
    } else {
        let mut mn = f64::INFINITY;
        let mut mx = f64::NEG_INFINITY;
        for &x in samples {
            if x.is_finite() && (!log_x || x > 0.0) {
                mn = mn.min(x);
                mx = mx.max(x);
            }
        }
        if !mn.is_finite() || !mx.is_finite() {
            return Err("samples contain no finite values in range".into());
        }
        if (mx - mn).abs() < 1e-12 {
            if log_x && mn > 0.0 {
                (mn * 0.5, mn * 2.0)
            } else {
                (mn - 0.5, mx + 0.5)
            }
        } else {
            (mn, mx)
        }
    };
    let use_log = match bin_scale.as_deref() {
        Some("log" | "logarithmic") => true,
        Some("linear" | "lin") => false,
        _ => log_x && lo > 0.0,
    };
    Ok(Some(make_edges(lo, hi, nbins, use_log)?))
}

impl HistSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let normalize = NormMode::parse(v.get("normalize"));
        let cumulative = CumulativeMode::parse(v.get("cumulative"));
        let stacked = v.get("stacked").and_then(Value::as_bool).unwrap_or(false);
        let default_y = match normalize {
            NormMode::Unit => "Normalized events",
            NormMode::Density => "Probability density",
            NormMode::Width => "Events / unit x",
            NormMode::Peak => "Normalized (peak = 1)",
            NormMode::None => "Events",
        };
        let meta = Meta::from_json(&v, "x", default_y, false);
        let theme = meta.theme;
        let clamp_flow = matches!(
            v.get("flow")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("clamp" | "fold" | "include")
        );

        // Determine raw list of histogram entries: either `histograms` / `series` array or single root object
        let items: Vec<&Value> = if let Some(arr) = v
            .get("histograms")
            .or_else(|| v.get("series"))
            .and_then(Value::as_array)
        {
            if arr.is_empty() {
                return Err("\"histograms\" cannot be empty".into());
            }
            arr.iter().collect()
        } else {
            vec![&v]
        };

        // If multiple unbinned sample series share no explicit edges, derive common range across all samples
        let mut shared_sample_range = meta.x_range;
        if shared_sample_range.is_none() && items.len() > 1 && v.get("edges").is_none() {
            let mut mn = f64::INFINITY;
            let mut mx = f64::NEG_INFINITY;
            let mut any_samples = false;
            for item in &items {
                if let Some(arr) = item
                    .get("samples")
                    .or_else(|| item.get("data"))
                    .and_then(Value::as_array)
                {
                    any_samples = true;
                    for x in arr.iter().filter_map(Value::as_f64) {
                        if x.is_finite() && (!meta.log_x || x > 0.0) {
                            mn = mn.min(x);
                            mx = mx.max(x);
                        }
                    }
                }
            }
            if any_samples && mn.is_finite() && mx.is_finite() && mx > mn {
                shared_sample_range = Some((mn, mx));
            }
        }

        let mut series = Vec::with_capacity(items.len());
        for (idx, item) in items.iter().enumerate() {
            let label = item
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let error_mode = ErrorMode::parse(item, &v);

            let (edges, values, mut err_lo, mut err_hi, stats) = if let Some(samples) =
                json_opt_f64_vec(item, "samples")?.or(json_opt_f64_vec(item, "data")?)
            {
                let weights = json_opt_f64_vec(item, "weights")?;
                if let Some(ref ws) = weights {
                    if ws.len() != samples.len() {
                        return Err(format!(
                            "histogram[{idx}].weights length ({}) != samples length ({})",
                            ws.len(),
                            samples.len()
                        ));
                    }
                }
                let edges =
                    parse_bins_spec(item, &v, Some(&samples), meta.log_x, shared_sample_range)?
                        .ok_or_else(|| format!("histogram[{idx}] failed to determine bin edges"))?;
                let (counts, sumw2_errs, st) =
                    bin_samples(&samples, weights.as_deref(), &edges, clamp_flow);
                let (elo, ehi) = match error_mode {
                    ErrorMode::Garwood => {
                        let (lo, hi): (Vec<f64>, Vec<f64>) =
                            counts.iter().map(|&c| crate::shapes::garwood(c)).unzip();
                        (Some(lo), Some(hi))
                    }
                    ErrorMode::Sqrt => (Some(sumw2_errs.clone()), Some(sumw2_errs)),
                    ErrorMode::Auto | ErrorMode::None => (None, None),
                };
                (edges, counts, elo, ehi, st)
            } else {
                let values = json_f64_vec(item, "values")?;
                if values.is_empty() {
                    return Err(format!("histogram[{idx}].values cannot be empty"));
                }
                let edges = match parse_bins_spec(item, &v, None, meta.log_x, meta.x_range)? {
                    Some(e) => e,
                    None => {
                        let (lo, hi) = meta.x_range.unwrap_or((0.0, values.len() as f64));
                        let use_log = matches!(
                            item.get("bin_scale")
                                .or_else(|| v.get("bin_scale"))
                                .and_then(Value::as_str)
                                .map(str::to_ascii_lowercase)
                                .as_deref(),
                            Some("log" | "logarithmic")
                        );
                        make_edges(lo, hi, values.len(), use_log)?
                    }
                };
                if edges.len() != values.len() + 1 {
                    return Err(format!(
                        "histogram[{idx}] has {} values but {} edges (expected {} edges)",
                        values.len(),
                        edges.len(),
                        values.len() + 1
                    ));
                }
                let sym = json_opt_f64_vec(item, "errors")?;
                let elo_raw = json_opt_f64_vec(item, "errors_lo")?;
                let ehi_raw = json_opt_f64_vec(item, "errors_hi")?;
                let (elo, ehi) = match (sym, elo_raw, ehi_raw) {
                    (Some(e), _, _) => {
                        if e.len() != values.len() {
                            return Err(format!("histogram[{idx}].errors length mismatch"));
                        }
                        (Some(e.clone()), Some(e))
                    }
                    (None, Some(lo), Some(hi)) => {
                        if lo.len() != values.len() || hi.len() != values.len() {
                            return Err(format!(
                                "histogram[{idx}] errors_lo/errors_hi length mismatch"
                            ));
                        }
                        (Some(lo), Some(hi))
                    }
                    (None, None, None) if error_mode == ErrorMode::Garwood => {
                        let (lo, hi): (Vec<f64>, Vec<f64>) =
                            values.iter().map(|&y| crate::shapes::garwood(y)).unzip();
                        (Some(lo), Some(hi))
                    }
                    (None, None, None) if error_mode == ErrorMode::Sqrt => {
                        let e: Vec<f64> = values.iter().map(|&y| y.max(0.0).sqrt()).collect();
                        (Some(e.clone()), Some(e))
                    }
                    _ => (None, None),
                };
                let st = stats_from_binned(&edges, &values);
                (edges, values, elo, ehi, st)
            };

            let item_stacked = if items.len() > 1 {
                item.get("stacked").and_then(Value::as_bool)
            } else {
                None
            };
            let raw_stack_group = item
                .get("stack_group")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let wants_stack = match (item_stacked, &raw_stack_group) {
                (Some(b), _) => b,
                (None, Some(_)) => true,
                (None, None) => stacked,
            };

            let raw_fill_alpha = item
                .get("fill_alpha")
                .or_else(|| item.get("alpha"))
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("fill_alpha").or_else(|| v.get("alpha"))
                    } else {
                        None
                    }
                })
                .and_then(Value::as_f64)
                .map(|a| a.clamp(0.0, 1.0));
            let default_draw = if wants_stack || raw_fill_alpha.is_some_and(|a| a > 0.0) {
                DrawMode::StepFilled
            } else {
                DrawMode::Step
            };
            let draw = DrawMode::parse(
                item.get("draw")
                    .or_else(|| {
                        if items.len() == 1 {
                            v.get("draw")
                        } else {
                            None
                        }
                    })
                    .and_then(Value::as_str),
                default_draw,
            );
            // `draw: "points"` NEVER stacks on top of histograms; `draw: "none"` only stacks if explicitly asked.
            let series_stacked = match draw {
                DrawMode::Points => false,
                DrawMode::None => item_stacked.unwrap_or(false),
                _ => wants_stack,
            };
            let stack_group = if series_stacked {
                raw_stack_group
            } else {
                None
            };

            let color = theme.parse_color(
                item.get("color")
                    .or_else(|| {
                        if items.len() == 1 {
                            v.get("color")
                        } else {
                            None
                        }
                    })
                    .and_then(Value::as_str),
                idx,
            );
            let fill_color = item
                .get("fill_color")
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("fill_color")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .unwrap_or(color);
            let fill_alpha = match draw {
                DrawMode::StepFilled | DrawMode::Bar => {
                    Some(raw_fill_alpha.unwrap_or(if series_stacked { 0.80 } else { 0.28 }))
                }
                _ => raw_fill_alpha,
            };
            let hatch = HatchStyle::parse(
                item.get("hatch")
                    .or_else(|| {
                        if items.len() == 1 {
                            v.get("hatch")
                        } else {
                            None
                        }
                    })
                    .and_then(Value::as_str),
            );
            let default_style = match draw {
                DrawMode::Points | DrawMode::None => LineStyle::None,
                _ => LineStyle::Solid,
            };
            let style = LineStyle::parse(
                item.get("style")
                    .or_else(|| item.get("line_style"))
                    .or_else(|| {
                        if items.len() == 1 {
                            v.get("style").or_else(|| v.get("line_style"))
                        } else {
                            None
                        }
                    })
                    .and_then(Value::as_str),
                default_style,
            );
            let line_width = item
                .get("line_width")
                .or_else(|| item.get("width").filter(|_| items.len() > 1))
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("line_width")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_f64)
                .unwrap_or(if series_stacked { 1.6 } else { 2.2 })
                .clamp(0.4, 10.0);
            let default_marker = match draw {
                DrawMode::Points => Some(20 + (idx as i32 % 4)),
                _ => None,
            };
            let marker = parse_marker(
                item.get("marker").or_else(|| {
                    if items.len() == 1 {
                        v.get("marker")
                    } else {
                        None
                    }
                }),
                default_marker,
            );
            let marker_size = item
                .get("marker_size")
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("marker_size")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_f64)
                .unwrap_or(1.05)
                .clamp(0.2, 4.0);
            let marker_edge_color = item
                .get("marker_edge_color")
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("marker_edge_color")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)));
            let clip_markers = item.get("clip_markers").and_then(Value::as_bool);
            let bar_width = item
                .get("bar_width")
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("bar_width")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_f64)
                .unwrap_or(0.82)
                .clamp(0.1, 1.0);
            let raw_error_style = item
                .get("error_style")
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("error_style")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_str);
            let raw_error_hatch = item
                .get("error_hatch")
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("error_hatch")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_str);
            let parsed_error_hatch = HatchStyle::parse(raw_error_hatch);
            let error_style = if raw_error_style.is_some() {
                ErrorStyle::parse(raw_error_style, draw)
            } else if !parsed_error_hatch.is_none() {
                ErrorStyle::Hatch
            } else {
                ErrorStyle::parse(None, draw)
            };
            let error_hatch = if !parsed_error_hatch.is_none() {
                parsed_error_hatch
            } else {
                HatchStyle::Slash
            };
            let explicit_error_style = raw_error_style.is_some() || !parsed_error_hatch.is_none();
            let error_color = item
                .get("error_color")
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("error_color")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)));
            let x_err = item
                .get("x_err")
                .or_else(|| {
                    if items.len() == 1 {
                        v.get("x_err")
                    } else {
                        None
                    }
                })
                .and_then(Value::as_bool)
                .unwrap_or(true);

            // Auto-attach sqrt(N) errors for `draw: "points"` when no explicit errors given and values >= 0
            if draw == DrawMode::Points
                && err_lo.is_none()
                && err_hi.is_none()
                && error_style != ErrorStyle::None
                && error_mode != ErrorMode::None
            {
                let e: Vec<f64> = values.iter().map(|&y| y.max(0.0).sqrt()).collect();
                err_lo = Some(e.clone());
                err_hi = Some(e);
            }

            series.push(HistSeries {
                label,
                edges,
                values,
                err_lo,
                err_hi,
                draw,
                stacked: series_stacked,
                stack_group,
                color,
                fill_color,
                fill_alpha,
                hatch,
                style,
                line_width,
                marker,
                marker_size,
                marker_edge_color,
                clip_markers,
                bar_width,
                error_style,
                error_hatch,
                error_color,
                explicit_error_style,
                x_err,
                stats,
            });
        }

        // Validate identical bin edges within each stack group
        let mut group_edges: HashMap<String, (&[f64], usize)> = HashMap::new();
        for (i, s) in series.iter().enumerate() {
            if !s.stacked {
                continue;
            }
            let key = s.stack_group.clone().unwrap_or_default();
            if let Some(&(e0, _)) = group_edges.get(&key) {
                if s.edges.len() != e0.len()
                    || s.edges
                        .iter()
                        .zip(e0)
                        .any(|(a, b)| (a - b).abs() > 1e-9 * (1.0 + b.abs()))
                {
                    return Err(format!(
                        "stacked histograms must share identical bin edges (mismatch at index {i})"
                    ));
                }
            } else {
                group_edges.insert(key, (&s.edges, i));
            }
        }

        let stats_box = v.get("stats_box").and_then(Value::as_bool).unwrap_or(false);
        let legend_pos = LegendPos::parse(
            v.get("legend_pos").and_then(Value::as_str),
            LegendPos::TopRight,
        );
        let vlines = RefLine::parse_list(&v, "vlines", "x", theme)?;
        let hlines = RefLine::parse_list(&v, "hlines", "y", theme)?;

        Ok(HistSpec {
            meta,
            series,
            stacked,
            normalize,
            cumulative,
            stats_box,
            legend_pos,
            vlines,
            hlines,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

type TransformedSeries = (Vec<f64>, Option<Vec<f64>>, Option<Vec<f64>>);

fn transform_series(s: &HistSeries, norm: NormMode, cum: CumulativeMode) -> TransformedSeries {
    let mut vals = s.values.clone();
    let mut elo = s.err_lo.clone();
    let mut ehi = s.err_hi.clone();

    // Optional cumulative sum before normalization
    match cum {
        CumulativeMode::None => {}
        CumulativeMode::Forward => {
            let mut acc = 0.0;
            let mut v2 = 0.0;
            let mut v2h = 0.0;
            for i in 0..vals.len() {
                acc += vals[i];
                vals[i] = acc;
                if let Some(ref mut el) = elo {
                    v2 += el[i] * el[i];
                    el[i] = v2.sqrt();
                }
                if let Some(ref mut eh) = ehi {
                    v2h += eh[i] * eh[i];
                    eh[i] = v2h.sqrt();
                }
            }
        }
        CumulativeMode::Reverse => {
            let mut acc = 0.0;
            let mut v2 = 0.0;
            let mut v2h = 0.0;
            for i in (0..vals.len()).rev() {
                acc += vals[i];
                vals[i] = acc;
                if let Some(ref mut el) = elo {
                    v2 += el[i] * el[i];
                    el[i] = v2.sqrt();
                }
                if let Some(ref mut eh) = ehi {
                    v2h += eh[i] * eh[i];
                    eh[i] = v2h.sqrt();
                }
            }
        }
    }

    match norm {
        NormMode::None => {}
        NormMode::Unit => {
            let sum: f64 = vals.iter().copied().filter(|x| x.is_finite()).sum();
            if sum > 0.0 {
                let k = 1.0 / sum;
                vals.iter_mut().for_each(|x| *x *= k);
                if let Some(ref mut el) = elo {
                    el.iter_mut().for_each(|x| *x *= k);
                }
                if let Some(ref mut eh) = ehi {
                    eh.iter_mut().for_each(|x| *x *= k);
                }
            }
        }
        NormMode::Density => {
            // Matches `numpy.histogram(..., density=True)`: p_i = count_i / (total * dx_i),
            // so that sum_i p_i * dx_i == 1 for both uniform and variable/log-spaced bins.
            let total: f64 = vals.iter().copied().filter(|x| x.is_finite()).sum();
            if total > 0.0 {
                for i in 0..vals.len() {
                    let denom = total * (s.edges[i + 1] - s.edges[i]).max(1e-300);
                    vals[i] /= denom;
                    if let Some(ref mut el) = elo {
                        el[i] /= denom;
                    }
                    if let Some(ref mut eh) = ehi {
                        eh[i] /= denom;
                    }
                }
            }
        }
        NormMode::Width => {
            for i in 0..vals.len() {
                let dx = (s.edges[i + 1] - s.edges[i]).max(1e-300);
                vals[i] /= dx;
                if let Some(ref mut el) = elo {
                    el[i] /= dx;
                }
                if let Some(ref mut eh) = ehi {
                    eh[i] /= dx;
                }
            }
        }
        NormMode::Peak => {
            let peak = vals
                .iter()
                .copied()
                .filter(|x| x.is_finite())
                .fold(0.0f64, f64::max);
            if peak > 0.0 {
                let k = 1.0 / peak;
                vals.iter_mut().for_each(|x| *x *= k);
                if let Some(ref mut el) = elo {
                    el.iter_mut().for_each(|x| *x *= k);
                }
                if let Some(ref mut eh) = ehi {
                    eh.iter_mut().for_each(|x| *x *= k);
                }
            }
        }
    }

    (vals, elo, ehi)
}

fn draw_stats_box(
    c: &mut Canvas,
    pad: &Pad,
    stats: HistStats,
    x_right: f64,
    y_top: f64,
    font: u16,
) {
    let rows = [
        ("Entries", format_g(stats.entries, 5)),
        ("Mean", format_g(stats.mean, 4)),
        ("Std Dev", format_g(stats.std_dev, 4)),
    ];
    let text_size = 0.028;
    let pad_x = 12.0;
    let pad_y = 8.0;
    let row_h = (text_size * pad.height * 1.45).max(22.0);
    let label_w = rows
        .iter()
        .map(|(k, _)| Latex::new(k, 0.0, 0.0, text_size, font, 12).size(pad).width)
        .fold(0.0f64, f64::max);
    let val_w = rows
        .iter()
        .map(|(_, v)| Latex::new(v, 0.0, 0.0, text_size, font, 32).size(pad).width)
        .fold(0.0f64, f64::max);
    let box_w = pad_x + label_w + 22.0 + val_w + pad_x;
    let box_h = 2.0 * pad_y + rows.len() as f64 * row_h;
    let bx = x_right - box_w;
    let border = Stroke::solid(Color(0.55, 0.55, 0.55), c.line_unit());
    c.rect(bx, y_top, box_w, box_h, Some(Color::WHITE), Some(&border));
    for (i, (k, v)) in rows.iter().enumerate() {
        let cy = y_top + pad_y + (i as f64 + 0.5) * row_h;
        Latex::new(k, pix(bx + pad_x), pix(cy), text_size, font, 12).draw(c, pad);
        Latex::new(v, pix(x_right - pad_x), pix(cy), text_size, font, 32).draw(c, pad);
    }
}

/// Render a generic 1D histogram figure (single, overlaid, or stacked).
pub fn draw(spec: &HistSpec) -> Result<Canvas, String> {
    let w = spec.meta.width.unwrap_or(W);
    let h = spec.meta.height.unwrap_or(H);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();
    let theme = spec.meta.theme;

    // Transform each series (cumulative + normalization)
    let transformed: Vec<TransformedSeries> = spec
        .series
        .iter()
        .map(|s| transform_series(s, spec.normalize, spec.cumulative))
        .collect();

    // Compute stacked baselines and top values per stack group (unstacked series & points keep baseline 0)
    let mut group_running: HashMap<String, Vec<f64>> = HashMap::new();
    let mut bases: Vec<Vec<f64>> = Vec::with_capacity(spec.series.len());
    let mut tops: Vec<Vec<f64>> = Vec::with_capacity(spec.series.len());
    for (s, (vals, _, _)) in spec.series.iter().zip(&transformed) {
        if s.stacked {
            let key = s.stack_group.clone().unwrap_or_default();
            let running = group_running
                .entry(key)
                .or_insert_with(|| vec![0.0; vals.len()]);
            bases.push(running.clone());
            for (r, &v) in running.iter_mut().zip(vals) {
                *r += v.max(0.0);
            }
            tops.push(running.clone());
        } else {
            bases.push(vec![0.0; vals.len()]);
            tops.push(vals.clone());
        }
    }

    // Determine x range
    let (xmin, xmax) = match spec.meta.x_range {
        Some((lo, hi)) => {
            if spec.meta.log_x && lo <= 0.0 {
                return Err(format!(
                    "log_x requires positive x_range lower bound (got {lo})"
                ));
            }
            (lo, hi)
        }
        None => {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for s in &spec.series {
                for &e in &s.edges {
                    if e.is_finite() && (!spec.meta.log_x || e > 0.0) {
                        lo = lo.min(e);
                        hi = hi.max(e);
                    }
                }
            }
            if !lo.is_finite() || !hi.is_finite() || hi <= lo {
                return Err(
                    "cannot determine valid x range (check positive edges for log_x)".into(),
                );
            }
            (lo, hi)
        }
    };

    // Determine y range
    let mut yhi = f64::NEG_INFINITY;
    let mut ylo_all = f64::INFINITY;
    let mut ylo_pos = f64::INFINITY;
    for (idx, ((vals, elo, ehi), top)) in transformed.iter().zip(&tops).enumerate() {
        let _ = idx;
        for (i, &t) in top.iter().enumerate() {
            let up = ehi.as_ref().map(|e| e[i]).unwrap_or(0.0);
            let dn = elo.as_ref().map(|e| e[i]).unwrap_or(0.0);
            if t.is_finite() {
                yhi = yhi.max(t + up);
                ylo_all = ylo_all.min(t - dn);
                if t > 0.0 {
                    ylo_pos = ylo_pos.min((t - dn).max(t * 0.5));
                }
                if vals[i] > 0.0 {
                    ylo_pos = ylo_pos.min(vals[i]);
                }
            }
        }
    }
    if !yhi.is_finite() || yhi <= 0.0 {
        yhi = 1.0;
    }
    let has_top_box = theme.label_loc.is_inside()
        || spec.stats_box
        || spec.series.iter().any(|s| !s.label.is_empty());
    let (ymin, ymax) = match spec.meta.y_range {
        Some((lo, hi)) => {
            if spec.meta.log_y && lo <= 0.0 {
                return Err(format!(
                    "log_y requires positive y_range lower bound (got {lo})"
                ));
            }
            (lo, hi)
        }
        None => {
            if spec.meta.log_y {
                let lo = if ylo_pos.is_finite() && ylo_pos > 0.0 {
                    10f64.powf((ylo_pos * 0.4).log10().floor())
                } else {
                    1e-3 * yhi
                };
                let mult = if theme.label_loc.is_inside() {
                    40.0
                } else if has_top_box {
                    18.0
                } else {
                    8.0
                };
                (lo, (yhi * mult).max(lo * 10.0))
            } else {
                let lo = if ylo_all < 0.0 { ylo_all * 1.12 } else { 0.0 };
                let mult = if theme.label_loc.is_inside() {
                    1.46
                } else if has_top_box {
                    1.32
                } else {
                    1.18
                };
                (lo, yhi * mult)
            }
        }
    };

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
    let top_margin = if title_above_header { 0.14 } else { 0.085 };
    let mut f = pad_rect.frame(0.14, 0.045, 0.135, top_margin, xmin, xmax, ymin, ymax);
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

    let clamp_y_lo = if f.logy { f.ymin * 0.5 } else { f.ymin };
    let clamp_x_lo = if f.logx { f.xmin * 0.5 } else { f.xmin };
    let map_x =
        |x: f64, frame: &Frame| frame.px(frame.ux(if frame.logx { x.max(clamp_x_lo) } else { x }));
    let map_y =
        |y: f64, frame: &Frame| frame.py(frame.uy(if frame.logy { y.max(clamp_y_lo) } else { y }));

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);

    // Reference lines behind or alongside data
    draw_ref_lines(&mut c, &pad, &f, &spec.vlines, &spec.hlines, theme);

    let mut obstacles = LegendObstacles::default();
    let mut unclipped_markers: Vec<(i32, f64, f64, f64, Color, Option<Color>)> = Vec::new();
    let eps_x = (xmax - xmin).abs() * 1e-6 + 1e-9;
    let eps_y = (ymax - ymin).abs() * 1e-6 + 1e-9;
    let in_frame_data = |x: f64, y: f64| {
        x >= xmin - eps_x && x <= xmax + eps_x && y >= ymin - eps_y && y <= ymax + eps_y
    };

    for (idx, s) in spec.series.iter().enumerate() {
        let base = &bases[idx];
        let top = &tops[idx];
        let (_, elo, ehi) = &transformed[idx];
        let n = top.len();
        let cm = s.clip_markers.unwrap_or(spec.meta.clip_markers);

        // 1. Filled regions & hatches (Step, StepFilled, Bar)
        match s.draw {
            DrawMode::Step | DrawMode::StepFilled => {
                let alpha = s.fill_alpha.unwrap_or(0.0);
                let is_filled = alpha > 0.0 || !s.hatch.is_none();
                for i in 0..n {
                    if f.logx && s.edges[i + 1] <= 0.0 {
                        continue;
                    }
                    let y_bot = base[i].max(clamp_y_lo);
                    let y_top = top[i].max(clamp_y_lo);
                    if y_top <= y_bot {
                        continue;
                    }
                    let x0 = map_x(s.edges[i], &f);
                    let x1 = map_x(s.edges[i + 1], &f);
                    let py0 = map_y(y_top, &f);
                    let py1 = map_y(y_bot, &f);
                    if is_filled {
                        if alpha > 0.0 {
                            c.root_box(x0, py0, x1, py1, s.fill_color, alpha);
                        }
                        if !s.hatch.is_none() {
                            draw_hatch_rect(&mut c, x0, py0, x1, py1, s.color, s.hatch, 9.0, 0.75);
                        }
                        obstacles.push_rect(x0, py0, x1, py1, 0.65);
                    } else {
                        // Light interior occupancy so empty sky beats sitting inside a tall hollow peak
                        obstacles.push_rect(x0, py0, x1, py1, 0.18);
                    }
                }
            }
            DrawMode::Bar => {
                let alpha = s.fill_alpha.unwrap_or(0.75);
                let stroke =
                    (!s.style.is_none()).then(|| s.style.stroke(&c, s.color, s.line_width));
                for i in 0..n {
                    if f.logx && s.edges[i + 1] <= 0.0 {
                        continue;
                    }
                    let y_bot = base[i].max(clamp_y_lo);
                    let y_top = top[i].max(clamp_y_lo);
                    if y_top <= y_bot {
                        continue;
                    }
                    let bx0 = map_x(s.edges[i], &f);
                    let bx1 = map_x(s.edges[i + 1], &f);
                    let bw = (bx1 - bx0) * s.bar_width;
                    let pad_side = 0.5 * ((bx1 - bx0) - bw);
                    let x0 = bx0 + pad_side;
                    let x1 = bx1 - pad_side;
                    let py0 = map_y(y_top, &f);
                    let py1 = map_y(y_bot, &f);
                    if alpha > 0.0 {
                        c.root_box(x0, py0, x1, py1, s.fill_color, alpha);
                    }
                    if !s.hatch.is_none() {
                        draw_hatch_rect(&mut c, x0, py0, x1, py1, s.color, s.hatch, 9.0, 0.75);
                    }
                    if let Some(ref pen) = stroke {
                        c.rect(x0, py0, x1 - x0, py1 - py0, None, Some(pen));
                    }
                    obstacles.push_rect(x0, py0, x1, py1, 0.85);
                }
            }
            DrawMode::Line => {
                if let Some(alpha) = s.fill_alpha {
                    if alpha > 0.0 {
                        let mut poly = Vec::with_capacity(n + 2);
                        let mut first_x = None;
                        let mut last_x = None;
                        for (i, &t) in top.iter().enumerate() {
                            if f.logx && s.edges[i + 1] <= 0.0 {
                                continue;
                            }
                            let xm = 0.5 * (map_x(s.edges[i], &f) + map_x(s.edges[i + 1], &f));
                            if first_x.is_none() {
                                first_x = Some(xm);
                            }
                            last_x = Some(xm);
                            poly.push((xm, map_y(t, &f)));
                        }
                        if let (Some(fx), Some(lx)) = (first_x, last_x) {
                            let y0 = map_y(clamp_y_lo, &f);
                            poly.push((lx, y0));
                            poly.push((fx, y0));
                            c.fill_alpha(&poly, s.fill_color, alpha);
                        }
                    }
                }
            }
            DrawMode::Points | DrawMode::None => {}
        }

        // Resolve contrasting error colour (explicit `error_color`, else dark `#333333` for hatched bands on filled bars)
        let err_col = s.error_color.unwrap_or_else(|| {
            if s.error_style == ErrorStyle::Hatch
                && matches!(s.draw, DrawMode::StepFilled | DrawMode::Bar)
                && s.fill_alpha.unwrap_or(0.0) > 0.0
            {
                Color::hex("#333333").unwrap()
            } else {
                s.color
            }
        });

        // 2. Error bands / hatched uncertainty bands (never conflate `s.hatch` with `error_style == Hatch`!)
        if (!s.stacked || s.explicit_error_style) && s.error_style != ErrorStyle::None {
            if let (Some(el), Some(eh)) = (elo, ehi) {
                match s.error_style {
                    ErrorStyle::Band | ErrorStyle::Hatch => {
                        for i in 0..n {
                            if f.logx && s.edges[i + 1] <= 0.0 {
                                continue;
                            }
                            let lo = (top[i] - el[i]).max(clamp_y_lo);
                            let hi = (top[i] + eh[i]).max(clamp_y_lo);
                            if hi > lo {
                                let x0 = map_x(s.edges[i], &f);
                                let x1 = map_x(s.edges[i + 1], &f);
                                let py0 = map_y(hi, &f);
                                let py1 = map_y(lo, &f);
                                if s.error_style == ErrorStyle::Band {
                                    c.root_box(x0, py0, x1, py1, err_col, 0.22);
                                } else {
                                    draw_hatch_rect(
                                        &mut c,
                                        x0,
                                        py0,
                                        x1,
                                        py1,
                                        err_col,
                                        s.error_hatch,
                                        8.0,
                                        0.78,
                                    );
                                }
                                obstacles.push_rect(x0, py0, x1, py1, 0.7);
                            }
                        }
                    }
                    ErrorStyle::Bars | ErrorStyle::None => {}
                }
            }
        }

        // 3. Outlines / curves / markers / error bars
        match s.draw {
            DrawMode::Step | DrawMode::StepFilled => {
                if !s.style.is_none() {
                    let mut pts = Vec::with_capacity(2 * n + 2);
                    let mut started = false;
                    for (i, &tv) in top.iter().enumerate() {
                        if f.logx && s.edges[i + 1] <= 0.0 {
                            continue;
                        }
                        let x0 = map_x(s.edges[i], &f);
                        let x1 = map_x(s.edges[i + 1], &f);
                        let py = map_y(tv, &f);
                        if !started {
                            if !s.stacked && s.draw == DrawMode::StepFilled {
                                pts.push((x0, map_y(clamp_y_lo, &f)));
                            }
                            started = true;
                        }
                        pts.push((x0, py));
                        pts.push((x1, py));
                    }
                    if started && !s.stacked && s.draw == DrawMode::StepFilled {
                        if let Some(&(lx, _)) = pts.last() {
                            pts.push((lx, map_y(clamp_y_lo, &f)));
                        }
                    }
                    let pen = s.style.stroke(&c, s.color, s.line_width);
                    c.polyline(&pts, &pen);
                    obstacles.push_polyline(pts, 1.0);
                }
                if let Some(m) = s.marker {
                    for (i, &t) in top.iter().enumerate() {
                        if f.logx && s.edges[i + 1] <= 0.0 {
                            continue;
                        }
                        if f.logy && t <= 0.0 {
                            continue;
                        }
                        let x_mid = 0.5 * (s.edges[i] + s.edges[i + 1]);
                        let xm = 0.5 * (map_x(s.edges[i], &f) + map_x(s.edges[i + 1], &f));
                        let ym = map_y(t, &f);
                        obstacles.push_point(xm, ym, 1.0);
                        if cm {
                            draw_marker_with_edge(
                                &mut c,
                                m,
                                xm,
                                ym,
                                s.marker_size,
                                s.color,
                                s.marker_edge_color,
                            );
                        } else if in_frame_data(x_mid, t) {
                            unclipped_markers.push((
                                m,
                                xm,
                                ym,
                                s.marker_size,
                                s.color,
                                s.marker_edge_color,
                            ));
                        }
                    }
                }
            }
            DrawMode::Line => {
                let mut pts = Vec::with_capacity(n);
                let mut data_pts = Vec::with_capacity(n);
                for (i, &t) in top.iter().enumerate() {
                    if f.logx && s.edges[i + 1] <= 0.0 {
                        continue;
                    }
                    if f.logy && t <= 0.0 {
                        continue;
                    }
                    let x_mid = 0.5 * (s.edges[i] + s.edges[i + 1]);
                    let xm = 0.5 * (map_x(s.edges[i], &f) + map_x(s.edges[i + 1], &f));
                    let ym = map_y(t, &f);
                    pts.push((xm, ym));
                    data_pts.push((x_mid, t, xm, ym));
                }
                if !s.style.is_none() {
                    let pen = s.style.stroke(&c, s.color, s.line_width);
                    c.polyline(&pts, &pen);
                }
                obstacles.push_polyline(pts, 1.0);
                if let Some(m) = s.marker {
                    for &(x_mid, t, xm, ym) in &data_pts {
                        obstacles.push_point(xm, ym, 1.0);
                        if cm {
                            draw_marker_with_edge(
                                &mut c,
                                m,
                                xm,
                                ym,
                                s.marker_size,
                                s.color,
                                s.marker_edge_color,
                            );
                        } else if in_frame_data(x_mid, t) {
                            unclipped_markers.push((
                                m,
                                xm,
                                ym,
                                s.marker_size,
                                s.color,
                                s.marker_edge_color,
                            ));
                        }
                    }
                }
            }
            DrawMode::Points => {
                let ep = Stroke::solid(err_col, (s.line_width * 0.78).max(1.2) * c.line_unit());
                let m_style = s.marker.unwrap_or(20);
                let mut pts = Vec::with_capacity(n);
                for (i, &t) in top.iter().enumerate() {
                    if f.logx && s.edges[i + 1] <= 0.0 {
                        continue;
                    }
                    let x0 = map_x(s.edges[i], &f);
                    let x1 = map_x(s.edges[i + 1], &f);
                    let xm = 0.5 * (x0 + x1);
                    if f.logy && t <= 0.0 {
                        // Still draw upward Poisson/Garwood error bar from axis floor `f.ymin` up to `t + err_hi`
                        if s.error_style == ErrorStyle::Bars {
                            if let Some(eh) = ehi {
                                let y_hi_val = t + eh[i].max(0.0);
                                if y_hi_val.is_finite() && y_hi_val > f.ymin {
                                    let y_dn = f.bottom;
                                    let y_up = map_y(y_hi_val, &f);
                                    c.line(xm, y_dn, xm, y_up, &ep);
                                    obstacles.push_segment((xm, y_dn), (xm, y_up), 0.7);
                                }
                            }
                        }
                        continue;
                    }
                    let x_mid = 0.5 * (s.edges[i] + s.edges[i + 1]);
                    let ym = map_y(t, &f);
                    pts.push((xm, ym));
                    obstacles.push_point(xm, ym, 1.0);
                    if s.x_err {
                        c.line(x0, ym, x1, ym, &ep);
                    }
                    if s.error_style == ErrorStyle::Bars {
                        if let (Some(el), Some(eh)) = (elo, ehi) {
                            let y_dn = map_y((t - el[i]).max(clamp_y_lo), &f);
                            let y_up = map_y((t + eh[i]).max(clamp_y_lo), &f);
                            c.line(xm, y_dn, xm, y_up, &ep);
                            obstacles.push_segment((xm, y_dn), (xm, y_up), 0.7);
                        }
                    }
                    if cm {
                        draw_marker_with_edge(
                            &mut c,
                            m_style,
                            xm,
                            ym,
                            s.marker_size,
                            s.color,
                            s.marker_edge_color,
                        );
                    } else if in_frame_data(x_mid, t) {
                        unclipped_markers.push((
                            m_style,
                            xm,
                            ym,
                            s.marker_size,
                            s.color,
                            s.marker_edge_color,
                        ));
                    }
                }
                if !s.style.is_none() && pts.len() >= 2 {
                    let pen = s.style.stroke(&c, s.color, s.line_width);
                    c.polyline(&pts, &pen);
                    obstacles.push_polyline(pts, 1.0);
                }
            }
            DrawMode::Bar | DrawMode::None => {}
        }

        // Vertical error bars if requested on Step / StepFilled / Bar / Line / None
        if (!s.stacked || s.explicit_error_style)
            && s.draw != DrawMode::Points
            && s.error_style == ErrorStyle::Bars
        {
            if let (Some(el), Some(eh)) = (elo, ehi) {
                let ep = Stroke::solid(err_col, 1.5 * c.line_unit());
                for (i, &t) in top.iter().enumerate() {
                    if f.logx && s.edges[i + 1] <= 0.0 {
                        continue;
                    }
                    let xm = 0.5 * (map_x(s.edges[i], &f) + map_x(s.edges[i + 1], &f));
                    if f.logy && t <= 0.0 {
                        let y_hi_val = t + eh[i].max(0.0);
                        if y_hi_val.is_finite() && y_hi_val > f.ymin {
                            let y_dn = f.bottom;
                            let y_up = map_y(y_hi_val, &f);
                            c.line(xm, y_dn, xm, y_up, &ep);
                            obstacles.push_segment((xm, y_dn), (xm, y_up), 0.6);
                        }
                        continue;
                    }
                    let y_dn = map_y((t - el[i]).max(clamp_y_lo), &f);
                    let y_up = map_y((t + eh[i]).max(clamp_y_lo), &f);
                    c.line(xm, y_dn, xm, y_up, &ep);
                    obstacles.push_segment((xm, y_dn), (xm, y_up), 0.6);
                }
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
    for (m, xm, ym, msz, col, edge) in unclipped_markers {
        draw_marker_with_edge(&mut c, m, xm, ym, msz, col, edge);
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

    // Optional top-center title placed cleanly above any above-frame CMS/lumi header row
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

    // Legend
    let mut leg_items: Vec<RichLegendItem> = Vec::new();
    for s in &spec.series {
        if s.label.is_empty() {
            continue;
        }
        let is_unc_only = (s.draw == DrawMode::None
            || (matches!(s.draw, DrawMode::StepFilled | DrawMode::Bar)
                && s.fill_alpha.unwrap_or(0.0) <= 0.0
                && s.hatch.is_none())
            || (matches!(s.draw, DrawMode::Step | DrawMode::Line)
                && s.style.is_none()
                && s.fill_alpha.unwrap_or(0.0) <= 0.0))
            && s.err_lo.is_some()
            && matches!(s.error_style, ErrorStyle::Hatch | ErrorStyle::Band);

        let (fill, band_lines, line) = if is_unc_only {
            let ec = s.error_color.unwrap_or(s.color);
            let alpha = if s.error_style == ErrorStyle::Hatch {
                0.28
            } else {
                0.25
            };
            let bl_style = if s.error_style == ErrorStyle::Hatch {
                LineStyle::Solid
            } else {
                LineStyle::Dashed
            };
            (Some((ec, alpha)), Some((ec, 1.2, bl_style)), None)
        } else if matches!(s.draw, DrawMode::StepFilled | DrawMode::Bar) {
            let fill = s
                .fill_alpha
                .filter(|&a| a > 0.0)
                .map(|a| (s.fill_color, a))
                .or_else(|| (!s.hatch.is_none()).then_some((s.color, 0.25)));
            (fill, None, None)
        } else {
            let fill = s
                .fill_alpha
                .filter(|&a| a > 0.0)
                .map(|a| (s.fill_color, a))
                .or_else(|| {
                    if s.err_lo.is_some()
                        && matches!(s.error_style, ErrorStyle::Band | ErrorStyle::Hatch)
                    {
                        let ec = s.error_color.unwrap_or(s.color);
                        Some((ec, 0.22))
                    } else {
                        None
                    }
                });
            let line = (!s.style.is_none()).then_some((s.color, s.line_width, s.style));
            (fill, None, line)
        };
        let marker = s.marker.map(|m| (m, s.marker_size.min(1.1), s.color));
        leg_items.push(RichLegendItem {
            label: s.label.clone(),
            fill,
            band_lines,
            line,
            marker,
            marker_edge: s.marker_edge_color,
        });
    }
    let placed = place_legend(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta,
        header_bot,
        spec.legend_pos,
        &leg_items,
        0.031,
        18.0,
        &obstacles,
    );
    let top_right_used_bottom = match placed {
        Some((LegendPos::TopRight, rect)) => rect.3 + 10.0,
        _ => {
            if theme.label_loc.is_inside_right() {
                header_bot + 6.0
            } else {
                f.top + 16.0
            }
        }
    };

    if spec.stats_box {
        draw_stats_box(
            &mut c,
            &pad,
            spec.series[0].stats,
            f.x1 - 18.0,
            top_right_used_bottom,
            theme.font,
        );
    }

    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_simple_single_histogram_with_log_axes_and_minor_grid() {
        let json = r##"{
            "experiment": "none",
            "title": "Generic Log-Log Distribution",
            "x_title": "p_{T} [GeV]",
            "y_title": "Events / bin",
            "edges": [10, 20, 40, 80, 160, 320, 640],
            "values": [4200, 1850, 640, 195, 48, 11],
            "poisson_errors": true,
            "draw": "stepfilled",
            "color": "steelblue",
            "fill_alpha": 0.25,
            "hatch": "/",
            "log_x": true,
            "log_y": true,
            "grid": true,
            "minor_grid": true,
            "stats_box": true,
            "vlines": [{"x": 80, "label": "p_{T} > 80 GeV", "color": "crimson", "style": "--"}]
        }"##;
        let spec = HistSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        assert!(svg.contains("Entries"));
        assert!(svg.contains("10"));
    }

    #[test]
    fn bins_raw_samples_and_draws_multi_series_styles() {
        let json = r##"{
            "experiment": "cms",
            "status": "Simulation",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "x_title": "Observable x",
            "y_title": "Normalized events",
            "bins": 6,
            "x_range": [0.0, 60.0],
            "normalize": "unit",
            "grid_x": true,
            "grid_y": true,
            "grid_style": "dashed",
            "histograms": [
                {"label": "Sample A", "samples": [5, 12, 15, 18, 22, 24, 28, 35, 44], "draw": "stepfilled", "color": "C0", "fill_alpha": 0.3},
                {"label": "Sample B", "samples": [15, 25, 31, 33, 38, 41, 45, 52, 55], "draw": "step", "color": "crimson", "style": "longdash", "line_width": 2.6},
                {"label": "Data", "samples": [8, 16, 21, 26, 29, 34, 42, 48], "draw": "points", "color": "black", "marker": "o"}
            ]
        }"##;
        let spec = HistSpec::from_json(json).unwrap();
        assert_eq!(spec.series.len(), 3);
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        assert!(svg.contains("Sample A") && svg.contains("Sample B") && svg.contains("Data"));
    }

    #[test]
    fn draws_stacked_and_bar_modes() {
        let json = r##"{
            "edges": [0, 1, 2, 3, 4],
            "stacked": true,
            "histograms": [
                {"label": "Bkg 1", "values": [10, 20, 15, 8], "color": "skyblue"},
                {"label": "Bkg 2", "values": [5, 12, 18, 4], "color": "orange", "hatch": "\\"}
            ]
        }"##;
        let spec = HistSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Bkg 1") && svg.contains("Bkg 2"));
    }

    #[test]
    fn auto_legend_dodges_right_peak_and_supports_unclipped_outlined_markers_and_annotations() {
        let json = r##"{
            "experiment": "none",
            "edges": [0, 1, 2, 3, 4, 5],
            "y_range": [0.0, 100.0],
            "legend_pos": "auto",
            "legend_alpha": 0.85,
            "legend_bg": "#f8f9fa",
            "clip_markers": false,
            "annotations": [
                {"text": "Peak region", "x": 4.2, "y": 95.0, "angle": -15.0, "color": "crimson"}
            ],
            "histograms": [
                {"label": "Right-skewed", "values": [2, 3, 5, 85, 100], "draw": "stepfilled", "color": "steelblue", "fill_alpha": 0.45},
                {"label": "Boundary pts", "values": [0, 5, 10, 90, 100], "draw": "points", "color": "crimson", "marker": "diamond", "marker_edge_color": "white"}
            ]
        }"##;
        let spec = HistSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        assert!(svg.contains("Peak region"));
        assert!(svg.contains("Right-skewed") && svg.contains("Boundary pts"));
        // Verify auto-legend landed on the clean left side (x < 450) away from the tall right-side peak
        let tag_pos = svg.find("Right-skewed").unwrap();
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
    fn mixed_stacked_backgrounds_unstacked_signal_unc_band_and_points_data() {
        let json = r##"{
            "experiment": "cms",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "title": "Mixed Stack + Signal + Data",
            "edges": [0, 10, 20, 30, 40],
            "stacked": true,
            "histograms": [
                {"label": "DY + jets", "values": [20, 40, 30, 10], "color": "skyblue"},
                {"label": "t#bar{t}", "values": [10, 25, 15, 5], "color": "orange"},
                {"label": "Bkg unc.", "values": [30, 65, 45, 15], "errors": [5, 9, 7, 3], "draw": "none", "error_style": "hatch", "error_hatch": "x", "color": "#444444"},
                {"label": "Signal (m=300)", "values": [4, 18, 22, 9], "draw": "step", "stacked": false, "color": "crimson", "style": "dashed"},
                {"label": "Data", "values": [28, 70, 42, 16], "draw": "points", "error_mode": "garwood", "color": "black"}
            ]
        }"##;
        let spec = HistSpec::from_json(json).unwrap();
        assert!(spec.series[0].stacked && spec.series[1].stacked);
        assert!(
            !spec.series[2].stacked,
            "draw: none should not stack by default"
        );
        assert!(
            !spec.series[3].stacked,
            "explicit stacked: false must stay unstacked"
        );
        assert!(!spec.series[4].stacked, "draw: points must NEVER stack");
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        assert!(
            svg.contains("DY + jets")
                && svg.contains("Bkg unc.")
                && svg.contains("Signal (m=300)")
                && svg.contains("Data")
        );

        // Verify title is cleanly above the CMS/lumi header row (smaller y pixel)
        let y_of = |needle: &str| -> f64 {
            let pos = svg
                .find(needle)
                .unwrap_or_else(|| panic!("missing {needle}"));
            let snip = &svg[pos.saturating_sub(220)..pos];
            snip.rsplit(" y=\"")
                .next()
                .and_then(|s| s.split('"').next())
                .and_then(|s| s.parse().ok())
                .unwrap()
        };
        let title_y = y_of("Mixed Stack + Signal + Data");
        let cms_y = y_of(">CMS<");
        assert!(
            title_y < cms_y - 20.0,
            "title ({title_y}) must sit cleanly above CMS stamp ({cms_y})"
        );

        // Also test named `stack_group` with top-level stacked omitted
        let grouped = r##"{
            "edges": [0, 1, 2],
            "histograms": [
                {"label": "B1", "values": [5, 10], "stack_group": "bkg", "color": "C0"},
                {"label": "B2", "values": [5, 10], "stack_group": "bkg", "color": "C1"},
                {"label": "Sig", "values": [3, 6], "draw": "step", "color": "crimson"}
            ]
        }"##;
        let gspec = HistSpec::from_json(grouped).unwrap();
        assert!(gspec.series[0].stacked && gspec.series[1].stacked && !gspec.series[2].stacked);
        assert!(!draw(&gspec).unwrap().svg().contains("NaN"));
    }

    #[test]
    fn hatch_body_and_error_band_hatch_never_conflate_and_stepfilled_legend_has_no_strikethrough() {
        let json = r##"{
            "experiment": "none",
            "edges": [0, 1, 2],
            "y_range": [0.0, 100.0],
            "histograms": [
                {
                    "label": "Filled w/ hatched unc",
                    "values": [50, 70],
                    "errors": [10, 10],
                    "draw": "stepfilled",
                    "color": "#56b4e9",
                    "fill_alpha": 0.85,
                    "error_style": "hatch"
                }
            ]
        }"##;
        let spec = HistSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        // Default contrasting #333333 hatch colour used for error band on stepfilled bar
        assert!(
            svg.contains("stroke=\"#333333\""),
            "expected contrasting #333333 error hatch on stepfilled bar"
        );
        // No legend strike-through line in `#56b4e9` across the legend swatch
        let leg_pos = svg.find("Filled w/ hatched unc").unwrap();
        let before_leg = &svg[leg_pos.saturating_sub(350)..leg_pos];
        assert!(
            !before_leg.contains("<line "),
            "stepfilled legend swatch should not have a horizontal strike-through line: {before_leg}"
        );
    }

    #[test]
    fn garwood_poisson_and_zero_count_upward_error_bar_on_log_y() {
        let json = r##"{
            "experiment": "none",
            "edges": [0, 10, 20, 30],
            "log_y": true,
            "y_range": [0.1, 50.0],
            "histograms": [
                {"label": "Data", "values": [0, 1, 8], "draw": "points", "poisson": true, "color": "black"}
            ]
        }"##;
        let spec = HistSpec::from_json(json).unwrap();
        let elo = spec.series[0].err_lo.as_ref().unwrap();
        let ehi = spec.series[0].err_hi.as_ref().unwrap();
        assert_eq!(elo[0], 0.0);
        assert!(
            (ehi[0] - 1.8410216).abs() < 1e-4,
            "expected Garwood(0) upper error ~1.841, got {}",
            ehi[0]
        );
        assert!((elo[1] - 0.8272462).abs() < 1e-4 && (ehi[1] - 2.2995265).abs() < 1e-4);
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        // Bin 0 centre x: frame left = 0.14*900 = 126, right = 0.955*900 = 859.5 -> width = 733.5 -> bin 0 center ≈ 248.25
        // Verify a vertical black error bar line exists near x ≈ 248.25 starting at frame bottom (0.865*700 = 605.5)
        let has_zero_bar = svg.lines().any(|l| {
            l.starts_with("<line ")
                && l.contains("x1=\"248.25")
                && l.contains("x2=\"248.25")
                && l.contains("y1=\"605.5000\"")
        });
        assert!(
            has_zero_bar,
            "expected N=0 upward Garwood error bar on log_y in bin 0"
        );
    }
}
