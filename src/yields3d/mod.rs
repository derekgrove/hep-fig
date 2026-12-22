//! Interactive and static 3D/2D visualization of per-bin, per-process yields (`yields.json`).
//!
//! Loads arbitrary HEP `yields.json` files (scalars, `[yield, err]`, `[raw, yield, err]`,
//! `{"nominal": ...}`, named-key objects, single-era or multi-era `"eras"`), parses structured bin
//! metadata (KU, legacy Combine, generic `key=val` / HEP intervals, inline `"bin_meta"`, and
//! `--bins` overrides), classifies backgrounds, truth-split fakes, and signals, and emits either:
//! - a self-contained interactive Yield Table, 3D, and 2D HTML report ([`html`]), or
//! - a static side-by-side 3D vector/raster figure ([`render_static`]) via [`crate::render::Canvas`].

pub mod compare;
pub mod html;
pub mod limits;
pub mod render_static;

pub use compare::{extract_html_payload_json, VariantData};
pub use limits::{
    compute_exclusion_contours, default_model_axis_ranges, LimitCurve, LimitModelData, LimitPoint,
    LimitsData,
};

/// Default high-contrast palette for multi-ID comparison variants and merged exclusion curves.
pub const VARIANT_PALETTE: [&str; 6] = [
    "#1F2937", "#0072B2", "#D55E00", "#009E73", "#7B2CBF", "#CC79A7",
];

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::{json, Value};

use crate::cutflow::{Yield, Yields};
use crate::groups::wildcard;
use crate::render::Color;
use crate::stack;

/// Structured kinematic and topological metadata extracted for one analysis bin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinMeta {
    pub region: String,
    pub is_sideband: bool,
    pub tier: String,
    pub category: String,
    pub ptisr: String,
    pub risr: String,
    pub mperp: String,
    pub lephad: String,
    /// Arbitrary analysis-specific bin attributes (from inline `"bin_meta"`, `--bins`, or generic bin names).
    pub attrs: BTreeMap<String, String>,
}

impl Default for BinMeta {
    fn default() -> Self {
        Self {
            region: "All".into(),
            is_sideband: false,
            tier: "All".into(),
            category: "all".into(),
            ptisr: "all".into(),
            risr: "all".into(),
            mperp: "all".into(),
            lephad: "all".into(),
            attrs: BTreeMap::new(),
        }
    }
}

/// Display metadata and classification for a background process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub key: String,
    pub label: String,
    pub color: String,
    pub is_fake: bool,
}

/// Parsed metadata for a signal hypothesis.
#[derive(Debug, Clone, PartialEq)]
pub struct SignalInfo {
    pub key: String,
    pub model: String,
    pub point: String,
    pub m_parent: Option<f64>,
    pub delta_m: Option<f64>,
    pub label: String,
    pub color: String,
}

/// Which background partition to display in the Background 3D panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BkgMode {
    /// Stack by physics process (`top`, `boson`, `diboson`, `triboson`, ...).
    Process,
    /// Stack by truth lepton origin (`prompt`, `LF_electron`, `HF_electron`, `LF_muon`, `HF_muon`, ...).
    Fake,
}

impl BkgMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "process" | "proc" | "by_process" | "sm" => Some(Self::Process),
            "fake" | "fakes" | "by_fake" | "origin" | "truth" => Some(Self::Fake),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Process => "process",
            Self::Fake => "fake",
        }
    }
}

/// Metadata for one data-taking era in a multi-era dataset.
#[derive(Debug, Clone, PartialEq)]
pub struct EraInfo {
    pub key: String,
    pub lumi: Option<f64>,
}

/// Accumulated `(raw, weighted yield, variance)` triple for one background component in one bin & era.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct YieldTriple {
    pub raw: f64,
    pub value: f64,
    pub err_sq: f64,
}

impl YieldTriple {
    pub fn add(&mut self, raw: f64, value: f64, err: f64) {
        if raw.is_finite() {
            self.raw += raw;
        }
        if value.is_finite() {
            self.value += value;
        }
        if err.is_finite() {
            self.err_sq += err * err;
        }
    }

    pub fn error(self) -> f64 {
        self.err_sq.sqrt()
    }

    pub fn is_nonzero(self) -> bool {
        self.raw > 0.0 || self.value != 0.0 || self.err_sq > 0.0
    }
}

/// Per-era sparse background triples for both `By Process` (`proc`) and `By Fake` (`fake`) partitions.
#[derive(Debug, Clone, PartialEq)]
pub struct EraBkgData {
    pub era: String,
    /// `proc[proc_idx]` holds `(bin_idx, YieldTriple)` for non-zero bins, sorted by `bin_idx`.
    pub proc: Vec<Vec<(usize, YieldTriple)>>,
    /// `fake[fake_idx]` holds `(bin_idx, YieldTriple)` for non-zero bins, sorted by `bin_idx`.
    pub fake: Vec<Vec<(usize, YieldTriple)>>,
}

/// One sparse signal yield record `(bin_idx, raw, value, err)` for a single `(signal, era)` slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignalRecord {
    pub bin_idx: u16,
    pub raw: u32,
    pub value: f64,
    pub err: f64,
}

/// One sorted analysis bin with its background breakdowns, totals, and signal yields (summed across eras).
#[derive(Debug, Clone, PartialEq)]
pub struct BinEntry {
    pub bin: String,
    pub meta: BinMeta,
    pub bkg: BTreeMap<String, f64>,
    pub bkg_by_fake: BTreeMap<String, f64>,
    pub bkg_err: f64,
    pub total_bkg: f64,
    pub total_fakes: f64,
    pub signals: BTreeMap<String, f64>,
    pub data: Option<f64>,
}

/// Optional vertical reference marker line on a 1D in-bin kinematic histogram.
#[derive(Debug, Clone, PartialEq)]
pub struct HistVline {
    pub x: f64,
    pub label: String,
    pub color: String,
}

/// Definition of one 1D kinematic variable stored inside [`BinHistsData`].
#[derive(Debug, Clone, PartialEq)]
pub struct HistVariable {
    pub key: String,
    pub label: String,
    pub xlabel: String,
    pub ylabel_unit: String,
    pub edges: Vec<f64>,
    pub vlines: Vec<HistVline>,
    pub slot_offset: u8,
    pub n_slots: u8,
}

/// One sparse background histogram entry for a single analysis bin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BinHistBkgRecord {
    pub era_idx: u8,
    /// `bit7 = 0` -> `proc_idx` (`0..127`), `bit7 = 1` -> `fake_idx` (`0..127`).
    pub part_comp: u8,
    /// Flattened histogram slot `var.slot_offset + hbin`.
    pub flat_hbin: u8,
    pub value: f64,
}

/// Compact quantized 1D signal kinematic shapes for one `(signal, bin)` pair.
#[derive(Debug, Clone, PartialEq)]
pub struct BinHistSigPair {
    pub bin_idx: u16,
    /// Average entries per event (`total_lep_for_var0 / bin_total_sig_yield`, default `1.0`).
    pub mult: f64,
    /// Sorted `(flat_hbin, q)` pairs with `1 <= q <= 255`.
    pub entries: Vec<(u8, u8)>,
}

/// Parsed 1D in-bin kinematic distributions for background (by era & partition) and signals.
#[derive(Debug, Clone, PartialEq)]
pub struct BinHistsData {
    pub variables: Vec<HistVariable>,
    pub total_slots: u8,
    /// Per-bin background histogram records (`len == n_bins`).
    pub bkg_per_bin: Vec<Vec<BinHistBkgRecord>>,
    /// Per-signal sorted `(bin_idx, mult, entries)` pairs (`len == n_signals`).
    pub sig_per_signal: Vec<Vec<BinHistSigPair>>,
}

/// Options controlling how a `yields.json` input (single-era or multi-era) is loaded and classified.
#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    pub signal_patterns: Vec<String>,
    pub processes_file: Option<PathBuf>,
    pub bins_file: Option<PathBuf>,
    /// Optional path to a `.json` or `.json.gz` file providing 1D in-bin kinematic distributions.
    pub hists_file: Option<PathBuf>,
    /// Optional path to a 95% CL expected limits JSON file (`.json` or `.json.gz`).
    pub limits_file: Option<PathBuf>,
    /// Optional explicit per-era `(era_name, file_path)` pairs from repeatable `--era NAME=FILE`.
    pub era_files: Vec<(String, PathBuf)>,
}

/// Display and default-selection options for the serialized JSON payload / HTML viewer.
#[derive(Debug, Clone)]
pub struct PayloadOptions {
    pub title: String,
    pub subtitle: String,
    pub cms_label: Option<String>,
    pub lumi_label: String,
    pub energy_label: Option<String>,
    pub sideband_label: Option<String>,
    pub region: Option<String>,
    pub tier: Option<String>,
    pub signal_select: Option<String>,
    pub bkg_mode: Option<BkgMode>,
    pub default_view: String,
    pub theme: String,
    pub log_z: bool,
    pub match_z: bool,
}

impl Default for PayloadOptions {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            cms_label: None,
            lumi_label: String::new(),
            energy_label: None,
            sideband_label: None,
            region: None,
            tier: None,
            signal_select: None,
            bkg_mode: None,
            default_view: "table".into(),
            theme: "cms_light".into(),
            log_z: false,
            match_z: false,
        }
    }
}

/// Fully parsed and sorted yields dataset ready for interactive HTML or static 3D rendering.
#[derive(Debug, Clone)]
pub struct Yields3dDataset {
    /// Explicit data-taking eras (empty for single-era flat `yields.json` inputs).
    pub eras: Vec<EraInfo>,
    /// Optional collision energy string (e.g. `"13 TeV"`).
    pub energy_label: Option<String>,
    /// Optional top-level title embedded in the input JSON.
    pub file_title: Option<String>,
    /// Optional top-level subtitle embedded in the input JSON.
    pub file_subtitle: Option<String>,
    /// Optional top-level experiment/CMS label embedded in the input JSON (including `Some("")`).
    pub file_cms_label: Option<String>,
    /// Optional top-level luminosity label embedded in the input JSON, compare spec, or stitched HTML.
    pub file_lumi_label: Option<String>,
    /// Optional top-level sideband terminology override embedded in the input JSON.
    pub file_sideband_label: Option<String>,
    /// Whether the input supplied raw counts with at least one `raw > 0`.
    pub has_raw: bool,
    /// Whether the input supplied uncertainties with at least one `err > 0`.
    pub has_err: bool,
    pub processes: Vec<ProcessInfo>,
    pub fakes: Vec<ProcessInfo>,
    pub signals: Vec<SignalInfo>,
    pub bins: Vec<BinEntry>,
    /// Per-era sparse background triples (`len == eras.len().max(1)`).
    pub bkg_eras: Vec<EraBkgData>,
    /// Per-(signal, era) sparse signal records indexed at `sig_idx * n_eras + era_idx`, sorted by `bin_idx`.
    pub signal_records: Vec<Vec<SignalRecord>>,
    /// Optional 1D in-bin kinematic distributions (from `--hists` or inline `"bin_hists"`).
    pub bin_hists: Option<BinHistsData>,
    /// Optional 95% CL expected exclusion limits and extracted `r_exp = 1.0` contour polylines.
    pub limits: Option<LimitsData>,
    /// Default variant ID when loaded in multi-ID comparison mode (`--compare` / `--stitch`).
    pub default_variant: Option<String>,
    /// Aligned multi-ID comparison variants (empty for single-ID datasets).
    pub variants: Vec<VariantData>,
    pub has_data: bool,
}

/// Default publication colours for signal hypotheses (vivid vermilion/coral first, distinct high-contrast hues after).
const SIGNAL_PALETTE: [&str; 8] = [
    "#D94E28", "#7B2CBF", "#0F766E", "#1D4ED8", "#B45309", "#BE123C", "#0369A1", "#4D7C0F",
];

fn default_signal_color(sig: &SignalInfo, idx: usize) -> &'static str {
    let m = sig.model.to_ascii_lowercase();
    let k = sig.key.to_ascii_lowercase();
    if m.starts_with("tslep") || k.starts_with("tslep") {
        "#D94E28"
    } else if m.starts_with("tchiwz") || k.starts_with("tchiwz") {
        "#7B2CBF"
    } else if m.starts_with("tchiww") || k.starts_with("tchiww") {
        "#0F766E"
    } else {
        SIGNAL_PALETTE[idx % SIGNAL_PALETTE.len()]
    }
}

/// Built-in publication defaults for truth-split prompt/fake naming conventions.
const TRUTH_FAKE_DEFAULTS: [(&str, &str, &str); 5] = [
    ("prompt", "Prompt", "#4E79A7"),
    ("LF_electron", "LF fake e\u{00B1}", "#F28E2B"),
    ("HF_electron", "HF fake e\u{00B1}", "#E15759"),
    ("LF_muon", "LF fake \u{03BC}\u{00B1}", "#59A14F"),
    ("HF_muon", "HF fake \u{03BC}\u{00B1}", "#B07AA1"),
];

/// Fallback colour table when a process is absent from both `processes.toml` and user overrides.
const DEFAULT_FALLBACK_COLORS: [&str; 10] = [
    "#4E79A7", "#F28E2B", "#E15759", "#76B7B2", "#59A14F", "#EDC948", "#B07AA1", "#FF9DA7",
    "#9C755F", "#BAB0AC",
];

struct ProcessStyleTable {
    labels: HashMap<String, String>,
    colors: HashMap<String, String>,
    user_labels: HashMap<String, String>,
    user_colors: HashMap<String, String>,
    fallback: Vec<String>,
}

impl ProcessStyleTable {
    fn load(custom: Option<&Path>) -> Result<Self, String> {
        let mut t = Self {
            labels: HashMap::new(),
            colors: HashMap::new(),
            user_labels: HashMap::new(),
            user_colors: HashMap::new(),
            fallback: DEFAULT_FALLBACK_COLORS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        };
        Self::parse_toml(include_str!("../styles/ku/processes.toml"), &mut t, false)?;
        for &(key, label, color) in &TRUTH_FAKE_DEFAULTS {
            t.labels.insert(key.into(), label.into());
            t.colors.insert(key.into(), color.into());
        }
        if let Some(path) = custom {
            let text =
                std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            Self::parse_toml(&text, &mut t, true)
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(t)
    }

    fn parse_toml(text: &str, into: &mut Self, is_user: bool) -> Result<(), String> {
        let v: toml::Value = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
        if let Some(arr) = v.get("fallback").and_then(|f| f.as_array()) {
            let parsed: Vec<String> = arr
                .iter()
                .filter_map(|c| c.as_str())
                .filter(|c| Color::hex(c).is_some())
                .map(normalize_hex)
                .collect();
            if !parsed.is_empty() {
                into.fallback = parsed;
            }
        }
        if let Some(procs) = v.get("process").and_then(|p| p.as_table()) {
            for (name, entry) in procs {
                if let Some(label) = entry.get("label").and_then(|l| l.as_str()) {
                    let clean = if is_user {
                        label.to_string()
                    } else {
                        tlatex_to_unicode(label)
                    };
                    into.labels.insert(name.clone(), clean.clone());
                    if is_user {
                        into.user_labels.insert(name.clone(), clean);
                    }
                }
                if let Some(col) = entry.get("color").and_then(|c| c.as_str()) {
                    if Color::hex(col).is_none() {
                        return Err(format!("process {name}: color '{col}' is not #rrggbb"));
                    }
                    let hex = normalize_hex(col);
                    into.colors.insert(name.clone(), hex.clone());
                    if is_user {
                        into.user_colors.insert(name.clone(), hex);
                    }
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn normalize_hex(hex: &str) -> String {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 3 {
        let mut out = String::with_capacity(7);
        out.push('#');
        for ch in s.chars() {
            let up = ch.to_ascii_uppercase();
            out.push(up);
            out.push(up);
        }
        out
    } else {
        format!("#{}", s.to_ascii_uppercase())
    }
}

/// Convert common ROOT `#` TLatex tokens in built-in process labels into clean Unicode for JSON/HTML.
pub fn tlatex_to_unicode(s: &str) -> String {
    let mut out = s.to_string();
    let replacements = [
        ("#bar{t}", "t\u{0304}"),
        ("#bar{q}", "q\u{0304}"),
        ("#bar{b}", "b\u{0304}"),
        ("^{#pm}", "\u{00B1}"),
        ("^{#mp}", "\u{2213}"),
        ("^{+}", "\u{207A}"),
        ("^{-}", "\u{207B}"),
        ("^{-1}", "\u{207B}\u{00B9}"),
        ("#pm", "\u{00B1}"),
        ("#mp", "\u{2213}"),
        ("#mu", "\u{03BC}"),
        ("#gamma", "\u{03B3}"),
        ("#tau", "\u{03C4}"),
        ("#nu", "\u{03BD}"),
        ("#Delta", "\u{0394}"),
        ("#Sigma", "\u{03A3}"),
        ("#infty", "\u{221E}"),
        ("#rightarrow", "\u{2192}"),
        ("#to", "\u{2192}"),
        ("#times", "\u{00D7}"),
        ("#perp", "\u{22A5}"),
    ];
    for (from, to) in replacements {
        out = out.replace(from, to);
    }
    // Strip simple `#bf{...}` / `#it{...}` wrappers
    for tag in ["#bf{", "#it{", "#mbox{"] {
        while let Some(pos) = out.find(tag) {
            let after = pos + tag.len();
            if let Some(rel_end) = out[after..].find('}') {
                let end = after + rel_end;
                let inner = out[after..end].to_string();
                out.replace_range(pos..=end, &inner);
            } else {
                break;
            }
        }
    }
    out
}

/// Format a number cleanly without trailing `.0` (e.g. `250.0` -> `"250"`, `2.5` -> `"2.5"`).
pub(crate) fn fmt_compact_num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let rounded = (v * 1e6).round() / 1e6;
    if (rounded - rounded.round()).abs() < 1e-6 {
        format!("{}", rounded.round() as i64)
    } else {
        let s = format!("{rounded:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Whether a process name is a data histogram.
pub fn is_data_process(name: &str) -> bool {
    name.contains("data") || name.contains("Data")
}

/// Whether a process name is a Combine / framework summary row (`total`, `total_background`, etc.).
fn is_summary_process(name: &str) -> bool {
    matches!(
        name,
        "total" | "total_background" | "total_signal" | "Total" | "Total Bkg"
    ) || name.starts_with("total_")
}

/// Whether a process name should be classified as a signal hypothesis.
pub fn is_signal_process(name: &str, patterns: &[String]) -> bool {
    if !patterns.is_empty() {
        return stack::is_signal_with(name, patterns);
    }
    if stack::is_signal(name) {
        return true;
    }
    name.starts_with("TSlep")
        || name.starts_with("TChi")
        || name.starts_with("SMS_")
        || (name.contains(':') && name.contains("SMS_"))
        || name.starts_with("Cascades")
}

/// Whether a background process represents nonprompt / fake leptons.
pub fn is_fake_process(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with("LF_")
        || name.starts_with("HF_")
        || lower == "lf"
        || lower == "hf"
        || lower.contains("fake")
}

/// Normalize a truth-origin token (`prompt`, `LF_electron`, `HF_electron`, `LF_muon`, `HF_muon`)
/// case-insensitively to its canonical key.
fn canonical_truth_source(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "prompt" => Some("prompt"),
        "lf_electron" => Some("LF_electron"),
        "hf_electron" => Some("HF_electron"),
        "lf_muon" => Some("LF_muon"),
        "hf_muon" => Some("HF_muon"),
        _ => None,
    }
}

/// Split a joint `<proc>__<source>` key into `(proc, canonical_source)` when `<source>` is a
/// recognized lepton-origin token (`prompt`, `LF_electron`, `HF_electron`, `LF_muon`, `HF_muon`).
pub fn split_joint_process_source(name: &str) -> Option<(&str, &'static str)> {
    let (proc_part, src_part) = name.rsplit_once("__")?;
    if proc_part.is_empty() {
        return None;
    }
    let src = canonical_truth_source(src_part)?;
    Some((proc_part, src))
}

/// Parse two trailing positive integer tokens from an underscore-delimited string, converting
/// KU `0.01 GeV` SMS encodings (`>= 5000`, e.g. `25000_24500`) to GeV (`250.0`, `245.0`).
fn parse_mass_pair(s: &str) -> Option<(f64, f64)> {
    let parts: Vec<&str> = s.split('_').collect();
    if parts.len() < 2 {
        return None;
    }
    let a: f64 = parts[parts.len() - 2].parse().ok()?;
    let b: f64 = parts[parts.len() - 1].parse().ok()?;
    if !(a.is_finite() && b.is_finite() && a > 0.0 && b >= 0.0 && a >= b) {
        return None;
    }
    // Check both tokens are pure digits so we don't parse e.g. floats inadvertently
    if !parts[parts.len() - 2]
        .bytes()
        .all(|c| c.is_ascii_digit())
        || !parts[parts.len() - 1]
            .bytes()
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    if a >= 5000.0 {
        Some((a / 100.0, b / 100.0))
    } else {
        Some((a, b))
    }
}

/// Parse structured signal model, point, parent mass, mass splitting, and display label from a key.
pub fn parse_signal_info(key: &str, color: &str) -> SignalInfo {
    // 1. Colon-separated: "TSlepSlep:SMS_25000_24500"
    if let Some((lhs, rhs)) = key.split_once(':') {
        let model = lhs.trim().to_string();
        let point = rhs.trim().to_string();
        if let Some((mp, mc)) = parse_mass_pair(&point) {
            let dm = ((mp - mc) * 1e6).round() / 1e6;
            let label = format!(
                "{model} ({}, \u{0394}m={})",
                fmt_compact_num(mp),
                fmt_compact_num(dm)
            );
            return SignalInfo {
                key: key.to_string(),
                model,
                point,
                m_parent: Some(mp),
                delta_m: Some(dm),
                label,
                color: color.to_string(),
            };
        }
        return SignalInfo {
            key: key.to_string(),
            model: if model.is_empty() {
                "Signal".into()
            } else {
                model
            },
            point: if point.is_empty() {
                key.to_string()
            } else {
                point
            },
            m_parent: None,
            delta_m: None,
            label: key.to_string(),
            color: color.to_string(),
        };
    }

    // 2. Embedded `_SMS_`: e.g. "SMS_TSlepSleppreUL_SMS_100_95"
    if let Some(pos) = key.find("_SMS_") {
        let raw_model = key[..pos].trim_start_matches("SMS_");
        let model = if raw_model.is_empty() {
            "SMS".to_string()
        } else {
            raw_model.to_string()
        };
        let point = key[pos + 1..].to_string(); // "SMS_100_95"
        if let Some((mp, mc)) = parse_mass_pair(&point) {
            let dm = ((mp - mc) * 1e6).round() / 1e6;
            let label = format!(
                "{model} ({}, \u{0394}m={})",
                fmt_compact_num(mp),
                fmt_compact_num(dm)
            );
            return SignalInfo {
                key: key.to_string(),
                model,
                point,
                m_parent: Some(mp),
                delta_m: Some(dm),
                label,
                color: color.to_string(),
            };
        }
    }

    // 3. Underscore-delimited with trailing mass pair: e.g. "TSlepSlep_250_245", "SMS_25000_24500"
    if let Some((mp, mc)) = parse_mass_pair(key) {
        let parts: Vec<&str> = key.split('_').collect();
        let prefix = parts[..parts.len() - 2].join("_");
        let model = if prefix.is_empty() {
            "Signal".to_string()
        } else {
            prefix
        };
        let point = if key.starts_with("SMS_") {
            key.to_string()
        } else {
            format!("{}_{}", parts[parts.len() - 2], parts[parts.len() - 1])
        };
        let dm = ((mp - mc) * 1e6).round() / 1e6;
        let label = format!(
            "{model} ({}, \u{0394}m={})",
            fmt_compact_num(mp),
            fmt_compact_num(dm)
        );
        return SignalInfo {
            key: key.to_string(),
            model,
            point,
            m_parent: Some(mp),
            delta_m: Some(dm),
            label,
            color: color.to_string(),
        };
    }

    // 4. Generic fallback (e.g. "sig_m300")
    SignalInfo {
        key: key.to_string(),
        model: "Signal".into(),
        point: key.to_string(),
        m_parent: None,
        delta_m: None,
        label: key.to_string(),
        color: color.to_string(),
    }
}

/// Format a numeric token from a KU interval (e.g. `"0p95"` -> `"0.95"`, `"350"` -> `"350"`, `"inf"` -> `"∞"`).
fn format_num_token(tok: &str) -> Option<String> {
    if tok.is_empty() {
        return None;
    }
    if tok.eq_ignore_ascii_case("inf") {
        return Some("\u{221E}".to_string());
    }
    let normalized = tok.replace('p', ".");
    let val: f64 = normalized.parse().ok()?;
    if !val.is_finite() {
        return None;
    }
    Some(fmt_compact_num(val))
}

/// Extract a modern `<prefix><lo>to<hi>` (or `<prefix>lt<hi>`, `<prefix><lo>`) interval anchored at start or `_`.
fn extract_modern_interval(name: &str, prefix: &str) -> Option<String> {
    let mut start = 0;
    while let Some(rel) = name[start..].find(prefix) {
        let pos = start + rel;
        let boundary_ok = pos == 0 || name.as_bytes()[pos - 1] == b'_';
        start = pos + prefix.len();
        if !boundary_ok {
            continue;
        }
        let rest = &name[start..];
        let seg_end = rest.find('_').unwrap_or(rest.len());
        let seg = &rest[..seg_end];
        if seg.is_empty() {
            continue;
        }
        if let Some((lo_tok, hi_tok)) = seg.split_once("to") {
            if let (Some(lo), Some(hi)) = (format_num_token(lo_tok), format_num_token(hi_tok)) {
                return Some(format!("{lo}\u{2013}{hi}"));
            }
        }
        if let Some(hi_tok) = seg.strip_prefix("lt") {
            if let Some(hi) = format_num_token(hi_tok) {
                return Some(format!("0\u{2013}{hi}"));
            }
        }
        if let Some(lo) = format_num_token(seg) {
            return Some(format!("{lo}\u{2013}\u{221E}"));
        }
    }
    None
}

/// Check whether `name` contains `sub` on underscore/string boundaries.
fn has_bounded_segment(name: &str, sub: &str) -> bool {
    let mut start = 0;
    while let Some(rel) = name[start..].find(sub) {
        let pos = start + rel;
        let end = pos + sub.len();
        let left_ok = pos == 0 || name.as_bytes()[pos - 1] == b'_';
        let right_ok = end == name.len() || name.as_bytes()[end] == b'_';
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

/// Parse a legacy RISR token digits (`"95"` -> `0.95`, `"8"` -> `0.8`, `"095"` -> `0.95`).
fn parse_legacy_risr_digits(digits: &str) -> Option<f64> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let val: f64 = digits.parse().ok()?;
    match digits.len() {
        1 => Some(val / 10.0),
        2 => Some(val / 100.0),
        3 if digits.starts_with('0') => Some(val / 100.0),
        _ => None,
    }
}

/// Check whether a token looks like `<d>L<j>SJ` or `<d>L<j>J` (e.g. `2L0SJ`, `4L0SJ`, `2L0J`).
fn is_combined_region_token(tok: &str) -> bool {
    let b = tok.as_bytes();
    if b.len() == 5 && b[0].is_ascii_digit() && b[1] == b'L' && b[2].is_ascii_digit() && b[3] == b'S' && b[4] == b'J' {
        return true;
    }
    if b.len() == 4 && b[0].is_ascii_digit() && b[1] == b'L' && b[2].is_ascii_digit() && b[3] == b'J' {
        return true;
    }
    false
}

/// Parse structured [`BinMeta`] from a bin name (modern KU_SUSY_framework, legacy Combine, or generic).
pub fn parse_bin_meta(name: &str) -> BinMeta {
    let tokens: Vec<&str> = name.split('_').collect();

    // 1. Sideband flag
    let is_sideband = tokens.iter().any(|t| t.eq_ignore_ascii_case("sideband"));

    // 2. Region (combined e.g. 2L0SJ, or split e.g. 2L + 0SJ / 0J)
    let mut base_region: Option<String> = None;
    for tok in &tokens {
        if is_combined_region_token(tok) {
            base_region = Some((*tok).to_string());
            break;
        }
    }
    if base_region.is_none() {
        let lep = tokens.iter().find(|t| {
            let b = t.as_bytes();
            b.len() == 2 && b[0].is_ascii_digit() && b[1] == b'L'
        });
        let jet = tokens.iter().find(|t| {
            let b = t.as_bytes();
            (b.len() == 3 && b[0].is_ascii_digit() && b[1] == b'S' && b[2] == b'J')
                || (b.len() == 2 && b[0].is_ascii_digit() && b[1] == b'J')
        });
        if let Some(l) = lep {
            base_region = Some(match jet {
                Some(j) => format!("{l}{j}"),
                None => (*l).to_string(),
            });
        }
    }
    let region = match (base_region, is_sideband) {
        (Some(base), true) => format!("{base}_sideband"),
        (Some(base), false) => base,
        (None, true) => "sideband".to_string(),
        (None, false) => "All".to_string(),
    };

    // 3. Tier
    let tier = tokens
        .iter()
        .find_map(|t| {
            if t.eq_ignore_ascii_case("gold") {
                Some("Gold")
            } else if t.eq_ignore_ascii_case("silver") {
                Some("Silver")
            } else if t.eq_ignore_ascii_case("bronze") {
                Some("Bronze")
            } else {
                None
            }
        })
        .unwrap_or("All")
        .to_string();

    // 4. Category
    let is_4l = region.starts_with("4L");
    let category = if has_bounded_segment(name, "minMll_OSSF") {
        "minMll_OSSF"
    } else if has_bounded_segment(name, "minMll_OSOF") {
        "minMll_OSOF"
    } else if has_bounded_segment(name, "minMll_SS") {
        "minMll_SS"
    } else if has_bounded_segment(name, "hemispheres_3_1") {
        "hemispheres_3_1"
    } else if has_bounded_segment(name, "hemispheres_2_2") {
        "hemispheres_2_2"
    } else if has_bounded_segment(name, "OS_ee") {
        "OS_ee"
    } else if has_bounded_segment(name, "OS_mumu") {
        "OS_mumu"
    } else if has_bounded_segment(name, "OS_emu") {
        "OS_emu"
    } else if has_bounded_segment(name, "SS") {
        "SS"
    } else if has_bounded_segment(name, "OSSF") || has_bounded_segment(name, "OSSFa") {
        "minMll_OSSF"
    } else if has_bounded_segment(name, "OSOF") || has_bounded_segment(name, "OSOFa") {
        "minMll_OSOF"
    } else if has_bounded_segment(name, "Btag") || has_bounded_segment(name, "btag") {
        "b-tag"
    } else if is_4l && tokens.last().copied() == Some("31") {
        "hemispheres_3_1"
    } else if is_4l && tokens.last().copied() == Some("22") {
        "hemispheres_2_2"
    } else if is_sideband {
        "sideband"
    } else {
        "all"
    }
    .to_string();

    // 5. Modern kinematic intervals
    let mut ptisr = extract_modern_interval(name, "PTISR");
    let mut risr = extract_modern_interval(name, "RISR");
    let mut mperp = extract_modern_interval(name, "Mperp");
    let lephad = extract_modern_interval(name, "lephad_E_ratio")
        .or_else(|| extract_modern_interval(name, "lephad_ratio"))
        .or_else(|| extract_modern_interval(name, "lephad"));

    // 6. Legacy fallback tokens: _P<d>, _R<d>, _M<d1>_<d2> / _Mlt<d> / _M<d>
    if ptisr.is_none() {
        for (i, tok) in tokens.iter().enumerate() {
            if let Some(digits) = tok.strip_prefix('P') {
                if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                    let lo: f64 = digits.parse().unwrap_or(0.0);
                    let next_hi = tokens
                        .get(i + 1)
                        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|n| n.parse::<f64>().ok())
                        .filter(|&hi| hi > lo);
                    ptisr = Some(match next_hi {
                        Some(hi) => format!("{}\u{2013}{}", fmt_compact_num(lo), fmt_compact_num(hi)),
                        None => format!("{}\u{2013}\u{221E}", fmt_compact_num(lo)),
                    });
                    break;
                }
            }
        }
    }

    if risr.is_none() {
        for (i, tok) in tokens.iter().enumerate() {
            if let Some(digits) = tok.strip_prefix('R') {
                if let Some(lo) = parse_legacy_risr_digits(digits) {
                    let next_hi = tokens
                        .get(i + 1)
                        .and_then(|n| parse_legacy_risr_digits(n))
                        .filter(|&hi| hi > lo && hi <= 1.0);
                    risr = Some(match next_hi {
                        Some(hi) => format!("{}\u{2013}{}", fmt_compact_num(lo), fmt_compact_num(hi)),
                        None => format!("{}\u{2013}1", fmt_compact_num(lo)),
                    });
                    break;
                }
            }
        }
    }

    if mperp.is_none() {
        for (i, tok) in tokens.iter().enumerate() {
            if let Some(digits) = tok.strip_prefix("Mlt") {
                if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(hi) = digits.parse::<f64>() {
                        mperp = Some(format!("0\u{2013}{}", fmt_compact_num(hi)));
                        break;
                    }
                }
            } else if let Some(digits) = tok.strip_prefix('M') {
                if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                    let lo: f64 = digits.parse().unwrap_or(0.0);
                    let next_hi = tokens
                        .get(i + 1)
                        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|n| n.parse::<f64>().ok())
                        .filter(|&hi| hi > lo);
                    mperp = Some(match next_hi {
                        Some(hi) => format!("{}\u{2013}{}", fmt_compact_num(lo), fmt_compact_num(hi)),
                        None => format!("{}\u{2013}\u{221E}", fmt_compact_num(lo)),
                    });
                    break;
                }
            }
        }
    }

    let ptisr_s = ptisr.unwrap_or_else(|| "all".into());
    let risr_s = risr.unwrap_or_else(|| "all".into());
    let mperp_s = mperp.unwrap_or_else(|| "all".into());
    let lephad_s = lephad.unwrap_or_else(|| "all".into());

    // 7. Generic auto-parsing for non-KU bin names (`key=val` segments and common HEP kinematic tokens)
    let mut attrs = BTreeMap::new();
    let is_ku = region != "All"
        || is_sideband
        || tier != "All"
        || category != "all"
        || ptisr_s != "all"
        || risr_s != "all"
        || mperp_s != "all"
        || lephad_s != "all";
    if !is_ku {
        parse_generic_bin_attrs(&tokens, &mut attrs);
    }

    BinMeta {
        region,
        is_sideband,
        tier,
        category,
        ptisr: ptisr_s,
        risr: risr_s,
        mperp: mperp_s,
        lephad: lephad_s,
        attrs,
    }
}

/// Format an arbitrary generic value segment (converting `200to400` -> `"200–400"`, `lt20` -> `"0–20"`).
fn format_generic_interval(seg: &str) -> Option<String> {
    if seg.is_empty() {
        return None;
    }
    if let Some((lo_tok, hi_tok)) = seg.split_once("to") {
        if let (Some(lo), Some(hi)) = (format_num_token(lo_tok), format_num_token(hi_tok)) {
            return Some(format!("{lo}\u{2013}{hi}"));
        }
    }
    if let Some(hi_tok) = seg.strip_prefix("lt") {
        if let Some(hi) = format_num_token(hi_tok) {
            return Some(format!("0\u{2013}{hi}"));
        }
    }
    if let Some(lo_tok) = seg
        .strip_prefix("ge")
        .or_else(|| seg.strip_prefix("gt"))
    {
        if let Some(lo) = format_num_token(lo_tok) {
            return Some(format!("{lo}\u{2013}\u{221E}"));
        }
    }
    format_num_token(seg)
}

/// Extract generic HEP attributes (`key=val`, `MET200to400`, `NJets2`, etc.) from underscore-split
/// tokens of a non-KU bin name.
fn parse_generic_bin_attrs(tokens: &[&str], attrs: &mut BTreeMap<String, String>) {
    const NUMERIC_PREFIXES: [&str; 14] = [
        "NBtag", "NJets", "nJets", "mjj", "mll", "MET", "pT", "PT", "HT", "mT", "MT", "NB", "nB",
        "eta",
    ];
    const CAT_PREFIXES: [&str; 3] = ["cat", "SR", "CR"];

    for &tok in tokens {
        if let Some((k, raw_v)) = tok.split_once('=') {
            let k = k.trim();
            let raw_v = raw_v.trim();
            if !k.is_empty() && !raw_v.is_empty() {
                let val = format_generic_interval(raw_v).unwrap_or_else(|| raw_v.to_string());
                attrs.insert(k.to_string(), val);
            }
            continue;
        }
        let mut matched = false;
        for &pfx in &NUMERIC_PREFIXES {
            if let Some(rem) = tok.strip_prefix(pfx) {
                if let Some(val) = format_generic_interval(rem) {
                    attrs.insert(pfx.to_string(), val);
                    matched = true;
                    break;
                }
            }
        }
        if matched {
            continue;
        }
        for &pfx in &CAT_PREFIXES {
            if let Some(rem) = tok.strip_prefix(pfx) {
                if rem.is_empty() {
                    continue;
                }
                // Avoid turning standalone bin names like "SR1" into a spurious dimension;
                // capture interval forms or multi-token names like "SR1_MET200to400".
                if let Some((lo_tok, hi_tok)) = rem.split_once("to") {
                    if let (Some(lo), Some(hi)) =
                        (format_num_token(lo_tok), format_num_token(hi_tok))
                    {
                        attrs.insert(pfx.to_string(), format!("{lo}\u{2013}{hi}"));
                        break;
                    }
                } else if let Some(hi_tok) = rem.strip_prefix("lt") {
                    if let Some(hi) = format_num_token(hi_tok) {
                        attrs.insert(pfx.to_string(), format!("0\u{2013}{hi}"));
                        break;
                    }
                } else if tokens.len() > 1 {
                    attrs.insert(pfx.to_string(), rem.to_string());
                    break;
                }
            }
        }
    }
}

/// Parse an optional `--bins <meta.json>` override file.
fn load_bin_meta_overrides(path: &Path) -> Result<HashMap<String, Value>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: not valid JSON: {e}", path.display()))?;
    let obj = v
        .as_object()
        .ok_or_else(|| format!("{}: expected top-level JSON object mapping bin name -> metadata", path.display()))?;
    Ok(obj.iter().map(|(k, val)| (k.clone(), val.clone())).collect())
}

fn value_to_attr_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn apply_meta_override(meta: &mut BinMeta, ov: &Value) {
    let Some(obj) = ov.as_object() else {
        return;
    };
    let str_field = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|k| obj.get(*k).and_then(value_to_attr_string))
    };
    if let Some(r) = str_field(&["region"]) {
        meta.region = r;
    }
    if let Some(sb) = obj.get("is_sideband").and_then(Value::as_bool) {
        meta.is_sideband = sb;
    }
    if let Some(t) = str_field(&["tier"]) {
        meta.tier = t;
    }
    if let Some(c) = str_field(&["category"]) {
        meta.category = c;
    }
    if let Some(p) = str_field(&["PTISR", "ptisr"]) {
        meta.ptisr = p;
    }
    if let Some(r) = str_field(&["RISR", "risr"]) {
        meta.risr = r;
    }
    if let Some(m) = str_field(&["Mperp", "mperp"]) {
        meta.mperp = m;
    }
    if let Some(l) = str_field(&["lephad", "lephad_E_ratio"]) {
        meta.lephad = l;
    }
    for (k, val) in obj {
        if matches!(
            k.as_str(),
            "region"
                | "is_sideband"
                | "tier"
                | "category"
                | "PTISR"
                | "ptisr"
                | "RISR"
                | "risr"
                | "Mperp"
                | "mperp"
                | "lephad"
                | "lephad_E_ratio"
        ) {
            continue;
        }
        if let Some(s) = value_to_attr_string(val) {
            meta.attrs.insert(k.clone(), s);
        }
    }
}

