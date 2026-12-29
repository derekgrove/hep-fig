//! UHI 1.2.1 histogram inputs via [`hep_hist`] (gated behind the `uhi` feature).
//!
//! Reads 1D and 2D [`hep_hist::Histogram`]s from:
//! - UHI JSON files ([`load_json`], [`load_json_one`], via [`hep_hist::json::read_any_file`] and
//!   [`hep_hist::json::JsonFile`]), supporting both single-histogram and named-dictionary layouts;
//! - UHI ZIP archives ([`load_zip`], [`load_zip_one`], [`load_zip_selected`], [`zip_names`], via
//!   [`hep_hist::zip::ZipReader`]), supporting stored and Deflate compression, dense and sparse
//!   storages, and selective key lookup without decoding sibling histograms;
//! - Format 1.0 UHI-in-RNTuple ROOT files ([`load_rntuples`], [`load_rntuple_one`],
//!   [`load_rntuples_selected`], via [`hep_hist::root::read_rntuples`] and
//!   [`hep_hist::root::read_rntuple`]).
//!
//! Extracted histograms ([`UhiHist1D`], [`UhiHist2D`], [`UhiHist`]) map `edges()`,
//! `values(false)`, `variances(false)`, `categories_str()`, `name()`, and `label()` directly
//! into `hep-fig`'s [`crate::shapes`] fit-yield structures and [`crate::scene`] declarative
//! plotting specifications.

use std::collections::BTreeMap;
use std::io::{Read, Seek};
use std::path::Path;

use hep_hist::json::JsonFile;
use hep_hist::zip::ZipReader;
use hep_hist::{Axis as HistAxis, Histogram as Hist, StorageType};
use hep_root::{LocalFile, RootFile};

use crate::files::{extension, in_file};
use crate::plots::cmap::RasterMode;
use crate::plots::{resolve_color, Experiment, LegendPlacement, LineStyle, Theme, PALETTE};
use crate::render::Color;
use crate::scene::spec::{
    AxisSpec, ColorbarSpec, DataErrorMode, FigureSpec, HistDraw, HistErrorStyle, Layer, LayerKind,
    LayoutKind, LayoutSpec, PanelGridSpec, PanelLegendSpec, PanelSpec, StackSeriesSpec,
    StackUncertaintySpec, XErrSpec, YAxisRef,
};
use crate::shapes::{fit_name, garwood, Channel, Data, Fit, Shapes, Yield};

fn non_empty_owned(s: Option<&str>) -> Option<String> {
    s.filter(|v| !v.is_empty()).map(str::to_string)
}

fn is_generic_root_axis_name(name: &str) -> bool {
    matches!(name, "xaxis" | "yaxis" | "zaxis")
}

/// Selects the name for a single-histogram file: the histogram's own name, or the file stem.
fn fallback_single_key(h: &Hist, path: Option<&Path>) -> String {
    let stem = path.and_then(Path::file_stem).and_then(|s| s.to_str());
    non_empty_owned(h.name())
        .or_else(|| non_empty_owned(stem))
        .unwrap_or_else(|| "histogram".into())
}

fn format_key_list(keys: &[String]) -> String {
    const LIMIT: usize = 12;
    match keys.len() {
        0 => "(none)".into(),
        1..=LIMIT => keys.join(", "),
        n => format!("{}, ... ({n} total)", keys[..LIMIT].join(", ")),
    }
}

fn palette_color(index: usize) -> Color {
    let hex = PALETTE[index % PALETTE.len()];
    resolve_color(hex, None).unwrap_or(Color::BLACK)
}

fn default_theme() -> Theme {
    Theme::for_experiment(Experiment::None, None, None, None, None)
}

fn is_data_process(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower == "data" || lower == "data_obs"
}

// ---------------------------------------------------------------------------
// File & stream loaders: UHI JSON, UHI ZIP, and Format 1.0 UHI-in-RNTuple
// ---------------------------------------------------------------------------

/// Return `true` when `text` looks like a UHI JSON document (either a single histogram with
/// top-level `"uhi_schema"` or a non-empty dictionary whose entries carry `"uhi_schema"`).
pub fn is_uhi_json(text: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(text) else {
        // Python's `json` may emit `NaN` / `Infinity` tokens rejected by strict JSON; fall back
        // to `hep_hist`'s own parser which accepts non-finite literals.
        return hep_hist::json::read_str(text).is_ok();
    };
    let Some(obj) = val.as_object() else {
        return false;
    };
    if obj.contains_key("uhi_schema") {
        return true;
    }
    if obj.is_empty() || obj.contains_key("bins") {
        return false;
    }
    obj.values()
        .all(|v| v.as_object().is_some_and(|m| m.contains_key("uhi_schema")))
}

/// Return `true` when `path` is readable UTF-8 text matching [`is_uhi_json`].
pub(crate) fn is_uhi_json_file(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| is_uhi_json(&text))
}

fn all_of_json(file: JsonFile, path: Option<&Path>) -> BTreeMap<String, Hist> {
    match file {
        JsonFile::Single(h) => BTreeMap::from([(fallback_single_key(&h, path), h)]),
        JsonFile::Named(map) => map,
    }
}

/// Read all histograms from a UHI JSON string (single-histogram or named-dictionary form).
pub fn load_json_str(text: &str) -> Result<BTreeMap<String, Hist>, String> {
    let file = hep_hist::json::read_str(text).map_err(|e| e.to_string())?;
    Ok(all_of_json(file, None))
}

/// Read all histograms from a UHI JSON file (`Single` or `Named`) via
/// [`hep_hist::json::read_any_file`].
pub fn load_json(path: &Path) -> Result<BTreeMap<String, Hist>, String> {
    let file = hep_hist::json::read_any_file(path).map_err(|e| in_file(path, e))?;
    Ok(all_of_json(file, Some(path)))
}

/// Read one histogram from a UHI JSON file.
///
/// - For a [`JsonFile::Single`] file, `key` may be `None` or match the histogram's metadata
///   `name` or file stem.
/// - For a [`JsonFile::Named`] file, `key` selects the named entry (or may be `None` when the
///   file holds exactly one histogram).
pub fn load_json_one(path: &Path, key: Option<&str>) -> Result<(String, Hist), String> {
    match hep_hist::json::read_any_file(path).map_err(|e| in_file(path, e))? {
        JsonFile::Single(h) => {
            let name = fallback_single_key(&h, Some(path));
            match key {
                Some(key) if key != name && h.name() != Some(key) => Err(in_file(
                    path,
                    format!("single-histogram UHI JSON is named {name:?}, not {key:?}"),
                )),
                _ => Ok((name, h)),
            }
        }
        JsonFile::Named(map) => select_from_map(map, key).map_err(|e| in_file(path, e)),
    }
}

