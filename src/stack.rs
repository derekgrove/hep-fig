//! The histograms of one stack figure: per-channel yields of each (merged) process, the data, and (when present in
//! the input) the correlated total background.
//!
//! Empty / placeholder entries whose yield and error are both below 1e-7 in magnitude are left out; negative-yield
//! and error-bearing components are kept so both SM total and Bkg unc. stay exact. Combine's `total_background` is
//! preserved directly (carrying correlated pre-fit/post-fit uncertainties and Barlow-Beeston shifts), while other
//! `total*` summary entries are excluded from individual stack layers. Processes matching `--signal` wildcard patterns
//! (or the default generic signal naming rules: `sig`, `sig_*`, `*_sig`, or containing `signal`) are classified as
//! signals. Merged processes add their yields and their errors in quadrature, and exact asymmetric Garwood data errors
//! are preserved alongside the symmetric average.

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
        Series {
            name: name.into(),
            values: vec![0.0; n],
            errors: vec![0.0; n],
        }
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
    /// Asymmetric data errors `(lower, upper)` (68% Garwood intervals), when supplied by the input.
    /// When `None`, figures fall back to symmetric `data.errors`.
    pub data_errors: Option<(Vec<f64>, Vec<f64>)>,
    /// Provided total background (`total_background` from Combine or combine-fit), carrying correlated
    /// uncertainties and Barlow-Beeston shifts when present in the input.
    pub total_background: Option<Series>,
}

/// A yield and uncertainty both below this in magnitude count as absent (Combine's empty-bin template floor is ~1e-9).
pub const ABSENT: f64 = 1e-7;

/// Is this process a signal under the default naming rules (`sig`, `sig_*`, `sig-*`, `*_sig`, `*_sig_*`, or
/// containing `signal`, case-insensitive)?
pub fn is_signal(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "sig"
        || lower == "signal"
        || lower.starts_with("sig_")
        || lower.starts_with("sig-")
        || lower.ends_with("_sig")
        || lower.ends_with("-sig")
        || lower.contains("_sig_")
        || lower.contains("-sig-")
        || lower.contains("signal")
}

/// Is this process a signal given optional user wildcard patterns (`--signal`)?
/// When `patterns` is empty, falls back to [`is_signal`].
pub fn is_signal_with(name: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        is_signal(name)
    } else {
        patterns.iter().any(|p| crate::groups::wildcard(p, name))
    }
}

/// Is this one of Combine's summary histograms (`total`, `total_background`, `total_signal`, `total_*`)?
fn is_total_summary(name: &str) -> bool {
    matches!(name, "total" | "total_background" | "total_signal") || name.starts_with("total_")
}

/// Collect the channels' yields from `fit` and merge the backgrounds by `merges`.
pub fn build(fit: &Fit, channels: &[String], merges: &[Pattern]) -> StackData {
    build_with_signals(fit, channels, merges, &[])
}

