// Derived from ROOT 6.30 math/mathcore/src/SpecFuncCephes.cxx and SpecFuncCephes.h (Cephes Math Library,
// Copyright 1984-2000 Stephen L. Moshier), LGPL-2.1-or-later; translated to Rust and modified for hepfig, 2026.

//! The few special functions figures need: the regularised incomplete beta and gamma functions, erfc, the normal
//! quantile, and the Z_Bi significance of the 2D yield tables.
//!
//! ln Γ, Γ, I_x(a, b), P(a, x) and erfc are ROOT's own implementations (`ROOT::Math::Cephes`, what
//! `TMath::BetaIncomplete`, `TMath::Erfc` and `ROOT::Math::inc_gamma` call), ported from ROOT 6.30 with
//! Cephes' coefficients and constants as ROOT writes them.
#![allow(clippy::excessive_precision)]

/// The machine roundoff error, `kMACHEP`.
const MACHEP: f64 = 1.11022302462515654042363166809e-16;
/// The largest argument of exp, `kMAXLOG`.
const MAXLOG: f64 = 709.782712893383973096206318587;
/// The smallest argument of exp without underflow, `kMINLOG`.
const MINLOG: f64 = -708.396418532264078748994506896;
/// The largest x for which pow(x, x - 0.5) does not overflow (conservative), `kMAXSTIR`.
const MAXSTIR: f64 = 108.116855767857671821730036754;
/// `kMAXLGM`.
const MAXLGM: f64 = 2.556348e305;
const BIG: f64 = 4.503599627370496e15;
const BIGINV: f64 = 2.22044604925031308085e-16;
/// log(sqrt(2 pi)).
const LS2PI: f64 = 0.91893853320467274178;

/// a[0] x^N + a[1] x^(N-1) + ... + a[N] (`Polynomialeval`).
fn polevl(x: f64, a: &[f64]) -> f64 {
    a[1..].iter().fold(a[0], |p, &c| p * x + c)
}

/// x^N + a[0] x^(N-1) + ... + a[N-1] (`Polynomial1eval`).
fn p1evl(x: f64, a: &[f64]) -> f64 {
    a[1..].iter().fold(x + a[0], |p, &c| p * x + c)
}

/// ln |Γ(x)| (Cephes `lgam`).
pub fn ln_gamma(x: f64) -> f64 {
    // Stirling's formula expansion of ln Γ
    const A: [f64; 5] = [
        8.11614167470508450300e-4,
        -5.95061904284301438324e-4,
        7.93650340457716943945e-4,
        -2.77777777730099687205e-3,
        8.33333333333331927722e-2,
    ];
    // ln Γ between 2 and 3
    const B: [f64; 6] = [
        -1.37825152569120859100e3,
        -3.88016315134637840924e4,
        -3.31612992738871184744e5,
        -1.16237097492762307383e6,
        -1.72173700820839662146e6,
        -8.53555664245765465627e5,
    ];
    const C: [f64; 6] = [
        -3.51815701436523470549e2,
        -1.70642106651881159223e4,
        -2.20528590553854454839e5,
        -1.13933444367982507207e6,
        -2.53252307177582951285e6,
        -2.01889141433532773231e6,
    ];
    let pi = std::f64::consts::PI;
    if x >= f64::INFINITY {
        return f64::INFINITY;
    }
    if x < -34.0 {
        let q = -x;
        let w = ln_gamma(q);
        let mut p = q.floor();
        if p == q {
            return f64::INFINITY;
        }
        let mut z = q - p;
        if z > 0.5 {
            p += 1.0;
            z = p - q;
        }
        z = q * (pi * z).sin();
        if z == 0.0 {
            return f64::INFINITY;
        }
        return pi.ln() - z.ln() - w;
    }
    if x < 13.0 {
        let (mut z, mut p, mut u) = (1.0, 0.0, x);
        while u >= 3.0 {
            p -= 1.0;
            u = x + p;
            z *= u;
        }
        while u < 2.0 {
            if u == 0.0 {
                return f64::INFINITY;
            }
            z /= u;
            p += 1.0;
            u = x + p;
        }
        if z < 0.0 {
            z = -z;
        }
        if u == 2.0 {
            return z.ln();
        }
        p -= 2.0;
        let x = x + p;
        let p = x * polevl(x, &B) / p1evl(x, &C);
        return z.ln() + p;
    }
    if x > MAXLGM {
        return f64::INFINITY;
    }
    let mut q = (x - 0.5) * x.ln() - x + LS2PI;
    if x > 1.0e8 {
        return q;
    }
    let p = 1.0 / (x * x);
    if x >= 1000.0 {
        q += ((7.9365079365079365079365e-4 * p - 2.7777777777777777777778e-3) * p + 0.0833333333333333333333) / x;
    } else {
        q += polevl(p, &A) / x;
    }
    q
}