/// Parse an interval string (`"350–∞"`, `"250–350"`, `"0.95–1"`, `"350+"`, `"all"`) into a numeric sort key.
pub fn interval_sort_key(s: &str) -> (u8, f64, f64) {
    let trimmed = s.trim();
    if trimmed.eq_ignore_ascii_case("all") || trimmed.is_empty() {
        return (0, 0.0, 0.0);
    }
    let parse_end = |tok: &str| -> Option<f64> {
        let t = tok.trim();
        if t == "\u{221E}" || t.eq_ignore_ascii_case("inf") || t.is_empty() {
            Some(f64::INFINITY)
        } else {
            t.replace('p', ".").parse::<f64>().ok()
        }
    };
    if let Some(lo_s) = trimmed.strip_suffix('+') {
        if let Some(lo) = parse_end(lo_s) {
            return (1, lo, f64::INFINITY);
        }
    }
    for sep in ["\u{2013}", "\u{2014}", "-", "to"] {
        if let Some((a, b)) = trimmed.split_once(sep) {
            if let (Some(lo), Some(hi)) = (parse_end(a), parse_end(b)) {
                return (1, lo, hi);
            }
        }
    }
    if let Ok(v) = trimmed.parse::<f64>() {
        return (1, v, v);
    }
    (2, 0.0, 0.0)
}

fn region_rank(region: &str, is_sideband: bool) -> (u8, u8, &str) {
    let sb = u8::from(is_sideband || region.ends_with("_sideband") || region == "sideband");
    let base = region.strip_suffix("_sideband").unwrap_or(region);
    let idx = match base {
        "2L0SJ" | "2L0J" => 0,
        "2L1SJ" | "2L1J" => 1,
        "3L0SJ" | "3L0J" => 2,
        "3L1SJ" | "3L1J" => 3,
        "4L0SJ" | "4L0J" | "4L" => 4,
        "All" => 90,
        _ => 50,
    };
    (sb, idx, base)
}

fn tier_rank(tier: &str) -> (u8, &str) {
    let r = match tier {
        "Gold" => 0,
        "Silver" => 1,
        "Bronze" => 2,
        "All" => 3,
        _ => 4,
    };
    (r, tier)
}

fn category_rank(cat: &str) -> (u8, &str) {
    let r = match cat {
        "OS_ee" => 0,
        "OS_mumu" => 1,
        "OS_emu" => 2,
        "SS" => 3,
        "minMll_OSSF" | "OSSF" => 4,
        "minMll_OSOF" | "OSOF" => 5,
        "minMll_SS" => 6,
        "hemispheres_3_1" => 7,
        "hemispheres_2_2" => 8,
        "b-tag" => 9,
        "sideband" => 10,
        "all" => 11,
        _ => 12,
    };
    (r, cat)
}

/// Natural numeric-aware string comparison so `"SR_bin2"` sorts before `"SR_bin10"`.
pub fn cmp_natural(a: &str, b: &str) -> Ordering {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0usize, 0usize);
    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let i0 = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let j0 = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let sa = &a[i0..i];
            let sb = &b[j0..j];
            let na = sa.trim_start_matches('0');
            let nb = sb.trim_start_matches('0');
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord.is_ne() {
                return ord;
            }
            let raw_ord = sa.len().cmp(&sb.len());
            if raw_ord.is_ne() {
                return raw_ord;
            }
        } else {
            let ord = ab[i].cmp(&bb[j]);
            if ord.is_ne() {
                return ord;
            }
            i += 1;
            j += 1;
        }
    }
    ab.len().cmp(&bb.len())
}

fn cmp_interval(a: &str, b: &str) -> Ordering {
    let (ka, loa, hia) = interval_sort_key(a);
    let (kb, lob, hib) = interval_sort_key(b);
    ka.cmp(&kb)
        .then_with(|| loa.total_cmp(&lob))
        .then_with(|| hia.total_cmp(&hib))
        .then_with(|| cmp_natural(a, b))
}

pub(crate) fn cmp_bins(a: &BinEntry, b: &BinEntry) -> Ordering {
    region_rank(&a.meta.region, a.meta.is_sideband)
        .cmp(&region_rank(&b.meta.region, b.meta.is_sideband))
        .then_with(|| tier_rank(&a.meta.tier).cmp(&tier_rank(&b.meta.tier)))
        .then_with(|| category_rank(&a.meta.category).cmp(&category_rank(&b.meta.category)))
        .then_with(|| cmp_interval(&a.meta.ptisr, &b.meta.ptisr))
        .then_with(|| cmp_interval(&a.meta.risr, &b.meta.risr))
        .then_with(|| cmp_interval(&a.meta.mperp, &b.meta.mperp))
        .then_with(|| cmp_interval(&a.meta.lephad, &b.meta.lephad))
        .then_with(|| cmp_natural(&a.bin, &b.bin))
}

pub(crate) fn bkg_process_rank(key: &str, is_fake: bool) -> (u8, u8, &str) {
    let lower = key.to_ascii_lowercase();
    if !is_fake {
        let sub = if lower == "prompt" {
            0
        } else if lower == "top"
            || lower.starts_with("top_")
            || lower == "ttbar"
            || lower.starts_with("ttbar_")
            || lower == "st"
            || lower.starts_with("st_")
        {
            1
        } else if lower == "boson"
            || lower.starts_with("boson_")
            || lower == "wjets"
            || lower == "zdy"
            || lower.starts_with("zdy_")
            || lower == "dy"
            || lower == "zinv"
            || lower == "gjets"
        {
            2
        } else if lower == "diboson"
            || lower.starts_with("diboson_")
            || lower == "db"
            || lower == "dbtb"
        {
            3
        } else if lower == "triboson" || lower.starts_with("triboson_") || lower == "tb" {
            4
        } else {
            10
        };
        (0, sub, key)
    } else {
        let sub = if key == "LF_electron" || lower.starts_with("fakes_ellf") {
            0
        } else if key == "HF_electron" || lower.starts_with("fakes_elhf") {
            1
        } else if key == "LF_muon" || lower.starts_with("fakes_mulf") {
            2
        } else if key == "HF_muon" || lower.starts_with("fakes_muhf") {
            3
        } else if lower.starts_with("lf") {
            4
        } else if lower.starts_with("hf") {
            5
        } else {
            10
        };
        (1, sub, key)
    }
}

/// Round a finite floating-point value to `sig_figs` significant figures for compact JSON payloads.
pub fn round_sig_figs(v: f64, sig_figs: u32) -> f64 {
    if !v.is_finite() || v == 0.0 || sig_figs == 0 {
        return 0.0;
    }
    let exp = v.abs().log10().floor() as i32;
    let shift = (sig_figs as i32 - 1) - exp;
    let rounded = if shift >= 0 {
        let scale = 10_f64.powi(shift);
        (v * scale).round() / scale
    } else {
        let scale = 10_f64.powi(-shift);
        (v / scale).round() * scale
    };
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

fn signal_model_priority(model: &str) -> u8 {
    let m = model.to_ascii_lowercase();
    if m == "tslepslep" || m.starts_with("tslep") {
        0
    } else if m.starts_with("tchiwz") {
        1
    } else if m.starts_with("tchiww") {
        2
    } else {
        3
    }
}

pub(crate) fn cmp_signals(a: &SignalInfo, b: &SignalInfo) -> Ordering {
    let opt_cmp = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (Some(vx), Some(vy)) => vx.total_cmp(&vy),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    signal_model_priority(&a.model)
        .cmp(&signal_model_priority(&b.model))
        .then_with(|| a.model.cmp(&b.model))
        .then_with(|| opt_cmp(a.m_parent, b.m_parent))
        .then_with(|| opt_cmp(a.delta_m, b.delta_m))
        .then_with(|| a.key.cmp(&b.key))
}

fn build_process_infos(
    mut entries: Vec<(String, bool)>,
    styles: &ProcessStyleTable,
    fallback_idx: &mut usize,
) -> Vec<ProcessInfo> {
    entries.sort_by(|a, b| bkg_process_rank(&a.0, a.1).cmp(&bkg_process_rank(&b.0, b.1)));
    entries
        .into_iter()
        .map(|(key, is_fake)| {
            let label = styles
                .labels
                .get(&key)
                .cloned()
                .unwrap_or_else(|| key.clone());
            let color = if let Some(c) = styles.colors.get(&key) {
                c.clone()
            } else {
                let c = styles
                    .fallback
                    .get(*fallback_idx % styles.fallback.len().max(1))
                    .cloned()
                    .unwrap_or_else(|| "#4E79A7".to_string());
                *fallback_idx += 1;
                c
            };
            ProcessInfo {
                key,
                label,
                color,
                is_fake,
            }
        })
        .collect()
}

pub(crate) fn era_rank(key: &str) -> (u8, &str) {
    let idx = match key {
        "2016APV" | "2016preVFP" => 0,
        "2016" | "2016postVFP" => 1,
        "2017" => 2,
        "2018" => 3,
        "2022" => 4,
        "2022EE" => 5,
        "2023" => 6,
        "2023BPix" => 7,
        "2024" => 8,
        "2025" => 9,
        "2026" => 10,
        _ => 50,
    };
    (idx, key)
}

/// Top-level JSON metadata/wrapper keys skipped when scanning a flat `{ "<bin>": ... }` object.
const TOP_LEVEL_META_KEYS: [&str; 17] = [
    "eras",
    "era_lumi",
    "energy_tev",
    "energy_label",
    "lumi_label",
    "bin_meta",
    "bin_hists",
    "limits",
    "sideband_label",
    "experiment_label",
    "cms_label",
    "title",
    "subtitle",
    "meta",
    "metadata",
    "bins",
    "yields",
];

#[derive(Debug, Default)]
struct ParsedMetaFields {
    energy_label: Option<String>,
    title: Option<String>,
    subtitle: Option<String>,
    cms_label: Option<String>,
    lumi_label: Option<String>,
    sideband_label: Option<String>,
    bin_meta: HashMap<String, Value>,
    bin_hists: Option<Value>,
    limits: Option<Value>,
    saw_raw: bool,
    saw_err: bool,
}

fn extract_top_level_meta(top: &serde_json::Map<String, Value>) -> ParsedMetaFields {
    let opt_nonempty = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|k| top.get(*k).and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };
    // Preserve explicit empty string `""` for experiment_label / cms_label!
    let cms_label = ["experiment_label", "cms_label"]
        .iter()
        .find_map(|k| top.get(*k).and_then(Value::as_str))
        .map(|s| s.trim().to_string());
    let bin_meta = top
        .get("bin_meta")
        .and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let bin_hists = top.get("bin_hists").filter(|v| v.is_object()).cloned();
    let limits = top.get("limits").filter(|v| v.is_object()).cloned();
    ParsedMetaFields {
        energy_label: opt_nonempty(&["energy_tev", "energy_label"]),
        title: opt_nonempty(&["title"]),
        subtitle: opt_nonempty(&["subtitle"]),
        cms_label,
        lumi_label: opt_nonempty(&["lumi_label"]).map(|s| tlatex_to_unicode(&s)),
        sideband_label: opt_nonempty(&["sideband_label"]),
        bin_meta,
        bin_hists,
        limits,
        saw_raw: false,
        saw_err: false,
    }
}

fn parse_yield_array(arr: &[Value]) -> Option<(Yield, bool, bool)> {
    let num = |i: usize| arr[i].as_f64().unwrap_or(0.0);
    match arr.len() {
        0 => None,
        1 => Some((
            Yield {
                raw: 0.0,
                value: num(0),
                error: 0.0,
            },
            false,
            false,
        )),
        2 => Some((
            Yield {
                raw: 0.0,
                value: num(0),
                error: num(1),
            },
            false,
            true,
        )),
        _ => Some((
            Yield {
                raw: num(0),
                value: num(1),
                error: num(2),
            },
            true,
            true,
        )),
    }
}

/// Parse one yield entry from any supported HEP JSON shape, returning `(Yield, has_raw, has_err)`:
/// - scalar `42.3` or `{"nominal": 42.3}` -> `(raw=0, val, err=0, false, false)`
/// - `[yield, err]` or `{"nominal": [yield, err]}` -> `(raw=0, val, err, false, true)`
/// - `[raw, yield, err]` or `{"nominal": [raw, yield, err]}` -> `(raw, val, err, true, true)`
/// - named object `{"yield"|"value"|"val"|"count"|"nominal", "error"|"err"|"stat"|"unc", "raw"|"raw_events"|"n_raw"|"entries"}`.
fn parse_yield_entry(v: &Value) -> Option<(Yield, bool, bool)> {
    if let Some(val) = v.as_f64() {
        return Some((
            Yield {
                raw: 0.0,
                value: val,
                error: 0.0,
            },
            false,
            false,
        ));
    }
    if let Some(arr) = v.as_array() {
        return parse_yield_array(arr);
    }
    let obj = v.as_object()?;
    if let Some(nom) = obj.get("nominal") {
        if let Some(arr) = nom.as_array() {
            return parse_yield_array(arr);
        }
        if let Some(val) = nom.as_f64() {
            let err_opt = ["error", "err", "stat", "unc"]
                .iter()
                .find_map(|k| obj.get(*k).and_then(Value::as_f64));
            let raw_opt = ["raw", "raw_events", "n_raw", "entries"]
                .iter()
                .find_map(|k| obj.get(*k).and_then(Value::as_f64));
            return Some((
                Yield {
                    raw: raw_opt.unwrap_or(0.0),
                    value: val,
                    error: err_opt.unwrap_or(0.0),
                },
                raw_opt.is_some(),
                err_opt.is_some(),
            ));
        }
    }
    let val = ["yield", "value", "val", "count"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_f64))?;
    let err_opt = ["error", "err", "stat", "unc"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_f64));
    let raw_opt = ["raw", "raw_events", "n_raw", "entries"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_f64));
    Some((
        Yield {
            raw: raw_opt.unwrap_or(0.0),
            value: val,
            error: err_opt.unwrap_or(0.0),
        },
        raw_opt.is_some(),
        err_opt.is_some(),
    ))
}

/// Parse a `{ "<bin>": { "<proc>": ... } }` JSON object into `(Yields, has_raw, has_err)`,
/// skipping reserved top-level metadata keys when `skip_meta_keys == true`.
fn parse_yields_object(
    obj: &serde_json::Map<String, Value>,
    skip_meta_keys: bool,
) -> (Yields, bool, bool) {
    let mut y = Yields::default();
    let mut has_raw = false;
    let mut has_err = false;
    for (bin, procs_val) in obj {
        if skip_meta_keys && TOP_LEVEL_META_KEYS.contains(&bin.as_str()) {
            continue;
        }
        let Some(procs) = procs_val.as_object() else {
            continue;
        };
        let mut parsed_procs = BTreeMap::new();
        for (proc_name, val) in procs {
            if let Some((yd, entry_raw, entry_err)) = parse_yield_entry(val) {
                if is_data_process(proc_name) {
                    y.has_data = true;
                }
                if !is_summary_process(proc_name) {
                    if entry_raw && yd.raw.is_finite() && yd.raw > 0.0 {
                        has_raw = true;
                    }
                    if entry_err && yd.error.is_finite() && yd.error.abs() > 0.0 {
                        has_err = true;
                    }
                }
                parsed_procs.insert(proc_name.clone(), yd);
            }
        }
        if !parsed_procs.is_empty() {
            y.bins.insert(bin.clone(), parsed_procs);
        }
    }
    (y, has_raw, has_err)
}

