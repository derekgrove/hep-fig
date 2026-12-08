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

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek};
use std::path::Path;

use hep_hist::json::JsonFile;
use hep_hist::zip::ZipReader;
use hep_hist::{Axis as HistAxis, Histogram as Hist, Storage, StorageType};
use hep_root::{LocalFile, RootFile};

use crate::plots::cmap::RasterMode;
use crate::plots::{resolve_color, Experiment, LegendPlacement, LineStyle, Theme, PALETTE};
use crate::render::Color;
use crate::scene::spec::{
    AxisSpec, ColorbarSpec, DataErrorMode, FigureSpec, HistDraw, HistErrorStyle, Layer, LayerKind,
    LayoutKind, LayoutSpec, PanelGridSpec, PanelLegendSpec, PanelSpec, StackSeriesSpec,
    StackUncertaintySpec, XErrSpec, YAxisRef,
};
use crate::shapes::{fit_name, garwood, Channel, Data, Fit, Shapes, Yield};

fn err_at(path: &Path, msg: impl std::fmt::Display) -> String {
    format!("{}: {msg}", path.display())
}

fn non_empty_owned(s: Option<&str>) -> Option<String> {
    s.filter(|v| !v.is_empty()).map(str::to_string)
}

fn is_generic_root_axis_name(name: &str) -> bool {
    matches!(name, "xaxis" | "yaxis" | "zaxis")
}

fn fallback_single_key(h: &Hist, path: Option<&Path>) -> String {
    if let Some(name) = h.name().filter(|s| !s.is_empty()) {
        return name.to_string();
    }
    if let Some(stem) = path
        .and_then(Path::file_stem)
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
    {
        return stem.to_string();
    }
    "histogram".to_string()
}

