//! Figure styles. A style decides everything about the look: channel order, layout, fonts, colours, labels.
//!
//! The data side (inputs, groups, merging) is shared; a style only turns a [`StackFigure`] into a drawing. To drop
//! a style, delete its directory and its line in [`by_name`].
//!
//! Figures: stack plots ([`Style::stack`]), expected significances ([`Style::significance`]), 2D yield tables
//! ([`Style::cutflow2d`]), nuisance impacts ([`Style::impacts`]), limit scans ([`Style::limits`]) and z-score
//! distributions ([`Style::zscore`]).
//!
//! Styles: `ku` (CascadesCombine's own figures) and `combine` (Combine's `plotImpacts.py`).

use std::path::{Path, PathBuf};

use crate::groups::Pattern;
use crate::render::Canvas;
use crate::stack::StackData;

pub mod combine;
pub mod ku;

/// A figure of one or more pages and where it goes under an output directory (a relative path without extension).
pub struct Figure {
    pub name: PathBuf,
    pub pages: Vec<Canvas>,
}

/// One stack figure to draw.
pub struct StackFigure<'a> {
    /// The channel group this figure shows.
    pub group: &'a Pattern,
    /// Every group of the groups file (styles may look at neighbours, e.g. for labels).
    pub all_groups: &'a [Pattern],
    /// `prefit`, `fit_b` or `fit_s`.
    pub fit: &'a str,
    /// The yields, channels already in the style's order.
    pub stack: StackData,
}

pub trait Style {
    /// Put a group's channels in left-to-right order.
    fn order_channels(&self, _channels: &mut [String]) {}

    /// Draw a stack figure.
    fn stack(&self, _figure: &StackFigure) -> Result<Canvas, String> {
        Err("this style has no stack figure".into())
    }

    /// Where a stack figure goes under an output directory (relative path with extension `ext`).
    fn stack_path(&self, group: &str, fit: &str, ext: &str) -> PathBuf {
        PathBuf::from(group).join(format!("can_stack_shapes_{fit}_{group}.{ext}"))
    }

    /// Draw the expected-significance figure of one set of signals.
    fn significance(&self, _set: &crate::significance::Set) -> Result<Canvas, String> {
        Err("this style has no significance figure".into())
    }

    /// Where a significance figure goes under an output directory (`set` is empty for a single-figure input).
    fn significance_path(&self, set: &str, ext: &str) -> PathBuf {
        PathBuf::from(format!("Significance{}{set}.{ext}", if set.is_empty() { "" } else { "_" }))
    }

    /// Draw one 2D yield table; `lumi` is the luminosity (fb^-1) named in the colour-axis title.
    fn cutflow2d(&self, _table: &crate::cutflow::Table, _lumi: i64) -> Result<Canvas, String> {
        Err("this style has no cutflow2d figure".into())
    }

    /// Where a 2D yield table goes under an output directory.
    fn cutflow2d_path(&self, group: &str, mode: &str, ext: &str) -> PathBuf {
        PathBuf::from(format!("{group}_Cutflow2D_{mode}.{ext}"))
    }

    /// Draw the impacts figures of one impacts file.
    fn impacts(&self, _impacts: &crate::impacts::Impacts, _options: &ImpactsOptions) -> Result<Vec<Figure>, String> {
        Err("this style has no impacts figure".into())
    }

    /// Draw the limit figures of one set of limits.
    fn limits(&self, _limits: &crate::limits::Limits) -> Result<Vec<Figure>, String> {
        Err("this style has no limits figure".into())
    }

    /// Draw the z-score figure of one histogram.
    fn zscore(&self, _histogram: &crate::zscore::Histogram) -> Result<Vec<Figure>, String> {
        Err("this style has no zscore figure".into())
    }

    /// Use this table of process labels and colours on top of the style's own.
    fn add_processes(&mut self, _path: &Path) -> Result<(), String> {
        Err("this style has no process table".into())
    }
}

/// What an impacts figure is drawn from besides the impacts file (each style uses what it needs).
#[derive(Debug, Clone)]
pub struct ImpactsOptions {
    /// The POI to show (default: the file's first).
    pub poi: Option<String>,
    /// plotImpacts.py `--sort`.
    pub sort: crate::impacts::Sort,
    /// Parameters per page.
    pub per_page: usize,
    /// The text after "CMS".
    pub cms_label: String,
    /// Hide the fitted POI value.
    pub blind: bool,
    /// Impacts relative to the POI's uncertainty.
    pub relative: bool,
    /// Display names of parameters (plotImpacts.py `--translate`).
    pub translate: Vec<(String, String)>,
    /// The datacard (CascadesCombine's custom impacts: lnN values for absolute scale factors).
    pub datacard: Option<PathBuf>,
    /// CascadesCombine's custom impacts: every point a pull (`--no-absolute`).
    pub pulls: bool,
    /// CascadesCombine's custom impacts: only these groups (names; empty for all).
    pub groups: Vec<String>,
}

impl Default for ImpactsOptions {
    fn default() -> Self {
        ImpactsOptions {
            poi: None,
            sort: crate::impacts::Sort::Impact,
            per_page: 30,
            cms_label: "Internal".into(),
            blind: false,
            relative: false,
            translate: Vec::new(),
            datacard: None,
            pulls: false,
            groups: Vec::new(),
        }
    }
}

/// The style names `--style` accepts.
pub const NAMES: &[&str] = &["ku", "combine"];

pub fn by_name(name: &str) -> Result<Box<dyn Style>, String> {
    match name.to_ascii_lowercase().as_str() {
        "ku" | "cascadescombine" | "custom" => Ok(Box::new(ku::Ku::new())),
        "combine" => Ok(Box::new(combine::Combine)),
        other => Err(format!("unknown style '{other}' (available: {})", NAMES.join(", "))),
    }
}
