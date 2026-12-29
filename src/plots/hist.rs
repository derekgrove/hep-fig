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

use crate::files;
use crate::json::{self, Fields};
use crate::render::axis::{format_g, pixel as pix};
use crate::render::{Canvas, Color, Latex, Stroke};
use crate::shapes::garwood;

use super::binning::{clamps_flow, extent, find_bin, log_bins, make_edges, rising, sample_range};
use super::sheet::{
    given_range, log_axis_start, on_frame, title_tops_header, Margins, Marker, Sheet,
};
use super::{
    draw_hatch_rect, json_f64_vec, json_opt_f64_vec, parse_marker, HatchStyle, LegendPos,
    LineStyle, Meta, RefLine, RichLegendItem, H, W,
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

/// Error computation mode for histograms without explicit error arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorMode {
    Auto,
    Garwood,
    Sqrt,
    None,
}

impl ErrorMode {
    fn parse(v: &impl Fields) -> Self {
        let word = v.word_at("error_mode");
        match word.map(|w| w.replace(['-', '_', ' '], "")).as_deref() {
            Some("garwood" | "poissongarwood" | "asymmetric" | "exact") => Self::Garwood,
            Some("sqrt" | "sumw2" | "gaussian" | "symmetric") => Self::Sqrt,
            Some("none" | "off") => Self::None,
            _ if v.bool_at("poisson") == Some(true) => Self::Garwood,
            _ if v.bool_at("poisson_errors") == Some(true) => Self::Sqrt,
            _ => Self::Auto,
        }
    }

