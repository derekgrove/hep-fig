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

use crate::files;
use crate::json::{self, Fields};
use crate::render::axis::{format_g, pixel as pix};
use crate::render::pad::Frame;
use crate::render::zaxis::PaletteAxis;
use crate::render::{Canvas, Color, Latex, Stroke};

use super::binning::{clamps_flow, extent, find_bin, log_bins, make_edges, rising, sample_range};
use super::cmap::{luminance, parse_custom_palette, ColorScale, NamedPalette, RasterMode};
use super::sheet::{
    axis_floor, given_range, on_frame, title_tops_header, to_pixel, Margins, Sheet,
};
use super::{
    draw_grid_lines, draw_marker_with_edge, frame_divisions, json_f64_vec, json_opt_f64_vec,
    parse_explicit_legend_entries, parse_legend_band_lines, parse_marker, AnnotationCoords,
    GridConfig, LegendPos, LineStyle, Meta, RefLine, RichLegendItem, Theme, H, W,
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
    fn parse(v: &Value) -> Self {
        match v.mode_at("normalize").as_deref() {
            Some("unit" | "sum" | "prob" | "true") => Self::Unit,
            Some("density" | "pdf") => Self::Density,
            Some("row" | "rows") => Self::Row,
            Some("col" | "cols" | "column" | "columns") => Self::Col,
            _ => Self::None,
        }
    }

    fn apply(self, grid: &mut Grid) {
        /// Returns the positive normalization divisor for the requested normalization mode, if applicable.
        fn total<'a>(contents: impl IntoIterator<Item = &'a f64>) -> Option<f64> {
            let finite = contents.into_iter().filter(|z| z.is_finite());
            Some(finite.sum()).filter(|&sum: &f64| sum > 0.0)
        }
        let rows = &mut grid.values;
        match self {
            Self::None => {}
            Self::Unit => {
                if let Some(total) = total(rows.iter().flatten()) {
                    rows.iter_mut().flatten().for_each(|z| *z /= total);
                }
            }
            Self::Density => {
                let width = |edges: &[f64]| (edges[1] - edges[0]).max(1e-300);
                if let Some(total) = total(rows.iter().flatten()) {
                    for (row, y) in rows.iter_mut().zip(grid.y_edges.windows(2)) {
                        for (z, x) in row.iter_mut().zip(grid.x_edges.windows(2)) {
                            *z /= total * width(x) * width(y);
                        }
                    }
                }
            }
            Self::Row => {
                for row in rows {
                    if let Some(total) = total(row.iter()) {
                        row.iter_mut().for_each(|z| *z /= total);
                    }
                }
            }
            Self::Col => {
                for ix in 0..rows.first().map_or(0, Vec::len) {
                    if let Some(total) = total(rows.iter().map(|row| &row[ix])) {
                        rows.iter_mut().for_each(|row| row[ix] /= total);
                    }
                }
            }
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

/// 2D binned heatmap grid (`values[iy][ix]`); `values` is empty in contour/band-only plots.
struct Grid {
    x_edges: Vec<f64>,
    y_edges: Vec<f64>,
    values: Vec<Vec<f64>>,
}

/// Parses bin edges from `key`.
fn edges_at(v: &Value, key: &str) -> Result<Option<Vec<f64>>, String> {
    match json_opt_f64_vec(v, key)? {
        Some(edges) if !rising(&edges) => Err(format!(
            "\"{key}\" must be strictly increasing with >= 2 finite values"
        )),
        edges => Ok(edges),
    }
}

impl Grid {
    fn from_json(v: &Value, meta: &Meta) -> Result<Self, String> {
        if let Some(rows) = v.array_at("values") {
            return Self::read(v, rows, meta);
        }
        if let (Some(x), Some(y)) = (json_opt_f64_vec(v, "x")?, json_opt_f64_vec(v, "y")?) {
            return Self::fill(v, &x, &y, meta);
        }
        Ok(Self {
            x_edges: edges_at(v, "x_edges")?.unwrap_or_default(),
            y_edges: edges_at(v, "y_edges")?.unwrap_or_default(),
            values: Vec::new(),
        })
    }

    /// Parses a pre-binned 2D grid from `rows`.
    fn read(v: &Value, rows: &[Value], meta: &Meta) -> Result<Self, String> {
        let first = rows.first().ok_or("\"values\" cannot be empty")?;
        let nx = first.as_array().ok_or("values[0] is not an array")?.len();
        let ny = rows.len();
        if nx == 0 {
            return Err("values[0] cannot be empty".into());
        }
        let edges = |axis: &str, n: usize, range: Option<(f64, f64)>| {
            if let Some(edges) = edges_at(v, &format!("{axis}_edges"))? {
                return Ok(edges);
            }
            let (lo, hi) = range.unwrap_or((0.0, n as f64));
            let log = log_bins(v, &format!("{axis}_bin_scale")) == Some(true);
            make_edges(lo, hi, n, log, "2D binning")
        };
        let x_edges = edges("x", nx, meta.x_range)?;
        let y_edges = edges("y", ny, meta.y_range)?;
        for (what, n, axis, edges) in [("columns", nx, "x", &x_edges), ("rows", ny, "y", &y_edges)]
        {
            let bins = edges.len() - 1;
            if bins != n {
                return Err(format!(
                    "values {what} ({n}) do not match {axis}_edges ({bins} bins)"
                ));
            }
        }
        let read_row = |(iy, row): (usize, &Value)| {
            let row = row
                .as_array()
                .ok_or_else(|| format!("values[{iy}] is not an array"))?;
            if row.len() != nx {
                return Err(format!(
                    "values[{iy}] has {} columns, expected {nx} to match x_edges",
                    row.len()
                ));
            }
            let read = |(ix, z): (usize, &Value)| {
                z.as_f64()
                    .ok_or_else(|| format!("values[{iy}][{ix}] is not a number"))
            };
            row.iter().enumerate().map(read).collect()
        };
        Ok(Self {
            x_edges,
            y_edges,
            values: rows
                .iter()
                .enumerate()
                .map(read_row)
                .collect::<Result<_, _>>()?,
        })
    }

    /// Bins scattered `(x, y)` samples into a 2D grid.
    fn fill(v: &Value, x: &[f64], y: &[f64], meta: &Meta) -> Result<Self, String> {
        if x.is_empty() || x.len() != y.len() {
            return Err("\"x\" and \"y\" must be non-empty arrays of equal length".into());
        }
        let weights = json_opt_f64_vec(v, "weights")?;
        if let Some(weights) = weights.as_ref().filter(|w| w.len() != x.len()) {
            return Err(format!(
                "\"weights\" length ({}) != \"x\" length ({})",
                weights.len(),
                x.len()
            ));
        }
        let count = |n: &Value| n.as_u64().unwrap_or(20) as usize;
        let (nx, ny) = match v.get("bins") {
            Some(Value::Array(n)) if n.len() >= 2 => (count(&n[0]), count(&n[1])),
            Some(n) => (count(n), count(n)),
            None => (20, 20),
        };
        let x_edges = edges_for(v, "x", x, nx, meta.log_x, meta.x_range)?;
        let y_edges = edges_for(v, "y", y, ny, meta.log_y, meta.y_range)?;
        let clamp = clamps_flow(v);
        let mut values = vec![vec![0.0; x_edges.len() - 1]; y_edges.len() - 1];
        for (i, (&x, &y)) in x.iter().zip(y).enumerate() {
            let bin = (find_bin(&x_edges, x, clamp), find_bin(&y_edges, y, clamp));
            if let (Some(ix), Some(iy)) = bin {
                values[iy][ix] += weights.as_ref().map_or(1.0, |weights| weights[i]);
            }
        }
        Ok(Self {
            x_edges,
            y_edges,
            values,
        })
    }
}

/// Resolves bin edges from `v` or auto-generates them from `samples` using `bins` bins by default.
fn edges_for(
    v: &Value,
    axis: &str,
    samples: &[f64],
    bins: usize,
    log_axis: bool,
    range: Option<(f64, f64)>,
) -> Result<Vec<f64>, String> {
    let bins_key = format!("{axis}_bins");
    if let Some(edges) = edges_at(v, &format!("{axis}_edges"))? {
        return Ok(edges);
    }
    if v.array_at(&bins_key).is_some() {
        return Ok(edges_at(v, &bins_key)?.unwrap_or_default());
    }
    let wanted = v.get(&bins_key).and_then(Value::as_u64);
    let bins = wanted.map_or(bins, |n| n as usize).clamp(1, 500);
    let (lo, hi) = range
        .or_else(|| sample_range(samples, log_axis))
        .ok_or_else(|| format!("samples for {axis}_edges contain no finite values in range"))?;
    let log = log_bins(v, &format!("{axis}_bin_scale")).unwrap_or(log_axis && lo > 0.0);
    make_edges(lo, hi, bins, log, "2D binning")
}

type Points = Vec<(f64, f64)>;

/// Parses a `[[x, y], ...]` coordinate list from `v`, using `label` in error messages.
fn parse_ring(v: &Value, label: &str) -> Result<Points, String> {
    let points = v
        .as_array()
        .ok_or_else(|| format!("{label} must be an array of [x, y] pairs"))?;
    let mut ring = Vec::with_capacity(points.len());
    for (k, point) in points.iter().enumerate() {
        let pair = point
            .as_array()
            .ok_or_else(|| format!("{label}[{k}] must be [x, y]"))?;
        let number = |i: usize| {
            pair.get(i)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{label}[{k}][{i}] is not a number"))
        };
        ring.push((number(0)?, number(1)?));
    }
    Ok(ring)
}

/// Parses paired `(x, y)` arrays into points, returning `None` if lengths mismatch.
fn curve_at(v: &Value, x: &str, y: &str) -> Result<Option<Points>, String> {
    let (x, y) = (json_opt_f64_vec(v, x)?, json_opt_f64_vec(v, y)?);
    let pairs = x.zip(y);
    Ok(pairs.map(|(x, y)| {
        if x.len() == y.len() {
            x.into_iter().zip(y).collect()
        } else {
            Points::new()
        }
    }))
}

impl Hist2dBand {
    /// Parses `bands[i]`.
    fn from_json(item: &Value, i: usize, theme: Theme) -> Result<Self, String> {
        let (rings, open_edges) = Self::read_shape(item, i)?;
        let color = item.color_at("color", theme);
        let color = color.unwrap_or_else(|| theme.color(i));
        let edge_color = item.color_at("edge_color", theme).unwrap_or(color);
        let center = curve_at(item, "center_x", "center_y")?;
        let zorder = item.str_at("zorder").map(str::to_ascii_lowercase);
        Ok(Self {
            label: item.string_at("label"),
            rings,
            open_edges,
            color,
            alpha: item
                .f64_of(&["alpha", "fill_alpha"])
                .unwrap_or(0.25)
                .clamp(0.0, 1.0),
            edge_color,
            edge_style: LineStyle::parse(item.str_at("edge_style"), LineStyle::None),
            edge_width: item.clamped_at("edge_width", 1.5, 0.4, 8.0),
            center: center.filter(|points| points.len() >= 2),
            center_color: item.color_at("center_color", theme).unwrap_or(edge_color),
            center_style: LineStyle::parse(item.str_at("center_style"), LineStyle::Dashed),
            center_width: item.clamped_at("center_width", 2.4, 0.4, 10.0),
            above_overlays: matches!(zorder.as_deref(), Some("above" | "top")),
        })
    }

    /// Parses polygon rings and optional ribbon boundary curves for `bands[i]`.
    fn read_shape(item: &Value, i: usize) -> Result<(Vec<Points>, Vec<Points>), String> {
        let label = |p: usize| format!("bands[{i}].polygons[{p}]");
        let polygons = match (item.array_at("polygons"), item.get("polygon")) {
            (Some(rings), _) => {
                let rings = rings.iter().enumerate();
                Some(rings.map(|(p, ring)| parse_ring(ring, &label(p))).collect())
            }
            (None, Some(ring)) => {
                Some(parse_ring(ring, &format!("bands[{i}].polygon")).map(|ring| vec![ring]))
            }
            (None, None) => None,
        };
        if let Some(rings) = polygons {
            let mut rings: Vec<Points> = rings?;
            rings.retain(|ring| ring.len() >= 3);
            return Ok((rings, Vec::new()));
        }
        let low = curve_at(item, "x_lo", "y_lo")?;
        let high = curve_at(item, "x_hi", "y_hi")?;
        if let (Some(low), Some(high)) = (low, high) {
            if low.len() < 2 || high.len() < 2 {
                return Err(format!("bands[{i}] x_lo/y_lo/x_hi/y_hi length mismatch"));
            }
            let ring = low.iter().chain(high.iter().rev()).copied().collect();
            return Ok((vec![ring], vec![low, high]));
        }
        match curve_at(item, "x", "y")? {
            Some(ring) if ring.len() >= 3 => Ok((vec![ring], Vec::new())),
            Some(_) => Err(format!("bands[{i}] x/y polygon needs >= 3 matching points")),
            None => Err(format!(
                "bands[{i}] needs polygon/polygons, x+y, or x_lo/y_lo/x_hi/y_hi"
            )),
        }
    }

    fn legend_item(&self) -> RichLegendItem {
        let edge = (self.edge_color, self.edge_width, self.edge_style);
        let center = (self.center_color, self.center_width, self.center_style);
        let has_center = self.center.is_some() && !self.center_style.is_none();
        RichLegendItem {
            fill: (self.alpha > 0.0).then_some((self.color, self.alpha)),
            band_lines: (!self.edge_style.is_none()).then_some(edge),
            line: has_center.then_some(center),
            ..RichLegendItem::text(&self.label)
        }
    }

    fn draw(&self, c: &mut Canvas, f: &Frame) {
        let pixels = |points: &Points| -> Points {
            let shown = points.iter().filter_map(|&(x, y)| to_pixel(f, x, y));
            shown.collect()
        };
        if self.alpha > 0.0 {
            // Combine all rings into one even-odd SVG path so inner rings cut out holes.
            let mut path = String::new();
            for ring in self.rings.iter().map(pixels).filter(|ring| ring.len() >= 3) {
                for (k, (x, y)) in ring.iter().enumerate() {
                    let _ = write!(path, "{}{x:.3} {y:.3}", if k == 0 { "M" } else { " L" });
                }
                path.push_str(" Z ");
            }
            if !path.is_empty() {
                c.path_alpha(&path, Some((self.color, self.alpha)), None, true);
            }
        }
        if !self.edge_style.is_none() {
            let pen = self.edge_style.stroke(c, self.edge_color, self.edge_width);
            for edge in &self.open_edges {
                c.polyline(&pixels(edge), &pen);
            }
            if self.open_edges.is_empty() {
                for ring in &self.rings {
                    c.polygon(&pixels(ring), &pen);
                }
            }
        }
        if let Some(center) = self
            .center
            .as_ref()
            .filter(|_| !self.center_style.is_none())
        {
            let pen = self
                .center_style
                .stroke(c, self.center_color, self.center_width);
            c.polyline(&pixels(center), &pen);
        }
    }
}

impl Hist2dOverlay {
    /// Parses `overlays[i]`.
    fn from_json(item: &Value, i: usize, theme: Theme) -> Result<Self, String> {
        let x = json_f64_vec(item, "x")?;
        let y = json_f64_vec(item, "y")?;
        if x.is_empty() || x.len() != y.len() {
            return Err(format!("overlays[{i}] x/y length mismatch"));
        }
        let color = item.color_at("color", theme).unwrap_or(Color::BLACK);
        let zorder = item
            .get("zorder")
            .and_then(|z| z.as_i64().or(z.as_f64().map(|z| z.round() as i64)))
            .unwrap_or(0);
        Ok(Self {
            label: item.string_at("label"),
            x,
            y,
            color,
            style: LineStyle::parse(item.str_of(&["style", "line_style"]), LineStyle::Dashed),
            line_width: item.clamped_at("line_width", 2.2, 0.4, 10.0),
            alpha: item.alpha_at("alpha").unwrap_or(1.0),
            zorder: zorder.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
            marker: parse_marker(item.get("marker"), None),
            marker_size: item.clamped_at("marker_size", 1.0, 0.2, 4.0),
            marker_edge_color: item.color_at("marker_edge_color", theme),
            clip: item.bool_at("clip").unwrap_or(true),
            clip_markers: item.bool_at("clip_markers"),
            legend_band_lines: parse_legend_band_lines(item.get("legend_band_lines"), color, theme),
            legend_fill: item
                .get("legend_fill")
                .and_then(Value::as_object)
                .map(|fill| {
                    let color = fill.color_at("color", theme).unwrap_or(color);
                    (color, fill.alpha_at("alpha").unwrap_or(0.25))
                }),
        })
    }

    fn legend_item(&self) -> RichLegendItem {
        let line = (self.color, self.line_width, self.style);
        RichLegendItem {
            fill: self.legend_fill,
            band_lines: self.legend_band_lines,
            line: (!self.style.is_none()).then_some(line),
            marker: self
                .marker
                .map(|marker| (marker, self.marker_size, self.color)),
            marker_edge: self.marker_edge_color,
            ..RichLegendItem::text(&self.label)
        }
    }

    fn draw_line(&self, c: &mut Canvas, points: &[(f64, f64)]) {
        if self.style.is_none() {
            return;
        }
        let pen = self.style.stroke(c, self.color, self.line_width);
        if self.alpha >= 1.0 {
            c.polyline(points, &pen);
        } else {
            for w in points.windows(2) {
                c.line_alpha(w[0].0, w[0].1, w[1].0, w[1].1, &pen, self.alpha);
            }
        }
    }

    fn draw_marker(&self, c: &mut Canvas, style: i32, (x, y): (f64, f64)) {
        let (color, edge) = (self.color, self.marker_edge_color);
        if self.alpha >= 1.0 {
            draw_marker_with_edge(c, style, x, y, self.marker_size, color, edge);
            return;
        }
        if self.alpha <= 0.0 {
            return;
        }
        let r = (4.0 * self.marker_size).max(1.0);
        let circle = |r: f64| {
            let angles = (0..20).map(|k| std::f64::consts::TAU * (k as f64 / 20.0));
            angles
                .map(|t| (x + r * t.cos(), y + r * t.sin()))
                .collect::<Points>()
        };
        let corners = |offsets: &[(f64, f64)]| -> Points {
            offsets.iter().map(|(dx, dy)| (x + dx, y + dy)).collect()
        };
        let unit = c.pt_per_px();
        let (shape, filled) = match style {
            1 => (circle(0.5 / unit), true),
            6 => (circle(0.75 / unit), true),
            7 => (circle(1.5 / unit), true),
            20 | 24 => (circle(r), style == 20),
            21 | 25 => (corners(&[(-r, -r), (r, -r), (r, r), (-r, r)]), style == 21),
            22 | 26 => (corners(&[(-r, r), (r, r), (0.0, -r)]), style == 22),
            23 | 32 => (corners(&[(-r, -r), (r, -r), (0.0, r)]), style == 23),
            27 | 33 => {
                let w = r * 2.0 / 3.0;
                (
                    corners(&[(0.0, -r), (w, 0.0), (0.0, r), (-w, 0.0)]),
                    style == 33,
                )
            }
            _ => {
                // Use a cross for "cross"/"x", and a plus for all other fallback styles.
                let d = 0.7 * r;
                let ends = if style == 5 {
                    corners(&[(-d, -d), (d, d), (-d, d), (d, -d)])
                } else {
                    corners(&[(-r, 0.0), (r, 0.0), (0.0, -r), (0.0, r)])
                };
                let pen = Stroke::solid(color, c.line_unit());
                for arm in ends.chunks_exact(2) {
                    c.line_alpha(arm[0].0, arm[0].1, arm[1].0, arm[1].1, &pen, self.alpha);
                }
                return;
            }
        };
        if filled {
            c.fill_alpha(&shape, color, self.alpha);
        }
        if let Some(color) = if filled { edge } else { Some(color) } {
            let pen = Stroke::solid(color, c.line_unit());
            for (a, b) in shape.iter().zip(shape.iter().cycle().skip(1)) {
                c.line_alpha(a.0, a.1, b.0, b.1, &pen, self.alpha);
            }
        }
    }
}

impl Hist2dSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v = json::parse(text)?;
        let meta = Meta::from_json(&v, "x", "y", false);
        let theme = meta.theme;
        let mut grid = Grid::from_json(&v, &meta)?;
        let has_grid = !grid.values.is_empty();
        let normalize = Norm2d::parse(&v);
        normalize.apply(&mut grid);

        let draw = match v.str_at("draw").map(str::to_ascii_lowercase).as_deref() {
            Some("box" | "boxes") => Hist2dDraw::Box,
            _ => Hist2dDraw::Colz,
        };
        let custom_palette = parse_custom_palette(&v, theme)?;
        let (palette, palette_reversed) =
            NamedPalette::parse(v.str_at("palette"), NamedPalette::Viridis);
        let n_levels = v.get("n_levels").and_then(Value::as_u64);
        let z_levels = edges_at(&v, "z_levels")?;
        let contours = match v.get("contours") {
            Some(Value::Bool(true)) => ContourSpec::Auto(5),
            Some(Value::Number(n)) => {
                ContourSpec::Auto(n.as_u64().unwrap_or(5).clamp(1, 30) as usize)
            }
            Some(Value::Array(_)) => ContourSpec::Levels(json_f64_vec(&v, "contours")?),
            _ => ContourSpec::None,
        };
        let mut bands = Vec::new();
        for (i, item) in v.array_at("bands").into_iter().flatten().enumerate() {
            bands.push(Hist2dBand::from_json(item, i, theme)?);
        }
        let mut overlays = Vec::new();
        for (i, item) in v.array_at("overlays").into_iter().flatten().enumerate() {
            overlays.push(Hist2dOverlay::from_json(item, i, theme)?);
        }
        let vlines = RefLine::parse_list(&v, "vlines", "x", theme)?;
        let hlines = RefLine::parse_list(&v, "hlines", "y", theme)?;

        let has_marks =
            !(bands.is_empty() && overlays.is_empty() && vlines.is_empty() && hlines.is_empty());
        let has_ranges = meta.x_range.is_some() && meta.y_range.is_some();
        let has_edges = !grid.x_edges.is_empty() && !grid.y_edges.is_empty();
        if !(has_grid || has_marks || has_ranges || has_edges) {
            return Err(
                "missing 2D array \"values\", unbinned \"x\"/\"y\", or bands/overlays with x_range/y_range".into()
            );
        }

        Ok(Hist2dSpec {
            x_edges: grid.x_edges,
            y_edges: grid.y_edges,
            values: grid.values,
            draw,
            box_color: v
                .color_of(&["box_color", "color"], theme)
                .unwrap_or_else(|| theme.color(0)),
            palette,
            palette_reversed,
            custom_palette,
            n_levels: n_levels.map(|n| (n as usize).clamp(2, 255)),
            z_levels,
            rasterize: RasterMode::from_json(v.get("rasterize")),
            log_z: v
                .bool_at("log_z")
                .or_else(|| v.log_scale_at("z_scale"))
                .unwrap_or(false),
            z_range: v.range_at("z_range"),
            z_title: v.str_at("z_title").unwrap_or("Events").to_string(),
            show_colorbar: v
                .bool_at("show_colorbar")
                .unwrap_or(has_grid && draw == Hist2dDraw::Colz),
            mask_zeros: v.bool_at("mask_zeros").unwrap_or(true),
            normalize,
            show_values: v.bool_at("show_values").unwrap_or(false),
            value_format: v.str_at("value_format").unwrap_or("g").to_string(),
            contours,
            contour_color: v.color_at("contour_color", theme),
            contour_style: LineStyle::parse(v.str_at("contour_style"), LineStyle::Solid),
            contour_width: v.clamped_at("contour_width", 1.8, 0.4, 8.0),
            bands,
            overlays,
            clip_markers: v.bool_at("clip_markers").unwrap_or(true),
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::TopRight),
            legend_size: v.clamped_at("legend_size", 0.031, 0.014, 0.07),
            legend_entries: parse_explicit_legend_entries(&v, theme),
            vlines,
            hlines,
            meta,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        files::read(path, Self::from_json)
    }

    fn has_grid(&self) -> bool {
        !self.values.is_empty() && self.x_edges.len() >= 2 && self.y_edges.len() >= 2
    }

    /// Returns `true` if a cell with value `z` should be painted.
    fn shows(&self, z: f64) -> bool {
        z.is_finite() && (z > 0.0 || !(self.mask_zeros || self.log_z))
    }

    /// Returns `true` when the heatmap background is light so dark overlay lines remain legible.
    fn is_light(&self) -> bool {
        self.draw == Hist2dDraw::Box
            || (self.custom_palette.is_empty()
                && self.palette.is_light_background(self.palette_reversed))
    }

    /// Computes `(x_range, y_range)` for the plot frame.
    fn ranges(&self) -> Result<[(f64, f64); 2], String> {
        let meta = &self.meta;
        let bands = self.bands.iter().flat_map(|band| {
            let curves = band
                .rings
                .iter()
                .chain(&band.open_edges)
                .chain(&band.center);
            curves.flatten().copied()
        });
        let overlays = self.overlays.iter().flat_map(|overlay| {
            let (x, y) = (overlay.x.iter().copied(), overlay.y.iter().copied());
            x.zip(y)
        });
        let annotations = meta.annotations.iter();
        let annotations = annotations.filter(|a| a.coords == AnnotationCoords::Data);
        let mut points: Points = bands.chain(overlays).collect();
        points.extend(annotations.map(|a| (a.x, a.y)));
        // Reference lines constrain only their own axis.
        points.extend(self.vlines.iter().map(|line| (line.pos, f64::NAN)));
        points.extend(self.hlines.iter().map(|line| (f64::NAN, line.pos)));

        let x = points.iter().map(|p| p.0);
        let y = points.iter().map(|p| p.1);
        Ok([
            axis_range("x", meta.x_range, meta.log_x, &self.x_edges, x)?,
            axis_range("y", meta.y_range, meta.log_y, &self.y_edges, y)?,
        ])
    }

    /// Computes the `(z_min, z_max)` color scale endpoints.
    fn z_range(&self) -> (f64, f64) {
        if let Some(levels) = &self.z_levels {
            return (levels[0], levels[levels.len() - 1]);
        }
        if let Some(range) = self.z_range {
            return range;
        }
        let shown = self.values.iter().flatten().copied();
        match extent(shown.filter(|&z| self.shows(z)), false) {
            None if self.log_z => (1.0, 100.0),
            None => (0.0, 1.0),
            Some((lo, hi)) if self.log_z => {
                let top = hi.max(lo * 10.0);
                // Ignore near-zero values (< 1e-12) on log-z unless no larger values exist.
                (if top >= 1e-6 { lo.max(1e-6) } else { lo }, top)
            }
            Some((lo, hi)) if self.custom_palette.is_empty() && self.palette.is_diverging() => {
                let farthest = lo.abs().max(hi.abs()).max(1e-12);
                (-farthest, farthest)
            }
            Some((lo, hi)) => {
                let bottom = lo.min(0.0);
                (bottom, if hi > bottom { hi } else { bottom + 1.0 })
            }
        }
    }

    fn draw_grid(&self, s: &mut Sheet, color: Color, alpha: f64) {
        let (x_ticks, y_ticks) = frame_divisions(&s.frame, &s.rect, 510);
        let grid = self.meta.grid;
        draw_grid_lines(
            &mut s.canvas,
            &s.frame,
            &x_ticks,
            &y_ticks,
            grid,
            color,
            alpha,
        );
    }

    fn draw_heatmap(&self, s: &mut Sheet, scale: &ColorScale) -> Result<(), String> {
        let f = s.frame;
        let columns = spans(&self.x_edges, f.logx, |x| s.edge_x(x), |x| s.px(x));
        let rows = spans(&self.y_edges, f.logy, |y| s.edge_y(y), |y| s.py(y));
        if self.draw == Hist2dDraw::Box || self.show_values {
            self.draw_cells(s, scale, &columns, &rows);
            return Ok(());
        }
        let raster = match self.rasterize {
            RasterMode::Always => true,
            RasterMode::Never => false,
            RasterMode::Auto => columns.len().saturating_mul(rows.len()) > 2500,
        };
        if raster {
            return self.draw_raster(s, scale, &columns, &rows);
        }
        self.draw_runs(s, scale, &columns, &rows);
        Ok(())
    }

    /// Merges horizontal runs of same-colored cells into single rectangles to keep vector SVGs/PDFs compact.
    fn draw_runs(&self, s: &mut Sheet, scale: &ColorScale, columns: &[Span], rows: &[Span]) {
        for (values, row) in self.values.iter().zip(rows) {
            let Some((y0, y1)) = *row else { continue };
            let cells: Vec<Option<(usize, f64, f64)>> = values
                .iter()
                .zip(columns)
                .map(|(&z, column)| {
                    let (x0, x1) = column.filter(|_| self.shows(z))?;
                    Some((scale.index(z), x0, x1))
                })
                .collect();
            for run in cells.chunk_by(|a, b| a.map(|cell| cell.0) == b.map(|cell| cell.0)) {
                if let (Some((color, x0, _)), Some((_, _, x1))) = (run[0], run[run.len() - 1]) {
                    s.canvas.root_box(x0, y1, x1, y0, scale.colors[color], 1.0);
                }
            }
        }
    }

    /// Draws cells individually (colored tiles, proportional boxes, and optional text annotations).
    fn draw_cells(&self, s: &mut Sheet, scale: &ColorScale, columns: &[Span], rows: &[Span]) {
        let n = columns.len().max(rows.len()).max(6);
        let text_size = (0.030 * (12.0 / n as f64).sqrt()).clamp(0.014, 0.032);
        let pen = Stroke::solid(self.box_color, 1.1 * s.canvas.line_unit());
        for (values, row) in self.values.iter().zip(rows) {
            let Some((y0, y1)) = *row else { continue };
            for (&z, column) in values.iter().zip(columns) {
                let Some((x0, x1)) = column.filter(|_| self.shows(z)) else {
                    continue;
                };
                let (x, y) = (0.5 * (x0 + x1), 0.5 * (y0 + y1));
                let color = scale.index(z);
                let background = if self.draw == Hist2dDraw::Colz {
                    s.canvas.root_box(x0, y1, x1, y0, scale.colors[color], 1.0);
                    scale.colors[color]
                } else {
                    let t = color as f64 / (scale.colors.len() - 1).max(1) as f64;
                    let side = t.sqrt().clamp(0.08, 0.94);
                    let w = 0.5 * (x1 - x0).abs() * side;
                    let h = 0.5 * (y0 - y1).abs() * side;
                    s.canvas
                        .root_box(x - w, y - h, x + w, y + h, self.box_color, 0.40);
                    s.canvas
                        .rect(x - w, y - h, 2.0 * w, 2.0 * h, None, Some(&pen));
                    Color::WHITE
                };
                if self.show_values {
                    let text = format_cell_value(z, &self.value_format);
                    let color = if luminance(background) < 0.46 {
                        Color::WHITE
                    } else {
                        Color::BLACK
                    };
                    let font = self.meta.theme.font;
                    Latex::new(&text, pix(x), pix(y), text_size, font, 22)
                        .color(color)
                        .draw(&mut s.canvas, &s.pad);
                }
            }
        }
    }

    /// Rasterizes the 2D heatmap into a single embedded PNG layer.
    fn draw_raster(
        &self,
        s: &mut Sheet,
        scale: &ColorScale,
        columns: &[Span],
        rows: &[Span],
    ) -> Result<(), String> {
        let f = s.frame;
        let (nx, ny) = (columns.len(), rows.len());
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let rgba = |z: f64| {
            let color = scale.colors[scale.index(z)];
            [byte(color.0), byte(color.1), byte(color.2), 255]
        };
        if fills(&self.x_edges, f.xmin, f.xmax, f.logx)
            && fills(&self.y_edges, f.ymin, f.ymax, f.logy)
        {
            // One image pixel per cell, ordered top row to bottom row.
            let cells = self.values.iter().rev().flatten();
            let image: Vec<u8> = cells
                .flat_map(|&z| if self.shows(z) { rgba(z) } else { [0; 4] })
                .collect();
            let (w, h) = (f.x1 - f.x0, f.bottom - f.top);
            return s
                .canvas
                .raster_rgba(f.x0, f.top, w, h, nx as u32, ny as u32, &image);
        }
        let (w, h) = ((f.x1 - f.x0).max(1.0), (f.bottom - f.top).max(1.0));
        let image_w = ((w * 1.5).round() as usize).clamp(nx.min(1200), 1200);
        let image_h = ((h * 1.5).round() as usize).clamp(ny.min(1000), 1000);
        // Map normalized fractions [0, 1] to inclusive-exclusive image pixel index bounds.
        let covered = |from: f64, to: f64, n: usize| {
            let from = (from * n as f64).floor().clamp(0.0, n as f64) as usize;
            let to = (to * n as f64).ceil().clamp(0.0, n as f64) as usize;
            from..to.max(from)
        };
        let mut image = vec![0u8; image_w * image_h * 4];
        for (values, row) in self.values.iter().zip(rows) {
            let Some((bottom, top)) = *row else { continue };
            let lines = covered((top - f.top) / h, (bottom - f.top) / h, image_h);
            for (&z, column) in values.iter().zip(columns) {
                let Some((left, right)) = column.filter(|_| self.shows(z)) else {
                    continue;
                };
                let pixels = covered((left - f.x0) / w, (right - f.x0) / w, image_w);
                let color = rgba(z);
                for line in lines.clone() {
                    let line = &mut image[4 * line * image_w..][4 * pixels.start..4 * pixels.end];
                    for pixel in line.chunks_exact_mut(4) {
                        pixel.copy_from_slice(&color);
                    }
                }
            }
        }
        let (image_w, image_h) = (image_w as u32, image_h as u32);
        s.canvas
            .raster_rgba(f.x0, f.top, w, h, image_w, image_h, &image)
    }

    fn draw_contours(&self, s: &mut Sheet, scale: &ColorScale) {
        let levels = match &self.contours {
            ContourSpec::None => return,
            ContourSpec::Levels(levels) => levels.clone(),
            ContourSpec::Auto(n) => (1..=*n)
                .map(|k| scale.value(k as f64 / (n + 1) as f64))
                .collect(),
        };
        if self.contour_style.is_none() {
            return;
        }
        let color = self.contour_color.unwrap_or(if self.is_light() {
            Color(0.12, 0.12, 0.12)
        } else {
            Color::WHITE
        });
        let pen = self
            .contour_style
            .stroke(&s.canvas, color, self.contour_width);
        let x = centers(&self.x_edges, s.frame.logx, |x| s.px(x));
        let y = centers(&self.y_edges, s.frame.logy, |y| s.py(y));
        for level in levels {
            draw_contour(&mut s.canvas, &x, &y, &self.values, level, &pen);
        }
    }

    /// Draws overlay curves and markers for either the clipped (`clipping = true`) or unclipped pass.
    fn draw_overlays(&self, s: &mut Sheet, clipping: bool) {
        let f = s.frame;
        let mut overlays: Vec<&Hist2dOverlay> = self.overlays.iter().collect();
        overlays.sort_by_key(|overlay| overlay.zorder);
        for overlay in overlays {
            let clips_markers = overlay.clip && overlay.clip_markers.unwrap_or(self.clip_markers);
            let points = overlay.x.iter().copied().zip(overlay.y.iter().copied());
            if overlay.clip == clipping {
                let line: Points = points
                    .clone()
                    .filter_map(|(x, y)| to_pixel(&f, x, y))
                    .collect();
                overlay.draw_line(&mut s.canvas, &line);
            }
            if let Some(marker) = overlay.marker.filter(|_| clips_markers == clipping) {
                // In the unclipped pass, skip markers belonging to clipped series that lie outside the frame.
                let shown = points.filter(|&at| clipping || !overlay.clip || on_frame(&f, at));
                for at in shown.filter_map(|(x, y)| to_pixel(&f, x, y)) {
                    overlay.draw_marker(&mut s.canvas, marker, at);
                }
            }
        }
    }

    fn draw_bands(&self, s: &mut Sheet, above_overlays: bool) {
        for band in &self.bands {
            if band.above_overlays == above_overlays {
                band.draw(&mut s.canvas, &s.frame);
            }
        }
    }

    fn draw_legend(&self, s: &mut Sheet, header_bottom: f64) {
        let f = s.frame;
        let items = self.legend_entries.clone().unwrap_or_else(|| {
            let bands = self.bands.iter().map(Hist2dBand::legend_item);
            let overlays = self.overlays.iter().map(Hist2dOverlay::legend_item);
            let items = bands.chain(overlays);
            items.filter(|item| !item.label.is_empty()).collect()
        });
        if self.legend_pos == LegendPos::Auto {
            // Split the curve at points unrepresentable on a log axis.
            let hidden = (f64::NAN, f64::NAN);
            let pixels = |(x, y): (f64, f64)| to_pixel(&f, x, y).unwrap_or(hidden);
            for overlay in &self.overlays {
                let points = overlay.x.iter().copied().zip(overlay.y.iter().copied());
                s.obstacles.push_polyline(points.map(pixels).collect(), 1.0);
            }
            for band in &self.bands {
                let rings = band.rings.iter().map(|ring| (ring, 0.5));
                for (curve, weight) in rings.chain(band.center.iter().map(|curve| (curve, 1.0))) {
                    let points = curve.iter().copied().map(pixels);
                    s.obstacles.push_polyline(points.collect(), weight);
                }
            }
        }
        s.legend_scored(
            header_bottom,
            self.legend_pos,
            &items,
            self.legend_size,
            18.0,
            |rect| self.occupancy(&f, rect),
        );
    }

    /// Estimates cell occupancy under `rect` by sampling a grid of probe points for legend placement.
    fn occupancy(&self, f: &Frame, rect: (f64, f64, f64, f64)) -> f64 {
        if !self.has_grid() {
            return 0.0;
        }
        let samples = |edges: &[f64], log: bool, min: f64| -> Vec<(usize, f64)> {
            let floor = axis_floor(log, min);
            let step = ((edges.len() - 1) / 40).max(1);
            let bins = edges.windows(2).enumerate().step_by(step);
            bins.filter(|(_, bin)| !log || bin[1] > 0.0)
                .map(|(i, bin)| (i, 0.5 * (bin[0].max(floor) + bin[1])))
                .collect()
        };
        let columns = samples(&self.x_edges, f.logx, f.xmin);
        let (mut tested, mut occupied) = (0, 0);
        for (iy, y) in samples(&self.y_edges, f.logy, f.ymin) {
            let y = f.py(f.uy(y));
            if y < rect.1 || y > rect.3 {
                continue;
            }
            for &(ix, x) in &columns {
                let x = f.px(f.ux(x));
                if x < rect.0 || x > rect.2 {
                    continue;
                }
                tested += 1;
                occupied += usize::from(self.shows(self.values[iy][ix]));
            }
        }
        if tested > 0 {
            18.0 * (occupied as f64 / tested as f64)
        } else {
            0.0
        }
    }
}

/// Maps bin `[lo, hi]` edges to canvas pixels, returning `None` if unrepresentable on a log axis.
type Span = Option<(f64, f64)>;

fn spans(
    edges: &[f64],
    log: bool,
    lower: impl Fn(f64) -> f64,
    upper: impl Fn(f64) -> f64,
) -> Vec<Span> {
    edges
        .windows(2)
        .map(|bin| (!log || bin[1] > 0.0).then(|| (lower(bin[0]), upper(bin[1]))))
        .collect()
}

/// Returns `true` if `edges` are uniformly spaced and match `[min, max]` exactly.
fn fills(edges: &[f64], min: f64, max: f64, log: bool) -> bool {
    let same = |edge: f64, end: f64| (edge - end).abs() <= 1e-9 * (1.0 + end.abs());
    let bins = edges.len() - 1;
    if !same(edges[0], min) || !same(edges[bins], max) {
        return false;
    }
    if bins < 2 {
        return true;
    }
    if log && edges[0] <= 0.0 {
        return false;
    }
    let u = |edge: f64| if log { edge.log10() } else { edge };
    let step = (u(edges[bins]) - u(edges[0])) / bins as f64;
    step > 0.0
        && edges
            .windows(2)
            .all(|bin| (u(bin[1]) - u(bin[0]) - step).abs() <= 1e-3 * step)
}

/// Maps bin centers to canvas pixels, returning `None` for bins unrepresentable on a log axis.
fn centers(edges: &[f64], log: bool, pixel: impl Fn(f64) -> f64) -> Vec<Option<f64>> {
    edges
        .windows(2)
        .map(|bin| {
            let center = if log && bin[0] > 0.0 && bin[1] > 0.0 {
                (bin[0] * bin[1]).sqrt()
            } else {
                0.5 * (bin[0] + bin[1])
            };
            (!log || center > 0.0).then(|| pixel(center))
        })
        .collect()
}

/// Draws iso-contour segments at `level` across cell-center quads via marching squares.
fn draw_contour(
    c: &mut Canvas,
    x: &[Option<f64>],
    y: &[Option<f64>],
    values: &[Vec<f64>],
    level: f64,
    pen: &Stroke,
) {
    for (y, rows) in y.windows(2).zip(values.windows(2)) {
        let (Some(y0), Some(y1)) = (y[0], y[1]) else {
            continue;
        };
        for (i, x) in x.windows(2).enumerate() {
            let (Some(x0), Some(x1)) = (x[0], x[1]) else {
                continue;
            };
            let corners = [
                (x0, y0, rows[0][i]),
                (x1, y0, rows[0][i + 1]),
                (x1, y1, rows[1][i + 1]),
                (x0, y1, rows[1][i]),
            ];
            if corners.iter().any(|corner| !corner.2.is_finite()) {
                continue;
            }
            let mut crossings = Vec::new();
            for (k, a) in corners.iter().enumerate() {
                let b = &corners[(k + 1) % 4];
                if (a.2 >= level) != (b.2 >= level) {
                    let d = b.2 - a.2;
                    let t = if d.abs() > 1e-18 {
                        ((level - a.2) / d).clamp(0.0, 1.0)
                    } else {
                        0.5
                    };
                    crossings.push((a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)));
                }
            }
            for line in crossings.chunks_exact(2) {
                c.line(line[0].0, line[0].1, line[1].0, line[1].1, pen);
            }
        }
    }
}

