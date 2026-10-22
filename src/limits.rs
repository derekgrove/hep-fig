//! Cross-section upper limits per signal mass point (CollectLimits JSON, cardfit's `limits --json`).

/// The limits of one input file.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    pub name: String,
}
