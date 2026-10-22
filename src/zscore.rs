//! Post-fit z-score histograms: the `TH1`s in CascadesCombine's `Analysis.root` (written by `Zscore.x`), read
//! without ROOT, with the statistics ROOT keeps beside the bins (`fTsumw`, `fTsumw2`, `fTsumwx`, `fTsumwx2`) so the
//! mean and standard deviation come out as `TH1::GetMean` / `GetStdDev` give them, and the axis attributes the
//! figure inherits.

use std::path::{Path, PathBuf};

use hep_root::cursor::Cursor;
use hep_root::{LocalFile, RootFile};

type R<T> = hep_root::Result<T>;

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

    /// `TAxis::GetBinLowEdge` (any bin; outside 1..=bins the fixed-width formula, as ROOT computes it).
    pub fn low_edge(&self, i: usize) -> f64 {
        if !self.edges.is_empty() && (1..=self.bins()).contains(&i) {
            return self.edges[i - 1];
        }
        let w = (self.xaxis.max - self.xaxis.min) / self.xaxis.bins as f64;
        self.xaxis.min + (i as f64 - 1.0) * w
    }

    /// `TAxis::GetBinWidth`.
    pub fn width(&self, i: usize) -> f64 {
        if !self.edges.is_empty() {
            let i = i.clamp(1, self.bins());
            return self.edges[i] - self.edges[i - 1];
        }
        (self.xaxis.max - self.xaxis.min) / self.xaxis.bins as f64
    }

    /// `TAxis::GetBinCenter`.
    pub fn center(&self, i: usize) -> f64 {
        if !self.edges.is_empty() && (1..=self.bins()).contains(&i) {
            return 0.5 * (self.edges[i - 1] + self.edges[i]);
        }
        let w = (self.xaxis.max - self.xaxis.min) / self.xaxis.bins as f64;
        self.xaxis.min + (i as f64 - 1.0) * w + 0.5 * w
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
        let mut s = [0.0; 4];
        for i in 1..=self.bins() {
            let (w, x) = (self.contents[i], self.center(i));
            s[0] += w;
            s[1] += if self.sumw2.is_empty() { w.abs() } else { self.sumw2[i] };
            s[2] += w * x;
            s[3] += w * x * x;
        }
        s
    }

    /// `TH1::GetMean()`.
    pub fn mean(&self) -> f64 {
        let s = self.stats();
        if s[0] == 0.0 {
            0.0
        } else {
            s[2] / s[0]
        }
    }

    /// `TH1::GetStdDev()`.
    pub fn std_dev(&self) -> f64 {
        let s = self.stats();
        if s[0] == 0.0 {
            return 0.0;
        }
        let m = s[2] / s[0];
        (s[3] / s[0] - m * m).max(0.0).sqrt()
    }

    /// `TH1::GetEffectiveEntries()`.
    pub fn effective_entries(&self) -> f64 {
        let s = self.stats();
        if s[1] == 0.0 {
            0.0
        } else {
            s[0] * s[0] / s[1]
        }
    }

    /// `TH1::GetMeanError()`: the standard deviation over sqrt(effective entries).
    pub fn mean_error(&self) -> f64 {
        let neff = self.effective_entries();
        if neff > 0.0 {
            self.std_dev() / neff.sqrt()
        } else {
            0.0
        }
    }

    /// `TH1::GetStdDevError()`: sqrt(variance / (2 effective entries)) for a non-weighted estimate.
    pub fn std_dev_error(&self) -> f64 {
        let neff = self.effective_entries();
        if neff > 0.0 {
            self.std_dev() / (2.0 * neff).sqrt()
        } else {
            0.0
        }
    }

    /// `TH1::GetMaximum()` over all bins (no range).
    pub fn maximum(&self) -> f64 {
        self.contents[1..=self.bins()].iter().copied().fold(-f64::MAX, f64::max)
    }
}

/// `TArrayD` as a member: a count then doubles.
fn array_f64(c: &mut Cursor) -> R<Vec<f64>> {
    let n = c.i32()?.max(0) as usize;
    (0..n).map(|_| c.f64()).collect()
}

/// `TAxis`: its attributes, bins, range and variable edges.
fn axis(c: &mut Cursor) -> R<(Axis, Vec<f64>)> {
    let header = c.version()?;
    c.tnamed()?;
    let att = c.version()?;
    let ndivisions = c.i32()?;
    let _axis_color = c.i16()?;
    let _label_color = c.i16()?;
    let label_font = c.i16()?;
    let label_offset = c.f32()? as f64;
    let label_size = c.f32()? as f64;
    let tick_length = c.f32()? as f64;
    let title_offset = c.f32()? as f64;
    let title_size = c.f32()? as f64;
    let _title_color = c.i16()?;
    let title_font = c.i16()?;
    if let Some(end) = att.end {
        c.seek(end)?;
    }
    let bins = c.i32()?.max(0) as usize;
    let min = c.f64()?;
    let max = c.f64()?;
    let edges = array_f64(c)?;
    if let Some(end) = header.end {
        c.seek(end)?;
    }
    let a = Axis { ndivisions, label_font, label_offset, label_size, tick_length, title_offset, title_size, title_font, bins, min, max };
    Ok((a, edges))
}

