//! Generic continuous 2D histogram / density / Dalitz / phase-space plot (`hep-fig hist2d`).
//!
//! Accepts either pre-binned 2D arrays (`x_edges`, `y_edges`, `values[iy][ix]`, with optional
//! auto-generated edges) or raw unbinned `(x, y)` scatter samples (+ optional `weights` and
//! `bins`/`x_bins`/`y_bins`), with linear or logarithmic scales on all three axes (`log_x`,
//! `log_y`, `log_z`), 13 colour palettes (each reversible via `_r`), `colz` heatmap and `box`
//! proportional-box draw modes, optional bin value text labels, marching-squares iso-contours,
//! configurable over-cell major/minor grid lines, overlaid curves and reference lines, and full
//! cross-experiment styling (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).

use std::path::Path;

use serde_json::Value;

use crate::render::axis::{self, format_g, pixel as pix};
use crate::render::marker;
use crate::render::pad::{Frame, PadRect};
use crate::render::palette;
use crate::render::zaxis::{gradient, viridis, PaletteAxis};
use crate::render::{Canvas, Color, Latex, Stroke};

use super::{
    draw_axes_with_grid, draw_grid_lines, draw_legend_box, draw_meta_header, draw_ref_lines, json_f64_vec,
    json_opt_f64_vec, parse_marker, redraw_frame_ticks, resolve_color, GridConfig, LegendItem, LineStyle, Meta,
    RefLine, H, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig hist2d <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] --out <file>",
  "fields": {
    "x_edges": "number[] (optional) — strictly increasing x bin edges (nx + 1); auto-generated if omitted",
    "y_edges": "number[] (optional) — strictly increasing y bin edges (ny + 1); auto-generated if omitted",
    "values": "number[][] (pre-binned mode) — 2D bin contents values[iy][ix] ordered bottom-to-top (ny rows of length nx)",
    "x": "number[] (unbinned scatter mode) — raw x samples binned automatically with `y`",
    "y": "number[] (unbinned scatter mode) — raw y samples matching `x`",
    "weights": "number[] (optional) — per-point weights matching `x` and `y`",
    "bins": "integer (default: 20) or [nx, ny] — bin counts when binning raw `x`/`y` samples",
    "x_bins": "integer or number[] (optional) — x bin count or explicit x edges",
    "y_bins": "integer or number[] (optional) — y bin count or explicit y edges",
    "x_bin_scale": "auto (log if log_x else linear) | linear | log",
    "y_bin_scale": "auto (log if log_y else linear) | linear | log",
    "flow": "ignore (default) | clamp — fold out-of-range samples into edge bins",
    "draw": "colz (default) | box — filled colour heatmap or ROOT-style proportional boxes",
    "box_color": "colour (optional; used when draw='box')",
    "palette": "viridis (default) | bird | plasma | inferno | magma | cividis | turbo | coolwarm | rdbu | blues | reds | greens | greys (append `_r` to reverse any palette)",
    "log_z": "bool (default: false; or z_scale: 'linear'|'log') — logarithmic colour scale",
    "z_range": "[min, max] (optional)",
    "z_title": "string (default: Events)",
    "show_colorbar": "bool (default: true for colz, false for box)",
    "mask_zeros": "bool (default: true) — render <= 0 bins white (ideal for Dalitz / kinematic boundaries)",
    "normalize": "false (default) | true / unit | density | row | col",
    "show_values": "bool (default: false) — print bin values inside cells with automatic text contrast",
    "value_format": "g (default) | .0f | .1f | .2f | .2e",
    "contours": "integer N (auto levels) or number[] (explicit z-levels) — marching-squares iso-contours",
    "contour_color": "colour (default: #FFFFFF on dark palettes, #1A1A1A on light palettes)",
    "contour_style": "solid (default) | dashed | dotted | dashdot | longdash",
    "contour_width": "number (default: 1.8)",
    "overlays": [{
      "label": "string (optional)",
      "x": "number[]", "y": "number[]",
      "color": "#RRGGBB, named colour, or C0..C9 (default: black)",
      "style": "solid | dashed (default) | dotted | dashdot | longdash | none",
      "line_width": "number (default: 2.2)",
      "marker": "circle | square | triangle | diamond | ... | none",
      "marker_size": "number (default: 1.0)"
    }],
    "vlines": "[number | {x, label, color, style, width}] — vertical reference lines",
    "hlines": "[number | {y, label, color, style, width}] — horizontal reference lines",
    "grid": "bool (default: false on hist2d) — draw grid lines over heatmap cells",
    "grid_x": "bool", "grid_y": "bool", "minor_grid": "bool",
    "grid_style": "dotted (default) | dashed | solid | dashdot",
    "grid_color": "colour (auto contrast if omitted)", "grid_width": "number", "grid_alpha": "number 0..1",
    "experiment": "cms | atlas | lhcb | alice | dune | none",
    "status": "string (e.g. Preliminary, Simulation, '')",
    "label_loc": "0..5 or above | top-left | top-right | atlas",
    "extra_lines": "string[] (optional annotations)",
    "x_title": "string", "y_title": "string", "title": "string",
    "log_x": "bool (or x_scale: 'linear'|'log')", "log_y": "bool (or y_scale: 'linear'|'log')",
    "x_range": "[min, max]", "y_range": "[min, max]", "lumi_label": "string",
    "width": "number 400..2400", "height": "number 320..2000"
  }
}"##;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hist2dPalette {
    Viridis,
    Bird,
    Plasma,
    Inferno,
    Magma,
    Cividis,
    Turbo,
    Coolwarm,
    RdBu,
    Blues,
    Reds,
    Greens,
    Greys,
}