/// Resolves an axis range from an explicit override, bin edges, or overlay coordinates.
fn axis_range(
    axis: &str,
    given: Option<(f64, f64)>,
    log: bool,
    edges: &[f64],
    positions: impl Iterator<Item = f64>,
) -> Result<(f64, f64), String> {
    if let Some(range) = given_range(axis, given, log)? {
        return Ok(range);
    }
    if edges.len() >= 2 {
        let first = edges.iter().find(|&&edge| !log || edge > 0.0);
        let first = first.ok_or_else(|| format!("log_{axis} requires positive {axis}_edges"))?;
        return Ok((*first, edges[edges.len() - 1]));
    }
    let (lo, hi) = extent(positions, log).ok_or_else(|| {
        format!("cannot determine {axis} range: provide values, {axis}_range, or bands/overlays")
    })?;
    Ok(match ((hi - lo).abs() < 1e-12, log) {
        (true, true) => (lo * 0.5, lo * 2.0),
        (true, false) => (lo - 1.0, hi + 1.0),
        (false, true) => {
            let room = 10f64.powf(0.03 * (hi.log10() - lo.log10()).abs());
            (lo / room, hi * room)
        }
        (false, false) => {
            let room = 0.03 * (hi - lo);
            (lo - room, hi + room)
        }
    })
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

/// Render a generic 2D histogram (`colz` heatmap or proportional `box` plot) with optional
/// rasterized dense cell layer, colour bar, bin values, contours, shaded 2D bands, overlays,
/// unclipped border markers, reference lines, rotated annotations, auto-corner legend, and grids.
pub fn draw(spec: &Hist2dSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let [x_range, y_range] = spec.ranges()?;
    let palette = (
        spec.palette,
        spec.palette_reversed,
        &spec.custom_palette[..],
    );
    let levels = spec.z_levels.as_deref();
    let scale = ColorScale::new(palette, levels, spec.n_levels, spec.z_range(), spec.log_z);
    let (width, right) = if spec.show_colorbar {
        (W + 60.0, 0.175)
    } else {
        (W, 0.045)
    };
    let margins = Margins {
        left: 0.135,
        right,
        bottom: 0.135,
        top: if title_tops_header(meta) { 0.14 } else { 0.085 },
    };
    let mut s = Sheet::new(meta, (width, H), margins, x_range, y_range);
    let no_grid = GridConfig {
        x: false,
        y: false,
        ..meta.grid
    };
    s.axes(true, no_grid);
    s.begin_clip();
    // Draw grid lines behind box/contour layers, but on top of filled colz cells.
    let has_cells = spec.has_grid();
    if (!has_cells && (meta.grid.x || meta.grid.y))
        || (spec.draw == Hist2dDraw::Box && meta.grid.explicit)
    {
        spec.draw_grid(&mut s, Color(0.75, 0.75, 0.75), 1.0);
    }
    if has_cells {
        spec.draw_heatmap(&mut s, &scale)?;
        if spec.draw == Hist2dDraw::Colz && meta.grid.explicit {
            let (color, alpha) = if spec.is_light() {
                (Color(0.25, 0.25, 0.25), 0.38)
            } else {
                (Color::WHITE, 0.52)
            };
            spec.draw_grid(&mut s, color, alpha);
        }
        spec.draw_contours(&mut s, &scale);
    }
    s.ref_lines(&spec.vlines, &spec.hlines);
    spec.draw_bands(&mut s, false);
    spec.draw_overlays(&mut s, true);
    spec.draw_bands(&mut s, true);
    s.end_clip();
    spec.draw_overlays(&mut s, false);
    s.annotations(false);
    let header_bottom = s.header();
    s.title();
    spec.draw_legend(&mut s, header_bottom);
    if spec.show_colorbar {
        PaletteAxis {
            x1: s.frame.x1 + 14.0,
            x2: s.frame.x1 + 42.0,
            bottom: s.frame.bottom,
            top: s.frame.top,
            canvas: (s.rect.w, s.rect.h),
            colors: &scale.colors,
            ndivz: scale.divisions,
            hmin: scale.min,
            hmax: scale.max,
            log: scale.log,
            label_size: 0.034,
            label_offset: 0.008,
            font: meta.theme.font,
            tick_size: 0.024,
            title: &spec.z_title,
            title_size: 0.038,
            title_offset: 1.55,
        }
        .draw(&mut s.canvas, &s.pad);
    }
    Ok(s.canvas)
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