/// Read one histogram from a UHI ZIP archive without decoding the others.
fn read_zipped<R: Read + Seek>(reader: &mut ZipReader<R>, key: &str) -> Result<Hist, String> {
    if !reader.contains(key) {
        let names = format_key_list(reader.names());
        return Err(format!(
            "no histogram {key:?} in UHI zip archive (available: {names})"
        ));
    }
    reader.read(key).map_err(|e| e.to_string())
}

/// List validated histogram names in a UHI ZIP archive without decompressing any payloads.
pub fn zip_names(path: &Path) -> Result<Vec<String>, String> {
    let reader = ZipReader::open(path).map_err(|e| in_file(path, e))?;
    Ok(reader.names().to_vec())
}

/// Read every histogram from a UHI ZIP archive (stored or Deflate, dense or sparse) via
/// [`hep_hist::zip::ZipReader`].
pub fn load_zip(path: &Path) -> Result<BTreeMap<String, Hist>, String> {
    let mut reader = ZipReader::open(path).map_err(|e| in_file(path, e))?;
    reader.read_all().map_err(|e| in_file(path, e))
}

/// Read every histogram from an in-memory or seekable UHI ZIP reader.
pub fn load_zip_reader<R: Read + Seek>(reader: R) -> Result<BTreeMap<String, Hist>, String> {
    let mut reader = ZipReader::new(reader).map_err(|e| e.to_string())?;
    reader.read_all().map_err(|e| e.to_string())
}

/// Selectively read a single named histogram from a UHI ZIP archive without decoding siblings.
pub fn load_zip_one(path: &Path, key: &str) -> Result<Hist, String> {
    let mut reader = ZipReader::open(path).map_err(|e| in_file(path, e))?;
    read_zipped(&mut reader, key).map_err(|e| in_file(path, e))
}

/// Selectively read a single named histogram from a seekable UHI ZIP reader without decoding
/// siblings.
pub fn load_zip_reader_one<R: Read + Seek>(reader: R, key: &str) -> Result<Hist, String> {
    let mut reader = ZipReader::new(reader).map_err(|e| e.to_string())?;
    read_zipped(&mut reader, key)
}

/// Selectively read a specific subset of histograms from a UHI ZIP archive without decoding
/// unrequested entries.
pub fn load_zip_selected(path: &Path, keys: &[&str]) -> Result<BTreeMap<String, Hist>, String> {
    let mut reader = ZipReader::open(path).map_err(|e| in_file(path, e))?;
    let read = |key: &&str| Ok((key.to_string(), read_zipped(&mut reader, key)?));
    let histograms: Result<_, String> = keys.iter().map(read).collect();
    histograms.map_err(|e| in_file(path, e))
}

fn open_root(path: &Path) -> Result<RootFile<LocalFile>, String> {
    let file = LocalFile::open(path).and_then(RootFile::open);
    file.map_err(|e| in_file(path, e))
}

/// Discover and read every Format 1.0 UHI-in-RNTuple histogram in a `.root` file via
/// [`hep_hist::root::read_rntuples`].
pub fn load_rntuples(path: &Path) -> Result<BTreeMap<String, Hist>, String> {
    hep_hist::root::read_rntuples(&open_root(path)?).map_err(|e| in_file(path, e))
}

/// Selectively read a single Format 1.0 UHI-in-RNTuple histogram at `key` (e.g. `"h"` or
/// `"dir/h"`) from a `.root` file without reading sibling RNTuples.
pub fn load_rntuple_one(path: &Path, key: &str) -> Result<Hist, String> {
    hep_hist::root::read_rntuple(&open_root(path)?, key).map_err(|e| in_file(path, e))
}

/// Selectively read multiple Format 1.0 UHI-in-RNTuple histograms from a `.root` file.
pub fn load_rntuples_selected(
    path: &Path,
    keys: &[&str],
) -> Result<BTreeMap<String, Hist>, String> {
    let file = open_root(path)?;
    let read = |key: &&str| {
        let histogram = hep_hist::root::read_rntuple(&file, key);
        let histogram = histogram.map_err(|e| in_file(path, e))?;
        Ok((key.to_string(), histogram))
    };
    keys.iter().map(read).collect()
}

/// Looks up the histogram named `key`, or returns the sole histogram when `key` is `None`.
fn select_from_map(
    mut map: BTreeMap<String, Hist>,
    key: Option<&str>,
) -> Result<(String, Hist), String> {
    let count = map.len();
    let found = match key {
        Some(key) => map.remove_entry(key),
        None if count == 1 => map.pop_first(),
        None => None,
    };
    found.ok_or_else(|| {
        let names = format_key_list(&map.into_keys().collect::<Vec<_>>());
        match key {
            Some(key) => format!("no histogram {key:?} (available: {names})"),
            None => format!("expected a histogram key (file has {count} histograms: {names})"),
        }
    })
}

fn unsupported<T>(path: &Path) -> Result<T, String> {
    let extension = extension(path);
    Err(in_file(
        path,
        format!("unsupported UHI file extension '.{extension}' (expected .json, .zip, or .root)"),
    ))
}

/// List histogram names stored in a UHI `.json`, `.zip`, or `.root` (UHI-in-RNTuple) file.
///
/// For `.zip` archives this inspects only the central directory without decompressing entries.
pub fn list_names(path: &Path) -> Result<Vec<String>, String> {
    match extension(path).as_str() {
        "zip" => zip_names(path),
        _ => Ok(load_all(path)?.into_keys().collect()),
    }
}

/// Read every UHI histogram from a `.json`, `.zip`, or `.root` (UHI-in-RNTuple) file.
pub fn load_all(path: &Path) -> Result<BTreeMap<String, Hist>, String> {
    match extension(path).as_str() {
        "json" => load_json(path),
        "zip" => load_zip(path),
        "root" => load_rntuples(path),
        _ => unsupported(path),
    }
}

/// Read one UHI histogram from a `.json`, `.zip`, or `.root` (UHI-in-RNTuple) file.
///
/// For `.zip` and `.root` files, supplying `Some(key)` performs selective lookup without decoding
/// sibling histograms.
pub fn load_one(path: &Path, key: Option<&str>) -> Result<(String, Hist), String> {
    match (extension(path).as_str(), key) {
        ("json", _) => load_json_one(path, key),
        ("zip", Some(key)) => Ok((key.into(), load_zip_one(path, key)?)),
        ("zip", None) => match zip_names(path)?.as_slice() {
            [name] => Ok((name.clone(), load_zip_one(path, name)?)),
            names => {
                let (count, names) = (names.len(), format_key_list(names));
                Err(in_file(
                    path,
                    format!("expected a histogram key (UHI zip has {count} histograms: {names})"),
                ))
            }
        },
        ("root", Some(key)) => Ok((key.into(), load_rntuple_one(path, key)?)),
        ("root", None) => select_from_map(load_rntuples(path)?, None).map_err(|e| in_file(path, e)),
        _ => unsupported(path),
    }
}