impl Hist2dPalette {
    fn parse(s: Option<&str>) -> (Self, bool) {
        let Some(raw) = s else {
            return (Self::Viridis, false);
        };
        let norm = raw.trim().to_ascii_lowercase();
        let (base, rev) = match norm.strip_suffix("_r") {
            Some(b) => (b, true),
            None => (norm.as_str(), false),
        };
        let pal = match base {
            "bird" | "kbird" => Self::Bird,
            "plasma" => Self::Plasma,
            "inferno" => Self::Inferno,
            "magma" => Self::Magma,
            "cividis" => Self::Cividis,
            "turbo" => Self::Turbo,
            "coolwarm" => Self::Coolwarm,
            "rdbu" => Self::RdBu,
            "blues" | "blue" => Self::Blues,
            "reds" | "red" => Self::Reds,
            "greens" | "green" => Self::Greens,
            "greys" | "grays" | "grey" | "gray" => Self::Greys,
            _ => Self::Viridis,
        };
        (pal, rev)
    }

    fn is_diverging(self) -> bool {
        matches!(self, Self::RdBu | Self::Coolwarm)
    }

    fn is_light_background(self) -> bool {
        matches!(self, Self::Blues | Self::Reds | Self::Greens | Self::Greys | Self::Coolwarm | Self::RdBu)
    }

