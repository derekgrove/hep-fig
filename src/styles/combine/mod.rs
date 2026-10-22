//! Combine's own figures (HiggsAnalysis/CombinedLimit v10.3.1, drawn with ROOT 6.30): the impacts plot of
//! `plotImpacts.py`, which CascadesCombine's `launchImpacts.sh` makes. Removing this style means deleting this
//! directory and its lines in `src/styles/mod.rs`.

mod impacts;

use super::{Figure, ImpactsOptions, Style};

/// Combine's look.
pub struct Combine;

impl Style for Combine {
    fn impacts(&self, i: &crate::impacts::Impacts, options: &ImpactsOptions) -> Result<Vec<Figure>, String> {
        impacts::draw(i, options)
    }
}
