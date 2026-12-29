//! Post-fit z-score histograms: top-level `TH1` histograms in a ROOT file (e.g. `Analysis.root`), read
//! without ROOT, preserving the stored statistics (`fTsumw`, `fTsumw2`, `fTsumwx`, `fTsumwx2`) so mean and standard
//! deviation match `TH1::GetMean` / `GetStdDev`, along with the axis attributes the figure inherits.

use std::path::{Path, PathBuf};

use hep_root::{Histogram1D, LocalFile, RootFile};

use crate::files;

/// An axis's drawing attributes (`TAttAxis`) and range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    pub ndivisions: i32,
    pub label_font: i16,
    pub label_offset: f64,
    pub label_size: f64,
    pub tick_length: f64,
    pub title_offset: f64,
    pub title_size: f64,
    pub title_font: i16,
    pub bins: usize,
    pub min: f64,
    pub max: f64,
}

/// One histogram as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Histogram {
    pub name: String,
    pub title: String,
    pub xaxis: Axis,
    pub yaxis: Axis,
    /// `fXaxis.fXbins`: variable bin edges, empty for fixed-width bins.
    pub edges: Vec<f64>,
    pub entries: f64,
    pub tsumw: f64,
    pub tsumw2: f64,
    pub tsumwx: f64,
    pub tsumwx2: f64,
    /// `fNcells` contents: underflow, the bins, overflow.
    pub contents: Vec<f64>,
    /// `fSumw2` per cell, empty when not kept.
    pub sumw2: Vec<f64>,
}

impl Histogram {
    pub fn bins(&self) -> usize {
        self.xaxis.bins
    }

    /// Returns `(low, high)` edges for 1-based bin `i` when variable bin edges are present.
    fn listed_edges(&self, i: usize) -> Option<(f64, f64)> {
        let is_listed = !self.edges.is_empty() && (1..=self.bins()).contains(&i);
        is_listed.then(|| (self.edges[i - 1], self.edges[i]))
    }

    /// Uniform bin width `(max - min) / nbins`.
    fn equal_width(&self) -> f64 {
        (self.xaxis.max - self.xaxis.min) / self.xaxis.bins as f64
    }

    /// `TAxis::GetBinLowEdge` (any bin; outside 1..=bins the fixed-width formula, as ROOT computes it).
    pub fn low_edge(&self, i: usize) -> f64 {
        match self.listed_edges(i) {
            Some((low, _)) => low,
            None => self.xaxis.min + (i as f64 - 1.0) * self.equal_width(),
        }
    }

    /// `TAxis::GetBinWidth`.
    pub fn width(&self, i: usize) -> f64 {
        match self.listed_edges(i.max(1).min(self.bins())) {
            Some((low, high)) => high - low,
            None => self.equal_width(),
        }
    }

    /// `TAxis::GetBinCenter`.
    pub fn center(&self, i: usize) -> f64 {
        match self.listed_edges(i) {
            Some((low, high)) => 0.5 * (low + high),
            None => self.low_edge(i) + 0.5 * self.equal_width(),
        }
    }

    pub fn content(&self, i: usize) -> f64 {
        self.contents[i]
    }

    /// `TH1::GetBinError` (default: sqrt of sum of squared weights, else of |content|).
    pub fn error(&self, i: usize) -> f64 {
        if self.sumw2.is_empty() {
            self.contents[i].abs().sqrt()
        } else {
            self.sumw2[i].sqrt()
        }
    }

    /// `TH1::Integral()`: the bins' sum, without underflow and overflow.
    pub fn integral(&self) -> f64 {
        self.contents[1..=self.bins()].iter().sum()
    }

    /// `TH1::GetStats` without a range: the stored sums, recomputed from the bins only when `fTsumw` is 0 with
    /// entries.
    fn stats(&self) -> [f64; 4] {
        if !(self.tsumw == 0.0 && self.entries > 0.0) {
            return [self.tsumw, self.tsumw2, self.tsumwx, self.tsumwx2];
        }
        let mut sums = [0.0; 4];
        for i in 1..=self.bins() {
            let (w, x) = (self.contents[i], self.center(i));
            sums[0] += w;
            sums[1] += self.sumw2.get(i).copied().unwrap_or(w.abs());
            sums[2] += w * x;
            sums[3] += w * x * x;
        }
        sums
    }

    /// `TH1::GetMean()`.
    pub fn mean(&self) -> f64 {
        match self.stats() {
            [0.0, ..] => 0.0,
            [w, _, wx, _] => wx / w,
        }
    }

    /// `TH1::GetStdDev()`.
    pub fn std_dev(&self) -> f64 {
        match self.stats() {
            [0.0, ..] => 0.0,
            [w, _, wx, wx2] => (wx2 / w - (wx / w) * (wx / w)).max(0.0).sqrt(),
        }
    }

    /// `TH1::GetEffectiveEntries()`.
    pub fn effective_entries(&self) -> f64 {
        match self.stats() {
            [_, 0.0, ..] => 0.0,
            [w, w2, ..] => w * w / w2,
        }
    }

    /// `TH1::GetMeanError()`: the standard deviation over sqrt(effective entries).
    pub fn mean_error(&self) -> f64 {
        self.std_dev_over_root(self.effective_entries())
    }