/// Selectively read multiple named UHI histograms from a `.json`, `.zip`, or `.root` file.
pub fn load_selected(path: &Path, keys: &[&str]) -> Result<BTreeMap<String, Hist>, String> {
    match extension(path).as_str() {
        "zip" => load_zip_selected(path, keys),
        "root" => load_rntuples_selected(path, keys),
        "json" => {
            let mut all = load_json(path)?;
            let take = |key: &&str| {
                all.remove_entry(*key).ok_or_else(|| {
                    let names = format_key_list(&all.keys().cloned().collect::<Vec<_>>());
                    let missing =
                        format!("no histogram {key:?} in UHI JSON (remaining available: {names})");
                    in_file(path, missing)
                })
            };
            keys.iter().map(take).collect()
        }
        _ => unsupported(path),
    }
}

// ---------------------------------------------------------------------------
// Axis & 1D/2D histogram extraction
// ---------------------------------------------------------------------------

/// Axis metadata and binning extracted from a [`hep_hist::Axis`].
#[derive(Debug, Clone, PartialEq)]
pub enum UhiAxis {
    /// Regular or variable continuous axis with strictly increasing bin edges (`len == bins + 1`).
    Numeric {
        edges: Vec<f64>,
        name: Option<String>,
        label: Option<String>,
    },
    /// Discrete string, integer, or boolean category axis (`len == bins`).
    Categorical {
        categories: Vec<String>,
        name: Option<String>,
        label: Option<String>,
    },
}

impl UhiAxis {
    /// Extract edges or categories plus `name()` and `label()` metadata from a UHI axis.
    pub fn from_axis(axis: &HistAxis) -> Result<Self, String> {
        let bins = axis.bins();
        if bins == 0 {
            return Err("UHI axis has 0 bins".to_string());
        }
        let name = non_empty_owned(axis.name());
        let label = non_empty_owned(axis.label());

        if let Some(edges) = axis.edges() {
            if edges.len() != bins + 1 {
                let count = edges.len();
                return Err(format!(
                    "UHI numeric axis has {count} edges for {bins} bins"
                ));
            }
            let rises = |w: &[f64]| w[0].is_finite() && w[1].is_finite() && w[0] < w[1];
            if !edges.windows(2).all(rises) {
                return Err("UHI numeric axis edges must be finite and strictly increasing".into());
            }
            return Ok(Self::Numeric { edges, name, label });
        }
        let categories = if let Some(names) = axis.categories_str() {
            names.to_vec()
        } else if let Some(numbers) = axis.categories_int() {
            numbers.iter().map(ToString::to_string).collect()
        } else {
            vec!["false".into(), "true".into()]
        };
        Ok(Self::Categorical {
            categories,
            name,
            label,
        })
    }

    /// Number of in-range bins (excluding flow bins).
    pub fn bins(&self) -> usize {
        match self {
            Self::Numeric { edges, .. } => edges.len().saturating_sub(1),
            Self::Categorical { categories, .. } => categories.len(),
        }
    }

    /// Strictly increasing bin edges for numeric axes (`None` for categorical axes).
    pub fn edges(&self) -> Option<&[f64]> {
        match self {
            Self::Numeric { edges, .. } => Some(edges),
            Self::Categorical { .. } => None,
        }
    }

    /// Category labels for categorical axes (`None` for numeric axes).
    pub fn categories(&self) -> Option<&[String]> {
        match self {
            Self::Numeric { .. } => None,
            Self::Categorical { categories, .. } => Some(categories),
        }
    }

    /// Axis metadata `"name"`, if present and non-empty.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Numeric { name, .. } | Self::Categorical { name, .. } => name.as_deref(),
        }
    }

    /// Axis metadata `"label"`, if present and non-empty.
    pub fn label(&self) -> Option<&str> {
        match self {
            Self::Numeric { label, .. } | Self::Categorical { label, .. } => label.as_deref(),
        }
    }

    /// Display title for plotting: prefers `label`, then non-generic `name`, else empty.
    pub fn title(&self) -> String {
        let name = self.name().filter(|name| !is_generic_root_axis_name(name));
        self.label().or(name).unwrap_or_default().to_string()
    }

    /// Convert into a declarative [`AxisSpec`] for [`crate::scene`].
    pub fn to_axis_spec(&self) -> AxisSpec {
        AxisSpec {
            title: self.title(),
            categories: self.categories().map(ToOwned::to_owned).unwrap_or_default(),
            ..AxisSpec::default()
        }
    }

    /// Whether two axes have matching binning or identical categories.
    pub fn compatible_with(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Numeric { edges: a, .. }, Self::Numeric { edges: b, .. }) => {
                let is_equal =
                    |(x, y): (&f64, &f64)| (x - y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0);
                a.len() == b.len() && a.iter().zip(b).all(is_equal)
            }
            (Self::Categorical { categories: a, .. }, Self::Categorical { categories: b, .. }) => {
                a == b
            }
            _ => false,
        }
    }
}

/// Compute per-bin symmetric uncertainties from a validated UHI histogram's `variances(false)`.
///
/// - `Weighted`: `sqrt(variance)`
/// - `Mean`: standard error of the mean `sqrt(variance / count)`
/// - `WeightedMean`: standard error of the weighted mean `sqrt(variance * sum_w2 / sum_w^2)`
/// - `Int` / `Double`: `None` (no stored variances)
fn extract_errors(h: &Hist, variances: Option<&[f64]>) -> Option<Vec<f64>> {
    let variances = variances?.iter().copied();
    let zeros = || vec![0.0; variances.len()];
    // Return sqrt(squared) only when all variances are finite and non-negative.
    let root = |parts: &[f64], squared: f64| {
        let is_positive = |x: &f64| x.is_finite() && *x > 0.0;
        if parts.iter().all(is_positive) {
            squared.sqrt()
        } else {
            0.0
        }
    };
    Some(match h.storage.storage_type() {
        StorageType::Int | StorageType::Double => return None,
        StorageType::Weighted => variances.map(|v| root(&[v], v)).collect(),
        StorageType::Mean => {
            let counts = h.counts(false).unwrap_or_else(zeros);
            let bins = variances.zip(counts);
            bins.map(|(v, n)| root(&[v, n], v / n)).collect()
        }
        StorageType::WeightedMean => {
            let weights = h.sum_of_weights(false).unwrap_or_else(zeros);
            let squares = h.sum_of_weights_squared(false).unwrap_or_else(zeros);
            let bins = variances.zip(weights.into_iter().zip(squares));
            bins.map(|(v, (w, w2))| root(&[v, w, w2], v * w2 / (w * w)))
                .collect()
        }
    })
}

/// Returns `label` if non-empty, falling back to `name` or an empty string.
fn label_or_name(label: &Option<String>, name: &Option<String>) -> String {
    label
        .as_ref()
        .or(name.as_ref())
        .cloned()
        .unwrap_or_default()
}

