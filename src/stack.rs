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

use std::collections::BTreeMap;

use crate::groups::{merge_processes, wildcard, Pattern};
use crate::shapes::{Channel, Data, Fit};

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
    let name = name.to_ascii_lowercase();
    let has_word = |separator: char| name.split(separator).any(|word| word == "sig");
    name.contains("signal") || has_word('_') || has_word('-')
}

/// Is this process a signal given optional user wildcard patterns (`--signal`)?
/// When `patterns` is empty, falls back to [`is_signal`].
pub fn is_signal_with(name: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        is_signal(name)
    } else {
        patterns.iter().any(|p| wildcard(p, name))
    }
}

/// Is this one of Combine's summary histograms (`total`, `total_background`, `total_signal`, `total_*`)?
fn is_total_summary(name: &str) -> bool {
    name == "total" || name.starts_with("total_")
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
    let known = channels.iter().filter(|c| fit.channels.contains_key(*c));
    let channels: Vec<String> = known.cloned().collect();
    let found: Vec<&Channel> = channels.iter().map(|c| &fit.channels[c]).collect();
    let n = channels.len();

    let (mut backgrounds, mut signal_layers) = (BTreeMap::new(), BTreeMap::new());
    for (i, channel) in found.iter().enumerate() {
        for p in &channel.processes {
            // Keep negative yields as well as zero yields that carry an uncertainty.
            let is_absent = p.value.abs() < ABSENT && p.error.abs() < ABSENT;
            if is_absent || is_total_summary(&p.name) {
                continue;
            }
            let layers = if is_signal_with(&p.name, signals) {
                &mut signal_layers
            } else {
                &mut backgrounds
            };
            let layer = layers
                .entry(p.name.clone())
                .or_insert_with(|| Series::zeros(&p.name, n));
            layer.values[i] = p.value;
            layer.errors[i] = p.error;
        }
    }

    let has_data = found.iter().any(|channel| channel.data.is_some());
    let none = Data {
        value: 0.0,
        err_lo: 0.0,
        err_hi: 0.0,
    };
    let counts: Vec<Data> = found.iter().map(|c| c.data.unwrap_or(none)).collect();
    let data = has_data.then(|| Series {
        name: "data".into(),
        values: counts.iter().map(|d| d.value).collect(),
        errors: counts.iter().map(|d| 0.5 * (d.err_lo + d.err_hi)).collect(),
    });
    let data_errors = has_data.then(|| counts.iter().map(|d| (d.err_lo, d.err_hi)).unzip());

    StackData {
        total_background: total_background(&found, &backgrounds),
        channels,
        backgrounds: merge_processes(backgrounds, merges, |name, parts| {
            let mut sum = Series::zeros(name, n);
            for part in parts {
                for i in 0..n {
                    sum.values[i] += part.values[i];
                    sum.errors[i] = sum.errors[i].hypot(part.errors[i]);
                }
            }
            sum
        })
        .into_values()
        .collect(),
        signals: signal_layers.into_values().collect(),
        data,
        data_errors,
    }
}

/// Returns the input `total_background` series if provided by any channel, backfilling channels
/// that omit it from the sum and quadrature errors of their individual backgrounds.
fn total_background(
    channels: &[&Channel],
    backgrounds: &BTreeMap<String, Series>,
) -> Option<Series> {
    let given = |channel: &&Channel| {
        let mut processes = channel.processes.iter().rev();
        processes
            .find(|p| p.name == "total_background" && p.value.is_finite() && p.error.is_finite())
            .map(|p| (p.value, p.error.abs()))
    };
    let given: Vec<Option<(f64, f64)>> = channels.iter().map(given).collect();
    if given.iter().all(Option::is_none) {
        return None;
    }
    let sum = |i: usize| {
        let values = backgrounds.values().map(|layer| layer.values[i]);
        let errors = backgrounds.values().map(|layer| layer.errors[i]);
        let variance: f64 = errors.filter(|e| e.is_finite()).map(|e| e * e).sum();
        (values.filter(|v| v.is_finite()).sum(), variance.sqrt())
    };
    let totals = given.into_iter().enumerate();
    let (values, errors) = totals
        .map(|(i, total)| total.unwrap_or_else(|| sum(i)))
        .unzip();
    Some(Series {
        name: "total_background".into(),
        values,
        errors,
    })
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
