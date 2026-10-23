//! The few special functions figures need: the regularised incomplete beta and gamma functions, erfc, the normal
//! quantile, and the Z_Bi significance of the 2D yield tables.
//!
//! ln Γ, I_x(a, b), P(a, x) and erfc are to be rewritten from the behaviour brief `stats.md`.
#![allow(clippy::excessive_precision)]

/// ln |Γ(x)|. Brief: stats.md, "ln Γ".
pub fn ln_gamma(x: f64) -> f64 {
    let _ = x;
    todo!("stats.md: ln Γ")
}

/// The regularised incomplete beta function I_x(a, b): 0 for a <= 0 or b <= 0 or x <= 0, 1 for x >= 1. Brief:
/// stats.md, "Incomplete beta".
pub fn beta_incomplete(x: f64, a: f64, b: f64) -> f64 {
    let _ = (x, a, b);
    todo!("stats.md: Incomplete beta")
}

/// The regularised lower incomplete gamma function P(a, x): 1 for a <= 0, 0 for x <= 0. Brief: stats.md,
/// "Incomplete gamma".
pub fn gamma_p(a: f64, x: f64) -> f64 {
    let _ = (a, x);
    todo!("stats.md: Incomplete gamma")
}

/// erfc(x). Brief: stats.md, "erfc".
pub fn erfc(x: f64) -> f64 {
    let _ = x;
    todo!("stats.md: erfc")
}

/// The standard normal quantile: 0 outside (0, 1).
pub fn normal_quantile(p: f64) -> f64 {
    if p <= 0.0 || p >= 1.0 || p.is_nan() {
        return 0.0;
    }
    // Acklam's approximation, then Halley steps on erfc to full precision
    let mut x = normal_quantile_approx(p);
    for _ in 0..3 {
        let e = 0.5 * erfc(-x / std::f64::consts::SQRT_2) - p;
        let u = e * (2.0 * std::f64::consts::PI).sqrt() * (0.5 * x * x).exp();
        x -= u / (1.0 + 0.5 * x * u);
    }
    x
}

/// The inverse of erfc, -Φ⁻¹(y/2)/√2 (so 0 outside (0, 2)).
pub fn erfc_inverse(y: f64) -> f64 {
    -std::f64::consts::FRAC_1_SQRT_2 * normal_quantile(0.5 * y)
}

/// Acklam's rational approximation of the standard normal quantile (~1e-9).
fn normal_quantile_approx(p: f64) -> f64 {
    const A: [f64; 6] = [-3.969683028665376e+01, 2.209460984245205e+02, -2.759285104469687e+02, 1.383577518672690e+02, -3.066479806614716e+01, 2.506628277459239e+00];
    const B: [f64; 5] = [-5.447609879822406e+01, 1.615858368580409e+02, -1.556989798598866e+02, 6.680131188771972e+01, -1.328068155288572e+01];
    const C: [f64; 6] = [-7.784894002430293e-03, -3.223964580411365e-01, -2.400758277161838e+00, -2.549732539343734e+00, 4.374664141464968e+00, 2.938163982698783e+00];
    const D: [f64; 4] = [7.784695709041462e-03, 3.224671290700398e-01, 2.445134137142996e+00, 3.754408661907416e+00];
    let lo = 0.02425;
    if p < lo {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - lo {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}

/// The Z_Bi significance of Cousins, Linnemann and Tucker (NIM A 595 (2008) 480) for `s` expected signal events
/// over `b` expected background events known to a relative uncertainty `rel` (0.03 for 3%).
///
/// The background is read as a Poisson count in a sideband τ = 1/(b·rel²) times the signal region, holding
/// n_off = τ·b = 1/rel² events; the p-value of n_on = s + b is the binomial tail I_{1/(1+τ)}(n_on, n_off + 1),
/// reported as the one-sided Gaussian significance -Φ⁻¹(p). It is 0 without signal, without background (p = 0,
/// whose quantile is taken as 0) and for a negative background. It is also 0 when p is too small
/// for a double: [`beta_incomplete`] underflows to 0 below the smallest normal double, and a subnormal p would
/// overflow [`normal_quantile`]'s refinement steps.
pub fn z_bi(s: f64, b: f64, rel: f64) -> f64 {
    if !(s > 0.0 && b > 0.0) {
        return 0.0;
    }
    let tau = 1.0 / (b * rel * rel);
    let p = beta_incomplete(1.0 / (1.0 + tau), s + b, 1.0 / (rel * rel) + 1.0);
    match -normal_quantile(p) {
        z if z.is_nan() => 0.0,
        z => z,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_functions() {
        assert!((ln_gamma(10.0) - 362880f64.ln()).abs() < 1e-12);
        assert!((ln_gamma(0.5) - std::f64::consts::PI.sqrt().ln()).abs() < 1e-12);
        assert!((beta_incomplete(0.5, 2.0, 2.0) - 0.5).abs() < 1e-14);
        assert!((beta_incomplete(0.3, 2.0, 3.0) - 0.3483).abs() < 1e-12);
        assert!((erfc(1.0) - 0.157_299_207_050_285_1).abs() < 1e-15);
        assert!((erfc(-3.0) - 1.999_977_909_503_001_4).abs() < 1e-15);
        // both branches of P(a, x): the series, and 1 - Q(a, x) by the continued fraction
        assert!((gamma_p(1.0, 0.5) - (1.0 - (-0.5f64).exp())).abs() < 1e-15);
        assert!((gamma_p(5.0, 12.0) - (1.0 - 1237.0 * (-12f64).exp())).abs() < 1e-15);
        assert!((erfc_inverse(0.157_299_207_050_285_1) - 1.0).abs() < 1e-12);
        assert!((normal_quantile(2.866_515_718_791_939e-7) + 5.0).abs() < 1e-9);
        assert!((normal_quantile(0.975) - 1.959_963_984_540_054).abs() < 1e-13);
        // the edges: no probability, no quantile
        assert_eq!(erfc_inverse(0.0), 0.0);
        assert_eq!(beta_incomplete(0.0, 1.0, f64::NAN), 0.0);
    }

    #[test]
    fn z_bi_values() {
        // a 3% background uncertainty: a small signal over ~118 background events is a small positive Z_Bi, and
        // more signal gives more
        let z = z_bi(0.9, 118.0, 0.03);
        assert!(z > 0.0 && z < 0.1, "{z}");
        assert!(z_bi(2.0, 118.0, 0.03) > z);
        // with a large sideband (tiny uncertainty) Z_Bi approaches the Poisson significance
        let below: f64 = (0..20).map(|k| (k as f64 * 10f64.ln() - 10.0 - ln_gamma(k as f64 + 1.0)).exp()).sum();
        let poisson = -normal_quantile(1.0 - below);
        assert!((z_bi(10.0, 10.0, 1e-4) - poisson).abs() < 0.01);
        // no background, no signal or a negative background: 0
        assert_eq!(z_bi(0.0114545, 0.0, 0.03), 0.0);
        assert_eq!(z_bi(0.0, 5.0, 0.03), 0.0);
        assert_eq!(z_bi(1.0, -5.0, 0.03), 0.0);
        // 57 signal events over 5e-5 background: p ~ 1e-320, beyond the quantile
        assert_eq!(z_bi(57.0, 5.221e-5, 0.03), 0.0);
        // a p-value below the smallest normal double underflows to 0 in the incomplete beta function: 0 too
        assert_eq!(z_bi(93.7, 0.017, 0.03), 0.0);
        // a background below one event gives a negative Z_Bi
        assert!(z_bi(0.0245, 0.2233, 0.03) < 0.0);
    }
}
