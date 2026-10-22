//! hepfig: publication figures for HEP fits, without ROOT.
//!
//! The pieces, in the order a figure is made:
//! - [`shapes`]: per-channel yields of a fit, read from a Combine `fitDiagnostics.root` ([`input::fitdiag`]) or
//!   cardfit's `diagnostics.json` ([`input::cardfit`]);
//! - [`groups`]: which channels make one figure and which processes are drawn together (FDpattern YAML or TOML);
//! - [`stack`]: the histograms of one stack figure;
//! - [`styles`]: the look (`ku`: CascadesCombine's PlotFitDiagnostics stack plots);
//! - [`render`]: the drawing engine (SVG saved as PDF, PNG or SVG; embedded fonts; ROOT-style text).

pub mod groups;
pub mod input;
pub mod render;
pub mod shapes;
pub mod stack;
pub mod styles;
