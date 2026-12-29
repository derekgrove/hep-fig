//! Bin edge validation, generation, and lookup helpers.

use serde_json::Value;

use crate::json::Fields;

/// Returns `true` if `edges` has at least two elements and is strictly increasing.
pub(crate) fn rising(edges: &[f64]) -> bool {
    edges.len() >= 2 && edges.windows(2).all(|w| w[0] < w[1])
}

/// Generates `n` equal-width (linear or logarithmic) bin edges spanning `[lo, hi]`.
/// `what` describes the binning context in invalid-range errors.
pub(crate) fn make_edges(
    lo: f64,
    hi: f64,
    n: usize,
    log: bool,
    what: &str,
) -> Result<Vec<f64>, String> {
    let n = n.max(1);
    if !lo.is_finite() || !hi.is_finite() || hi <= lo {
        return Err(format!("invalid {what} range [{lo}, {hi}]"));
    }
    if log && lo <= 0.0 {
        return Err("logarithmic bin edges require strictly positive lower bound".into());
    }
    let (a, b) = if log {
        (lo.log10(), hi.log10())
    } else {
        (lo, hi)
    };
    let edge = |i: usize| a + (b - a) * (i as f64 / n as f64);
    Ok((0..=n)
        .map(|i| if log { 10f64.powf(edge(i)) } else { edge(i) })
        .collect())
}

/// Returns bin midpoints for each adjacent pair in `edges`.
pub(crate) fn bin_centers(edges: &[f64]) -> Vec<f64> {
    edges.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect()
}

/// Finds the 0-based bin index for `value` (the upper edge belongs to the last bin).
/// When `clamp` is true, out-of-range values map to the first or last bin.
pub(crate) fn find_bin(edges: &[f64], value: f64, clamp: bool) -> Option<usize> {
    let last = edges.len() - 2;
    if value < edges[0] {
        clamp.then_some(0)
    } else if value > edges[last + 1] {
        clamp.then_some(last)
    } else {
        let above = edges.partition_point(|&e| e <= value);
        Some(above.saturating_sub(1).min(last))
    }
}

/// Returns `(min, max)` over finite values (strictly positive only when `log` is true).
pub(crate) fn extent(values: impl IntoIterator<Item = f64>, log: bool) -> Option<(f64, f64)> {
    let (lo, hi) = values
        .into_iter()
        .filter(|v| v.is_finite() && (!log || *v > 0.0))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
    (lo <= hi).then_some((lo, hi))
}

/// Returns the auto-binning range for `samples`, expanding zero-width spans slightly.
pub(crate) fn sample_range(samples: &[f64], log: bool) -> Option<(f64, f64)> {
    let (lo, hi) = extent(samples.iter().copied(), log)?;
    Some(if (hi - lo).abs() >= 1e-12 {
        (lo, hi)
    } else if log {
        (lo * 0.5, lo * 2.0)
    } else {
        (lo - 0.5, hi + 0.5)
    })
}

/// Parses a binning-scale string at `key` (`"log"`/`"logarithmic"` vs. `"linear"`/`"lin"`).
pub(crate) fn log_bins(v: &impl Fields, key: &str) -> Option<bool> {
    match v.str_at(key)?.to_ascii_lowercase().as_str() {
        "log" | "logarithmic" => Some(true),
        "linear" | "lin" => Some(false),
        _ => None,
    }
}

/// Returns `true` when `"flow"` requests folding underflow/overflow into the edge bins.
pub(crate) fn clamps_flow(v: &Value) -> bool {
    let flow = v.str_at("flow").map(str::to_ascii_lowercase);
    matches!(flow.as_deref(), Some("clamp" | "fold" | "include"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_lie_half_way_between_the_edges() {
        assert_eq!(bin_centers(&[0.0, 1.0, 4.0]), [0.5, 2.5]);
        assert!(bin_centers(&[]).is_empty());
    }

    #[test]
    fn edges_are_equally_spaced_on_their_axis() {
        assert_eq!(
            make_edges(0.0, 1.0, 4, false, "binning").unwrap(),
            [0.0, 0.25, 0.5, 0.75, 1.0]
        );
        let log = make_edges(1.0, 1000.0, 3, true, "binning").unwrap();
        for (edge, want) in log.iter().zip([1.0, 10.0, 100.0, 1000.0]) {
            assert!((edge / want - 1.0).abs() < 1e-12, "{log:?}");
        }
        assert_eq!(
            make_edges(2.0, 2.0, 3, false, "2D binning").unwrap_err(),
            "invalid 2D binning range [2, 2]"
        );
        assert!(make_edges(0.0, 2.0, 3, true, "binning")
            .unwrap_err()
            .contains("strictly positive"));
    }

    #[test]
    fn a_value_on_an_edge_belongs_to_the_bin_above_it_except_the_last() {
        let edges = [0.0, 1.0, 2.0, 4.0];
        for (value, clamp, bin) in [
            (0.0, false, Some(0)),
            (1.0, false, Some(1)),
            (3.9, false, Some(2)),
            (4.0, false, Some(2)),
            (-0.1, false, None),
            (4.1, false, None),
            (-0.1, true, Some(0)),
            (4.1, true, Some(2)),
        ] {
            assert_eq!(find_bin(&edges, value, clamp), bin, "{value} {clamp}");
        }
    }

    #[test]
    fn ranges_ignore_what_the_axis_cannot_show() {
        let values = [f64::NAN, -3.0, 0.0, 2.0, 8.0, f64::INFINITY];
        assert_eq!(extent(values, false), Some((-3.0, 8.0)));
        assert_eq!(extent(values, true), Some((2.0, 8.0)));
        assert_eq!(extent([-1.0, 0.0], true), None);
        assert_eq!(sample_range(&[5.0, 5.0], false), Some((4.5, 5.5)));
        assert_eq!(sample_range(&[5.0, 5.0], true), Some((2.5, 10.0)));
        assert_eq!(sample_range(&[], false), None);
    }

    #[test]
    fn edges_must_rise() {
        assert!(rising(&[0.0, 1.0, 1.5]));
        for bad in [&[0.0][..], &[0.0, 0.0], &[1.0, 0.0], &[0.0, f64::NAN]] {
            assert!(!rising(bad), "{bad:?}");
        }
    }
}