    fn colors(self, reversed: bool) -> Vec<Color> {
        let mut cols = match self {
            Self::Viridis => viridis(),
            Self::Bird => (0..palette::NCOLORS).map(palette::bird).collect(),
            Self::Plasma => gradient(
                &[0.0, 0.25, 0.50, 0.75, 1.0],
                &[0.050, 0.494, 0.798, 0.973, 0.940],
                &[0.030, 0.012, 0.280, 0.584, 0.975],
                &[0.528, 0.658, 0.470, 0.251, 0.131],
                255,
            ),
            Self::Inferno => gradient(
                &[0.0, 0.25, 0.50, 0.75, 1.0],
                &[0.001, 0.341, 0.735, 0.978, 0.988],
                &[0.000, 0.062, 0.216, 0.553, 0.998],
                &[0.014, 0.429, 0.330, 0.038, 0.645],
                255,
            ),
            Self::Magma => gradient(
                &[0.0, 0.25, 0.50, 0.75, 1.0],
                &[0.001, 0.316, 0.716, 0.988, 0.987],
                &[0.000, 0.071, 0.215, 0.553, 0.991],
                &[0.014, 0.485, 0.475, 0.391, 0.750],
                255,
            ),
            Self::Cividis => gradient(
                &[0.0, 0.25, 0.50, 0.75, 1.0],
                &[0.000, 0.256, 0.489, 0.742, 0.996],
                &[0.135, 0.305, 0.486, 0.684, 0.916],
                &[0.305, 0.423, 0.471, 0.423, 0.219],
                255,
            ),
            Self::Turbo => gradient(
                &[0.0, 0.20, 0.40, 0.60, 0.80, 1.0],
                &[0.190, 0.253, 0.160, 0.633, 0.968, 0.480],
                &[0.072, 0.588, 0.858, 0.988, 0.471, 0.016],
                &[0.232, 0.973, 0.616, 0.235, 0.114, 0.011],
                255,
            ),
            Self::Coolwarm => gradient(
                &[0.0, 0.25, 0.50, 0.75, 1.0],
                &[0.230, 0.553, 0.865, 0.958, 0.706],
                &[0.299, 0.688, 0.865, 0.602, 0.016],
                &[0.754, 0.995, 0.865, 0.482, 0.150],
                255,
            ),
            Self::RdBu => gradient(
                &[0.0, 0.25, 0.5, 0.75, 1.0],
                &[0.129, 0.404, 0.985, 0.937, 0.698],
                &[0.400, 0.663, 0.985, 0.541, 0.094],
                &[0.675, 0.812, 0.985, 0.384, 0.169],
                255,
            ),
            Self::Blues => gradient(
                &[0.0, 0.35, 0.70, 1.0],
                &[0.969, 0.620, 0.192, 0.031],
                &[0.984, 0.792, 0.510, 0.188],
                &[1.000, 0.882, 0.741, 0.420],
                255,
            ),
            Self::Reds => gradient(
                &[0.0, 0.35, 0.70, 1.0],
                &[1.000, 0.988, 0.871, 0.404],
                &[0.961, 0.682, 0.176, 0.000],
                &[0.941, 0.569, 0.149, 0.051],
                255,
            ),
            Self::Greens => gradient(
                &[0.0, 0.35, 0.70, 1.0],
                &[0.969, 0.631, 0.192, 0.000],
                &[0.988, 0.851, 0.639, 0.267],
                &[0.961, 0.608, 0.329, 0.106],
                255,
            ),
            Self::Greys => gradient(
                &[0.0, 0.50, 1.0],
                &[0.97, 0.52, 0.05],
                &[0.97, 0.52, 0.05],
                &[0.97, 0.52, 0.05],
                255,
            ),
        };
        if reversed {
            cols.reverse();
        }
        cols
    }
}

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

#[derive(Debug, Clone)]
pub struct Hist2dOverlay {
    pub label: String,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub color: Color,
    pub style: LineStyle,
    pub line_width: f64,
    pub marker: Option<i32>,
    pub marker_size: f64,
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
    pub overlays: Vec<Hist2dOverlay>,
    pub vlines: Vec<RefLine>,
    pub hlines: Vec<RefLine>,
}

