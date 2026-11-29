//! hep-fig: publication figures for HEP fits, without ROOT.
//!
//! The pieces, in the order a figure is made:
//! - [`shapes`]: per-channel yields of a fit, read from a Combine `fitDiagnostics.root` ([`input::fitdiag`]) or
//!   combine-fit's `diagnostics.json` ([`input::combine_fit`]);
//! - [`groups`]: which channels make one figure and which processes are drawn together (FDpattern YAML or TOML);
//! - [`stack`]: the histograms of one stack figure;
//! - [`significance`]: expected significances per signal (CascadesCombine, combine-fit or cascades_yields files);
//! - [`cutflow`]: per-bin, per-process yields (`flattened.json` layout) and the 2D yield tables made from them;
//! - [`impacts`]: nuisance impacts and pulls (combineTool's `impacts.json`);
//! - [`limits`]: upper limits per mass point (CollectLimits JSON, combine-fit's limits JSON);
//! - [`zscore`]: post-fit z-score histograms (`Analysis.root`);
//! - [`stats`]: the special functions behind Z_bi;
//! - [`styles`]: the look (`ku`: CascadesCombine's figures, and cascades_yields' yield tables and significance points
//!   as library calls, [`styles::ku::yield_tables`] and [`styles::ku::points`]);
//! - [`render`]: the drawing engine (SVG saved as PDF, PNG or SVG; embedded fonts; ROOT-style text).

pub mod cutflow;
pub mod groups;
pub mod impacts;
pub mod input;
pub mod limits;
pub mod render;
pub mod shapes;
pub mod significance;
pub mod stack;
pub mod stats;
pub mod styles;
pub mod zscore;