/// Collect the channels' yields from `fit`, classifying signals with `signals` (wildcard patterns, or [`is_signal`]
/// when empty) and merging backgrounds by `merges`.
pub fn build_with_signals(
    fit: &Fit,
    channels: &[String],
    merges: &[Pattern],
    signals: &[String],
) -> StackData {
    let channels: Vec<String> = channels
        .iter()
        .filter(|c| fit.channels.contains_key(*c))
        .cloned()
        .collect();
    let n = channels.len();
    let mut bkg: BTreeMap<String, Series> = BTreeMap::new();
    let mut sig: BTreeMap<String, Series> = BTreeMap::new();
    let mut data: Option<Series> = None;
    let mut data_err_lo: Option<Vec<f64>> = None;
    let mut data_err_hi: Option<Vec<f64>> = None;
    let mut total_bkg: Option<Series> = None;
    let mut has_total_bkg = vec![false; n];
    for (i, c) in channels.iter().enumerate() {
        let ch = &fit.channels[c];
        if let Some(d) = ch.data {
            let s = data.get_or_insert_with(|| Series::zeros("data", n));
            s.values[i] = d.value;
            s.errors[i] = 0.5 * (d.err_lo + d.err_hi);
            data_err_lo.get_or_insert_with(|| vec![0.0; n])[i] = d.err_lo;
            data_err_hi.get_or_insert_with(|| vec![0.0; n])[i] = d.err_hi;
        }
        for p in &ch.processes {
            if p.name == "total_background" {
                if p.value.is_finite() && p.error.is_finite() {
                    let tb = total_bkg.get_or_insert_with(|| Series::zeros("total_background", n));
                    tb.values[i] = p.value;
                    tb.errors[i] = p.error.abs();
                    has_total_bkg[i] = true;
                }
                continue;
            }
            if is_total_summary(&p.name) {
                continue;
            }
            // Keep negative-yield components and zero-yield components with nonzero uncertainty;
            // skip only genuinely absent / empty template placeholders.
            if p.value.abs() < ABSENT && p.error.abs() < ABSENT {
                continue;
            }
            let target = if is_signal_with(&p.name, signals) {
                &mut sig
            } else {
                &mut bkg
            };
            let s = target
                .entry(p.name.clone())
                .or_insert_with(|| Series::zeros(&p.name, n));
            s.values[i] = p.value;
            s.errors[i] = p.error;
        }
    }
    // If some channels provided `total_background` and others did not, backfill the missing channels
    // from the unfloored sum and quadrature error of the individual backgrounds.
    if let Some(tb) = total_bkg.as_mut() {
        for (i, has) in has_total_bkg.iter().enumerate() {
            if !has {
                tb.values[i] = bkg
                    .values()
                    .map(|s| s.values[i])
                    .filter(|v| v.is_finite())
                    .sum();
                tb.errors[i] = bkg
                    .values()
                    .map(|s| s.errors[i])
                    .filter(|e| e.is_finite())
                    .map(|e| e * e)
                    .sum::<f64>()
                    .sqrt();
            }
        }
    }
    let mut merged: BTreeMap<String, Series> = BTreeMap::new();
    let mut used: HashSet<String> = HashSet::new();
    for rule in merges {
        let names: Vec<String> = bkg
            .keys()
            .filter(|k| !used.contains(*k) && rule.takes_process(k))
            .cloned()
            .collect();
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
    let data_errors = data_err_lo.zip(data_err_hi);
    StackData {
        channels,
        backgrounds: merged.into_values().collect(),
        signals: sig.into_values().collect(),
        data,
        data_errors,
        total_background: total_bkg,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::shapes::{Channel, Data, Yield};

    fn ch(procs: &[(&str, f64, f64)], data: Option<(f64, f64, f64)>) -> Channel {
        Channel {
            processes: procs
                .iter()
                .map(|&(n, v, e)| Yield {
                    name: n.into(),
                    value: v,
                    error: e,
                })
                .collect(),
            data: data.map(|(value, err_lo, err_hi)| Data {
                value,
                err_lo,
                err_hi,
            }),
        }
    }

    #[test]
    fn keeps_negative_and_error_bearing_backgrounds_and_total_background() {
        let mut channels = HashMap::new();
        channels.insert(
            "b1".to_string(),
            ch(
                &[
                    ("top", 10.0, 1.0),
                    ("fakes", -0.7, 0.35),
                    ("cancelled", 0.0, 0.2),
                    ("empty_floor", 1e-9, 1e-11),
                    ("total_background", 9.3, 0.85),
                    ("total_signal", 1.2, 0.1),
                    ("total", 10.5, 0.86),
                    ("signal_m300_m250", 1.2, 0.1),
                ],
                Some((9.0, 2.94, 4.11)),
            ),
        );
        channels.insert(
            "b2".to_string(),
            ch(
                &[
                    ("top", 4.0, 0.6),
                    ("fakes", 1.0, 0.3),
                    // intentionally omit total_background here to verify per-channel backfill
                ],
                Some((5.0, 2.16, 3.38)),
            ),
        );
        let fit = Fit { channels };
        let order = vec!["b1".to_string(), "b2".to_string()];
        let stack = build(&fit, &order, &[]);

        let by_name = |name: &str| stack.backgrounds.iter().find(|s| s.name == name);
        // Negative-yield and zero-yield-with-error backgrounds are preserved; 1e-9 placeholder is skipped.
        assert_eq!(by_name("fakes").unwrap().values, [-0.7, 1.0]);
        assert_eq!(by_name("fakes").unwrap().errors, [0.35, 0.3]);
        assert_eq!(by_name("cancelled").unwrap().values, [0.0, 0.0]);
        assert_eq!(by_name("cancelled").unwrap().errors, [0.2, 0.0]);
        assert!(by_name("empty_floor").is_none());
        assert!(by_name("total_background").is_none());
        assert!(by_name("total").is_none());

        // Correlated `total_background` is preserved for b1 and backfilled cleanly for b2.
        let tb = stack.total_background.as_ref().unwrap();
        assert!((tb.values[0] - 9.3).abs() < 1e-12);
        assert!((tb.errors[0] - 0.85).abs() < 1e-12);
        assert!((tb.values[1] - 5.0).abs() < 1e-12);
        assert!((tb.errors[1] - 0.6_f64.hypot(0.3)).abs() < 1e-12);

        // Exact asymmetric Garwood data errors are preserved.
        let (lo, hi) = stack.data_errors.as_ref().unwrap();
        assert_eq!(lo, &[2.94, 2.16]);
        assert_eq!(hi, &[4.11, 3.38]);
    }
}
