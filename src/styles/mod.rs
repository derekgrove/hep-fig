//! Figure styles. A style decides everything about the look: channel order, layout, fonts, colours, labels.
//!
//! The data side (inputs, groups, merging) is shared; a style only turns a [`StackFigure`] into a drawing. To drop
//! a style, delete its directory and its line in [`by_name`].
//!
//! Figures: stack plots ([`Style::stack`]), expected significances ([`Style::significance`]) and 2D yield tables
//! ([`Style::cutflow2d`]).

use std::path::{Path, PathBuf};

use crate::groups::Pattern;
use crate::render::Canvas;
use crate::stack::StackData;

pub mod ku;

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
    fn order_channels(&self, channels: &mut [String]);

    /// Draw a stack figure.
    fn stack(&self, figure: &StackFigure) -> Result<Canvas, String>;

    /// Where a stack figure goes under an output directory (relative path with extension `ext`).
    fn stack_path(&self, group: &str, fit: &str, ext: &str) -> PathBuf;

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

    /// Use this table of process labels and colours on top of the style's own.
    fn add_processes(&mut self, _path: &Path) -> Result<(), String> {
        Err("this style has no process table".into())
    }
}

/// The style names `--style` accepts.
pub const NAMES: &[&str] = &["ku"];

pub fn by_name(name: &str) -> Result<Box<dyn Style>, String> {
    match name.to_ascii_lowercase().as_str() {
        "ku" | "cascadescombine" => Ok(Box::new(ku::Ku::new())),
        other => Err(format!("unknown style '{other}' (available: {})", NAMES.join(", "))),
    }
}
