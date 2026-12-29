//! Per-channel yields of a fit: the one neutral input every figure is drawn from.
//!
//! Both a Combine `fitDiagnostics.root` and combine-fit's `diagnostics.json` are read into this.

use std::collections::HashMap;
use std::path::Path;

use crate::files;
use crate::stats::gamma_p;

/// One process in one channel: post-fit (or pre-fit) yield and its uncertainty.
#[derive(Debug, Clone, PartialEq)]
pub struct Yield {
    pub name: String,
    pub value: f64,
    pub error: f64,
}

/// The observed count of a channel with its asymmetric (Garwood) errors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Data {
    pub value: f64,
    pub err_lo: f64,
    pub err_hi: f64,
}

/// One channel of one fit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Channel {
    /// Every process the source lists, including Combine's `total*` entries.
    pub processes: Vec<Yield>,
    pub data: Option<Data>,
}

/// The yields of every channel in one fit (`prefit`, `fit_b` or `fit_s`).
#[derive(Debug, Clone, Default)]
pub struct Fit {
    pub channels: HashMap<String, Channel>,
}

/// What a figure reads: the channel names in file order and the requested fits.
#[derive(Debug, Clone, Default)]
pub struct Shapes {
    /// Where it came from, for messages.
    pub source: String,
    pub channels: Vec<String>,
    pub fits: Vec<(String, Fit)>,
}

impl Shapes {
    pub fn fit(&self, name: &str) -> Option<&Fit> {
        self.fits.iter().find(|(n, _)| n == name).map(|(_, f)| f)
    }
}

/// The canonical fit name: `prefit`, `fit_b` or `fit_s` (also accepted: `shapes_prefit`, `b`, `s`, ...).
pub fn fit_name(s: &str) -> Option<&'static str> {
    let name = s.trim().trim_start_matches("shapes_").to_ascii_lowercase();
    match name.as_str() {
        "prefit" | "pre" | "pre-fit" => Some("prefit"),
        "fit_b" | "b" | "postfit" | "postfit_b" | "bonly" => Some("fit_b"),
        "fit_s" | "s" | "postfit_s" | "sb" => Some("fit_s"),
        _ => None,
    }
}

/// Read the fits `fits` from a fitDiagnostics ROOT file, combine-fit `diagnostics.json`, or
/// (with the `uhi` feature) a UHI `.json` / `.zip` / UHI-in-RNTuple `.root` file.
pub fn load(path: &Path, fits: &[&str]) -> Result<Shapes, String> {
    #[cfg(feature = "uhi")]
    if let Some(shapes) = load_uhi(path, fits) {
        return shapes;
    }
    match files::extension(path).as_str() {
        "root" => crate::input::fitdiag::load(path, fits),
        "json" => crate::input::combine_fit::load(path, fits),
        _ => Err(files::in_file(
            path,
            "expected a Combine fitDiagnostics .root file or combine-fit's diagnostics.json",
        )),
    }
}

/// Attempts to load UHI shapes from `path`. For `.root` files, falls back to UHI RNTuples only if
/// standard FitDiagnostics loading fails or contains no non-empty channels.
#[cfg(feature = "uhi")]
fn load_uhi(path: &Path, fits: &[&str]) -> Option<Result<Shapes, String>> {
    use crate::input::{fitdiag, uhi};
    match files::extension(path).as_str() {
        "zip" => Some(uhi::load_shapes(path, fits)),
        "json" => uhi::is_uhi_json_file(path).then(|| uhi::load_shapes(path, fits)),
        "root" => {
            let shapes = fitdiag::load(path, fits);
            let holds_something =
                |channel: &Channel| !channel.processes.is_empty() || channel.data.is_some();
            let is_fit = shapes.as_ref().is_ok_and(|shapes| {
                let mut channels = shapes
                    .fits
                    .iter()
                    .flat_map(|(_, fit)| fit.channels.values());
                channels.any(holds_something)
            });
            if is_fit {
                return Some(shapes);
            }
            let histograms = uhi::load_rntuples(path).ok()?;
            let source = path.display().to_string();
            (!histograms.is_empty()).then(|| uhi::shapes_from_histograms(source, &histograms, fits))
        }
        _ => None,
    }
}

/// The 68% Poisson (Garwood) interval of a count, as Combine writes for its data graphs: (lower, upper) error.
pub fn garwood(n: f64) -> (f64, f64) {
    if !n.is_finite() || n < 0.0 {
        return (0.0, 0.0);
    }
    // The incomplete-gamma series requires ~9*sqrt(n) terms; above 1e9, the 1/sqrt(n) asymptotic
    // expansion is accurate to ~1e-10 relative error and executes in O(1).
    if n > 1e9 {
        return (n.sqrt(), 1.0 + (n + 1.0).sqrt());
    }
    const ALPHA: f64 = 1.0 - 0.682_689_492_137_086;
    let lo = if n > 0.0 {
        n - gamma_quantile(ALPHA / 2.0, n)
    } else {
        0.0
    };
    let hi = gamma_quantile(1.0 - ALPHA / 2.0, n + 1.0) - n;
    (lo, hi)
}

/// x with P(a, x) = p, P the regularized lower incomplete gamma function (unit scale).
fn gamma_quantile(p: f64, a: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, a + 20.0 * a.sqrt() + 20.0);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if mid == lo || mid == hi {
            break;
        }
        if gamma_p(a, mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garwood_matches_combine() {
        // Combine's data graph for n = 131: -11.4309 / +12.4747
        let (lo, hi) = garwood(131.0);
        assert!(
            (lo - 11.4309).abs() < 1e-3 && (hi - 12.4747).abs() < 1e-3,
            "{lo} {hi}"
        );
        let (lo, hi) = garwood(0.0);
        assert!(lo == 0.0 && (hi - 1.8410).abs() < 1e-3, "{hi}");
    }

    #[test]
    fn garwood_reference_values() {
        // to 2e-11: the brief's n = 1000 bounds solve P(a, x) = 0.1587 / 0.8413 only to 1e-13 in P, ours to 1e-16
        let cases = [
            (0.0, 0.0, 1.841021645009),
            (1.0, 0.827246220977, 2.299526559116),
            (2.0, 1.291814560181, 2.637859623455),
            (2.5, 1.472004865369, 2.783478177386),
            (5.0, 2.159691144407, 3.382472652147),
            (10.0, 3.108694439362, 4.266949761009),
            (131.0, 11.430901910684, 12.474672197587),
            (1000.0, 31.617498593435, 32.633323474836),
        ];
        for (n, want_lo, want_hi) in cases {
            let (lo, hi) = garwood(n);
            assert!(
                (lo - want_lo).abs() < 2e-11 && (hi - want_hi).abs() < 2e-11,
                "{n}: {lo} {hi}"
            );
        }
    }
}
