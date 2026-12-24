//! The yields report: one or more finished runs as a single offline HTML page (yield table, 3D and 2D views, in-bin
//! distributions, optional exclusion contour), or as a static 3D figure.
//!
//! The way of a run through this module:
//! 1. [`contract`] reads a run folder (`yields.json`, optional `hists.json` and `limits.json`) and refuses anything unclear;
//! 2. [`stack`] refuses runs that cannot be compared bin by bin;
//! 3. [`limits`] draws the r = 1 lines through the limit points;
//! 4. [`encode`] packs signal yields and histograms into small streams;
//! 5. [`page`] writes the HTML page, [`figure`] the static figure.
//!
//! `docs/yields_report.md` describes the input files and the page format.

pub mod contract;
pub mod encode;
pub mod figure;
pub mod limits;
pub mod page;
pub mod stack;
