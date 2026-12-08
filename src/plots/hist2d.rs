//! Generic continuous 2D histogram / density / Dalitz / mass-plane exclusion plot (`hep-fig hist2d`).
//!
//! Accepts either pre-binned 2D arrays (`x_edges`, `y_edges`, `values[iy][ix]`, with optional
//! auto-generated edges) or raw unbinned `(x, y)` scatter samples (+ optional `weights` and
//! `bins`/`x_bins`/`y_bins`), with linear or logarithmic scales on all three axes (`log_x`,
//! `log_y`, `log_z`), 19 built-in palettes (all reversible via `_r`) plus custom `palette` /
//! `palette_stops`, discrete `n_levels` / `z_levels` (`BoundaryNorm`) quantization, automatic
//! rasterized PNG heatmap embedding for dense grids (`rasterize: "auto"|true|false`), shaded
//! 2D bands / multi-ring polygons (`bands`), overlays with unclipped frame-border markers
//! (`clip_markers: false`), compound 3-line / band-line legend swatches, auto-corner legend
//! placement (`legend_pos: "auto"`), arbitrary rotated annotations (`annotations`, including
//! dynamic `angle_data` / `slope`), over-cell major/minor grid lines, marching-squares
//! iso-contours, and full cross-experiment styling (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).

use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;

use crate::render::axis::{self, format_g, pixel as pix};
use crate::render::pad::{Frame, PadRect};
use crate::render::zaxis::PaletteAxis;
use crate::render::{Canvas, Color, Latex, Stroke};

use super::cmap::{
    color_index_for, luminance, parse_custom_palette, quantize_colors, resolve_palette_colors,
    NamedPalette, RasterMode,
};
use super::{
    draw_annotations, draw_axes_with_grid, draw_grid_lines, draw_marker_with_edge,
    draw_meta_header, draw_ref_lines, json_f64_vec, json_opt_f64_vec,
    parse_explicit_legend_entries, parse_legend_band_lines, parse_marker, place_legend_with_scorer,
    redraw_frame_ticks, resolve_color, AnnotationCoords, Experiment, GridConfig, LabelLoc,
    LegendObstacles, LegendPos, LineStyle, Meta, RefLine, RichLegendItem, H, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig hist2d <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] --out <file>",
  "fields": {
    "x_edges": "number[] (optional) — strictly increasing x bin edges (nx + 1); auto-generated if omitted",
    "y_edges": "number[] (optional) — strictly increasing y bin edges (ny + 1); auto-generated if omitted",
    "values": "number[][] (optional; omit for contour-only/band-only/overlay-only 2D planes) — 2D bin contents values[iy][ix] ordered bottom-to-top",
    "x": "number[] (unbinned scatter mode, optional) — raw x samples binned automatically with `y`",
    "y": "number[] (unbinned scatter mode, optional) — raw y samples matching `x`",
    "weights": "number[] (optional) — per-point weights matching `x` and `y`",
    "bins": "integer (default: 20) or [nx, ny] — bin counts when binning raw `x`/`y` samples",
    "x_bins": "integer or number[] (optional)", "y_bins": "integer or number[] (optional)",
    "x_bin_scale": "auto | linear | log", "y_bin_scale": "auto | linear | log",
    "flow": "ignore (default) | clamp",
    "draw": "colz (default) | box",
    "box_color": "colour (optional; used when draw='box')",
    "palette": "viridis (default) | bird | plasma | inferno | magma | cividis | turbo | coolwarm | rdbu | ylgnbu | ylorrd | pubu | pubugn | bupu | spectral | blues | reds | greens | greys (append `_r` to reverse) OR string[] of hex/named colours",
    "palette_stops": "[[stop_0_to_1, colour], ...] (optional) — arbitrary custom colourmap stops",
    "n_levels": "integer (optional, e.g. 20) — quantize colour map and colour bar into N discrete levels",
    "z_levels": "number[] (optional) — explicit BoundaryNorm interval boundaries (strictly increasing)",
    "rasterize": "auto (default: rasterize when nx*ny > 2500) | true | false — embed dense heatmap layer as compressed PNG inside SVG/PDF while keeping axes/contours/text pure vector",
    "log_z": "bool (default: false; or z_scale: 'linear'|'log')",
    "z_range": "[min, max] (optional)", "z_title": "string (default: Events)",
    "show_colorbar": "bool (default: true for colz with values, false for box or band/overlay-only mode)",
    "mask_zeros": "bool (default: true) — render <= 0 bins white",
    "normalize": "false (default) | true / unit | density | row | col",
    "show_values": "bool (default: false) — print bin values inside cells with automatic contrast",
    "value_format": "g (default) | .0f | .1f | .2f | .2e",
    "contours": "integer N (auto levels) or number[] (explicit z-levels) — marching-squares iso-contours",
    "contour_color": "colour", "contour_style": "solid | dashed | dotted | dashdot", "contour_width": "number",
    "bands": [{
      "label": "string (optional) — legend label",
      "polygons": "[[[x, y], ...], ...] (multi-ring even-odd polygons, supports holes/annuli)",
      "polygon": "[[x, y], ...] (or x + y arrays for a single closed polygon)",
      "x_lo": "number[]", "y_lo": "number[]", "x_hi": "number[]", "y_hi": "number[] (paired ribbon band)",
      "color": "colour (fill colour)", "alpha": "number 0..1 (default: 0.25; 0 for lines-only)",
      "edge_color": "colour (optional)", "edge_style": "none (default) | solid | dashed | dotted | dashdot",
      "edge_width": "number (default: 1.5)",
      "center_x": "number[] (optional median curve)", "center_y": "number[]",
      "center_color": "colour (optional)", "center_style": "dashed (default) | solid | dotted | ...",
      "center_width": "number (default: 2.4)",
      "zorder": "below (default) | above"
    }],
    "overlays": [{
      "label": "string (optional)",
      "x": "number[]", "y": "number[]",
      "color": "#RRGGBB, named colour, or C0..C9",
      "style": "solid | dashed (default) | dotted | dashdot | longdash | none",
      "line_width": "number (default: 2.2)",
      "alpha": "number 0..1 (default: 1.0) — line/marker opacity (e.g. glow halos or subtle comparison contours)",
      "zorder": "integer (default: 0) — deterministic stacking order among overlays (lower draws first)",
      "marker": "circle (o) | square (s) | triangle (^) | diamond (d) | star (*) | ... | none",
      "marker_size": "number (default: 1.0)",
      "marker_edge_color": "colour (optional contrasting outline around filled markers)",
      "clip": "bool (default: true) — clip overlay curve to frame",
      "clip_markers": "bool (optional override of top-level clip_markers)",
      "legend_band_lines": "bool or {color, style, width} — add flanking top/bottom lines to this overlay's legend swatch (e.g. 3-line expected ±1σ)",
      "legend_fill": "{color, alpha} — add shaded band fill to this overlay's legend swatch"
    }],
    "clip_markers": "bool (default: true) — set false to keep frame-boundary markers unclipped (like clip_on=False)",
    "legend_pos": "top-right (default) | auto | top-left | bottom-right | bottom-left | none",
    "legend_frame": "bool (optional theme override; false for transparent frameless legend)",
    "legend_alpha": "number 0..1 (optional legend background opacity)",
    "legend_bg": "colour (optional legend background colour; default white)",
    "legend_size": "number (optional legend text size; default 0.031)",
    "legend_entries": "[{label, fill, fill_alpha, band_lines, line, style, line_width, marker, marker_size, marker_edge_color}] (optional explicit legend rows)",
    "annotations": [{
      "text": "string (ROOT TLatex markup)",
      "x": "number", "y": "number",
      "coords": "data (default) | axes (0..1 in frame) | ndc (0..1 on canvas)",
      "angle": "number (CCW degrees, optional)",
      "angle_data": "[dx, dy] (or slope: number) — compute exact visual screen angle along data slope",
      "color": "colour (default: black)", "size": "number (default: 0.032)",
      "align": "left | center (default) | right | top-left | bottom-right | 11..33",
      "clip": "bool (default: true for data, false for axes/ndc)",
      "bg_color": "colour (optional)", "bg_alpha": "number 0..1 (default: 0.82)"
    }],
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "grid": "bool (default: false)", "grid_x": "bool", "grid_y": "bool", "minor_grid": "bool",
    "grid_style": "dotted | dashed | solid | dashdot", "grid_color": "colour", "grid_width": "number", "grid_alpha": "number",
    "experiment": "cms | atlas | lhcb | alice | dune | none",
    "status": "string", "label_loc": "0..5 or above | top-left | top-right | atlas",
    "extra_lines": "string[]", "x_title": "string", "y_title": "string", "title": "string",
    "log_x": "bool (or x_scale)", "log_y": "bool (or y_scale)",
    "x_range": "[min, max]", "y_range": "[min, max]", "lumi_label": "string",
    "width": "number 400..2400", "height": "number 320..2000"
  }
}"##;

/// Alias for the shared 19-palette [`NamedPalette`] enum.
pub type Hist2dPalette = NamedPalette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hist2dDraw {
    Colz,
    Box,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Norm2d {
    None,
    Unit,
    Density,
    Row,
    Col,
}

impl Norm2d {
    fn parse(v: Option<&Value>) -> Self {
        let Some(v) = v else {
            return Self::None;
        };
        if let Some(b) = v.as_bool() {
            return if b { Self::Unit } else { Self::None };
        }
        match v.as_str().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("unit" | "sum" | "prob" | "true") => Self::Unit,
            Some("density" | "pdf") => Self::Density,
            Some("row" | "rows") => Self::Row,
            Some("col" | "cols" | "column" | "columns") => Self::Col,
            _ => Self::None,
        }
    }
}

/// A 2D shaded uncertainty band / multi-ring polygon (with optional outlines and median curve).
#[derive(Debug, Clone)]
pub struct Hist2dBand {
    pub label: String,
    /// One or more closed polygon rings (filled using even-odd rule so holes/annuli work cleanly).
    pub rings: Vec<Vec<(f64, f64)>>,
    /// Separate open boundary curves stroked when `edge_style != None` (for paired `x_lo`/`x_hi` ribbons).
    pub open_edges: Vec<Vec<(f64, f64)>>,
    pub color: Color,
    pub alpha: f64,
    pub edge_color: Color,
    pub edge_style: LineStyle,
    pub edge_width: f64,
    pub center: Option<Vec<(f64, f64)>>,
    pub center_color: Color,
    pub center_style: LineStyle,
    pub center_width: f64,
    pub above_overlays: bool,
}

