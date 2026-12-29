"""Poisson errors and significances in pure Python, matching ``src/stats.rs`` and ``src/shapes.rs``."""

from __future__ import annotations

import math
from collections.abc import Callable, Sequence
from functools import lru_cache

_GARWOOD_ALPHA = 1.0 - 0.682689492137086

# The gamma series needs about 9 sqrt(n) terms. Beyond this count the large-n formulas are as good and take no time.
_LARGE_COUNT = 1e8


def _continued_fraction(b0: float, term_fn: Callable[[float], tuple[float, float]]) -> float:
    """Evaluate ``b0 + a1/(b1 + a2/(b2 + ...))`` with ``term_fn(n) = (a_n, b_n)`` by the modified Lentz method."""
    tiny = 1e-300  # stands in for a zero denominator
    val = c = b0 or tiny
    d = 0.0
    for n in range(1, 200_000):
        a_n, b_n = term_fn(float(n))
        d = 1.0 / (b_n + a_n * d or tiny)
        c = b_n + a_n / c or tiny
        step = c * d
        val *= step
        if abs(step - 1.0) <= 2.220446049250313e-16:
            break
    return val


def _gamma_p(a: float, x: float) -> float:
    """Regularized lower incomplete gamma function P(a, x)."""
    if a <= 0.0:
        return 1.0
    if x <= 0.0:
        return 0.0
    if math.isinf(x):
        return 1.0
    ln_front = a * math.log(x) - x - math.lgamma(a)
    if x < a + 1.0:
        term = 1.0
        total = 1.0
        k = a
        for _ in range(100_000):
            k += 1.0
            term *= x / k
            total += term
            if term <= total * 1e-16:
                break
        res = math.exp(ln_front - math.log(a)) * total
        return min(max(res, 0.0), 1.0)
    frac = _continued_fraction(x + 1.0 - a, lambda n: (-n * (n - a), x + 2.0 * n + 1.0 - a))
    q = math.exp(ln_front) / frac
    return min(max(1.0 - q, 0.0), 1.0)


@lru_cache(maxsize=4096)
def _gamma_quantile(p: float, a: float) -> float:
    """Solve P(a, x) = p by bisection."""
    lo = 0.0
    hi = a + 20.0 * math.sqrt(max(a, 1.0)) + 20.0
    while _gamma_p(a, hi) < p:
        hi *= 2.0
    for _ in range(100):
        mid = 0.5 * (lo + hi)
        if mid in (lo, hi):
            break
        if _gamma_p(a, mid) < p:
            lo = mid
        else:
            hi = mid
    return 0.5 * (lo + hi)


def _beta_left(x: float, y: float, a: float, b: float) -> float:
    def term(n: float) -> tuple[float, float]:
        m = math.floor(0.5 * n)
        if n % 2.0 == 0.0:
            d_n = m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m))
        else:
            d_n = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0))
        return (d_n, 1.0)

    frac = _continued_fraction(1.0, term)
    ln_front = a * math.log(x) + b * math.log(y) + math.lgamma(a + b) - math.lgamma(a) - math.lgamma(b)
    val = math.exp(ln_front - math.log(a * frac))
    return 0.0 if val < 2.2250738585072014e-308 else min(val, 1.0)


def _beta_incomplete(x: float, a: float, b: float) -> float:
    """Regularized incomplete beta function I_x(a, b)."""
    if a <= 0.0 or b <= 0.0 or x <= 0.0:
        return 0.0
    if x >= 1.0:
        return 1.0
    y = 1.0 - x
    if x <= (a + 1.0) / (a + b + 2.0):
        return _beta_left(x, y, a, b)
    return max(0.0, 1.0 - _beta_left(y, x, b, a))


# Acklam's rational approximation of the normal quantile: numerator and denominator, highest power first.
_CENTRAL = (
    (
        -3.969683028665376e01,
        2.209460984245205e02,
        -2.759285104469687e02,
        1.383577518672690e02,
        -3.066479806614716e01,
        2.506628277459239e00,
    ),
    (
        -5.447609879822406e01,
        1.615858368580409e02,
        -1.556989798598866e02,
        6.680131188771972e01,
        -1.328068155288572e01,
        1.0,
    ),
)
_TAIL = (
    (
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e00,
        -2.549732539343734e00,
        4.374664141464968e00,
        2.938163982698783e00,
    ),
    (7.784695709041462e-03, 3.224671290700398e-01, 2.445134137142996e00, 3.754408661907416e00, 1.0),
)


def _polynomial(coefficients: Sequence[float], x: float) -> float:
    total = 0.0
    for c in coefficients:
        total = total * x + c
    return total