/// Stirling's formula for Γ(x), x > 33 (Cephes `stirf`).
fn stirf(x: f64) -> f64 {
    const STIR: [f64; 5] = [
        7.87311395793093628397e-4,
        -2.29549961613378126380e-4,
        -2.68132617805781232825e-3,
        3.47222221605458667310e-3,
        8.33333333333482257126e-2,
    ];
    let mut w = 1.0 / x;
    w = 1.0 + w * polevl(w, &STIR);
    let mut y = x.exp();
    if x > MAXSTIR {
        // avoid overflow in pow
        let v = x.powf(0.5 * x - 0.25);
        y = v * (v / y);
    } else {
        y = x.powf(x - 0.5) / y;
    }
    (2.0 * std::f64::consts::PI).sqrt() * y * w
}

/// Γ(x) (Cephes `gamma`).
fn gamma(x: f64) -> f64 {
    const P: [f64; 7] = [
        1.60119522476751861407e-4,
        1.19135147006586384913e-3,
        1.04213797561761569935e-2,
        4.76367800457137231464e-2,
        2.07448227648435975150e-1,
        4.94214826801497100753e-1,
        9.99999999999999996796e-1,
    ];
    const Q: [f64; 8] = [
        -2.31581873324120129819e-5,
        5.39605580493303397842e-4,
        -4.45641913851797240494e-3,
        1.18139785222060435552e-2,
        3.58236398605498653373e-2,
        -2.34591795718243348568e-1,
        7.14304917030273074085e-2,
        1.00000000000000000320e0,
    ];
    let pi = std::f64::consts::PI;
    if x >= f64::INFINITY {
        return x;
    }
    let q = x.abs();
    if q > 33.0 {
        if x >= 0.0 {
            return stirf(x);
        }
        let mut p = q.floor();
        if p == q {
            return f64::INFINITY;
        }
        let sign = if (p as i64) & 1 == 0 { -1.0 } else { 1.0 };
        let mut z = q - p;
        if z > 0.5 {
            p += 1.0;
            z = q - p;
        }
        z = q * (pi * z).sin();
        if z == 0.0 {
            return sign * f64::INFINITY;
        }
        return sign * (pi / (z.abs() * stirf(q)));
    }
    // Γ near a pole at or just below x (the `small:` exit)
    let small = |x: f64, z: f64| if x == 0.0 { f64::INFINITY } else { z / ((1.0 + 0.5772156649015329 * x) * x) };
    let (mut x, mut z) = (x, 1.0);
    while x >= 3.0 {
        x -= 1.0;
        z *= x;
    }
    while x < 0.0 {
        if x > -1.0e-9 {
            return small(x, z);
        }
        z /= x;
        x += 1.0;
    }
    while x < 2.0 {
        if x < 1.0e-9 {
            return small(x, z);
        }
        z /= x;
        x += 1.0;
    }
    if x == 2.0 {
        return z;
    }
    x -= 2.0;
    z * polevl(x, &P) / polevl(x, &Q)
}

/// The regularised incomplete beta function I_x(a, b) (`TMath::BetaIncomplete(x, a, b)`, Cephes `incbet`):
/// 0 for a <= 0 or b <= 0 or x <= 0, 1 for x >= 1.
pub fn beta_incomplete(x: f64, a: f64, b: f64) -> f64 {
    let (aa, bb, xx) = (a, b, x);
    if aa <= 0.0 || bb <= 0.0 || xx <= 0.0 {
        return 0.0;
    }
    if xx >= 1.0 {
        return 1.0;
    }
    // reverse a and b if x is above the mean
    let flip = xx > aa / (aa + bb);
    let (a, b, xc, x) = if flip { (bb, aa, xx, 1.0 - xx) } else { (aa, bb, 1.0 - xx, xx) };
    let t = if flip && b * x <= 1.0 && x <= 0.95 {
        beta_series(a, b, x)
    } else {
        // the expansion that converges better
        let w = if x * (a + b - 2.0) - (a - 1.0) < 0.0 { beta_cf1(a, b, x) } else { beta_cf2(a, b, x) / xc };
        // times x^a (1-x)^b Γ(a+b) / (a Γ(a) Γ(b))
        let y = a * x.ln();
        let t = b * xc.ln();
        if a + b < MAXSTIR && y.abs() < MAXLOG && t.abs() < MAXLOG {
            let mut t = xc.powf(b);
            t *= x.powf(a);
            t /= a;
            t *= w;
            t * (gamma(a + b) / (gamma(a) * gamma(b)))
        } else {
            // in logarithms
            let mut y = y + (t + ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b));
            y += (w / a).ln();
            if y < MINLOG {
                0.0
            } else {
                y.exp()
            }
        }
    };
    if !flip {
        t
    } else if t <= MACHEP {
        1.0 - MACHEP
    } else {
        1.0 - t
    }
}

