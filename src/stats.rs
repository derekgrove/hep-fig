//! The few special functions figures need: the regularised incomplete beta and gamma functions, erfc, the normal
//! quantile, and the Z_Bi significance of the 2D yield tables.
//!
//! The methods are the textbook ones: Stirling's series with an upward recurrence for ln Γ, the continued fractions
//! of DLMF 8.17.22 (I_x), 8.9.2 (Γ(a, x)) and 7.9.2 (erfc) summed by the modified Lentz method, and power series
//! below the point where each continued fraction is slow. The prefactors x^a y^b / B(a, b) and x^a e^-x / Γ(a) are
//! formed from Stirling's series term by term, so that large a and b (10^5 events) keep full relative precision
//! instead of losing it in the difference of two ln Γ values of order 10^6.
#![allow(clippy::excessive_precision)]

use std::f64::consts::{FRAC_2_SQRT_PI, PI};

/// ln(2π) / 2.
const HALF_LN_TWO_PI: f64 = 0.918_938_533_204_672_741_78;

/// B_2k / (2k (2k - 1)) for k = 1..10: the coefficients of Stirling's series ln Γ(z) ~ (z - 1/2) ln z - z +
/// ln(2π)/2 + Σ_k c_k / z^(2k-1). From z = 10 on, the first omitted term is below 2e-20.
const STIRLING: [f64; 10] = [
    1.0 / 12.0,
    -1.0 / 360.0,
    1.0 / 1260.0,
    -1.0 / 1680.0,
    1.0 / 1188.0,
    -691.0 / 360360.0,
    1.0 / 156.0,
    -3617.0 / 122400.0,
    43867.0 / 244188.0,
    -174611.0 / 125400.0,
];

/// Where Stirling's series takes over from the recurrence Γ(z + 1) = z Γ(z).
const STIRLING_FROM: f64 = 10.0;

/// The leading part of Stirling's formula, (z - 1/2) ln z - z + ln(2π)/2, written so that it overflows only where
/// ln Γ itself does.
fn stirling_lead(z: f64) -> f64 {
    let ln_z = z.ln();
    z * (ln_z - 1.0) - 0.5 * ln_z + HALF_LN_TWO_PI
}

/// What Stirling's formula leaves out, ln Γ(z) - stirling_lead(z), for z > 0: a small number (1/(12 z) and less)
/// for large z.
fn stirling_rest(z: f64) -> f64 {
    if z >= STIRLING_FROM {
        let w = 1.0 / (z * z);
        STIRLING.iter().rev().fold(0.0, |acc, c| acc * w + c) / z
    } else {
        ln_gamma(z) - stirling_lead(z)
    }
}

/// |sin(π x)| without the rounding of π x for large x: x is first reduced exactly to [0, 1/2].
fn abs_sin_pi(x: f64) -> f64 {
    let r = x.rem_euclid(1.0);
    let r = if r > 0.5 { 1.0 - r } else { r };
    (PI * r).sin()
}

/// ln |Γ(x)|: +∞ at the poles 0, -1, -2, ... and where the result overflows (x above about 2.5e305).
pub fn ln_gamma(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x == f64::INFINITY || (x <= 0.0 && x == x.floor()) {
        return f64::INFINITY;
    }
    if x < 0.0 {
        // reflection: Γ(x) Γ(1 - x) = π / sin(π x)
        return PI.ln() - abs_sin_pi(x).ln() - ln_gamma(1.0 - x);
    }
    if x == 1.0 || x == 2.0 {
        return 0.0;
    }
    if x >= STIRLING_FROM {
        return stirling_lead(x) + stirling_rest(x);
    }
    // climb to x + n >= 10: Γ(x) = Γ(x + n) / (x (x + 1) ... (x + n - 1))
    let n = (STIRLING_FROM - x).ceil();
    let product: f64 = (0..n as u32).map(|k| x + k as f64).product();
    ln_gamma(x + n) - product.ln()
}