/// Parse a `TH1F` / `TH1D` / `TH1I` object (`RootFile::read_object` bytes).
pub fn parse(class: &str, object: &[u8], origin: u64) -> R<Histogram> {
    let mut c = Cursor::new(object, origin);
    c.version()?;
    let th1 = c.version()?;
    let th1_end = th1.end.ok_or_else(|| c.error("TH1 without a byte count"))?;
    let (name, title) = c.tnamed()?;
    c.skip_versioned("TAttLine")?;
    c.skip_versioned("TAttFill")?;
    c.skip_versioned("TAttMarker")?;
    let cells = c.i32()?;
    let (xaxis, edges) = axis(&mut c)?;
    let (yaxis, _) = axis(&mut c)?;
    c.skip_versioned("z axis")?;
    let _bar_offset = c.i16()?;
    let _bar_width = c.i16()?;
    let entries = c.f64()?;
    let tsumw = c.f64()?;
    let tsumw2 = c.f64()?;
    let tsumwx = c.f64()?;
    let tsumwx2 = c.f64()?;
    let _max = c.f64()?;
    let _min = c.f64()?;
    let _norm = c.f64()?;
    let _contour = array_f64(&mut c)?;
    let sumw2 = array_f64(&mut c)?;
    c.seek(th1_end)?;
    let n = c.i32()?;
    if n != cells || cells as usize != xaxis.bins + 2 {
        return Err(c.error(format!("{n} contents for {cells} cells and {} bins", xaxis.bins)));
    }
    let contents = match class {
        "TH1F" => (0..n).map(|_| c.f32().map(f64::from)).collect::<R<Vec<f64>>>()?,
        "TH1D" => (0..n).map(|_| c.f64()).collect::<R<Vec<f64>>>()?,
        "TH1I" => (0..n).map(|_| c.i32().map(f64::from)).collect::<R<Vec<f64>>>()?,
        other => return Err(c.error(format!("{other} is not a TH1F, TH1D or TH1I"))),
    };
    Ok(Histogram { name, title, xaxis, yaxis, edges, entries, tsumw, tsumw2, tsumwx, tsumwx2, contents, sumw2 })
}

/// Every one-dimensional histogram at the top of the file, in key order (latest cycle of each name), as
/// PlotZscore.C iterates them.
pub fn load(path: &Path) -> Result<Vec<Histogram>, String> {
    let e = |x: hep_root::Error| format!("{}: {x}", path.display());
    let file = RootFile::open(LocalFile::open(path).map_err(e)?).map_err(e)?;
    let latest = hep_root::file::latest_cycles(file.keys());
    let mut out = Vec::new();
    for k in file.keys() {
        if !matches!(k.class_name.as_str(), "TH1F" | "TH1D" | "TH1I") || !latest.iter().any(|l| std::ptr::eq(*l, k)) {
            continue;
        }
        let (obj, origin) = file.read_object(k).map_err(e)?;
        out.push(parse(&k.class_name, &obj, origin).map_err(|x| format!("{}: {}: {x}", path.display(), k.name))?);
    }
    if out.is_empty() {
        return Err(format!("{}: no TH1F/TH1D/TH1I histograms at the top of the file", path.display()));
    }
    Ok(out)
}

/// The `Analysis.root` behind an input: the file, `DIR/Analysis.root`, or a CascadesCombine run directory's
/// `datacards/*/Analysis.root` (one per mass point, in name order).
pub fn resolve(input: &Path) -> Result<Vec<PathBuf>, String> {
    if input.is_file() {
        return Ok(vec![input.to_path_buf()]);
    }
    if !input.exists() {
        return Err(format!("{}: no such file or directory", input.display()));
    }
    let direct = input.join("Analysis.root");
    if direct.is_file() {
        return Ok(vec![direct]);
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(input.join("datacards"))
        .map(|d| d.flatten().map(|e| e.path().join("Analysis.root")).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    found.sort();
    if found.is_empty() {
        return Err(format!("{}: found neither Analysis.root nor datacards/*/Analysis.root here", input.display()));
    }
    Ok(found)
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

    #[test]
    fn reads_the_reference_analysis_root() {
        // the 2026-10-07 reference run's Analysis.root, when it is on this machine
        let p = Path::new(env!("HOME")).join(
            "data/CascadesCombine_runs/run_Cascades_CRFit_Impacts_FD_234L_Run2_v430_October07_2026_1444/datacards/SMS_TChiWZ_Run2_SMS_50000_45000/Analysis.root",
        );
        if !p.is_file() {
            return;
        }
        let hs = load(&p).unwrap();
        assert_eq!(hs.len(), 27);
        let h = hs.iter().find(|h| h.name == "histz").unwrap();
        // PlotZscore's legend: mu = 0.022 +- 0.052, sigma = 1.112 +- 0.037
        assert_eq!(format!("{:.3} {:.3}", h.mean(), h.mean_error()), "0.022 0.052");
        assert_eq!(format!("{:.3} {:.3}", h.std_dev(), h.std_dev_error()), "1.112 0.037");
    }
}
