//! The Combine-style impacts figure (as CascadesCombine's `launchImpacts.sh` makes it with Combine's
//! `plotImpacts.py`): pages of parameters, each a row with its fit and pull on the left and its ±1σ impacts on the
//! POI on the right, and the rounded best-fit POI at the top right.
//!
//! To be rewritten from the behaviour brief `combine.md`; the parameter order, pulls and rounding are in
//! [`crate::impacts`].

use crate::impacts;
use crate::styles::{Figure, ImpactsOptions};

/// The impacts figure of one impacts file: one figure, one page per `per_page` parameters. Brief: combine.md, "The
/// impacts figure".
pub(super) fn draw(file: &impacts::Impacts, o: &ImpactsOptions) -> Result<Vec<Figure>, String> {
    let _ = (file, o);
    todo!("combine.md: The impacts figure")
}