fn check_axes(h: &Hist, count: usize) -> Result<(), String> {
    h.validate()
        .map_err(|e| format!("invalid UHI histogram: {e}"))?;
    let axes = h.axes.len();
    if axes != count {
        return Err(format!(
            "expected a {count}D UHI histogram, got {axes} axes"
        ));
    }
    Ok(())
}

/// Extracted 1D UHI histogram mapped cleanly for `hep-fig`'s `shapes` and `scene` pipelines.
#[derive(Debug, Clone, PartialEq)]
pub struct UhiHist1D {
    pub name: Option<String>,
    pub label: Option<String>,
    pub axis: UhiAxis,
    /// In-range bin values (`h.values(false)`).
    pub values: Vec<f64>,
    /// In-range raw UHI variances (`h.variances(false)`), if the storage keeps variances.
    pub variances: Option<Vec<f64>>,
    /// Per-bin symmetric uncertainties derived from `variances` (standard error for profile storages).
    pub errors: Option<Vec<f64>>,
}

impl UhiHist1D {
    /// Extract a 1D UHI histogram, mapping `edges()`, `categories_str()`, `values(false)`,
    /// `variances(false)`, `name()`, and `label()`.
    pub fn from_histogram(h: &Hist, fallback_name: Option<&str>) -> Result<Self, String> {
        check_axes(h, 1)?;
        let variances = h.variances(false);
        Ok(Self {
            name: non_empty_owned(h.name()).or_else(|| non_empty_owned(fallback_name)),
            label: non_empty_owned(h.label()),
            axis: UhiAxis::from_axis(&h.axes[0])?,
            values: h.values(false),
            errors: extract_errors(h, variances.as_deref()),
            variances,
        })
    }

    /// Load a single 1D UHI histogram from a `.json`, `.zip`, or `.root` file.
    pub fn load(path: &Path, key: Option<&str>) -> Result<Self, String> {
        let (resolved_key, h) = load_one(path, key)?;
        Self::from_histogram(&h, Some(&resolved_key)).map_err(|e| in_file(path, e))
    }

    /// Preferred legend/display label: `label`, falling back to `name`, else empty.
    pub fn display_label(&self) -> String {
        label_or_name(&self.label, &self.name)
    }

    /// Number of bins.
    pub fn bins(&self) -> usize {
        self.values.len()
    }

    /// Axis edges if the axis is numeric.
    pub fn edges(&self) -> Option<&[f64]> {
        self.axis.edges()
    }

    /// Axis categories if the axis is categorical.
    pub fn categories(&self) -> Option<&[String]> {
        self.axis.categories()
    }

    /// Preferred X-axis title from axis `label` / `name`.
    pub fn x_title(&self) -> String {
        self.axis.title()
    }

    /// Build a Scene [`AxisSpec`] for this histogram's X axis.
    pub fn to_x_axis_spec(&self) -> AxisSpec {
        self.axis.to_axis_spec()
    }

    /// Convert into a Scene [`LayerKind::Hist`] step layer.
    pub fn to_hist_layer(&self, color: Color) -> Layer {
        Layer {
            zorder: 5.0,
            kind: LayerKind::Hist {
                edges: self.axis.edges().map(ToOwned::to_owned),
                values: self.values.clone(),
                errors_lo: self.errors.clone(),
                errors_hi: self.errors.clone(),
                label: self.display_label(),
                draw: HistDraw::Step,
                color,
                alpha: 1.0,
                style: LineStyle::Solid,
                width: 2.2,
                hatch: None,
                error_style: if self.errors.is_some() {
                    HistErrorStyle::Bars
                } else {
                    HistErrorStyle::None
                },
                error_color: None,
                error_hatch: "///".to_string(),
                axis: YAxisRef::Y1,
            },
        }
    }

    /// Convert into a Scene [`LayerKind::Data`] point layer.
    ///
    /// Uses explicit uncertainties when UHI variances are present, or exact 68% Garwood Poisson
    /// intervals when the storage is unweighted (`int` / `double`).
    pub fn to_data_layer(&self) -> Layer {
        let label = self.display_label();
        Layer {
            zorder: 10.0,
            kind: LayerKind::Data {
                edges: self.axis.edges().map(ToOwned::to_owned),
                x: None,
                values: self.values.clone(),
                errors_lo: self.errors.clone(),
                errors_hi: self.errors.clone(),
                x_err: XErrSpec::BinWidth,
                syst_lo: None,
                syst_hi: None,
                error_mode: if self.errors.is_some() {
                    DataErrorMode::Explicit
                } else {
                    DataErrorMode::Garwood
                },
                label: if label.is_empty() {
                    "Data".to_string()
                } else {
                    label
                },
                color: Color::BLACK,
                marker: Some(20),
                marker_size: 1.0,
                marker_edge: None,
                clip_markers: None,
                draw_zero_bars: false,
                offscale_arrows: false,
                axis: YAxisRef::Y1,
            },
        }
    }

    /// Convert into one stacked component ([`StackSeriesSpec`]) for [`LayerKind::HistStack`].
    pub fn to_stack_series(&self, color: Color) -> StackSeriesSpec {
        StackSeriesSpec {
            label: self.display_label(),
            values: self.values.clone(),
            color,
            alpha: 1.0,
            line_color: Some(Color(0.15, 0.15, 0.15)),
            line_width: 0.9,
            hatch: None,
        }
    }

    /// Build a standalone [`PanelSpec`] rendering this 1D UHI histogram.
    pub fn to_panel_spec(&self) -> PanelSpec {
        let legend = if self.display_label().is_empty() {
            LegendPlacement::None
        } else {
            LegendPlacement::Auto
        };
        let layers = vec![self.to_hist_layer(palette_color(0))];
        events_panel(self.name.as_deref(), self, legend, layers)
    }

    /// Build a ready-to-render [`FigureSpec`] (pass directly to [`crate::scene::draw`]).
    pub fn to_figure_spec(&self) -> FigureSpec {
        single_panel_figure(self.to_panel_spec())
    }
}

/// Extracted 2D UHI histogram mapped cleanly into `hep-fig`'s `scene` 2D plotting inputs.
///
/// UHI stores 2D cells in row-major order `(ix * ny + iy)` with axis 0 as X and axis 1 as Y;
/// `values`, `variances`, and `errors` are transposed here into `hep-fig`'s `[iy][ix]` grid
/// layout (`ny` rows of length `nx`).
#[derive(Debug, Clone, PartialEq)]
pub struct UhiHist2D {
    pub name: Option<String>,
    pub label: Option<String>,
    pub x_axis: UhiAxis,
    pub y_axis: UhiAxis,
    /// Bin values indexed `[iy][ix]` (`ny` rows of length `nx`).
    pub values: Vec<Vec<f64>>,
    /// Raw UHI variances indexed `[iy][ix]`, if the storage keeps variances.
    pub variances: Option<Vec<Vec<f64>>>,
    /// Per-bin symmetric uncertainties indexed `[iy][ix]`.
    pub errors: Option<Vec<Vec<f64>>>,
}

