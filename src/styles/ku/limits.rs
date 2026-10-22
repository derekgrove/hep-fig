//! CascadesCombine's `macro/PlotLimitJSON.C` (can_MC and can_dM).

use super::Ku;
use crate::styles::Figure;

pub(super) fn draw(_ku: &Ku, _limits: &crate::limits::Limits) -> Result<Vec<Figure>, String> {
    Err("limits: not written yet".into())
}