fn parse_wrapped_or_flat_bins(
    obj: &serde_json::Map<String, Value>,
) -> (Yields, bool, bool) {
    if let Some(wrapped) = obj
        .get("bins")
        .or_else(|| obj.get("yields"))
        .and_then(Value::as_object)
    {
        parse_yields_object(wrapped, false)
    } else {
        parse_yields_object(obj, true)
    }
}

fn load_single_era_file(path: &Path) -> Result<(Yields, ParsedMetaFields), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: not valid JSON: {e}", path.display()))?;
    let top = v.as_object().ok_or_else(|| {
        format!(
            "{}: expected JSON object mapping bin -> process yields",
            path.display()
        )
    })?;
    let mut meta = extract_top_level_meta(top);
    let (y, has_raw, has_err) = parse_wrapped_or_flat_bins(top);
    if y.bins.is_empty() {
        return Err(format!("{}: no bins", path.display()));
    }
    meta.saw_raw = has_raw;
    meta.saw_err = has_err;
    Ok((y, meta))
}

/// Pure safe Rust Base64 encoder (RFC 4648 standard alphabet with `=` padding).
fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn gzip_bytes(raw: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    let _ = enc.write_all(raw);
    enc.finish().unwrap_or_default()
}

/// Clean float rounding for `bkg_eras` JSON entries (6 decimals, or 6 sig figs for tiny non-zero values).
fn clean_bkg_float(v: f64) -> f64 {
    if !v.is_finite() || v == 0.0 {
        return 0.0;
    }
    if v.abs() < 1e-4 {
        round_sig_figs(v, 6)
    } else {
        let r = (v * 1_000_000.0).round() / 1_000_000.0;
        if r == 0.0 {
            0.0
        } else {
            r
        }
    }
}

/// Encode `signal_records` into the compact byte-shuffled gzipped binary JSON object (`signal_blob_gz`).
fn encode_signal_blob_gz(
    n_signals: usize,
    n_eras: usize,
    signal_records: &[Vec<SignalRecord>],
) -> Value {
    if n_signals == 0 || n_eras == 0 {
        return Value::Null;
    }
    let total_records: usize = signal_records.iter().map(Vec::len).sum();
    if total_records == 0 {
        return Value::Null;
    }

    // 1. Gzipped little-endian Uint32Array of offsets (length n_signals * n_eras + 1)
    let n_slots = n_signals * n_eras;
    let mut offsets_raw = Vec::with_capacity((n_slots + 1) * 4);
    let mut cursor: u32 = 0;
    offsets_raw.extend_from_slice(&cursor.to_le_bytes());
    for slot in signal_records.iter().take(n_slots) {
        cursor = cursor.saturating_add(slot.len() as u32);
        offsets_raw.extend_from_slice(&cursor.to_le_bytes());
    }
    let offsets_b64 = base64_encode(&gzip_bytes(&offsets_raw));

    // 2. Byte-shuffled 14 * N binary buffer:
    //   [0 .. 2*N):     bin_idx (u16 LE, NOT shuffled)
    //   [2*N .. 6*N):   raw (u32 LE, byte-shuffled across 4 planes of N bytes)
    //   [6*N .. 10*N):  yield (f32 LE, masked & 0xFFFF_FC00, byte-shuffled)
    //   [10*N .. 14*N): err (f32 LE, masked & 0xFFFF_FC00, byte-shuffled)
    let n = total_records;
    let mut data_raw = vec![0u8; 14 * n];
    let raw_base = 2 * n;
    let val_base = 6 * n;
    let err_base = 10 * n;

    let mut i = 0usize;
    for slot in signal_records.iter().take(n_slots) {
        for rec in slot {
            let b_idx = rec.bin_idx.to_le_bytes();
            data_raw[2 * i] = b_idx[0];
            data_raw[2 * i + 1] = b_idx[1];

            let rb = rec.raw.to_le_bytes();
            data_raw[raw_base + i] = rb[0];
            data_raw[raw_base + n + i] = rb[1];
            data_raw[raw_base + 2 * n + i] = rb[2];
            data_raw[raw_base + 3 * n + i] = rb[3];

            let vf = if rec.value.is_finite() {
                rec.value as f32
            } else {
                0.0f32
            };
            let vb = (vf.to_bits() & 0xFFFF_FC00).to_le_bytes();
            data_raw[val_base + i] = vb[0];
            data_raw[val_base + n + i] = vb[1];
            data_raw[val_base + 2 * n + i] = vb[2];
            data_raw[val_base + 3 * n + i] = vb[3];

            let ef = if rec.err.is_finite() {
                rec.err.abs() as f32
            } else {
                0.0f32
            };
            let eb = (ef.to_bits() & 0xFFFF_FC00).to_le_bytes();
            data_raw[err_base + i] = eb[0];
            data_raw[err_base + n + i] = eb[1];
            data_raw[err_base + 2 * n + i] = eb[2];
            data_raw[err_base + 3 * n + i] = eb[3];

            i += 1;
        }
    }
    let data_b64 = base64_encode(&gzip_bytes(&data_raw));

    json!({
        "n_eras": n_eras,
        "n_signals": n_signals,
        "n_records": total_records,
        "offsets_b64": offsets_b64,
        "data_b64": data_b64,
    })
}

fn classify_bkg_key(
    proc_name: &str,
    has_joint: bool,
    has_fakes: bool,
) -> (&str, Option<&str>) {
    if has_joint {
        if let Some((pk, src)) = split_joint_process_source(proc_name) {
            (pk, Some(src))
        } else {
            let fk = if is_fake_process(proc_name) {
                proc_name
            } else {
                "prompt"
            };
            (proc_name, Some(fk))
        }
    } else {
        let fk = if has_fakes {
            Some(if is_fake_process(proc_name) {
                proc_name
            } else {
                "prompt"
            })
        } else {
            None
        };
        (proc_name, fk)
    }
}

pub(crate) fn load_json_maybe_gz(path: &Path) -> Result<Value, String> {
    let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let is_gz = raw.starts_with(&[0x1f, 0x8b])
        || path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    let text = if is_gz {
        let mut dec = GzDecoder::new(&raw[..]);
        let mut out = String::new();
        dec.read_to_string(&mut out)
            .map_err(|e| format!("{}: gzip decompression failed: {e}", path.display()))?;
        out
    } else {
        String::from_utf8(raw).map_err(|e| format!("{}: not valid UTF-8: {e}", path.display()))?
    };
    serde_json::from_str(&text).map_err(|e| format!("{}: not valid JSON: {e}", path.display()))
}

fn json_to_usize(v: &Value) -> Option<usize> {
    if let Some(u) = v.as_u64() {
        usize::try_from(u).ok()
    } else if let Some(i) = v.as_i64() {
        usize::try_from(i).ok()
    } else if let Some(f) = v.as_f64() {
        if f.is_finite() && f >= 0.0 && (f - f.round()).abs() < 1e-6 {
            Some(f.round() as usize)
        } else {
            None
        }
    } else {
        None
    }
}

fn parse_hist_variables(obj: &serde_json::Map<String, Value>) -> Result<(Vec<HistVariable>, u8), String> {
    let vars_arr = obj
        .get("variables")
        .and_then(Value::as_array)
        .ok_or("bin_hists: missing \"variables\" array")?;
    if vars_arr.is_empty() {
        return Err("bin_hists: \"variables\" array must not be empty".into());
    }
    let mut variables = Vec::with_capacity(vars_arr.len());
    let mut slot_cursor: usize = 0;

    for (idx, item) in vars_arr.iter().enumerate() {
        let vo = item
            .as_object()
            .ok_or_else(|| format!("bin_hists: variables[{idx}] must be an object"))?;
        let key = vo
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("bin_hists: variables[{idx}] missing non-empty \"key\""))?
            .to_string();
        let label = vo
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| key.clone());
        let xlabel = vo
            .get("xlabel")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| label.clone());
        let ylabel_unit = vo
            .get("ylabel_unit")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let edges_val = vo
            .get("edges")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("bin_hists: variable '{key}' missing \"edges\" array"))?;
        if edges_val.len() < 2 {
            return Err(format!(
                "bin_hists: variable '{key}' needs at least 2 bin edges, got {}",
                edges_val.len()
            ));
        }
        let mut edges = Vec::with_capacity(edges_val.len());
        for e in edges_val {
            let f = e.as_f64().filter(|x| x.is_finite()).ok_or_else(|| {
                format!("bin_hists: variable '{key}' has non-finite edge value")
            })?;
            edges.push(f);
        }
        let nb = edges.len() - 1;
        let n_slots = nb + 2;
        if slot_cursor + n_slots > 255 {
            return Err(format!(
                "bin_hists: total histogram slots ({}) exceeds maximum 255",
                slot_cursor + n_slots
            ));
        }
        let vlines = vo
            .get("vlines")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|vl| {
                        let vlo = vl.as_object()?;
                        let x = vlo.get("x")?.as_f64().filter(|v| v.is_finite())?;
                        let label = vlo
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let color = vlo
                            .get("color")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or("#64748B")
                            .to_string();
                        Some(HistVline { x, label, color })
                    })
                    .collect()
            })
            .unwrap_or_default();

        variables.push(HistVariable {
            key,
            label,
            xlabel,
            ylabel_unit,
            edges,
            vlines,
            slot_offset: slot_cursor as u8,
            n_slots: n_slots as u8,
        });
        slot_cursor += n_slots;
    }

    Ok((variables, slot_cursor as u8))
}

fn parse_hist_values(
    val: &Value,
    var: &HistVariable,
    out: &mut Vec<(usize, f64)>,
) -> Result<(), String> {
    out.clear();
    if val.is_null() {
        return Ok(());
    }
    let n_slots = var.n_slots as usize;
    let nb = n_slots - 2;
    if let Some(arr) = val.as_array() {
        if arr.len() == n_slots {
            for (hbin, item) in arr.iter().enumerate() {
                if let Some(v) = item.as_f64() {
                    if v.is_finite() && v != 0.0 {
                        out.push((hbin, v));
                    }
                }
            }
            return Ok(());
        }
        if arr.len() == nb {
            for (i, item) in arr.iter().enumerate() {
                if let Some(v) = item.as_f64() {
                    if v.is_finite() && v != 0.0 {
                        out.push((i + 1, v));
                    }
                }
            }
            return Ok(());
        }
        return Err(format!(
            "bin_hists: variable '{}' array length {} does not match {} (with uf/of) or {}",
            var.key,
            arr.len(),
            n_slots,
            nb
        ));
    }
    if let Some(obj) = val.as_object() {
        if let Some(sp) = obj.get("sparse").and_then(Value::as_array) {
            if !sp.len().is_multiple_of(2) {
                return Err(format!(
                    "bin_hists: variable '{}' sparse array must have even length, got {}",
                    var.key,
                    sp.len()
                ));
            }
            for pair in sp.chunks_exact(2) {
                let hbin = json_to_usize(&pair[0]).ok_or_else(|| {
                    format!(
                        "bin_hists: variable '{}' sparse index is not a non-negative integer",
                        var.key
                    )
                })?;
                if hbin >= n_slots {
                    return Err(format!(
                        "bin_hists: variable '{}' sparse index {} out of range 0..{}",
                        var.key, hbin, n_slots
                    ));
                }
                if let Some(v) = pair[1].as_f64() {
                    if v.is_finite() && v != 0.0 {
                        out.push((hbin, v));
                    }
                }
            }
            return Ok(());
        }
    }
    Err(format!(
        "bin_hists: variable '{}' expected dense array or {{\"sparse\": [...]}}",
        var.key
    ))
}

struct BinHistLookup<'a> {
    bins: &'a [BinEntry],
    signals: &'a [SignalInfo],
    era_index: &'a HashMap<&'a str, usize>,
    bin_index: &'a HashMap<&'a str, usize>,
    proc_index: &'a HashMap<&'a str, usize>,
    fake_index: &'a HashMap<&'a str, usize>,
    sig_index: &'a HashMap<&'a str, usize>,
    explicit_eras: bool,
    has_joint: bool,
    n_procs: usize,
    n_fakes: usize,
    n_eras: usize,
}

fn parse_bin_hists(val: &Value, ctx: &BinHistLookup<'_>) -> Result<BinHistsData, String> {
    let obj = val
        .as_object()
        .ok_or("bin_hists: expected a top-level JSON object")?;
    if ctx.n_procs > 128 {
        return Err(format!(
            "bin_hists: too many background processes ({}) for 7-bit index (max 128)",
            ctx.n_procs
        ));
    }
    if ctx.n_fakes > 128 {
        return Err(format!(
            "bin_hists: too many fake categories ({}) for 7-bit index (max 128)",
            ctx.n_fakes
        ));
    }
    if ctx.n_eras > 256 {
        return Err(format!(
            "bin_hists: too many eras ({}) for u8 era index (max 256)",
            ctx.n_eras
        ));
    }

    let (variables, total_slots) = parse_hist_variables(obj)?;
    let var_index: HashMap<&str, usize> = variables
        .iter()
        .enumerate()
        .map(|(i, v)| (v.key.as_str(), i))
        .collect();

    let n_bins = ctx.bins.len();
    let n_signals = ctx.signals.len();
    let mut bkg_accum: Vec<BTreeMap<(u8, u8, u8), f64>> = vec![BTreeMap::new(); n_bins];
    let mut scratch: Vec<(usize, f64)> = Vec::new();

    // 1. Background distributions (per-era or flat)
    if let Some(bkg_obj) = obj.get("bkg").and_then(Value::as_object) {
        let mut accum_bin_procs = |era_idx: usize,
                                   bin_idx: usize,
                                   procs_obj: &serde_json::Map<String, Value>|
         -> Result<(), String> {
            let era_u8 = era_idx as u8;
            for (proc_name, vars_val) in procs_obj {
                if is_summary_process(proc_name)
                    || is_data_process(proc_name)
                    || ctx.sig_index.contains_key(proc_name.as_str())
                {
                    continue;
                }
                let Some(vars_obj) = vars_val.as_object() else {
                    continue;
                };
                let (p_key, f_key) = classify_bkg_key(proc_name, ctx.has_joint, ctx.n_fakes > 0);
                let pi = ctx.proc_index.get(p_key).copied();
                let fi = f_key.and_then(|fk| ctx.fake_index.get(fk).copied());
                if pi.is_none() && fi.is_none() {
                    continue;
                }
                let bin_map = &mut bkg_accum[bin_idx];
                for (var_key, hist_val) in vars_obj {
                    let Some(&vi) = var_index.get(var_key.as_str()) else {
                        continue;
                    };
                    let var = &variables[vi];
                    parse_hist_values(hist_val, var, &mut scratch)?;
                    for &(hbin, v) in &scratch {
                        let flat_hbin = var.slot_offset + hbin as u8;
                        if let Some(p) = pi {
                            *bin_map.entry((era_u8, p as u8, flat_hbin)).or_insert(0.0) += v;
                        }
                        if let Some(f) = fi {
                            *bin_map
                                .entry((era_u8, 0x80u8 | (f as u8), flat_hbin))
                                .or_insert(0.0) += v;
                        }
                    }
                }
            }
            Ok(())
        };

        for (top_k, top_v) in bkg_obj {
            let Some(child_obj) = top_v.as_object() else {
                continue;
            };
            if let Some(&bin_idx) = ctx.bin_index.get(top_k.as_str()) {
                accum_bin_procs(0, bin_idx, child_obj)?;
            } else if let Some(&era_idx) = ctx.era_index.get(top_k.as_str()) {
                for (bin_name, procs_val) in child_obj {
                    if let (Some(&bin_idx), Some(procs_obj)) =
                        (ctx.bin_index.get(bin_name.as_str()), procs_val.as_object())
                    {
                        accum_bin_procs(era_idx, bin_idx, procs_obj)?;
                    }
                }
            } else if !ctx.explicit_eras
                && child_obj
                    .keys()
                    .any(|bk| ctx.bin_index.contains_key(bk.as_str()))
            {
                for (bin_name, procs_val) in child_obj {
                    if let (Some(&bin_idx), Some(procs_obj)) =
                        (ctx.bin_index.get(bin_name.as_str()), procs_val.as_object())
                    {
                        accum_bin_procs(0, bin_idx, procs_obj)?;
                    }
                }
            }
        }
    }

    let bkg_per_bin: Vec<Vec<BinHistBkgRecord>> = bkg_accum
        .into_iter()
        .map(|bin_map| {
            bin_map
                .into_iter()
                .filter(|(_, val)| val.is_finite() && val.abs() > 1e-12)
                .map(|((era_idx, part_comp, flat_hbin), value)| BinHistBkgRecord {
                    era_idx,
                    part_comp,
                    flat_hbin,
                    value,
                })
                .collect()
        })
        .collect();

    // 2. Signal distributions (`"signals"` float histograms and/or `"signal_shapes"` pre-quantized)
    type SigBinShapeMap = BTreeMap<usize, (f64, Vec<(u8, u8)>)>;
    let mut sig_pairs_map: Vec<SigBinShapeMap> = vec![BTreeMap::new(); n_signals];

    if let Some(sigs_obj) = obj.get("signals").and_then(Value::as_object) {
        let mut sig_float_accum: HashMap<(usize, usize), Vec<Vec<f64>>> = HashMap::new();
        let mut accum_sig_bins =
            |sig_idx: usize, bins_obj: &serde_json::Map<String, Value>| -> Result<(), String> {
                for (bin_name, vars_val) in bins_obj {
                    let Some(&bin_idx) = ctx.bin_index.get(bin_name.as_str()) else {
                        continue;
                    };
                    let Some(vars_obj) = vars_val.as_object() else {
                        continue;
                    };
                    let per_var = sig_float_accum
                        .entry((sig_idx, bin_idx))
                        .or_insert_with(|| {
                            variables
                                .iter()
                                .map(|v| vec![0.0_f64; v.n_slots as usize])
                                .collect()
                        });
                    for (var_key, hist_val) in vars_obj {
                        let Some(&vi) = var_index.get(var_key.as_str()) else {
                            continue;
                        };
                        parse_hist_values(hist_val, &variables[vi], &mut scratch)?;
                        for &(hbin, v) in &scratch {
                            per_var[vi][hbin] += v;
                        }
                    }
                }
                Ok(())
            };

        for (top_k, top_v) in sigs_obj {
            let Some(child_obj) = top_v.as_object() else {
                continue;
            };
            if let Some(&sig_idx) = ctx.sig_index.get(top_k.as_str()) {
                accum_sig_bins(sig_idx, child_obj)?;
            } else {
                let valid_era = !ctx.explicit_eras
                    || ctx.era_index.contains_key(top_k.as_str())
                    || top_k.eq_ignore_ascii_case("all");
                if valid_era {
                    for (sig_key, bins_val) in child_obj {
                        if let (Some(&sig_idx), Some(bins_obj)) =
                            (ctx.sig_index.get(sig_key.as_str()), bins_val.as_object())
                        {
                            accum_sig_bins(sig_idx, bins_obj)?;
                        }
                    }
                }
            }
        }

        for ((sig_idx, bin_idx), per_var) in sig_float_accum {
            let total_lep_var0: f64 = per_var[0]
                .iter()
                .copied()
                .filter(|x| x.is_finite())
                .sum();
            let bin_sig_yield = ctx.bins[bin_idx]
                .signals
                .get(&ctx.signals[sig_idx].key)
                .copied()
                .unwrap_or(0.0);
            let mult = if bin_sig_yield > 0.0 && total_lep_var0.is_finite() && total_lep_var0 > 0.0
            {
                total_lep_var0 / bin_sig_yield
            } else {
                1.0
            };

            let mut entries: Vec<(u8, u8)> = Vec::new();
            for (vi, counts) in per_var.iter().enumerate() {
                let max_val = counts
                    .iter()
                    .copied()
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .fold(0.0_f64, f64::max);
                if max_val <= 0.0 {
                    continue;
                }
                let offset = variables[vi].slot_offset;
                for (hbin, &v) in counts.iter().enumerate() {
                    if v.is_finite() && v > 0.0 {
                        let q = ((v / max_val) * 255.0).round().clamp(1.0, 255.0) as u8;
                        entries.push((offset + hbin as u8, q));
                    }
                }
            }
            if !entries.is_empty() {
                sig_pairs_map[sig_idx].insert(bin_idx, (mult, entries));
            }
        }
    }

    if let Some(shapes_obj) = obj.get("signal_shapes").and_then(Value::as_object) {
        for (sig_key, bins_val) in shapes_obj {
            let Some(&sig_idx) = ctx.sig_index.get(sig_key.as_str()) else {
                continue;
            };
            let Some(bins_obj) = bins_val.as_object() else {
                continue;
            };
            for (bin_name, shape_val) in bins_obj {
                let Some(&bin_idx) = ctx.bin_index.get(bin_name.as_str()) else {
                    continue;
                };
                let Some(shape_obj) = shape_val.as_object() else {
                    continue;
                };
                let mult = shape_obj
                    .get("mult")
                    .and_then(Value::as_f64)
                    .filter(|m| m.is_finite() && *m > 0.0)
                    .unwrap_or(1.0);
                let mut entry_map: BTreeMap<u8, u8> = BTreeMap::new();
                for var in &variables {
                    let Some(var_val) = shape_obj.get(&var.key) else {
                        continue;
                    };
                    let Some(arr) = var_val
                        .as_array()
                        .or_else(|| var_val.get("sparse").and_then(Value::as_array))
                    else {
                        continue;
                    };
                    if !arr.len().is_multiple_of(2) {
                        return Err(format!(
                            "bin_hists: signal_shapes '{sig_key}'/'{bin_name}'/'{}' must have even length, got {}",
                            var.key,
                            arr.len()
                        ));
                    }
                    let n_slots = var.n_slots as usize;
                    for pair in arr.chunks_exact(2) {
                        let hbin = json_to_usize(&pair[0]).ok_or_else(|| {
                            format!(
                                "bin_hists: signal_shapes '{sig_key}'/'{bin_name}'/'{}' has invalid bin index",
                                var.key
                            )
                        })?;
                        if hbin >= n_slots {
                            return Err(format!(
                                "bin_hists: signal_shapes '{sig_key}'/'{bin_name}'/'{}' bin index {} out of range 0..{}",
                                var.key, hbin, n_slots
                            ));
                        }
                        let q_val = json_to_usize(&pair[1]).unwrap_or(0);
                        if q_val > 0 {
                            let q = q_val.clamp(1, 255) as u8;
                            entry_map.insert(var.slot_offset + hbin as u8, q);
                        }
                    }
                }
                if !entry_map.is_empty() {
                    sig_pairs_map[sig_idx].insert(bin_idx, (mult, entry_map.into_iter().collect()));
                }
            }
        }
    }

    let sig_per_signal: Vec<Vec<BinHistSigPair>> = sig_pairs_map
        .into_iter()
        .map(|bin_map| {
            bin_map
                .into_iter()
                .map(|(bin_idx, (mult, entries))| BinHistSigPair {
                    bin_idx: bin_idx as u16,
                    mult,
                    entries,
                })
                .collect()
        })
        .collect();

    Ok(BinHistsData {
        variables,
        total_slots,
        bkg_per_bin,
        sig_per_signal,
    })
}

/// Encode [`BinHistsData`] into the compact gzipped Base64 `"bin_hists_gz"` payload object.
fn encode_bin_hists_gz(hists: &BinHistsData) -> Value {
    let n_bins = hists.bkg_per_bin.len();
    let n_signals = hists.sig_per_signal.len();

    let mut bkg_offsets_raw = Vec::with_capacity((n_bins + 1) * 4);
    let mut bkg_cursor: u32 = 0;
    bkg_offsets_raw.extend_from_slice(&bkg_cursor.to_le_bytes());
    let mut n_bkg: usize = 0;
    for recs in &hists.bkg_per_bin {
        n_bkg += recs.len();
        bkg_cursor = bkg_cursor.saturating_add(recs.len() as u32);
        bkg_offsets_raw.extend_from_slice(&bkg_cursor.to_le_bytes());
    }

    let mut bkg_data = vec![0u8; 7 * n_bkg];
    let val_base = 3 * n_bkg;
    let mut i = 0usize;
    for recs in &hists.bkg_per_bin {
        for rec in recs {
            bkg_data[i] = rec.era_idx;
            bkg_data[n_bkg + i] = rec.part_comp;
            bkg_data[2 * n_bkg + i] = rec.flat_hbin;
            let vf = if rec.value.is_finite() {
                rec.value as f32
            } else {
                0.0f32
            };
            let vb = (vf.to_bits() & 0xFFFF_FC00).to_le_bytes();
            bkg_data[val_base + i] = vb[0];
            bkg_data[val_base + n_bkg + i] = vb[1];
            bkg_data[val_base + 2 * n_bkg + i] = vb[2];
            bkg_data[val_base + 3 * n_bkg + i] = vb[3];
            i += 1;
        }
    }

    let mut sig_offsets_raw = Vec::with_capacity((n_signals + 1) * 4);
    let mut pair_cursor: u32 = 0;
    sig_offsets_raw.extend_from_slice(&pair_cursor.to_le_bytes());
    let mut n_sig_pairs: usize = 0;
    let mut n_sig_entries: usize = 0;
    for pairs in &hists.sig_per_signal {
        n_sig_pairs += pairs.len();
        pair_cursor = pair_cursor.saturating_add(pairs.len() as u32);
        sig_offsets_raw.extend_from_slice(&pair_cursor.to_le_bytes());
        for p in pairs {
            n_sig_entries += p.entries.len();
        }
    }

    let mut pair_bins_raw = Vec::with_capacity(n_sig_pairs * 2);
    let mut pair_mult_raw = Vec::with_capacity(n_sig_pairs * 2);
    let mut pair_offsets_raw = Vec::with_capacity((n_sig_pairs + 1) * 4);
    let mut sig_hbin_raw = Vec::with_capacity(n_sig_entries);
    let mut sig_q_raw = Vec::with_capacity(n_sig_entries);

    let mut entry_cursor: u32 = 0;
    pair_offsets_raw.extend_from_slice(&entry_cursor.to_le_bytes());
    for pairs in &hists.sig_per_signal {
        for p in pairs {
            pair_bins_raw.extend_from_slice(&p.bin_idx.to_le_bytes());
            let mult_u16 = (p.mult * 1000.0).round().clamp(0.0, 65535.0) as u16;
            pair_mult_raw.extend_from_slice(&mult_u16.to_le_bytes());
            for &(fh, q) in &p.entries {
                sig_hbin_raw.push(fh);
                sig_q_raw.push(q);
            }
            entry_cursor = entry_cursor.saturating_add(p.entries.len() as u32);
            pair_offsets_raw.extend_from_slice(&entry_cursor.to_le_bytes());
        }
    }

    let variables_json: Vec<Value> = hists
        .variables
        .iter()
        .map(|v| {
            let vlines_json: Vec<Value> = v
                .vlines
                .iter()
                .map(|vl| {
                    json!({
                        "x": vl.x,
                        "label": vl.label,
                        "color": vl.color,
                    })
                })
                .collect();
            json!({
                "key": v.key,
                "label": v.label,
                "xlabel": v.xlabel,
                "ylabel_unit": v.ylabel_unit,
                "edges": v.edges,
                "vlines": vlines_json,
                "slot_offset": v.slot_offset,
                "n_slots": v.n_slots,
            })
        })
        .collect();

    json!({
        "variables": variables_json,
        "total_slots": hists.total_slots,
        "n_bins": n_bins,
        "n_bkg_records": n_bkg,
        "bkg_offsets_b64": base64_encode(&gzip_bytes(&bkg_offsets_raw)),
        "bkg_data_b64": base64_encode(&gzip_bytes(&bkg_data)),
        "n_signals": n_signals,
        "n_sig_pairs": n_sig_pairs,
        "n_sig_entries": n_sig_entries,
        "sig_offsets_b64": base64_encode(&gzip_bytes(&sig_offsets_raw)),
        "sig_pair_bins_b64": base64_encode(&gzip_bytes(&pair_bins_raw)),
        "sig_pair_mult_b64": base64_encode(&gzip_bytes(&pair_mult_raw)),
        "sig_pair_offsets_b64": base64_encode(&gzip_bytes(&pair_offsets_raw)),
        "sig_hbin_b64": base64_encode(&gzip_bytes(&sig_hbin_raw)),
        "sig_q_b64": base64_encode(&gzip_bytes(&sig_q_raw)),
    })
}

