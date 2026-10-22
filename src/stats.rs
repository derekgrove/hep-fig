//! The few special functions figures need: the regularised incomplete beta function, the normal quantile, and
//! the Z_bi significance CascadesCombine prints in its Cutflow2D tables (PlottingHelpers.h `CalculateZbi`).

/// ln Γ(x) for x > 0 (Lanczos, g = 7, 9 terms; ~1e-15 relative).
#[allow(clippy::excessive_precision)]
pub fn ln_gamma(x: f64) -> f64 {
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
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = C[0];
    let t = x + 7.5;
    for (i, c) in C.iter().enumerate().skip(1) {
        a += c / (x + i as f64);
    }
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// The regularised incomplete beta function I_x(a, b) (`TMath::BetaIncomplete(x, a, b)`, with ROOT's edge cases:
/// 0 for a <= 0 or b <= 0 or x <= 0, 1 for x >= 1).
pub fn beta_incomplete(x: f64, a: f64, b: f64) -> f64 {
    if a <= 0.0 || b <= 0.0 || x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    // the continued fraction converges fast for x < (a+1)/(a+b+2); use the symmetry otherwise
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_cf(x, a, b) / a
    } else {
        1.0 - front * beta_cf(1.0 - x, b, a) / b
    }
}

/// Lentz's continued fraction for the incomplete beta function.
fn beta_cf(x: f64, a: f64, b: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let (qab, qap, qam) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..=10_000 {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-15 {
            break;
        }
    }
    h
}

/// erfc(x), to ~1e-16 relative (Chebyshev fit, Numerical Recipes 3rd ed. `Erf::erfccheb`).
#[allow(clippy::excessive_precision)]
pub fn erfc(x: f64) -> f64 {
    const COF: [f64; 28] = [
        -1.3026537197817094,
        6.4196979235649026e-1,
        1.9476473204185836e-2,
        -9.561514786808631e-3,
        -9.46595344482036e-4,
        3.66839497852761e-4,
        4.2523324806907e-5,
        -2.0278578112534e-5,
        -1.624290004647e-6,
        1.303655835580e-6,
        1.5626441722e-8,
        -8.5238095915e-8,
        6.529054439e-9,
        5.059343495e-9,
        -9.91364156e-10,
        -2.27365122e-10,
        9.6467911e-11,
        2.394038e-12,
        -6.886027e-12,
        8.94487e-13,
        3.13092e-13,
        -1.12708e-13,
        3.81e-16,
        7.106e-15,
        -1.523e-15,
        -9.4e-17,
        1.21e-16,
        -2.8e-17,
    ];
    let cheb = |z: f64| {
        let t = 2.0 / (2.0 + z);
        let ty = 4.0 * t - 2.0;
        let (mut d, mut dd) = (0.0, 0.0);
        for &c in COF[1..].iter().rev() {
            let tmp = d;
            d = ty * d - dd + c;
            dd = tmp;
        }
        t * (-z * z + 0.5 * (COF[0] + ty * d) - dd).exp()
    };
    if x >= 0.0 {
        cheb(x)
    } else {
        2.0 - cheb(-x)
    }
}

/// The standard normal quantile (`TMath::NormQuantile`): 0 outside (0, 1), as ROOT returns.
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

/// The inverse of erfc (`TMath::ErfcInverse(x) = -NormQuantile(x/2)/sqrt(2)`, so 0 outside (0, 2)).
pub fn erfc_inverse(y: f64) -> f64 {
    -std::f64::consts::FRAC_1_SQRT_2 * normal_quantile(0.5 * y)
}

/// Acklam's rational approximation of the standard normal quantile (~1e-9).
#[allow(clippy::excessive_precision)]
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

/// CascadesCombine's `CalculateZbi(Nsig, Nbkg, deltaNbkg)`: the Z_bi significance of `s` signal events over `b`
/// background events with a relative background uncertainty `unc` (a fraction, or a percentage when >= 1);
/// 0 when the result is not a number.
pub fn zbi(s: f64, b: f64, unc: f64) -> f64 {
    let unc = if unc >= 1.0 { unc / 100.0 } else { unc };
    let n_obs = s + b;
    let tau = 1.0 / b / (unc * unc);
    let aux = b * tau;
    let p = beta_incomplete(1.0 / (1.0 + tau), n_obs, aux + 1.0);
    let sigma = std::f64::consts::SQRT_2 * erfc_inverse(p * 2.0);
    if sigma.is_nan() {
        0.0
    } else {
        sigma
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
        assert!((erfc_inverse(0.157_299_207_050_285_1) - 1.0).abs() < 1e-12);
        assert!((normal_quantile(2.866_515_718_791_939e-7) + 5.0).abs() < 1e-9);
        assert!((normal_quantile(0.975) - 1.959_963_984_540_054).abs() < 1e-13);
        // ROOT's edges: no probability, no quantile
        assert_eq!(erfc_inverse(0.0), 0.0);
        assert_eq!(beta_incomplete(0.0, 1.0, f64::NAN), 0.0);
    }

    #[test]
    fn zbi_like_the_framework() {
        // CascadesCombine A1_P200_350_R70_80 Zbi table (3% background uncertainty): S=0.0139969... in a bin with
        // B ~ 118 prints 0.0094; a larger signal is larger
        let z = zbi(0.9, 118.0, 3.0);
        assert!(z > 0.0 && z < 0.1, "{z}");
        assert!(zbi(2.0, 118.0, 3.0) > z);
        // no background: ROOT's NormQuantile(0) is 0, so Z_bi is 0 (not infinite)
        assert_eq!(zbi(0.0114545, 0.0, 3.0), 0.0);
        // a small background gives a negative Z_bi, as the framework prints
        assert!(zbi(0.0245, 0.2233, 3.0) < 0.0);
    }
}