    /// `TH1::GetStdDevError()`: sqrt(variance / (2 effective entries)) for a non-weighted estimate.
    pub fn std_dev_error(&self) -> f64 {
        self.std_dev_over_root(2.0 * self.effective_entries())
    }

    fn std_dev_over_root(&self, n: f64) -> f64 {
        if n > 0.0 {
            self.std_dev() / n.sqrt()
        } else {
            0.0
        }
    }

    /// `TH1::GetMaximum()` over all bins (no range).
    pub fn maximum(&self) -> f64 {
        self.contents[1..=self.bins()]
            .iter()
            .copied()
            .fold(-f64::MAX, f64::max)
    }
}

/// What the figure uses of an axis hep-root read.
fn axis(a: &hep_root::Axis) -> Axis {
    let t = &a.attributes;
    Axis {
        ndivisions: t.ndivisions,
        label_font: t.label_font,
        label_offset: t.label_offset.into(),
        label_size: t.label_size.into(),
        tick_length: t.tick_length.into(),
        title_offset: t.title_offset.into(),
        title_size: t.title_size.into(),
        title_font: t.title_font,
        bins: a.bins,
        min: a.min,
        max: a.max,
    }
}

impl From<Histogram1D> for Histogram {
    /// The histogram as hep-root read it, with the axis attributes the figure inherits.
    fn from(h: Histogram1D) -> Self {
        Histogram {
            xaxis: axis(&h.x_axis),
            yaxis: axis(&h.y_axis),
            name: h.name,
            title: h.title,
            edges: h.edges,
            entries: h.entries,
            tsumw: h.tsumw,
            tsumw2: h.tsumw2,
            tsumwx: h.tsumwx,
            tsumwx2: h.tsumwx2,
            contents: h.contents,
            sumw2: h.sumw2,
        }
    }
}

/// Parse a one-dimensional histogram object (`RootFile::read_object` bytes) of the classes hep-root reads: `TH1F`,
/// `TH1D`, `TH1I` and the other integer kinds.
pub fn parse(class: &str, object: &[u8], origin: u64) -> hep_root::Result<Histogram> {
    hep_root::histogram::parse_histogram1d(class, object, origin).map(Histogram::from)
}

/// Every one-dimensional histogram at the top of the file, in key order (latest cycle of each name).
pub fn load(path: &Path) -> Result<Vec<Histogram>, String> {
    let in_file = |e: hep_root::Error| files::in_file(path, e);
    let file = RootFile::open(LocalFile::open(path).map_err(in_file)?).map_err(in_file)?;
    let latest = hep_root::file::latest_cycles(file.keys());
    let is_wanted = |key: &&hep_root::file::Key| {
        matches!(key.class_name.as_str(), "TH1F" | "TH1D" | "TH1I")
            && latest.iter().any(|l| std::ptr::eq(*l, *key))
    };
    let read = |key: &hep_root::file::Key| {
        let histogram = file.histogram(key).map(Histogram::from);
        histogram.map_err(|e| files::in_file(path, format!("{}: {e}", key.name)))
    };
    let wanted = file.keys().iter().filter(is_wanted);
    let histograms = wanted.map(read).collect::<Result<Vec<_>, _>>()?;
    if histograms.is_empty() {
        let nothing = "no TH1F/TH1D/TH1I histograms at the top of the file";
        return Err(files::in_file(path, nothing));
    }
    Ok(histograms)
}

/// The `Analysis.root` behind an input: the file, `DIR/Analysis.root`, or a run directory's
/// `datacards/*/Analysis.root` (one per signal point, in name order).
pub fn resolve(input: &Path) -> Result<Vec<PathBuf>, String> {
    files::find_per_point(input, "Analysis.root")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hist(contents: Vec<f64>) -> Histogram {
        let n = contents.len() - 2;
        let a = Axis {
            ndivisions: 510,
            label_font: 42,
            label_offset: 0.005,
            label_size: 0.035,
            tick_length: 0.03,
            title_offset: 1.0,
            title_size: 0.035,
            title_font: 42,
            bins: n,
            min: 0.0,
            max: n as f64,
        };
        Histogram {
            name: "h".into(),
            title: String::new(),
            xaxis: a,
            yaxis: a,
            edges: vec![],
            entries: 0.0,
            tsumw: 0.0,
            tsumw2: 0.0,
            tsumwx: 0.0,
            tsumwx2: 0.0,
            contents,
            sumw2: vec![],
        }
    }

    #[test]
    fn stats_from_bins_when_none_stored() {
        // bins at 0.5 and 1.5 with 1 and 3 entries: mean 1.25, variance 0.1875
        let mut h = hist(vec![0.0, 1.0, 3.0, 0.0]);
        h.entries = 4.0;
        assert!((h.mean() - 1.25).abs() < 1e-12);
        assert!((h.std_dev() - 0.1875f64.sqrt()).abs() < 1e-12);
        assert!((h.mean_error() - h.std_dev() / 2.0).abs() < 1e-12);
        assert!((h.std_dev_error() - h.std_dev() / 8f64.sqrt()).abs() < 1e-12);
        assert_eq!(h.integral(), 4.0);
    }
}