fn serialize_era_bkg_slice(channels: &[Vec<(usize, YieldTriple)>]) -> Vec<Value> {
    channels
        .iter()
        .map(|entries| {
            let mut flat = Vec::with_capacity(entries.len() * 4);
            for &(bin_idx, t) in entries {
                flat.push(json!(bin_idx));
                flat.push(json!(clean_bkg_float(t.value)));
                flat.push(json!(t.raw.max(0.0).round() as u64));
                flat.push(json!(clean_bkg_float(t.error())));
            }
            Value::Array(flat)
        })
        .collect()
}

fn readable_attr_label(key: &str) -> String {
    if key.chars().any(|c| c.is_ascii_uppercase()) {
        key.replace('_', " ")
    } else {
        key.split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut ch = w.chars();
                match ch.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), ch.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl Yields3dDataset {
    /// Load a single-era or multi-era `yields.json` file from disk and build a sorted [`Yields3dDataset`].
    pub fn load(path: &Path, opts: &LoadOptions) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse_json_str(&text, opts).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Load from either a single JSON path or explicit `--era NAME=FILE` pairs in `opts.era_files`.
    pub fn load_with_options(input: Option<&Path>, opts: &LoadOptions) -> Result<Self, String> {
        if !opts.era_files.is_empty() {
            if input.is_some() {
                return Err(
                    "pass either a single <yields.json> file or repeatable --era NAME=FILE, not both"
                        .into(),
                );
            }
            let mut era_inputs: Vec<(String, Option<f64>, Yields)> =
                Vec::with_capacity(opts.era_files.len());
            let mut merged_meta = ParsedMetaFields::default();
            for (era_name, path) in &opts.era_files {
                let (y, m) = load_single_era_file(path)?;
                merged_meta.saw_raw |= m.saw_raw;
                merged_meta.saw_err |= m.saw_err;
                if merged_meta.energy_label.is_none() {
                    merged_meta.energy_label = m.energy_label;
                }
                if merged_meta.title.is_none() {
                    merged_meta.title = m.title;
                }
                if merged_meta.subtitle.is_none() {
                    merged_meta.subtitle = m.subtitle;
                }
                if merged_meta.cms_label.is_none() {
                    merged_meta.cms_label = m.cms_label;
                }
                if merged_meta.lumi_label.is_none() {
                    merged_meta.lumi_label = m.lumi_label;
                }
                if merged_meta.sideband_label.is_none() {
                    merged_meta.sideband_label = m.sideband_label;
                }
                if merged_meta.bin_hists.is_none() {
                    merged_meta.bin_hists = m.bin_hists;
                }
                if merged_meta.limits.is_none() {
                    merged_meta.limits = m.limits;
                }
                merged_meta.bin_meta.extend(m.bin_meta);
                era_inputs.push((era_name.clone(), None, y));
            }
            era_inputs.sort_by(|a, b| era_rank(&a.0).cmp(&era_rank(&b.0)));
            return Self::from_multi_era_with_meta(era_inputs, true, merged_meta, opts);
        }
        let path = input.ok_or("missing <yields.json> (or pass repeatable --era NAME=FILE)")?;
        Self::load(path, opts)
    }

    /// Load a multi-ID comparison dataset from a `--compare SPEC.json` specification file.
    pub fn load_compare_spec(spec_path: &Path, opts: &LoadOptions) -> Result<Self, String> {
        compare::load_compare_spec(spec_path, opts)
    }

    /// Stitch two or more already-rendered `yields_3d.html` files into a multi-ID comparison dataset.
    pub fn load_stitched_html(
        inputs: &[(Option<String>, PathBuf)],
        opts: &LoadOptions,
    ) -> Result<Self, String> {
        compare::load_stitched_html(inputs, opts)
    }

    /// Parse either a multi-era `{"eras": {...}}` JSON string or classic flat / wrapped `yields.json`.
    pub fn parse_json_str(text: &str, opts: &LoadOptions) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let top = v.as_object().ok_or("expected a top-level JSON object")?;
        let mut meta = extract_top_level_meta(top);

        if let Some(eras_obj) = top.get("eras").and_then(Value::as_object) {
            if eras_obj.is_empty() {
                return Err("multi-era JSON has an empty \"eras\" object".into());
            }
            let era_lumi: HashMap<String, f64> = top
                .get("era_lumi")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, val)| val.as_f64().map(|l| (k.clone(), l)))
                        .collect()
                })
                .unwrap_or_default();

            let mut era_inputs: Vec<(String, Option<f64>, Yields)> =
                Vec::with_capacity(eras_obj.len());
            for (era_key, era_val) in eras_obj {
                let Some(bins_obj) = era_val.as_object() else {
                    continue;
                };
                let (y, has_raw, has_err) = parse_wrapped_or_flat_bins(bins_obj);
                meta.saw_raw |= has_raw;
                meta.saw_err |= has_err;
                let lumi = era_lumi.get(era_key).copied();
                era_inputs.push((era_key.clone(), lumi, y));
            }
            era_inputs.sort_by(|a, b| era_rank(&a.0).cmp(&era_rank(&b.0)));
            return Self::from_multi_era_with_meta(era_inputs, true, meta, opts);
        }

        let (y, has_raw, has_err) = parse_wrapped_or_flat_bins(top);
        if y.bins.is_empty() {
            return Err("no bins".into());
        }
        meta.saw_raw = has_raw;
        meta.saw_err = has_err;
        Self::from_multi_era_with_meta(vec![("all".into(), None, y)], false, meta, opts)
    }

    /// Build a sorted [`Yields3dDataset`] from an in-memory single-era [`Yields`] table.
    pub fn from_yields(yields: &Yields, opts: &LoadOptions) -> Result<Self, String> {
        Self::from_multi_era(vec![("all".into(), None, yields.clone())], false, None, opts)
    }

    /// Build a sorted [`Yields3dDataset`] from one or more per-era [`Yields`] tables.
    pub fn from_multi_era(
        era_inputs: Vec<(String, Option<f64>, Yields)>,
        explicit_eras: bool,
        energy_label: Option<String>,
        opts: &LoadOptions,
    ) -> Result<Self, String> {
        let mut saw_raw = false;
        let mut saw_err = false;
        for (_, _, yields) in &era_inputs {
            for procs in yields.bins.values() {
                for (proc_name, y) in procs {
                    if is_summary_process(proc_name) {
                        continue;
                    }
                    if y.raw.is_finite() && y.raw > 0.0 {
                        saw_raw = true;
                    }
                    if y.error.is_finite() && y.error.abs() > 0.0 {
                        saw_err = true;
                    }
                }
            }
        }
        let meta = ParsedMetaFields {
            energy_label,
            saw_raw,
            saw_err,
            ..ParsedMetaFields::default()
        };
        Self::from_multi_era_with_meta(era_inputs, explicit_eras, meta, opts)
    }

    fn from_multi_era_with_meta(
        era_inputs: Vec<(String, Option<f64>, Yields)>,
        explicit_eras: bool,
        file_meta: ParsedMetaFields,
        opts: &LoadOptions,
    ) -> Result<Self, String> {
        if era_inputs.is_empty() {
            return Err("no eras supplied".into());
        }
        let styles = ProcessStyleTable::load(opts.processes_file.as_deref())?;
        let mut overrides = file_meta.bin_meta;
        if let Some(path) = &opts.bins_file {
            overrides.extend(load_bin_meta_overrides(path)?);
        }

        let mut all_bin_names: BTreeSet<String> = BTreeSet::new();
        let mut bkg_keys: BTreeSet<String> = BTreeSet::new();
        let mut sig_keys: BTreeSet<String> = BTreeSet::new();
        let mut has_data = false;

        for (_, _, yields) in &era_inputs {
            has_data |= yields.has_data;
            for (bin_name, procs) in &yields.bins {
                all_bin_names.insert(bin_name.clone());
                for proc_name in procs.keys() {
                    if is_summary_process(proc_name) {
                        continue;
                    }
                    if is_data_process(proc_name) {
                        has_data = true;
                    } else if is_signal_process(proc_name, &opts.signal_patterns) {
                        sig_keys.insert(proc_name.clone());
                    } else {
                        bkg_keys.insert(proc_name.clone());
                    }
                }
            }
        }
        if all_bin_names.is_empty() {
            return Err("no bins".into());
        }
        if all_bin_names.len() > u16::MAX as usize {
            return Err(format!(
                "too many bins ({}) for u16 binary index (max {})",
                all_bin_names.len(),
                u16::MAX
            ));
        }

        let has_joint = bkg_keys
            .iter()
            .any(|k| split_joint_process_source(k).is_some());

        let mut fallback_idx = 0usize;
        let (processes, fakes): (Vec<ProcessInfo>, Vec<ProcessInfo>) = if has_joint {
            let mut proc_map: BTreeMap<String, bool> = BTreeMap::new();
            let mut fake_map: BTreeMap<String, bool> = BTreeMap::new();
            for k in &bkg_keys {
                if let Some((proc_name, src)) = split_joint_process_source(k) {
                    proc_map.insert(proc_name.to_string(), false);
                    fake_map.insert(src.to_string(), src != "prompt");
                } else {
                    let is_f = is_fake_process(k);
                    proc_map.entry(k.clone()).or_insert(is_f);
                    if is_f {
                        fake_map.insert(k.clone(), true);
                    } else {
                        fake_map.insert("prompt".to_string(), false);
                    }
                }
            }
            let procs =
                build_process_infos(proc_map.into_iter().collect(), &styles, &mut fallback_idx);
            let fks =
                build_process_infos(fake_map.into_iter().collect(), &styles, &mut fallback_idx);
            (procs, fks)
        } else {
            let ordered_bkg: Vec<(String, bool)> = bkg_keys
                .iter()
                .map(|k| (k.clone(), is_fake_process(k)))
                .collect();
            let procs = build_process_infos(ordered_bkg, &styles, &mut fallback_idx);
            let any_fake = bkg_keys.iter().any(|k| is_fake_process(k));
            let fks = if any_fake {
                let mut fake_map: BTreeMap<String, bool> = BTreeMap::new();
                for k in &bkg_keys {
                    if is_fake_process(k) {
                        fake_map.insert(k.clone(), true);
                    } else {
                        fake_map.insert("prompt".to_string(), false);
                    }
                }
                build_process_infos(fake_map.into_iter().collect(), &styles, &mut fallback_idx)
            } else {
                Vec::new()
            };
            (procs, fks)
        };

        let fake_origin_keys: BTreeSet<&str> = fakes
            .iter()
            .filter(|f| f.is_fake)
            .map(|f| f.key.as_str())
            .collect();

        // Parse & sort signals
        let mut signals: Vec<SignalInfo> = sig_keys
            .into_iter()
            .map(|key| parse_signal_info(&key, SIGNAL_PALETTE[0]))
            .collect();
        signals.sort_by(cmp_signals);
        for (idx, sig) in signals.iter_mut().enumerate() {
            let default_col = default_signal_color(sig, idx).to_string();
            sig.color = styles
                .user_colors
                .get(&sig.key)
                .cloned()
                .unwrap_or(default_col);
            if let Some(lbl) = styles.user_labels.get(&sig.key) {
                sig.label = lbl.clone();
            }
        }

        // Pre-sort bins so every per-era sparse array is naturally sorted by bin_idx ascending
        let mut bins: Vec<BinEntry> = all_bin_names
            .into_iter()
            .map(|bin_name| {
                let mut meta = parse_bin_meta(&bin_name);
                if let Some(ov) = overrides.get(&bin_name) {
                    apply_meta_override(&mut meta, ov);
                }
                let bkg: BTreeMap<String, f64> =
                    processes.iter().map(|p| (p.key.clone(), 0.0)).collect();
                let bkg_by_fake: BTreeMap<String, f64> =
                    fakes.iter().map(|f| (f.key.clone(), 0.0)).collect();
                BinEntry {
                    bin: bin_name,
                    meta,
                    bkg,
                    bkg_by_fake,
                    bkg_err: 0.0,
                    total_bkg: 0.0,
                    total_fakes: 0.0,
                    signals: BTreeMap::new(),
                    data: None,
                }
            })
            .collect();
        bins.sort_by(cmp_bins);

        let n_bins = bins.len();
        let n_procs = processes.len();
        let n_fakes = fakes.len();
        let n_signals = signals.len();
        let n_eras = era_inputs.len();

        let proc_index: HashMap<&str, usize> = processes
            .iter()
            .enumerate()
            .map(|(i, p)| (p.key.as_str(), i))
            .collect();
        let fake_index: HashMap<&str, usize> = fakes
            .iter()
            .enumerate()
            .map(|(i, f)| (f.key.as_str(), i))
            .collect();
        let sig_index: HashMap<&str, usize> = signals
            .iter()
            .enumerate()
            .map(|(i, s)| (s.key.as_str(), i))
            .collect();

        let mut bin_var_bkg = vec![0.0_f64; n_bins];
        let mut bkg_eras: Vec<EraBkgData> = Vec::with_capacity(n_eras);
        let mut signal_records: Vec<Vec<SignalRecord>> = vec![Vec::new(); n_signals * n_eras];
        let mut proc_buf = vec![YieldTriple::default(); n_procs];
        let mut fake_buf = vec![YieldTriple::default(); n_fakes];

        for (era_idx, (era_name, _, yields)) in era_inputs.iter().enumerate() {
            let mut era_proc: Vec<Vec<(usize, YieldTriple)>> = vec![Vec::new(); n_procs];
            let mut era_fake: Vec<Vec<(usize, YieldTriple)>> = vec![Vec::new(); n_fakes];

            for (bin_idx, bin_entry) in bins.iter_mut().enumerate() {
                let Some(procs) = yields.bins.get(&bin_entry.bin) else {
                    continue;
                };
                proc_buf.fill(YieldTriple::default());
                fake_buf.fill(YieldTriple::default());

                for (proc_name, y) in procs {
                    if is_summary_process(proc_name) {
                        continue;
                    }
                    let raw = if y.raw.is_finite() { y.raw } else { 0.0 };
                    let val = if y.value.is_finite() { y.value } else { 0.0 };
                    let err = if y.error.is_finite() { y.error } else { 0.0 };

                    if is_data_process(proc_name) {
                        *bin_entry.data.get_or_insert(0.0) += val;
                        continue;
                    }
                    if let Some(&sig_idx) = sig_index.get(proc_name.as_str()) {
                        if raw > 0.0 || val.abs() > 1e-6 {
                            let raw_u32 = raw.max(0.0).round().min(u32::MAX as f64) as u32;
                            signal_records[sig_idx * n_eras + era_idx].push(SignalRecord {
                                bin_idx: bin_idx as u16,
                                raw: raw_u32,
                                value: val,
                                err: err.abs(),
                            });
                            *bin_entry.signals.entry(proc_name.clone()).or_insert(0.0) += val;
                        }
                        continue;
                    }

                    // Background entry
                    bin_entry.total_bkg += val;
                    bin_var_bkg[bin_idx] += err * err;

                    let (p_key, f_key) = classify_bkg_key(proc_name, has_joint, n_fakes > 0);

                    if let Some(&pi) = proc_index.get(p_key) {
                        proc_buf[pi].add(raw, val, err);
                    }
                    if let Some(fk) = f_key {
                        if let Some(&fi) = fake_index.get(fk) {
                            fake_buf[fi].add(raw, val, err);
                        }
                    }
                }

                for (pi, &t) in proc_buf.iter().enumerate() {
                    if t.is_nonzero() {
                        era_proc[pi].push((bin_idx, t));
                        *bin_entry.bkg.entry(processes[pi].key.clone()).or_insert(0.0) += t.value;
                    }
                }
                for (fi, &t) in fake_buf.iter().enumerate() {
                    if t.is_nonzero() {
                        era_fake[fi].push((bin_idx, t));
                        *bin_entry
                            .bkg_by_fake
                            .entry(fakes[fi].key.clone())
                            .or_insert(0.0) += t.value;
                    }
                }
            }

            bkg_eras.push(EraBkgData {
                era: era_name.clone(),
                proc: era_proc,
                fake: era_fake,
            });
        }

        for (bin_idx, bin_entry) in bins.iter_mut().enumerate() {
            bin_entry.bkg_err = bin_var_bkg[bin_idx].sqrt();
            bin_entry.total_fakes = bin_entry
                .bkg_by_fake
                .iter()
                .filter(|(k, _)| fake_origin_keys.contains(k.as_str()))
                .map(|(_, &v)| v)
                .sum();
        }

        let bin_hists_val: Option<Value> = if let Some(path) = &opts.hists_file {
            Some(load_json_maybe_gz(path)?)
        } else {
            file_meta.bin_hists
        };
        let bin_hists = if let Some(ref bh_val) = bin_hists_val {
            let era_index: HashMap<&str, usize> = era_inputs
                .iter()
                .enumerate()
                .map(|(i, (name, _, _))| (name.as_str(), i))
                .collect();
            let bin_index: HashMap<&str, usize> = bins
                .iter()
                .enumerate()
                .map(|(i, b)| (b.bin.as_str(), i))
                .collect();
            let ctx = BinHistLookup {
                bins: &bins,
                signals: &signals,
                era_index: &era_index,
                bin_index: &bin_index,
                proc_index: &proc_index,
                fake_index: &fake_index,
                sig_index: &sig_index,
                explicit_eras,
                has_joint,
                n_procs,
                n_fakes,
                n_eras,
            };
            Some(parse_bin_hists(bh_val, &ctx)?)
        } else {
            None
        };

        let limits = if let Some(path) = &opts.limits_file {
            limits::load_limits_file(path, &signals)?
        } else if let Some(ref lim_val) = file_meta.limits {
            limits::parse_limits_value(lim_val, &signals)?
        } else {
            None
        };

        let eras = if explicit_eras {
            era_inputs
                .into_iter()
                .map(|(key, lumi, _)| EraInfo { key, lumi })
                .collect()
        } else {
            Vec::new()
        };

        Ok(Self {
            eras,
            energy_label: file_meta.energy_label,
            file_title: file_meta.title,
            file_subtitle: file_meta.subtitle,
            file_cms_label: file_meta.cms_label,
            file_lumi_label: file_meta.lumi_label,
            file_sideband_label: file_meta.sideband_label,
            has_raw: file_meta.saw_raw,
            has_err: file_meta.saw_err,
            processes,
            fakes,
            signals,
            bins,
            bkg_eras,
            signal_records,
            bin_hists,
            limits,
            default_variant: None,
            variants: Vec::new(),
            has_data,
        })
    }

    /// Whether this dataset carries non-fake SM physics processes beyond `"prompt"`.
    pub fn has_sm_processes(&self) -> bool {
        self.processes
            .iter()
            .any(|p| !p.is_fake && !p.key.eq_ignore_ascii_case("prompt"))
    }

    /// Resolve the default background breakdown mode (`By Process` vs `By Fake`).
    pub fn resolve_default_bkg_mode(&self, requested: Option<BkgMode>) -> BkgMode {
        match requested {
            Some(BkgMode::Fake) if !self.fakes.is_empty() => BkgMode::Fake,
            Some(BkgMode::Fake) => BkgMode::Process,
            Some(BkgMode::Process) => BkgMode::Process,
            None => {
                if !self.fakes.is_empty() && !self.has_sm_processes() {
                    BkgMode::Fake
                } else {
                    BkgMode::Process
                }
            }
        }
    }

    /// Resolve the default region key (`"2L0SJ"`, `"__ALL__"`, `"__MAIN__"`, or first non-sideband region).
    pub fn resolve_default_region(&self, requested: Option<&str>) -> String {
        if let Some(req) = requested {
            let trimmed = req.trim();
            if trimmed.eq_ignore_ascii_case("all") || trimmed == "__ALL__" {
                return "__ALL__".into();
            }
            if trimmed.eq_ignore_ascii_case("main") || trimmed == "__MAIN__" {
                return "__MAIN__".into();
            }
            if let Some(exact) = self
                .bins
                .iter()
                .find(|b| b.meta.region.eq_ignore_ascii_case(trimmed))
            {
                return exact.meta.region.clone();
            }
            return trimmed.to_string();
        }
        if self
            .bins
            .iter()
            .any(|b| b.meta.region == "2L0SJ" && !b.meta.is_sideband && b.meta.tier == "Gold")
        {
            return "2L0SJ".into();
        }
        if self
            .bins
            .iter()
            .any(|b| b.meta.region == "2L0SJ" && !b.meta.is_sideband)
        {
            return "2L0SJ".into();
        }
        if self.bins.len() <= 100 {
            return "__ALL__".into();
        }
        self.bins
            .iter()
            .find(|b| !b.meta.is_sideband)
            .map(|b| b.meta.region.clone())
            .unwrap_or_else(|| "__ALL__".into())
    }

    /// Resolve the default tier key (`"Gold"` if present in `region`, else `"__ALL__"`).
    pub fn resolve_default_tier(&self, region: &str, requested: Option<&str>) -> String {
        if let Some(req) = requested {
            let trimmed = req.trim();
            if trimmed.eq_ignore_ascii_case("all") || trimmed == "__ALL__" {
                return "__ALL__".into();
            }
            if let Some(exact) = self
                .bins
                .iter()
                .find(|b| b.meta.tier.eq_ignore_ascii_case(trimmed))
            {
                return exact.meta.tier.clone();
            }
            return trimmed.to_string();
        }
        let has_gold = self
            .bins
            .iter()
            .filter(|b| bin_matches_region(b, region))
            .any(|b| b.meta.tier == "Gold");
        if has_gold {
            "Gold".into()
        } else {
            "__ALL__".into()
        }
    }

    /// Resolve the default selected signal key for the dataset's default slice.
    pub fn resolve_default_signal(&self, requested: Option<&str>) -> String {
        let default_region = self.resolve_default_region(None);
        let default_tier = self.resolve_default_tier(&default_region, None);
        self.resolve_default_signal_in_slice(&default_region, &default_tier, requested)
    }

    /// Resolve the default selected signal key inside a specific `(region, tier)` slice:
    /// explicit `--signal-select` wins; else prefer `TSlepSlep:SMS_25000_24500` (or `TSlepSlep`
    /// closest to `(m_parent=250, delta_m=5)`) with non-zero yield in the slice; else the first
    /// signal with non-zero yield in the slice; else `signals.first()`.
    pub fn resolve_default_signal_in_slice(
        &self,
        region: &str,
        tier: &str,
        requested: Option<&str>,
    ) -> String {
        if let Some(req) = requested {
            let trimmed = req.trim();
            if !trimmed.is_empty() {
                if let Some(s) = self.signals.iter().find(|s| s.key == trimmed) {
                    return s.key.clone();
                }
                if let Some(s) = self
                    .signals
                    .iter()
                    .find(|s| s.key.eq_ignore_ascii_case(trimmed) || s.label.eq_ignore_ascii_case(trimmed))
                {
                    return s.key.clone();
                }
                if let Some(s) = self
                    .signals
                    .iter()
                    .find(|s| wildcard(trimmed, &s.key) || s.key.contains(trimmed))
                {
                    return s.key.clone();
                }
            }
        }
        if self.signals.is_empty() {
            return String::new();
        }

        // Accumulate positive signal yields inside the active slice (falling back to all bins if empty)
        let mut slice_bins: Vec<&BinEntry> = self
            .bins
            .iter()
            .filter(|b| bin_matches_region(b, region) && bin_matches_tier(b, tier))
            .collect();
        if slice_bins.is_empty() {
            slice_bins = self.bins.iter().collect();
        }
        let mut sig_totals: HashMap<&str, f64> = HashMap::new();
        for b in &slice_bins {
            for (k, &v) in &b.signals {
                if v.is_finite() && v > 0.0 {
                    *sig_totals.entry(k.as_str()).or_insert(0.0) += v;
                }
            }
        }
        let has_yield = |key: &str| sig_totals.get(key).copied().unwrap_or(0.0) > 1e-6;

        // 1. Exact contour benchmark `TSlepSlep:SMS_25000_24500` when populated in slice
        if let Some(exact) = self
            .signals
            .iter()
            .find(|s| s.key == "TSlepSlep:SMS_25000_24500" && has_yield(&s.key))
        {
            return exact.key.clone();
        }

        // 2. Populated `TSlepSlep` point closest to (m_parent=250, delta_m=5)
        if let Some(best_slep) = self
            .signals
            .iter()
            .filter(|s| {
                (s.model.starts_with("TSlepSlep") || s.key.contains("TSlepSlep"))
                    && has_yield(&s.key)
            })
            .min_by(|a, b| {
                let score = |s: &SignalInfo| -> f64 {
                    match (s.m_parent, s.delta_m) {
                        (Some(mp), Some(dm)) => {
                            let d_dm = (dm - 5.0) / 5.0;
                            let d_mp = (mp - 250.0) / 50.0;
                            d_dm * d_dm + d_mp * d_mp
                        }
                        _ => f64::INFINITY,
                    }
                };
                score(a)
                    .total_cmp(&score(b))
                    .then_with(|| a.key.cmp(&b.key))
            })
        {
            return best_slep.key.clone();
        }

        // 3. First signal (in sorted model/mass order) with non-zero yield in the slice
        if let Some(first_nz) = self.signals.iter().find(|s| has_yield(&s.key)) {
            return first_nz.key.clone();
        }

        // 4. Fallback to first signal
        self.signals
            .first()
            .map(|s| s.key.clone())
            .unwrap_or_default()
    }

    /// Filter bins matching a resolved `region` (`"__ALL__"`, `"__MAIN__"`, or region name) and `tier`.
    pub fn filter_bins(&self, region: &str, tier: &str) -> Vec<&BinEntry> {
        self.bins
            .iter()
            .filter(|b| bin_matches_region(b, region) && bin_matches_tier(b, tier))
            .collect()
    }

    /// Resolve the display title (CLI override -> JSON `"title"` -> `"Signal vs. Background Yields"`).
    pub fn resolve_title(&self, opts: &PayloadOptions) -> String {
        if !opts.title.trim().is_empty() {
            opts.title.clone()
        } else if let Some(t) = &self.file_title {
            t.clone()
        } else {
            "Signal vs. Background Yields".into()
        }
    }

    /// Resolve the display subtitle (CLI override -> JSON `"subtitle"` -> `""`).
    pub fn resolve_subtitle(&self, opts: &PayloadOptions) -> String {
        if !opts.subtitle.trim().is_empty() {
            opts.subtitle.clone()
        } else if let Some(s) = &self.file_subtitle {
            s.clone()
        } else {
            String::new()
        }
    }

    /// Resolve the experiment/CMS stamp (explicit CLI -> JSON `"experiment_label"`/`"cms_label"` including `""` -> `"CMS Simulation"`).
    pub fn resolve_cms_label(&self, opts: &PayloadOptions) -> String {
        if let Some(ref lbl) = opts.cms_label {
            lbl.clone()
        } else if let Some(ref lbl) = self.file_cms_label {
            tlatex_to_unicode(lbl)
        } else {
            "CMS Simulation".into()
        }
    }

    /// Resolve the sideband terminology label (`"b-tagged sidebands"` for KU-style sidebands, `"sidebands"` generically, or explicit override).
    pub fn resolve_sideband_label(&self, requested: Option<&str>) -> String {
        if let Some(s) = requested.map(str::trim).filter(|s| !s.is_empty()) {
            return s.to_string();
        }
        if let Some(s) = self
            .file_sideband_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return s.to_string();
        }
        let has_ku_sideband = self.bins.iter().any(|b| {
            (b.meta.is_sideband
                && (b.meta.region.contains("SJ")
                    || b.meta.region.starts_with("2L")
                    || b.meta.region.starts_with("3L")
                    || b.meta.region.starts_with("4L")))
                || b.meta.category.eq_ignore_ascii_case("b-tag")
                || b.bin.to_ascii_lowercase().contains("btag")
        });
        if has_ku_sideband {
            "b-tagged sidebands".into()
        } else {
            "sidebands".into()
        }
    }

    /// Auto-discover genuinely varying dimensions (`> 1` distinct non-`"all"` value) plus defaults.
    fn discover_dimensions(&self) -> (Vec<(String, String)>, String, String) {
        let count_distinct = |getter: fn(&BinEntry) -> &str| -> usize {
            self.bins
                .iter()
                .map(getter)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
                .collect::<BTreeSet<_>>()
                .len()
        };

        let mut dims: Vec<(String, String)> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        fn push_dim(
            dims: &mut Vec<(String, String)>,
            seen: &mut BTreeSet<String>,
            key: &str,
            label: &str,
        ) {
            if seen.insert(key.to_string()) {
                dims.push((key.to_string(), label.to_string()));
            }
        }

        let n_cat = count_distinct(|b| &b.meta.category);
        let n_risr = count_distinct(|b| &b.meta.risr);
        let n_ptisr = count_distinct(|b| &b.meta.ptisr);
        let n_mperp = count_distinct(|b| &b.meta.mperp);
        let n_reg = count_distinct(|b| &b.meta.region);
        let n_tier = count_distinct(|b| &b.meta.tier);
        let n_lephad = count_distinct(|b| &b.meta.lephad);

        if n_cat > 1 {
            push_dim(&mut dims, &mut seen, "category", "Charge / Flavor");
        }
        if n_risr > 1 {
            push_dim(&mut dims, &mut seen, "RISR", "R(ISR)");
        }
        if n_ptisr > 1 {
            push_dim(&mut dims, &mut seen, "PTISR", "pT(ISR)");
        }
        if n_mperp > 1 {
            push_dim(&mut dims, &mut seen, "Mperp", "M\u{22A5}");
        }
        if n_reg > 1 {
            push_dim(&mut dims, &mut seen, "region", "Region");
        }
        if n_tier > 1 {
            push_dim(&mut dims, &mut seen, "tier", "Tier");
        }
        if n_reg > 1 && n_tier > 1 {
            push_dim(&mut dims, &mut seen, "region_tier", "Region \u{00B7} Tier");
        }
        if n_lephad > 1 {
            push_dim(&mut dims, &mut seen, "lephad", "lep/had E");
        }

        // Collect arbitrary attributes from `BinMeta.attrs` that have > 1 distinct non-"all" value.
        // Order categorical attributes ahead of numeric/interval attributes (tie-break case-insensitively)
        // so rows default naturally to categories (e.g. `channel`) and columns to kinematics (e.g. `MET`).
        let mut attr_keys: BTreeSet<&str> = BTreeSet::new();
        for b in &self.bins {
            for k in b.meta.attrs.keys() {
                attr_keys.insert(k.as_str());
            }
        }
        let mut varying_attrs: Vec<(u8, String, &str)> = Vec::new();
        for k in attr_keys {
            if seen.contains(k) {
                continue;
            }
            let vals: BTreeSet<&str> = self
                .bins
                .iter()
                .filter_map(|b| b.meta.attrs.get(k).map(String::as_str))
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
                .collect();
            if vals.len() > 1 {
                let all_numeric = vals.iter().all(|v| interval_sort_key(v).0 == 1);
                varying_attrs.push((u8::from(all_numeric), k.to_ascii_lowercase(), k));
            }
        }
        varying_attrs.sort();
        for (_, _, k) in varying_attrs {
            let lbl = readable_attr_label(k);
            push_dim(&mut dims, &mut seen, k, &lbl);
        }

        let default_row_dim = if dims.iter().any(|(k, _)| k == "category") {
            "category".to_string()
        } else if let Some((first_k, _)) = dims.first() {
            first_k.clone()
        } else {
            "bin".to_string()
        };

        let default_col_dim = if dims.iter().any(|(k, _)| k == "RISR") && default_row_dim != "RISR" {
            "RISR".to_string()
        } else if let Some((k, _)) = dims.iter().find(|(k, _)| k != &default_row_dim) {
            k.clone()
        } else {
            "compact".to_string()
        };

        push_dim(&mut dims, &mut seen, "compact", "Compact Grid");
        (dims, default_row_dim, default_col_dim)
    }

    /// Serialize this dataset into the canonical compact multi-era + gzipped binary JSON payload
    /// schema consumed by the interactive HTML viewer.
    pub fn to_json_value(&self, opts: &PayloadOptions) -> Value {
        let title = self.resolve_title(opts);
        let subtitle = self.resolve_subtitle(opts);
        let cms_label = self.resolve_cms_label(opts);
        let sideband_label = self.resolve_sideband_label(opts.sideband_label.as_deref());
        let default_region = self.resolve_default_region(opts.region.as_deref());
        let default_tier = self.resolve_default_tier(&default_region, opts.tier.as_deref());
        let default_signal = self.resolve_default_signal_in_slice(
            &default_region,
            &default_tier,
            opts.signal_select.as_deref(),
        );
        let default_bkg_mode = self.resolve_default_bkg_mode(opts.bkg_mode);
        let default_view = match opts.default_view.trim().to_ascii_lowercase().as_str() {
            "3d" => "3d",
            "2d" => "2d",
            _ => "table",
        };
        let energy_label = opts
            .energy_label
            .clone()
            .or_else(|| self.energy_label.clone())
            .unwrap_or_default();

        let lumi_label = if !opts.lumi_label.is_empty() {
            opts.lumi_label.clone()
        } else if let Some(ref fl) = self.file_lumi_label {
            fl.clone()
        } else if !self.eras.is_empty() && self.eras.iter().all(|e| e.lumi.is_some()) {
            let sum: f64 = self.eras.iter().filter_map(|e| e.lumi).sum();
            let num = fmt_compact_num(sum.round());
            if energy_label.is_empty() {
                format!("{num} fb\u{207B}\u{00B9}")
            } else {
                format!("{num} fb\u{207B}\u{00B9} ({energy_label})")
            }
        } else {
            String::new()
        };

        let eras_json: Vec<Value> = self
            .eras
            .iter()
            .map(|e| {
                json!({
                    "key": e.key,
                    "lumi": e.lumi,
                })
            })
            .collect();

        let proc_to_json = |p: &ProcessInfo| {
            json!({
                "key": p.key,
                "label": p.label,
                "color": p.color,
                "is_fake": p.is_fake,
            })
        };
        let processes_json: Vec<Value> = self.processes.iter().map(proc_to_json).collect();
        let fakes_json: Vec<Value> = self.fakes.iter().map(proc_to_json).collect();

        let signals_json: Vec<Value> = self
            .signals
            .iter()
            .map(|s| {
                json!({
                    "key": s.key,
                    "model": s.model,
                    "point": s.point,
                    "m_parent": s.m_parent,
                    "delta_m": s.delta_m,
                    "label": s.label,
                    "color": s.color,
                })
            })
            .collect();

        let bins_json: Vec<Value> = self
            .bins
            .iter()
            .map(|b| {
                json!({
                    "bin": b.bin,
                    "region": b.meta.region,
                    "is_sideband": b.meta.is_sideband,
                    "tier": b.meta.tier,
                    "category": b.meta.category,
                    "PTISR": b.meta.ptisr,
                    "RISR": b.meta.risr,
                    "Mperp": b.meta.mperp,
                    "lephad": b.meta.lephad,
                    "attrs": b.meta.attrs,
                })
            })
            .collect();

        let serialize_bkg_eras = |eras_data: &[EraBkgData]| -> Value {
            Value::Array(
                eras_data
                    .iter()
                    .map(|eb| {
                        json!({
                            "era": eb.era,
                            "proc": serialize_era_bkg_slice(&eb.proc),
                            "fake": serialize_era_bkg_slice(&eb.fake),
                        })
                    })
                    .collect(),
            )
        };

        let (
            bkg_eras_val,
            signal_blob_gz_val,
            bin_hists_gz_val,
            default_variant_val,
            variants_val,
            has_bin_hists,
        ) = if !self.variants.is_empty() {
            let def_id = self
                .default_variant
                .as_deref()
                .unwrap_or(&self.variants[0].id);
            let vars_json: Vec<Value> = self
                .variants
                .iter()
                .map(|v| {
                    let n_eras = v.bkg_eras.len().max(1);
                    json!({
                        "id": v.id,
                        "label": v.label,
                        "title": v.title,
                        "color": v.color,
                        "bkg_eras": serialize_bkg_eras(&v.bkg_eras),
                        "signal_blob_gz": encode_signal_blob_gz(
                            self.signals.len(),
                            n_eras,
                            &v.signal_records,
                        ),
                        "bin_hists_gz": v
                            .bin_hists
                            .as_ref()
                            .map(encode_bin_hists_gz)
                            .unwrap_or(Value::Null),
                    })
                })
                .collect();
            let any_bh = self.variants.iter().any(|v| v.bin_hists.is_some());
            (
                Value::Null,
                Value::Null,
                Value::Null,
                json!(def_id),
                Value::Array(vars_json),
                any_bh,
            )
        } else {
            let n_eras = self.bkg_eras.len().max(1);
            (
                serialize_bkg_eras(&self.bkg_eras),
                encode_signal_blob_gz(self.signals.len(), n_eras, &self.signal_records),
                self.bin_hists
                    .as_ref()
                    .map(encode_bin_hists_gz)
                    .unwrap_or(Value::Null),
                Value::Null,
                Value::Null,
                self.bin_hists.is_some(),
            )
        };

        let active_id_prefix = if self.variants.is_empty() {
            limits::extract_specific_id_prefix(&title)
        } else {
            None
        };
        let limits_json = self
            .limits
            .as_ref()
            .map(|lim| limits::encode_limits_json(lim, active_id_prefix))
            .unwrap_or(Value::Null);

        let (dims, default_row_dim, default_col_dim) = self.discover_dimensions();
        let dimensions_json: Vec<Value> = dims
            .into_iter()
            .map(|(key, label)| json!({ "key": key, "label": label }))
            .collect();

        let capabilities = json!({
            "has_raw": self.has_raw,
            "has_err": self.has_err,
            "has_effective": self.has_err,
            "has_signals": !self.signals.is_empty(),
            "has_fakes": !self.fakes.is_empty(),
            "has_sidebands": self.bins.iter().any(|b| b.meta.is_sideband),
            "has_multi_eras": self.eras.len() > 1,
            "has_bin_hists": has_bin_hists,
            "has_limits": self.limits.is_some(),
            "has_variants": self.variants.len() > 1,
            "sideband_label": sideband_label,
        });

        json!({
            "title": title,
            "subtitle": subtitle,
            "cms_label": cms_label,
            "lumi_label": lumi_label,
            "energy_label": energy_label,
            "eras": eras_json,
            "capabilities": capabilities,
            "dimensions": dimensions_json,
            "default_row_dim": default_row_dim,
            "default_col_dim": default_col_dim,
            "default_region": default_region,
            "default_tier": default_tier,
            "default_signal": default_signal,
            "default_bkg_mode": default_bkg_mode.as_str(),
            "default_view": default_view,
            "default_theme": opts.theme,
            "default_log_z": opts.log_z,
            "default_match_z": opts.match_z,
            "default_variant": default_variant_val,
            "processes": processes_json,
            "fakes": fakes_json,
            "signals": signals_json,
            "bins": bins_json,
            "bkg_eras": bkg_eras_val,
            "signal_blob_gz": signal_blob_gz_val,
            "bin_hists_gz": bin_hists_gz_val,
            "limits": limits_json,
            "variants": variants_val,
        })
    }

    /// Serialize this dataset to a JSON string.
    pub fn to_json_string(&self, opts: &PayloadOptions) -> Result<String, String> {
        serde_json::to_string(&self.to_json_value(opts))
            .map_err(|e| format!("failed to serialize yields3d payload: {e}"))
    }

    /// Render the interactive HTML page (or embeddable fragment when `embed == true`).
    pub fn render_html(&self, opts: &PayloadOptions, embed: bool) -> Result<String, String> {
        let payload = self.to_json_string(opts)?;
        let html_opts = html::HtmlOptions {
            title: self.resolve_title(opts),
            subtitle: self.resolve_subtitle(opts),
            theme: opts.theme.clone(),
            log_z: opts.log_z,
            match_z: opts.match_z,
        };
        Ok(if embed {
            html::render_embed_fragment(&payload, &html_opts)
        } else {
            html::render_html(&payload, &html_opts)
        })
    }
}