fn format_key_list(keys: &[String]) -> String {
    if keys.is_empty() {
        return "(none)".to_string();
    }
    const LIMIT: usize = 12;
    if keys.len() <= LIMIT {
        keys.join(", ")
    } else {
        format!("{}, ... ({} total)", keys[..LIMIT].join(", "), keys.len())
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

/// Read all histograms from a UHI JSON string (single-histogram or named-dictionary form).
pub fn load_json_str(text: &str) -> Result<BTreeMap<String, Hist>, String> {
    match hep_hist::json::read_str(text).map_err(|e| e.to_string())? {
        JsonFile::Single(h) => {
            let key = fallback_single_key(&h, None);
            Ok(BTreeMap::from([(key, h)]))
        }
        JsonFile::Named(map) => Ok(map),
    }
}

/// Read all histograms from a UHI JSON file (`Single` or `Named`) via
/// [`hep_hist::json::read_any_file`].
pub fn load_json(path: &Path) -> Result<BTreeMap<String, Hist>, String> {
    match hep_hist::json::read_any_file(path).map_err(|e| err_at(path, e))? {
        JsonFile::Single(h) => {
            let key = fallback_single_key(&h, Some(path));
            Ok(BTreeMap::from([(key, h)]))
        }
        JsonFile::Named(map) => Ok(map),
    }
}

/// Read one histogram from a UHI JSON file.
///
/// - For a [`JsonFile::Single`] file, `key` may be `None` or match the histogram's metadata
///   `name` or file stem.
/// - For a [`JsonFile::Named`] file, `key` selects the named entry (or may be `None` when the
///   file holds exactly one histogram).
pub fn load_json_one(path: &Path, key: Option<&str>) -> Result<(String, Hist), String> {
    match hep_hist::json::read_any_file(path).map_err(|e| err_at(path, e))? {
        JsonFile::Single(h) => {
            let resolved = fallback_single_key(&h, Some(path));
            if let Some(want) = key {
                let matches_meta = h.name() == Some(want);
                if want != resolved && !matches_meta {
                    return Err(err_at(
                        path,
                        format!("single-histogram UHI JSON is named {resolved:?}, not {want:?}"),
                    ));
                }
            }
            Ok((resolved, h))
        }
        JsonFile::Named(mut map) => select_from_map(path, &mut map, key),
    }
}

/// List validated histogram names in a UHI ZIP archive without decompressing any payloads.
pub fn zip_names(path: &Path) -> Result<Vec<String>, String> {
    let reader = ZipReader::open(path).map_err(|e| err_at(path, e))?;
    Ok(reader.names().to_vec())
}

/// Read every histogram from a UHI ZIP archive (stored or Deflate, dense or sparse) via
/// [`hep_hist::zip::ZipReader`].
pub fn load_zip(path: &Path) -> Result<BTreeMap<String, Hist>, String> {
    let mut reader = ZipReader::open(path).map_err(|e| err_at(path, e))?;
    reader.read_all().map_err(|e| err_at(path, e))
}

/// Read every histogram from an in-memory or seekable UHI ZIP reader.
pub fn load_zip_reader<R: Read + Seek>(reader: R) -> Result<BTreeMap<String, Hist>, String> {
    let mut zr = ZipReader::new(reader).map_err(|e| e.to_string())?;
    zr.read_all().map_err(|e| e.to_string())
}

/// Selectively read a single named histogram from a UHI ZIP archive without decoding siblings.
pub fn load_zip_one(path: &Path, key: &str) -> Result<Hist, String> {
    let mut reader = ZipReader::open(path).map_err(|e| err_at(path, e))?;
    if !reader.contains(key) {
        return Err(err_at(
            path,
            format!(
                "no histogram {key:?} in UHI zip archive (available: {})",
                format_key_list(reader.names())
            ),
        ));
    }
    reader.read(key).map_err(|e| err_at(path, e))
}

/// Selectively read a single named histogram from a seekable UHI ZIP reader without decoding
/// siblings.
pub fn load_zip_reader_one<R: Read + Seek>(reader: R, key: &str) -> Result<Hist, String> {
    let mut zr = ZipReader::new(reader).map_err(|e| e.to_string())?;
    if !zr.contains(key) {
        return Err(format!(
            "no histogram {key:?} in UHI zip archive (available: {})",
            format_key_list(zr.names())
        ));
    }
    zr.read(key).map_err(|e| e.to_string())
}

/// Selectively read a specific subset of histograms from a UHI ZIP archive without decoding
/// unrequested entries.
pub fn load_zip_selected(path: &Path, keys: &[&str]) -> Result<BTreeMap<String, Hist>, String> {
    let mut reader = ZipReader::open(path).map_err(|e| err_at(path, e))?;
    let mut out = BTreeMap::new();
    for &key in keys {
        if !reader.contains(key) {
            return Err(err_at(
                path,
                format!(
                    "no histogram {key:?} in UHI zip archive (available: {})",
                    format_key_list(reader.names())
                ),
            ));
        }
        let h = reader.read(key).map_err(|e| err_at(path, e))?;
        out.insert(key.to_string(), h);
    }
    Ok(out)
}

/// Discover and read every Format 1.0 UHI-in-RNTuple histogram in a `.root` file via
/// [`hep_hist::root::read_rntuples`].
pub fn load_rntuples(path: &Path) -> Result<BTreeMap<String, Hist>, String> {
    let file = RootFile::open(LocalFile::open(path).map_err(|e| err_at(path, e))?)
        .map_err(|e| err_at(path, e))?;
    hep_hist::root::read_rntuples(&file).map_err(|e| err_at(path, e))
}

/// Selectively read a single Format 1.0 UHI-in-RNTuple histogram at `key` (e.g. `"h"` or
/// `"dir/h"`) from a `.root` file without reading sibling RNTuples.
pub fn load_rntuple_one(path: &Path, key: &str) -> Result<Hist, String> {
    let file = RootFile::open(LocalFile::open(path).map_err(|e| err_at(path, e))?)
        .map_err(|e| err_at(path, e))?;
    hep_hist::root::read_rntuple(&file, key).map_err(|e| err_at(path, e))
}

/// Selectively read multiple Format 1.0 UHI-in-RNTuple histograms from a `.root` file.
pub fn load_rntuples_selected(
    path: &Path,
    keys: &[&str],
) -> Result<BTreeMap<String, Hist>, String> {
    let file = RootFile::open(LocalFile::open(path).map_err(|e| err_at(path, e))?)
        .map_err(|e| err_at(path, e))?;
    let mut out = BTreeMap::new();
    for &key in keys {
        let h = hep_hist::root::read_rntuple(&file, key).map_err(|e| err_at(path, e))?;
        out.insert(key.to_string(), h);
    }
    Ok(out)
}

fn select_from_map(
    path: &Path,
    map: &mut BTreeMap<String, Hist>,
    key: Option<&str>,
) -> Result<(String, Hist), String> {
    match key {
        Some(k) => map.remove_entry(k).ok_or_else(|| {
            let names: Vec<String> = map.keys().cloned().collect();
            err_at(
                path,
                format!(
                    "no histogram {k:?} (available: {})",
                    format_key_list(&names)
                ),
            )
        }),
        None => {
            if map.len() == 1 {
                Ok(map.pop_first().expect("map has one entry"))
            } else {
                let names: Vec<String> = map.keys().cloned().collect();
                Err(err_at(
                    path,
                    format!(
                        "expected a histogram key (file has {} histograms: {})",
                        names.len(),
                        format_key_list(&names)
                    ),
                ))
            }
        }
    }
}

fn path_ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// List histogram names stored in a UHI `.json`, `.zip`, or `.root` (UHI-in-RNTuple) file.
///
/// For `.zip` archives this inspects only the central directory without decompressing entries.
pub fn list_names(path: &Path) -> Result<Vec<String>, String> {
    match path_ext_lower(path).as_str() {
        "zip" => zip_names(path),
        "json" => Ok(load_json(path)?.into_keys().collect()),
        "root" => Ok(load_rntuples(path)?.into_keys().collect()),
        ext => Err(err_at(
            path,
            format!("unsupported UHI file extension '.{ext}' (expected .json, .zip, or .root)"),
        )),
    }
}

/// Read every UHI histogram from a `.json`, `.zip`, or `.root` (UHI-in-RNTuple) file.
pub fn load_all(path: &Path) -> Result<BTreeMap<String, Hist>, String> {
    match path_ext_lower(path).as_str() {
        "json" => load_json(path),
        "zip" => load_zip(path),
        "root" => load_rntuples(path),
        ext => Err(err_at(
            path,
            format!("unsupported UHI file extension '.{ext}' (expected .json, .zip, or .root)"),
        )),
    }
}

/// Read one UHI histogram from a `.json`, `.zip`, or `.root` (UHI-in-RNTuple) file.
///
/// For `.zip` and `.root` files, supplying `Some(key)` performs selective lookup without decoding
/// sibling histograms.
pub fn load_one(path: &Path, key: Option<&str>) -> Result<(String, Hist), String> {
    match path_ext_lower(path).as_str() {
        "json" => load_json_one(path, key),
        "zip" => {
            let mut reader = ZipReader::open(path).map_err(|e| err_at(path, e))?;
            let chosen = match key {
                Some(k) => {
                    if !reader.contains(k) {
                        return Err(err_at(
                            path,
                            format!(
                                "no histogram {k:?} in UHI zip archive (available: {})",
                                format_key_list(reader.names())
                            ),
                        ));
                    }
                    k.to_string()
                }
                None => {
                    if reader.names().len() == 1 {
                        reader.names()[0].clone()
                    } else {
                        return Err(err_at(
                            path,
                            format!(
                                "expected a histogram key (UHI zip has {} histograms: {})",
                                reader.names().len(),
                                format_key_list(reader.names())
                            ),
                        ));
                    }
                }
            };
            let h = reader.read(&chosen).map_err(|e| err_at(path, e))?;
            Ok((chosen, h))
        }
        "root" => match key {
            Some(k) => Ok((k.to_string(), load_rntuple_one(path, k)?)),
            None => {
                let mut map = load_rntuples(path)?;
                select_from_map(path, &mut map, None)
            }
        },
        ext => Err(err_at(
            path,
            format!("unsupported UHI file extension '.{ext}' (expected .json, .zip, or .root)"),
        )),
    }
}

/// Selectively read multiple named UHI histograms from a `.json`, `.zip`, or `.root` file.
pub fn load_selected(path: &Path, keys: &[&str]) -> Result<BTreeMap<String, Hist>, String> {
    match path_ext_lower(path).as_str() {
        "zip" => load_zip_selected(path, keys),
        "root" => load_rntuples_selected(path, keys),
        "json" => {
            let mut all = load_json(path)?;
            let mut out = BTreeMap::new();
            for &k in keys {
                let Some(h) = all.remove(k) else {
                    let available: Vec<String> = all.keys().cloned().collect();
                    return Err(err_at(
                        path,
                        format!(
                            "no histogram {k:?} in UHI JSON (remaining available: {})",
                            format_key_list(&available)
                        ),
                    ));
                };
                out.insert(k.to_string(), h);
            }
            Ok(out)
        }
        ext => Err(err_at(
            path,
            format!("unsupported UHI file extension '.{ext}' (expected .json, .zip, or .root)"),
        )),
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
                return Err(format!(
                    "UHI numeric axis has {} edges for {bins} bins",
                    edges.len()
                ));
            }
            if edges
                .windows(2)
                .any(|w| !w[0].is_finite() || !w[1].is_finite() || w[1] <= w[0])
            {
                return Err(
                    "UHI numeric axis edges must be finite and strictly increasing".to_string(),
                );
            }
            return Ok(Self::Numeric { edges, name, label });
        }

        if let Some(cats) = axis.categories_str() {
            return Ok(Self::Categorical {
                categories: cats.to_vec(),
                name,
                label,
            });
        }

        if let Some(cats) = axis.categories_int() {
            return Ok(Self::Categorical {
                categories: cats.iter().map(ToString::to_string).collect(),
                name,
                label,
            });
        }

        Ok(Self::Categorical {
            categories: vec!["false".to_string(), "true".to_string()],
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
        if let Some(lbl) = self.label() {
            return lbl.to_string();
        }
        if let Some(nm) = self.name() {
            if !is_generic_root_axis_name(nm) {
                return nm.to_string();
            }
        }
        String::new()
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
                a.len() == b.len()
                    && a.iter()
                        .zip(b)
                        .all(|(&x, &y)| (x - y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0))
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
    let vars = variances?;
    let errs = match &h.storage {
        Storage::Weighted { .. } | Storage::Empty(StorageType::Weighted) => vars
            .iter()
            .map(|&v| {
                if v.is_finite() && v > 0.0 {
                    v.sqrt()
                } else {
                    0.0
                }
            })
            .collect(),
        Storage::Mean { .. } | Storage::Empty(StorageType::Mean) => {
            let counts = h.counts(false).unwrap_or_else(|| vec![0.0; vars.len()]);
            vars.iter()
                .zip(counts)
                .map(|(&v, n)| {
                    if v.is_finite() && v > 0.0 && n.is_finite() && n > 0.0 {
                        (v / n).sqrt()
                    } else {
                        0.0
                    }
                })
                .collect()
        }
        Storage::WeightedMean { .. } | Storage::Empty(StorageType::WeightedMean) => {
            let sum_w = h
                .sum_of_weights(false)
                .unwrap_or_else(|| vec![0.0; vars.len()]);
            let sum_w2 = h
                .sum_of_weights_squared(false)
                .unwrap_or_else(|| vec![0.0; vars.len()]);
            vars.iter()
                .zip(sum_w.into_iter().zip(sum_w2))
                .map(|(&v, (w, w2))| {
                    if v.is_finite()
                        && v > 0.0
                        && w.is_finite()
                        && w > 0.0
                        && w2.is_finite()
                        && w2 > 0.0
                    {
                        (v * w2 / (w * w)).sqrt()
                    } else {
                        0.0
                    }
                })
                .collect()
        }
        Storage::Int { .. }
        | Storage::Double { .. }
        | Storage::Empty(StorageType::Int | StorageType::Double) => return None,
    };
    Some(errs)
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
        h.validate()
            .map_err(|e| format!("invalid UHI histogram: {e}"))?;
        if h.axes.len() != 1 {
            return Err(format!(
                "expected a 1D UHI histogram, got {} axes",
                h.axes.len()
            ));
        }
        let axis = UhiAxis::from_axis(&h.axes[0])?;
        let values = h.values(false);
        let variances = h.variances(false);
        let errors = extract_errors(h, variances.as_deref());
        let name = non_empty_owned(h.name()).or_else(|| non_empty_owned(fallback_name));
        let label = non_empty_owned(h.label());
        Ok(Self {
            name,
            label,
            axis,
            values,
            variances,
            errors,
        })
    }

    /// Load a single 1D UHI histogram from a `.json`, `.zip`, or `.root` file.
    pub fn load(path: &Path, key: Option<&str>) -> Result<Self, String> {
        let (resolved_key, h) = load_one(path, key)?;
        Self::from_histogram(&h, Some(&resolved_key)).map_err(|e| err_at(path, e))
    }

    /// Preferred legend/display label: `label`, falling back to `name`, else empty.
    pub fn display_label(&self) -> String {
        self.label
            .clone()
            .or_else(|| self.name.clone())
            .unwrap_or_default()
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
        let theme = default_theme();
        let label = self.display_label();
        PanelSpec {
            id: self.name.clone(),
            title: None,
            inset: None,
            x_axis: self.to_x_axis_spec(),
            y_axis: AxisSpec {
                title: "Events / bin".to_string(),
                ..AxisSpec::default()
            },
            y2_axis: None,
            x2_axis: None,
            grid: PanelGridSpec::from_theme(theme),
            colorbar: None,
            header: None,
            legend: Some(PanelLegendSpec {
                placement: if label.is_empty() {
                    LegendPlacement::None
                } else {
                    LegendPlacement::Auto
                },
                ..PanelLegendSpec::default()
            }),
            layers: vec![self.to_hist_layer(palette_color(0))],
        }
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
    let mut grid = vec![vec![0.0; nx]; ny];
    for ix in 0..nx {
        let base = ix * ny;
        for (iy, row) in grid.iter_mut().enumerate() {
            row[ix] = flat[base + iy];
        }
    }
    grid
}

impl UhiHist2D {
    /// Extract a 2D UHI histogram, transposing row-major `(ix, iy)` storage into `values[iy][ix]`.
    pub fn from_histogram(h: &Hist, fallback_name: Option<&str>) -> Result<Self, String> {
        h.validate()
            .map_err(|e| format!("invalid UHI histogram: {e}"))?;
        if h.axes.len() != 2 {
            return Err(format!(
                "expected a 2D UHI histogram, got {} axes",
                h.axes.len()
            ));
        }
        let x_axis = UhiAxis::from_axis(&h.axes[0])?;
        let y_axis = UhiAxis::from_axis(&h.axes[1])?;
        let nx = x_axis.bins();
        let ny = y_axis.bins();
        let flat_vals = h.values(false);
        let flat_vars = h.variances(false);
        let flat_errs = extract_errors(h, flat_vars.as_deref());

        let values = transpose_2d(&flat_vals, nx, ny);
        let variances = flat_vars.as_deref().map(|v| transpose_2d(v, nx, ny));
        let errors = flat_errs.as_deref().map(|e| transpose_2d(e, nx, ny));
        let name = non_empty_owned(h.name()).or_else(|| non_empty_owned(fallback_name));
        let label = non_empty_owned(h.label());

        Ok(Self {
            name,
            label,
            x_axis,
            y_axis,
            values,
            variances,
            errors,
        })
    }

    /// Load a single 2D UHI histogram from a `.json`, `.zip`, or `.root` file.
    pub fn load(path: &Path, key: Option<&str>) -> Result<Self, String> {
        let (resolved_key, h) = load_one(path, key)?;
        Self::from_histogram(&h, Some(&resolved_key)).map_err(|e| err_at(path, e))
    }

    /// Preferred title/display label: `label`, falling back to `name`, else empty.
    pub fn display_label(&self) -> String {
        self.label
            .clone()
            .or_else(|| self.name.clone())
            .unwrap_or_default()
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
        let theme = default_theme();
        let title = self.display_label();
        PanelSpec {
            id: self.name.clone(),
            title: (!title.is_empty()).then_some(title),
            inset: None,
            x_axis: self.to_x_axis_spec(),
            y_axis: self.to_y_axis_spec(),
            y2_axis: None,
            x2_axis: None,
            grid: PanelGridSpec::from_theme(theme),
            colorbar: Some(ColorbarSpec {
                show: true,
                title: "Events".to_string(),
                ..ColorbarSpec::default()
            }),
            header: None,
            legend: Some(PanelLegendSpec {
                placement: LegendPlacement::None,
                ..PanelLegendSpec::default()
            }),
            layers: vec![self.to_heatmap_layer()],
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
        Self::from_histogram(&h, Some(&resolved_key)).map_err(|e| err_at(path, e))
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

fn single_panel_figure(panel: PanelSpec) -> FigureSpec {
    let theme = default_theme();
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
        theme,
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

/// Build a Scene [`LayerKind::HistStack`] from compatible 1D UHI histograms, computing the total
/// uncertainty band in quadrature when any histogram provides variances/errors.
pub fn stack_layer(hists: &[&UhiHist1D], colors: Option<&[Color]>) -> Result<Layer, String> {
    let Some((&first, rest)) = hists.split_first() else {
        return Err("cannot build a histogram stack from an empty list".to_string());
    };
    for (i, &h) in rest.iter().enumerate() {
        check_compatible_1d(first, h, i + 1)?;
    }

    let n = first.bins();
    let mut series = Vec::with_capacity(hists.len());
    let mut sum_var = vec![0.0; n];
    let mut any_var = false;

    for (i, &h) in hists.iter().enumerate() {
        let color = colors
            .filter(|c| !c.is_empty())
            .map_or_else(|| palette_color(i), |c| c[i % c.len()]);
        series.push(h.to_stack_series(color));
        if let Some(ref errs) = h.errors {
            any_var = true;
            for (dst, &e) in sum_var.iter_mut().zip(errs) {
                if e.is_finite() && e > 0.0 {
                    *dst += e * e;
                }
            }
        }
    }

    let uncertainty = any_var.then(|| {
        let tot_err: Vec<f64> = sum_var.into_iter().map(f64::sqrt).collect();
        StackUncertaintySpec {
            label: "Stat. unc.".to_string(),
            errors_lo: tot_err.clone(),
            errors_hi: tot_err,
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
    let Some((&first, rest)) = hists.split_first() else {
        return Err("cannot build an overlay figure from an empty list".to_string());
    };
    for (i, &h) in rest.iter().enumerate() {
        check_compatible_1d(first, h, i + 1)?;
    }

    let layers: Vec<Layer> = hists
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let mut layer = h.to_hist_layer(palette_color(i));
            layer.zorder = 5.0 + i as f64 * 0.1;
            layer
        })
        .collect();

    let theme = default_theme();
    let panel = PanelSpec {
        id: Some("overlay".to_string()),
        title: None,
        inset: None,
        x_axis: first.to_x_axis_spec(),
        y_axis: AxisSpec {
            title: "Events / bin".to_string(),
            ..AxisSpec::default()
        },
        y2_axis: None,
        x2_axis: None,
        grid: PanelGridSpec::from_theme(theme),
        colorbar: None,
        header: None,
        legend: Some(PanelLegendSpec {
            placement: LegendPlacement::Auto,
            ..PanelLegendSpec::default()
        }),
        layers,
    };
    Ok(single_panel_figure(panel))
}

/// Compose a Data/MC stacked [`FigureSpec`] from 1D UHI background histograms, optional observed
/// data, and optional signal overlays.
pub fn data_mc_figure_spec(
    backgrounds: &[&UhiHist1D],
    data: Option<&UhiHist1D>,
    signals: &[&UhiHist1D],
) -> Result<FigureSpec, String> {
    let reference = backgrounds
        .first()
        .copied()
        .or(data)
        .or_else(|| signals.first().copied())
        .ok_or_else(|| "data_mc_figure_spec requires at least one histogram".to_string())?;

    let mut layers = Vec::new();
    if !backgrounds.is_empty() {
        layers.push(stack_layer(backgrounds, None)?);
    }
    for (i, &sig) in signals.iter().enumerate() {
        check_compatible_1d(reference, sig, i)?;
        let mut layer = sig.to_hist_layer(palette_color(backgrounds.len() + i));
        if let LayerKind::Hist {
            ref mut style,
            ref mut error_style,
            ..
        } = layer.kind
        {
            *style = LineStyle::Dashed;
            *error_style = HistErrorStyle::None;
        }
        layer.zorder = 7.0 + i as f64 * 0.1;
        layers.push(layer);
    }
    if let Some(d) = data {
        check_compatible_1d(reference, d, 0)?;
        layers.push(d.to_data_layer());
    }

    let theme = default_theme();
    let panel = PanelSpec {
        id: Some("yield".to_string()),
        title: None,
        inset: None,
        x_axis: reference.to_x_axis_spec(),
        y_axis: AxisSpec {
            title: "Events / bin".to_string(),
            ..AxisSpec::default()
        },
        y2_axis: None,
        x2_axis: None,
        grid: PanelGridSpec::from_theme(theme),
        colorbar: None,
        header: None,
        legend: Some(PanelLegendSpec {
            placement: LegendPlacement::Auto,
            ..PanelLegendSpec::default()
        }),
        layers,
    };
    Ok(single_panel_figure(panel))
}

// ---------------------------------------------------------------------------
// Mapping UHI histograms into `crate::shapes` (`Shapes` / `Fit` / `Channel`)
// ---------------------------------------------------------------------------

/// Build one channel directory's `(channel_name, Channel)` entries from its 1D UHI process/data
/// histograms.
fn channels_from_group(
    channel_prefix: Option<&str>,
    entries: &[(String, UhiHist1D)],
) -> Result<Vec<(String, Channel)>, String> {
    let Some((first_name, first)) = entries.first() else {
        return Ok(Vec::new());
    };
    let n = first.bins();
    for (proc_name, h) in entries.iter().skip(1) {
        if h.bins() != n {
            return Err(format!(
                "{proc_name} has {} bins and {first_name} has {n}",
                h.bins()
            ));
        }
    }

    let bin_names: Vec<String> = match &first.axis {
        UhiAxis::Categorical { categories, .. } => match channel_prefix {
            Some(prefix) => categories
                .iter()
                .map(|c| format!("{prefix}__{c}"))
                .collect(),
            None => categories.clone(),
        },
        UhiAxis::Numeric { .. } => {
            let prefix = channel_prefix
                .map(str::to_string)
                .or_else(|| {
                    first
                        .axis
                        .name()
                        .filter(|nm| !is_generic_root_axis_name(nm))
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "ch".to_string());
            if n == 1 {
                vec![prefix]
            } else {
                (1..=n).map(|k| format!("{prefix}__b{k}")).collect()
            }
        }
    };

    let mut out = Vec::with_capacity(n);
    for (k, ch_name) in bin_names.into_iter().enumerate() {
        let mut ch = Channel::default();
        for (proc_name, h) in entries {
            let val = h.values[k];
            if is_data_process(proc_name) {
                let (err_lo, err_hi) = match &h.errors {
                    Some(errs) => (errs[k], errs[k]),
                    None => garwood(val),
                };
                ch.data = Some(Data {
                    value: val,
                    err_lo,
                    err_hi,
                });
            } else {
                let error = match &h.errors {
                    Some(errs) => errs[k],
                    None => {
                        if val.is_finite() {
                            val.abs().sqrt()
                        } else {
                            0.0
                        }
                    }
                };
                ch.processes.push(Yield {
                    name: proc_name.clone(),
                    value: val,
                    error,
                });
            }
        }
        out.push((ch_name, ch));
    }
    Ok(out)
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
    if histograms.is_empty() {
        return Err(format!("{source}: no UHI histograms found"));
    }

    // Detect hierarchical `<fit>/<channel>/<process>` layout.
    let mut by_fit: BTreeMap<String, BTreeMap<String, Vec<(String, UhiHist1D)>>> = BTreeMap::new();
    let mut has_fit_prefix = false;
    let mut has_channel_prefix = false;

    for key in histograms.keys() {
        let parts: Vec<&str> = key.split('/').collect();
        if parts.len() >= 3 && fit_name(parts[0]).is_some() {
            has_fit_prefix = true;
        } else if parts.len() == 2 {
            has_channel_prefix = true;
        }
    }

    if has_fit_prefix {
        for (key, h) in histograms {
            let parts: Vec<&str> = key.split('/').collect();
            if parts.len() < 3 {
                return Err(format!(
                    "{source}: key {key:?} does not match <fit>/<channel>/<process>"
                ));
            }
            let Some(canonical_fit) = fit_name(parts[0]) else {
                return Err(format!(
                    "{source}: unknown fit directory {:?} in key {key:?}",
                    parts[0]
                ));
            };
            let proc_name = parts[parts.len() - 1].to_string();
            let ch_dir = parts[1..parts.len() - 1].join("/");
            let h1 = UhiHist1D::from_histogram(h, Some(&proc_name))
                .map_err(|e| format!("{source}: {key}: {e}"))?;
            by_fit
                .entry(canonical_fit.to_string())
                .or_default()
                .entry(ch_dir)
                .or_default()
                .push((proc_name, h1));
        }

        let requested: Vec<&str> = if fits.is_empty() {
            by_fit.keys().map(String::as_str).collect()
        } else {
            fits.to_vec()
        };

        let available: Vec<String> = by_fit.keys().cloned().collect();
        let mut shapes = Shapes {
            source: source.clone(),
            ..Shapes::default()
        };

        for fit in requested {
            let canonical = fit_name(fit).unwrap_or(fit);
            let Some(ch_dirs) = by_fit.get(canonical) else {
                return Err(format!(
                    "{source}: no fit {canonical:?} in UHI histograms (it has: {})",
                    available.join(", ")
                ));
            };
            let mut out = Fit {
                channels: HashMap::new(),
            };
            let mut names = Vec::new();
            for (ch_dir, entries) in ch_dirs {
                let built = channels_from_group(Some(ch_dir), entries)
                    .map_err(|e| format!("{source}: {canonical}/{ch_dir}: {e}"))?;
                for (ch_name, ch) in built {
                    if out.channels.insert(ch_name.clone(), ch).is_some() {
                        return Err(format!(
                            "{source}: {canonical}: two channels are named {ch_name}"
                        ));
                    }
                    names.push(ch_name);
                }
            }
            if shapes.channels.is_empty() {
                shapes.channels = names;
            }
            shapes.fits.push((canonical.to_string(), out));
        }
        return Ok(shapes);
    }

    // Single-fit layout: either `<channel>/<process>` or flat `<process>`.
    if fits.len() > 1 {
        return Err(format!(
            "{source}: UHI histograms hold a single fit (no fit prefix); pass a single fit name instead of {}",
            fits.join(", ")
        ));
    }
    let fit_label = fits
        .first()
        .map(|&f| fit_name(f).unwrap_or(f))
        .unwrap_or("prefit")
        .to_string();

    let mut out = Fit {
        channels: HashMap::new(),
    };
    let mut channel_order = Vec::new();

    if has_channel_prefix {
        let mut by_channel: BTreeMap<String, Vec<(String, UhiHist1D)>> = BTreeMap::new();
        for (key, h) in histograms {
            let Some((ch_dir, proc_name)) = key.rsplit_once('/') else {
                return Err(format!(
                    "{source}: key {key:?} does not match <channel>/<process>"
                ));
            };
            let h1 = UhiHist1D::from_histogram(h, Some(proc_name))
                .map_err(|e| format!("{source}: {key}: {e}"))?;
            by_channel
                .entry(ch_dir.to_string())
                .or_default()
                .push((proc_name.to_string(), h1));
        }
        for (ch_dir, entries) in &by_channel {
            let built = channels_from_group(Some(ch_dir), entries)
                .map_err(|e| format!("{source}: {ch_dir}: {e}"))?;
            for (ch_name, ch) in built {
                if out.channels.insert(ch_name.clone(), ch).is_some() {
                    return Err(format!("{source}: two channels are named {ch_name}"));
                }
                channel_order.push(ch_name);
            }
        }
    } else {
        let mut entries = Vec::with_capacity(histograms.len());
        for (key, h) in histograms {
            let h1 = UhiHist1D::from_histogram(h, Some(key))
                .map_err(|e| format!("{source}: {key}: {e}"))?;
            entries.push((key.clone(), h1));
        }
        let built = channels_from_group(None, &entries).map_err(|e| format!("{source}: {e}"))?;
        for (ch_name, ch) in built {
            if out.channels.insert(ch_name.clone(), ch).is_some() {
                return Err(format!("{source}: two channels are named {ch_name}"));
            }
            channel_order.push(ch_name);
        }
    }

    Ok(Shapes {
        source,
        channels: channel_order,
        fits: vec![(fit_label, out)],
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
    use hep_hist::Axis;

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