/// ln(1 + t) - t for t > -1, without the cancellation of the two terms for small t.
fn ln1p_minus_t(t: f64) -> f64 {
    if !(t > -0.5 && t < 1.0) {
        return t.ln_1p() - t;
    }
    // with s = t / (2 + t): ln(1 + t) = 2 atanh(s) = 2 s (1 + s²/3 + s⁴/5 + ...) and t - 2 s = t s, |s| < 1/3
    let s = t / (2.0 + t);
    let s2 = s * s;
    let (mut power, mut odd, mut tail) = (s2, 3.0, 0.0);
    loop {
        let add = power / odd;
        tail += add;
        if add <= tail * 1e-17 {
            break;
        }
        power *= s2;
        odd += 2.0;
    }
    2.0 * s * tail - t * s
}

/// The continued fraction b0 + a1 / (b1 + a2 / (b2 + ...)), with `term(n)` giving (a_n, b_n), summed by the modified
/// Lentz method (Thompson and Barnett, J. Comput. Phys. 64 (1986) 490) to double precision.
fn continued_fraction(b0: f64, term: impl Fn(f64) -> (f64, f64)) -> f64 {
    const TINY: f64 = 1e-300;
    const MAX_TERMS: u32 = 1_000_000;
    let nonzero = |v: f64| if v.abs() < TINY { TINY } else { v };
    let mut value = nonzero(b0);
    let (mut c, mut d) = (value, 0.0);
    for n in 1..MAX_TERMS {
        let (a_n, b_n) = term(n as f64);
        d = 1.0 / nonzero(b_n + a_n * d);
        c = nonzero(b_n + a_n / c);
        let step = c * d;
        value *= step;
        if (step - 1.0).abs() <= f64::EPSILON || step.is_nan() {
            break;
        }
    }
    value
}

/// ln(x^a y^b / B(a, b)) with y = 1 - x, for a, b > 0 and 0 < x < 1; one of x and y must be exact (the smaller one is
/// when the other was computed as 1 minus it).
///
/// With x0 = a / (a + b), y0 = b / (a + b) and Stirling's series for the three ln Γ, this is
/// a ln(x/x0) + b ln(y/y0) + ln(ab / (a + b)) / 2 - ln(2π) / 2 + rest(a + b) - rest(a) - rest(b). With d = x b - y a
/// the two logarithms are a ln(1 + d/a) and b ln(1 - d/b), whose linear parts cancel: near the peak (x ≈ x0) only the
/// small a (ln(1 + u) - u) terms are summed.
fn beta_front_ln(x: f64, y: f64, a: f64, b: f64) -> f64 {
    let (ln_x, ln_y) = if x <= y {
        (x.ln(), (-x).ln_1p())
    } else {
        ((-y).ln_1p(), y.ln())
    };
    let d = x.mul_add(b, -(y * a));
    let (u, v) = (d / a, -d / b);
    let part_a = if u > -0.5 && u < 1.0 {
        a * ln1p_minus_t(u)
    } else {
        a * (ln_x + (b / a).ln_1p()) - d
    };
    let part_b = if v > -0.5 && v < 1.0 {
        b * ln1p_minus_t(v)
    } else {
        b * (ln_y + (a / b).ln_1p()) + d
    };
    part_a + part_b + 0.5 * (a * b / (a + b)).ln() - HALF_LN_TWO_PI + stirling_rest(a + b)
        - stirling_rest(a)
        - stirling_rest(b)
}

/// I_x(a, b) for x on the left of the switch point, where the continued fraction DLMF 8.17.22 converges fast:
/// I_x(a, b) = x^a y^b / (a B(a, b)) / (1 + d1 / (1 + d2 / (1 + ...))).
fn beta_left(x: f64, y: f64, a: f64, b: f64) -> f64 {
    let fraction = continued_fraction(1.0, |n| {
        let m = (n * 0.5).floor();
        let d_n = if n % 2.0 == 0.0 {
            m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m))
        } else {
            -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0))
        };
        (d_n, 1.0)
    });
    (beta_front_ln(x, y, a, b) - (a * fraction).ln()).exp()
}