pub(crate) fn bin_matches_region(b: &BinEntry, region: &str) -> bool {
    if region.is_empty() || region == "__ALL__" || region.eq_ignore_ascii_case("all") {
        return true;
    }
    if region == "__MAIN__" || region.eq_ignore_ascii_case("main") {
        return !b.meta.is_sideband;
    }
    b.meta.region.eq_ignore_ascii_case(region) || wildcard(region, &b.meta.region)
}

pub(crate) fn bin_matches_tier(b: &BinEntry, tier: &str) -> bool {
    if tier.is_empty() || tier == "__ALL__" || tier.eq_ignore_ascii_case("all") {
        return true;
    }
    b.meta.tier.eq_ignore_ascii_case(tier) || wildcard(tier, &b.meta.tier)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutflow::Yield;

    #[test]
    fn parses_ku_modern_legacy_and_generic_bins() {
        let m1 = parse_bin_meta("2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7");
        assert_eq!(m1.region, "2L0SJ");
        assert!(!m1.is_sideband);
        assert_eq!(m1.tier, "Gold");
        assert_eq!(m1.category, "OS_ee");
        assert_eq!(m1.ptisr, "350\u{2013}\u{221E}");
        assert_eq!(m1.risr, "0.95\u{2013}1");
        assert_eq!(m1.mperp, "0\u{2013}7");
        assert_eq!(m1.lephad, "all");

        let m2 = parse_bin_meta("2L0SJ_sideband_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7");
        assert_eq!(m2.region, "2L0SJ_sideband");
        assert!(m2.is_sideband);
        assert_eq!(m2.tier, "Gold");
        assert_eq!(m2.category, "OS_ee");

        let m2b = parse_bin_meta("2L0SJ_sideband_Gold_PTISR250to350_RISR0p7to0p8");
        assert_eq!(m2b.region, "2L0SJ_sideband");
        assert!(m2b.is_sideband);
        assert_eq!(m2b.category, "sideband");
        assert_eq!(m2b.ptisr, "250\u{2013}350");
        assert_eq!(m2b.risr, "0.7\u{2013}0.8");

        let m3 = parse_bin_meta("3L0SJ_Gold_minMll_OSSF_PTISR300toinf_RISR0p9to1_Mperp0to30");
        assert_eq!(m3.region, "3L0SJ");
        assert_eq!(m3.tier, "Gold");
        assert_eq!(m3.category, "minMll_OSSF");
        assert_eq!(m3.ptisr, "300\u{2013}\u{221E}");
        assert_eq!(m3.risr, "0.9\u{2013}1");
        assert_eq!(m3.mperp, "0\u{2013}30");

        let m4 = parse_bin_meta("4L0SJ_Gold_hemispheres_3_1_PTISR200toinf_RISR0p8to1");
        assert_eq!(m4.region, "4L0SJ");
        assert_eq!(m4.category, "hemispheres_3_1");
        assert_eq!(m4.ptisr, "200\u{2013}\u{221E}");
        assert_eq!(m4.risr, "0.8\u{2013}1");
        assert_eq!(m4.mperp, "all");

        let m5 = parse_bin_meta(
            "2L1SJ_Silver_OS_mumu_PTISR250to350_RISR0p85to0p95_Mperp15to30_lephad_E_ratio0to0p5",
        );
        assert_eq!(m5.region, "2L1SJ");
        assert_eq!(m5.tier, "Silver");
        assert_eq!(m5.category, "OS_mumu");
        assert_eq!(m5.ptisr, "250\u{2013}350");
        assert_eq!(m5.risr, "0.85\u{2013}0.95");
        assert_eq!(m5.mperp, "15\u{2013}30");
        assert_eq!(m5.lephad, "0\u{2013}0.5");

        let legacy = parse_bin_meta("Ch0_2L_0SJ_Gold_OS_ee_P350_R95_M0_7");
        assert_eq!(legacy.region, "2L0SJ");
        assert!(!legacy.is_sideband);
        assert_eq!(legacy.tier, "Gold");
        assert_eq!(legacy.category, "OS_ee");
        assert_eq!(legacy.ptisr, "350\u{2013}\u{221E}");
        assert_eq!(legacy.risr, "0.95\u{2013}1");
        assert_eq!(legacy.mperp, "0\u{2013}7");

        let generic = parse_bin_meta("SR_bin1");
        assert_eq!(generic, BinMeta::default());
    }

    #[test]
    fn parses_signal_metadata_and_fakes() {
        let s1 = parse_signal_info("TSlepSlep:SMS_25000_24500", "#E05A2B");
        assert_eq!(s1.model, "TSlepSlep");
        assert_eq!(s1.point, "SMS_25000_24500");
        assert_eq!(s1.m_parent, Some(250.0));
        assert_eq!(s1.delta_m, Some(5.0));
        assert_eq!(s1.label, "TSlepSlep (250, \u{0394}m=5)");

        let s2 = parse_signal_info("TSlepSlep_250_245", "#E05A2B");
        assert_eq!(s2.model, "TSlepSlep");
        assert_eq!(s2.m_parent, Some(250.0));
        assert_eq!(s2.delta_m, Some(5.0));
        assert_eq!(s2.label, "TSlepSlep (250, \u{0394}m=5)");

        let s3 = parse_signal_info("sig_m300", "#E05A2B");
        assert_eq!(s3.model, "Signal");
        assert_eq!(s3.point, "sig_m300");
        assert_eq!(s3.m_parent, None);
        assert_eq!(s3.delta_m, None);
        assert_eq!(s3.label, "sig_m300");

        assert!(is_signal_process("TSlepSlep:SMS_25000_24500", &[]));
        assert!(is_signal_process("TChiWZ_300_280", &[]));
        assert!(is_signal_process("SMS_25000_24500", &[]));
        assert!(is_signal_process("sig_m300", &[]));
        assert!(!is_signal_process("prompt", &[]));
        assert!(!is_signal_process("LF_electron", &[]));

        assert!(is_fake_process("LF_electron"));
        assert!(is_fake_process("HF_muon"));
        assert!(is_fake_process("Fakes_elHF_Run3"));
        assert!(!is_fake_process("prompt"));
        assert!(!is_fake_process("ttbar"));

        let slep = parse_signal_info("TSlepSlep:SMS_25000_24500", "#000000");
        let wz = parse_signal_info("TChiWZ_genHT50:SMS_27500_27000", "#000000");
        let ww = parse_signal_info("TChiWW:SMS_17500_15500", "#000000");
        assert_eq!(default_signal_color(&slep, 3), "#D94E28");
        assert_eq!(default_signal_color(&wz, 0), "#7B2CBF");
        assert_eq!(default_signal_color(&ww, 0), "#0F766E");
    }

    #[test]
    fn dataset_sorting_and_json_schema() {
        let mut bins = BTreeMap::new();
        let make_procs = |p: f64, lfe: f64, sig5: f64, sig20: f64| {
            let mut m = BTreeMap::new();
            m.insert("prompt".into(), Yield { raw: 10.0, value: p, error: 0.3 });
            m.insert("LF_electron".into(), Yield { raw: 4.0, value: lfe, error: 0.4 });
            m.insert(
                "TSlepSlep:SMS_25000_24500".into(),
                Yield { raw: 8.0, value: sig5, error: 0.2 },
            );
            m.insert(
                "TSlepSlep:SMS_20000_18000".into(),
                Yield { raw: 6.0, value: sig20, error: 0.2 },
            );
            m
        };
        bins.insert(
            "2L0SJ_sideband_Gold_PTISR250to350_RISR0p7to0p8".into(),
            make_procs(5.0, 2.0, 0.1, 0.2),
        );
        bins.insert(
            "2L0SJ_Gold_SS_PTISR350toinf_RISR0p95to1_Mperp0to7".into(),
            make_procs(1.0, 3.0, 0.5, 0.3),
        );
        bins.insert(
            "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7".into(),
            make_procs(2.0, 1.0, 4.0, 1.5),
        );
        bins.insert(
            "2L0SJ_Gold_OS_ee_PTISR250to350_RISR0p95to1_Mperp0to7".into(),
            make_procs(4.0, 2.0, 2.0, 1.0),
        );
        let yields = Yields {
            bins,
            has_data: false,
        };
        let ds = Yields3dDataset::from_yields(&yields, &LoadOptions::default()).unwrap();

        // Background ordering: prompt before LF_electron
        assert_eq!(ds.processes.len(), 2);
        assert_eq!(ds.processes[0].key, "prompt");
        assert!(!ds.processes[0].is_fake);
        assert_eq!(ds.processes[0].color, "#4E79A7");
        assert_eq!(ds.processes[1].key, "LF_electron");
        assert!(ds.processes[1].is_fake);
        assert_eq!(ds.processes[1].color, "#F28E2B");

        // Bin ordering: non-sideband 2L0SJ Gold OS_ee (P250 then P350), then SS, then sideband
        assert_eq!(
            ds.bins[0].bin,
            "2L0SJ_Gold_OS_ee_PTISR250to350_RISR0p95to1_Mperp0to7"
        );
        assert_eq!(
            ds.bins[1].bin,
            "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7"
        );
        assert_eq!(
            ds.bins[2].bin,
            "2L0SJ_Gold_SS_PTISR350toinf_RISR0p95to1_Mperp0to7"
        );
        assert_eq!(
            ds.bins[3].bin,
            "2L0SJ_sideband_Gold_PTISR250to350_RISR0p7to0p8"
        );

        let payload = ds.to_json_value(&PayloadOptions {
            title: "Test 3D".into(),
            subtitle: "Run 3".into(),
            cms_label: Some("CMS Simulation".into()),
            lumi_label: "138 fb\u{207B}\u{00B9}".into(),
            ..PayloadOptions::default()
        });
        assert_eq!(payload["default_region"], "2L0SJ");
        assert_eq!(payload["default_tier"], "Gold");
        assert_eq!(payload["default_signal"], "TSlepSlep:SMS_25000_24500");
        assert_eq!(payload["default_bkg_mode"], "fake");
        assert_eq!(payload["default_theme"], "cms_light");
        assert_eq!(payload["default_log_z"], false);
        assert_eq!(payload["default_match_z"], false);
        assert!(payload["eras"].as_array().unwrap().is_empty());
        assert_eq!(payload["processes"].as_array().unwrap().len(), 2);
        assert_eq!(payload["fakes"].as_array().unwrap().len(), 2);
        assert_eq!(payload["signals"].as_array().unwrap().len(), 2);
        let b0 = &payload["bins"][0];
        assert_eq!(b0["PTISR"], "250\u{2013}350");
        assert_eq!(b0["RISR"], "0.95\u{2013}1");
        assert_eq!(b0["Mperp"], "0\u{2013}7");
        // Rust struct keeps summed totals; JSON keeps per-era background in `bkg_eras`
        assert_eq!(ds.bins[0].total_bkg, 6.0);
        assert_eq!(ds.bins[0].total_fakes, 2.0);
        assert!((ds.bins[0].bkg_err - 0.5).abs() < 1e-12);
        let bkg_eras = payload["bkg_eras"].as_array().unwrap();
        assert_eq!(bkg_eras.len(), 1);
        assert_eq!(bkg_eras[0]["era"], "all");
        assert_eq!(bkg_eras[0]["fake"][0].as_array().unwrap()[0..4], [json!(0), json!(4.0), json!(10), json!(0.3)]);
        assert_eq!(bkg_eras[0]["fake"][1].as_array().unwrap()[0..4], [json!(0), json!(2.0), json!(4), json!(0.4)]);
        assert_eq!(payload["signal_blob_gz"]["n_eras"], 1);
        assert_eq!(payload["signal_blob_gz"]["n_signals"], 2);
    }

    #[test]
    fn joint_process_source_keys_produce_invariant_dual_partitions() {
        let mut bins = BTreeMap::new();
        let mut m1 = BTreeMap::new();
        m1.insert("top__prompt".into(), Yield { raw: 40.0, value: 10.5, error: 1.0 });
        m1.insert("top__LF_electron".into(), Yield { raw: 8.0, value: 2.25, error: 0.5 });
        m1.insert("boson__prompt".into(), Yield { raw: 25.0, value: 5.75, error: 0.8 });
        m1.insert("boson__HF_muon".into(), Yield { raw: 5.0, value: 1.5, error: 0.4 });
        m1.insert(
            "TSlepSlep:SMS_25000_24500".into(),
            Yield { raw: 15.0, value: 3.2, error: 0.25 },
        );
        bins.insert(
            "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7".into(),
            m1,
        );

        let mut m2 = BTreeMap::new();
        m2.insert("top__prompt".into(), Yield { raw: 12.0, value: 4.0, error: 0.6 });
        m2.insert("boson__hf_electron".into(), Yield { raw: 4.0, value: 1.25, error: 0.3 });
        m2.insert("diboson__Prompt".into(), Yield { raw: 6.0, value: 2.75, error: 0.4 });
        m2.insert(
            "TSlepSlep:SMS_25000_24500".into(),
            Yield { raw: 10.0, value: 2.1, error: 0.2 },
        );
        bins.insert(
            "2L0SJ_Gold_OS_mumu_PTISR350toinf_RISR0p95to1_Mperp0to7".into(),
            m2,
        );

        let ds = Yields3dDataset::from_yields(&Yields { bins, has_data: false }, &LoadOptions::default())
            .unwrap();

        // By Process: top, boson, diboson (all is_fake == false)
        let proc_keys: Vec<&str> = ds.processes.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(proc_keys, vec!["top", "boson", "diboson"]);
        assert!(ds.processes.iter().all(|p| !p.is_fake));

        // By Fake: prompt (is_fake=false), LF_electron, HF_electron, HF_muon (is_fake=true)
        let fake_keys: Vec<&str> = ds.fakes.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            fake_keys,
            vec!["prompt", "LF_electron", "HF_electron", "HF_muon"]
        );
        assert!(!ds.fakes[0].is_fake);
        assert!(ds.fakes[1..].iter().all(|f| f.is_fake));

        // Exact bin-by-bin total_bkg invariance across both partitions
        for b in &ds.bins {
            let sum_proc: f64 = b.bkg.values().sum();
            let sum_fake: f64 = b.bkg_by_fake.values().sum();
            assert!((sum_proc - b.total_bkg).abs() < 1e-12);
            assert!((sum_fake - b.total_bkg).abs() < 1e-12);
        }

        let b0 = &ds.bins[0]; // OS_ee
        assert!((b0.total_bkg - 20.0).abs() < 1e-12);
        assert!((b0.bkg["top"] - 12.75).abs() < 1e-12);
        assert!((b0.bkg["boson"] - 7.25).abs() < 1e-12);
        assert!((b0.bkg["diboson"] - 0.0).abs() < 1e-12);
        assert!((b0.bkg_by_fake["prompt"] - 16.25).abs() < 1e-12);
        assert!((b0.bkg_by_fake["LF_electron"] - 2.25).abs() < 1e-12);
        assert!((b0.bkg_by_fake["HF_muon"] - 1.5).abs() < 1e-12);
        assert!((b0.total_fakes - 3.75).abs() < 1e-12);
        let expected_err = (1.0_f64.powi(2) + 0.5_f64.powi(2) + 0.8_f64.powi(2) + 0.4_f64.powi(2)).sqrt();
        assert!((b0.bkg_err - expected_err).abs() < 1e-12);

        let payload_proc = ds.to_json_value(&PayloadOptions::default());
        assert_eq!(payload_proc["default_bkg_mode"], "process");
        assert_eq!(payload_proc["fakes"].as_array().unwrap().len(), 4);
        // bkg_eras[0].fake[0] (prompt): bin 0 has y=16.25, raw=65 (40+25)
        let prompt_flat = payload_proc["bkg_eras"][0]["fake"][0].as_array().unwrap();
        assert_eq!(prompt_flat[0], json!(0));
        assert_eq!(prompt_flat[1], json!(16.25));
        assert_eq!(prompt_flat[2], json!(65));

        let payload_fake = ds.to_json_value(&PayloadOptions {
            bkg_mode: Some(BkgMode::Fake),
            ..PayloadOptions::default()
        });
        assert_eq!(payload_fake["default_bkg_mode"], "fake");
    }

    #[test]
    fn flat_pure_sm_and_flat_mixed_fake_fallbacks() {
        // Pure SM: fakes=[], signal_blob_gz=null, default_bkg_mode="process"
        let mut sm_bins = BTreeMap::new();
        let mut sm_m = BTreeMap::new();
        sm_m.insert("ttbar".into(), Yield { raw: 100.0, value: 18.0, error: 1.8 });
        sm_m.insert("DY".into(), Yield { raw: 60.0, value: 12.0, error: 1.5 });
        sm_bins.insert("SR_bin1".into(), sm_m);
        let ds_sm =
            Yields3dDataset::from_yields(&Yields { bins: sm_bins, has_data: false }, &LoadOptions::default())
                .unwrap();
        assert!(ds_sm.fakes.is_empty());
        assert!(ds_sm.bins[0].bkg_by_fake.is_empty());
        assert_eq!(ds_sm.bins[0].total_fakes, 0.0);
        let json_sm = ds_sm.to_json_value(&PayloadOptions::default());
        assert_eq!(json_sm["default_bkg_mode"], "process");
        assert!(json_sm["fakes"].as_array().unwrap().is_empty());
        assert!(json_sm["bkg_eras"][0]["fake"].as_array().unwrap().is_empty());
        assert!(json_sm["signal_blob_gz"].is_null());

        // Flat mixed SM + fakes: merges non-fakes into "prompt" in bkg_by_fake
        let mut mix_bins = BTreeMap::new();
        let mut mix_m = BTreeMap::new();
        mix_m.insert("ttbar".into(), Yield { raw: 50.0, value: 10.0, error: 1.0 });
        mix_m.insert("DY".into(), Yield { raw: 30.0, value: 6.0, error: 0.8 });
        mix_m.insert("LF_electron".into(), Yield { raw: 10.0, value: 2.5, error: 0.5 });
        mix_bins.insert("SR_bin1".into(), mix_m);
        let ds_mix =
            Yields3dDataset::from_yields(&Yields { bins: mix_bins, has_data: false }, &LoadOptions::default())
                .unwrap();
        assert_eq!(ds_mix.fakes.len(), 2);
        assert_eq!(ds_mix.fakes[0].key, "prompt");
        assert!(!ds_mix.fakes[0].is_fake);
        assert_eq!(ds_mix.fakes[1].key, "LF_electron");
        assert!(ds_mix.fakes[1].is_fake);
        assert!((ds_mix.bins[0].bkg_by_fake["prompt"] - 16.0).abs() < 1e-12);
        assert!((ds_mix.bins[0].bkg_by_fake["LF_electron"] - 2.5).abs() < 1e-12);
        assert!((ds_mix.bins[0].total_bkg - 18.5).abs() < 1e-12);
        assert!((ds_mix.bins[0].total_fakes - 2.5).abs() < 1e-12);
        assert_eq!(
            ds_mix.to_json_value(&PayloadOptions::default())["default_bkg_mode"],
            "process"
        );
    }

    fn base64_decode_test(s: &str) -> Vec<u8> {
        let mut val_map = [255u8; 128];
        for (i, &b) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
            .iter()
            .enumerate()
        {
            val_map[b as usize] = i as u8;
        }
        let bytes = s.as_bytes();
        let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
        for chunk in bytes.chunks(4) {
            let a = val_map[chunk[0] as usize] as u32;
            let b = val_map[chunk[1] as usize] as u32;
            let c = if chunk[2] == b'=' { 0 } else { val_map[chunk[2] as usize] as u32 };
            let d = if chunk[3] == b'=' { 0 } else { val_map[chunk[3] as usize] as u32 };
            let n = (a << 18) | (b << 12) | (c << 6) | d;
            out.push(((n >> 16) & 0xFF) as u8);
            if chunk[2] != b'=' {
                out.push(((n >> 8) & 0xFF) as u8);
            }
            if chunk[3] != b'=' {
                out.push((n & 0xFF) as u8);
            }
        }
        out
    }

    fn gunzip_b64_test(b64: &str) -> Vec<u8> {
        let gz = base64_decode_test(b64);
        let mut dec = GzDecoder::new(&gz[..]);
        let mut out = Vec::new();
        dec.read_to_end(&mut out).unwrap();
        out
    }

    struct DecodedBlob {
        n_eras: usize,
        n_signals: usize,
        offsets: Vec<u32>,
        records: Vec<(u16, u32, f32, f32)>,
    }

    fn decode_signal_blob_test(blob: &Value) -> DecodedBlob {
        let n_eras = blob["n_eras"].as_u64().unwrap() as usize;
        let n_signals = blob["n_signals"].as_u64().unwrap() as usize;
        let n = blob["n_records"].as_u64().unwrap() as usize;
        let off_bytes = gunzip_b64_test(blob["offsets_b64"].as_str().unwrap());
        assert_eq!(off_bytes.len(), (n_signals * n_eras + 1) * 4);
        let offsets: Vec<u32> = off_bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert_eq!(*offsets.last().unwrap() as usize, n);

        let data = gunzip_b64_test(blob["data_b64"].as_str().unwrap());
        assert_eq!(data.len(), 14 * n);
        let raw_base = 2 * n;
        let val_base = 6 * n;
        let err_base = 10 * n;
        let mut records = Vec::with_capacity(n);
        for i in 0..n {
            let bin_idx = u16::from_le_bytes([data[2 * i], data[2 * i + 1]]);
            let raw = u32::from_le_bytes([
                data[raw_base + i],
                data[raw_base + n + i],
                data[raw_base + 2 * n + i],
                data[raw_base + 3 * n + i],
            ]);
            let val_bits = u32::from_le_bytes([
                data[val_base + i],
                data[val_base + n + i],
                data[val_base + 2 * n + i],
                data[val_base + 3 * n + i],
            ]);
            let err_bits = u32::from_le_bytes([
                data[err_base + i],
                data[err_base + n + i],
                data[err_base + 2 * n + i],
                data[err_base + 3 * n + i],
            ]);
            records.push((bin_idx, raw, f32::from_bits(val_bits), f32::from_bits(err_bits)));
        }
        DecodedBlob {
            n_eras,
            n_signals,
            offsets,
            records,
        }
    }

    #[test]
    fn multi_era_compact_shorthand_and_gzip_binary_roundtrip() {
        let multi_json = r#"{
          "energy_tev": "13 TeV",
          "era_lumi": { "2018": 59.83, "2016APV": 19.52, "2017": 41.48, "2016": 16.81 },
          "eras": {
            "2018": {
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "top__prompt": [30, 8.5, 0.9],
                "top__LF_electron": {"nominal": [6, 1.5, 0.4]},
                "boson__prompt": [20, 4.0, 0.6],
                "TSlepSlep:SMS_25000_24500": [14, 2.75, 0.32],
                "TChiWZ_genHT50:SMS_27500_27000": [0, 0.0, 0.0]
              },
              "3L0SJ_Gold_minMll_OSSF_PTISR300toinf_RISR0p9to1_Mperp0to30": {
                "boson__prompt": [12, 3.0, 0.5],
                "TChiWZ_genHT50:SMS_27500_27000": [18, 4.5, 0.45]
              }
            },
            "2016APV": {
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "top__prompt": [10, 2.5, 0.5],
                "boson__HF_muon": [4, 0.75, 0.25],
                "TSlepSlep:SMS_25000_24500": [5, 0.95, 0.18],
                "TChiWW:SMS_20000_18000": [2, 0.0012345, 0.0005]
              }
            },
            "2017": {
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "top__prompt": [20, 5.0, 0.7]
              }
            },
            "2016": {
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "top__prompt": [8, 2.0, 0.4]
              }
            }
          }
        }"#;

        let ds = Yields3dDataset::parse_json_str(multi_json, &LoadOptions::default()).unwrap();

        // Canonical CMS era order: 2016APV, 2016, 2017, 2018
        let era_keys: Vec<&str> = ds.eras.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(era_keys, vec!["2016APV", "2016", "2017", "2018"]);
        assert_eq!(ds.energy_label.as_deref(), Some("13 TeV"));

        // Signal sort order: TSlepSlep (0) -> TChiWZ (1) -> TChiWW (2)
        let sig_keys: Vec<&str> = ds.signals.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(
            sig_keys,
            vec![
                "TSlepSlep:SMS_25000_24500",
                "TChiWZ_genHT50:SMS_27500_27000",
                "TChiWW:SMS_20000_18000",
            ]
        );

        let payload = ds.to_json_value(&PayloadOptions::default());
        assert_eq!(payload["energy_label"], "13 TeV");
        assert_eq!(payload["lumi_label"], "138 fb\u{207B}\u{00B9} (13 TeV)");
        assert_eq!(payload["default_view"], "table");
        assert_eq!(payload["default_signal"], "TSlepSlep:SMS_25000_24500");
        assert_eq!(payload["eras"].as_array().unwrap().len(), 4);
        assert_eq!(payload["eras"][0]["key"], "2016APV");
        assert_eq!(payload["eras"][0]["lumi"], 19.52);

        // Bins JSON contains metadata only (no duplicated bkg/signals maps)
        for b in payload["bins"].as_array().unwrap() {
            assert!(b.get("bkg").is_none());
            assert!(b.get("signals").is_none());
        }

        // Verify bkg_eras exact per-era By Process & By Fake totals, raw counts, and quadrature errors
        let bkg_eras = payload["bkg_eras"].as_array().unwrap();
        assert_eq!(bkg_eras.len(), 4);
        // Era 3 = 2018, bin 0 (2L0SJ OS_ee):
        //   top = 8.5 + 1.5 = 10.0, raw = 36, err = hypot(0.9, 0.4)
        //   boson = 4.0, raw = 20, err = 0.6
        //   prompt = 8.5 + 4.0 = 12.5, raw = 50, err = hypot(0.9, 0.6)
        //   LF_electron = 1.5, raw = 6, err = 0.4
        let e2018 = &bkg_eras[3];
        assert_eq!(e2018["era"], "2018");
        let top_2018 = e2018["proc"][0].as_array().unwrap();
        assert_eq!(top_2018[0], json!(0));
        assert_eq!(top_2018[1], json!(10.0));
        assert_eq!(top_2018[2], json!(36));
        assert!((top_2018[3].as_f64().unwrap() - 0.9_f64.hypot(0.4)).abs() < 1e-5);

        let prompt_2018 = e2018["fake"][0].as_array().unwrap();
        assert_eq!(prompt_2018[0], json!(0));
        assert_eq!(prompt_2018[1], json!(12.5));
        assert_eq!(prompt_2018[2], json!(50));
        assert!((prompt_2018[3].as_f64().unwrap() - 0.9_f64.hypot(0.6)).abs() < 1e-5);

        // Verify summed totals across all 4 eras in bin 0:
        // top: 2.5 + 2.0 + 5.0 + 10.0 = 19.5; boson: 0.75 + 4.0 = 4.75; total_bkg = 24.25
        // fakes: 0.75 (2016APV HF_muon) + 1.5 (2018 LF_electron) = 2.25
        assert!((ds.bins[0].total_bkg - 24.25).abs() < 1e-12);
        assert!((ds.bins[0].total_fakes - 2.25).abs() < 1e-12);

        // Round-trip decode gzipped binary `signal_blob_gz`!
        let DecodedBlob {
            n_eras,
            n_signals: n_sigs,
            offsets,
            records: recs,
        } = decode_signal_blob_test(&payload["signal_blob_gz"]);
        assert_eq!(n_eras, 4);
        assert_eq!(n_sigs, 3);
        assert_eq!(recs.len(), 4);

        // Slot (sig=0 TSlepSlep, era=0 2016APV): bin 0, raw=5, val≈0.95, err≈0.18
        let s0_e0 = &recs[offsets[0] as usize..offsets[1] as usize];
        assert_eq!(s0_e0.len(), 1);
        assert_eq!(s0_e0[0].0, 0);
        assert_eq!(s0_e0[0].1, 5);
        assert!((s0_e0[0].2 - 0.95).abs() < 2e-4);
        assert!((s0_e0[0].3 - 0.18).abs() < 2e-4);

        // Slot (sig=0 TSlepSlep, era=3 2018): bin 0, raw=14, val≈2.75, err≈0.32
        let s0_e3 = &recs[offsets[3] as usize..offsets[4] as usize];
        assert_eq!(s0_e3.len(), 1);
        assert_eq!(s0_e3[0].0, 0);
        assert_eq!(s0_e3[0].1, 14);
        assert!((s0_e3[0].2 - 2.75).abs() < 5e-4);
        assert!((s0_e3[0].3 - 0.32).abs() < 2e-4);

        // Slot (sig=1 TChiWZ, era=3 2018): bin 1 (3L0SJ), raw=18, val≈4.5, err≈0.45 (zero entry in bin 0 skipped!)
        let s1_e3 = &recs[offsets[7] as usize..offsets[8] as usize];
        assert_eq!(s1_e3.len(), 1);
        assert_eq!(s1_e3[0].0, 1);
        assert_eq!(s1_e3[0].1, 18);
        assert!((s1_e3[0].2 - 4.5).abs() < 1e-3);
        assert!((s1_e3[0].3 - 0.45).abs() < 2e-4);

        // Slot (sig=2 TChiWW, era=0 2016APV): bin 0, raw=2, val≈0.0012345, err≈0.0005
        let s2_e0 = &recs[offsets[8] as usize..offsets[9] as usize];
        assert_eq!(s2_e0.len(), 1);
        assert_eq!(s2_e0[0].0, 0);
        assert_eq!(s2_e0[0].1, 2);
        assert!((s2_e0[0].2 - 0.0012345).abs() < 1e-6);
        assert!((s2_e0[0].3 - 0.0005).abs() < 1e-6);
    }

    #[test]
    fn signal_sorting_default_signal_and_view() {
        assert_eq!(round_sig_figs(0.00123456, 5), 0.0012346);
        assert_eq!(round_sig_figs(15.86706, 5), 15.867);
        assert_eq!(round_sig_figs(123456.7, 5), 123460.0);

        let mut bins = BTreeMap::new();
        let mut b_2l = BTreeMap::new();
        b_2l.insert("top__prompt".into(), Yield { raw: 20.0, value: 10.0, error: 1.0 });
        b_2l.insert("TChiWW:SMS_20000_18000".into(), Yield { raw: 5.0, value: 0.00123456, error: 0.01 });
        b_2l.insert("TChiWZ_genHT50:SMS_27500_27000".into(), Yield { raw: 10.0, value: 15.86706, error: 0.2 });
        b_2l.insert("TSlepSlep:SMS_25000_23000".into(), Yield { raw: 4.0, value: 2.5, error: 0.1 });
        b_2l.insert("TSlepSlep:SMS_25000_24500".into(), Yield { raw: 8.0, value: 4.123456, error: 0.2 });
        b_2l.insert("TSlepSlep:SMS_15000_14500".into(), Yield { raw: 0.0, value: 1e-7, error: 0.0 }); // pruned!
        b_2l.insert("sig_generic".into(), Yield { raw: 3.0, value: 1.1, error: 0.1 });
        bins.insert("2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7".into(), b_2l);

        let mut b_3l = BTreeMap::new();
        b_3l.insert("top__prompt".into(), Yield { raw: 10.0, value: 4.0, error: 0.5 });
        b_3l.insert("TChiWZ_genHT50:SMS_27500_27000".into(), Yield { raw: 12.0, value: 6.5, error: 0.3 });
        b_3l.insert("TSlepSlep:SMS_25000_24500".into(), Yield { raw: 0.0, value: 0.0, error: 0.0 });
        bins.insert("3L0SJ_Gold_minMll_OSSF_PTISR300toinf_RISR0p9to1_Mperp0to30".into(), b_3l);

        let ds = Yields3dDataset::from_yields(&Yields { bins, has_data: false }, &LoadOptions::default())
            .unwrap();

        let keys: Vec<&str> = ds.signals.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "TSlepSlep:SMS_15000_14500",
                "TSlepSlep:SMS_25000_24500",
                "TSlepSlep:SMS_25000_23000",
                "TChiWZ_genHT50:SMS_27500_27000",
                "TChiWW:SMS_20000_18000",
                "sig_generic",
            ]
        );

        let payload = ds.to_json_value(&PayloadOptions::default());
        assert_eq!(payload["default_view"], "table");
        assert_eq!(payload["default_signal"], "TSlepSlep:SMS_25000_24500");

        let DecodedBlob {
            n_eras,
            n_signals: n_sigs,
            offsets,
            records: recs,
        } = decode_signal_blob_test(&payload["signal_blob_gz"]);
        assert_eq!(n_eras, 1);
        assert_eq!(n_sigs, 6);
        // sig 0 had raw=0 and val=1e-7 <= 1e-6 -> 0 records!
        assert_eq!(offsets[1] - offsets[0], 0);
        // sig 3 (TChiWZ) has 2 records (bin 0 and bin 1)
        assert_eq!(offsets[4] - offsets[3], 2);
        assert_eq!(recs[offsets[3] as usize].0, 0);
        assert_eq!(recs[offsets[3] as usize + 1].0, 1);

        // In 3L0SJ slice where TSlepSlep has 0 yield, default_signal falls back to populated TChiWZ
        let payload_3l = ds.to_json_value(&PayloadOptions {
            region: Some("3L0SJ".into()),
            default_view: "3d".into(),
            ..PayloadOptions::default()
        });
        assert_eq!(payload_3l["default_signal"], "TChiWZ_genHT50:SMS_27500_27000");
        assert_eq!(payload_3l["default_view"], "3d");
    }

    #[test]
    fn scalar_only_json_disables_raw_err_and_emits_zero_ku_dimensions() {
        let raw_json = r#"{
          "SR1": { "ttbar": 12.5, "Zjets": 3.0 },
          "SR2": { "ttbar": 8.0 }
        }"#;
        let ds = Yields3dDataset::parse_json_str(raw_json, &LoadOptions::default()).unwrap();
        assert!(!ds.has_raw);
        assert!(!ds.has_err);
        assert_eq!(ds.bins.len(), 2);
        assert!((ds.bins[0].total_bkg - 15.5).abs() < 1e-12);
        assert!((ds.bins[1].total_bkg - 8.0).abs() < 1e-12);

        let payload = ds.to_json_value(&PayloadOptions::default());
        assert_eq!(payload["title"], "Signal vs. Background Yields");
        let caps = &payload["capabilities"];
        assert_eq!(caps["has_raw"], false);
        assert_eq!(caps["has_err"], false);
        assert_eq!(caps["has_effective"], false);
        assert_eq!(caps["has_signals"], false);
        assert_eq!(caps["has_fakes"], false);
        assert_eq!(caps["has_sidebands"], false);
        assert_eq!(caps["has_multi_eras"], false);
        assert_eq!(caps["sideband_label"], "sidebands");

        let dim_keys: Vec<&str> = payload["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["key"].as_str().unwrap())
            .collect();
        for ku_dim in ["category", "RISR", "PTISR", "Mperp", "region", "tier", "region_tier", "lephad"] {
            assert!(
                !dim_keys.contains(&ku_dim),
                "unexpected KU dimension {ku_dim} in {dim_keys:?}"
            );
        }
        assert_eq!(dim_keys, vec!["compact"]);
        assert_eq!(payload["default_row_dim"], "bin");
        assert_eq!(payload["default_col_dim"], "compact");
    }

    #[test]
    fn two_element_array_and_named_object_inputs_track_err_without_raw() {
        let two_elem_json = r#"{
          "bins": {
            "binA": { "ttbar": [15.2, 1.8], "DY": {"nominal": [4.1, 0.5]} },
            "binB": { "ttbar": [9.0, 1.2] }
          }
        }"#;
        let ds1 = Yields3dDataset::parse_json_str(two_elem_json, &LoadOptions::default()).unwrap();
        assert!(!ds1.has_raw);
        assert!(ds1.has_err);
        assert!((ds1.bins[0].total_bkg - 19.3).abs() < 1e-12);
        assert!((ds1.bins[0].bkg_err - 1.8_f64.hypot(0.5)).abs() < 1e-12);
        let p1 = ds1.to_json_value(&PayloadOptions::default());
        assert_eq!(p1["capabilities"]["has_raw"], false);
        assert_eq!(p1["capabilities"]["has_err"], true);
        assert_eq!(p1["capabilities"]["has_effective"], true);

        let named_json = r#"{
          "yields": {
            "binA": {
              "ttbar": {"yield": 22.0, "error": 2.5},
              "Wjets": {"val": 5.5, "unc": 0.9}
            },
            "binB": {
              "ttbar": {"count": 10.0, "stat": 1.1}
            }
          }
        }"#;
        let ds2 = Yields3dDataset::parse_json_str(named_json, &LoadOptions::default()).unwrap();
        assert!(!ds2.has_raw);
        assert!(ds2.has_err);
        assert!((ds2.bins[0].total_bkg - 27.5).abs() < 1e-12);
        let p2 = ds2.to_json_value(&PayloadOptions::default());
        assert_eq!(p2["capabilities"]["has_raw"], false);
        assert_eq!(p2["capabilities"]["has_err"], true);
        assert_eq!(p2["capabilities"]["has_effective"], true);

        // Named object WITH raw field enables has_raw
        let named_with_raw = r#"{
          "binA": { "ttbar": {"value": 12.0, "err": 1.5, "n_raw": 64} }
        }"#;
        let ds3 = Yields3dDataset::parse_json_str(named_with_raw, &LoadOptions::default()).unwrap();
        assert!(ds3.has_raw);
        assert!(ds3.has_err);
        let p3 = ds3.to_json_value(&PayloadOptions::default());
        assert_eq!(p3["capabilities"]["has_raw"], true);
        assert_eq!(p3["capabilities"]["has_err"], true);
    }

    #[test]
    fn inline_bin_meta_and_generic_attrs_discover_custom_dimensions_and_respect_empty_exp_label() {
        let raw_json = r#"{
          "title": "Dilepton Search",
          "experiment_label": "",
          "bin_meta": {
            "SR1": { "channel": "ee", "MET": "200\u2013400" },
            "SR2": { "channel": "mumu", "MET": "400\u2013\u221E" }
          },
          "bins": {
            "SR1": { "ttbar": [12.5, 1.1], "Zjets": [3.0, 0.4] },
            "SR2": { "ttbar": [8.0, 0.9], "Zjets": [1.5, 0.3] }
          }
        }"#;
        let ds = Yields3dDataset::parse_json_str(raw_json, &LoadOptions::default()).unwrap();
        assert_eq!(ds.bins[0].meta.attrs.get("channel").map(String::as_str), Some("ee"));
        assert_eq!(
            ds.bins[0].meta.attrs.get("MET").map(String::as_str),
            Some("200\u{2013}400")
        );
        assert_eq!(ds.bins[1].meta.attrs.get("channel").map(String::as_str), Some("mumu"));

        let payload = ds.to_json_value(&PayloadOptions::default());
        assert_eq!(payload["title"], "Dilepton Search");
        assert_eq!(payload["cms_label"], "");
        assert_eq!(payload["bins"][0]["attrs"]["channel"], "ee");
        assert_eq!(payload["bins"][0]["attrs"]["MET"], "200\u{2013}400");

        let dim_keys: Vec<&str> = payload["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["key"].as_str().unwrap())
            .collect();
        assert!(dim_keys.contains(&"channel"));
        assert!(dim_keys.contains(&"MET"));
        assert!(dim_keys.contains(&"compact"));
        for ku_dim in ["RISR", "PTISR", "Mperp"] {
            assert!(!dim_keys.contains(&ku_dim));
        }
        assert_eq!(payload["default_row_dim"], "channel");
        assert_eq!(payload["default_col_dim"], "MET");

        // Generic auto-parsing from bin names without bin_meta (`key=val` and HEP `<Prefix><lo>to<hi>`)
        let auto_meta = parse_bin_meta("ch=ee_MET=200to400_NJets2_HTlt500");
        assert_eq!(auto_meta.attrs.get("ch").map(String::as_str), Some("ee"));
        assert_eq!(
            auto_meta.attrs.get("MET").map(String::as_str),
            Some("200\u{2013}400")
        );
        assert_eq!(auto_meta.attrs.get("NJets").map(String::as_str), Some("2"));
        assert_eq!(
            auto_meta.attrs.get("HT").map(String::as_str),
            Some("0\u{2013}500")
        );
    }

    #[test]
    fn sideband_label_defaults_for_ku_and_honors_json_and_cli_overrides() {
        let ku_json = r#"{
          "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": { "top": [10, 4.0, 0.5] },
          "2L0SJ_sideband_Gold_PTISR250to350_RISR0p7to0p8": { "top": [8, 3.0, 0.4] }
        }"#;
        let ds_ku = Yields3dDataset::parse_json_str(ku_json, &LoadOptions::default()).unwrap();
        let p_ku = ds_ku.to_json_value(&PayloadOptions::default());
        assert_eq!(p_ku["capabilities"]["has_sidebands"], true);
        assert_eq!(p_ku["capabilities"]["sideband_label"], "b-tagged sidebands");

        // CLI / PayloadOptions override wins
        let p_cli = ds_ku.to_json_value(&PayloadOptions {
            sideband_label: Some("CRs".into()),
            ..PayloadOptions::default()
        });
        assert_eq!(p_cli["capabilities"]["sideband_label"], "CRs");

        // Top-level JSON "sideband_label" overrides default, while CLI still overrides JSON
        let json_ov = r#"{
          "sideband_label": "validation regions",
          "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": { "top": [10, 4.0, 0.5] },
          "2L0SJ_sideband_Gold_PTISR250to350_RISR0p7to0p8": { "top": [8, 3.0, 0.4] }
        }"#;
        let ds_ov = Yields3dDataset::parse_json_str(json_ov, &LoadOptions::default()).unwrap();
        let p_ov = ds_ov.to_json_value(&PayloadOptions::default());
        assert_eq!(p_ov["capabilities"]["sideband_label"], "validation regions");
        let p_ov_cli = ds_ov.to_json_value(&PayloadOptions {
            sideband_label: Some("explicit CLI".into()),
            ..PayloadOptions::default()
        });
        assert_eq!(p_ov_cli["capabilities"]["sideband_label"], "explicit CLI");
    }

    struct DecodedBinHists {
        total_slots: usize,
        n_bins: usize,
        n_signals: usize,
        bkg_offsets: Vec<u32>,
        bkg_records: Vec<(u8, u8, u8, f32)>,
        sig_offsets: Vec<u32>,
        sig_pair_bins: Vec<u16>,
        sig_pair_mult: Vec<u16>,
        sig_pair_offsets: Vec<u32>,
        sig_hbin: Vec<u8>,
        sig_q: Vec<u8>,
    }

    fn decode_bin_hists_gz_test(bh: &Value) -> DecodedBinHists {
        let total_slots = bh["total_slots"].as_u64().unwrap() as usize;
        let n_bins = bh["n_bins"].as_u64().unwrap() as usize;
        let n_bkg = bh["n_bkg_records"].as_u64().unwrap() as usize;
        let n_signals = bh["n_signals"].as_u64().unwrap() as usize;
        let n_sig_pairs = bh["n_sig_pairs"].as_u64().unwrap() as usize;
        let n_sig_entries = bh["n_sig_entries"].as_u64().unwrap() as usize;

        let bkg_off_bytes = gunzip_b64_test(bh["bkg_offsets_b64"].as_str().unwrap());
        assert_eq!(bkg_off_bytes.len(), (n_bins + 1) * 4);
        let bkg_offsets: Vec<u32> = bkg_off_bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert_eq!(*bkg_offsets.last().unwrap() as usize, n_bkg);

        let bkg_data = gunzip_b64_test(bh["bkg_data_b64"].as_str().unwrap());
        assert_eq!(bkg_data.len(), 7 * n_bkg);
        let mut bkg_records = Vec::with_capacity(n_bkg);
        let val_base = 3 * n_bkg;
        for i in 0..n_bkg {
            let era_idx = bkg_data[i];
            let part_comp = bkg_data[n_bkg + i];
            let flat_hbin = bkg_data[2 * n_bkg + i];
            let bits = u32::from_le_bytes([
                bkg_data[val_base + i],
                bkg_data[val_base + n_bkg + i],
                bkg_data[val_base + 2 * n_bkg + i],
                bkg_data[val_base + 3 * n_bkg + i],
            ]);
            bkg_records.push((era_idx, part_comp, flat_hbin, f32::from_bits(bits)));
        }

        let sig_off_bytes = gunzip_b64_test(bh["sig_offsets_b64"].as_str().unwrap());
        assert_eq!(sig_off_bytes.len(), (n_signals + 1) * 4);
        let sig_offsets: Vec<u32> = sig_off_bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert_eq!(*sig_offsets.last().unwrap() as usize, n_sig_pairs);

        let pair_bins_bytes = gunzip_b64_test(bh["sig_pair_bins_b64"].as_str().unwrap());
        assert_eq!(pair_bins_bytes.len(), n_sig_pairs * 2);
        let sig_pair_bins: Vec<u16> = pair_bins_bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();

        let pair_mult_bytes = gunzip_b64_test(bh["sig_pair_mult_b64"].as_str().unwrap());
        assert_eq!(pair_mult_bytes.len(), n_sig_pairs * 2);
        let sig_pair_mult: Vec<u16> = pair_mult_bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();

        let pair_off_bytes = gunzip_b64_test(bh["sig_pair_offsets_b64"].as_str().unwrap());
        assert_eq!(pair_off_bytes.len(), (n_sig_pairs + 1) * 4);
        let sig_pair_offsets: Vec<u32> = pair_off_bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert_eq!(*sig_pair_offsets.last().unwrap() as usize, n_sig_entries);

        let sig_hbin = gunzip_b64_test(bh["sig_hbin_b64"].as_str().unwrap());
        assert_eq!(sig_hbin.len(), n_sig_entries);
        let sig_q = gunzip_b64_test(bh["sig_q_b64"].as_str().unwrap());
        assert_eq!(sig_q.len(), n_sig_entries);

        DecodedBinHists {
            total_slots,
            n_bins,
            n_signals,
            bkg_offsets,
            bkg_records,
            sig_offsets,
            sig_pair_bins,
            sig_pair_mult,
            sig_pair_offsets,
            sig_hbin,
            sig_q,
        }
    }

    #[test]
    fn bin_hists_plain_inline_dense_and_signals_roundtrip() {
        let json_str = r##"{
          "SR1": {
            "ttbar": [100, 10.0, 1.0],
            "DY": [50, 5.0, 0.5],
            "sig_m300": [40, 4.0, 0.4]
          },
          "SR2": {
            "ttbar": [60, 6.0, 0.8],
            "sig_m300": [20, 2.0, 0.3]
          },
          "bin_hists": {
            "variables": [
              {
                "key": "eta",
                "label": "Lepton \u03B7",
                "xlabel": "Lepton \u03B7",
                "ylabel_unit": "",
                "edges": [-2.5, 0.0, 2.5],
                "vlines": [{"x": -1.566, "label": "ECAL gap", "color": "#64748B"}]
              },
              {
                "key": "pt",
                "label": "Lepton pT",
                "xlabel": "Lepton pT [GeV]",
                "ylabel_unit": "GeV",
                "edges": [5.0, 20.0, 50.0, 100.0]
              }
            ],
            "bkg": {
              "SR1": {
                "ttbar": {
                  "eta": [0.5, 8.0, 11.0, 0.5],
                  "pt": [12.0, 6.0, 2.0]
                },
                "DY": {
                  "eta": {"sparse": [1, 4.0, 2, 6.0]},
                  "pt": {"sparse": [1, 7.5, 4, 2.5]}
                }
              },
              "SR2": {
                "ttbar": {
                  "eta": [6.0, 6.0]
                }
              }
            },
            "signals": {
              "sig_m300": {
                "SR1": {
                  "eta": [0.0, 2.0, 6.0, 0.0],
                  "pt": [4.0, 3.0, 1.0]
                },
                "SR2": {
                  "eta": {"sparse": [1, 3.0, 2, 1.0]}
                }
              }
            }
          }
        }"##;

        let ds = Yields3dDataset::parse_json_str(json_str, &LoadOptions::default()).unwrap();
        let payload = ds.to_json_value(&PayloadOptions::default());
        assert_eq!(payload["capabilities"]["has_bin_hists"], true);
        let bh = &payload["bin_hists_gz"];
        assert!(bh.is_object());

        // Variable slot layout: eta has nb=2 -> n_slots=4 (offset 0), pt has nb=3 -> n_slots=5 (offset 4), total=9
        assert_eq!(bh["variables"][0]["slot_offset"], 0);
        assert_eq!(bh["variables"][0]["n_slots"], 4);
        assert_eq!(bh["variables"][0]["vlines"][0]["x"], -1.566);
        assert_eq!(bh["variables"][1]["slot_offset"], 4);
        assert_eq!(bh["variables"][1]["n_slots"], 5);
        assert_eq!(bh["total_slots"], 9);

        let dec = decode_bin_hists_gz_test(bh);
        assert_eq!(dec.total_slots, 9);
        assert_eq!(dec.n_bins, 2);
        assert_eq!(dec.n_signals, 1);

        let proc_idx = |k: &str| ds.processes.iter().position(|p| p.key == k).unwrap() as u8;
        let idx_ttbar = proc_idx("ttbar");
        let idx_dy = proc_idx("DY");

        // Inspect bin 0 (SR1) background records
        let b0_recs = &dec.bkg_records[dec.bkg_offsets[0] as usize..dec.bkg_offsets[1] as usize];
        let find_bkg = |recs: &[(u8, u8, u8, f32)], era: u8, pc: u8, fh: u8| -> Option<f32> {
            recs.iter()
                .find(|&&(e, p, h, _)| e == era && p == pc && h == fh)
                .map(|&(_, _, _, v)| v)
        };
        // ttbar eta: [0.5, 8.0, 11.0, 0.5] -> slots 0,1,2,3
        assert!((find_bkg(b0_recs, 0, idx_ttbar, 0).unwrap() - 0.5).abs() < 1e-3);
        assert!((find_bkg(b0_recs, 0, idx_ttbar, 1).unwrap() - 8.0).abs() < 1e-2);
        assert!((find_bkg(b0_recs, 0, idx_ttbar, 2).unwrap() - 11.0).abs() < 1e-2);
        assert!((find_bkg(b0_recs, 0, idx_ttbar, 3).unwrap() - 0.5).abs() < 1e-3);
        // ttbar pt: nb-length [12.0, 6.0, 2.0] auto-padded -> hbin 1,2,3 -> flat_hbin 5,6,7
        assert!(find_bkg(b0_recs, 0, idx_ttbar, 4).is_none());
        assert!((find_bkg(b0_recs, 0, idx_ttbar, 5).unwrap() - 12.0).abs() < 1e-2);
        assert!((find_bkg(b0_recs, 0, idx_ttbar, 6).unwrap() - 6.0).abs() < 1e-2);
        assert!((find_bkg(b0_recs, 0, idx_ttbar, 7).unwrap() - 2.0).abs() < 1e-2);
        // DY sparse: eta hbin 1=4.0, 2=6.0; pt hbin 1=7.5 (flat 5), overflow hbin 4=2.5 (flat 8)
        assert!((find_bkg(b0_recs, 0, idx_dy, 1).unwrap() - 4.0).abs() < 1e-2);
        assert!((find_bkg(b0_recs, 0, idx_dy, 2).unwrap() - 6.0).abs() < 1e-2);
        assert!((find_bkg(b0_recs, 0, idx_dy, 5).unwrap() - 7.5).abs() < 1e-2);
        assert!((find_bkg(b0_recs, 0, idx_dy, 8).unwrap() - 2.5).abs() < 1e-2);

        // Inspect bin 1 (SR2) ttbar eta auto-padded [6.0, 6.0] -> flat_hbin 1, 2
        let b1_recs = &dec.bkg_records[dec.bkg_offsets[1] as usize..dec.bkg_offsets[2] as usize];
        assert!((find_bkg(b1_recs, 0, idx_ttbar, 1).unwrap() - 6.0).abs() < 1e-2);
        assert!((find_bkg(b1_recs, 0, idx_ttbar, 2).unwrap() - 6.0).abs() < 1e-2);

        // Signal 0 (sig_m300): 2 pairs sorted by bin_idx [0, 1]
        assert_eq!(dec.sig_offsets, vec![0, 2]);
        assert_eq!(dec.sig_pair_bins, vec![0, 1]);
        // SR1: total_lep_var0 = 2+6 = 8.0, sig_yield = 4.0 -> mult = 2.0 -> 2000
        // SR2: total_lep_var0 = 3+1 = 4.0, sig_yield = 2.0 -> mult = 2.0 -> 2000
        assert_eq!(dec.sig_pair_mult, vec![2000, 2000]);

        // Pair 0 (SR1):
        //   eta: [0, 2, 6, 0] -> hbin 1: round(2/6*255)=85, hbin 2: 255
        //   pt (auto-padded): [4, 3, 1] -> flat 5: 255, flat 6: round(3/4*255)=191, flat 7: round(1/4*255)=64
        let p0_s = dec.sig_pair_offsets[0] as usize;
        let p0_e = dec.sig_pair_offsets[1] as usize;
        let p0_pairs: Vec<(u8, u8)> = dec.sig_hbin[p0_s..p0_e]
            .iter()
            .copied()
            .zip(dec.sig_q[p0_s..p0_e].iter().copied())
            .collect();
        assert_eq!(p0_pairs, vec![(1, 85), (2, 255), (5, 255), (6, 191), (7, 64)]);

        // Pair 1 (SR2): eta hbin 1: 255, hbin 2: round(1/3*255)=85
        let p1_s = dec.sig_pair_offsets[1] as usize;
        let p1_e = dec.sig_pair_offsets[2] as usize;
        let p1_pairs: Vec<(u8, u8)> = dec.sig_hbin[p1_s..p1_e]
            .iter()
            .copied()
            .zip(dec.sig_q[p1_s..p1_e].iter().copied())
            .collect();
        assert_eq!(p1_pairs, vec![(1, 255), (2, 85)]);
    }

    #[test]
    fn bin_hists_gz_file_multi_era_joint_and_signal_shapes_roundtrip() {
        let multi_yields = r#"{
          "energy_tev": "13 TeV",
          "era_lumi": { "2016APV": 19.52, "2018": 59.83 },
          "eras": {
            "2016APV": {
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "top__prompt": [20, 4.0, 0.5],
                "top__LF_electron": [4, 1.0, 0.2],
                "TSlepSlep:SMS_25000_24500": [6, 1.2, 0.2]
              },
              "3L0SJ_Gold_minMll_OSSF_PTISR300toinf_RISR0p9to1_Mperp0to30": {
                "boson__HF_muon": [5, 0.8, 0.2],
                "TSlepSlep:SMS_25000_24500": [3, 0.6, 0.1]
              }
            },
            "2018": {
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "top__prompt": [40, 8.0, 0.9],
                "boson__prompt": [10, 2.0, 0.4],
                "TSlepSlep:SMS_25000_24500": [12, 2.4, 0.3]
              }
            }
          }
        }"#;

        let hists_json = r#"{
          "variables": [
            {
              "key": "eta",
              "label": "Lepton \u03B7",
              "xlabel": "Lepton \u03B7",
              "ylabel_unit": "",
              "edges": [-2.4, 0.0, 2.4]
            },
            {
              "key": "pt",
              "label": "Lepton pT",
              "xlabel": "Lepton pT [GeV]",
              "ylabel_unit": "GeV",
              "edges": [5.0, 30.0, 100.0]
            }
          ],
          "bkg": {
            "2016APV": {
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "top__prompt": { "eta": [3.0, 5.0], "pt": {"sparse": [1, 6.0, 2, 2.0]} },
                "top__LF_electron": { "eta": [0.5, 1.5] }
              },
              "3L0SJ_Gold_minMll_OSSF_PTISR300toinf_RISR0p9to1_Mperp0to30": {
                "boson__HF_muon": { "eta": [1.2, 1.2] }
              }
            },
            "2018": {
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "top__prompt": { "eta": [7.0, 9.0] },
                "boson__prompt": { "eta": [2.0, 2.0] }
              }
            }
          },
          "signal_shapes": {
            "TSlepSlep:SMS_25000_24500": {
              "3L0SJ_Gold_minMll_OSSF_PTISR300toinf_RISR0p9to1_Mperp0to30": {
                "mult": 3.0,
                "eta": [1, 120, 2, 255]
              },
              "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
                "mult": 2.0,
                "eta": [2, 200, 1, 255],
                "pt": [1, 255, 2, 90]
              }
            }
          }
        }"#;

        let gz_path = std::env::temp_dir().join(format!(
            "hep_fig_test_bin_hists_{}.json.gz",
            std::process::id()
        ));
        std::fs::write(&gz_path, gzip_bytes(hists_json.as_bytes())).unwrap();

        let opts = LoadOptions {
            hists_file: Some(gz_path.clone()),
            ..LoadOptions::default()
        };
        let ds_res = Yields3dDataset::parse_json_str(multi_yields, &opts);
        let _ = std::fs::remove_file(&gz_path);
        let ds = ds_res.unwrap();

        let payload = ds.to_json_value(&PayloadOptions::default());
        assert_eq!(payload["capabilities"]["has_bin_hists"], true);
        let dec = decode_bin_hists_gz_test(&payload["bin_hists_gz"]);

        // Two variables each with nb=2 -> n_slots=4 -> total_slots = 8
        assert_eq!(dec.total_slots, 8);
        assert_eq!(dec.n_bins, 2);
        assert_eq!(dec.n_signals, 1);

        let proc_idx = |k: &str| ds.processes.iter().position(|p| p.key == k).unwrap() as u8;
        let fake_idx = |k: &str| (0x80u8) | (ds.fakes.iter().position(|f| f.key == k).unwrap() as u8);
        let p_top = proc_idx("top");
        let p_boson = proc_idx("boson");
        let f_prompt = fake_idx("prompt");
        let f_lfe = fake_idx("LF_electron");
        let f_hfm = fake_idx("HF_muon");

        let find_bkg = |recs: &[(u8, u8, u8, f32)], era: u8, pc: u8, fh: u8| -> Option<f32> {
            recs.iter()
                .find(|&&(e, p, h, _)| e == era && p == pc && h == fh)
                .map(|&(_, _, _, v)| v)
        };

        // Bin 0 = 2L0SJ_Gold_OS_ee
        let b0 = &dec.bkg_records[dec.bkg_offsets[0] as usize..dec.bkg_offsets[1] as usize];
        // Era 0 (2016APV):
        //   proc `top` = top__prompt + top__LF_electron -> eta[1]=3.5, eta[2]=6.5; pt[1]=6.0 (flat 5), pt[2]=2.0 (flat 6)
        assert!((find_bkg(b0, 0, p_top, 1).unwrap() - 3.5).abs() < 1e-2);
        assert!((find_bkg(b0, 0, p_top, 2).unwrap() - 6.5).abs() < 1e-2);
        assert!((find_bkg(b0, 0, p_top, 5).unwrap() - 6.0).abs() < 1e-2);
        assert!((find_bkg(b0, 0, p_top, 6).unwrap() - 2.0).abs() < 1e-2);
        //   fake `prompt` -> eta[1]=3.0, eta[2]=5.0; fake `LF_electron` -> eta[1]=0.5, eta[2]=1.5
        assert!((find_bkg(b0, 0, f_prompt, 1).unwrap() - 3.0).abs() < 1e-2);
        assert!((find_bkg(b0, 0, f_prompt, 2).unwrap() - 5.0).abs() < 1e-2);
        assert!((find_bkg(b0, 0, f_lfe, 1).unwrap() - 0.5).abs() < 1e-3);
        assert!((find_bkg(b0, 0, f_lfe, 2).unwrap() - 1.5).abs() < 1e-2);
        // Era 1 (2018):
        //   proc `top` -> eta[1]=7.0, eta[2]=9.0; proc `boson` -> eta[1]=2.0, eta[2]=2.0
        //   fake `prompt` = top__prompt + boson__prompt -> eta[1]=9.0, eta[2]=11.0
        assert!((find_bkg(b0, 1, p_top, 1).unwrap() - 7.0).abs() < 1e-2);
        assert!((find_bkg(b0, 1, p_boson, 1).unwrap() - 2.0).abs() < 1e-2);
        assert!((find_bkg(b0, 1, f_prompt, 1).unwrap() - 9.0).abs() < 1e-2);
        assert!((find_bkg(b0, 1, f_prompt, 2).unwrap() - 11.0).abs() < 1e-2);

        // Bin 1 = 3L0SJ_Gold_minMll_OSSF
        let b1 = &dec.bkg_records[dec.bkg_offsets[1] as usize..dec.bkg_offsets[2] as usize];
        assert!((find_bkg(b1, 0, p_boson, 1).unwrap() - 1.2).abs() < 1e-2);
        assert!((find_bkg(b1, 0, f_hfm, 1).unwrap() - 1.2).abs() < 1e-2);

        // Signal pairs sorted ascending by bin_idx (even though JSON listed 3L0SJ before 2L0SJ!)
        assert_eq!(dec.sig_offsets, vec![0, 2]);
        assert_eq!(dec.sig_pair_bins, vec![0, 1]);
        assert_eq!(dec.sig_pair_mult, vec![2000, 3000]);

        let p0_s = dec.sig_pair_offsets[0] as usize;
        let p0_e = dec.sig_pair_offsets[1] as usize;
        let p0_pairs: Vec<(u8, u8)> = dec.sig_hbin[p0_s..p0_e]
            .iter()
            .copied()
            .zip(dec.sig_q[p0_s..p0_e].iter().copied())
            .collect();
        // Entries sorted by flat_hbin: (1, 255), (2, 200), (5, 255), (6, 90)
        assert_eq!(p0_pairs, vec![(1, 255), (2, 200), (5, 255), (6, 90)]);

        let p1_s = dec.sig_pair_offsets[1] as usize;
        let p1_e = dec.sig_pair_offsets[2] as usize;
        let p1_pairs: Vec<(u8, u8)> = dec.sig_hbin[p1_s..p1_e]
            .iter()
            .copied()
            .zip(dec.sig_q[p1_s..p1_e].iter().copied())
            .collect();
        assert_eq!(p1_pairs, vec![(1, 120), (2, 255)]);

        // Confirm dataset without bin_hists emits has_bin_hists=false and bin_hists_gz=null
        let ds_no_h = Yields3dDataset::parse_json_str(multi_yields, &LoadOptions::default()).unwrap();
        let p_no_h = ds_no_h.to_json_value(&PayloadOptions::default());
        assert_eq!(p_no_h["capabilities"]["has_bin_hists"], false);
        assert!(p_no_h["bin_hists_gz"].is_null());
        assert_eq!(p_no_h["capabilities"]["has_limits"], false);
        assert_eq!(p_no_h["capabilities"]["has_variants"], false);
        assert!(p_no_h["limits"].is_null());
        assert!(p_no_h["variants"].is_null());
        assert!(p_no_h["default_variant"].is_null());
    }

    fn make_synthetic_limits_grid(scale: f64, with_pinhole: bool) -> serde_json::Map<String, Value> {
        let mut pts = serde_json::Map::new();
        // Smooth radial-like exclusion surface on m in [100..300] (step 25), dm in [5..55] (step 5):
        // r(m, dm) = scale * ( ((m - 100) / 140)^2 + ((dm - 20) / 28)^2 ) + 0.15
        // Excluded (r < 1.0) inside ellipse centered at (100, 20), reaching m ~ 230, dm ~ 46.
        for m in (100..=300).step_by(25) {
            for dm in (5..=55).step_by(5) {
                let xm = (m as f64 - 100.0) / 140.0;
                let yd = (dm as f64 - 20.0) / 28.0;
                let mut r = scale * (xm * xm + yd * yd) + 0.15;
                // Optional tiny interior pinhole at (150, 20) where r spikes just above 1.0
                if with_pinhole && m == 150 && dm == 20 {
                    r = 1.35;
                }
                let mc = m - dm;
                let key = format!("SMS_{}_{}", m * 100, mc * 100);
                pts.insert(key, json!(r));
            }
        }
        // Invalid values that must be ignored cleanly
        pts.insert("SMS_99900_99000".into(), json!(-0.5));
        pts.insert("SMS_99800_99000".into(), json!(0.0));
        pts
    }

    #[test]
    fn limits_ku_and_generic_formats_extract_contours_and_filter_pinholes() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "hep_fig_test_limits_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);

        let yields_str = r#"{
          "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7": {
            "top__prompt": [30, 8.0, 0.9],
            "TSlepSlep:SMS_20000_18000": [10, 3.0, 0.3],
            "TSlepSlep:SMS_25000_24500": [8, 2.0, 0.2]
          }
        }"#;

        // 1. KU `limits_95cl.json` with both `reference` and `candidate` + pinhole ring check
        let ref_grid = make_synthetic_limits_grid(1.15, false);
        let cand_grid = make_synthetic_limits_grid(0.95, true);
        let ku_limits = json!({
            "candidate": {
                "label": "WP90 Candidate",
                "models": {
                    "TSlepSlep": Value::Object(cand_grid.clone())
                }
            },
            "reference": {
                "label": "Current Reference",
                "models": {
                    "TSlepSlep": Value::Object(ref_grid)
                }
            }
        });
        let lim_path = tmp_dir.join("limits_95cl.json");
        std::fs::write(&lim_path, serde_json::to_string(&ku_limits).unwrap()).unwrap();

        let opts = LoadOptions {
            limits_file: Some(lim_path.clone()),
            ..LoadOptions::default()
        };
        let ds = Yields3dDataset::parse_json_str(yields_str, &opts).unwrap();
        let payload = ds.to_json_value(&PayloadOptions::default());

        assert_eq!(payload["capabilities"]["has_limits"], true);
        assert_eq!(payload["capabilities"]["has_variants"], false);
        let lim = &payload["limits"];
        assert_eq!(lim["active_id"], "candidate");
        let curves = lim["curves"].as_array().unwrap();
        assert_eq!(curves.len(), 2);
        // Reference emitted first (#1F2937), Candidate second (#D55E00)
        assert_eq!(curves[0]["id"], "reference");
        assert_eq!(curves[0]["label"], "Current Reference");
        assert_eq!(curves[0]["color"], "#1F2937");
        assert_eq!(curves[1]["id"], "candidate");
        assert_eq!(curves[1]["label"], "WP90 Candidate");
        assert_eq!(curves[1]["color"], "#D55E00");

        let cand_slep = &curves[1]["models"]["TSlepSlep"];
        assert_eq!(cand_slep["x_label"], "m_parent [GeV]");
        assert_eq!(cand_slep["y_label"], "\u{0394}m [GeV]");
        assert_eq!(cand_slep["x_range"], json!([100.0, 325.0]));
        assert_eq!(cand_slep["y_range"], json!([0.0, 60.0]));

        // Expected valid points: 9 * 11 = 99 (the <= 0 invalid entries were dropped)
        let pts = cand_slep["points"].as_array().unwrap();
        assert_eq!(pts.len(), 99);
        assert!(pts.iter().all(|p| p["r"].as_f64().unwrap() > 0.0));
        // Confirm signal key linkage to `TSlepSlep:SMS_25000_24500`
        let p250_5 = pts
            .iter()
            .find(|p| p["m"] == json!(250.0) && p["dm"] == json!(5.0))
            .unwrap();
        assert_eq!(p250_5["k"], "TSlepSlep:SMS_25000_24500");

        // Exact n_excluded count matches raw r < 1.0 points
        let expected_n_ex = cand_grid
            .values()
            .filter_map(Value::as_f64)
            .filter(|&r| r > 0.0 && r < 1.0)
            .count();
        assert_eq!(cand_slep["n_excluded"].as_u64().unwrap() as usize, expected_n_ex);
        assert!(expected_n_ex > 20);
        // Candidate (smaller scale) excludes more points than Reference (higher scale)
        let ref_n_ex = curves[0]["models"]["TSlepSlep"]["n_excluded"].as_u64().unwrap() as usize;
        assert!(expected_n_ex > ref_n_ex);

        // Contour extraction: single main open contour kept, tiny closed interior pinhole at (150, 20) dropped!
        let contours = cand_slep["contours"].as_array().unwrap();
        assert_eq!(
            contours.len(),
            1,
            "tiny closed pinhole around (150, 20) should be filtered leaving only main contour, got {contours:?}"
        );
        assert!(contours[0].as_array().unwrap().len() >= 10);

        // Single-ID generic "Candidate ID" curve label adopts specific title prefix before " — "
        let ku_generic_lbl = json!({
            "candidate": {
                "label": "Candidate ID",
                "models": { "TSlepSlep": Value::Object(cand_grid) }
            },
            "reference": {
                "label": "Baseline Reference",
                "models": { "TSlepSlep": Value::Object(make_synthetic_limits_grid(1.15, false)) }
            }
        });
        let lim_gen_path = tmp_dir.join("limits_generic_lbl.json");
        std::fs::write(&lim_gen_path, serde_json::to_string(&ku_generic_lbl).unwrap()).unwrap();
        let ds_gen = Yields3dDataset::parse_json_str(
            yields_str,
            &LoadOptions {
                limits_file: Some(lim_gen_path),
                ..LoadOptions::default()
            },
        )
        .unwrap();
        let p_named = ds_gen.to_json_value(&PayloadOptions {
            title: "run2_noiso_wp90_u24_30 \u{2014} Bin Yield Explorer".into(),
            ..PayloadOptions::default()
        });
        assert_eq!(p_named["limits"]["curves"][0]["label"], "Baseline Reference");
        assert_eq!(p_named["limits"]["curves"][1]["label"], "run2_noiso_wp90_u24_30");
        // Generic title prefix keeps "Candidate ID" unchanged
        let p_still_generic = ds_gen.to_json_value(&PayloadOptions {
            title: "Candidate ID \u{2014} Bin Yield Explorer".into(),
            ..PayloadOptions::default()
        });
        assert_eq!(p_still_generic["limits"]["curves"][1]["label"], "Candidate ID");
        // Non-generic curve label ("WP90 Candidate") is NOT overwritten by title prefix
        let p_custom_lbl = ds.to_json_value(&PayloadOptions {
            title: "run2_noiso_wp90_u24_30 \u{2014} Bin Yield Explorer".into(),
            ..PayloadOptions::default()
        });
        assert_eq!(p_custom_lbl["limits"]["curves"][1]["label"], "WP90 Candidate");

        // 2. Generic flat `{ "MyModel": { "200_180": 0.7, ... } }` + auto-padded range
        let mut generic_model = serde_json::Map::new();
        for m in (200..=400).step_by(50) {
            for dm in (10..=50).step_by(10) {
                let r = ((m - 200) as f64 / 120.0).powi(2) + ((dm - 20) as f64 / 20.0).powi(2) + 0.2;
                generic_model.insert(format!("{m}_{}", m - dm), json!(r));
            }
        }
        let flat_limits = json!({ "CustomDarkMatter": Value::Object(generic_model) });
        let flat_path = tmp_dir.join("flat_limits.json");
        std::fs::write(&flat_path, serde_json::to_string(&flat_limits).unwrap()).unwrap();
        let ds_flat = Yields3dDataset::parse_json_str(
            yields_str,
            &LoadOptions {
                limits_file: Some(flat_path),
                ..LoadOptions::default()
            },
        )
        .unwrap();
        let p_flat = ds_flat.to_json_value(&PayloadOptions::default());
        assert_eq!(p_flat["capabilities"]["has_limits"], true);
        let dm_mod = &p_flat["limits"]["curves"][0]["models"]["CustomDarkMatter"];
        assert!(dm_mod["n_excluded"].as_u64().unwrap() > 0);
        assert!(!dm_mod["contours"].as_array().unwrap().is_empty());
        // Auto-padded range covers [200, 400] x [10, 50] with padding (not CMS defaults)
        assert!(dm_mod["x_range"][0].as_f64().unwrap() < 200.0);
        assert!(dm_mod["x_range"][1].as_f64().unwrap() > 400.0);
        assert!(dm_mod["y_range"][0].as_f64().unwrap() < 10.0);
        assert!(dm_mod["y_range"][1].as_f64().unwrap() > 50.0);

        // 3. Inline `"limits"` with `"points": [...]` array
        let inline_json = json!({
            "SR1": { "ttbar": [10, 5.0, 0.5], "TChiWW:SMS_15000_13000": [6, 2.0, 0.2] },
            "limits": {
                "label": "Inline Points",
                "points": [
                    { "model": "TChiWW", "m_parent": 100.0, "delta_m": 20.0, "r": 0.4 },
                    { "model": "TChiWW", "m_parent": 150.0, "delta_m": 20.0, "r": 0.7 },
                    { "model": "TChiWW", "m_parent": 200.0, "delta_m": 20.0, "r": 1.6 },
                    { "model": "TChiWW", "m_parent": 100.0, "delta_m": 40.0, "r": 0.6 },
                    { "model": "TChiWW", "m_parent": 150.0, "delta_m": 40.0, "r": 1.3 },
                    { "model": "TChiWW", "m_parent": 200.0, "delta_m": 40.0, "r": 2.2 }
                ]
            }
        });
        let ds_inline = Yields3dDataset::parse_json_str(
            &serde_json::to_string(&inline_json).unwrap(),
            &LoadOptions::default(),
        )
        .unwrap();
        let p_inline = ds_inline.to_json_value(&PayloadOptions::default());
        assert_eq!(p_inline["capabilities"]["has_limits"], true);
        let ww_mod = &p_inline["limits"]["curves"][0]["models"]["TChiWW"];
        assert_eq!(ww_mod["x_range"], json!([100.0, 275.0]));
        assert_eq!(ww_mod["y_range"], json!([0.0, 65.0]));
        assert_eq!(ww_mod["n_excluded"], 3);
        assert!(!ww_mod["contours"].as_array().unwrap().is_empty());
        // Verify point at (150, 20) auto-matched `TChiWW:SMS_15000_13000`
        let p_ww = ww_mod["points"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["m"] == json!(150.0) && p["dm"] == json!(20.0))
            .unwrap();
        assert_eq!(p_ww["k"], "TChiWW:SMS_15000_13000");

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn compare_spec_canonical_union_and_index_alignment_across_three_variants() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "hep_fig_test_compare_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(tmp_dir.join("v0")).unwrap();
        std::fs::create_dir_all(tmp_dir.join("v1")).unwrap();
        std::fs::create_dir_all(tmp_dir.join("v2")).unwrap();

        // Bin names chosen so canonical order is:
        //   0: 2L0SJ_Gold_OS_ee_PTISR250to350_RISR0p95to1_Mperp0to7
        //   1: 2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7
        //   2: 3L0SJ_Gold_minMll_OSSF_PTISR300toinf_RISR0p9to1_Mperp0to30
        let b0_name = "2L0SJ_Gold_OS_ee_PTISR250to350_RISR0p95to1_Mperp0to7";
        let b1_name = "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7";
        let b2_name = "3L0SJ_Gold_minMll_OSSF_PTISR300toinf_RISR0p9to1_Mperp0to30";

        // Variant 0 (Current): eras 2016APV + 2018, bins b0 + b1, procs top + boson, fakes prompt + LF_electron, sig TSlepSlep
        let y0 = json!({
            "energy_tev": "13 TeV",
            "era_lumi": { "2016APV": 19.52, "2018": 59.83 },
            "eras": {
                "2016APV": {
                    b0_name: {
                        "top__prompt": [20, 4.0, 0.5],
                        "top__LF_electron": [4, 1.0, 0.2],
                        "TSlepSlep:SMS_25000_24500": [6, 1.5, 0.2]
                    }
                },
                "2018": {
                    b1_name: {
                        "boson__prompt": [30, 7.0, 0.8],
                        "TSlepSlep:SMS_25000_24500": [12, 3.0, 0.4]
                    }
                }
            }
        });
        let h0 = json!({
            "variables": [{ "key": "eta", "label": "Lepton \u{03B7}", "edges": [-2.5, 0.0, 2.5] }],
            "bkg": {
                "2016APV": { b0_name: { "top__prompt": { "eta": [3.0, 5.0] } } },
                "2018": { b1_name: { "boson__prompt": { "eta": [6.0, 8.0] } } }
            },
            "signals": {
                "TSlepSlep:SMS_25000_24500": { b1_name: { "eta": [2.0, 4.0] } }
            }
        });
        let l0 = json!({
            "candidate": { "label": "Ref raw", "models": { "TSlepSlep": Value::Object(make_synthetic_limits_grid(1.1, false)) } },
            "reference": { "label": "Unused older", "models": { "TSlepSlep": Value::Object(make_synthetic_limits_grid(1.3, false)) } }
        });

        // Variant 1 (WP80): eras 2017 + 2018, bins b1 + b2, procs boson + diboson, fakes prompt + HF_muon, sigs TSlepSlep + TChiWZ
        let y1 = json!({
            "energy_tev": "13 TeV",
            "era_lumi": { "2017": 41.48, "2018": 59.83 },
            "eras": {
                "2017": {
                    b2_name: {
                        "diboson__HF_muon": [5, 1.25, 0.3],
                        "TChiWZ_genHT50:SMS_27500_27000": [10, 2.5, 0.3]
                    }
                },
                "2018": {
                    b1_name: {
                        "boson__prompt": [25, 6.25, 0.7],
                        "TSlepSlep:SMS_25000_24500": [14, 3.5, 0.4]
                    }
                }
            }
        });
        let h1 = json!({
            "variables": [{ "key": "eta", "label": "Lepton \u{03B7}", "edges": [-2.5, 0.0, 2.5] }],
            "bkg": {
                "2017": { b2_name: { "diboson__HF_muon": { "eta": [1.5, 2.5] } } }
            },
            "signals": {
                "TChiWZ_genHT50:SMS_27500_27000": { b2_name: { "eta": [4.0, 1.0] } }
            }
        });
        let l1 = json!({
            "TSlepSlep": Value::Object(make_synthetic_limits_grid(1.0, false))
        });

        // Variant 2 (WP90): era 2018 only, bins b0 + b2, NO bin_hists, WITH limits
        let y2 = json!({
            "energy_tev": "13 TeV",
            "era_lumi": { "2018": 59.83 },
            "eras": {
                "2018": {
                    b0_name: {
                        "top__prompt": [40, 9.5, 1.0],
                        "TSlepSlep:SMS_25000_24500": [18, 4.5, 0.5]
                    },
                    b2_name: {
                        "boson__prompt": [8, 2.0, 0.4]
                    }
                }
            }
        });
        let l2 = json!({
            "candidate": { "label": "WP90 raw", "models": { "TSlepSlep": Value::Object(make_synthetic_limits_grid(0.88, false)) } }
        });

        std::fs::write(tmp_dir.join("v0/yields.json"), serde_json::to_string(&y0).unwrap()).unwrap();
        std::fs::write(tmp_dir.join("v0/hists.json.gz"), gzip_bytes(serde_json::to_string(&h0).unwrap().as_bytes())).unwrap();
        std::fs::write(tmp_dir.join("v0/limits.json"), serde_json::to_string(&l0).unwrap()).unwrap();

        std::fs::write(tmp_dir.join("v1/yields.json"), serde_json::to_string(&y1).unwrap()).unwrap();
        std::fs::write(tmp_dir.join("v1/hists.json"), serde_json::to_string(&h1).unwrap()).unwrap();
        std::fs::write(tmp_dir.join("v1/limits.json"), serde_json::to_string(&l1).unwrap()).unwrap();

        std::fs::write(tmp_dir.join("v2/yields.json"), serde_json::to_string(&y2).unwrap()).unwrap();
        std::fs::write(tmp_dir.join("v2/limits.json"), serde_json::to_string(&l2).unwrap()).unwrap();

        let spec = json!({
            "title": "Run 2 3-ID Comparison",
            "subtitle": "C05 MVA WP Study",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "sideband_label": "b-tagged CRs",
            "variants": [
                { "id": "current", "label": "Current (Ref V0)", "title": "Current", "color": "#1F2937", "yields": "v0/yields.json", "hists": "v0/hists.json.gz", "limits": "v0/limits.json" },
                { "id": "wp80", "label": "Best WP80", "yields": "v1/yields.json", "hists": "v1/hists.json", "limits": "v1/limits.json" },
                { "id": "wp90", "label": "Best WP90", "yields": "v2/yields.json", "limits": "v2/limits.json" }
            ]
        });
        let spec_path = tmp_dir.join("compare_spec.json");
        std::fs::write(&spec_path, serde_json::to_string_pretty(&spec).unwrap()).unwrap();

        let ds = Yields3dDataset::load_compare_spec(&spec_path, &LoadOptions::default()).unwrap();
        let payload = ds.to_json_value(&PayloadOptions::default());

        // Top-level metadata & capabilities
        assert_eq!(payload["title"], "Run 2 3-ID Comparison");
        assert_eq!(payload["subtitle"], "C05 MVA WP Study");
        assert_eq!(payload["lumi_label"], "138 fb\u{207B}\u{00B9} (13 TeV)");
        assert_eq!(payload["capabilities"]["sideband_label"], "b-tagged CRs");
        assert_eq!(payload["capabilities"]["has_variants"], true);
        assert_eq!(payload["capabilities"]["has_limits"], true);
        assert_eq!(payload["capabilities"]["has_bin_hists"], true);
        assert_eq!(payload["capabilities"]["has_multi_eras"], true);

        // Zero duplication of variant 0 at top level
        assert!(payload["bkg_eras"].is_null());
        assert!(payload["signal_blob_gz"].is_null());
        assert!(payload["bin_hists_gz"].is_null());
        assert_eq!(payload["default_variant"], "current");

        // Canonical unions:
        //   eras: 2016APV (0), 2017 (1), 2018 (2)
        //   bins: b0 (0), b1 (1), b2 (2)
        //   procs: top (0), boson (1), diboson (2)
        //   fakes: prompt (0), LF_electron (1), HF_muon (2)
        //   signals: TSlepSlep (0), TChiWZ (1)
        let era_keys: Vec<&str> = payload["eras"].as_array().unwrap().iter().map(|e| e["key"].as_str().unwrap()).collect();
        assert_eq!(era_keys, vec!["2016APV", "2017", "2018"]);
        let bin_names: Vec<&str> = payload["bins"].as_array().unwrap().iter().map(|b| b["bin"].as_str().unwrap()).collect();
        assert_eq!(bin_names, vec![b0_name, b1_name, b2_name]);
        let proc_keys: Vec<&str> = payload["processes"].as_array().unwrap().iter().map(|p| p["key"].as_str().unwrap()).collect();
        assert_eq!(proc_keys, vec!["top", "boson", "diboson"]);
        let fake_keys: Vec<&str> = payload["fakes"].as_array().unwrap().iter().map(|f| f["key"].as_str().unwrap()).collect();
        assert_eq!(fake_keys, vec!["prompt", "LF_electron", "HF_muon"]);
        let sig_keys: Vec<&str> = payload["signals"].as_array().unwrap().iter().map(|s| s["key"].as_str().unwrap()).collect();
        assert_eq!(sig_keys, vec!["TSlepSlep:SMS_25000_24500", "TChiWZ_genHT50:SMS_27500_27000"]);

        let vars = payload["variants"].as_array().unwrap();
        assert_eq!(vars.len(), 3);
        assert_eq!(vars[0]["id"], "current");
        assert_eq!(vars[0]["color"], "#1F2937");
        assert_eq!(vars[1]["id"], "wp80");
        assert_eq!(vars[1]["color"], "#0072B2"); // auto palette idx 1
        assert_eq!(vars[2]["id"], "wp90");
        assert_eq!(vars[2]["color"], "#D55E00"); // auto palette idx 2

        // Check Variant 1 (WP80) aligned indices:
        //   era 1 = 2017 -> proc 2 (diboson) has bin 2 (b2) with value 1.25; fake 2 (HF_muon) has bin 2 with 1.25
        //   era 2 = 2018 -> proc 1 (boson) has bin 1 (b1) with value 6.25
        let v1_bkg = vars[1]["bkg_eras"].as_array().unwrap();
        assert_eq!(v1_bkg.len(), 3);
        assert_eq!(v1_bkg[1]["era"], "2017");
        assert_eq!(v1_bkg[1]["proc"][2].as_array().unwrap()[0..2], [json!(2), json!(1.25)]);
        assert_eq!(v1_bkg[1]["fake"][2].as_array().unwrap()[0..2], [json!(2), json!(1.25)]);
        assert_eq!(v1_bkg[2]["era"], "2018");
        assert_eq!(v1_bkg[2]["proc"][1].as_array().unwrap()[0..2], [json!(1), json!(6.25)]);

        // Check Variant 1 signal_blob_gz alignment:
        //   n_eras=3, n_signals=2 -> slot (sig=1 TChiWZ, era=1 2017) = index 4 -> bin_idx=2, val≈2.5
        //   slot (sig=0 TSlepSlep, era=2 2018) = index 2 -> bin_idx=1, val≈3.5
        let v1_sig = decode_signal_blob_test(&vars[1]["signal_blob_gz"]);
        assert_eq!(v1_sig.n_eras, 3);
        assert_eq!(v1_sig.n_signals, 2);
        let s0_e2 = &v1_sig.records[v1_sig.offsets[2] as usize..v1_sig.offsets[3] as usize];
        assert_eq!(s0_e2.len(), 1);
        assert_eq!(s0_e2[0].0, 1);
        assert!((s0_e2[0].2 - 3.5).abs() < 1e-2);
        let s1_e1 = &v1_sig.records[v1_sig.offsets[4] as usize..v1_sig.offsets[5] as usize];
        assert_eq!(s1_e1.len(), 1);
        assert_eq!(s1_e1[0].0, 2);
        assert!((s1_e1[0].2 - 2.5).abs() < 1e-2);

        // Check Variant 1 bin_hists_gz alignment:
        //   n_bins=3, n_signals=2; bin 2 has era=1 (2017), proc=2 (diboson) & fake=0x82 (HF_muon)
        //   sig 1 (TChiWZ) has pair at bin_idx=2
        let v1_bh = decode_bin_hists_gz_test(&vars[1]["bin_hists_gz"]);
        assert_eq!(v1_bh.n_bins, 3);
        assert_eq!(v1_bh.n_signals, 2);
        let v1_b2 = &v1_bh.bkg_records[v1_bh.bkg_offsets[2] as usize..v1_bh.bkg_offsets[3] as usize];
        assert!(v1_b2.iter().any(|&(e, pc, fh, v)| e == 1 && pc == 2 && fh == 1 && (v - 1.5).abs() < 1e-2));
        assert!(v1_b2.iter().any(|&(e, pc, fh, v)| e == 1 && pc == (0x80 | 2) && fh == 2 && (v - 2.5).abs() < 1e-2));
        assert_eq!(v1_bh.sig_offsets, vec![0, 0, 1]);
        assert_eq!(v1_bh.sig_pair_bins, vec![2]);

        // Variant 2 has null bin_hists_gz (optional per variant)
        assert!(vars[2]["bin_hists_gz"].is_null());

        // Merged limits curves: 3 curves matching variant ids, labels, colors; active_id = "current"
        let lim = &payload["limits"];
        assert_eq!(lim["active_id"], "current");
        let lcurves = lim["curves"].as_array().unwrap();
        assert_eq!(lcurves.len(), 3);
        assert_eq!(lcurves[0]["id"], "current");
        assert_eq!(lcurves[0]["label"], "Current (Ref V0)");
        assert_eq!(lcurves[0]["color"], "#1F2937");
        assert_eq!(lcurves[1]["id"], "wp80");
        assert_eq!(lcurves[1]["label"], "Best WP80");
        assert_eq!(lcurves[1]["color"], "#0072B2");
        assert_eq!(lcurves[2]["id"], "wp90");
        assert_eq!(lcurves[2]["label"], "Best WP90");
        assert_eq!(lcurves[2]["color"], "#D55E00");
        // Strictly monotonic exclusion count (lower scale -> more excluded points)
        let n0 = lcurves[0]["models"]["TSlepSlep"]["n_excluded"].as_u64().unwrap();
        let n1 = lcurves[1]["models"]["TSlepSlep"]["n_excluded"].as_u64().unwrap();
        let n2 = lcurves[2]["models"]["TSlepSlep"]["n_excluded"].as_u64().unwrap();
        assert!(n0 < n1 && n1 < n2);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn stitch_rendered_html_roundtrip_aligns_indices_and_merges_limits() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "hep_fig_test_stitch_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let b0 = "2L0SJ_Gold_OS_ee_PTISR250to350_RISR0p95to1_Mperp0to7";
        let b1 = "2L0SJ_Gold_OS_ee_PTISR350toinf_RISR0p95to1_Mperp0to7";

        // Build two single-ID rendered HTML pages (including tricky `</script>` & `<!--` in title
        // to verify exact HTML script-escape / unescape round-trip!)
        let j_a = json!({
            "title": "ID A </script><!--safe-->",
            "energy_tev": "13 TeV",
            "era_lumi": { "2018": 59.83 },
            "eras": {
                "2018": {
                    b0: { "top__prompt": [20, 5.0, 0.5], "TSlepSlep:SMS_25000_24500": [8, 2.0, 0.2] }
                }
            },
            "bin_hists": {
                "variables": [{ "key": "eta", "label": "\u{03B7}", "edges": [-2.5, 0.0, 2.5] }],
                "bkg": { "2018": { b0: { "top__prompt": { "eta": [4.0, 6.0] } } } },
                "signals": { "TSlepSlep:SMS_25000_24500": { b0: { "eta": [1.0, 3.0] } } }
            },
            "limits": {
                "candidate": { "label": "ID A", "models": { "TSlepSlep": Value::Object(make_synthetic_limits_grid(1.1, false)) } },
                "reference": { "label": "Old Ref", "models": { "TSlepSlep": Value::Object(make_synthetic_limits_grid(1.3, false)) } }
            }
        });
        let j_b = json!({
            "title": "ID B — Bin Yield Explorer",
            "energy_tev": "13 TeV",
            "era_lumi": { "2018": 59.83 },
            "eras": {
                "2018": {
                    b1: { "boson__LF_electron": [10, 3.0, 0.4], "TChiWW:SMS_17500_15500": [6, 1.5, 0.2] }
                }
            },
            "limits": {
                "candidate": { "label": "ID B", "models": { "TSlepSlep": Value::Object(make_synthetic_limits_grid(0.9, false)) } }
            }
        });

        let ds_a = Yields3dDataset::parse_json_str(&serde_json::to_string(&j_a).unwrap(), &LoadOptions::default()).unwrap();
        let ds_b = Yields3dDataset::parse_json_str(&serde_json::to_string(&j_b).unwrap(), &LoadOptions::default()).unwrap();

        let html_a_path = tmp_dir.join("id_a.html");
        let html_b_path = tmp_dir.join("id_b.html");
        std::fs::write(&html_a_path, ds_a.render_html(&PayloadOptions::default(), false).unwrap()).unwrap();
        std::fs::write(&html_b_path, ds_b.render_html(&PayloadOptions::default(), false).unwrap()).unwrap();

        // Stitch with explicit label on first page and auto-title label on second page!
        let stitched_ds = Yields3dDataset::load_stitched_html(
            &[
                (Some("Current".into()), html_a_path),
                (None, html_b_path),
            ],
            &LoadOptions::default(),
        )
        .unwrap();

        let stitched_html = stitched_ds.render_html(&PayloadOptions::default(), false).unwrap();
        assert!(stitched_html.starts_with("<!DOCTYPE html>"));

        // Re-extract the stitched HTML payload to prove end-to-end validity!
        let payload = extract_html_payload_json(&stitched_html).unwrap();
        assert_eq!(payload["capabilities"]["has_variants"], true);
        assert_eq!(payload["capabilities"]["has_limits"], true);
        assert_eq!(payload["capabilities"]["has_bin_hists"], true);
        assert!(payload["bkg_eras"].is_null());
        assert!(payload["signal_blob_gz"].is_null());
        assert!(payload["bin_hists_gz"].is_null());
        assert_eq!(payload["default_variant"], "current");

        // Verify union of bins [b0, b1], procs [top, boson], fakes [prompt, LF_electron], signals [TSlepSlep, TChiWW]
        assert_eq!(payload["bins"].as_array().unwrap().len(), 2);
        assert_eq!(payload["processes"].as_array().unwrap().len(), 2);
        assert_eq!(payload["fakes"].as_array().unwrap().len(), 2);
        assert_eq!(payload["signals"].as_array().unwrap().len(), 2);

        let vars = payload["variants"].as_array().unwrap();
        assert_eq!(vars.len(), 2);
        assert_eq!(vars[0]["id"], "current");
        assert_eq!(vars[0]["label"], "Current");
        assert_eq!(vars[0]["title"], "ID A </script><!--safe-->");
        assert_eq!(vars[0]["color"], "#1F2937");
        assert_eq!(vars[1]["label"], "ID B — Bin Yield Explorer");
        assert_eq!(vars[1]["color"], "#0072B2");

        // Variant 0 bin_hists preserved and aligned to union (n_bins=2, n_signals=2)
        let v0_bh = decode_bin_hists_gz_test(&vars[0]["bin_hists_gz"]);
        assert_eq!(v0_bh.n_bins, 2);
        assert_eq!(v0_bh.n_signals, 2);
        let v0_b0 = &v0_bh.bkg_records[v0_bh.bkg_offsets[0] as usize..v0_bh.bkg_offsets[1] as usize];
        assert!(v0_b0.iter().any(|&(e, pc, fh, v)| e == 0 && pc == 0 && fh == 1 && (v - 4.0).abs() < 1e-2));
        assert!(vars[1]["bin_hists_gz"].is_null());

        // Variant 1 signal TChiWW aligned to canonical sig_idx=1, bin_idx=1
        let v1_sig = decode_signal_blob_test(&vars[1]["signal_blob_gz"]);
        assert_eq!(v1_sig.n_signals, 2);
        assert_eq!(v1_sig.n_eras, 1);
        let s1 = &v1_sig.records[v1_sig.offsets[1] as usize..v1_sig.offsets[2] as usize];
        assert_eq!(s1.len(), 1);
        assert_eq!(s1[0].0, 1);
        assert!((s1[0].2 - 1.5).abs() < 1e-2);

        // Merged limits contain each stitched page's ACTIVE curve only (not ID A's old reference)
        let lcurves = payload["limits"]["curves"].as_array().unwrap();
        assert_eq!(lcurves.len(), 2);
        assert_eq!(payload["limits"]["active_id"], "current");
        assert_eq!(lcurves[0]["id"], "current");
        assert_eq!(lcurves[0]["color"], "#1F2937");
        assert_eq!(lcurves[1]["color"], "#0072B2");
        assert!(
            lcurves[1]["models"]["TSlepSlep"]["n_excluded"].as_u64().unwrap()
                > lcurves[0]["models"]["TSlepSlep"]["n_excluded"].as_u64().unwrap()
        );
        assert!(!lcurves[0]["models"]["TSlepSlep"]["contours"].as_array().unwrap().is_empty());
        assert!(!lcurves[1]["models"]["TSlepSlep"]["contours"].as_array().unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