def _normal_quantile(p: float) -> float:
    """Standard normal quantile Phi^{-1}(p) via Acklam's approximation + Halley refinement."""
    if not 0.0 < p < 1.0:
        return 0.0
    if 0.02425 <= p <= 1.0 - 0.02425:
        q = p - 0.5
        x = _polynomial(_CENTRAL[0], q * q) * q / _polynomial(_CENTRAL[1], q * q)
    else:
        q = math.sqrt(-2.0 * math.log(p if p < 0.5 else 1.0 - p))
        x = _polynomial(_TAIL[0], q) / _polynomial(_TAIL[1], q)
        x = x if p < 0.5 else -x
    inv_sqrt2 = 1.0 / math.sqrt(2.0)
    sqrt_two_pi = math.sqrt(2.0 * math.pi)
    for _ in range(3):
        err = 0.5 * math.erfc(-x * inv_sqrt2) - p
        u = err * sqrt_two_pi * math.exp(0.5 * x * x)
        x -= u / (1.0 + 0.5 * x * u)
    return x


def garwood_errors(n: float) -> tuple[float, float]:
    """Exact 68.27% CL Poisson (Garwood) lower and upper errors ``(err_lo, err_hi)``."""
    if not math.isfinite(n) or n < 0.0:
        return (0.0, 0.0)
    if n > _LARGE_COUNT:
        return (math.sqrt(n), 1.0 + math.sqrt(n + 1.0))
    lo = n - _gamma_quantile(0.5 * _GARWOOD_ALPHA, float(n)) if n > 0.0 else 0.0
    hi = _gamma_quantile(1.0 - 0.5 * _GARWOOD_ALPHA, float(n) + 1.0) - n
    return (max(0.0, lo), max(0.0, hi))


def _asymptotic_significance(n: float, bkg: float, err: float) -> float:
    """Size of the profile-likelihood significance of Cowan et al. (2011), with a Gaussian background uncertainty."""
    s2 = err * err
    if s2 <= 0.0:
        val = 2.0 * bkg if n == 0.0 else 2.0 * (n * math.log(n / bkg) - (n - bkg))
    elif n == 0.0:
        val = 2.0 * (bkg - (bkg * bkg / s2) * math.log(1.0 + s2 / bkg))
    else:
        # Eq. (25), the profile likelihood with an auxiliary measurement
        tot = bkg + s2
        term1 = n * math.log(n * tot / (bkg * bkg + n * s2))
        term2 = (bkg * bkg / s2) * math.log(1.0 + s2 * (n - bkg) / (bkg * tot))
        val = 2.0 * (term1 - term2)
    return math.sqrt(max(0.0, val))


def _tail_probability(n: float, bkg: float, err: float) -> float:
    """Probability of a count at least as far from *bkg* as *n*, averaged over the Gamma-distributed background."""
    excess = n > bkg
    if err <= 0.0 or (bkg / err) > 1e4:
        return _gamma_p(n, bkg) if excess else 1.0 - _gamma_p(n + 1.0, bkg)
    tau = bkg / (err * err)
    n_off = tau * bkg
    if excess:
        return _beta_incomplete(1.0 / (1.0 + tau), n, n_off + 1.0)
    return _beta_incomplete(tau / (1.0 + tau), n_off + 1.0, n + 1.0)


def compute_significance(
    obs: float,
    bkg: float,
    bkg_err: float = 0.0,
    *,
    method: str = "cousins_highland",
) -> float:
    """Compute signed per-bin data-vs-background significance.

    Methods
    -------
    - ``"cousins_highland"`` (default): Exact Cousins-Highland / Choudalakis-Casadei (arXiv:1111.2062)
      marginalized Gamma-Poisson binomial tail converted to signed Gaussian sigma (exact Poisson limit
      when ``bkg_err <= 0``).
    - ``"asymptotic"``: Signed Cowan et al. (2011) profile-likelihood significance with Gaussian
      background uncertainty.
    - ``"pull"``: Standardized pull ``(obs - bkg) / sqrt(sigma_obs^2 + bkg_err^2)`` using asymmetric
      Garwood errors on ``obs``.
    """
    if not (math.isfinite(obs) and math.isfinite(bkg) and math.isfinite(bkg_err)):
        return 0.0
    if bkg <= 0.0 or obs == bkg:
        return 0.0

    m = method.strip().lower().replace("-", "_")
    n = max(obs, 0.0)
    err = max(0.0, bkg_err)

    if m == "pull":
        g_lo, g_hi = garwood_errors(n)
        denom = math.hypot(g_lo if obs > bkg else g_hi, err)
        return (obs - bkg) / denom if denom > 0.0 else 0.0

    # The exact tail is not computed for huge counts, and it can underflow for tiny probabilities.
    p = 0.0 if m == "asymptotic" or max(n, bkg) > _LARGE_COUNT else _tail_probability(n, bkg, err)
    if p <= 0.0:
        sign = 1.0 if obs > bkg else -1.0
        return sign * _asymptotic_significance(n, bkg, err)
    if p >= 0.5:
        return 0.0
    z = _normal_quantile(p)
    return max(0.0, -z) if n > bkg else min(0.0, z)