fn transpose_2d(flat: &[f64], nx: usize, ny: usize) -> Vec<Vec<f64>> {
    let row = |iy: usize| (0..nx).map(|ix| flat[ix * ny + iy]).collect();
    (0..ny).map(row).collect()
}

impl UhiHist2D {
    /// Extract a 2D UHI histogram, transposing row-major `(ix, iy)` storage into `values[iy][ix]`.
    pub fn from_histogram(h: &Hist, fallback_name: Option<&str>) -> Result<Self, String> {
        check_axes(h, 2)?;
        let x_axis = UhiAxis::from_axis(&h.axes[0])?;
        let y_axis = UhiAxis::from_axis(&h.axes[1])?;
        let transposed = |flat: &[f64]| transpose_2d(flat, x_axis.bins(), y_axis.bins());
        let variances = h.variances(false);
        let errors = extract_errors(h, variances.as_deref());
        Ok(Self {
            name: non_empty_owned(h.name()).or_else(|| non_empty_owned(fallback_name)),
            label: non_empty_owned(h.label()),
            values: transposed(&h.values(false)),
            variances: variances.as_deref().map(transposed),
            errors: errors.as_deref().map(transposed),
            x_axis,
            y_axis,
        })
    }

    /// Load a single 2D UHI histogram from a `.json`, `.zip`, or `.root` file.
    pub fn load(path: &Path, key: Option<&str>) -> Result<Self, String> {
        let (resolved_key, h) = load_one(path, key)?;
        Self::from_histogram(&h, Some(&resolved_key)).map_err(|e| in_file(path, e))
    }

    /// Preferred title/display label: `label`, falling back to `name`, else empty.
    pub fn display_label(&self) -> String {
        label_or_name(&self.label, &self.name)
    }

    /// Number of bins along X.
    pub fn nx(&self) -> usize {
        self.x_axis.bins()
    }

    /// Number of bins along Y.
    pub fn ny(&self) -> usize {
        self.y_axis.bins()
    }

    /// Numeric X bin edges, if X is numeric.
    pub fn x_edges(&self) -> Option<&[f64]> {
        self.x_axis.edges()
    }

    /// Numeric Y bin edges, if Y is numeric.
    pub fn y_edges(&self) -> Option<&[f64]> {
        self.y_axis.edges()
    }

    /// X categories, if X is categorical.
    pub fn x_categories(&self) -> Option<&[String]> {
        self.x_axis.categories()
    }

    /// Y categories, if Y is categorical.
    pub fn y_categories(&self) -> Option<&[String]> {
        self.y_axis.categories()
    }

    /// Preferred X-axis title from axis `label` / `name`.
    pub fn x_title(&self) -> String {
        self.x_axis.title()
    }

    /// Preferred Y-axis title from axis `label` / `name`.
    pub fn y_title(&self) -> String {
        self.y_axis.title()
    }

    /// Build a Scene [`AxisSpec`] for X.
    pub fn to_x_axis_spec(&self) -> AxisSpec {
        self.x_axis.to_axis_spec()
    }

    /// Build a Scene [`AxisSpec`] for Y.
    pub fn to_y_axis_spec(&self) -> AxisSpec {
        self.y_axis.to_axis_spec()
    }

    /// Convert into a Scene [`LayerKind::Heatmap`] layer.
    pub fn to_heatmap_layer(&self) -> Layer {
        Layer {
            zorder: 1.0,
            kind: LayerKind::Heatmap {
                x_edges: self.x_axis.edges().map(ToOwned::to_owned),
                y_edges: self.y_axis.edges().map(ToOwned::to_owned),
                values: self.values.clone(),
                scatter: Vec::new(),
                nx: self.nx(),
                ny: self.ny(),
                delaunay_log_z: None,
                mask_zeros: false,
                clip_polygon: None,
                rasterize: RasterMode::Auto,
                annotate: false,
                fmt: ".2g".to_string(),
                text_size: None,
            },
        }
    }

    /// Build a standalone [`PanelSpec`] rendering this 2D UHI histogram with a colorbar.
    pub fn to_panel_spec(&self) -> PanelSpec {
        let (x_axis, y_axis) = (self.to_x_axis_spec(), self.to_y_axis_spec());
        let layers = vec![self.to_heatmap_layer()];
        PanelSpec {
            title: Some(self.display_label()).filter(|title| !title.is_empty()),
            colorbar: Some(ColorbarSpec {
                show: true,
                title: "Events".to_string(),
                ..ColorbarSpec::default()
            }),
            ..panel(
                self.name.as_deref(),
                x_axis,
                y_axis,
                LegendPlacement::None,
                layers,
            )
        }
    }

    /// Build a ready-to-render [`FigureSpec`] (pass directly to [`crate::scene::draw`]).
    pub fn to_figure_spec(&self) -> FigureSpec {
        single_panel_figure(self.to_panel_spec())
    }
}

/// Either a 1D or 2D UHI histogram ready to render via [`crate::scene`].
#[derive(Debug, Clone, PartialEq)]
pub enum UhiHist {
    Hist1D(UhiHist1D),
    Hist2D(UhiHist2D),
}

impl UhiHist {
    /// Extract a 1D or 2D [`hep_hist::Histogram`]; refuses 0D or >= 3D histograms.
    pub fn from_histogram(h: &Hist, fallback_name: Option<&str>) -> Result<Self, String> {
        match h.axes.len() {
            1 => UhiHist1D::from_histogram(h, fallback_name).map(Self::Hist1D),
            2 => UhiHist2D::from_histogram(h, fallback_name).map(Self::Hist2D),
            n => Err(format!("expected a 1D or 2D UHI histogram, got {n} axes")),
        }
    }

    /// Load a single 1D or 2D UHI histogram from a `.json`, `.zip`, or `.root` file.
    pub fn load(path: &Path, key: Option<&str>) -> Result<Self, String> {
        let (resolved_key, h) = load_one(path, key)?;
        Self::from_histogram(&h, Some(&resolved_key)).map_err(|e| in_file(path, e))
    }

    /// Build a standalone [`PanelSpec`] for this histogram.
    pub fn to_panel_spec(&self) -> PanelSpec {
        match self {
            Self::Hist1D(h) => h.to_panel_spec(),
            Self::Hist2D(h) => h.to_panel_spec(),
        }
    }

    /// Build a ready-to-render [`FigureSpec`] for this histogram.
    pub fn to_figure_spec(&self) -> FigureSpec {
        match self {
            Self::Hist1D(h) => h.to_figure_spec(),
            Self::Hist2D(h) => h.to_figure_spec(),
        }
    }
}

// ---------------------------------------------------------------------------
// Multi-histogram Scene composition helpers
// ---------------------------------------------------------------------------