/// One step of the convergents p/q of a continued fraction: (p, q) <- (p + p' xk, q + q' xk).
fn cf_step(p: &mut [f64; 2], q: &mut [f64; 2], xk: f64) -> (f64, f64) {
    let (pk, qk) = (p[1] + p[0] * xk, q[1] + q[0] * xk);
    *p = [p[1], pk];
    *q = [q[1], qk];
    (pk, qk)
}

/// The two continued fractions of the incomplete beta integral (Cephes `incbcf` with `in_z = false`, `incbd` with
/// `in_z = true`): 300 terms at most, to 3 `MACHEP`.
fn beta_cf(a: f64, b: f64, x: f64, in_z: bool) -> f64 {
    // k1..k8 of Cephes; incbd runs in z = x/(1-x) and swaps the roles of b-1 and a+b
    let (mut k1, mut k3, mut k4, mut k5, mut k7, mut k8) = (a, a, a + 1.0, 1.0, a + 1.0, a + 2.0);
    let (mut k2, mut k6) = if in_z { (b - 1.0, a + b) } else { (a + b, b - 1.0) };
    let z = if in_z { x / (1.0 - x) } else { x };
    let (mut p, mut q) = ([0.0, 1.0], [1.0, 1.0]);
    let (mut ans, mut r) = (1.0, 1.0);
    let thresh = 3.0 * MACHEP;
    for _ in 0..300 {
        cf_step(&mut p, &mut q, -(z * k1 * k2) / (k3 * k4));
        let (pk, qk) = cf_step(&mut p, &mut q, (z * k5 * k6) / (k7 * k8));
        if qk != 0.0 {
            r = pk / qk;
        }
        let t = if r != 0.0 {
            let t = ((ans - r) / r).abs();
            ans = r;
            t
        } else {
            1.0
        };
        if t < thresh {
            break;
        }
        k1 += 1.0;
        k3 += 2.0;
        k4 += 2.0;
        k5 += 1.0;
        k7 += 2.0;
        k8 += 2.0;
        if in_z {
            k2 -= 1.0;
            k6 += 1.0;
        } else {
            k2 += 1.0;
            k6 -= 1.0;
        }
        if qk.abs() + pk.abs() > BIG {
            p = p.map(|v| v * BIGINV);
            q = q.map(|v| v * BIGINV);
        }
        if qk.abs() < BIGINV || pk.abs() < BIGINV {
            p = p.map(|v| v * BIG);
            q = q.map(|v| v * BIG);
        }
    }
    ans
}

/// Continued fraction #1 of the incomplete beta integral (Cephes `incbcf`).
fn beta_cf1(a: f64, b: f64, x: f64) -> f64 {
    beta_cf(a, b, x, false)
}

/// Continued fraction #2 of the incomplete beta integral (Cephes `incbd`).
fn beta_cf2(a: f64, b: f64, x: f64) -> f64 {
    beta_cf(a, b, x, true)
}

/// The power series of the incomplete beta integral, for small b x and x not near 1 (Cephes `pseries`).
fn beta_series(a: f64, b: f64, x: f64) -> f64 {
    let ai = 1.0 / a;
    let mut u = (1.0 - b) * x;
    let mut v = u / (a + 1.0);
    let t1 = v;
    let mut t = u;
    let mut n = 2.0;
    let mut s = 0.0;
    let z = MACHEP * ai;
    while v.abs() > z {
        u = (n - b) * x / n;
        t *= u;
        v = t / (a + n);
        s += v;
        n += 1.0;
    }
    s += t1;
    s += ai;
    let u = a * x.ln();
    if a + b < MAXSTIR && u.abs() < MAXLOG {
        let t = gamma(a + b) / (gamma(a) * gamma(b));
        s * t * x.powf(a)
    } else {
        let t = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + u + s.ln();
        if t < MINLOG {
            0.0
        } else {
            t.exp()
        }
    }
}