    /// Computes lower and upper uncertainties for `values`.
    fn errors(self, values: &[f64]) -> Option<(Vec<f64>, Vec<f64>)> {
        match self {
            Self::Garwood => Some(values.iter().map(|&n| garwood(n)).unzip()),
            Self::Sqrt => {
                let errors: Vec<f64> = values.iter().map(|&n| n.max(0.0).sqrt()).collect();
                Some((errors.clone(), errors))
            }
            Self::Auto | Self::None => None,
        }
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
    fn parse(v: &Value) -> Self {
        match v.mode_at("normalize").as_deref() {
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
    fn parse(v: &Value) -> Self {
        match v.mode_at("cumulative").as_deref() {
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

/// Weighted sample moments used to compute [`HistStats`].
#[derive(Default)]
struct Moments {
    w: f64,
    wx: f64,
    wx2: f64,
}

impl Moments {
    fn add(&mut self, x: f64, w: f64) {
        self.w += w;
        self.wx += w * x;
        self.wx2 += w * x * x;
    }

    fn stats(&self) -> HistStats {
        let (mean, variance) = if self.w > 0.0 {
            let mean = self.wx / self.w;
            (mean, (self.wx2 / self.w - mean * mean).max(0.0))
        } else {
            (0.0, 0.0)
        };
        HistStats {
            entries: self.w,
            mean,
            std_dev: variance.sqrt(),
        }
    }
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

/// Bin contents paired with lower and upper errors (provided or computed).
struct Contents {
    edges: Vec<f64>,
    values: Vec<f64>,
    errors: Option<(Vec<f64>, Vec<f64>)>,
    stats: HistStats,
}

/// Lookup view over one `histograms` entry that falls back to root-level defaults.
struct Entry<'a> {
    item: &'a Value,
    root: Option<&'a Value>,
}

impl Fields for Entry<'_> {
    fn field(&self, key: &str) -> Option<&Value> {
        self.first_of(&[key])
    }

    /// Checks all candidate keys in `self.item` before falling back to `self.root`.
    fn first_of(&self, keys: &[&str]) -> Option<&Value> {
        self.item
            .first_of(keys)
            .or_else(|| self.root?.first_of(keys))
    }
}

/// Shared parsing context for entries in `histograms`.
struct Reader<'a> {
    root: &'a Value,
    meta: &'a Meta,
    /// For single-histogram specs, style fields may also be read from the root object.
    single: bool,
    stacked: bool,
    /// Shared sample binning range when not derived from each histogram's own samples.
    sample_range: Option<(f64, f64)>,
}

impl Reader<'_> {
    fn series(&self, i: usize, item: &Value) -> Result<HistSeries, String> {
        let theme = self.meta.theme;
        let mode = ErrorMode::parse(&self.with_defaults(item));
        let samples = json_opt_f64_vec(item, "samples")?.or(json_opt_f64_vec(item, "data")?);
        let contents = match samples {
            Some(samples) => self.bin_samples(i, item, &samples, mode)?,
            None => self.read_values(i, item, mode)?,
        };

        let look = Entry {
            item,
            root: self.single.then_some(self.root),
        };
        let own_stacked = item.bool_at("stacked").filter(|_| !self.single);
        let group = item.str_at("stack_group").map(str::trim);
        let group = group.filter(|name| !name.is_empty()).map(String::from);
        let wants_stack = own_stacked.unwrap_or(group.is_some() || self.stacked);
        let fill_alpha = look
            .f64_of(&["fill_alpha", "alpha"])
            .map(|a| a.clamp(0.0, 1.0));
        let default_draw = if wants_stack || fill_alpha.is_some_and(|a| a > 0.0) {
            DrawMode::StepFilled
        } else {
            DrawMode::Step
        };
        let draw = DrawMode::parse(look.str_at("draw"), default_draw);
        let stacked = match draw {
            DrawMode::Points => false,
            DrawMode::None => own_stacked == Some(true),
            _ => wants_stack,
        };
        let fill_alpha = match draw {
            DrawMode::StepFilled | DrawMode::Bar => {
                Some(fill_alpha.unwrap_or(if stacked { 0.80 } else { 0.28 }))
            }
            _ => fill_alpha,
        };
        let (default_style, default_marker) = match draw {
            DrawMode::Points => (LineStyle::None, Some(20 + (i as i32 % 4))),
            DrawMode::None => (LineStyle::None, None),
            _ => (LineStyle::Solid, None),
        };
        let line_width = look
            .field("line_width")
            .or_else(|| item.get("width").filter(|_| !self.single))
            .and_then(Value::as_f64)
            .unwrap_or(if stacked { 1.6 } else { 2.2 });
        let color = theme.parse_color(look.str_at("color"), i);

        let error_style = look.str_at("error_style");
        let error_hatch = HatchStyle::parse(look.str_at("error_hatch"));
        let explicit_error_style = error_style.is_some() || !error_hatch.is_none();
        let error_style = if error_style.is_none() && explicit_error_style {
            ErrorStyle::Hatch
        } else {
            ErrorStyle::parse(error_style, draw)
        };
        // Point series default to counting errors unless explicitly overridden.
        let bare_points =
            draw == DrawMode::Points && error_style != ErrorStyle::None && mode != ErrorMode::None;
        let errors = match contents.errors {
            None if bare_points => ErrorMode::Sqrt.errors(&contents.values),
            errors => errors,
        };
        let (err_lo, err_hi) = errors.unzip();

        Ok(HistSeries {
            label: item.string_at("label"),
            edges: contents.edges,
            values: contents.values,
            err_lo,
            err_hi,
            draw,
            stacked,
            stack_group: group.filter(|_| stacked),
            color,
            fill_color: look.color_at("fill_color", theme).unwrap_or(color),
            fill_alpha,
            hatch: HatchStyle::parse(look.str_at("hatch")),
            style: LineStyle::parse(look.str_of(&["style", "line_style"]), default_style),
            line_width: line_width.clamp(0.4, 10.0),
            marker: parse_marker(look.field("marker"), default_marker),
            marker_size: look.clamped_at("marker_size", 1.05, 0.2, 4.0),
            marker_edge_color: look.color_at("marker_edge_color", theme),
            clip_markers: item.bool_at("clip_markers"),
            bar_width: look.clamped_at("bar_width", 0.82, 0.1, 1.0),
            error_style,
            error_hatch: if error_hatch.is_none() {
                HatchStyle::Slash
            } else {
                error_hatch
            },
            error_color: look.color_at("error_color", theme),
            explicit_error_style,
            x_err: look.bool_at("x_err").unwrap_or(true),
            stats: contents.stats,
        })
    }

    /// Builds a fallback lookup pairing `item` with shared root-level defaults.
    fn with_defaults<'b>(&'b self, item: &'b Value) -> Entry<'b> {
        Entry {
            item,
            root: Some(self.root),
        }
    }

    /// Reads bin edges from `item` or root-level defaults.
    fn given_edges(&self, item: &Value) -> Result<Option<Vec<f64>>, String> {
        let bins = if item.get("bins").is_some() {
            item
        } else {
            self.root
        };
        let (key, edges) = if let Some(edges) = json_opt_f64_vec(item, "edges")? {
            ("edges", edges)
        } else if bins.array_at("bins").is_some() {
            ("bins", json_f64_vec(bins, "bins")?)
        } else if let Some(edges) = json_opt_f64_vec(self.root, "edges")? {
            ("edges", edges)
        } else {
            return Ok(None);
        };
        if !rising(&edges) {
            return Err(format!(
                "\"{key}\" must be finite and strictly increasing with >= 2 values"
            ));
        }
        Ok(Some(edges))
    }

    fn bin_samples(
        &self,
        i: usize,
        item: &Value,
        samples: &[f64],
        mode: ErrorMode,
    ) -> Result<Contents, String> {
        let weights = json_opt_f64_vec(item, "weights")?;
        if let Some(weights) = weights.as_ref().filter(|w| w.len() != samples.len()) {
            return Err(format!(
                "histogram[{i}].weights length ({}) != samples length ({})",
                weights.len(),
                samples.len()
            ));
        }
        let edges = match self.given_edges(item)? {
            Some(edges) => edges,
            None => {
                let defaults = self.with_defaults(item);
                let bins = defaults.field("bins").and_then(Value::as_u64);
                let bins = bins.unwrap_or(20).clamp(1, 2000) as usize;
                let (lo, hi) = self
                    .sample_range
                    .or_else(|| sample_range(samples, self.meta.log_x))
                    .ok_or("samples contain no finite values in range")?;
                let log = log_bins(&defaults, "bin_scale").unwrap_or(self.meta.log_x && lo > 0.0);
                make_edges(lo, hi, bins, log, "binning")?
            }
        };

        let clamp = clamps_flow(self.root);
        let mut values = vec![0.0; edges.len() - 1];
        let mut squares = values.clone();
        let mut moments = Moments::default();
        for (i, &x) in samples.iter().enumerate() {
            let w = weights.as_ref().map_or(1.0, |weights| weights[i]);
            if let Some(bin) = find_bin(&edges, x, clamp) {
                values[bin] += w;
                squares[bin] += w * w;
                moments.add(x, w);
            }
        }
        let errors = if mode == ErrorMode::Sqrt {
            let errors: Vec<f64> = squares.into_iter().map(f64::sqrt).collect();
            Some((errors.clone(), errors))
        } else {
            mode.errors(&values)
        };
        Ok(Contents {
            edges,
            values,
            errors,
            stats: moments.stats(),
        })
    }

    fn read_values(&self, i: usize, item: &Value, mode: ErrorMode) -> Result<Contents, String> {
        let values = json_f64_vec(item, "values")?;
        let n = values.len();
        if n == 0 {
            return Err(format!("histogram[{i}].values cannot be empty"));
        }
        let edges = match self.given_edges(item)? {
            Some(edges) => edges,
            None => {
                let (lo, hi) = self.meta.x_range.unwrap_or((0.0, n as f64));
                let log = log_bins(&self.with_defaults(item), "bin_scale") == Some(true);
                make_edges(lo, hi, n, log, "binning")?
            }
        };
        if edges.len() != n + 1 {
            return Err(format!(
                "histogram[{i}] has {n} values but {} edges (expected {} edges)",
                edges.len(),
                n + 1
            ));
        }
        let errors = json_opt_f64_vec(item, "errors")?;
        let errors_lo = json_opt_f64_vec(item, "errors_lo")?;
        let errors_hi = json_opt_f64_vec(item, "errors_hi")?;
        let errors = match (errors, errors_lo, errors_hi) {
            (Some(errors), _, _) if errors.len() != n => {
                return Err(format!("histogram[{i}].errors length mismatch"));
            }
            (Some(errors), _, _) => Some((errors.clone(), errors)),
            (None, Some(low), Some(high)) if low.len() != n || high.len() != n => {
                return Err(format!(
                    "histogram[{i}] errors_lo/errors_hi length mismatch"
                ));
            }
            (None, Some(low), Some(high)) => Some((low, high)),
            (None, None, None) => mode.errors(&values),
            _ => None,
        };
        let mut moments = Moments::default();
        for (bin, &v) in edges.windows(2).zip(&values) {
            if v > 0.0 {
                moments.add(0.5 * (bin[0] + bin[1]), v);
            }
        }
        Ok(Contents {
            edges,
            values,
            errors,
            stats: moments.stats(),
        })
    }
}

/// Returns `true` if two histograms share matching bin edges (within rounding tolerance) and can be stacked.
fn same_edges(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| (a - b).abs() <= 1e-9 * (1.0 + b.abs()))
}

impl HistSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v = json::parse(text)?;
        let normalize = NormMode::parse(&v);
        let default_y = match normalize {
            NormMode::Unit => "Normalized events",
            NormMode::Density => "Probability density",
            NormMode::Width => "Events / unit x",
            NormMode::Peak => "Normalized (peak = 1)",
            NormMode::None => "Events",
        };
        let meta = Meta::from_json(&v, "x", default_y, false);
        let theme = meta.theme;

        // When no `histograms` list is given, treat the root object itself as a single histogram.
        let items = match v.first_of(&["histograms", "series"]) {
            Some(Value::Array(items)) => items.as_slice(),
            _ => std::slice::from_ref(&v),
        };
        if items.is_empty() {
            return Err("\"histograms\" cannot be empty".into());
        }
        let mut sample_range = meta.x_range;
        if sample_range.is_none() && items.len() > 1 && v.get("edges").is_none() {
            let samples = items
                .iter()
                .filter_map(|item| item.first_of(&["samples", "data"])?.as_array())
                .flatten()
                .filter_map(Value::as_f64);
            sample_range = extent(samples, meta.log_x).filter(|(lo, hi)| hi > lo);
        }
        let reader = Reader {
            root: &v,
            meta: &meta,
            single: items.len() == 1,
            stacked: v.bool_at("stacked").unwrap_or(false),
            sample_range,
        };
        let series = items
            .iter()
            .enumerate()
            .map(|(i, item)| reader.series(i, item))
            .collect::<Result<Vec<_>, _>>()?;

        let stacked = reader.stacked;
        let mut groups: HashMap<&str, &[f64]> = HashMap::new();
        for (i, s) in series.iter().enumerate().filter(|(_, s)| s.stacked) {
            let edges = groups.entry(s.group()).or_insert(&s.edges);
            if !same_edges(&s.edges, edges) {
                return Err(format!(
                    "stacked histograms must share identical bin edges (mismatch at index {i})"
                ));
            }
        }

        Ok(HistSpec {
            series,
            stacked,
            normalize,
            cumulative: CumulativeMode::parse(&v),
            stats_box: v.bool_at("stats_box").unwrap_or(false),
            legend_pos: LegendPos::parse(v.str_at("legend_pos"), LegendPos::TopRight),
            vlines: RefLine::parse_list(&v, "vlines", "x", theme)?,
            hlines: RefLine::parse_list(&v, "hlines", "y", theme)?,
            meta,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        files::read(path, Self::from_json)
    }

    /// Computes final per-bin geometry for every series after accumulation, normalization, and stacking.
    fn bins(&self) -> Vec<Vec<Bin>> {
        let mut stacks: HashMap<&str, Vec<f64>> = HashMap::new();
        self.series
            .iter()
            .map(|s| {
                let mut bins = s.bins();
                s.accumulate(&mut bins, self.cumulative);
                s.normalize(&mut bins, self.normalize);
                if s.stacked {
                    let stack = stacks
                        .entry(s.group())
                        .or_insert_with(|| vec![0.0; bins.len()]);
                    for (bin, height) in bins.iter_mut().zip(stack) {
                        bin.base = *height;
                        *height += bin.value.max(0.0);
                        bin.top = *height;
                    }
                } else {
                    for bin in &mut bins {
                        bin.top = bin.value;
                    }
                }
                bins
            })
            .collect()
    }

    fn x_range(&self) -> Result<(f64, f64), String> {
        if let Some(range) = given_range("x", self.meta.x_range, self.meta.log_x)? {
            return Ok(range);
        }
        let edges = self.series.iter().flat_map(|s| s.edges.iter().copied());
        extent(edges, self.meta.log_x)
            .filter(|(lo, hi)| hi > lo)
            .ok_or("cannot determine valid x range (check positive edges for log_x)".into())
    }

    /// Computes the y-axis range covering all bins and error bars with headroom for header and legend.
    fn y_range(&self, bins: &[Vec<Bin>]) -> Result<(f64, f64), String> {
        if let Some(range) = given_range("y", self.meta.y_range, self.meta.log_y)? {
            return Ok(range);
        }
        let mut highest = f64::NEG_INFINITY;
        let (mut lowest, mut lowest_positive) = (f64::INFINITY, f64::INFINITY);
        for bin in bins.iter().flatten().filter(|bin| bin.top.is_finite()) {
            let below = bin.top - bin.err_lo.unwrap_or(0.0);
            highest = highest.max(bin.top + bin.err_hi.unwrap_or(0.0));
            lowest = lowest.min(below);
            if bin.top > 0.0 {
                lowest_positive = lowest_positive.min(below.max(bin.top * 0.5));
            }
            if bin.value > 0.0 {
                lowest_positive = lowest_positive.min(bin.value);
            }
        }
        if !highest.is_finite() || highest <= 0.0 {
            highest = 1.0;
        }
        // Headroom multipliers: (linear_scale, log_scale).
        let room = if self.meta.theme.label_loc.is_inside() {
            (1.46, 40.0)
        } else if self.stats_box || self.series.iter().any(|s| !s.label.is_empty()) {
            (1.32, 18.0)
        } else {
            (1.18, 8.0)
        };
        Ok(if self.meta.log_y {
            let low = log_axis_start(lowest_positive, highest);
            (low, (highest * room.1).max(low * 10.0))
        } else {
            let low = if lowest < 0.0 { lowest * 1.12 } else { 0.0 };
            (low, highest * room.0)
        })
    }
}

/// One prepared histogram bin in data coordinates.
struct Bin {
    left: f64,
    right: f64,
    /// Unstacked bin content for this series alone.
    value: f64,
    base: f64,
    top: f64,
    err_lo: Option<f64>,
    err_hi: Option<f64>,
}

impl Bin {
    /// Returns `(left_px, right_px)` bin edges in canvas pixels.
    fn sides(&self, s: &Sheet) -> (f64, f64) {
        (s.edge_x(self.left), s.edge_x(self.right))
    }

    fn middle(&self, s: &Sheet) -> f64 {
        0.5 * (s.edge_x(self.left) + s.edge_x(self.right))
    }

    /// Scales the bin content and its uncertainties together.
    fn heights(&mut self) -> impl Iterator<Item = &mut f64> {
        let errors = self.err_lo.iter_mut().chain(&mut self.err_hi);
        std::iter::once(&mut self.value).chain(errors)
    }
}

impl HistSeries {
    /// Returns the stack group name (empty string for the default stack).
    fn group(&self) -> &str {
        self.stack_group.as_deref().unwrap_or_default()
    }

    fn bins(&self) -> Vec<Bin> {
        let error = |errors: &Option<Vec<f64>>, i: usize| errors.as_ref()?.get(i).copied();
        self.edges
            .windows(2)
            .zip(&self.values)
            .enumerate()
            .map(|(i, (edges, &value))| Bin {
                left: edges[0],
                right: edges[1],
                value,
                base: 0.0,
                top: 0.0,
                err_lo: error(&self.err_lo, i),
                err_hi: error(&self.err_hi, i),
            })
            .collect()
    }

    /// Replaces each bin with the cumulative sum up to that bin.
    fn accumulate(&self, bins: &mut [Bin], mode: CumulativeMode) {
        if mode == CumulativeMode::None {
            return;
        }
        if mode == CumulativeMode::Reverse {
            bins.reverse();
        }
        let (mut sum, mut squares_lo, mut squares_hi) = (0.0, 0.0, 0.0);
        for bin in &mut *bins {
            sum += bin.value;
            bin.value = sum;
            for (error, squares) in [
                (&mut bin.err_lo, &mut squares_lo),
                (&mut bin.err_hi, &mut squares_hi),
            ] {
                if let Some(error) = error {
                    *squares += *error * *error;
                    *error = f64::sqrt(*squares);
                }
            }
        }
        if mode == CumulativeMode::Reverse {
            bins.reverse();
        }
    }

    fn normalize(&self, bins: &mut [Bin], mode: NormMode) {
        let finite = bins.iter().map(|bin| bin.value).filter(|v| v.is_finite());
        let total = match mode {
            NormMode::None => return,
            NormMode::Width => 1.0,
            NormMode::Peak => finite.fold(0.0, f64::max),
            NormMode::Unit | NormMode::Density => finite.sum(),
        };
        if total <= 0.0 {
            return;
        }
        for bin in bins {
            let width = (bin.right - bin.left).max(1e-300);
            for height in bin.heights() {
                match mode {
                    // Normalize to unit area (matching numpy.histogram(..., density=True)).
                    NormMode::Density => *height /= total * width,
                    NormMode::Width => *height /= width,
                    _ => *height *= 1.0 / total,
                }
            }
        }
    }

    fn filled(&self) -> bool {
        self.fill_alpha.is_some_and(|alpha| alpha > 0.0)
    }

    /// Returns `true` when uncertainties render as a shaded or hatched band.
    fn has_error_band(&self) -> bool {
        self.err_lo.is_some() && matches!(self.error_style, ErrorStyle::Band | ErrorStyle::Hatch)
    }

    fn marker_look(&self, style: i32, meta: &Meta) -> Marker {
        Marker {
            style,
            size: self.marker_size,
            color: self.color,
            edge: self.marker_edge_color,
            clip: self.clip_markers.unwrap_or(meta.clip_markers),
        }
    }

    fn draw(&self, s: &mut Sheet, bins: &[Bin]) {
        match self.draw {
            DrawMode::Step | DrawMode::StepFilled | DrawMode::Bar => self.draw_bodies(s, bins),
            DrawMode::Line => self.draw_area(s, bins),
            DrawMode::Points | DrawMode::None => {}
        }
        // Ensure hatched uncertainty bands remain clearly visible over solid filled bins.
        let hatch_on_fill = self.error_style == ErrorStyle::Hatch
            && matches!(self.draw, DrawMode::StepFilled | DrawMode::Bar)
            && self.filled();
        let error_color = self.error_color.unwrap_or(if hatch_on_fill {
            Color(0.2, 0.2, 0.2)
        } else {
            self.color
        });
        let shows_errors = !self.stacked || self.explicit_error_style;
        if shows_errors && self.has_error_band() {
            self.draw_error_band(s, bins, error_color);
        }
        match self.draw {
            DrawMode::Step | DrawMode::StepFilled => {
                self.draw_steps(s, bins);
                self.draw_markers(s, bins);
            }
            DrawMode::Line => {
                self.draw_line(s, bins);
                self.draw_markers(s, bins);
            }
            DrawMode::Points => return self.draw_points(s, bins, error_color),
            DrawMode::Bar | DrawMode::None => {}
        }
        if shows_errors && self.error_style == ErrorStyle::Bars {
            let pen = Stroke::solid(error_color, 1.5 * s.canvas.line_unit());
            for bin in bins {
                draw_error_bar(s, bin, &pen, 0.6);
            }
        }
    }

    /// Draws filled, hatched, and (for bar mode) outlined bin rectangles.
    fn draw_bodies(&self, s: &mut Sheet, bins: &[Bin]) {
        let bar = self.draw == DrawMode::Bar;
        let alpha = self.fill_alpha.unwrap_or(if bar { 0.75 } else { 0.0 });
        let outline = (bar && !self.style.is_none())
            .then(|| self.style.stroke(&s.canvas, self.color, self.line_width));
        let weight = if bar {
            0.85
        } else if alpha > 0.0 || !self.hatch.is_none() {
            0.65
        } else {
            // Prefer empty space over the interior of an unfilled histogram peak during legend placement.
            0.18
        };
        let floor = s.floor();
        for bin in bins {
            let (low, high) = (bin.base.max(floor), bin.top.max(floor));
            if high <= low {
                continue;
            }
            let (mut x0, mut x1) = bin.sides(s);
            if bar {
                let width = x1 - x0;
                let gap = 0.5 * (width - width * self.bar_width);
                (x0, x1) = (x0 + gap, x1 - gap);
            }
            let (y0, y1) = (s.edge_y(high), s.edge_y(low));
            if alpha > 0.0 {
                s.canvas.root_box(x0, y0, x1, y1, self.fill_color, alpha);
            }
            if !self.hatch.is_none() {
                draw_hatch_rect(
                    &mut s.canvas,
                    x0,
                    y0,
                    x1,
                    y1,
                    self.color,
                    self.hatch,
                    9.0,
                    0.75,
                );
            }
            if let Some(pen) = &outline {
                s.canvas.rect(x0, y0, x1 - x0, y1 - y0, None, Some(pen));
            }
            s.obstacles.push_rect(x0, y0, x1, y1, weight);
        }
    }

    /// Fills the area between the step outline and the baseline.
    fn draw_area(&self, s: &mut Sheet, bins: &[Bin]) {
        let (Some(first), Some(last), true) = (bins.first(), bins.last(), self.filled()) else {
            return;
        };
        let bottom = s.edge_y(s.floor());
        let mut area: Vec<_> = bins
            .iter()
            .map(|b| (b.middle(s), s.edge_y(b.top)))
            .collect();
        area.extend([(last.middle(s), bottom), (first.middle(s), bottom)]);
        let alpha = self.fill_alpha.unwrap_or(0.0);
        s.canvas.fill_alpha(&area, self.fill_color, alpha);
    }

    fn draw_error_band(&self, s: &mut Sheet, bins: &[Bin], color: Color) {
        let floor = s.floor();
        for bin in bins {
            let (Some(err_lo), Some(err_hi)) = (bin.err_lo, bin.err_hi) else {
                continue;
            };
            let low = (bin.top - err_lo).max(floor);
            let high = (bin.top + err_hi).max(floor);
            if high > low {
                let (x0, x1) = bin.sides(s);
                let (y0, y1) = (s.edge_y(high), s.edge_y(low));
                if self.error_style == ErrorStyle::Band {
                    s.canvas.root_box(x0, y0, x1, y1, color, 0.22);
                } else {
                    let hatch = self.error_hatch;
                    draw_hatch_rect(&mut s.canvas, x0, y0, x1, y1, color, hatch, 8.0, 0.78);
                }
                s.obstacles.push_rect(x0, y0, x1, y1, 0.7);
            }
        }
    }

    fn draw_steps(&self, s: &mut Sheet, bins: &[Bin]) {
        if self.style.is_none() {
            return;
        }
        let mut outline = Vec::with_capacity(2 * bins.len() + 2);
        for bin in bins {
            let ((x0, x1), y) = (bin.sides(s), s.edge_y(bin.top));
            outline.extend([(x0, y), (x1, y)]);
        }
        if self.draw == DrawMode::StepFilled && !self.stacked {
            // Drop the step outline down to the axis baseline at both ends.
            if let (Some(&(left, _)), Some(&(right, _))) = (outline.first(), outline.last()) {
                let bottom = s.edge_y(s.floor());
                outline.insert(0, (left, bottom));
                outline.push((right, bottom));
            }
        }
        s.curve(outline, (self.color, self.line_width, self.style), 1.0);
    }

    /// Draws the step outline tracing bin tops.
    fn draw_line(&self, s: &mut Sheet, bins: &[Bin]) {
        let shown = bins.iter().filter(|bin| s.shows(bin.top));
        let points: Vec<_> = shown
            .map(|bin| (bin.middle(s), s.edge_y(bin.top)))
            .collect();
        if self.style.is_none() {
            s.obstacles.push_polyline(points, 1.0);
        } else {
            s.curve(points, (self.color, self.line_width, self.style), 1.0);
        }
    }

    fn draw_markers(&self, s: &mut Sheet, bins: &[Bin]) {
        if let Some(marker) = self.marker {
            let look = self.marker_look(marker, s.meta);
            for bin in bins {
                if s.shows(bin.top) {
                    draw_marker(s, bin, look);
                }
            }
        }
    }

    fn draw_points(&self, s: &mut Sheet, bins: &[Bin], error_color: Color) {
        let look = self.marker_look(self.marker.unwrap_or(20), s.meta);
        let width = (self.line_width * 0.78).max(1.2);
        let pen = Stroke::solid(error_color, width * s.canvas.line_unit());
        for bin in bins {
            let shown = s.shows(bin.top);
            if shown && self.x_err {
                let ((x0, x1), y) = (bin.sides(s), s.edge_y(bin.top));
                s.canvas.line(x0, y, x1, y, &pen);
            }
            if self.error_style == ErrorStyle::Bars {
                draw_error_bar(s, bin, &pen, 0.7);
            }
            if shown {
                draw_marker(s, bin, look);
            }
        }
        if !self.style.is_none() {
            self.draw_line(s, bins);
        }
    }

    fn legend_item(&self) -> RichLegendItem {
        let fill = Some(self.fill_color).zip(self.fill_alpha.filter(|_| self.filled()));
        let body = matches!(self.draw, DrawMode::StepFilled | DrawMode::Bar);
        let only_band = match self.draw {
            DrawMode::None => true,
            DrawMode::StepFilled | DrawMode::Bar => fill.is_none() && self.hatch.is_none(),
            DrawMode::Step | DrawMode::Line => fill.is_none() && self.style.is_none(),
            DrawMode::Points => false,
        };
        let error_color = self.error_color.unwrap_or(self.color);
        let mut item = RichLegendItem {
            marker: self
                .marker
                .map(|marker| (marker, self.marker_size.min(1.1), self.color)),
            marker_edge: self.marker_edge_color,
            ..RichLegendItem::text(&self.label)
        };
        if only_band && self.has_error_band() {
            let (alpha, border) = if self.error_style == ErrorStyle::Hatch {
                (0.28, LineStyle::Solid)
            } else {
                (0.25, LineStyle::Dashed)
            };
            item.fill = Some((error_color, alpha));
            item.band_lines = Some((error_color, 1.2, border));
        } else if body {
            item.fill = fill.or((!self.hatch.is_none()).then_some((self.color, 0.25)));
        } else {
            item.fill = fill.or(self.has_error_band().then_some((error_color, 0.22)));
            item.line =
                (!self.style.is_none()).then_some((self.color, self.line_width, self.style));
        }
        item
    }
}

fn draw_marker(s: &mut Sheet, bin: &Bin, look: Marker) {
    let (x, y) = (bin.middle(s), s.edge_y(bin.top));
    s.obstacles.push_point(x, y, 1.0);
    let at = (0.5 * (bin.left + bin.right), bin.top);
    s.marker_at((x, y), on_frame(&s.frame, at), look);
}

/// Draws the vertical error bar for one bin (empty bins on log-y still show their upward error from the frame bottom).
fn draw_error_bar(s: &mut Sheet, bin: &Bin, pen: &Stroke, weight: f64) {
    let (y0, y1) = match (bin.err_lo, bin.err_hi) {
        (_, Some(err_hi)) if !s.shows(bin.top) => {
            let high = bin.top + err_hi.max(0.0);
            if !high.is_finite() || high <= s.frame.ymin {
                return;
            }
            (s.frame.bottom, s.edge_y(high))
        }
        (Some(err_lo), Some(err_hi)) => (
            s.y_above_floor(bin.top - err_lo),
            s.y_above_floor(bin.top + err_hi),
        ),
        _ => return,
    };
    let x = bin.middle(s);
    s.canvas.line(x, y0, x, y1, pen);
    s.obstacles.push_segment((x, y0), (x, y1), weight);
}

/// Draws the statistics box (entries, mean, std dev) in the upper-right frame corner.
fn draw_stats_box(s: &mut Sheet, stats: HistStats, top: f64) {
    const TEXT_SIZE: f64 = 0.028;
    let rows = [
        ("Entries", format_g(stats.entries, 5)),
        ("Mean", format_g(stats.mean, 4)),
        ("Std Dev", format_g(stats.std_dev, 4)),
    ];
    let (pad, font) = (s.pad, s.meta.theme.font);
    let widest = |texts: [&str; 3]| {
        texts
            .iter()
            .map(|text| {
                Latex::new(text, 0.0, 0.0, TEXT_SIZE, font, 12)
                    .size(&pad)
                    .width
            })
            .fold(0.0, f64::max)
    };
    let names = widest([rows[0].0, rows[1].0, rows[2].0]);
    let values = widest([&rows[0].1, &rows[1].1, &rows[2].1]);
    let (pad_x, pad_y) = (12.0, 8.0);
    let row_height = (TEXT_SIZE * pad.height * 1.45).max(22.0);
    let width = pad_x + names + 22.0 + values + pad_x;
    let height = 2.0 * pad_y + rows.len() as f64 * row_height;
    let right = s.frame.x1 - 18.0;
    let left = right - width;
    let border = Stroke::solid(Color(0.55, 0.55, 0.55), s.canvas.line_unit());
    s.canvas
        .rect(left, top, width, height, Some(Color::WHITE), Some(&border));
    for (i, (name, value)) in rows.iter().enumerate() {
        let y = pix(top + pad_y + (i as f64 + 0.5) * row_height);
        Latex::new(name, pix(left + pad_x), y, TEXT_SIZE, font, 12).draw(&mut s.canvas, &pad);
        Latex::new(value, pix(right - pad_x), y, TEXT_SIZE, font, 32).draw(&mut s.canvas, &pad);
    }
}

/// Render a generic 1D histogram figure (single, overlaid, or stacked).
pub fn draw(spec: &HistSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let bins = spec.bins();
    let x_range = spec.x_range()?;
    let y_range = spec.y_range(&bins)?;
    let margins = Margins {
        left: 0.14,
        right: 0.045,
        bottom: 0.135,
        top: if title_tops_header(meta) { 0.14 } else { 0.085 },
    };
    let mut s = Sheet::new(meta, (W, H), margins, x_range, y_range);
    s.axes(true, meta.grid);
    s.begin_clip();
    s.ref_lines(&spec.vlines, &spec.hlines);
    for (series, mut bins) in spec.series.iter().zip(bins) {
        bins.retain(|bin| !meta.log_x || bin.right > 0.0);
        series.draw(&mut s, &bins);
    }
    s.finish_frame();
    let header_bottom = s.header();
    s.title();
    let labelled = spec.series.iter().filter(|s| !s.label.is_empty());
    let items: Vec<RichLegendItem> = labelled.map(HistSeries::legend_item).collect();
    let placed = s.legend(header_bottom, spec.legend_pos, &items, 0.031, 18.0);
    if spec.stats_box {
        let top = match placed {
            Some((LegendPos::TopRight, legend)) => legend.3 + 10.0,
            _ if meta.theme.label_loc.is_inside_right() => header_bottom + 6.0,
            _ => s.frame.top + 16.0,
        };
        draw_stats_box(&mut s, spec.series[0].stats, top);
    }
    Ok(s.canvas)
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