fn panel(
    id: Option<&str>,
    x_axis: AxisSpec,
    y_axis: AxisSpec,
    legend: LegendPlacement,
    layers: Vec<Layer>,
) -> PanelSpec {
    PanelSpec {
        id: id.map(String::from),
        title: None,
        inset: None,
        x_axis,
        y_axis,
        y2_axis: None,
        x2_axis: None,
        grid: PanelGridSpec::from_theme(default_theme()),
        colorbar: None,
        header: None,
        legend: Some(PanelLegendSpec {
            placement: legend,
            ..PanelLegendSpec::default()
        }),
        layers,
    }
}

/// Builds an `"Events"` panel sharing the x-axis of `reference`.
fn events_panel(
    id: Option<&str>,
    reference: &UhiHist1D,
    legend: LegendPlacement,
    layers: Vec<Layer>,
) -> PanelSpec {
    let y_axis = AxisSpec {
        title: "Events / bin".to_string(),
        ..AxisSpec::default()
    };
    panel(id, reference.to_x_axis_spec(), y_axis, legend, layers)
}

fn single_panel_figure(panel: PanelSpec) -> FigureSpec {
    FigureSpec {
        width: None,
        height: None,
        experiment: Experiment::None,
        status: String::new(),
        cms_label: String::new(),
        lumi_label: String::new(),
        header_left: None,
        header_right: None,
        extra_lines: Vec::new(),
        label_loc: None,
        theme: default_theme(),
        suptitle: None,
        footnote: None,
        layout: LayoutSpec {
            kind: LayoutKind::Single,
            heights: Vec::new(),
            rows: 1,
            cols: 1,
            shared_x: false,
            gap: None,
            col_gap: None,
            row_gap: None,
        },
        sidebar: None,
        panels: vec![panel],
    }
}

fn check_compatible_1d(reference: &UhiHist1D, other: &UhiHist1D, idx: usize) -> Result<(), String> {
    if !reference.axis.compatible_with(&other.axis) {
        return Err(format!(
            "histogram {idx} ({:?}) has incompatible axis binning with histogram 0 ({:?})",
            other.display_label(),
            reference.display_label()
        ));
    }
    Ok(())
}

/// Validates that all histograms share the first histogram's binning and returns that reference.
fn common_reference<'a>(hists: &[&'a UhiHist1D], what: &str) -> Result<&'a UhiHist1D, String> {
    let Some((&first, rest)) = hists.split_first() else {
        return Err(format!("cannot build {what} from an empty list"));
    };
    for (i, h) in rest.iter().enumerate() {
        check_compatible_1d(first, h, i + 1)?;
    }
    Ok(first)
}

/// Build a Scene [`LayerKind::HistStack`] from compatible 1D UHI histograms, computing the total
/// uncertainty band in quadrature when any histogram provides variances/errors.
pub fn stack_layer(hists: &[&UhiHist1D], colors: Option<&[Color]>) -> Result<Layer, String> {
    let first = common_reference(hists, "a histogram stack")?;
    let color = |i: usize| match colors {
        Some(colors) if !colors.is_empty() => colors[i % colors.len()],
        _ => palette_color(i),
    };
    let series = hists.iter().enumerate();
    let series = series.map(|(i, h)| h.to_stack_series(color(i))).collect();
    let errors: Vec<&Vec<f64>> = hists.iter().filter_map(|h| h.errors.as_ref()).collect();
    let total_error = |bin: usize| -> f64 {
        let errors = errors.iter().map(|errors| errors[bin]);
        let used = errors.filter(|error| error.is_finite() && *error > 0.0);
        used.fold(0.0, |sum, error| sum + error * error).sqrt()
    };
    let uncertainty = (!errors.is_empty()).then(|| {
        let total: Vec<f64> = (0..first.bins()).map(total_error).collect();
        StackUncertaintySpec {
            label: "Stat. unc.".to_string(),
            errors_lo: total.clone(),
            errors_hi: total,
            color: Color(0.15, 0.15, 0.15),
            hatch: Some("///".to_string()),
            fill: None,
            alpha: 0.85,
        }
    });
    Ok(Layer {
        zorder: 4.0,
        kind: LayerKind::HistStack {
            edges: first.axis.edges().map(ToOwned::to_owned),
            series,
            uncertainty,
        },
    })
}

/// Compose an unstacked 1D overlay [`FigureSpec`] from compatible 1D UHI histograms.
pub fn overlay_figure_spec(hists: &[&UhiHist1D]) -> Result<FigureSpec, String> {
    let first = common_reference(hists, "an overlay figure")?;
    let layers = hists.iter().enumerate().map(|(i, h)| Layer {
        zorder: 5.0 + i as f64 * 0.1,
        ..h.to_hist_layer(palette_color(i))
    });
    let panel = events_panel(
        Some("overlay"),
        first,
        LegendPlacement::Auto,
        layers.collect(),
    );
    Ok(single_panel_figure(panel))
}

/// Compose a Data/MC stacked [`FigureSpec`] from 1D UHI background histograms, optional observed
/// data, and optional signal overlays.
pub fn data_mc_figure_spec(
    backgrounds: &[&UhiHist1D],
    data: Option<&UhiHist1D>,
    signals: &[&UhiHist1D],
) -> Result<FigureSpec, String> {
    let mut all = backgrounds.iter().copied().chain(data);
    let reference = all
        .next()
        .or(signals.first().copied())
        .ok_or("data_mc_figure_spec requires at least one histogram")?;

    let mut layers = Vec::new();
    if !backgrounds.is_empty() {
        layers.push(stack_layer(backgrounds, None)?);
    }
    for (i, signal) in signals.iter().enumerate() {
        check_compatible_1d(reference, signal, i)?;
        let mut layer = signal.to_hist_layer(palette_color(backgrounds.len() + i));
        layer.zorder = 7.0 + i as f64 * 0.1;
        if let LayerKind::Hist {
            style, error_style, ..
        } = &mut layer.kind
        {
            *style = LineStyle::Dashed;
            *error_style = HistErrorStyle::None;
        }
        layers.push(layer);
    }
    if let Some(data) = data {
        check_compatible_1d(reference, data, 0)?;
        layers.push(data.to_data_layer());
    }
    let panel = events_panel(Some("yield"), reference, LegendPlacement::Auto, layers);
    Ok(single_panel_figure(panel))
}

// ---------------------------------------------------------------------------
// Mapping UHI histograms into `crate::shapes` (`Shapes` / `Fit` / `Channel`)
// ---------------------------------------------------------------------------

/// Histograms grouped by optional channel directory name, holding `(process_name, histogram)` pairs.
type Directories = BTreeMap<Option<String>, Vec<(String, UhiHist1D)>>;

