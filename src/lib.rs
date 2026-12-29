//! hep-fig: publication figures for HEP fits, without ROOT.
//!
//! The pieces, in the order a figure is made:
//! - [`shapes`]: per-channel yields of a fit, read from a Combine `fitDiagnostics.root` ([`input::fitdiag`]),
//!   combine-fit's `diagnostics.json` ([`input::combine_fit`]), or—with the `uhi` feature—UHI JSON/ZIP/RNTuple
//!   histograms ([`input::uhi`]);
//! - [`groups`]: which channels make one figure and which processes are drawn together (FDpattern YAML or TOML);
//! - [`stack`]: the histograms of one stack figure;
//! - [`significance`]: expected significances per signal (text, combine-fit / multi-set JSON, or Markdown tables);
//! - [`cutflow`]: per-bin, per-process yields (`flattened.json` / `yields.json` layout) and the 2D yield tables made from them;
//! - [`impacts`]: nuisance impacts and pulls (combineTool's `impacts.json`);
//! - [`limits`]: upper limits per mass point (CollectLimits JSON, combine-fit's limits JSON);
//! - [`zscore`]: post-fit z-score histograms (`Analysis.root`);
//! - [`plots`]: standardized analysis-agnostic JSON-driven plots (`brazil`, `nll`, `matrix`, `overlay`, `forest`,
//!   `gof`, `eff`, `roc`) plus machine-readable [`plots::schema`] definitions;
//! - [`yields_report`]: finished studies as one offline HTML page, or one of them as a static 3D figure;
//! - [`stats`]: the special functions behind Z_bi and Clopper-Pearson intervals;
//! - [`styles`]: the look (`ku`: multi-pad CMS/KU figure suite including [`styles::ku::yield_tables`] and
//!   [`styles::ku::points`], plus `combine`: Combine's `plotImpacts.py` layout);
//! - [`render`]: the drawing engine (SVG saved as PDF, PNG or SVG; embedded fonts; ROOT-style text).
#![forbid(unsafe_code)]

pub mod cli;
pub(crate) mod cmd;
pub mod cutflow;
mod files;
pub mod groups;
pub mod impacts;
pub mod input;
mod json;
pub mod limits;
pub mod plots;
#[cfg(feature = "python")]
mod python;
pub mod render;
pub mod scene;
pub mod shapes;
pub mod significance;
pub mod stack;
pub mod stats;
pub mod styles;
pub mod yields_report;
pub mod zscore;