fn validate_edges(edges: &[f64], name: &str) -> Result<(), String> {
    if edges.len() < 2
        || edges
            .windows(2)
            .any(|w| !w[0].is_finite() || !w[1].is_finite() || w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater))
    {
        return Err(format!("\"{name}\" must be strictly increasing with >= 2 finite values"));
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
        Ok((0..=n).map(|i| 10f64.powf(a + (b - a) * (i as f64 / n as f64))).collect())
    } else {
        Ok((0..=n).map(|i| lo + (hi - lo) * (i as f64 / n as f64)).collect())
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
    let nbins = v.get(bins_key).and_then(Value::as_u64).map(|n| n as usize).unwrap_or(fallback_bins).clamp(1, 500);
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
            return Err(format!("samples for {edges_key} contain no finite values in range"));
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
    let use_log = match v.get(scale_key).and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref() {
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

impl Hist2dSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "x", "y", false);
        let theme = meta.theme;
        let clamp_flow = matches!(
            v.get("flow").and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref(),
            Some("clamp" | "fold" | "include")
        );

        let (x_edges, y_edges, mut values) = if let Some(rows_v) = v.get("values").and_then(Value::as_array) {
            if rows_v.is_empty() {
                return Err("\"values\" cannot be empty".into());
            }
            let ny = rows_v.len();
            let nx = rows_v[0].as_array().ok_or("values[0] is not an array")?.len();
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
                        v.get("x_bin_scale").and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref(),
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
                        v.get("y_bin_scale").and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref(),
                        Some("log" | "logarithmic")
                    );
                    make_edges(lo, hi, ny, log_b)?
                }
            };
            if x_edges.len() - 1 != nx {
                return Err(format!("values columns ({nx}) do not match x_edges ({} bins)", x_edges.len() - 1));
            }
            if y_edges.len() - 1 != ny {
                return Err(format!("values rows ({ny}) do not match y_edges ({} bins)", y_edges.len() - 1));
            }
            let mut vals = Vec::with_capacity(ny);
            for (iy, row) in rows_v.iter().enumerate() {
                let arr = row.as_array().ok_or_else(|| format!("values[{iy}] is not an array"))?;
                if arr.len() != nx {
                    return Err(format!("values[{iy}] has {} columns, expected {nx} to match x_edges", arr.len()));
                }
                let nums: Result<Vec<f64>, String> = arr
                    .iter()
                    .enumerate()
                    .map(|(ix, x)| x.as_f64().ok_or_else(|| format!("values[{iy}][{ix}] is not a number")))
                    .collect();
                vals.push(nums?);
            }
            (x_edges, y_edges, vals)
        } else if let (Some(xs), Some(ys)) = (json_opt_f64_vec(&v, "x")?, json_opt_f64_vec(&v, "y")?) {
            if xs.is_empty() || xs.len() != ys.len() {
                return Err("\"x\" and \"y\" must be non-empty arrays of equal length".into());
            }
            let weights = json_opt_f64_vec(&v, "weights")?;
            if let Some(ref ws) = weights {
                if ws.len() != xs.len() {
                    return Err(format!("\"weights\" length ({}) != \"x\" length ({})", ws.len(), xs.len()));
                }
            }
            let (def_nx, def_ny) = match v.get("bins") {
                Some(Value::Number(n)) => {
                    let k = n.as_u64().unwrap_or(20) as usize;
                    (k, k)
                }
                Some(Value::Array(a)) if a.len() >= 2 => {
                    (a[0].as_u64().unwrap_or(20) as usize, a[1].as_u64().unwrap_or(20) as usize)
                }
                _ => (20, 20),
            };
            let x_edges =
                resolve_axis_edges_for_scatter(&v, "x_edges", "x_bins", "x_bin_scale", def_nx, &xs, meta.log_x, meta.x_range)?;
            let y_edges =
                resolve_axis_edges_for_scatter(&v, "y_edges", "y_bins", "y_bin_scale", def_ny, &ys, meta.log_y, meta.y_range)?;
            let (nx, ny) = (x_edges.len() - 1, y_edges.len() - 1);
            let mut vals = vec![vec![0.0; nx]; ny];
            for i in 0..xs.len() {
                let (xv, yv) = (xs[i], ys[i]);
                let w = weights.as_ref().map(|ws| ws[i]).unwrap_or(1.0);
                if !xv.is_finite() || !yv.is_finite() || !w.is_finite() {
                    continue;
                }
                if let (Some(ix), Some(iy)) = (find_bin(&x_edges, xv, clamp_flow), find_bin(&y_edges, yv, clamp_flow)) {
                    vals[iy][ix] += w;
                }
            }
            (x_edges, y_edges, vals)
        } else {
            return Err("missing 2D array \"values\" or unbinned arrays \"x\" and \"y\"".into());
        };

        let normalize = Norm2d::parse(v.get("normalize"));
        match normalize {
            Norm2d::None => {}
            Norm2d::Unit => {
                let total: f64 = values.iter().flatten().copied().filter(|x| x.is_finite()).sum();
                if total > 0.0 {
                    for row in &mut values {
                        row.iter_mut().for_each(|z| *z /= total);
                    }
                }
            }
            Norm2d::Density => {
                let total: f64 = values.iter().flatten().copied().filter(|x| x.is_finite()).sum();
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

        let draw = match v.get("draw").and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref() {
            Some("box" | "boxes") => Hist2dDraw::Box,
            _ => Hist2dDraw::Colz,
        };
        let box_color = v
            .get("box_color")
            .or_else(|| v.get("color"))
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .unwrap_or_else(|| theme.color(0));
        let (pal, palette_reversed) = Hist2dPalette::parse(v.get("palette").and_then(Value::as_str));
        let z_scale_log = v.get("z_scale").and_then(Value::as_str).and_then(|s| match s.trim().to_ascii_lowercase().as_str() {
            "log" | "log10" | "logarithmic" => Some(true),
            "lin" | "linear" => Some(false),
            _ => None,
        });
        let log_z = v.get("log_z").and_then(Value::as_bool).or(z_scale_log).unwrap_or(false);
        let z_range = v.get("z_range").and_then(Value::as_array).and_then(|a| {
            let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
            (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
        });
        let z_title = v.get("z_title").and_then(Value::as_str).unwrap_or("Events").to_string();
        let show_colorbar = v.get("show_colorbar").and_then(Value::as_bool).unwrap_or(draw == Hist2dDraw::Colz);
        let mask_zeros = v.get("mask_zeros").and_then(Value::as_bool).unwrap_or(true);
        let show_values = v.get("show_values").and_then(Value::as_bool).unwrap_or(false);
        let value_format = v.get("value_format").and_then(Value::as_str).unwrap_or("g").to_string();

        let contours = match v.get("contours") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => ContourSpec::None,
            Some(Value::Bool(true)) => ContourSpec::Auto(5),
            Some(Value::Number(n)) => ContourSpec::Auto(n.as_u64().unwrap_or(5).clamp(1, 30) as usize),
            Some(Value::Array(_)) => ContourSpec::Levels(json_f64_vec(&v, "contours")?),
            _ => ContourSpec::None,
        };
        let contour_color = v
            .get("contour_color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)));
        let contour_style = LineStyle::parse(v.get("contour_style").and_then(Value::as_str), LineStyle::Solid);
        let contour_width = v.get("contour_width").and_then(Value::as_f64).unwrap_or(1.8).clamp(0.4, 8.0);

        let mut overlays = Vec::new();
        if let Some(arr) = v.get("overlays").and_then(Value::as_array) {
            for (i, item) in arr.iter().enumerate() {
                let x = json_f64_vec(item, "x")?;
                let y = json_f64_vec(item, "y")?;
                if x.is_empty() || x.len() != y.len() {
                    return Err(format!("overlays[{i}] x/y length mismatch"));
                }
                let label = item.get("label").and_then(Value::as_str).unwrap_or("").to_string();
                let color = item
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(|s| resolve_color(s, Some(theme)))
                    .unwrap_or(Color::BLACK);
                let style = LineStyle::parse(
                    item.get("style").or_else(|| item.get("line_style")).and_then(Value::as_str),
                    LineStyle::Dashed,
                );
                let line_width = item.get("line_width").and_then(Value::as_f64).unwrap_or(2.2).clamp(0.4, 10.0);
                let marker = parse_marker(item.get("marker"), None);
                let marker_size = item.get("marker_size").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.2, 4.0);
                overlays.push(Hist2dOverlay { label, x, y, color, style, line_width, marker, marker_size });
            }
        }
        let vlines = RefLine::parse_list(&v, "vlines", "x", theme)?;
        let hlines = RefLine::parse_list(&v, "hlines", "y", theme)?;

        Ok(Hist2dSpec {
            meta,
            x_edges,
            y_edges,
            values,
            draw,
            box_color,
            palette: pal,
            palette_reversed,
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
            overlays,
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
            // Corners: v0 = bottom-left, v1 = bottom-right, v2 = top-right, v3 = top-left
            let (v0, v1, v2, v3) = (values[j][i], values[j][i + 1], values[j + 1][i + 1], values[j + 1][i]);
            if !(v0.is_finite() && v1.is_finite() && v2.is_finite() && v3.is_finite()) {
                continue;
            }
            let interp = |a: (f64, f64), b: (f64, f64), va: f64, vb: f64| -> (f64, f64) {
                let d = vb - va;
                let t = if d.abs() > 1e-18 { ((level - va) / d).clamp(0.0, 1.0) } else { 0.5 };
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

/// Render a generic 2D histogram (`colz` heatmap or proportional `box` plot) with optional
/// colour bar, bin values, contours, overlays, reference lines, and over-cell grid lines.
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

    let (xmin, xmax) = match spec.meta.x_range {
        Some((lo, hi)) => {
            if spec.meta.log_x && lo <= 0.0 {
                return Err(format!("log_x requires positive x_range lower bound (got {lo})"));
            }
            (lo, hi)
        }
        None => {
            let lo = if spec.meta.log_x {
                spec.x_edges.iter().copied().find(|&e| e > 0.0).ok_or("log_x requires positive x_edges")?
            } else {
                spec.x_edges[0]
            };
            (lo, *spec.x_edges.last().unwrap())
        }
    };
    let (ymin, ymax) = match spec.meta.y_range {
        Some((lo, hi)) => {
            if spec.meta.log_y && lo <= 0.0 {
                return Err(format!("log_y requires positive y_range lower bound (got {lo})"));
            }
            (lo, hi)
        }
        None => {
            let lo = if spec.meta.log_y {
                spec.y_edges.iter().copied().find(|&e| e > 0.0).ok_or("log_y requires positive y_edges")?
            } else {
                spec.y_edges[0]
            };
            (lo, *spec.y_edges.last().unwrap())
        }
    };

    let colors = spec.palette.colors(spec.palette_reversed);
    let (zmin, zmax) = spec.z_range.unwrap_or_else(|| {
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
        } else if spec.palette.is_diverging() {
            let m = lo.abs().max(hi.abs()).max(1e-12);
            (-m, m)
        } else {
            let bottom = 0.0f64.min(lo);
            let top = if hi > bottom { hi } else { bottom + 1.0 };
            (bottom, top)
        }
    });

    let right_margin = if spec.show_colorbar { 0.175 } else { 0.045 };
    let mut f = pad_rect.frame(0.135, right_margin, 0.135, 0.085, xmin, xmax, ymin, ymax);
    f.logx = spec.meta.log_x;
    f.logy = spec.meta.log_y;

    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, Some(Color::WHITE), None);

    // Draw frame, ticks, and axis titles (grid will be drawn over the cells below if requested!)
    let mut no_grid = GridConfig::from_theme(theme);
    no_grid.x = false;
    no_grid.y = false;
    draw_axes_with_grid(&mut c, &pad, &pad_rect, &f, &spec.meta.x_title, &spec.meta.y_title, true, theme, no_grid);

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

    // If draw == Box, draw grid behind the proportional boxes
    if spec.draw == Hist2dDraw::Box && spec.meta.grid.explicit {
        draw_grid_lines(&mut c, &f, &xdiv, &ydiv, spec.meta.grid, Color(0.72, 0.72, 0.72), 1.0);
    }

    let log_lo = zmin.max(1e-12).log10();
    let log_hi = zmax.max(zmin * 1.01).log10();
    let (nx, ny) = (spec.x_edges.len() - 1, spec.y_edges.len() - 1);
    let cell_font_size = (0.030 * (12.0 / nx.max(ny).max(6) as f64).sqrt()).clamp(0.014, 0.032);

    for (iy, row) in spec.values.iter().enumerate() {
        if f.logy && spec.y_edges[iy + 1] <= 0.0 {
            continue;
        }
        let y0 = f.py(f.uy(if f.logy { spec.y_edges[iy].max(clamp_y_lo) } else { spec.y_edges[iy] }));
        let y1 = f.py(f.uy(spec.y_edges[iy + 1]));
        for (ix, &z) in row.iter().enumerate() {
            if f.logx && spec.x_edges[ix + 1] <= 0.0 {
                continue;
            }
            if !z.is_finite() || (spec.mask_zeros && z <= 0.0) || (spec.log_z && z <= 0.0) {
                continue;
            }
            let x0 = f.px(f.ux(if f.logx { spec.x_edges[ix].max(clamp_x_lo) } else { spec.x_edges[ix] }));
            let x1 = f.px(f.ux(spec.x_edges[ix + 1]));
            let t = if spec.log_z {
                ((z.clamp(zmin, zmax).log10() - log_lo) / (log_hi - log_lo)).clamp(0.0, 1.0)
            } else {
                ((z.clamp(zmin, zmax) - zmin) / (zmax - zmin)).clamp(0.0, 1.0)
            };

            let cell_col = match spec.draw {
                Hist2dDraw::Colz => {
                    let idx = ((t * (colors.len() - 1) as f64).round() as usize).min(colors.len() - 1);
                    let col = colors[idx];
                    c.root_box(x0, y1, x1, y0, col, 1.0);
                    col
                }
                Hist2dDraw::Box => {
                    let frac = t.sqrt().clamp(0.08, 0.94);
                    let (cx, cy) = (0.5 * (x0 + x1), 0.5 * (y0 + y1));
                    let (hw, hh) = (0.5 * (x1 - x0).abs() * frac, 0.5 * (y0 - y1).abs() * frac);
                    let pen = Stroke::solid(spec.box_color, 1.1 * c.line_unit());
                    c.root_box(cx - hw, cy - hh, cx + hw, cy + hh, spec.box_color, 0.40);
                    c.rect(cx - hw, cy - hh, 2.0 * hw, 2.0 * hh, None, Some(&pen));
                    Color::WHITE
                }
            };

            if spec.show_values {
                let lum = 0.2126 * cell_col.0 + 0.7152 * cell_col.1 + 0.0722 * cell_col.2;
                let txt_col = if lum < 0.46 { Color::WHITE } else { Color::BLACK };
                let txt = format_cell_value(z, &spec.value_format);
                Latex::new(&txt, pix(0.5 * (x0 + x1)), pix(0.5 * (y0 + y1)), cell_font_size, theme.font, 22)
                    .color(txt_col)
                    .draw(&mut c, &pad);
            }
        }
    }

    // Over-cell grid lines when user requested grid on a colz heatmap
    if spec.draw == Hist2dDraw::Colz && spec.meta.grid.explicit {
        let light = spec.palette.is_light_background();
        let (def_col, def_alpha) = if light { (Color(0.25, 0.25, 0.25), 0.38) } else { (Color::WHITE, 0.52) };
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
        let col = spec.contour_color.unwrap_or_else(|| {
            if spec.draw == Hist2dDraw::Box || spec.palette.is_light_background() {
                Color(0.12, 0.12, 0.12)
            } else {
                Color::WHITE
            }
        });
        let pen = spec.contour_style.stroke(&c, col, spec.contour_width);
        for level in contour_levels {
            draw_contour_level(&mut c, &f, &spec.x_edges, &spec.y_edges, &spec.values, level, &pen);
        }
    }

    // Reference lines & user overlays
    draw_ref_lines(&mut c, &pad, &f, &spec.vlines, &spec.hlines, theme);

    for ov in &spec.overlays {
        let pts: Vec<(f64, f64)> = ov
            .x
            .iter()
            .zip(&ov.y)
            .filter(|(&x, &y)| (!f.logx || x > 0.0) && (!f.logy || y > 0.0))
            .map(|(&x, &y)| (f.px(f.ux(x)), f.py(f.uy(y))))
            .collect();
        if !ov.style.is_none() && pts.len() >= 2 {
            let pen = ov.style.stroke(&c, ov.color, ov.line_width);
            c.polyline(&pts, &pen);
        }
        if let Some(m) = ov.marker {
            for &(px, py) in &pts {
                marker::draw(&mut c, m, px, py, ov.marker_size, ov.color);
            }
        }
    }
    c.end_clip();

    let mut ticks_theme = theme;
    ticks_theme.grid = false;
    redraw_frame_ticks(&mut c, &pad_rect, &f, ticks_theme);
    let header_bot = draw_meta_header(&mut c, &pad, &f, &spec.meta, 0.042);

    if !spec.meta.title.is_empty() {
        Latex::new(&spec.meta.title, pix(0.5 * (f.x0 + f.x1)), pix(f.top - 12.0), 0.040, theme.font, 21)
            .draw(&mut c, &pad);
    }

    // Optional legend if any overlay has a label
    let leg_items: Vec<LegendItem> = spec
        .overlays
        .iter()
        .filter(|o| !o.label.is_empty())
        .map(|o| LegendItem {
            label: o.label.clone(),
            fill: None,
            line: (!o.style.is_none()).then_some((o.color, o.line_width, o.style)),
            marker: o.marker.map(|m| (m, o.marker_size, o.color)),
        })
        .collect();
    if !leg_items.is_empty() {
        let ly = if theme.label_loc.is_inside_right() { header_bot + 6.0 } else { f.top + 16.0 };
        draw_legend_box(&mut c, &pad, &leg_items, f.x1 - 18.0, ly, true, 0.031, theme);
    }

    // Colour bar
    if spec.show_colorbar {
        let (px1, px2) = (f.x1 + 14.0, f.x1 + 42.0);
        PaletteAxis {
            x1: px1,
            x2: px2,
            bottom: f.bottom,
            top: f.top,
            canvas: (w, h),
            colors: &colors,
            ndivz: 50,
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
        assert!(!svg.contains("NaN") && svg.contains("ATLAS") && svg.contains("Simulation Preliminary"));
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
}