/// Expands one channel directory's histograms into named per-bin [`Channel`] entries.
fn channels_of(
    directory: Option<&str>,
    processes: &[(String, UhiHist1D)],
) -> Result<Vec<(String, Channel)>, String> {
    let Some((first_name, first)) = processes.first() else {
        return Ok(Vec::new());
    };
    let n = first.bins();
    if let Some((name, h)) = processes.iter().find(|(_, h)| h.bins() != n) {
        let bins = h.bins();
        return Err(format!("{name} has {bins} bins and {first_name} has {n}"));
    }
    let names: Vec<String> = match (first.categories(), directory) {
        (Some(categories), None) => categories.to_vec(),
        (Some(categories), Some(directory)) => categories
            .iter()
            .map(|category| format!("{directory}__{category}"))
            .collect(),
        (None, _) => {
            let axis = first.axis.name();
            let axis = axis.filter(|name| !is_generic_root_axis_name(name));
            let prefix = directory.or(axis).unwrap_or("ch");
            match n {
                1 => vec![prefix.into()],
                _ => (1..=n).map(|k| format!("{prefix}__b{k}")).collect(),
            }
        }
    };
    let channel = |bin: usize| {
        let mut channel = Channel::default();
        for (name, h) in processes {
            let value = h.values[bin];
            let error = h.errors.as_ref().map(|errors| errors[bin]);
            if is_data_process(name) {
                let (err_lo, err_hi) = error.map_or_else(|| garwood(value), |e| (e, e));
                channel.data = Some(Data {
                    value,
                    err_lo,
                    err_hi,
                });
            } else {
                let count = if value.is_finite() { value.abs() } else { 0.0 };
                channel.processes.push(Yield {
                    name: name.clone(),
                    value,
                    error: error.unwrap_or(count.sqrt()),
                });
            }
        }
        channel
    };
    let channels = names.into_iter().enumerate();
    Ok(channels.map(|(bin, name)| (name, channel(bin))).collect())
}

/// Converts one fit's grouped channel directories into ordered channel names and a [`Fit`].
fn read_fit(directories: &Directories) -> Result<(Vec<String>, Fit), String> {
    let (mut names, mut fit) = (Vec::new(), Fit::default());
    for (directory, processes) in directories {
        let channels = channels_of(directory.as_deref(), processes);
        let channels = channels.map_err(|e| match directory {
            Some(directory) => format!("{directory}: {e}"),
            None => e,
        })?;
        for (name, channel) in channels {
            if fit.channels.insert(name.clone(), channel).is_some() {
                return Err(format!("two channels are named {name}"));
            }
            names.push(name);
        }
    }
    Ok((names, fit))
}

/// Convert a map of named 1D UHI histograms into [`Shapes`].
///
/// Recognizes three key layouts automatically:
/// 1. **Combine-style `<fit>/<channel>/<process>`** (e.g. `shapes_prefit/ch1/ttbar`,
///    `fit_b/SR1/data`), where `<fit>` is normalized with [`crate::shapes::fit_name`].
/// 2. **Per-channel `<channel>/<process>`** (single fit).
/// 3. **Flat `<process>`** (single fit; categorical axis labels become channel names directly,
///    while multi-bin numeric axes expand to `<prefix>__b1`, `<prefix>__b2`, ...).
pub fn shapes_from_histograms(
    source: impl Into<String>,
    histograms: &BTreeMap<String, Hist>,
    fits: &[&str],
) -> Result<Shapes, String> {
    let source = source.into();
    let is_in_fit = |key: &String| {
        let mut parts = key.splitn(3, '/');
        parts.next().is_some_and(|fit| fit_name(fit).is_some()) && parts.count() == 2
    };
    let shapes = if histograms.is_empty() {
        Err("no UHI histograms found".into())
    } else if histograms.keys().any(is_in_fit) {
        several_fits(histograms, fits)
    } else {
        single_fit(histograms, fits)
    };
    match shapes {
        Ok(shapes) => Ok(Shapes { source, ..shapes }),
        Err(e) => Err(format!("{source}: {e}")),
    }
}

fn read_process(key: &str, name: &str, h: &Hist) -> Result<(String, UhiHist1D), String> {
    let histogram = UhiHist1D::from_histogram(h, Some(name));
    let histogram = histogram.map_err(|e| format!("{key}: {e}"))?;
    Ok((name.to_string(), histogram))
}

/// Parses `<fit>/<channel>/<process>` keyed UHI histograms into [`Shapes`].
fn several_fits(histograms: &BTreeMap<String, Hist>, fits: &[&str]) -> Result<Shapes, String> {
    let mut found: BTreeMap<&str, Directories> = BTreeMap::new();
    for (key, h) in histograms {
        let parts = key.split_once('/').and_then(|(fit, rest)| {
            let (channel, process) = rest.rsplit_once('/')?;
            Some((fit, channel, process))
        });
        let (fit, channel, process) =
            parts.ok_or_else(|| format!("key {key:?} does not match <fit>/<channel>/<process>"))?;
        let fit =
            fit_name(fit).ok_or_else(|| format!("unknown fit directory {fit:?} in key {key:?}"))?;
        let directories = found.entry(fit).or_default();
        let processes = directories.entry(Some(channel.into())).or_default();
        processes.push(read_process(key, process, h)?);
    }
    let available: Vec<&str> = found.keys().copied().collect();
    let requested = if fits.is_empty() { &available } else { fits };
    let mut shapes = Shapes::default();
    for &fit in requested {
        let fit = fit_name(fit).unwrap_or(fit);
        let directories = found.get(fit).ok_or_else(|| {
            let available = available.join(", ");
            format!("no fit {fit:?} in UHI histograms (it has: {available})")
        })?;
        let (names, of_fit) = read_fit(directories).map_err(|e| format!("{fit}: {e}"))?;
        if shapes.channels.is_empty() {
            shapes.channels = names;
        }
        shapes.fits.push((fit.into(), of_fit));
    }
    Ok(shapes)
}

/// Parses single-fit `<channel>/<process>` or flat `<process>` keyed UHI histograms into [`Shapes`].
fn single_fit(histograms: &BTreeMap<String, Hist>, fits: &[&str]) -> Result<Shapes, String> {
    if fits.len() > 1 {
        let fits = fits.join(", ");
        return Err(format!(
            "UHI histograms hold a single fit (no fit prefix); pass a single fit name instead of {fits}"
        ));
    }
    let has_channels = histograms.keys().any(|key| key.matches('/').count() == 1);
    let mut directories = Directories::new();
    for (key, h) in histograms {
        let (channel, process) = match key.rsplit_once('/') {
            _ if !has_channels => (None, key.as_str()),
            Some((channel, process)) => (Some(channel.to_string()), process),
            None => return Err(format!("key {key:?} does not match <channel>/<process>")),
        };
        let processes = directories.entry(channel).or_default();
        processes.push(read_process(key, process, h)?);
    }
    let (channels, fit) = read_fit(&directories)?;
    let name = fits
        .first()
        .map_or("prefit", |fit| fit_name(fit).unwrap_or(fit));
    Ok(Shapes {
        source: String::new(),
        channels,
        fits: vec![(name.into(), fit)],
    })
}

