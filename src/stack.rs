//! The histograms of one stack figure: per-channel yields of each (merged) process and the data.
//!
//! Built the way CascadesCombine's PlotFitDiagnostics builds them (PlottingHelpers.h `LoadAndCombineBinHists`,
//! `ApplyMergingRules`): processes below 1e-7 in a channel and Combine's `total*` entries are left out, a name
//! with `SMS` or `Cascade` is signal, merged processes add their yields and their errors in quadrature, and a
//! process missing from a channel counts zero there. The data error is the mean of the Garwood errors.

use std::collections::{BTreeMap, HashSet};

use crate::groups::Pattern;
use crate::shapes::Fit;

/// One histogram over the figure's channels.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub name: String,
    pub values: Vec<f64>,
    pub errors: Vec<f64>,
}

impl Series {
    fn zeros(name: &str, n: usize) -> Series {
        Series { name: name.into(), values: vec![0.0; n], errors: vec![0.0; n] }
    }

    pub fn integral(&self) -> f64 {
        self.values.iter().sum()
    }
}

/// Everything one stack figure shows.
#[derive(Debug, Clone, PartialEq)]
pub struct StackData {
    /// The channels, left to right.
    pub channels: Vec<String>,
    /// Backgrounds after merging, by name.
    pub backgrounds: Vec<Series>,
    pub signals: Vec<Series>,
    pub data: Option<Series>,
}

/// A yield below this is no yield: the framework leaves such a process out of a channel's stack.
pub const ABSENT: f64 = 1e-7;

/// Is this process a signal (CascadesCombine's rule)?
pub fn is_signal(name: &str) -> bool {
    name.contains("SMS") || name.contains("Cascade")
}

/// Collect the channels' yields from `fit` and merge the backgrounds by `merges`.
pub fn build(fit: &Fit, channels: &[String], merges: &[Pattern]) -> StackData {
    let channels: Vec<String> = channels.iter().filter(|c| fit.channels.contains_key(*c)).cloned().collect();
    let n = channels.len();
    let mut bkg: BTreeMap<String, Series> = BTreeMap::new();
    let mut sig: BTreeMap<String, Series> = BTreeMap::new();
    let mut data: Option<Series> = None;
    for (i, c) in channels.iter().enumerate() {
        let ch = &fit.channels[c];
        if let Some(d) = ch.data {
            let s = data.get_or_insert_with(|| Series::zeros("data", n));
            s.values[i] = d.value;
            s.errors[i] = 0.5 * (d.err_lo + d.err_hi);
        }
        for p in &ch.processes {
            if p.value < ABSENT || p.name.contains("total") {
                continue;
            }
            let target = if is_signal(&p.name) { &mut sig } else { &mut bkg };
            let s = target.entry(p.name.clone()).or_insert_with(|| Series::zeros(&p.name, n));
            s.values[i] = p.value;
            s.errors[i] = p.error;
        }
    }
    let mut merged: BTreeMap<String, Series> = BTreeMap::new();
    let mut used: HashSet<String> = HashSet::new();
    for rule in merges {
        let names: Vec<String> = bkg.keys().filter(|k| !used.contains(*k) && rule.takes_process(k)).cloned().collect();
        if names.is_empty() {
            continue;
        }
        let mut s = Series::zeros(&rule.name, n);
        for name in &names {
            let p = &bkg[name];
            for i in 0..n {
                s.values[i] += p.values[i];
                s.errors[i] = s.errors[i].hypot(p.errors[i]);
            }
        }
        merged.insert(rule.name.clone(), s);
        used.extend(names);
    }
    for (k, s) in bkg {
        if !used.contains(&k) {
            merged.insert(k, s);
        }
    }
    StackData { channels, backgrounds: merged.into_values().collect(), signals: sig.into_values().collect(), data }
}