#[derive(Debug, Clone)]
pub struct Hist2dOverlay {
    pub label: String,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub color: Color,
    pub style: LineStyle,
    pub line_width: f64,
    pub alpha: f64,
    pub zorder: i32,
    pub marker: Option<i32>,
    pub marker_size: f64,
    pub marker_edge_color: Option<Color>,
    pub clip: bool,
    pub clip_markers: Option<bool>,
    /// Optional flanking top/bottom lines in this overlay's legend swatch (e.g. 3-line expected ±1σ).
    pub legend_band_lines: Option<(Color, f64, LineStyle)>,
    /// Optional translucent band fill in this overlay's legend swatch.
    pub legend_fill: Option<(Color, f64)>,
}

#[derive(Debug, Clone)]
pub enum ContourSpec {
    None,
    Auto(usize),
    Levels(Vec<f64>),
}

#[derive(Debug, Clone)]
pub struct Hist2dSpec {
    pub meta: Meta,
    pub x_edges: Vec<f64>,
    pub y_edges: Vec<f64>,
    pub values: Vec<Vec<f64>>,
    pub draw: Hist2dDraw,
    pub box_color: Color,
    pub palette: Hist2dPalette,
    pub palette_reversed: bool,
    /// Optional custom colourmap stops `(t in 0..1, Color)`. Overrides built-in `palette` when non-empty.
    pub custom_palette: Vec<(f64, Color)>,
    /// Optional discrete level count (`BoundaryNorm` / ROOT `SetNumberContours`).
    pub n_levels: Option<usize>,
    /// Optional explicit strictly increasing `BoundaryNorm` z-level edges.
    pub z_levels: Option<Vec<f64>>,
    pub rasterize: RasterMode,
    pub log_z: bool,
    pub z_range: Option<(f64, f64)>,
    pub z_title: String,
    pub show_colorbar: bool,
    pub mask_zeros: bool,
    pub normalize: Norm2d,
    pub show_values: bool,
    pub value_format: String,
    pub contours: ContourSpec,
    pub contour_color: Option<Color>,
    pub contour_style: LineStyle,
    pub contour_width: f64,
    pub bands: Vec<Hist2dBand>,
    pub overlays: Vec<Hist2dOverlay>,
    pub clip_markers: bool,
    pub legend_pos: LegendPos,
    pub legend_size: f64,
    pub legend_entries: Option<Vec<RichLegendItem>>,
    pub vlines: Vec<RefLine>,
    pub hlines: Vec<RefLine>,
}

fn validate_edges(edges: &[f64], name: &str) -> Result<(), String> {
    if edges.len() < 2
        || edges.windows(2).any(|w| {
            !w[0].is_finite()
                || !w[1].is_finite()
                || w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater)
        })
    {
        return Err(format!(
            "\"{name}\" must be strictly increasing with >= 2 finite values"
        ));
    }
    Ok(())
}

fn make_edges(lo: f64, hi: f64, nbins: usize, log_bins: bool) -> Result<Vec<f64>, String> {
    let n = nbins.max(1);
    if !lo.is_finite() || !hi.is_finite() || hi <= lo {
        return Err(format!("invalid 2D binning range [{lo}, {hi}]"));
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

#[allow(clippy::too_many_arguments)]
fn resolve_axis_edges_for_scatter(
    v: &Value,
    edges_key: &str,
    bins_key: &str,
    scale_key: &str,
    fallback_bins: usize,
    samples: &[f64],
    log_axis: bool,
    range_opt: Option<(f64, f64)>,
) -> Result<Vec<f64>, String> {
    if let Some(e) = json_opt_f64_vec(v, edges_key)? {
        validate_edges(&e, edges_key)?;
        return Ok(e);
    }
    if let Some(bv) = v.get(bins_key) {
        if bv.is_array() {
            let e = json_f64_vec(v, bins_key)?;
            validate_edges(&e, bins_key)?;
            return Ok(e);
        }
    }
    let nbins = v
        .get(bins_key)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(fallback_bins)
        .clamp(1, 500);
    let (lo, hi) = if let Some(r) = range_opt {
        r
    } else {
        let mut mn = f64::INFINITY;
        let mut mx = f64::NEG_INFINITY;
        for &val in samples {
            if val.is_finite() && (!log_axis || val > 0.0) {
                mn = mn.min(val);
                mx = mx.max(val);
            }
        }
        if !mn.is_finite() || !mx.is_finite() {
            return Err(format!(
                "samples for {edges_key} contain no finite values in range"
            ));
        }
        if (mx - mn).abs() < 1e-12 {
            if log_axis && mn > 0.0 {
                (mn * 0.5, mn * 2.0)
            } else {
                (mn - 0.5, mx + 0.5)
            }
        } else {
            (mn, mx)
        }
    };
    let use_log = match v
        .get(scale_key)
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("log" | "logarithmic") => true,
        Some("linear" | "lin") => false,
        _ => log_axis && lo > 0.0,
    };
    make_edges(lo, hi, nbins, use_log)
}

fn find_bin(edges: &[f64], val: f64, clamp_flow: bool) -> Option<usize> {
    let n = edges.len() - 1;
    let lo = edges[0];
    let hi = edges[n];
    if val < lo {
        clamp_flow.then_some(0)
    } else if val > hi {
        clamp_flow.then_some(n - 1)
    } else if val == hi {
        Some(n - 1)
    } else {
        let pos = edges.partition_point(|&e| e <= val);
        Some(pos.saturating_sub(1).min(n - 1))
    }
}

fn parse_point_ring(val: &Value, label: &str) -> Result<Vec<(f64, f64)>, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("{label} must be an array of [x, y] pairs"))?;
    let mut pts = Vec::with_capacity(arr.len());
    for (k, pt) in arr.iter().enumerate() {
        let pair = pt
            .as_array()
            .ok_or_else(|| format!("{label}[{k}] must be [x, y]"))?;
        let x = pair
            .first()
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("{label}[{k}][0] is not a number"))?;
        let y = pair
            .get(1)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("{label}[{k}][1] is not a number"))?;
        if x.is_finite() && y.is_finite() {
            pts.push((x, y));
        }
    }
    Ok(pts)
}

