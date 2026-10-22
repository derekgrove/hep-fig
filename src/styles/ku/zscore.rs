//! CascadesCombine's `macro/PlotZscore.C`.

use super::Ku;
use crate::styles::Figure;

pub(super) fn draw(_ku: &Ku, _histogram: &crate::zscore::Histogram) -> Result<Vec<Figure>, String> {
    Err("zscore: not written yet".into())
}