/// The regularised incomplete beta function I_x(a, b): 0 for a <= 0 or b <= 0 or x <= 0, 1 for x >= 1. A result
/// below the smallest normal double is returned as exactly 0.
pub fn beta_incomplete(x: f64, a: f64, b: f64) -> f64 {
    if a <= 0.0 || b <= 0.0 || x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let y = 1.0 - x;
    // the continued fraction converges fast left of the mean; beyond it use I_x(a, b) = 1 - I_y(b, a)
    let value = if x <= (a + 1.0) / (a + b + 2.0) {
        beta_left(x, y, a, b)
    } else {
        1.0 - beta_left(y, x, b, a)
    };
    if value < f64::MIN_POSITIVE {
        0.0
    } else {
        value
    }
}

/// ln(x^a e^-x / Γ(a)) for a, x > 0: with Stirling's series for ln Γ(a) this is
/// a (ln(1 + t) - t) + ln(a)/2 - ln(2π)/2 - rest(a), t = x/a - 1.
fn gamma_front_ln(a: f64, x: f64) -> f64 {
    let t = (x - a) / a;
    let main = if t > -0.5 {
        a * ln1p_minus_t(t)
    } else {
        a * (x / a).ln() + (a - x)
    };
    main + 0.5 * a.ln() - HALF_LN_TWO_PI - stirling_rest(a)
}