/// Read [`Shapes`] directly from a UHI `.json`, `.zip`, or `.root` (UHI-in-RNTuple) file.
pub fn load_shapes(path: &Path, fits: &[&str]) -> Result<Shapes, String> {
    let histograms = load_all(path)?;
    shapes_from_histograms(path.display().to_string(), &histograms, fits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hep_hist::{Axis, Storage};

    #[test]
    fn extracts_1d_regular_variable_and_category_axes_with_metadata() {
        let h_reg = Hist::new(
            vec![Axis::regular(3, 0.0, 6.0)
                .with_metadata("name", "pt")
                .with_metadata("label", "p_{T} [GeV]")],
            Storage::Weighted {
                values: vec![0.0, 10.0, 25.0, 5.0, 0.0],
                variances: vec![0.0, 4.0, 9.0, 1.0, 0.0],
            },
        )
        .unwrap()
        .with_metadata("name", "ttbar")
        .with_metadata("label", "t#bar{t}");

        let u = UhiHist1D::from_histogram(&h_reg, None).unwrap();
        assert_eq!(u.name.as_deref(), Some("ttbar"));
        assert_eq!(u.label.as_deref(), Some("t#bar{t}"));
        assert_eq!(u.display_label(), "t#bar{t}");
        assert_eq!(u.x_title(), "p_{T} [GeV]");
        assert_eq!(u.edges(), Some(&[0.0, 2.0, 4.0, 6.0][..]));
        assert_eq!(u.values, vec![10.0, 25.0, 5.0]);
        assert_eq!(u.variances, Some(vec![4.0, 9.0, 1.0]));
        assert_eq!(u.errors, Some(vec![2.0, 3.0, 1.0]));

        let h_cat = Hist::new(
            vec![Axis::category_str(["SR1", "SR2", "SR3"]).with_metadata("name", "region")],
            Storage::Int {
                values: vec![12, 7, 3, 0],
            },
        )
        .unwrap();
        let u_cat = UhiHist1D::from_histogram(&h_cat, Some("data")).unwrap();
        assert_eq!(u_cat.name.as_deref(), Some("data"));
        assert_eq!(u_cat.x_title(), "region");
        assert_eq!(
            u_cat.categories(),
            Some(&["SR1".to_string(), "SR2".to_string(), "SR3".to_string()][..])
        );
        assert_eq!(u_cat.values, vec![12.0, 7.0, 3.0]);
        assert_eq!(u_cat.variances, None);
        assert_eq!(u_cat.errors, None);
    }

    #[test]
    fn extracts_mean_and_weighted_mean_profile_standard_errors() {
        let h_mean = Hist::new(
            vec![Axis::regular(2, 0.0, 2.0).without_flow()],
            Storage::Mean {
                counts: vec![4.0, 0.0],
                values: vec![10.0, 0.0],
                variances: vec![16.0, 0.0],
            },
        )
        .unwrap();
        let u = UhiHist1D::from_histogram(&h_mean, None).unwrap();
        assert_eq!(u.values, vec![10.0, 0.0]);
        assert_eq!(u.variances, Some(vec![16.0, 0.0]));
        assert_eq!(u.errors, Some(vec![2.0, 0.0]));

        let h_wm = Hist::new(
            vec![Axis::regular(2, 0.0, 2.0).without_flow()],
            Storage::WeightedMean {
                sum_of_weights: vec![10.0, 0.0],
                sum_of_weights_squared: vec![25.0, 0.0],
                values: vec![3.5, 0.0],
                variances: vec![4.0, f64::NAN],
            },
        )
        .unwrap();
        let uw = UhiHist1D::from_histogram(&h_wm, None).unwrap();
        assert_eq!(uw.errors, Some(vec![1.0, 0.0]));
    }

    #[test]
    fn transposes_2d_row_major_values_and_variances_into_iy_ix_grid() {
        // nx = 3 (x), ny = 2 (y). UHI flat row-major: [x0y0, x0y1, x1y0, x1y1, x2y0, x2y1]
        let h = Hist::new(
            vec![
                Axis::variable([0.0, 1.0, 3.0, 6.0])
                    .without_flow()
                    .with_metadata("label", "x"),
                Axis::regular(2, 10.0, 30.0)
                    .without_flow()
                    .with_metadata("label", "y"),
            ],
            Storage::Weighted {
                values: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
                variances: vec![1.0, 4.0, 9.0, 16.0, 25.0, 36.0],
            },
        )
        .unwrap()
        .with_metadata("label", "2D map");

        let u2 = UhiHist2D::from_histogram(&h, None).unwrap();
        assert_eq!((u2.nx(), u2.ny()), (3, 2));
        assert_eq!(u2.x_edges(), Some(&[0.0, 1.0, 3.0, 6.0][..]));
        assert_eq!(u2.y_edges(), Some(&[10.0, 20.0, 30.0][..]));
        // values[iy][ix]:
        assert_eq!(u2.values, vec![vec![1.0, 3.0, 5.0], vec![2.0, 4.0, 6.0]]);
        assert_eq!(
            u2.variances,
            Some(vec![vec![1.0, 9.0, 25.0], vec![4.0, 16.0, 36.0]])
        );
        assert_eq!(
            u2.errors,
            Some(vec![vec![1.0, 3.0, 5.0], vec![2.0, 4.0, 6.0]])
        );
    }

    #[test]
    fn refuses_wrong_dimensionality_and_reversed_or_empty_axes() {
        let h0 = Hist::new(vec![], Storage::Double { values: vec![1.0] }).unwrap();
        assert!(UhiHist::from_histogram(&h0, None).is_err());

        let h3 = Hist::zeros(
            vec![
                Axis::regular(1, 0.0, 1.0).without_flow(),
                Axis::regular(1, 0.0, 1.0).without_flow(),
                Axis::regular(1, 0.0, 1.0).without_flow(),
            ],
            StorageType::Double,
        )
        .unwrap();
        assert!(UhiHist::from_histogram(&h3, None).is_err());

        let rev = Hist::zeros(
            vec![Axis::regular(2, 10.0, 0.0).without_flow()],
            StorageType::Double,
        )
        .unwrap();
        assert!(UhiHist1D::from_histogram(&rev, None)
            .unwrap_err()
            .contains("strictly increasing"));

        let zero_int = Hist::zeros(
            vec![Axis::integer(0, 0).without_flow()],
            StorageType::Double,
        )
        .unwrap();
        assert!(UhiHist1D::from_histogram(&zero_int, None)
            .unwrap_err()
            .contains("0 bins"));

        let zero_cat = Hist::zeros(
            vec![Axis::category_str::<&str>([]).without_flow()],
            StorageType::Double,
        )
        .unwrap();
        assert!(UhiHist1D::from_histogram(&zero_cat, None)
            .unwrap_err()
            .contains("0 bins"));
    }
}