impl Hist2dSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "x", "y", false);
        let theme = meta.theme;
        let clamp_flow = matches!(
            v.get("flow")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("clamp" | "fold" | "include")
        );

        let (x_edges, y_edges, mut values) =
            if let Some(rows_v) = v.get("values").and_then(Value::as_array) {
                if rows_v.is_empty() {
                    return Err("\"values\" cannot be empty".into());
                }
                let ny = rows_v.len();
                let nx = rows_v[0]
                    .as_array()
                    .ok_or("values[0] is not an array")?
                    .len();
                if nx == 0 {
                    return Err("values[0] cannot be empty".into());
                }
                let x_edges = match json_opt_f64_vec(&v, "x_edges")? {
                    Some(e) => {
                        validate_edges(&e, "x_edges")?;
                        e
                    }
                    None => {
                        let (lo, hi) = meta.x_range.unwrap_or((0.0, nx as f64));
                        let log_b = matches!(
                            v.get("x_bin_scale")
                                .and_then(Value::as_str)
                                .map(str::to_ascii_lowercase)
                                .as_deref(),
                            Some("log" | "logarithmic")
                        );
                        make_edges(lo, hi, nx, log_b)?
                    }
                };
                let y_edges = match json_opt_f64_vec(&v, "y_edges")? {
                    Some(e) => {
                        validate_edges(&e, "y_edges")?;
                        e
                    }
                    None => {
                        let (lo, hi) = meta.y_range.unwrap_or((0.0, ny as f64));
                        let log_b = matches!(
                            v.get("y_bin_scale")
                                .and_then(Value::as_str)
                                .map(str::to_ascii_lowercase)
                                .as_deref(),
                            Some("log" | "logarithmic")
                        );
                        make_edges(lo, hi, ny, log_b)?
                    }
                };
                if x_edges.len() - 1 != nx {
                    return Err(format!(
                        "values columns ({nx}) do not match x_edges ({} bins)",
                        x_edges.len() - 1
                    ));
                }
                if y_edges.len() - 1 != ny {
                    return Err(format!(
                        "values rows ({ny}) do not match y_edges ({} bins)",
                        y_edges.len() - 1
                    ));
                }
                let mut vals = Vec::with_capacity(ny);
                for (iy, row) in rows_v.iter().enumerate() {
                    let arr = row
                        .as_array()
                        .ok_or_else(|| format!("values[{iy}] is not an array"))?;
                    if arr.len() != nx {
                        return Err(format!(
                            "values[{iy}] has {} columns, expected {nx} to match x_edges",
                            arr.len()
                        ));
                    }
                    let nums: Result<Vec<f64>, String> = arr
                        .iter()
                        .enumerate()
                        .map(|(ix, x)| {
                            x.as_f64()
                                .ok_or_else(|| format!("values[{iy}][{ix}] is not a number"))
                        })
                        .collect();
                    vals.push(nums?);
                }
                (x_edges, y_edges, vals)
            } else if let (Some(xs), Some(ys)) =
                (json_opt_f64_vec(&v, "x")?, json_opt_f64_vec(&v, "y")?)
            {
                if xs.is_empty() || xs.len() != ys.len() {
                    return Err("\"x\" and \"y\" must be non-empty arrays of equal length".into());
                }
                let weights = json_opt_f64_vec(&v, "weights")?;
                if let Some(ref ws) = weights {
                    if ws.len() != xs.len() {
                        return Err(format!(
                            "\"weights\" length ({}) != \"x\" length ({})",
                            ws.len(),
                            xs.len()
                        ));
                    }
                }
                let (def_nx, def_ny) = match v.get("bins") {
                    Some(Value::Number(n)) => {
                        let k = n.as_u64().unwrap_or(20) as usize;
                        (k, k)
                    }
                    Some(Value::Array(a)) if a.len() >= 2 => (
                        a[0].as_u64().unwrap_or(20) as usize,
                        a[1].as_u64().unwrap_or(20) as usize,
                    ),
                    _ => (20, 20),
                };
                let x_edges = resolve_axis_edges_for_scatter(
                    &v,
                    "x_edges",
                    "x_bins",
                    "x_bin_scale",
                    def_nx,
                    &xs,
                    meta.log_x,
                    meta.x_range,
                )?;
                let y_edges = resolve_axis_edges_for_scatter(
                    &v,
                    "y_edges",
                    "y_bins",
                    "y_bin_scale",
                    def_ny,
                    &ys,
                    meta.log_y,
                    meta.y_range,
                )?;
                let (nx, ny) = (x_edges.len() - 1, y_edges.len() - 1);
                let mut vals = vec![vec![0.0; nx]; ny];
                for i in 0..xs.len() {
                    let (xv, yv) = (xs[i], ys[i]);
                    let w = weights.as_ref().map(|ws| ws[i]).unwrap_or(1.0);
                    if !xv.is_finite() || !yv.is_finite() || !w.is_finite() {
                        continue;
                    }
                    if let (Some(ix), Some(iy)) = (
                        find_bin(&x_edges, xv, clamp_flow),
                        find_bin(&y_edges, yv, clamp_flow),
                    ) {
                        vals[iy][ix] += w;
                    }
                }
                (x_edges, y_edges, vals)
            } else {
                // Contour-only / band-only / overlay-only 2D plane without a heatmap grid
                let x_edges = match json_opt_f64_vec(&v, "x_edges")? {
                    Some(e) => {
                        validate_edges(&e, "x_edges")?;
                        e
                    }
                    None => Vec::new(),
                };
                let y_edges = match json_opt_f64_vec(&v, "y_edges")? {
                    Some(e) => {
                        validate_edges(&e, "y_edges")?;
                        e
                    }
                    None => Vec::new(),
                };
                (x_edges, y_edges, Vec::new())
            };

        let has_grid = !values.is_empty();
        let normalize = Norm2d::parse(v.get("normalize"));
        if has_grid {
            match normalize {
                Norm2d::None => {}
                Norm2d::Unit => {
                    let total: f64 = values
                        .iter()
                        .flatten()
                        .copied()
                        .filter(|x| x.is_finite())
                        .sum();
                    if total > 0.0 {
                        for row in &mut values {
                            row.iter_mut().for_each(|z| *z /= total);
                        }
                    }
                }
                Norm2d::Density => {
                    let total: f64 = values
                        .iter()
                        .flatten()
                        .copied()
                        .filter(|x| x.is_finite())
                        .sum();
                    if total > 0.0 {
                        for (iy, row) in values.iter_mut().enumerate() {
                            let dy = (y_edges[iy + 1] - y_edges[iy]).max(1e-300);
                            for (ix, z) in row.iter_mut().enumerate() {
                                let dx = (x_edges[ix + 1] - x_edges[ix]).max(1e-300);
                                *z /= total * dx * dy;
                            }
                        }
                    }
                }
                Norm2d::Row => {
                    for row in &mut values {
                        let s: f64 = row.iter().copied().filter(|x| x.is_finite()).sum();
                        if s > 0.0 {
                            row.iter_mut().for_each(|z| *z /= s);
                        }
                    }
                }
                Norm2d::Col => {
                    let nx = x_edges.len() - 1;
                    for ix in 0..nx {
                        let s: f64 = values.iter().map(|r| r[ix]).filter(|x| x.is_finite()).sum();
                        if s > 0.0 {
                            for row in &mut values {
                                row[ix] /= s;
                            }
                        }
                    }
                }
            }
        }

        let draw = match v
            .get("draw")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("box" | "boxes") => Hist2dDraw::Box,
            _ => Hist2dDraw::Colz,
        };
        let box_color = v
            .get("box_color")
            .or_else(|| v.get("color"))
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .unwrap_or_else(|| theme.color(0));
        let custom_palette = parse_custom_palette(&v, theme)?;
        let (pal, palette_reversed) = NamedPalette::parse(
            v.get("palette").and_then(Value::as_str),
            NamedPalette::Viridis,
        );
        let n_levels = v
            .get("n_levels")
            .and_then(Value::as_u64)
            .map(|n| (n as usize).clamp(2, 255));
        let z_levels = match json_opt_f64_vec(&v, "z_levels")? {
            Some(lv) => {
                validate_edges(&lv, "z_levels")?;
                Some(lv)
            }
            None => None,
        };
        let rasterize = RasterMode::from_json(v.get("rasterize"));

        let z_scale_log = v.get("z_scale").and_then(Value::as_str).and_then(|s| {
            match s.trim().to_ascii_lowercase().as_str() {
                "log" | "log10" | "logarithmic" => Some(true),
                "lin" | "linear" => Some(false),
                _ => None,
            }
        });
        let log_z = v
            .get("log_z")
            .and_then(Value::as_bool)
            .or(z_scale_log)
            .unwrap_or(false);
        let z_range = v.get("z_range").and_then(Value::as_array).and_then(|a| {
            let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
            (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
        });
        let z_title = v
            .get("z_title")
            .and_then(Value::as_str)
            .unwrap_or("Events")
            .to_string();
        let show_colorbar = v
            .get("show_colorbar")
            .and_then(Value::as_bool)
            .unwrap_or(has_grid && draw == Hist2dDraw::Colz);
        let mask_zeros = v.get("mask_zeros").and_then(Value::as_bool).unwrap_or(true);
        let show_values = v
            .get("show_values")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let value_format = v
            .get("value_format")
            .and_then(Value::as_str)
            .unwrap_or("g")
            .to_string();

        let contours = match v.get("contours") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => ContourSpec::None,
            Some(Value::Bool(true)) => ContourSpec::Auto(5),
            Some(Value::Number(n)) => {
                ContourSpec::Auto(n.as_u64().unwrap_or(5).clamp(1, 30) as usize)
            }
            Some(Value::Array(_)) => ContourSpec::Levels(json_f64_vec(&v, "contours")?),
            _ => ContourSpec::None,
        };
        let contour_color = v
            .get("contour_color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)));
        let contour_style = LineStyle::parse(
            v.get("contour_style").and_then(Value::as_str),
            LineStyle::Solid,
        );
        let contour_width = v
            .get("contour_width")
            .and_then(Value::as_f64)
            .unwrap_or(1.8)
            .clamp(0.4, 8.0);

        // Parse 2D shaded uncertainty bands / polygons
        let mut bands = Vec::new();
        if let Some(arr) = v.get("bands").and_then(Value::as_array) {
            for (i, item) in arr.iter().enumerate() {
                let label = item
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let mut rings = Vec::new();
                let mut open_edges = Vec::new();
                if let Some(polys) = item.get("polygons").and_then(Value::as_array) {
                    for (p, rval) in polys.iter().enumerate() {
                        let ring = parse_point_ring(rval, &format!("bands[{i}].polygons[{p}]"))?;
                        if ring.len() >= 3 {
                            rings.push(ring);
                        }
                    }
                } else if let Some(pval) = item.get("polygon") {
                    let ring = parse_point_ring(pval, &format!("bands[{i}].polygon"))?;
                    if ring.len() >= 3 {
                        rings.push(ring);
                    }
                } else if let (Some(xlo), Some(ylo), Some(xhi), Some(yhi)) = (
                    json_opt_f64_vec(item, "x_lo")?,
                    json_opt_f64_vec(item, "y_lo")?,
                    json_opt_f64_vec(item, "x_hi")?,
                    json_opt_f64_vec(item, "y_hi")?,
                ) {
                    if xlo.len() < 2
                        || xlo.len() != ylo.len()
                        || xhi.len() < 2
                        || xhi.len() != yhi.len()
                    {
                        return Err(format!("bands[{i}] x_lo/y_lo/x_hi/y_hi length mismatch"));
                    }
                    let lo_pts: Vec<(f64, f64)> = xlo.into_iter().zip(ylo).collect();
                    let hi_pts: Vec<(f64, f64)> = xhi.into_iter().zip(yhi).collect();
                    let mut poly = lo_pts.clone();
                    poly.extend(hi_pts.iter().rev().copied());
                    rings.push(poly);
                    open_edges.push(lo_pts);
                    open_edges.push(hi_pts);
                } else if let (Some(xs), Some(ys)) =
                    (json_opt_f64_vec(item, "x")?, json_opt_f64_vec(item, "y")?)
                {
                    if xs.len() < 3 || xs.len() != ys.len() {
                        return Err(format!("bands[{i}] x/y polygon needs >= 3 matching points"));
                    }
                    rings.push(xs.into_iter().zip(ys).collect());
                } else {
                    return Err(format!(
                        "bands[{i}] needs polygon/polygons, x+y, or x_lo/y_lo/x_hi/y_hi"
                    ));
                }
                let color = item
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(|s| resolve_color(s, Some(theme)))
                    .unwrap_or_else(|| theme.color(i));
                let alpha = item
                    .get("alpha")
                    .or_else(|| item.get("fill_alpha"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.25)
                    .clamp(0.0, 1.0);
                let edge_color = item
                    .get("edge_color")
                    .and_then(Value::as_str)
                    .and_then(|s| resolve_color(s, Some(theme)))
                    .unwrap_or(color);
                let edge_style = LineStyle::parse(
                    item.get("edge_style").and_then(Value::as_str),
                    LineStyle::None,
                );
                let edge_width = item
                    .get("edge_width")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.5)
                    .clamp(0.4, 8.0);
                let center = match (
                    json_opt_f64_vec(item, "center_x")?,
                    json_opt_f64_vec(item, "center_y")?,
                ) {
                    (Some(cx), Some(cy)) if cx.len() >= 2 && cx.len() == cy.len() => {
                        Some(cx.into_iter().zip(cy).collect())
                    }
                    _ => None,
                };
                let center_color = item
                    .get("center_color")
                    .and_then(Value::as_str)
                    .and_then(|s| resolve_color(s, Some(theme)))
                    .unwrap_or(edge_color);
                let center_style = LineStyle::parse(
                    item.get("center_style").and_then(Value::as_str),
                    LineStyle::Dashed,
                );
                let center_width = item
                    .get("center_width")
                    .and_then(Value::as_f64)
                    .unwrap_or(2.4)
                    .clamp(0.4, 10.0);
                let above_overlays = matches!(
                    item.get("zorder")
                        .and_then(Value::as_str)
                        .map(str::to_ascii_lowercase)
                        .as_deref(),
                    Some("above" | "top")
                );
                bands.push(Hist2dBand {
                    label,
                    rings,
                    open_edges,
                    color,
                    alpha,
                    edge_color,
                    edge_style,
                    edge_width,
                    center,
                    center_color,
                    center_style,
                    center_width,
                    above_overlays,
                });
            }
        }

        let clip_markers = v
            .get("clip_markers")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut overlays = Vec::new();
        if let Some(arr) = v.get("overlays").and_then(Value::as_array) {
            for (i, item) in arr.iter().enumerate() {
                let x = json_f64_vec(item, "x")?;
                let y = json_f64_vec(item, "y")?;
                if x.is_empty() || x.len() != y.len() {
                    return Err(format!("overlays[{i}] x/y length mismatch"));
                }
                let label = item
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let color = item
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(|s| resolve_color(s, Some(theme)))
                    .unwrap_or(Color::BLACK);
                let style = LineStyle::parse(
                    item.get("style")
                        .or_else(|| item.get("line_style"))
                        .and_then(Value::as_str),
                    LineStyle::Dashed,
                );
                let line_width = item
                    .get("line_width")
                    .and_then(Value::as_f64)
                    .unwrap_or(2.2)
                    .clamp(0.4, 10.0);
                let alpha = item
                    .get("alpha")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0);
                let zorder = item
                    .get("zorder")
                    .and_then(|z| z.as_i64().or_else(|| z.as_f64().map(|f| f.round() as i64)))
                    .unwrap_or(0)
                    .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                let marker = parse_marker(item.get("marker"), None);
                let marker_size = item
                    .get("marker_size")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0)
                    .clamp(0.2, 4.0);
                let marker_edge_color = item
                    .get("marker_edge_color")
                    .and_then(Value::as_str)
                    .and_then(|s| resolve_color(s, Some(theme)));
                let clip = item.get("clip").and_then(Value::as_bool).unwrap_or(true);
                let ov_clip_markers = item.get("clip_markers").and_then(Value::as_bool);
                let legend_band_lines =
                    parse_legend_band_lines(item.get("legend_band_lines"), color, theme);
                let legend_fill = item
                    .get("legend_fill")
                    .and_then(Value::as_object)
                    .map(|obj| {
                        let fc = obj
                            .get("color")
                            .and_then(Value::as_str)
                            .and_then(|s| resolve_color(s, Some(theme)))
                            .unwrap_or(color);
                        let fa = obj
                            .get("alpha")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.25)
                            .clamp(0.0, 1.0);
                        (fc, fa)
                    });
                overlays.push(Hist2dOverlay {
                    label,
                    x,
                    y,
                    color,
                    style,
                    line_width,
                    alpha,
                    zorder,
                    marker,
                    marker_size,
                    marker_edge_color,
                    clip,
                    clip_markers: ov_clip_markers,
                    legend_band_lines,
                    legend_fill,
                });
            }
        }

        let legend_pos = LegendPos::parse(
            v.get("legend_pos").and_then(Value::as_str),
            LegendPos::TopRight,
        );
        let legend_size = v
            .get("legend_size")
            .and_then(Value::as_f64)
            .unwrap_or(0.031)
            .clamp(0.014, 0.07);
        let legend_entries = parse_explicit_legend_entries(&v, theme);
        let vlines = RefLine::parse_list(&v, "vlines", "x", theme)?;
        let hlines = RefLine::parse_list(&v, "hlines", "y", theme)?;

        if !has_grid
            && bands.is_empty()
            && overlays.is_empty()
            && vlines.is_empty()
            && hlines.is_empty()
            && (meta.x_range.is_none() || meta.y_range.is_none())
            && (x_edges.is_empty() || y_edges.is_empty())
        {
            return Err(
                "missing 2D array \"values\", unbinned \"x\"/\"y\", or bands/overlays with x_range/y_range".into()
            );
        }

        Ok(Hist2dSpec {
            meta,
            x_edges,
            y_edges,
            values,
            draw,
            box_color,
            palette: pal,
            palette_reversed,
            custom_palette,
            n_levels,
            z_levels,
            rasterize,
            log_z,
            z_range,
            z_title,
            show_colorbar,
            mask_zeros,
            normalize,
            show_values,
            value_format,
            contours,
            contour_color,
            contour_style,
            contour_width,
            bands,
            overlays,
            clip_markers,
            legend_pos,
            legend_size,
            legend_entries,
            vlines,
            hlines,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn format_cell_value(v: f64, fmt: &str) -> String {
    match fmt.trim() {
        ".0f" => format!("{v:.0}"),
        ".1f" => format!("{v:.1}"),
        ".2f" => format!("{v:.2}"),
        ".3f" => format!("{v:.3}"),
        ".1e" => format!("{v:.1e}"),
        ".2e" => format!("{v:.2e}"),
        _ => format_g(v, 3),
    }
}

/// Draw shaded 2D bands / multi-ring polygons matching `above_overlays`.
fn draw_bands(c: &mut Canvas, f: &Frame, bands: &[Hist2dBand], above_overlays: bool) {
    let map_pt = |x: f64, y: f64| -> Option<(f64, f64)> {
        if (f.logx && x <= 0.0) || (f.logy && y <= 0.0) {
            return None;
        }
        Some((f.px(f.ux(x)), f.py(f.uy(y))))
    };
    for band in bands {
        if band.above_overlays != above_overlays {
            continue;
        }
        // Build a single multi-ring SVG path so even-odd fill cuts out holes/annuli cleanly
        if band.alpha > 0.0 && !band.rings.is_empty() {
            let mut d = String::new();
            for ring in &band.rings {
                let pts: Vec<(f64, f64)> = ring.iter().filter_map(|&(x, y)| map_pt(x, y)).collect();
                if pts.len() >= 3 {
                    let _ = write!(d, "M{:.3} {:.3}", pts[0].0, pts[0].1);
                    for &(px, py) in &pts[1..] {
                        let _ = write!(d, " L{:.3} {:.3}", px, py);
                    }
                    d.push_str(" Z ");
                }
            }
            if !d.is_empty() {
                c.path_alpha(&d, Some((band.color, band.alpha)), None, true);
            }
        }
        // Optional boundary edges
        if !band.edge_style.is_none() {
            let pen = band.edge_style.stroke(c, band.edge_color, band.edge_width);
            if !band.open_edges.is_empty() {
                for edge in &band.open_edges {
                    let pts: Vec<(f64, f64)> =
                        edge.iter().filter_map(|&(x, y)| map_pt(x, y)).collect();
                    if pts.len() >= 2 {
                        c.polyline(&pts, &pen);
                    }
                }
            } else {
                for ring in &band.rings {
                    let pts: Vec<(f64, f64)> =
                        ring.iter().filter_map(|&(x, y)| map_pt(x, y)).collect();
                    if pts.len() >= 2 {
                        c.polygon(&pts, &pen);
                    }
                }
            }
        }
        // Optional center curve (e.g. median expected line)
        if let Some(ref ctr) = band.center {
            if !band.center_style.is_none() {
                let pts: Vec<(f64, f64)> = ctr.iter().filter_map(|&(x, y)| map_pt(x, y)).collect();
                if pts.len() >= 2 {
                    let pen = band
                        .center_style
                        .stroke(c, band.center_color, band.center_width);
                    c.polyline(&pts, &pen);
                }
            }
        }
    }
}

/// Check if a 1D edge sequence is uniform in pad coordinates (within 1e-3 relative tolerance).
fn edges_uniform_in_pad(edges: &[f64], is_log: bool) -> bool {
    if edges.len() < 3 {
        return true;
    }
    let map = |v: f64| if is_log { v.log10() } else { v };
    if is_log && edges[0] <= 0.0 {
        return false;
    }
    let u0 = map(edges[0]);
    let u_last = map(*edges.last().unwrap());
    let step = (u_last - u0) / (edges.len() - 1) as f64;
    if step <= 0.0 {
        return false;
    }
    edges
        .windows(2)
        .all(|w| ((map(w[1]) - map(w[0])) - step).abs() <= 1e-3 * step)
}

/// Render the `Colz` heatmap cell layer as a single lossless zlib-compressed PNG `<image>`.
#[allow(clippy::too_many_arguments)]
fn draw_colz_rasterized(
    c: &mut Canvas,
    f: &Frame,
    spec: &Hist2dSpec,
    colors: &[Color],
    zmin: f64,
    zmax: f64,
    log_lo: f64,
    log_hi: f64,
) -> Result<(), String> {
    let (nx, ny) = (spec.x_edges.len() - 1, spec.y_edges.len() - 1);
    let to_rgb = |col: Color| -> [u8; 4] {
        [
            (col.0.clamp(0.0, 1.0) * 255.0).round() as u8,
            (col.1.clamp(0.0, 1.0) * 255.0).round() as u8,
            (col.2.clamp(0.0, 1.0) * 255.0).round() as u8,
            255,
        ]
    };

    let exact_bounds = (spec.x_edges[0] - f.xmin).abs() <= 1e-9 * (1.0 + f.xmin.abs())
        && (spec.x_edges[nx] - f.xmax).abs() <= 1e-9 * (1.0 + f.xmax.abs())
        && (spec.y_edges[0] - f.ymin).abs() <= 1e-9 * (1.0 + f.ymin.abs())
        && (spec.y_edges[ny] - f.ymax).abs() <= 1e-9 * (1.0 + f.ymax.abs());

    // Fast 1:1 exact grid path when bin edges are uniform in pad space and match the frame exactly
    if exact_bounds
        && edges_uniform_in_pad(&spec.x_edges, f.logx)
        && edges_uniform_in_pad(&spec.y_edges, f.logy)
    {
        let (pw, ph) = (nx as u32, ny as u32);
        let mut rgba = vec![0u8; nx * ny * 4];
        for (iy, row) in spec.values.iter().enumerate() {
            // PNG row 0 is the TOP of the frame (`iy = ny - 1`)
            let py = ny - 1 - iy;
            for (ix, &z) in row.iter().enumerate() {
                if !z.is_finite() || (spec.mask_zeros && z <= 0.0) || (spec.log_z && z <= 0.0) {
                    continue;
                }
                let idx = color_index_for(
                    z,
                    zmin,
                    zmax,
                    spec.log_z,
                    log_lo,
                    log_hi,
                    spec.z_levels.as_deref(),
                    colors.len(),
                );
                let off = (py * nx + ix) * 4;
                rgba[off..off + 4].copy_from_slice(&to_rgb(colors[idx]));
            }
        }
        return c.raster_rgba(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, pw, ph, &rgba);
    }

    // General high-resolution path for zoomed ranges, variable bin widths, or linear edges on log axes
    let fw = (f.x1 - f.x0).max(1.0);
    let fh = (f.bottom - f.top).max(1.0);
    let pw = ((fw * 1.5).round() as usize).clamp(nx.min(1200), 1200);
    let ph = ((fh * 1.5).round() as usize).clamp(ny.min(1000), 1000);
    let mut rgba = vec![0u8; pw * ph * 4];
    let clamp_x_lo = if f.logx { f.xmin * 0.5 } else { f.xmin };
    let clamp_y_lo = if f.logy { f.ymin * 0.5 } else { f.ymin };

    for (iy, row) in spec.values.iter().enumerate() {
        if f.logy && spec.y_edges[iy + 1] <= 0.0 {
            continue;
        }
        let y_bot = f.py(f.uy(if f.logy {
            spec.y_edges[iy].max(clamp_y_lo)
        } else {
            spec.y_edges[iy]
        }));
        let y_top = f.py(f.uy(spec.y_edges[iy + 1]));
        let r0 = (((y_top - f.top) / fh) * ph as f64)
            .floor()
            .clamp(0.0, ph as f64) as usize;
        let r1 = (((y_bot - f.top) / fh) * ph as f64)
            .ceil()
            .clamp(0.0, ph as f64) as usize;
        if r0 >= r1 {
            continue;
        }
        for (ix, &z) in row.iter().enumerate() {
            if f.logx && spec.x_edges[ix + 1] <= 0.0 {
                continue;
            }
            if !z.is_finite() || (spec.mask_zeros && z <= 0.0) || (spec.log_z && z <= 0.0) {
                continue;
            }
            let x_l = f.px(f.ux(if f.logx {
                spec.x_edges[ix].max(clamp_x_lo)
            } else {
                spec.x_edges[ix]
            }));
            let x_r = f.px(f.ux(spec.x_edges[ix + 1]));
            let c0 = (((x_l - f.x0) / fw) * pw as f64)
                .floor()
                .clamp(0.0, pw as f64) as usize;
            let c1 = (((x_r - f.x0) / fw) * pw as f64)
                .ceil()
                .clamp(0.0, pw as f64) as usize;
            if c0 >= c1 {
                continue;
            }
            let idx = color_index_for(
                z,
                zmin,
                zmax,
                spec.log_z,
                log_lo,
                log_hi,
                spec.z_levels.as_deref(),
                colors.len(),
            );
            let px = to_rgb(colors[idx]);
            for r in r0..r1 {
                let row_off = r * pw * 4;
                for col_i in c0..c1 {
                    let off = row_off + col_i * 4;
                    rgba[off..off + 4].copy_from_slice(&px);
                }
            }
        }
    }
    c.raster_rgba(f.x0, f.top, fw, fh, pw as u32, ph as u32, &rgba)
}

/// Marching-squares iso-contour segments for a 2D grid at scalar level `level` (in pixel coordinates).
fn draw_contour_level(
    c: &mut Canvas,
    f: &Frame,
    x_edges: &[f64],
    y_edges: &[f64],
    values: &[Vec<f64>],
    level: f64,
    pen: &Stroke,
) {
    let ny = values.len();
    let nx = values[0].len();
    if nx < 2 || ny < 2 {
        return;
    }
    let xc: Vec<f64> = (0..nx)
        .map(|i| {
            if f.logx && x_edges[i] > 0.0 && x_edges[i + 1] > 0.0 {
                (x_edges[i] * x_edges[i + 1]).sqrt()
            } else {
                0.5 * (x_edges[i] + x_edges[i + 1])
            }
        })
        .collect();
    let yc: Vec<f64> = (0..ny)
        .map(|j| {
            if f.logy && y_edges[j] > 0.0 && y_edges[j + 1] > 0.0 {
                (y_edges[j] * y_edges[j + 1]).sqrt()
            } else {
                0.5 * (y_edges[j] + y_edges[j + 1])
            }
        })
        .collect();

    let px_of = |x: f64| f.px(f.ux(x));
    let py_of = |y: f64| f.py(f.uy(y));

    for j in 0..ny - 1 {
        if f.logy && (yc[j] <= 0.0 || yc[j + 1] <= 0.0) {
            continue;
        }
        let (py0, py1) = (py_of(yc[j]), py_of(yc[j + 1]));
        for i in 0..nx - 1 {
            if f.logx && (xc[i] <= 0.0 || xc[i + 1] <= 0.0) {
                continue;
            }
            let (px0, px1) = (px_of(xc[i]), px_of(xc[i + 1]));
            let (v0, v1, v2, v3) = (
                values[j][i],
                values[j][i + 1],
                values[j + 1][i + 1],
                values[j + 1][i],
            );
            if !(v0.is_finite() && v1.is_finite() && v2.is_finite() && v3.is_finite()) {
                continue;
            }
            let interp = |a: (f64, f64), b: (f64, f64), va: f64, vb: f64| -> (f64, f64) {
                let d = vb - va;
                let t = if d.abs() > 1e-18 {
                    ((level - va) / d).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
            };
            let p0 = (px0, py0);
            let p1 = (px1, py0);
            let p2 = (px1, py1);
            let p3 = (px0, py1);
            let mut pts = Vec::with_capacity(4);
            if (v0 >= level) != (v1 >= level) {
                pts.push(interp(p0, p1, v0, v1));
            }
            if (v1 >= level) != (v2 >= level) {
                pts.push(interp(p1, p2, v1, v2));
            }
            if (v2 >= level) != (v3 >= level) {
                pts.push(interp(p2, p3, v2, v3));
            }
            if (v3 >= level) != (v0 >= level) {
                pts.push(interp(p3, p0, v3, v0));
            }
            if pts.len() == 2 {
                c.line(pts[0].0, pts[0].1, pts[1].0, pts[1].1, pen);
            } else if pts.len() == 4 {
                c.line(pts[0].0, pts[0].1, pts[1].0, pts[1].1, pen);
                c.line(pts[2].0, pts[2].1, pts[3].0, pts[3].1, pen);
            }
        }
    }
}

/// Score occupied heatmap cells under a candidate legend rectangle `(bx0, by0, bx1, by1)`
/// so auto-corner legend placement prefers white/masked corners when curves and annotations tie.
fn score_occupied_cells(bx: (f64, f64, f64, f64), f: &Frame, spec: &Hist2dSpec) -> f64 {
    if spec.values.is_empty() || spec.x_edges.len() < 2 || spec.y_edges.len() < 2 {
        return 0.0;
    }
    let (nx, ny) = (spec.x_edges.len() - 1, spec.y_edges.len() - 1);
    let step_x = (nx / 40).max(1);
    let step_y = (ny / 40).max(1);
    let mut tested = 0usize;
    let mut occupied = 0usize;
    for iy in (0..ny).step_by(step_y) {
        if f.logy && spec.y_edges[iy + 1] <= 0.0 {
            continue;
        }
        let yc = 0.5
            * (spec.y_edges[iy].max(if f.logy { f.ymin * 0.5 } else { f.ymin })
                + spec.y_edges[iy + 1]);
        let py = f.py(f.uy(yc));
        if py < bx.1 || py > bx.3 {
            continue;
        }
        for ix in (0..nx).step_by(step_x) {
            if f.logx && spec.x_edges[ix + 1] <= 0.0 {
                continue;
            }
            let xc = 0.5
                * (spec.x_edges[ix].max(if f.logx { f.xmin * 0.5 } else { f.xmin })
                    + spec.x_edges[ix + 1]);
            let px = f.px(f.ux(xc));
            if px < bx.0 || px > bx.2 {
                continue;
            }
            tested += 1;
            let z = spec.values[iy][ix];
            if z.is_finite() && (!spec.mask_zeros || z > 0.0) && (!spec.log_z || z > 0.0) {
                occupied += 1;
            }
        }
    }
    if tested > 0 {
        18.0 * (occupied as f64 / tested as f64)
    } else {
        0.0
    }
}

/// Derive an axis range from bands, overlays, reference lines, and data-coordinate annotations
/// when neither `values`/`x_edges` nor an explicit range was given.
fn derive_plane_axis_range(
    spec: &Hist2dSpec,
    is_y: bool,
    is_log: bool,
) -> Result<(f64, f64), String> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut consider = |v: f64| {
        if v.is_finite() && (!is_log || v > 0.0) {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    };
    for band in &spec.bands {
        for ring in &band.rings {
            for &(x, y) in ring {
                consider(if is_y { y } else { x });
            }
        }
        for edge in &band.open_edges {
            for &(x, y) in edge {
                consider(if is_y { y } else { x });
            }
        }
        if let Some(ref ctr) = band.center {
            for &(x, y) in ctr {
                consider(if is_y { y } else { x });
            }
        }
    }
    for ov in &spec.overlays {
        let arr = if is_y { &ov.y } else { &ov.x };
        for &v in arr {
            consider(v);
        }
    }
    for rl in if is_y { &spec.hlines } else { &spec.vlines } {
        consider(rl.pos);
    }
    for ann in &spec.meta.annotations {
        if ann.coords == AnnotationCoords::Data {
            consider(if is_y { ann.y } else { ann.x });
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        let axis_name = if is_y { "y" } else { "x" };
        return Err(format!("cannot determine {axis_name} range: provide values, {axis_name}_range, or bands/overlays"));
    }
    if (hi - lo).abs() < 1e-12 {
        return Ok(if is_log {
            (lo * 0.5, lo * 2.0)
        } else {
            (lo - 1.0, hi + 1.0)
        });
    }
    if is_log {
        let span = (hi.log10() - lo.log10()).abs();
        let pad = 10f64.powf(0.03 * span);
        Ok((lo / pad, hi * pad))
    } else {
        let pad = 0.03 * (hi - lo);
        Ok((lo - pad, hi + pad))
    }
}

/// Draw an overlay polyline honoring `alpha` (using true SVG `stroke-opacity` when `alpha < 1.0`).
fn draw_overlay_polyline(c: &mut Canvas, pts: &[(f64, f64)], pen: &Stroke, alpha: f64) {
    if pts.len() < 2 || alpha <= 0.0 {
        return;
    }
    if alpha >= 1.0 {
        c.polyline(pts, pen);
    } else {
        for seg in pts.windows(2) {
            c.line_alpha(seg[0].0, seg[0].1, seg[1].0, seg[1].1, pen, alpha);
        }
    }
}

/// Draw an overlay marker honoring `alpha` (`0..1`).
fn draw_overlay_marker(c: &mut Canvas, m: i32, px: f64, py: f64, ov: &Hist2dOverlay) {
    if ov.alpha <= 0.0 {
        return;
    }
    if ov.alpha >= 1.0 {
        draw_marker_with_edge(c, m, px, py, ov.marker_size, ov.color, ov.marker_edge_color);
        return;
    }
    let r = (4.0 * ov.marker_size).max(1.0);
    let poly_stroke = |c: &mut Canvas, pts: &[(f64, f64)], pen: &Stroke, alpha: f64| {
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            c.line_alpha(a.0, a.1, b.0, b.1, pen, alpha);
        }
    };
    let circle_pts = |cx: f64, cy: f64, rad: f64| -> Vec<(f64, f64)> {
        (0..20)
            .map(|k| {
                let th = std::f64::consts::TAU * (k as f64 / 20.0);
                (cx + rad * th.cos(), cy + rad * th.sin())
            })
            .collect()
    };
    let square = vec![
        (px - r, py - r),
        (px + r, py - r),
        (px + r, py + r),
        (px - r, py + r),
    ];
    let up = vec![(px - r, py + r), (px + r, py + r), (px, py - r)];
    let down = vec![(px - r, py - r), (px + r, py - r), (px, py + r)];
    let w = r * 2.0 / 3.0;
    let diamond = vec![(px, py - r), (px + w, py), (px, py + r), (px - w, py)];
    let pen = Stroke::solid(ov.color, c.line_unit());
    let edge_pen = ov
        .marker_edge_color
        .map(|ec| Stroke::solid(ec, c.line_unit()));
    match m {
        20 | 1 | 6 | 7 => {
            let rad = match m {
                1 => 0.5 / c.pt_per_px(),
                6 => 0.75 / c.pt_per_px(),
                7 => 1.5 / c.pt_per_px(),
                _ => r,
            };
            let pts = circle_pts(px, py, rad);
            c.fill_alpha(&pts, ov.color, ov.alpha);
            if let Some(ref ep) = edge_pen {
                poly_stroke(c, &pts, ep, ov.alpha);
            }
        }
        24 => poly_stroke(c, &circle_pts(px, py, r), &pen, ov.alpha),
        21 => {
            c.fill_alpha(&square, ov.color, ov.alpha);
            if let Some(ref ep) = edge_pen {
                poly_stroke(c, &square, ep, ov.alpha);
            }
        }
        25 => poly_stroke(c, &square, &pen, ov.alpha),
        22 => {
            c.fill_alpha(&up, ov.color, ov.alpha);
            if let Some(ref ep) = edge_pen {
                poly_stroke(c, &up, ep, ov.alpha);
            }
        }
        26 => poly_stroke(c, &up, &pen, ov.alpha),
        23 => {
            c.fill_alpha(&down, ov.color, ov.alpha);
            if let Some(ref ep) = edge_pen {
                poly_stroke(c, &down, ep, ov.alpha);
            }
        }
        32 => poly_stroke(c, &down, &pen, ov.alpha),
        33 => {
            c.fill_alpha(&diamond, ov.color, ov.alpha);
            if let Some(ref ep) = edge_pen {
                poly_stroke(c, &diamond, ep, ov.alpha);
            }
        }
        27 => poly_stroke(c, &diamond, &pen, ov.alpha),
        5 => {
            let d = 0.7 * r;
            c.line_alpha(px - d, py - d, px + d, py + d, &pen, ov.alpha);
            c.line_alpha(px - d, py + d, px + d, py - d, &pen, ov.alpha);
        }
        _ => {
            c.line_alpha(px - r, py, px + r, py, &pen, ov.alpha);
            c.line_alpha(px, py - r, px, py + r, &pen, ov.alpha);
        }
    }
}

/// Render a generic 2D histogram (`colz` heatmap or proportional `box` plot) with optional
/// rasterized dense cell layer, colour bar, bin values, contours, shaded 2D bands, overlays,
/// unclipped border markers, reference lines, rotated annotations, auto-corner legend, and grids.
pub fn draw(spec: &Hist2dSpec) -> Result<Canvas, String> {
    let default_w = if spec.show_colorbar { W + 60.0 } else { W };
    let w = spec.meta.width.unwrap_or(default_w);
    let h = spec.meta.height.unwrap_or(H);
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, h, pt);
    c.set_page((w * pt).ceil(), (h * pt).ceil());
    let pad_rect = PadRect::canvas(w, h);
    let pad = pad_rect.text();
    let theme = spec.meta.theme;
    let has_grid = !spec.values.is_empty() && spec.x_edges.len() >= 2 && spec.y_edges.len() >= 2;

    let (xmin, xmax) = match spec.meta.x_range {
        Some((lo, hi)) => {
            if spec.meta.log_x && lo <= 0.0 {
                return Err(format!(
                    "log_x requires positive x_range lower bound (got {lo})"
                ));
            }
            (lo, hi)
        }
        None if spec.x_edges.len() >= 2 => {
            let lo = if spec.meta.log_x {
                spec.x_edges
                    .iter()
                    .copied()
                    .find(|&e| e > 0.0)
                    .ok_or("log_x requires positive x_edges")?
            } else {
                spec.x_edges[0]
            };
            (lo, *spec.x_edges.last().unwrap())
        }
        None => derive_plane_axis_range(spec, false, spec.meta.log_x)?,
    };
    let (ymin, ymax) = match spec.meta.y_range {
        Some((lo, hi)) => {
            if spec.meta.log_y && lo <= 0.0 {
                return Err(format!(
                    "log_y requires positive y_range lower bound (got {lo})"
                ));
            }
            (lo, hi)
        }
        None if spec.y_edges.len() >= 2 => {
            let lo = if spec.meta.log_y {
                spec.y_edges
                    .iter()
                    .copied()
                    .find(|&e| e > 0.0)
                    .ok_or("log_y requires positive y_edges")?
            } else {
                spec.y_edges[0]
            };
            (lo, *spec.y_edges.last().unwrap())
        }
        None => derive_plane_axis_range(spec, true, spec.meta.log_y)?,
    };

    let base_colors =
        resolve_palette_colors(spec.palette, spec.palette_reversed, &spec.custom_palette);
    let discrete_n = spec
        .z_levels
        .as_ref()
        .map(|lv| lv.len().saturating_sub(1).max(2))
        .or(spec.n_levels);
    let colors = match discrete_n {
        Some(n) => quantize_colors(&base_colors, n),
        None => base_colors,
    };

    let (zmin, zmax) = if let Some(ref lv) = spec.z_levels {
        (lv[0], *lv.last().unwrap())
    } else {
        spec.z_range.unwrap_or_else(|| {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for row in &spec.values {
                for &z in row {
                    if z.is_finite() && (!spec.log_z || z > 0.0) && (!spec.mask_zeros || z > 0.0) {
                        lo = lo.min(z);
                        hi = hi.max(z);
                    }
                }
            }
            if !lo.is_finite() || !hi.is_finite() {
                return if spec.log_z { (1.0, 100.0) } else { (0.0, 1.0) };
            }
            if spec.log_z {
                (lo.max(1e-6), hi.max(lo * 10.0))
            } else if spec.custom_palette.is_empty() && spec.palette.is_diverging() {
                let m = lo.abs().max(hi.abs()).max(1e-12);
                (-m, m)
            } else {
                let bottom = 0.0f64.min(lo);
                let top = if hi > bottom { hi } else { bottom + 1.0 };
                (bottom, top)
            }
        })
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
    let right_margin = if spec.show_colorbar { 0.175 } else { 0.045 };
    let mut f = pad_rect.frame(
        0.135,
        right_margin,
        0.135,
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

    let mut no_grid = GridConfig::from_theme(theme);
    no_grid.x = false;
    no_grid.y = false;
    draw_axes_with_grid(
        &mut c,
        &pad,
        &pad_rect,
        &f,
        &spec.meta.x_title,
        &spec.meta.y_title,
        true,
        theme,
        no_grid,
    );

    let xdiv = if f.logx {
        axis::log(f.xmin, f.xmax, 6, (f.x1 - f.x0) / pad_rect.w)
    } else {
        axis::linear(f.xmin, f.xmax, 510)
    };
    let ydiv = if f.logy {
        axis::log(f.ymin, f.ymax, 6, (f.bottom - f.top) / pad_rect.h)
    } else {
        axis::linear(f.ymin, f.ymax, 510)
    };

    let clamp_x_lo = if f.logx { f.xmin * 0.5 } else { f.xmin };
    let clamp_y_lo = if f.logy { f.ymin * 0.5 } else { f.ymin };

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);

    // Draw grid behind content for box mode or band/overlay-only planes without a heatmap grid
    if (!has_grid && (spec.meta.grid.x || spec.meta.grid.y))
        || (spec.draw == Hist2dDraw::Box && spec.meta.grid.explicit)
    {
        draw_grid_lines(
            &mut c,
            &f,
            &xdiv,
            &ydiv,
            spec.meta.grid,
            Color(0.75, 0.75, 0.75),
            1.0,
        );
    }

    let log_lo = zmin.max(1e-12).log10();
    let log_hi = zmax.max(zmin * 1.01).log10();
    if has_grid {
        let (nx, ny) = (spec.x_edges.len() - 1, spec.y_edges.len() - 1);
        let use_raster = spec.draw == Hist2dDraw::Colz
            && !spec.show_values
            && match spec.rasterize {
                RasterMode::Always => true,
                RasterMode::Never => false,
                RasterMode::Auto => nx.saturating_mul(ny) > 2500,
            };

        if use_raster {
            draw_colz_rasterized(&mut c, &f, spec, &colors, zmin, zmax, log_lo, log_hi)?;
        } else {
            let cell_font_size =
                (0.030 * (12.0 / nx.max(ny).max(6) as f64).sqrt()).clamp(0.014, 0.032);
            for (iy, row) in spec.values.iter().enumerate() {
                if f.logy && spec.y_edges[iy + 1] <= 0.0 {
                    continue;
                }
                let y0 = f.py(f.uy(if f.logy {
                    spec.y_edges[iy].max(clamp_y_lo)
                } else {
                    spec.y_edges[iy]
                }));
                let y1 = f.py(f.uy(spec.y_edges[iy + 1]));

                if spec.draw == Hist2dDraw::Colz && !spec.show_values {
                    // Horizontal run-length merge of adjacent identical-colour cells to keep vector PDFs lean
                    let mut ix = 0;
                    while ix < nx {
                        if f.logx && spec.x_edges[ix + 1] <= 0.0 {
                            ix += 1;
                            continue;
                        }
                        let z = row[ix];
                        if !z.is_finite()
                            || (spec.mask_zeros && z <= 0.0)
                            || (spec.log_z && z <= 0.0)
                        {
                            ix += 1;
                            continue;
                        }
                        let idx = color_index_for(
                            z,
                            zmin,
                            zmax,
                            spec.log_z,
                            log_lo,
                            log_hi,
                            spec.z_levels.as_deref(),
                            colors.len(),
                        );
                        let start = ix;
                        ix += 1;
                        while ix < nx {
                            let zn = row[ix];
                            if !zn.is_finite()
                                || (spec.mask_zeros && zn <= 0.0)
                                || (spec.log_z && zn <= 0.0)
                            {
                                break;
                            }
                            let idx_n = color_index_for(
                                zn,
                                zmin,
                                zmax,
                                spec.log_z,
                                log_lo,
                                log_hi,
                                spec.z_levels.as_deref(),
                                colors.len(),
                            );
                            if idx_n != idx {
                                break;
                            }
                            ix += 1;
                        }
                        let x0 = f.px(f.ux(if f.logx {
                            spec.x_edges[start].max(clamp_x_lo)
                        } else {
                            spec.x_edges[start]
                        }));
                        let x1 = f.px(f.ux(spec.x_edges[ix]));
                        c.root_box(x0, y1, x1, y0, colors[idx], 1.0);
                    }
                } else {
                    for (ix, &z) in row.iter().enumerate() {
                        if f.logx && spec.x_edges[ix + 1] <= 0.0 {
                            continue;
                        }
                        if !z.is_finite()
                            || (spec.mask_zeros && z <= 0.0)
                            || (spec.log_z && z <= 0.0)
                        {
                            continue;
                        }
                        let x0 = f.px(f.ux(if f.logx {
                            spec.x_edges[ix].max(clamp_x_lo)
                        } else {
                            spec.x_edges[ix]
                        }));
                        let x1 = f.px(f.ux(spec.x_edges[ix + 1]));
                        let idx = color_index_for(
                            z,
                            zmin,
                            zmax,
                            spec.log_z,
                            log_lo,
                            log_hi,
                            spec.z_levels.as_deref(),
                            colors.len(),
                        );
                        let cell_col = match spec.draw {
                            Hist2dDraw::Colz => {
                                let col = colors[idx];
                                c.root_box(x0, y1, x1, y0, col, 1.0);
                                col
                            }
                            Hist2dDraw::Box => {
                                let t = idx as f64 / (colors.len() - 1).max(1) as f64;
                                let frac = t.sqrt().clamp(0.08, 0.94);
                                let (cx, cy) = (0.5 * (x0 + x1), 0.5 * (y0 + y1));
                                let (hw, hh) =
                                    (0.5 * (x1 - x0).abs() * frac, 0.5 * (y0 - y1).abs() * frac);
                                let pen = Stroke::solid(spec.box_color, 1.1 * c.line_unit());
                                c.root_box(
                                    cx - hw,
                                    cy - hh,
                                    cx + hw,
                                    cy + hh,
                                    spec.box_color,
                                    0.40,
                                );
                                c.rect(cx - hw, cy - hh, 2.0 * hw, 2.0 * hh, None, Some(&pen));
                                Color::WHITE
                            }
                        };
                        if spec.show_values {
                            let txt_col = if luminance(cell_col) < 0.46 {
                                Color::WHITE
                            } else {
                                Color::BLACK
                            };
                            let txt = format_cell_value(z, &spec.value_format);
                            Latex::new(
                                &txt,
                                pix(0.5 * (x0 + x1)),
                                pix(0.5 * (y0 + y1)),
                                cell_font_size,
                                theme.font,
                                22,
                            )
                            .color(txt_col)
                            .draw(&mut c, &pad);
                        }
                    }
                }
            }
        }

        // Over-cell grid lines when user requested grid on a colz heatmap
        if spec.draw == Hist2dDraw::Colz && spec.meta.grid.explicit {
            let light = spec.custom_palette.is_empty()
                && spec.palette.is_light_background(spec.palette_reversed);
            let (def_col, def_alpha) = if light {
                (Color(0.25, 0.25, 0.25), 0.38)
            } else {
                (Color::WHITE, 0.52)
            };
            draw_grid_lines(&mut c, &f, &xdiv, &ydiv, spec.meta.grid, def_col, def_alpha);
        }

        // Optional marching-squares iso-contours
        let contour_levels: Vec<f64> = match &spec.contours {
            ContourSpec::None => Vec::new(),
            ContourSpec::Levels(ls) => ls.clone(),
            ContourSpec::Auto(n) => {
                let n = *n;
                (1..=n)
                    .map(|k| {
                        let frac = k as f64 / (n + 1) as f64;
                        if spec.log_z {
                            10f64.powf(log_lo + frac * (log_hi - log_lo))
                        } else {
                            zmin + frac * (zmax - zmin)
                        }
                    })
                    .collect()
            }
        };
        if !contour_levels.is_empty() && !spec.contour_style.is_none() {
            let light = spec.draw == Hist2dDraw::Box
                || (spec.custom_palette.is_empty()
                    && spec.palette.is_light_background(spec.palette_reversed));
            let col = spec.contour_color.unwrap_or(if light {
                Color(0.12, 0.12, 0.12)
            } else {
                Color::WHITE
            });
            let pen = spec.contour_style.stroke(&c, col, spec.contour_width);
            for level in contour_levels {
                draw_contour_level(
                    &mut c,
                    &f,
                    &spec.x_edges,
                    &spec.y_edges,
                    &spec.values,
                    level,
                    &pen,
                );
            }
        }
    }

    // Reference lines & bands below overlays
    draw_ref_lines(&mut c, &pad, &f, &spec.vlines, &spec.hlines, theme);
    draw_bands(&mut c, &f, &spec.bands, false);

    // Deterministic stable z-ordering for overlays (lower `zorder` draws first; ties preserve input order)
    let mut ov_order: Vec<usize> = (0..spec.overlays.len()).collect();
    ov_order.sort_by_key(|&i| spec.overlays[i].zorder);

    // Clipped overlay polylines & clipped markers
    for &idx in &ov_order {
        let ov = &spec.overlays[idx];
        if !ov.clip {
            continue;
        }
        let pts: Vec<(f64, f64)> =
            ov.x.iter()
                .zip(&ov.y)
                .filter(|(&x, &y)| (!f.logx || x > 0.0) && (!f.logy || y > 0.0))
                .map(|(&x, &y)| (f.px(f.ux(x)), f.py(f.uy(y))))
                .collect();
        if !ov.style.is_none() && pts.len() >= 2 {
            let pen = ov.style.stroke(&c, ov.color, ov.line_width);
            draw_overlay_polyline(&mut c, &pts, &pen, ov.alpha);
        }
        let cm = ov.clip_markers.unwrap_or(spec.clip_markers);
        if cm {
            if let Some(m) = ov.marker {
                for &(px, py) in &pts {
                    draw_overlay_marker(&mut c, m, px, py, ov);
                }
            }
        }
    }

    // Bands requested above overlays + clipped annotations
    draw_bands(&mut c, &f, &spec.bands, true);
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

    let mut ticks_theme = theme;
    ticks_theme.grid = false;
    redraw_frame_ticks(&mut c, &pad_rect, &f, ticks_theme);

    // Unclipped overlays and unclipped frame-border markers (`clip: false` or `clip_markers: false`)
    let eps_x = (xmax - xmin).abs() * 1e-6 + 1e-9;
    let eps_y = (ymax - ymin).abs() * 1e-6 + 1e-9;
    for &idx in &ov_order {
        let ov = &spec.overlays[idx];
        let cm = ov.clip_markers.unwrap_or(spec.clip_markers);
        if ov.clip && cm {
            continue;
        }
        let pts_data: Vec<(f64, f64)> =
            ov.x.iter()
                .copied()
                .zip(ov.y.iter().copied())
                .filter(|&(x, y)| (!f.logx || x > 0.0) && (!f.logy || y > 0.0))
                .collect();
        if !ov.clip && !ov.style.is_none() && pts_data.len() >= 2 {
            let pts: Vec<(f64, f64)> = pts_data
                .iter()
                .map(|&(x, y)| (f.px(f.ux(x)), f.py(f.uy(y))))
                .collect();
            let pen = ov.style.stroke(&c, ov.color, ov.line_width);
            draw_overlay_polyline(&mut c, &pts, &pen, ov.alpha);
        }
        if !cm || !ov.clip {
            if let Some(m) = ov.marker {
                for &(x, y) in &pts_data {
                    if !ov.clip
                        || (x >= xmin - eps_x
                            && x <= xmax + eps_x
                            && y >= ymin - eps_y
                            && y <= ymax + eps_y)
                    {
                        draw_overlay_marker(&mut c, m, f.px(f.ux(x)), f.py(f.uy(y)), ov);
                    }
                }
            }
        }
    }

    // Unclipped annotations (e.g. `coords: "axes"` process headers, or `clip: false`)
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

    // Build legend entries (explicit `legend_entries`, or automatic from bands + overlays)
    let leg_items: Vec<RichLegendItem> = if let Some(ref explicit) = spec.legend_entries {
        explicit.clone()
    } else {
        let mut items = Vec::new();
        for b in &spec.bands {
            if b.label.is_empty() {
                continue;
            }
            let fill = (b.alpha > 0.0).then_some((b.color, b.alpha));
            let band_lines =
                (!b.edge_style.is_none()).then_some((b.edge_color, b.edge_width, b.edge_style));
            let line = b.center.as_ref().and_then(|_| {
                (!b.center_style.is_none()).then_some((
                    b.center_color,
                    b.center_width,
                    b.center_style,
                ))
            });
            items.push(RichLegendItem {
                label: b.label.clone(),
                fill,
                band_lines,
                line,
                marker: None,
                marker_edge: None,
            });
        }
        for o in &spec.overlays {
            if o.label.is_empty() {
                continue;
            }
            items.push(RichLegendItem {
                label: o.label.clone(),
                fill: o.legend_fill,
                band_lines: o.legend_band_lines,
                line: (!o.style.is_none()).then_some((o.color, o.line_width, o.style)),
                marker: o.marker.map(|m| (m, o.marker_size, o.color)),
                marker_edge: o.marker_edge_color,
            });
        }
        items
    };

    if !leg_items.is_empty() && spec.legend_pos != LegendPos::None {
        let mut obs = LegendObstacles::default();
        if spec.legend_pos == LegendPos::Auto {
            let map_pts = |xs: &[f64], ys: &[f64]| -> Vec<(f64, f64)> {
                xs.iter()
                    .copied()
                    .zip(ys.iter().copied())
                    .map(|(x, y)| {
                        if (f.logx && x <= 0.0) || (f.logy && y <= 0.0) {
                            (f64::NAN, f64::NAN)
                        } else {
                            (f.px(f.ux(x)), f.py(f.uy(y)))
                        }
                    })
                    .collect()
            };
            let map_pairs = |pts: &[(f64, f64)]| -> Vec<(f64, f64)> {
                pts.iter()
                    .map(|&(x, y)| {
                        if (f.logx && x <= 0.0) || (f.logy && y <= 0.0) {
                            (f64::NAN, f64::NAN)
                        } else {
                            (f.px(f.ux(x)), f.py(f.uy(y)))
                        }
                    })
                    .collect()
            };
            for ov in &spec.overlays {
                obs.push_polyline(map_pts(&ov.x, &ov.y), 1.0);
            }
            for band in &spec.bands {
                for ring in &band.rings {
                    obs.push_polyline(map_pairs(ring), 0.5);
                }
                if let Some(ref ctr) = band.center {
                    obs.push_polyline(map_pairs(ctr), 1.0);
                }
            }
        }
        place_legend_with_scorer(
            &mut c,
            &pad,
            &pad_rect,
            &f,
            &spec.meta,
            header_bot,
            spec.legend_pos,
            &leg_items,
            spec.legend_size,
            18.0,
            &obs,
            |rect| score_occupied_cells(rect, &f, spec),
        );
    }

    // Colour bar
    if spec.show_colorbar {
        let (px1, px2) = (f.x1 + 14.0, f.x1 + 42.0);
        let ndivz = discrete_n.map(|n| n as i32).unwrap_or(50);
        PaletteAxis {
            x1: px1,
            x2: px2,
            bottom: f.bottom,
            top: f.top,
            canvas: (w, h),
            colors: &colors,
            ndivz,
            hmin: zmin,
            hmax: zmax,
            log: spec.log_z,
            label_size: 0.034,
            label_offset: 0.008,
            font: theme.font,
            tick_size: 0.024,
            title: &spec.z_title,
            title_size: 0.038,
            title_offset: 1.55,
        }
        .draw(&mut c, &pad);
    }

    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_atlas_hist2d_with_masked_zeros() {
        let json = r##"{
            "experiment": "atlas",
            "status": "Simulation Preliminary",
            "lumi_label": "#sqrt{s} = 13 TeV",
            "x_title": "m^{2}(K#pi) [GeV^{2}]",
            "y_title": "m^{2}(#pi#pi) [GeV^{2}]",
            "z_title": "Candidates",
            "x_edges": [0.0, 1.0, 2.0, 3.0],
            "y_edges": [0.0, 1.0, 2.0],
            "values": [
                [0.0, 12.0, 25.0],
                [5.0, 40.0, 0.0]
            ]
        }"##;
        let spec = Hist2dSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(
            !svg.contains("NaN") && svg.contains("ATLAS") && svg.contains("Simulation Preliminary")
        );
    }

    #[test]
    fn draws_unbinned_log_xyz_hist2d_with_grid_and_contours() {
        let json = r##"{
            "experiment": "none",
            "x": [2, 3, 5, 8, 12, 18, 25, 40, 60, 90, 14, 16, 20, 22, 30],
            "y": [10, 15, 22, 35, 50, 70, 95, 130, 180, 250, 45, 55, 65, 80, 110],
            "bins": [5, 5],
            "log_x": true,
            "log_y": true,
            "log_z": true,
            "palette": "inferno",
            "grid": true,
            "minor_grid": true,
            "grid_style": "dashed",
            "contours": 3,
            "show_values": true,
            "value_format": ".0f",
            "x_title": "p_{T} [GeV]",
            "y_title": "H_{T} [GeV]",
            "z_title": "Counts"
        }"##;
        let spec = Hist2dSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        assert!(svg.contains("stroke-opacity="));
    }

    #[test]
    fn draws_box_mode_and_reversed_palette() {
        let json = r##"{
            "values": [[1, 4, 2], [3, 9, 5], [0, 2, 1]],
            "x_range": [-3, 3],
            "y_range": [-3, 3],
            "draw": "box",
            "box_color": "navy",
            "grid": true,
            "palette": "viridis_r"
        }"##;
        let spec = Hist2dSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
    }

    #[test]
    fn draws_dense_rasterized_2d_with_bands_annotations_auto_legend_and_unclipped_markers() {
        // 60x60 = 3600 cells -> triggers auto-rasterization (compact PDF!)
        let n = 60usize;
        let mut rows = Vec::with_capacity(n);
        for iy in 0..n {
            let mut row = Vec::with_capacity(n);
            for ix in 0..n {
                let x = 100.0 + ix as f64 * 10.0;
                let y = 50.0 + iy as f64 * 8.0;
                row.push(if y < x {
                    ((x - y) / 50.0).exp().min(500.0)
                } else {
                    0.0
                });
            }
            rows.push(row);
        }
        let spec_val = serde_json::json!({
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "x_range": [100.0, 700.0],
            "y_range": [50.0, 530.0],
            "x_title": "m_{1} [GeV]",
            "y_title": "m_{2} [GeV]",
            "z_title": "95% CL upper limit on #sigma [fb]",
            "values": rows,
            "palette": "ylgnbu_r",
            "n_levels": 20,
            "log_z": true,
            "legend_pos": "auto",
            "legend_frame": false,
            "clip_markers": false,
            "bands": [{
                "label": "Expected #pm 1#sigma_{exp}",
                "x_lo": [150.0, 320.0, 480.0],
                "y_lo": [80.0, 210.0, 120.0],
                "x_hi": [170.0, 360.0, 530.0],
                "y_hi": [110.0, 250.0, 160.0],
                "color": "#CC0000",
                "alpha": 0.22,
                "edge_style": "dotted",
                "center_x": [160.0, 340.0, 505.0],
                "center_y": [95.0, 230.0, 140.0],
                "center_style": "dashed"
            }],
            "overlays": [{
                "label": "Observed",
                "x": [100.0, 330.0, 500.0],
                "y": [50.0, 225.0, 130.0],
                "color": "black",
                "style": "solid",
                "marker": "diamond",
                "marker_edge_color": "white",
                "legend_band_lines": {"color": "black", "style": "dotted"}
            }],
            "annotations": [
                {"text": "m_{2} > m_{1}", "x": 260.0, "y": 310.0, "slope": 1.0, "color": "#444444", "size": 0.034},
                {"text": "pp #rightarrow X #bar{X}", "x": 0.04, "y": 0.92, "coords": "axes", "align": "top-left"}
            ]
        });
        let spec = Hist2dSpec::from_json(&spec_val.to_string()).unwrap();
        let canvas = draw(&spec).unwrap();
        let svg = canvas.svg();
        assert!(!svg.contains("NaN"));
        assert!(
            svg.contains("data:image/png;base64,"),
            "expected auto-rasterized heatmap image"
        );
        assert!(
            svg.contains("transform=\"rotate("),
            "expected rotated diagonal annotation"
        );
        let pdf = canvas.to_pdf().unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        // Verify compact PDF size (< 120 KB even with embedded fonts + rasterized 60x60 heatmap!)
        assert!(pdf.len() < 120_000, "PDF too large: {} bytes", pdf.len());
        assert!(
            pdf.windows(b"/Subtype /Image".len())
                .any(|w| w == b"/Subtype /Image"),
            "expected embedded PDF ImageXObject for rasterized heatmap"
        );
        let png = canvas.to_png(120.0).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        // Verify the rendered PNG actually painted the blue/green heatmap (not blank white)
        let img = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        let blue_teal_pixels = img
            .pixels()
            .iter()
            .filter(|p| p.alpha() == 255 && p.blue() > p.red().saturating_add(30))
            .count();
        // Verify vector mode works cleanly with horizontal RLE
        assert!(
            blue_teal_pixels > 500,
            "expected rasterized YlGnBu heatmap pixels, got {blue_teal_pixels}"
        );
    }

    #[test]
    fn contour_and_band_only_mode_without_values_derives_range_and_hides_colorbar() {
        let json = r##"{
            "experiment": "cms",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "title": "Exclusion Comparison Plane",
            "x_title": "m_{1} [GeV]",
            "y_title": "#Delta m [GeV]",
            "legend_pos": "auto",
            "bands": [{
                "label": "LEP bound",
                "polygon": [[100, 1], [103.5, 1], [103.5, 40], [100, 40]],
                "color": "#94a4a2",
                "alpha": 0.4
            }],
            "overlays": [
                {"label": "High z", "x": [100, 200, 300], "y": [5, 25, 12], "color": "#0000ff", "style": "solid", "zorder": 5},
                {"label": "", "x": [100, 200, 300], "y": [5, 25, 12], "color": "#ff0000", "style": "solid", "line_width": 6.0, "alpha": 0.35, "zorder": -2, "marker": "o"}
            ]
        }"##;
        let spec = Hist2dSpec::from_json(json).unwrap();
        assert!(
            !spec.show_colorbar,
            "colorbar should default to false without values"
        );
        assert!(spec.values.is_empty());
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN"));
        assert!(svg.contains("LEP bound") && svg.contains("High z"));
        assert!(
            svg.contains("stroke-opacity=\"0.3500\""),
            "expected overlay line alpha in SVG"
        );
        assert!(
            svg.contains("fill-opacity=\"0.3500\""),
            "expected overlay marker alpha in SVG"
        );
        // Lower zorder (-2, #ff0000) must render BEFORE higher zorder (+5, #0000ff)
        let red_pos = svg.find("stroke=\"#ff0000\"").unwrap();
        let blue_pos = svg.find("stroke=\"#0000ff\"").unwrap();
        assert!(
            red_pos < blue_pos,
            "expected zorder -2 (#ff0000) before zorder 5 (#0000ff)"
        );

        // Title must sit cleanly above CMS stamp row
        let y_of = |needle: &str| -> f64 {
            let pos = svg.find(needle).unwrap();
            let snip = &svg[pos.saturating_sub(220)..pos];
            snip.rsplit(" y=\"")
                .next()
                .and_then(|s| s.split('"').next())
                .and_then(|s| s.parse().ok())
                .unwrap()
        };
        assert!(y_of("Exclusion Comparison Plane") < y_of(">CMS<") - 20.0);

        // Truly empty spec without values/bands/overlays/ranges still errors
        assert!(Hist2dSpec::from_json("{}").is_err());
    }
}