/// The regularised lower incomplete gamma function P(a, x) (`ROOT::Math::inc_gamma`, Cephes `igam`): 1 for a <= 0,
/// 0 for x <= 0.
pub fn gamma_p(a: f64, x: f64) -> f64 {
    if a <= 0.0 {
        return 1.0;
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x > 1.0 && x > a {
        return 1.0 - gamma_q(a, x);
    }
    // x^a e^-x / Γ(a)
    let ax = a * x.ln() - x - ln_gamma(a);
    if ax < -MAXLOG {
        return 0.0;
    }
    let ax = ax.exp();
    // power series
    let (mut r, mut c, mut ans) = (a, 1.0, 1.0);
    loop {
        r += 1.0;
        c *= x / r;
        ans += c;
        let more = c / ans > MACHEP;
        if !more {
            break;
        }
    }
    ans * ax / a
}

/// The regularised upper incomplete gamma function Q(a, x) = 1 - P(a, x) (Cephes `igamc`): 0 for a <= 0, 1 for
/// x <= 0.
fn gamma_q(a: f64, x: f64) -> f64 {
    if a <= 0.0 {
        return 0.0;
    }
    if x <= 0.0 {
        return 1.0;
    }
    if x < 1.0 || x < a {
        return 1.0 - gamma_p(a, x);
    }
    let ax = a * x.ln() - x - ln_gamma(a);
    if ax < -MAXLOG {
        return 0.0;
    }
    let ax = ax.exp();
    // continued fraction
    let mut y = 1.0 - a;
    let mut z = x + y + 1.0;
    let mut c = 0.0;
    let (mut p, mut q) = ([1.0, x + 1.0], [x, z * x]);
    let mut ans = p[1] / q[1];
    loop {
        c += 1.0;
        y += 1.0;
        z += 2.0;
        let yc = y * c;
        let pk = p[1] * z - p[0] * yc;
        let qk = q[1] * z - q[0] * yc;
        let t = if qk != 0.0 {
            let r = pk / qk;
            let t = ((ans - r) / r).abs();
            ans = r;
            t
        } else {
            1.0
        };
        p = [p[1], pk];
        q = [q[1], qk];
        if pk.abs() > BIG {
            p = p.map(|v| v * BIGINV);
            q = q.map(|v| v * BIGINV);
        }
        let more = t > MACHEP;
        if !more {
            break;
        }
    }
    ans * ax
}

/// erf(x) (Cephes `erf`).
fn erf(x: f64) -> f64 {
    const T: [f64; 5] = [
        9.60497373987051638749e0,
        9.00260197203842689217e1,
        2.23200534594684319226e3,
        7.00332514112805075473e3,
        5.55923013010394962768e4,
    ];
    const U: [f64; 5] = [
        3.35617141647503099647e1,
        5.21357949780152679795e2,
        4.59432382970980127987e3,
        2.26290000613890934246e4,
        4.92673942608635921086e4,
    ];
    if x.abs() > 1.0 {
        return 1.0 - erfc(x);
    }
    let z = x * x;
    x * polevl(z, &T) / p1evl(z, &U)
}

/// erfc(x) (`TMath::Erfc`, Cephes `erfc`).
pub fn erfc(a: f64) -> f64 {
    const P: [f64; 9] = [
        2.46196981473530512524e-10,
        5.64189564831068821977e-1,
        7.46321056442269912687e0,
        4.86371970985681366614e1,
        1.96520832956077098242e2,
        5.26445194995477358631e2,
        9.34528527171957607540e2,
        1.02755188689515710272e3,
        5.57535335369399327526e2,
    ];
    const Q: [f64; 8] = [
        1.32281951154744992508e1,
        8.67072140885989742329e1,
        3.54937778887819891062e2,
        9.75708501743205489753e2,
        1.82390916687909736289e3,
        2.24633760818710981792e3,
        1.65666309194161350182e3,
        5.57535340817727675546e2,
    ];
    const R: [f64; 6] = [
        5.64189583547755073984e-1,
        1.27536670759978104416e0,
        5.01905042251180477414e0,
        6.16021097993053585195e0,
        7.40974269950448939160e0,
        2.97886665372100240670e0,
    ];
    const S: [f64; 6] = [
        2.26052863220117276590e0,
        9.39603524938001434673e0,
        1.20489539808096656605e1,
        1.70814450747565897222e1,
        9.60896809063285878198e0,
        3.36907645100081516050e0,
    ];
    // underflow: erfc is 0 (2 for negative a)
    let under = if a < 0.0 { 2.0 } else { 0.0 };
    let x = a.abs();
    if x < 1.0 {
        return 1.0 - erf(a);
    }
    let z = -a * a;
    if z < -MAXLOG {
        return under;
    }
    let z = z.exp();
    let (p, q) = if x < 8.0 { (polevl(x, &P), p1evl(x, &Q)) } else { (polevl(x, &R), p1evl(x, &S)) };
    let mut y = (z * p) / q;
    if a < 0.0 {
        y = 2.0 - y;
    }
    if y == 0.0 {
        under
    } else {
        y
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
/// whose quantile is taken as 0, as ROOT does) and for a negative background. It is also 0 when p is too small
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
        // ROOT's edges: no probability, no quantile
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