/// The regularised lower incomplete gamma function P(a, x): 1 for a <= 0, 0 for x <= 0.
pub fn gamma_p(a: f64, x: f64) -> f64 {
    if a <= 0.0 {
        return 1.0;
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x == f64::INFINITY {
        return 1.0;
    }
    let front_ln = gamma_front_ln(a, x);
    if x < a + 1.0 {
        // P(a, x) = x^a e^-x / Γ(a + 1) Σ_n x^n / ((a + 1) (a + 2) ... (a + n))  (DLMF 8.7.1)
        let (mut term, mut sum, mut k) = (1.0, 1.0, a);
        loop {
            k += 1.0;
            term *= x / k;
            sum += term;
            if term <= sum * 1e-17 {
                break;
            }
        }
        (front_ln - a.ln()).exp() * sum
    } else {
        // Q(a, x) = x^a e^-x / Γ(a) / (x + 1 - a - 1 (1 - a) / (x + 3 - a - 2 (2 - a) / (x + 5 - a - ...)))
        let fraction = continued_fraction(x + 1.0 - a, |n| (-n * (n - a), x + 2.0 * n + 1.0 - a));
        1.0 - front_ln.exp() / fraction
    }
}

/// Below this |x|, erfc is 1 - erf with erf from its power series; above it, the continued fraction.
const ERF_SERIES_UP_TO: f64 = 1.5;

/// erf(x) for |x| <= 1.5 from the all-positive series erf x = (2x/√π) e^-x² Σ_n (2x²)^n / (1·3·...·(2n+1))
/// (DLMF 7.6.2).
fn erf_series(x: f64) -> f64 {
    let two_x2 = 2.0 * x * x;
    let (mut term, mut sum, mut odd) = (1.0, 1.0, 1.0);
    loop {
        odd += 2.0;
        term *= two_x2 / odd;
        sum += term;
        if term <= sum * 1e-17 {
            break;
        }
    }
    FRAC_2_SQRT_PI * x * (-x * x).exp() * sum
}

/// erfc(x) = 1 - erf(x): 2 far below 0, and exactly 0 above about 26.6, where it would no longer be a normal double.
pub fn erfc(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x < 0.0 {
        return 2.0 - erfc(-x);
    }
    if x < ERF_SERIES_UP_TO {
        return 1.0 - erf_series(x);
    }
    if x >= 27.0 {
        return 0.0;
    }
    // √π e^x² erfc x = 1 / (x + (1/2) / (x + 1 / (x + (3/2) / (x + ...))))  (DLMF 7.9.2); e^-x² is taken as
    // e^-hi e^-lo with x² = hi + lo exactly, so that the rounding of x² does not cost x² ulps in the far tail
    let fraction = continued_fraction(x, |n| (0.5 * n, x));
    let hi = x * x;
    let lo = x.mul_add(x, -hi);
    let value = (-hi).exp() * (-lo).exp() / (PI.sqrt() * fraction);
    if value < f64::MIN_POSITIVE {
        0.0
    } else {
        value
    }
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
    const A: [f64; 6] = [
        -3.969683028665376e+01,
        2.209460984245205e+02,
        -2.759285104469687e+02,
        1.383577518672690e+02,
        -3.066479806614716e+01,
        2.506628277459239e+00,
    ];
    const B: [f64; 5] = [
        -5.447609879822406e+01,
        1.615858368580409e+02,
        -1.556989798598866e+02,
        6.680131188771972e+01,
        -1.328068155288572e+01,
    ];
    const C: [f64; 6] = [
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e+00,
        -2.549732539343734e+00,
        4.374664141464968e+00,
        2.938163982698783e+00,
    ];
    const D: [f64; 4] = [
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e+00,
        3.754408661907416e+00,
    ];
    let lo = 0.02425;
    if p < lo {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - lo {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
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

    /// Asserts |got - want| <= rel |want| (exact equality when want is 0).
    fn close(what: &str, got: f64, want: f64, rel: f64) {
        assert!(
            (got - want).abs() <= rel * want.abs(),
            "{what}: got {got:e}, want {want:e}"
        );
    }

    #[test]
    fn ln_gamma_reference_values() {
        let cases = [
            (0.5, 5.72364942924699971e-1),
            (1.5, -1.20782237635245260e-1),
            (2.5, 2.84682870472919181e-1),
            (3.7, 1.42807232666538808e0),
            (10.0, 1.28018274800814691e1),
            (12.9, 1.97350158507130047e1),
            (13.1, 2.02402127234014308e1),
            (33.3, 8.26037235816549327e1),
            (100.5, 3.61435540467777571e2),
            (1000.5, 5.90867417584867781e3),
            (1e5, 1.05128770897365687e6),
            (1e9, 1.97232658275037155e10),
        ];
        for (x, want) in cases {
            close(&format!("ln_gamma({x})"), ln_gamma(x), want, 1e-12);
        }
        assert_eq!(ln_gamma(1.0), 0.0);
        assert_eq!(ln_gamma(2.0), 0.0);
        // near the zeros: 1e-14 absolute, against ln Γ(1 + z) = -γ z + ζ(2) z²/2 - ...
        // and ln Γ(2 + z) = that + ln(1 + z)
        let z = 1e-6;
        let near_one = -0.577_215_664_901_532_86 * z + 0.822_467_033_424_113_2 * z * z;
        assert!((ln_gamma(1.0 + z) - near_one).abs() < 1e-14);
        assert!((ln_gamma(2.0 + z) - near_one - z.ln_1p()).abs() < 1e-14);
        // poles, overflow, and the reflection to negative x: Γ(-1/2) = -2 √π
        for pole in [0.0, -1.0, -2.0, -170.0, f64::INFINITY, 1e306] {
            assert_eq!(ln_gamma(pole), f64::INFINITY, "{pole}");
        }
        close(
            "ln_gamma(-0.5)",
            ln_gamma(-0.5),
            (2.0 * PI.sqrt()).ln(),
            1e-14,
        );
        close(
            "ln_gamma(-2.5)",
            ln_gamma(-2.5),
            (8.0 * PI.sqrt() / 15.0).ln(),
            1e-13,
        );
        // and tiny x: ln Γ(x) -> -ln x - γ x
        close(
            "ln_gamma(1e-300)",
            ln_gamma(1e-300),
            300.0 * 10f64.ln(),
            1e-15,
        );
    }

    #[test]
    fn beta_incomplete_reference_values() {
        let b_zbi = 1112.111111111111;
        let cases = [
            (0.5, 2.0, 2.0, 0.5),
            (0.3, 2.0, 3.0, 3.48299999999999776e-1),
            (0.1, 0.5, 0.5, 2.04832764699133446e-1),
            (0.9, 0.5, 0.5, 7.95167235300866526e-1),
            (0.2, 10.0, 5.0, 4.60496896000000543e-5),
            (0.99, 50.0, 2.0, 9.07509100706304861e-1),
            (0.001, 1.0, 1000.0, 6.32304575228712418e-1),
            (9.60043391791719353e-2, 118.9, b_zbi, 4.82698991314961690e-1),
            (8.91972249752229912e-3, 20.0, b_zbi, 3.64187747823444853e-3),
            (
                2.00929619174434516e-4,
                0.2478,
                b_zbi,
                7.28858466224139523e-1,
            ),
        ];
        for (x, a, b, want) in cases {
            close(
                &format!("I_{x}({a}, {b})"),
                beta_incomplete(x, a, b),
                want,
                1e-12,
            );
        }
        assert_eq!(beta_incomplete(0.0, 1.0, 1.0), 0.0);
        assert_eq!(beta_incomplete(1.0, 2.0, 3.0), 1.0);
        assert_eq!(beta_incomplete(0.5, -1.0, 2.0), 0.0);
        // a value below the smallest normal double is exactly 0, never subnormal
        let tiny = beta_incomplete(1e-8, 100.0, b_zbi);
        assert_eq!(tiny, 0.0);
    }

    #[test]
    fn gamma_p_reference_values() {
        let cases = [
            (0.5, 0.1, 3.45279153981423170e-1),
            (1.0, 0.5, 3.93469340287366520e-1),
            (1.0, 0.001, 9.99500166625008233e-4),
            (2.0, 3.0, 8.00851726528544194e-1),
            (5.0, 12.0, 9.92399609318933007e-1),
            (10.0, 3.0, 1.10248813011548153e-3),
            (30.0, 25.0, 1.82103915977456093e-1),
            (131.0, 118.5, 1.35759426246520598e-1),
            (132.0, 150.0, 9.36913022077110469e-1),
            (1000.0, 1050.0, 9.41328888622656290e-1),
        ];
        for (a, x, want) in cases {
            close(&format!("P({a}, {x})"), gamma_p(a, x), want, 1e-12);
        }
        assert_eq!(gamma_p(0.5, 40.0), 1.0);
        assert_eq!(gamma_p(1.0, 0.0), 0.0);
        assert_eq!(gamma_p(0.0, 1.0), 1.0);
    }

    #[test]
    fn erfc_reference_values() {
        let cases = [
            (-6.0, 2.0),
            (-3.0, 1.99997790950300147e0),
            (-1.0, 1.84270079294971478e0),
            (-0.3, 1.32862675945912745e0),
            (0.0, 1.0),
            (1e-8, 9.99999988716208321e-1),
            (0.5, 4.79500122186953481e-1),
            (0.99, 1.61491930444630172e-1),
            (1.0, 1.57299207050285161e-1),
            (2.0, 4.67773498104726623e-3),
            (3.0, 2.20904969985854446e-5),
            (5.0, 1.53745979442803473e-12),
            (7.9, 5.57271805695255636e-29),
            (8.1, 2.21630857206574244e-30),
            (10.0, 2.08848758376254457e-45),
            (20.0, 5.39586561160790118e-176),
            (26.0, 5.66319240885614536e-296),
        ];
        for (x, want) in cases {
            close(&format!("erfc({x})"), erfc(x), want, 1e-12);
        }
        assert_eq!(erfc(27.5), 0.0);
        assert_eq!(erfc(30.0), 0.0);
        assert_eq!(erfc(f64::INFINITY), 0.0);
        assert_eq!(erfc(f64::NEG_INFINITY), 2.0);
        // continuous across the switch from the series to the continued fraction
        let (below, above) = (erfc(ERF_SERIES_UP_TO - 1e-15), erfc(ERF_SERIES_UP_TO));
        close("erfc at the switch", below, above, 1e-13);
    }

    #[test]
    fn kept_functions_reference_values() {
        let cases = [
            (1e-300, -3.70470962993612005e1),
            (1e-20, -9.26234008979840873e0),
            (2.866515718791939e-7, -5.0),
            (0.001, -3.09023230616781364e0),
            (0.02425, -1.97296105131188493e0),
            (0.1, -1.28155156554460103e0),
            (0.8, 8.41621233572914740e-1),
            (0.975, 1.95996398454005383e0),
            (0.999, 3.09023230616782252e0),
            (1.0 - 1e-12, 7.03448690268430354e0),
        ];
        for (p, want) in cases {
            close(
                &format!("normal_quantile({p})"),
                normal_quantile(p),
                want,
                1e-12,
            );
        }
        assert_eq!(normal_quantile(0.5), 0.0);
        assert_eq!(normal_quantile(0.0), 0.0);
        assert_eq!(normal_quantile(1.0), 0.0);
        close(
            "erfc_inverse(1e-10)",
            erfc_inverse(1e-10),
            4.57282496738948563,
            1e-12,
        );
        close(
            "erfc_inverse(erfc(1))",
            erfc_inverse(0.1572992070502851),
            1.0000000000000002,
            1e-12,
        );
        close(
            "erfc_inverse(1.5)",
            erfc_inverse(1.5),
            -4.76936276204470100e-1,
            1e-12,
        );
        assert_eq!(erfc_inverse(1.0), 0.0);
        assert_eq!(erfc_inverse(2.0), 0.0);

        let cases = [
            (10.0, 10.0, 2.68358457590926358e0),
            (0.0245, 0.2233, -6.09364191334003880e-1),
            (5.0, 1.0, 3.23769433788095373e0),
            (50.0, 100.0, 4.39491496238148560e0),
            (1.0, 0.01, 2.34669943610363996e0),
            (20.0, 2.0, 7.99131489367374925e0),
        ];
        for (s, b, want) in cases {
            close(&format!("z_bi({s}, {b})"), z_bi(s, b, 0.03), want, 1e-12);
        }
        // the brief's values for these two were made with an I_x about 1e-12 off (ours agrees with an 80-digit
        // evaluation to 3e-15, see large_arguments_high_precision), and a Z_Bi this close to 0 magnifies that 25 times
        close(
            "z_bi(0.9, 118)",
            z_bi(0.9, 118.0, 0.03),
            4.33808000527652546e-2,
            3e-11,
        );
        close(
            "z_bi(2, 118)",
            z_bi(2.0, 118.0, 0.03),
            1.39344403342500950e-1,
            3e-11,
        );
    }

    #[test]
    fn large_arguments_high_precision() {
        // against an independent 80-digit evaluation of the same definitions (Python decimal), in the Z_Bi and
        // Garwood ranges: large a and b cost about a·eps in the worst case
        let b_zbi = 1112.111111111111;
        let cases = [
            (0.09600433917917194, 118.9, b_zbi, 4.82698991315396508384e-1),
            (
                0.989010989010989,
                105000.0,
                b_zbi,
                5.35916312484601767285e-2,
            ),
            (
                0.0004497975910840122,
                30.5,
                b_zbi,
                4.17755738539791468255e-43,
            ),
            (
                0.026290165530671854,
                230.0,
                b_zbi,
                1.32698547930202871242e-111,
            ),
            (0.4999, 1e5, 1e5, 4.64365081352024422490e-1),
            (0.01, 0.01, 0.01, 4.77620761416187034065e-1),
        ];
        for (x, a, b, want) in cases {
            close(
                &format!("I_{x}({a}, {b})"),
                beta_incomplete(x, a, b),
                want,
                1e-12,
            );
        }
        let cases = [
            (1e5, 99700.0, 1.71417314514502927558e-1),
            (100001.0, 100700.0, 9.86320079737921018292e-1),
            (1000.0, 968.38, 1.58635700076109442680e-1),
            (2.5, 0.2, 4.67040676412957145996e-3),
        ];
        for (a, x, want) in cases {
            close(&format!("P({a}, {x})"), gamma_p(a, x), want, 1e-14);
        }
    }

    #[test]
    fn z_bi_values() {
        // a 3% background uncertainty: a small signal over ~118 background events is a small positive Z_Bi, and
        // more signal gives more
        let z = z_bi(0.9, 118.0, 0.03);
        assert!(z > 0.0 && z < 0.1, "{z}");
        assert!(z_bi(2.0, 118.0, 0.03) > z);
        // with a large sideband (tiny uncertainty) Z_Bi approaches the Poisson significance
        let below: f64 = (0..20)
            .map(|k| (k as f64 * 10f64.ln() - 10.0 - ln_gamma(k as f64 + 1.0)).exp())
            .sum();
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
