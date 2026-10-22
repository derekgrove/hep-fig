//! Figure styles. A style decides everything about the look: channel order, layout, fonts, colours, labels.
//!
//! The data side (inputs, groups, merging) is shared; a style only turns a [`StackFigure`] into a drawing. To drop
//! a style, delete its directory and its line in [`by_name`].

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
