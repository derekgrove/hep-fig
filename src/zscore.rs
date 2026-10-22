//! Post-fit z-score histograms (`Analysis.root` from CascadesCombine's Zscore.x).

/// One z-score histogram.
#[derive(Debug, Clone, PartialEq)]
pub struct Histogram {
    pub name: String,
}
