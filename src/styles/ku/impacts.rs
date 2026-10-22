//! CascadesCombine's custom impacts figures: `macro/plotImpacts.py` as `macro/run_plotImpacts.py` runs it.

use super::Ku;
use crate::styles::{Figure, ImpactsOptions};

pub(super) fn draw(_ku: &Ku, _impacts: &crate::impacts::Impacts, _options: &ImpactsOptions) -> Result<Vec<Figure>, String> {
    Err("custom impacts: not written yet".into())
}
