//! Per-channel yields of a fit: the one neutral input every figure is drawn from.
//!
//! Both a Combine `fitDiagnostics.root` and cardfit's `diagnostics.json` are read into this.

use std::collections::HashMap;
use std::path::Path;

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
    match s.trim().trim_start_matches("shapes_").to_ascii_lowercase().as_str() {
        "prefit" | "pre" | "pre-fit" => Some("prefit"),
        "fit_b" | "b" | "postfit" | "postfit_b" | "bonly" => Some("fit_b"),
        "fit_s" | "s" | "postfit_s" | "sb" => Some("fit_s"),
        _ => None,
    }
}

/// Read the fits `fits` from a fitDiagnostics ROOT file or a cardfit `diagnostics.json`, by extension.
pub fn load(path: &Path, fits: &[&str]) -> Result<Shapes, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "root" => crate::input::fitdiag::load(path, fits),
        "json" => crate::input::cardfit::load(path, fits),
        _ => Err(format!(
            "{}: expected a Combine fitDiagnostics .root file or cardfit's diagnostics.json",
            path.display()
        )),
    }
}

/// The 68% Poisson (Garwood) interval of a count, as Combine writes for its data graphs: (lower, upper) error.
pub fn garwood(n: f64) -> (f64, f64) {
    const ALPHA: f64 = 1.0 - 0.682_689_492_137_086;
    let lo = if n > 0.0 { n - gamma_quantile(ALPHA / 2.0, n) } else { 0.0 };
    let hi = gamma_quantile(1.0 - ALPHA / 2.0, n + 1.0) - n;
    (lo, hi)
}

/// x with P(a, x) = p, P the regularized lower incomplete gamma function (unit scale).
fn gamma_quantile(p: f64, a: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, a + 20.0 * a.sqrt() + 20.0);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if gamma_p(a, mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn ln_gamma(x: f64) -> f64 {
    // Lanczos approximation (g = 7, n = 9)
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        return (std::f64::consts::PI / (std::f64::consts::PI * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut s = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        s += c / (x + i as f64);
    }
    let t = x + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + s.ln()
}

/// The regularized lower incomplete gamma function P(a, x).
fn gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let lng = ln_gamma(a);
    if x < a + 1.0 {
        let (mut sum, mut term, mut ap) = (1.0 / a, 1.0 / a, a);
        for _ in 0..10_000 {
            ap += 1.0;
            term *= x / ap;
            sum += term;
            if term.abs() < sum.abs() * 1e-16 {
                break;
            }
        }
        (sum.ln() - x + a * x.ln() - lng).exp()
    } else {
        // continued fraction for Q, Lentz's method
        let tiny = 1e-300;
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..10_000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < tiny {
                d = tiny;
            }
            c = b + an / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let del = d * c;
            h *= del;
            if (del - 1.0).abs() < 1e-16 {
                break;
            }
        }
        1.0 - (-x + a * x.ln() - lng).exp() * h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garwood_matches_combine() {
        // Combine's data graph for n = 131: -11.4309 / +12.4747
        let (lo, hi) = garwood(131.0);
        assert!((lo - 11.4309).abs() < 1e-3 && (hi - 12.4747).abs() < 1e-3, "{lo} {hi}");
        let (lo, hi) = garwood(0.0);
        assert!(lo == 0.0 && (hi - 1.8410).abs() < 1e-3, "{hi}");
    }
}
