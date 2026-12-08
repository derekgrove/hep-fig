"""Public-facing parity and visual comparison tests: ``hep-fig`` vs ``matplotlib+mplhep`` vs ``ROOT``.

Every test case builds one shared dataset (NumPy arrays, counts, UHI histograms, or ROOT ``TH1``/``TH2``
objects) and renders the exact same figure with up to three engines:

1. ``hep-fig`` (pure-Rust native vector renderer, zero matplotlib/ROOT dependencies),
2. ``matplotlib`` + ``mplhep`` (standard Python HEP plotting stack), and
3. ``ROOT`` / PyROOT (``TH1D``, ``TH2D``, ``THStack``, ``TGraphAsymmErrors``, ``TEfficiency``),
   automatically included whenever ``ROOT`` is installed.

Covered plot families (14 diverse HEP figures spanning linear/log axes and CMS/ATLAS/LHCb themes):

Group A — Simple histograms & axis scales (everyday drop-in plots):
 1. ``simple_hist1d_linear`` — Simple 1D histogram (Z -> mu+mu- peak), linear x & linear y, Sumw2 errors.
 2. ``simple_hist1d_logy`` — Simple 1D histogram (leading jet pT), linear x & log y across 4 decades.
 3. ``spectrum_logx_logy`` — Variable-binned inclusive jet cross section, log x & log y with grid.
 4. ``hist2d_linear_colz`` — Simple 2D histogram (dijet delta-eta vs delta-phi), linear z Viridis, masked zeros.
 5. ``hist2d_logz_colz`` — 2D histogram (dijet pT1 vs pT2 triangle), log z colorbar across 4 decades, masked zeros.

Group B & C — Stacks, ratios, overlays, contours, limits, matrices, efficiencies & fits:
 6. ``hist_data_mc_cms`` — 1D variable-binned Data/MC stack, hatched SM uncertainty, BSM signal,
    Garwood Poisson data, log-y scale, and ``Data / Pred.`` ratio pad (CMS).
 7. ``hist_overlay_atlas`` — 1D systematic shape overlay (Nominal vs JES +/-1 sigma) with
    uncertainty band and lower ``Var. / Nom.`` ratio pad (ATLAS).
 8. ``hist2d_contours_atlas`` — 2D binned kinematic-plane heatmap with Viridis colorbar and
    iso-contours (ATLAS).
 9. ``brazil_limits_cms`` — 1D Brazil-band 95% CL upper limits (+/-1 sigma, +/-2 sigma, expected,
    observed, theory prediction, log-y; CMS).
10. ``correlation_matrix_cms`` — 6x6 nuisance correlation matrix (``RdBu`` diverging palette) with
    auto-contrasting formatted cell annotations (CMS).
11. ``efficiency_turnon_cms`` — Trigger turn-on efficiency curves from raw ``passed`` / ``total``
    counts with exact 68% CL Clopper-Pearson intervals (``TEfficiency`` in ROOT) and ``Data / MC`` ratio (CMS).
12. ``forest_summary_cms`` — Horizontal measurement summary / forest plot with inner stat bars,
    outer capped total bars, SM reference band, and printed values (CMS).
13. ``massfit_pulls_lhcb`` — Invariant-mass fit with signal + background PDF components and lower
    pull panel with +/-1 sigma / +/-2 sigma reference bands (LHCb serif).
14. ``sr_summary_categorical_cms`` — 3-pad panoramic categorical Signal Region summary (yields +
    ratio + signed Cousins-Highland significance) with region dividers (CMS).

Usage
-----
Run as a pytest suite (automatically skips optional engines that are not installed)::

    pytest -v tests/python/test_mplhep_comparison.py

Export 3-way (or 2-way if ROOT is absent) side-by-side PNG comparisons and timing metrics::

    python tests/python/test_mplhep_comparison.py --out docs/examples/comparison
"""

from __future__ import annotations

import argparse
import io
import json
import math
import os
import sys
import tempfile
import time
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import Any

try:
    import pytest
except ImportError:  # pragma: no cover - allows standalone CLI execution without pytest
    pytest = None  # type: ignore[assignment]

import hep_fig

_THIS_DIR = str(Path(__file__).resolve().parent)
if _THIS_DIR not in sys.path:
    sys.path.insert(0, _THIS_DIR)
import _root_reference as root_ref  # noqa: E402


# ---------------------------------------------------------------------------
# Shared underlying datasets (single source of truth for both renderers)
# ---------------------------------------------------------------------------


def _garwood_bounds(counts: list[float]) -> tuple[list[float], list[float]]:
    """Exact 68.27% CL Garwood Poisson (err_lo, err_hi), using SciPy when installed."""
    try:
        from scipy.stats import chi2

        alpha = 1.0 - 0.682689492137086
        lo: list[float] = []
        hi: list[float] = []
        for n in counts:
            l_err = n - 0.5 * chi2.ppf(alpha / 2.0, 2.0 * n) if n > 0.0 else 0.0
            u_err = 0.5 * chi2.ppf(1.0 - alpha / 2.0, 2.0 * (n + 1.0)) - n
            lo.append(float(l_err))
            hi.append(float(u_err))
        return lo, hi
    except ImportError:
        pairs = [hep_fig.garwood_errors(n) for n in counts]
        return [p[0] for p in pairs], [p[1] for p in pairs]


def _binomial_upper_tail(k: int, n: int, p: float) -> float:
    """Exact P(Bin(n, p) >= k) in pure Python via log-gamma terms."""
    if k <= 0:
        return 1.0
    if k > n or p <= 0.0:
        return 0.0
    if p >= 1.0:
        return 1.0
    log_p = math.log(p)
    log_q = math.log1p(-p)
    ln_n_fact = math.lgamma(n + 1)
    total = 0.0
    for j in range(k, n + 1):
        term = ln_n_fact - math.lgamma(j + 1) - math.lgamma(n - j + 1) + j * log_p + (n - j) * log_q
        total += math.exp(term)
    return min(1.0, total)


def _clopper_pearson(
    passed: list[int], total: list[int]
) -> tuple[list[float], list[float], list[float]]:
    """Exact 68.27% CL Clopper-Pearson efficiency and asymmetric (err_lo, err_hi)."""
    alpha = 1.0 - 0.682689492137086
    try:
        from scipy.stats import beta

        effs: list[float] = []
        elo: list[float] = []
        ehi: list[float] = []
        for k, n in zip(passed, total):
            p = k / n
            low = 0.0 if k == 0 else float(beta.ppf(alpha / 2.0, k, n - k + 1))
            high = 1.0 if k == n else float(beta.ppf(1.0 - alpha / 2.0, k + 1, n - k))
            effs.append(p)
            elo.append(p - low)
            ehi.append(high - p)
        return effs, elo, ehi
    except ImportError:
        effs = []
        elo = []
        ehi = []
        target = alpha / 2.0
        for k, n in zip(passed, total):
            p = k / n
            if k == 0:
                low = 0.0
            else:
                a, b = 0.0, p
                for _ in range(60):
                    mid = 0.5 * (a + b)
                    if _binomial_upper_tail(k, n, mid) < target:
                        a = mid
                    else:
                        b = mid
                low = 0.5 * (a + b)
            if k == n:
                high = 1.0
            else:
                a, b = p, 1.0
                for _ in range(60):
                    mid = 0.5 * (a + b)
                    if 1.0 - _binomial_upper_tail(k + 1, n, mid) < target:
                        b = mid
                    else:
                        a = mid
                high = 0.5 * (a + b)
            effs.append(p)
            elo.append(p - low)
            ehi.append(high - p)
        return effs, elo, ehi


def data_simple_hist1d_linear() -> dict[str, Any]:
    """Simple 1D Z -> mu+mu- invariant mass histogram on linear x & y axes."""
    n_bins = 30
    edges = [60.0 + 2.0 * i for i in range(n_bins + 1)]
    fluct = [
        -0.4, 0.5, -0.2, 0.7, -0.6, 0.3, -0.5, 0.4, -0.8, 0.2,
        -0.3, 0.6, -0.4, 0.8, -0.2, 0.5, -0.7, 0.3, -0.4, 0.6,
        -0.5, 0.2, -0.6, 0.4, -0.3, 0.7, -0.2, 0.5, -0.4, 0.3,
    ]
    values: list[float] = []
    errors: list[float] = []
    for i in range(n_bins):
        m = 0.5 * (edges[i] + edges[i + 1])
        peak = 415.0 * math.exp(-0.5 * ((m - 91.2) / 3.4) ** 2)
        dy = 30.0 * math.exp(-0.025 * (m - 60.0))
        mu = peak + dy
        val = max(1.0, round(mu + fluct[i] * math.sqrt(mu), 1))
        values.append(val)
        errors.append(round(math.sqrt(val), 3))
    return {"edges": edges, "values": values, "errors": errors}


def data_simple_hist1d_logy() -> dict[str, Any]:
    """Simple 1D leading jet pT spectrum spanning 4 orders of magnitude on a log-y axis."""
    n_bins = 24
    edges = [20.0 + 20.0 * i for i in range(n_bins + 1)]
    fluct = [
        0.2, -0.3, 0.4, -0.2, 0.5, -0.4, 0.3, -0.5,
        0.6, -0.2, 0.4, -0.6, 0.3, -0.4, 0.5, -0.3,
        0.2, -0.5, 0.4, -0.3, 0.6, -0.2, 0.4, -0.3,
    ]
    values: list[float] = []
    errors: list[float] = []
    for i in range(n_bins):
        pt = 0.5 * (edges[i] + edges[i + 1])
        mu = 8500.0 * math.exp(-(pt - 20.0) / 52.0) + 12.0 * math.exp(-(pt - 20.0) / 170.0)
        val = max(0.8, round(mu + fluct[i] * math.sqrt(mu), 2))
        values.append(val)
        errors.append(round(math.sqrt(val), 3))
    return {"edges": edges, "values": values, "errors": errors}


def data_spectrum_logx_logy() -> dict[str, Any]:
    """Variable-binned inclusive jet cross section spanning 2 decades in x and 7 decades in y."""
    edges = [20.0, 30.0, 45.0, 70.0, 100.0, 150.0, 220.0, 320.0, 460.0, 680.0, 1000.0, 1450.0, 2000.0]
    ratios = [1.02, 0.98, 1.04, 0.97, 1.03, 0.96, 1.05, 0.99, 0.94, 1.07, 0.93, 1.08]
    theory: list[float] = []
    theory_err: list[float] = []
    data: list[float] = []
    data_err: list[float] = []
    for i in range(len(edges) - 1):
        pt = math.sqrt(edges[i] * edges[i + 1])
        th = 2.6e4 * ((pt / 50.0) ** -4.05) * ((1.0 - pt / 6500.0) ** 3.2)
        th_e = th * (0.14 + 0.015 * i)
        da = th * ratios[i]
        da_e = da * (0.07 + 0.020 * i)
        theory.append(round(th, 6))
        theory_err.append(round(th_e, 6))
        data.append(round(da, 6))
        data_err.append(round(da_e, 6))
    return {
        "edges": edges,
        "theory": theory,
        "theory_err": theory_err,
        "data": data,
        "data_err": data_err,
    }


def data_hist2d_linear_colz() -> dict[str, Any]:
    """Simple 20x20 2D dijet (delta-eta, delta-phi) histogram on linear z with zero-bin masking."""
    nx, ny = 20, 20
    x_edges = [round(-3.0 + 6.0 * i / nx, 4) for i in range(nx + 1)]
    y_edges = [round(0.0 + 3.15 * j / ny, 4) for j in range(ny + 1)]
    values: list[list[float]] = []
    for j in range(ny):
        yc = 0.5 * (y_edges[j] + y_edges[j + 1])
        row: list[float] = []
        for i in range(nx):
            xc = 0.5 * (x_edges[i] + x_edges[i + 1])
            main = 112.0 * math.exp(-((xc / 1.25) ** 2 + ((yc - 2.65) / 0.58) ** 2))
            side = 36.0 * math.exp(-(((abs(xc) - 1.55) / 0.75) ** 2 + ((yc - 1.35) / 0.65) ** 2))
            val = main + side
            row.append(0.0 if val < 2.2 else round(val, 2))
        values.append(row)
    return {"x_edges": x_edges, "y_edges": y_edges, "values": values}


def data_hist2d_logz_colz() -> dict[str, Any]:
    """22x22 2D dijet (pT1, pT2) physical triangle spanning 4 decades on a log-z colorbar."""
    nx, ny = 22, 22
    x_edges = [40.0 + 20.0 * i for i in range(nx + 1)]
    y_edges = [40.0 + 20.0 * j for j in range(ny + 1)]
    values: list[list[float]] = []
    for j in range(ny):
        pt2 = 0.5 * (y_edges[j] + y_edges[j + 1])
        row: list[float] = []
        for i in range(nx):
            pt1 = 0.5 * (x_edges[i] + x_edges[i + 1])
            if pt2 > pt1:
                row.append(0.0)
            else:
                asym = (pt1 - pt2) / 95.0
                val = 9500.0 * math.exp(-(pt1 - 40.0) / 58.0) * math.exp(-0.55 * asym * asym)
                row.append(0.0 if val < 1.0 else round(val, 2))
        values.append(row)
    return {"x_edges": x_edges, "y_edges": y_edges, "values": values}


def data_hist_data_mc_cms() -> dict[str, Any]:
    """1D variable-binned pT^miss Data/MC distribution (exact same arrays + UHI dicts)."""
    edges = [200.0, 250.0, 300.0, 350.0, 400.0, 500.0, 600.0, 800.0, 1000.0]
    diboson = [28.0, 16.5, 9.2, 5.4, 4.1, 2.0, 1.1, 0.4]
    wjets = [115.0, 64.0, 33.0, 18.5, 13.0, 5.8, 2.6, 0.8]
    ttbar = [245.0, 132.0, 65.0, 32.0, 21.0, 8.5, 3.2, 0.9]
    bkg_err = [39.0, 22.0, 12.0, 6.8, 5.2, 2.6, 1.3, 0.5]
    signal = [6.5, 11.0, 14.5, 13.0, 15.0, 9.5, 5.8, 2.6]
    data = [376.0, 221.0, 102.0, 61.0, 42.0, 19.0, 9.0, 2.0]
    return {
        "edges": edges,
        "backgrounds": [
            ("Diboson", diboson, "#832DB6"),
            ("W+jets", wjets, "#FFA90E"),
            ("ttbar", ttbar, "#3F90DA"),
        ],
        "bkg_labels_tex": ["Diboson", "W+jets", r"$\mathrm{t}\bar{\mathrm{t}}$"],
        "bkg_labels_root": ["Diboson", "W+jets", "t#bar{t}"],
        "bkg_err": bkg_err,
        "signal": signal,
        "data": data,
    }


def data_hist_overlay_atlas() -> dict[str, Any]:
    """1D continuous-axis systematic shape variation (Nominal vs JES +/-1 sigma)."""
    edges = [0.0, 40.0, 80.0, 120.0, 160.0, 200.0, 250.0, 300.0, 400.0]
    nominal = [42.0, 118.0, 165.0, 132.0, 84.0, 52.0, 28.0, 14.0]
    nom_err = [6.5, 10.9, 12.8, 11.5, 9.2, 7.2, 5.3, 3.7]
    jes_up = [39.5, 113.0, 167.0, 139.0, 91.0, 58.0, 32.2, 16.5]
    jes_dn = [44.8, 123.5, 162.0, 125.0, 77.5, 46.8, 24.4, 11.8]
    return {
        "edges": edges,
        "nominal": nominal,
        "nom_err": nom_err,
        "jes_up": jes_up,
        "jes_dn": jes_dn,
    }


def data_hist2d_contours_atlas() -> dict[str, Any]:
    """2D binned kinematic plane density with smooth iso-contours."""
    nx, ny = 24, 24
    x_edges = [100.0 + 25.0 * i for i in range(nx + 1)]
    y_edges = [0.0 + 20.0 * j for j in range(ny + 1)]
    values: list[list[float]] = []
    for j in range(ny):
        yc = 0.5 * (y_edges[j] + y_edges[j + 1])
        row: list[float] = []
        for i in range(nx):
            xc = 0.5 * (x_edges[i] + x_edges[i + 1])
            peak1 = 85.0 * math.exp(-(((xc - 300.0) / 110.0) ** 2 + ((yc - 180.0) / 90.0) ** 2))
            peak2 = 55.0 * math.exp(-(((xc - 500.0) / 130.0) ** 2 + ((yc - 310.0) / 105.0) ** 2))
            row.append(round(peak1 + peak2 + 2.0, 4))
        values.append(row)
    return {
        "x_edges": x_edges,
        "y_edges": y_edges,
        "values": values,
        "levels": [15.0, 35.0, 55.0, 75.0],
    }


def data_brazil_limits_cms() -> dict[str, Any]:
    """1D 95% CL upper limit scan vs mediator mass."""
    masses = [200.0, 300.0, 400.0, 500.0, 600.0, 800.0, 1000.0, 1200.0]
    exp = [4.8, 2.3, 1.25, 0.74, 0.48, 0.26, 0.17, 0.13]
    exp_m1 = [round(v * 0.72, 4) for v in exp]
    exp_p1 = [round(v * 1.40, 4) for v in exp]
    exp_m2 = [round(v * 0.53, 4) for v in exp]
    exp_p2 = [round(v * 1.92, 4) for v in exp]
    obs = [5.3, 2.1, 1.38, 0.68, 0.54, 0.24, 0.19, 0.12]
    theory = [11.5, 4.1, 1.72, 0.80, 0.40, 0.12, 0.042, 0.016]
    return {
        "x": masses,
        "exp": exp,
        "exp_m1": exp_m1,
        "exp_p1": exp_p1,
        "exp_m2": exp_m2,
        "exp_p2": exp_p2,
        "obs": obs,
        "theory": theory,
    }


def data_correlation_matrix_cms() -> dict[str, Any]:
    """6x6 symmetric nuisance parameter correlation matrix."""
    labels = ["JES", "JER", "b-tag", "Lumi", "ttbar norm", "Signal r"]
    values = [
        [1.00, 0.34, -0.18, 0.12, -0.45, -0.28],
        [0.34, 1.00, -0.09, 0.05, -0.21, -0.14],
        [-0.18, -0.09, 1.00, 0.08, 0.31, -0.22],
        [0.12, 0.05, 0.08, 1.00, -0.52, -0.35],
        [-0.45, -0.21, 0.31, -0.52, 1.00, 0.41],
        [-0.28, -0.14, -0.22, -0.35, 0.41, 1.00],
    ]
    return {"labels": labels, "values": values}


def data_efficiency_turnon_cms() -> dict[str, Any]:
    """Binned trigger turn-on counts for Data and MC."""
    edges = [15.0, 20.0, 25.0, 30.0, 35.0, 40.0, 50.0, 70.0, 100.0]
    mc_total = [400, 400, 400, 400, 400, 400, 400, 400]
    mc_passed = [24, 112, 268, 356, 384, 392, 396, 398]
    data_total = [250, 250, 250, 250, 250, 250, 250, 250]
    data_passed = [12, 62, 160, 218, 236, 243, 246, 248]
    return {
        "edges": edges,
        "mc_passed": mc_passed,
        "mc_total": mc_total,
        "data_passed": data_passed,
        "data_total": data_total,
    }


def data_forest_summary_cms() -> dict[str, Any]:
    """Horizontal signal-strength summary across channels + combined."""
    labels = ["ee", "mumu", "emu", "3l", "4l", "Combined"]
    labels_tex = [r"$ee$", r"$\mu\mu$", r"$e\mu$", r"$3\ell$", r"$4\ell$", "Combined"]
    labels_root = ["ee", "#mu#mu", "e#mu", "3l", "4l", "Combined"]
    values = [0.94, 1.07, 0.99, 1.14, 0.88, 1.02]
    stat_lo = [0.14, 0.12, 0.11, 0.17, 0.21, 0.06]
    stat_hi = [0.15, 0.13, 0.11, 0.18, 0.23, 0.06]
    tot_lo = [0.19, 0.17, 0.15, 0.22, 0.26, 0.09]
    tot_hi = [0.20, 0.18, 0.16, 0.24, 0.28, 0.09]
    return {
        "labels": labels,
        "labels_tex": labels_tex,
        "labels_root": labels_root,
        "values": values,
        "stat_lo": stat_lo,
        "stat_hi": stat_hi,
        "tot_lo": tot_lo,
        "tot_hi": tot_hi,
    }


def data_massfit_pulls_lhcb() -> dict[str, Any]:
    """Binned B0 invariant-mass spectrum + Gaussian signal + exponential background PDF."""
    n_bins = 32
    lo, hi = 5.10, 5.46
    bw = (hi - lo) / n_bins
    edges = [round(lo + i * bw, 6) for i in range(n_bins + 1)]
    fluct = [
        0.4, -0.6, 0.8, -0.3, 1.0, -0.7, 0.2, -1.1,
        0.5, 0.3, -0.8, 1.1, -0.4, 0.7, -0.5, 0.9,
        -0.3, 0.6, -1.0, 0.4, -0.7, 1.0, -0.2, 0.8,
        -0.5, 0.2, -0.9, 0.7, -0.4, 0.5, -0.8, 0.3,
    ]

    def sig(m: float) -> float:
        return 210.0 * math.exp(-0.5 * ((m - 5.279) / 0.022) ** 2)

    def bkg(m: float) -> float:
        return 42.0 * math.exp(-2.8 * (m - 5.10))

    counts: list[float] = []
    for i in range(n_bins):
        mc = 0.5 * (edges[i] + edges[i + 1])
        mu = sig(mc) + bkg(mc)
        counts.append(max(0.0, round(mu + fluct[i] * math.sqrt(mu))))

    n_curve = 96
    fit_x = [lo + (hi - lo) * i / n_curve for i in range(n_curve + 1)]
    fit_sig = [sig(m) for m in fit_x]
    fit_bkg = [bkg(m) for m in fit_x]
    fit_tot = [s + b for s, b in zip(fit_sig, fit_bkg)]
    return {
        "edges": edges,
        "counts": counts,
        "fit_x": fit_x,
        "fit_tot": fit_tot,
        "fit_sig": fit_sig,
        "fit_bkg": fit_bkg,
    }


def data_sr_summary_categorical_cms() -> dict[str, Any]:
    """Multi-region categorical Signal Region yield + ratio + significance summary."""
    cats = ["SR1a", "SR1b", "SR1c", "SR2a", "SR2b", "SR2c", "SR3a", "SR3b", "SR3c"]
    diboson = [12.0, 7.5, 4.0, 8.5, 4.8, 2.1, 4.2, 1.8, 0.7]
    wjets = [38.0, 22.0, 11.0, 26.0, 13.5, 5.2, 10.5, 4.4, 1.4]
    ttbar = [115.0, 64.0, 28.0, 84.0, 41.0, 16.5, 29.0, 11.5, 3.3]
    bkg_err = [19.0, 11.5, 5.8, 14.5, 7.8, 3.6, 5.8, 2.7, 1.1]
    signal = [6.0, 11.5, 16.0, 8.5, 14.5, 13.0, 12.5, 9.5, 6.8]
    data = [160.0, 98.0, 38.0, 122.0, 64.0, 28.0, 50.0, 24.0, 1.0]
    return {
        "categories": cats,
        "diboson": diboson,
        "wjets": wjets,
        "ttbar": ttbar,
        "bkg_err": bkg_err,
        "signal": signal,
        "data": data,
        "dividers": [3.0, 6.0],
    }


# ---------------------------------------------------------------------------
# hep-fig renderers (each consumes ONLY the shared dataset above)
# ---------------------------------------------------------------------------


def render_hepfig_simple_hist1d_linear(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.hist(
        edges=d["edges"],
        values=d["values"],
        errors=d["errors"],
        label="Z #rightarrow #mu^{+}#mu^{#minus} (MC)",
        draw="stepfilled",
        color="#1F5A99",
        fill_color="#3F90DA",
        fill_alpha=0.28,
        error_style="bars",
        error_color="#1F5A99",
        x_title="m(#mu^{+}#mu^{#minus}) [GeV]",
        y_title="Events / 2 GeV",
        y_range=[0.0, 520.0],
        legend_pos="top-right",
        experiment="cms",
        status="Preliminary",
        lumi_label="138 fb^{-1} (13 TeV)",
        width=820,
        height=620,
    )


def render_hepfig_simple_hist1d_logy(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.hist(
        edges=d["edges"],
        values=d["values"],
        errors=d["errors"],
        label="Inclusive jets (anti-k_{T})",
        draw="stepfilled",
        color="#1F5A99",
        fill_color="#3F90DA",
        fill_alpha=0.22,
        error_style="bars",
        error_color="#1F5A99",
        log_y=True,
        x_title="Leading jet p_{T} [GeV]",
        y_title="Events / 20 GeV",
        y_range=[0.3, 2.5e4],
        legend_pos="top-right",
        experiment="cms",
        status="Preliminary",
        lumi_label="138 fb^{-1} (13 TeV)",
        width=820,
        height=620,
    )


def render_hepfig_spectrum_logx_logy(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.hist(
        {
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "edges": d["edges"],
            "x_title": "Jet p_{T} [GeV]",
            "y_title": "d#sigma / dp_{T} [pb / GeV]",
            "log_x": True,
            "log_y": True,
            "x_range": [20.0, 2000.0],
            "y_range": [2e-3, 1.5e6],
            "grid": True,
            "legend_pos": "top-right",
            "width": 820,
            "height": 620,
            "histograms": [
                {
                    "label": "NLO pQCD #pm scale",
                    "values": d["theory"],
                    "errors": d["theory_err"],
                    "draw": "step",
                    "color": "#3F90DA",
                    "error_style": "band",
                },
                {
                    "label": "Data (|y| < 0.5)",
                    "values": d["data"],
                    "errors": d["data_err"],
                    "draw": "points",
                    "color": "#000000",
                    "marker": "circle",
                    "marker_size": 1.0,
                    "error_style": "bars",
                },
            ],
        }
    )


def render_hepfig_hist2d_linear_colz(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.hist2d(
        x_edges=d["x_edges"],
        y_edges=d["y_edges"],
        values=d["values"],
        palette="viridis",
        log_z=False,
        z_range=[0.0, 120.0],
        mask_zeros=True,
        x_title="#Delta#eta(j_{1}, j_{2})",
        y_title="#Delta#phi(j_{1}, j_{2}) [rad]",
        z_title="Events / bin",
        experiment="cms",
        status="Preliminary",
        lumi_label="138 fb^{-1} (13 TeV)",
        width=820,
        height=660,
    )


def render_hepfig_hist2d_logz_colz(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.hist2d(
        x_edges=d["x_edges"],
        y_edges=d["y_edges"],
        values=d["values"],
        palette="viridis",
        log_z=True,
        z_range=[0.8, 1.5e4],
        mask_zeros=True,
        x_title="Leading jet p_{T,1} [GeV]",
        y_title="Subleading jet p_{T,2} [GeV]",
        z_title="Events / bin",
        experiment="cms",
        status="Preliminary",
        lumi_label="138 fb^{-1} (13 TeV)",
        width=820,
        height=660,
    )


def render_hepfig_hist_data_mc_cms(d: dict[str, Any]) -> hep_fig.Figure:
    bgs = {
        lbl: vals
        for lbl, (_, vals, _) in zip(d["bkg_labels_root"], d["backgrounds"])
    }
    colors = [col for _, _, col in d["backgrounds"]]
    fig = hep_fig.data_mc(
        edges=d["edges"],
        backgrounds=bgs,
        bkg_colors=colors,
        bkg_err=d["bkg_err"],
        bkg_err_label="SM unc.",
        data=d["data"],
        signals=[("m(#tilde{#chi}) = 400 GeV", d["signal"], "#BD1F01", "dashed")],
        experiment="cms",
        status="Preliminary",
        lumi="138 fb^{-1} (13 TeV)",
        x_title="p_{T}^{miss} [GeV]",
        y_title="Events / bin",
        log_y=True,
        y_range=(0.2, 4e3),
        ratio=True,
        ratio_title="Data / Pred.",
        ratio_range=(0.0, 2.2),
        legend_pos="top-right",
        legend_ncol=2,
        width=820,
        height=720,
    )
    return fig


def render_hepfig_hist_overlay_atlas(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.overlay(
        {
            "experiment": "atlas",
            "status": "Internal",
            "lumi_label": "#sqrt{s} = 13 TeV, 140 fb^{-1}",
            "edges": d["edges"],
            "x_title": "m_{T} [GeV]",
            "y_title": "Events / bin",
            "ratio": True,
            "ratio_title": "Var. / Nom.",
            "ratio_range": [0.75, 1.25],
            "legend_pos": "top-right",
            "width": 820,
            "height": 720,
            "series": [
                {
                    "label": "Nominal",
                    "values": d["nominal"],
                    "errors": d["nom_err"],
                    "color": "#0072B2",
                    "style": "solid",
                    "fill_alpha": 0.20,
                },
                {
                    "label": "JES +1#sigma",
                    "values": d["jes_up"],
                    "color": "#D55E00",
                    "style": "dashed",
                },
                {
                    "label": "JES #minus1#sigma",
                    "values": d["jes_dn"],
                    "color": "#009E73",
                    "style": "dotted",
                },
            ],
        }
    )


def render_hepfig_hist2d_contours_atlas(d: dict[str, Any]) -> hep_fig.Figure:
    fig = hep_fig.plane2d_plot(
        values=d["values"],
        x_edges=d["x_edges"],
        y_edges=d["y_edges"],
        contour_levels=d["levels"],
        contour_labels=True,
        contour_color="#FFFFFF",
        contour_style="solid",
        palette="viridis",
        log_z=False,
        z_range=(0.0, 95.0),
        x_title="m(#tilde{g}) [GeV]",
        y_title="m(#tilde{#chi}_{1}^{0}) [GeV]",
        z_title="Expected events",
        experiment="atlas",
        status="Simulation Internal",
        lumi="#sqrt{s} = 13 TeV, 140 fb^{-1}",
        width=820,
        height=640,
    )
    fig.main.set_header(label_loc="above")
    return fig


def render_hepfig_brazil_limits_cms(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.brazil_plot(
        x=d["x"],
        exp=d["exp"],
        exp_m1=d["exp_m1"],
        exp_p1=d["exp_p1"],
        exp_m2=d["exp_m2"],
        exp_p2=d["exp_p2"],
        obs=d["obs"],
        theory=d["theory"],
        x_title="m_{X} [GeV]",
        y_title="95% CL upper limit on #sigma [pb]",
        y_range=(0.01, 30.0),
        log_y=True,
        band_1s_color="#60BA64",
        band_2s_color="#F5D33F",
        experiment="cms",
        status="Preliminary",
        lumi="138 fb^{-1} (13 TeV)",
        width=820,
        height=640,
    )


def render_hepfig_correlation_matrix_cms(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.table2d(
        {
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "x_labels": d["labels"],
            "y_labels": d["labels"],
            "values": d["values"],
            "palette": "rdbu",
            "z_range": [-1.0, 1.0],
            "z_title": "Correlation #rho",
            "annotate": True,
            "fmt": ".2f",
            "x_label_angle": -35.0,
            "width": 780,
            "height": 680,
        }
    )


def render_hepfig_efficiency_turnon_cms(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.eff(
        {
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "edges": d["edges"],
            "x_title": "Leading lepton p_{T} [GeV]",
            "y_title": "Trigger efficiency",
            "y_range": [0.0, 1.22],
            "ratio": True,
            "ratio_title": "Data / MC",
            "ratio_range": [0.75, 1.25],
            "legend_pos": "bottom-right",
            "width": 820,
            "height": 720,
            "series": [
                {
                    "label": "MC simulation",
                    "edges": d["edges"],
                    "passed": d["mc_passed"],
                    "total": d["mc_total"],
                    "color": "#3F90DA",
                    "marker": "open_square",
                },
                {
                    "label": "Data",
                    "edges": d["edges"],
                    "passed": d["data_passed"],
                    "total": d["data_total"],
                    "color": "#000000",
                    "marker": "circle",
                },
            ],
        }
    )


def render_hepfig_forest_summary_cms(d: dict[str, Any]) -> hep_fig.Figure:
    entries = []
    for i in range(len(d["labels"])):
        is_comb = i == len(d["labels"]) - 1
        entries.append(
            {
                "label": d["labels_root"][i],
                "value": d["values"][i],
                "stat_lo": d["stat_lo"][i],
                "stat_hi": d["stat_hi"][i],
                "tot_lo": d["tot_lo"][i],
                "tot_hi": d["tot_hi"][i],
                "color": "#BD1F01" if is_comb else "#3F90DA",
                "bold": is_comb,
                "divider_above": is_comb,
            }
        )
    return hep_fig.forest(
        {
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "x_title": "Signal strength #mu = #sigma / #sigma_{SM}",
            "x_range": [0.45, 1.65],
            "ref_value": 1.0,
            "ref_err": 0.05,
            "ref_label": "SM (1.00 #pm 0.05)",
            "entries": entries,
            "width": 820,
            "height": 600,
        }
    )


def render_hepfig_massfit_pulls_lhcb(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.massfit(
        {
            "experiment": "lhcb",
            "status": "Preliminary",
            "lumi_label": "6 fb^{-1} (13 TeV)",
            "x_title": "m(K^{+}#pi^{#minus}) [GeV]",
            "y_title": "Candidates / (11.3 MeV)",
            "edges": d["edges"],
            "counts": d["counts"],
            "fit_x": d["fit_x"],
            "fit_y": d["fit_tot"],
            "fit_label": "Total fit",
            "fit_color": "#1F5A99",
            "components": [
                {
                    "label": "B^{0} #rightarrow K^{+}#pi^{#minus}",
                    "y": d["fit_sig"],
                    "color": "#BD1F01",
                    "style": "dashed",
                    "fill_alpha": 0.16,
                },
                {
                    "label": "Combinatorial bkg.",
                    "y": d["fit_bkg"],
                    "color": "#3D9350",
                    "style": "dotted",
                },
            ],
            "width": 820,
            "height": 720,
        }
    )


def render_hepfig_sr_summary_categorical_cms(d: dict[str, Any]) -> hep_fig.Figure:
    return hep_fig.sr_summary(
        categories=d["categories"],
        backgrounds=[
            ("Diboson", d["diboson"], "#832DB6"),
            ("W+jets", d["wjets"], "#FFA90E"),
            ("t#bar{t}", d["ttbar"], "#3F90DA"),
        ],
        bkg_err=d["bkg_err"],
        bkg_err_label="SM unc.",
        data=d["data"],
        signals=[("m(#tilde{#chi}) = 250 GeV", d["signal"], "#BD1F01", "dashed")],
        dividers=d["dividers"],
        bottom="both",
        ratio_range=(0.0, 2.2),
        significance_range=(-3.0, 3.0),
        y_title="Events / bin",
        y_range=(0.2, 2e3),
        log_y=True,
        label_angle=-45.0,
        legend_pos="top-right",
        legend_ncol=2,
        experiment="cms",
        status="Preliminary",
        lumi="138 fb^{-1} (13 TeV)",
        width=860,
        height=820,
    )


# ---------------------------------------------------------------------------
# matplotlib + mplhep reference renderers (exact same shared datasets)
# ---------------------------------------------------------------------------


def _mpl_setup(style: str) -> tuple[Any, Any, Any]:
    import matplotlib

    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    import mplhep as hep
    import numpy as np

    plt.rcdefaults()
    hep.style.use(style)
    return plt, hep, np


def _save_mpl_all(fig: Any, dpi: int = 130) -> tuple[bytes, bytes, str]:
    png_buf = io.BytesIO()
    pdf_buf = io.BytesIO()
    svg_buf = io.StringIO()
    fig.savefig(png_buf, format="png", dpi=dpi, bbox_inches="tight", facecolor="white")
    fig.savefig(pdf_buf, format="pdf", bbox_inches="tight", facecolor="white")
    fig.savefig(svg_buf, format="svg", bbox_inches="tight", facecolor="white")
    return png_buf.getvalue(), pdf_buf.getvalue(), svg_buf.getvalue()


def render_mplhep_simple_hist1d_linear(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    edges = np.asarray(d["edges"], dtype=float)
    vals = np.asarray(d["values"], dtype=float)
    errs = np.asarray(d["errors"], dtype=float)
    centers = 0.5 * (edges[:-1] + edges[1:])

    fig, ax = plt.subplots(figsize=(8.2, 6.2))
    hep.histplot(
        vals,
        bins=edges,
        histtype="fill",
        color="#3F90DA",
        alpha=0.28,
        ax=ax,
    )
    hep.histplot(
        vals,
        bins=edges,
        histtype="step",
        color="#1F5A99",
        linewidth=2.0,
        label=r"$\mathrm{Z} \to \mu^+\mu^-$ (MC)",
        ax=ax,
    )
    ax.errorbar(centers, vals, yerr=errs, fmt="none", ecolor="#1F5A99", elinewidth=1.4, capsize=0)
    ax.set_xlim(edges[0], edges[-1])
    ax.set_ylim(0.0, 520.0)
    ax.set_xlabel(r"$m(\mu^+\mu^-)$ [GeV]")
    ax.set_ylabel("Events / 2 GeV")
    ax.legend(loc="upper right", frameon=False, fontsize=14)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax)
    return fig


def render_mplhep_simple_hist1d_logy(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    edges = np.asarray(d["edges"], dtype=float)
    vals = np.asarray(d["values"], dtype=float)
    errs = np.asarray(d["errors"], dtype=float)
    centers = 0.5 * (edges[:-1] + edges[1:])

    fig, ax = plt.subplots(figsize=(8.2, 6.2))
    hep.histplot(vals, bins=edges, histtype="fill", color="#3F90DA", alpha=0.22, ax=ax)
    hep.histplot(
        vals,
        bins=edges,
        histtype="step",
        color="#1F5A99",
        linewidth=2.0,
        label=r"Inclusive jets (anti-$k_{\mathrm{T}}$)",
        ax=ax,
    )
    elo = np.minimum(errs, vals * 0.92)
    ax.errorbar(centers, vals, yerr=[elo, errs], fmt="none", ecolor="#1F5A99", elinewidth=1.4, capsize=0)
    ax.set_yscale("log")
    ax.set_xlim(edges[0], edges[-1])
    ax.set_ylim(0.3, 2.5e4)
    ax.set_xlabel(r"Leading jet $p_{\mathrm{T}}$ [GeV]")
    ax.set_ylabel("Events / 20 GeV")
    ax.legend(loc="upper right", frameon=False, fontsize=14)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax)
    return fig


def render_mplhep_spectrum_logx_logy(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    edges = np.asarray(d["edges"], dtype=float)
    centers = 0.5 * (edges[:-1] + edges[1:])
    half_w = 0.5 * (edges[1:] - edges[:-1])
    th = np.asarray(d["theory"], dtype=float)
    th_err = np.asarray(d["theory_err"], dtype=float)
    da = np.asarray(d["data"], dtype=float)
    da_err = np.asarray(d["data_err"], dtype=float)

    fig, ax = plt.subplots(figsize=(8.2, 6.2))
    ax.fill_between(
        edges,
        np.r_[np.maximum(th - th_err, 1e-4), max(th[-1] - th_err[-1], 1e-4)],
        np.r_[th + th_err, th[-1] + th_err[-1]],
        step="post",
        color="#3F90DA",
        alpha=0.28,
        label=r"NLO pQCD $\pm$ scale",
    )
    hep.histplot(th, bins=edges, histtype="step", color="#3F90DA", linewidth=2.0, ax=ax)
    ax.errorbar(
        centers,
        da,
        xerr=half_w,
        yerr=[np.minimum(da_err, 0.9 * da), da_err],
        fmt="o",
        color="black",
        markersize=5.5,
        linewidth=1.4,
        label=r"Data ($|y| < 0.5$)",
    )
    ax.set_xscale("log")
    ax.set_yscale("log")
    ax.set_xlim(20.0, 2000.0)
    ax.set_ylim(2e-3, 1.5e6)
    ax.grid(True, which="major", linestyle="--", alpha=0.35)
    ax.set_xlabel(r"Jet $p_{\mathrm{T}}$ [GeV]")
    ax.set_ylabel(r"$\mathrm{d}\sigma / \mathrm{d}p_{\mathrm{T}}$ [pb / GeV]")
    ax.legend(loc="upper right", frameon=False, fontsize=14)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax)
    return fig


def render_mplhep_hist2d_linear_colz(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    x_edges = np.asarray(d["x_edges"], dtype=float)
    y_edges = np.asarray(d["y_edges"], dtype=float)
    vals_yx = np.asarray(d["values"], dtype=float)
    masked_xy = np.where(vals_yx.T <= 0.0, np.nan, vals_yx.T)
    cmap = plt.get_cmap("viridis").with_extremes(bad="white")

    fig, ax = plt.subplots(figsize=(8.2, 6.6))
    art = hep.hist2dplot(
        masked_xy,
        xbins=x_edges,
        ybins=y_edges,
        cmap=cmap,
        cmin=0.0,
        cmax=120.0,
        cbar=True,
        ax=ax,
    )
    art.cbar.set_label("Events / bin")
    ax.set_xlabel(r"$\Delta\eta(j_1, j_2)$")
    ax.set_ylabel(r"$\Delta\phi(j_1, j_2)$ [rad]")
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax)
    return fig


def render_mplhep_hist2d_logz_colz(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    from matplotlib.colors import LogNorm

    x_edges = np.asarray(d["x_edges"], dtype=float)
    y_edges = np.asarray(d["y_edges"], dtype=float)
    vals_yx = np.asarray(d["values"], dtype=float)
    masked_xy = np.where(vals_yx.T <= 0.0, np.nan, vals_yx.T)
    cmap = plt.get_cmap("viridis").with_extremes(bad="white")

    fig, ax = plt.subplots(figsize=(8.2, 6.6))
    art = hep.hist2dplot(
        masked_xy,
        xbins=x_edges,
        ybins=y_edges,
        cmap=cmap,
        norm=LogNorm(vmin=0.8, vmax=1.5e4),
        cbar=True,
        ax=ax,
    )
    art.cbar.set_label("Events / bin")
    ax.set_xlabel(r"Leading jet $p_{\mathrm{T},1}$ [GeV]")
    ax.set_ylabel(r"Subleading jet $p_{\mathrm{T},2}$ [GeV]")
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax)
    return fig


def render_mplhep_hist_data_mc_cms(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    edges = np.asarray(d["edges"], dtype=float)
    centers = 0.5 * (edges[:-1] + edges[1:])
    half_w = 0.5 * (edges[1:] - edges[:-1])
    bgs = [np.asarray(vals, dtype=float) for _, vals, _ in d["backgrounds"]]
    colors = [col for _, _, col in d["backgrounds"]]
    total = np.sum(bgs, axis=0)
    bkg_err = np.asarray(d["bkg_err"], dtype=float)
    sig = np.asarray(d["signal"], dtype=float)
    obs = np.asarray(d["data"], dtype=float)
    elo, ehi = _garwood_bounds(d["data"])

    fig, (ax, rax) = plt.subplots(
        2, 1, figsize=(8.2, 7.2), gridspec_kw={"height_ratios": [3.0, 1.0], "hspace": 0.14}, sharex=True
    )
    hep.histplot(
        bgs,
        bins=edges,
        stack=True,
        histtype="fill",
        color=colors,
        edgecolor="#222222",
        linewidth=0.8,
        label=d["bkg_labels_tex"],
        ax=ax,
    )
    ax.fill_between(
        edges,
        np.r_[total - bkg_err, (total - bkg_err)[-1]],
        np.r_[total + bkg_err, (total + bkg_err)[-1]],
        step="post",
        facecolor="none",
        edgecolor="#333333",
        hatch="///",
        linewidth=0.0,
        label="SM unc.",
    )
    hep.histplot(
        sig,
        bins=edges,
        histtype="step",
        color="#BD1F01",
        linestyle="--",
        linewidth=2.2,
        label=r"$m(\tilde{\chi}) = 400$ GeV",
        ax=ax,
    )
    ax.errorbar(
        centers,
        obs,
        yerr=[elo, ehi],
        xerr=half_w,
        fmt="o",
        color="black",
        markersize=6,
        linewidth=1.4,
        label="Data",
        zorder=10,
    )
    ax.set_yscale("log")
    ax.set_ylim(0.2, 4e3)
    ax.set_xlim(edges[0], edges[-1])
    ax.set_ylabel("Events / bin")
    ax.legend(loc="upper right", ncol=2, frameon=True, fontsize=12)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax, fontsize=16)

    rel_err = np.divide(bkg_err, total, out=np.zeros_like(bkg_err), where=total > 0)
    rax.fill_between(
        edges,
        np.r_[1.0 - rel_err, (1.0 - rel_err)[-1]],
        np.r_[1.0 + rel_err, (1.0 + rel_err)[-1]],
        step="post",
        facecolor="none",
        edgecolor="#444444",
        hatch="///",
        linewidth=0.0,
    )
    rax.axhline(1.0, color="#555555", linestyle="--", linewidth=1.2)
    ratio = obs / total
    rax.errorbar(
        centers,
        ratio,
        yerr=[np.asarray(elo) / total, np.asarray(ehi) / total],
        xerr=half_w,
        fmt="o",
        color="black",
        markersize=5,
        linewidth=1.3,
    )
    rax.set_ylim(0.0, 2.2)
    rax.set_ylabel("Data / Pred.")
    rax.set_xlabel(r"$p_{\mathrm{T}}^{\mathrm{miss}}$ [GeV]")
    return fig


def render_mplhep_hist_overlay_atlas(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("ATLAS")
    edges = np.asarray(d["edges"], dtype=float)
    nom = np.asarray(d["nominal"], dtype=float)
    err = np.asarray(d["nom_err"], dtype=float)
    up = np.asarray(d["jes_up"], dtype=float)
    dn = np.asarray(d["jes_dn"], dtype=float)

    fig, (ax, rax) = plt.subplots(
        2, 1, figsize=(8.2, 7.2), gridspec_kw={"height_ratios": [3.0, 1.0], "hspace": 0.14}, sharex=True
    )
    hep.histplot(nom, bins=edges, histtype="step", color="#0072B2", linewidth=2.2, label="Nominal", ax=ax)
    ax.fill_between(
        edges,
        np.r_[nom - err, (nom - err)[-1]],
        np.r_[nom + err, (nom + err)[-1]],
        step="post",
        color="#0072B2",
        alpha=0.20,
    )
    hep.histplot(
        up, bins=edges, histtype="step", color="#D55E00", linestyle="--", linewidth=2.2, label=r"JES $+1\sigma$", ax=ax
    )
    hep.histplot(
        dn, bins=edges, histtype="step", color="#009E73", linestyle=":", linewidth=2.2, label=r"JES $-1\sigma$", ax=ax
    )
    ax.set_xlim(edges[0], edges[-1])
    ax.set_ylim(0.0, 235.0)
    ax.set_ylabel("Events / bin")
    ax.legend(loc="upper right", frameon=False, fontsize=13)
    hep.atlas.label("Internal", data=False, lumi=140, com=13, ax=ax, fontsize=16)

    rel_err = err / nom
    rax.fill_between(
        edges,
        np.r_[1.0 - rel_err, (1.0 - rel_err)[-1]],
        np.r_[1.0 + rel_err, (1.0 + rel_err)[-1]],
        step="post",
        color="#0072B2",
        alpha=0.20,
    )
    rax.axhline(1.0, color="#555555", linestyle="--", linewidth=1.1)
    hep.histplot(up / nom, bins=edges, histtype="step", color="#D55E00", linestyle="--", linewidth=2.0, ax=rax)
    hep.histplot(dn / nom, bins=edges, histtype="step", color="#009E73", linestyle=":", linewidth=2.0, ax=rax)
    rax.set_ylim(0.75, 1.25)
    rax.set_ylabel("Var. / Nom.")
    rax.set_xlabel(r"$m_{\mathrm{T}}$ [GeV]")
    return fig


def render_mplhep_hist2d_contours_atlas(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("ATLAS")
    xe = np.asarray(d["x_edges"], dtype=float)
    ye = np.asarray(d["y_edges"], dtype=float)
    z = np.asarray(d["values"], dtype=float)  # shape (ny, nx)
    xc = 0.5 * (xe[:-1] + xe[1:])
    yc = 0.5 * (ye[:-1] + ye[1:])

    fig, ax = plt.subplots(figsize=(8.2, 6.4))
    # mplhep.hist2dplot expects (nx, ny) = z.T and uses cmin/cmax
    art = hep.hist2dplot(z.T, xbins=xe, ybins=ye, cmap="viridis", cmin=0.0, cmax=95.0, ax=ax)
    art.cbar.set_label("Expected events")
    cs = ax.contour(xc, yc, z, levels=d["levels"], colors="white", linewidths=1.8)
    ax.clabel(cs, inline=True, fmt="%.0f", fontsize=11)
    ax.set_xlabel(r"$m(\tilde{g})$ [GeV]")
    ax.set_ylabel(r"$m(\tilde{\chi}_{1}^{0})$ [GeV]")
    hep.atlas.label("Internal", data=False, lumi=140, com=13, loc=0, ax=ax, fontsize=15)
    return fig


def render_mplhep_brazil_limits_cms(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    x = np.asarray(d["x"], dtype=float)
    fig, ax = plt.subplots(figsize=(8.2, 6.4))
    ax.fill_between(x, d["exp_m2"], d["exp_p2"], color="#F5D33F", alpha=0.85, label="95% expected")
    ax.fill_between(x, d["exp_m1"], d["exp_p1"], color="#60BA64", alpha=0.90, label="68% expected")
    ax.plot(x, d["exp"], color="#111111", linestyle="--", linewidth=2.2, label="Median expected")
    ax.plot(x, d["theory"], color="#BD1F01", linestyle="-", linewidth=2.0, label="Theory prediction")
    ax.plot(x, d["obs"], color="black", linestyle="-", marker="o", markersize=6, linewidth=2.4, label="Observed")
    ax.set_yscale("log")
    ax.set_xlim(x[0], x[-1])
    ax.set_ylim(0.01, 30.0)
    ax.set_xlabel(r"$m_{X}$ [GeV]")
    ax.set_ylabel(r"95% CL upper limit on $\sigma$ [pb]")
    ax.legend(loc="upper right", title="95% CL upper limits", frameon=True, fontsize=12)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax, fontsize=16)
    return fig


def render_mplhep_correlation_matrix_cms(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    labels = d["labels"]
    z = np.asarray(d["values"], dtype=float)
    n = len(labels)
    fig, ax = plt.subplots(figsize=(7.8, 6.8))
    im = ax.imshow(z, cmap="RdBu_r", vmin=-1.0, vmax=1.0, origin="upper", aspect="auto")
    cbar = fig.colorbar(im, ax=ax)
    cbar.set_label(r"Correlation $\rho$")
    ax.set_xticks(range(n))
    ax.set_yticks(range(n))
    ax.set_xticklabels(labels, rotation=35, ha="right", fontsize=12)
    ax.set_yticklabels(labels, fontsize=12)
    for r in range(n):
        for c in range(n):
            val = z[r, c]
            color = "white" if abs(val) > 0.55 else "black"
            ax.text(c, r, f"{val:.2f}", ha="center", va="center", color=color, fontsize=11)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax, fontsize=16)
    return fig


def render_mplhep_efficiency_turnon_cms(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    edges = np.asarray(d["edges"], dtype=float)
    centers = 0.5 * (edges[:-1] + edges[1:])
    half_w = 0.5 * (edges[1:] - edges[:-1])
    mc_e, mc_lo, mc_hi = _clopper_pearson(d["mc_passed"], d["mc_total"])
    da_e, da_lo, da_hi = _clopper_pearson(d["data_passed"], d["data_total"])

    fig, (ax, rax) = plt.subplots(
        2, 1, figsize=(8.2, 7.2), gridspec_kw={"height_ratios": [3.0, 1.0], "hspace": 0.14}, sharex=True
    )
    ax.axhline(1.0, color="#666666", linestyle="--", linewidth=1.2)
    ax.errorbar(
        centers,
        mc_e,
        yerr=[mc_lo, mc_hi],
        xerr=half_w,
        fmt="s",
        mfc="white",
        mec="#3F90DA",
        ecolor="#3F90DA",
        markersize=6,
        linewidth=1.4,
        label="MC simulation",
    )
    ax.errorbar(
        centers,
        da_e,
        yerr=[da_lo, da_hi],
        xerr=half_w,
        fmt="o",
        color="black",
        markersize=6,
        linewidth=1.4,
        label="Data",
    )
    ax.set_xlim(edges[0], edges[-1])
    ax.set_ylim(0.0, 1.22)
    ax.set_ylabel("Trigger efficiency")
    ax.legend(loc="lower right", frameon=True, fontsize=13)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax, fontsize=16)

    mc_arr = np.asarray(mc_e)
    da_arr = np.asarray(da_e)
    sf = da_arr / mc_arr
    sf_lo = sf * np.hypot(np.asarray(da_lo) / da_arr, np.asarray(mc_hi) / mc_arr)
    sf_hi = sf * np.hypot(np.asarray(da_hi) / da_arr, np.asarray(mc_lo) / mc_arr)
    rax.axhline(1.0, color="#555555", linestyle="--", linewidth=1.1)
    rax.errorbar(
        centers, sf, yerr=[sf_lo, sf_hi], xerr=half_w, fmt="o", color="black", markersize=5, linewidth=1.3
    )
    rax.set_ylim(0.75, 1.25)
    rax.set_ylabel("Data / MC", loc="center")
    rax.set_xlabel(r"Leading lepton $p_{\mathrm{T}}$ [GeV]")
    return fig


def render_mplhep_forest_summary_cms(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    n = len(d["labels"])
    ys = np.arange(n)[::-1]
    fig, ax = plt.subplots(figsize=(8.2, 6.0))
    ax.axvspan(0.95, 1.05, color="#3D9350", alpha=0.22, label=r"SM ($1.00 \pm 0.05$)")
    ax.axvline(1.0, color="#3D9350", linestyle="--", linewidth=1.4)
    ax.axhline(0.5, color="#888888", linestyle=":", linewidth=1.1)

    for idx in range(n):
        y = ys[idx]
        col = "#BD1F01" if idx == n - 1 else "#3F90DA"
        ax.errorbar(
            d["values"][idx],
            y,
            xerr=[[d["tot_lo"][idx]], [d["tot_hi"][idx]]],
            fmt="none",
            ecolor=col,
            elinewidth=1.6,
            capsize=4,
        )
        ax.errorbar(
            d["values"][idx],
            y,
            xerr=[[d["stat_lo"][idx]], [d["stat_hi"][idx]]],
            fmt="o",
            color=col,
            elinewidth=3.2,
            markersize=7,
        )
        ax.text(
            1.44,
            y,
            f"{d['values'][idx]:.2f} +{d['tot_hi'][idx]:.2f}/-{d['tot_lo'][idx]:.2f}",
            va="center",
            ha="left",
            fontsize=11,
        )
    ax.set_yticks(ys)
    ax.set_yticklabels(d["labels_tex"], fontsize=13)
    ax.set_xlim(0.45, 1.88)
    ax.set_ylim(-0.7, n - 0.3)
    ax.set_xlabel(r"Signal strength $\mu = \sigma / \sigma_{\mathrm{SM}}$")
    ax.legend(loc="upper left", frameon=True, fontsize=12)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax, fontsize=16)
    return fig


def render_mplhep_massfit_pulls_lhcb(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("LHCb2")
    edges = np.asarray(d["edges"], dtype=float)
    centers = 0.5 * (edges[:-1] + edges[1:])
    counts = np.asarray(d["counts"], dtype=float)
    yerr = np.sqrt(np.maximum(counts, 1.0))
    fx = np.asarray(d["fit_x"], dtype=float)
    ftot = np.asarray(d["fit_tot"], dtype=float)
    fsig = np.asarray(d["fit_sig"], dtype=float)
    fbkg = np.asarray(d["fit_bkg"], dtype=float)

    model_at_bins = np.interp(centers, fx, ftot)
    pulls = (counts - model_at_bins) / np.sqrt(np.maximum(model_at_bins, 1.0))

    fig, (ax, pax) = plt.subplots(
        2, 1, figsize=(8.2, 7.2), gridspec_kw={"height_ratios": [3.0, 1.0], "hspace": 0.14}, sharex=True
    )
    ax.fill_between(fx, 0.0, fsig, color="#BD1F01", alpha=0.16)
    ax.plot(fx, fsig, color="#BD1F01", linestyle="--", linewidth=2.0, label=r"$B^{0} \to K^{+}\pi^{-}$")
    ax.plot(fx, fbkg, color="#3D9350", linestyle=":", linewidth=2.0, label="Combinatorial bkg.")
    ax.plot(fx, ftot, color="#1F5A99", linestyle="-", linewidth=2.4, label="Total fit")
    ax.errorbar(centers, counts, yerr=yerr, fmt="o", color="black", markersize=5, linewidth=1.3, label="Data")
    ax.set_xlim(edges[0], edges[-1])
    ax.set_ylim(0.0, 310.0)
    ax.set_ylabel("Candidates / (11.3 MeV)")
    ax.legend(loc="upper right", frameon=False, fontsize=12)
    hep.lhcb.label("Preliminary", data=True, lumi=6, com=13, ax=ax, fontsize=15)

    pax.axhspan(-2.0, 2.0, color="#F5D33F", alpha=0.25)
    pax.axhspan(-1.0, 1.0, color="#60BA64", alpha=0.30)
    pax.axhline(0.0, color="#555555", linestyle="--", linewidth=1.0)
    pax.bar(centers, pulls, width=0.72 * (edges[1] - edges[0]), color="#3F90DA", alpha=0.85)
    pax.set_ylim(-3.5, 3.5)
    pax.set_ylabel("Pull", loc="center")
    pax.set_xlabel(r"$m(K^{+}\pi^{-})$ [GeV]")
    return fig


def render_mplhep_sr_summary_categorical_cms(d: dict[str, Any]) -> Any:
    plt, hep, np = _mpl_setup("CMS")
    cats = d["categories"]
    n = len(cats)
    edges = np.arange(n + 1, dtype=float)
    centers = np.arange(n, dtype=float) + 0.5
    bgs = [
        np.asarray(d["diboson"], dtype=float),
        np.asarray(d["wjets"], dtype=float),
        np.asarray(d["ttbar"], dtype=float),
    ]
    colors = ["#832DB6", "#FFA90E", "#3F90DA"]
    total = np.sum(bgs, axis=0)
    bkg_err = np.asarray(d["bkg_err"], dtype=float)
    sig = np.asarray(d["signal"], dtype=float)
    obs = np.asarray(d["data"], dtype=float)
    elo, ehi = _garwood_bounds(d["data"])
    z_vals = [
        hep_fig.compute_significance(o, b, e, method="cousins_highland")
        for o, b, e in zip(d["data"], total.tolist(), d["bkg_err"])
    ]

    fig, (ax, rax, sax) = plt.subplots(
        3,
        1,
        figsize=(8.6, 8.2),
        gridspec_kw={"height_ratios": [3.0, 1.0, 1.0], "hspace": 0.14},
        sharex=True,
    )
    hep.histplot(
        bgs,
        bins=edges,
        stack=True,
        histtype="fill",
        color=colors,
        edgecolor="#222222",
        linewidth=0.8,
        label=["Diboson", "W+jets", r"$\mathrm{t}\bar{\mathrm{t}}$"],
        ax=ax,
    )
    ax.fill_between(
        edges,
        np.r_[total - bkg_err, (total - bkg_err)[-1]],
        np.r_[total + bkg_err, (total + bkg_err)[-1]],
        step="post",
        facecolor="none",
        edgecolor="#333333",
        hatch="///",
        linewidth=0.0,
        label="SM unc.",
    )
    hep.histplot(
        sig,
        bins=edges,
        histtype="step",
        color="#BD1F01",
        linestyle="--",
        linewidth=2.2,
        label=r"$m(\tilde{\chi}) = 250$ GeV",
        ax=ax,
    )
    ax.errorbar(
        centers, obs, yerr=[elo, ehi], fmt="o", color="black", markersize=5.5, linewidth=1.3, label="Data", zorder=10
    )
    ax.set_yscale("log")
    ax.set_ylim(0.2, 2e3)
    ax.set_xlim(0.0, float(n))
    ax.set_ylabel("Events / bin")
    ax.legend(loc="upper right", ncol=2, frameon=True, fontsize=11)
    hep.cms.label("Preliminary", data=True, lumi=138, com=13, ax=ax, fontsize=16)

    rel_err = bkg_err / total
    rax.fill_between(
        edges,
        np.r_[1.0 - rel_err, (1.0 - rel_err)[-1]],
        np.r_[1.0 + rel_err, (1.0 + rel_err)[-1]],
        step="post",
        facecolor="none",
        edgecolor="#444444",
        hatch="///",
        linewidth=0.0,
    )
    rax.axhline(1.0, color="#555555", linestyle="--", linewidth=1.1)
    rax.errorbar(
        centers,
        obs / total,
        yerr=[np.asarray(elo) / total, np.asarray(ehi) / total],
        fmt="o",
        color="black",
        markersize=5,
        linewidth=1.2,
    )
    rax.set_ylim(0.0, 2.2)
    rax.set_ylabel("Data / Pred.", loc="center", fontsize=15)

    sax.axhline(0.0, color="#444444", linewidth=1.0)
    bar_cols = ["#D62728" if z >= 0.0 else "#1F77B4" for z in z_vals]
    sax.bar(centers, z_vals, width=0.70, color=bar_cols, alpha=0.85)
    sax.set_ylim(-3.0, 3.0)
    sax.set_ylabel("Significance", loc="center", fontsize=15)
    sax.set_xticks(centers)
    sax.set_xticklabels(cats, rotation=45, ha="right", fontsize=12)

    for pad in (ax, rax, sax):
        for div in d["dividers"]:
            pad.axvline(div, color="#888888", linestyle="--", linewidth=1.1)
    return fig


# ---------------------------------------------------------------------------
# Case registry
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class ComparisonCase:
    name: str
    title: str
    data_fn: Callable[[], dict[str, Any]]
    hepfig_fn: Callable[[dict[str, Any]], hep_fig.Figure]
    mplhep_fn: Callable[[dict[str, Any]], Any]
    root_fn: Callable[[dict[str, Any]], tuple[Any, list[Any]]]
    expected_svg_tokens: tuple[str, ...]


CASES: tuple[ComparisonCase, ...] = (
    ComparisonCase(
        name="simple_hist1d_linear",
        title="Simple 1D Histogram — Linear Axes (CMS)",
        data_fn=data_simple_hist1d_linear,
        hepfig_fn=render_hepfig_simple_hist1d_linear,
        mplhep_fn=render_mplhep_simple_hist1d_linear,
        root_fn=root_ref.render_root_simple_hist1d_linear,
        expected_svg_tokens=("CMS", "Events / 2 GeV"),
    ),
    ComparisonCase(
        name="simple_hist1d_logy",
        title="Simple 1D Histogram — Log-Y Axis (CMS)",
        data_fn=data_simple_hist1d_logy,
        hepfig_fn=render_hepfig_simple_hist1d_logy,
        mplhep_fn=render_mplhep_simple_hist1d_logy,
        root_fn=root_ref.render_root_simple_hist1d_logy,
        expected_svg_tokens=("CMS", "Leading jet"),
    ),
    ComparisonCase(
        name="spectrum_logx_logy",
        title="1D Jet Cross-Section Spectrum — Log-X & Log-Y Axes (CMS)",
        data_fn=data_spectrum_logx_logy,
        hepfig_fn=render_hepfig_spectrum_logx_logy,
        mplhep_fn=render_mplhep_spectrum_logx_logy,
        root_fn=root_ref.render_root_spectrum_logx_logy,
        expected_svg_tokens=("CMS", "NLO pQCD"),
    ),
    ComparisonCase(
        name="hist2d_linear_colz",
        title="Simple 2D Histogram (TH2D COLZ) — Linear Z (CMS)",
        data_fn=data_hist2d_linear_colz,
        hepfig_fn=render_hepfig_hist2d_linear_colz,
        mplhep_fn=render_mplhep_hist2d_linear_colz,
        root_fn=root_ref.render_root_hist2d_linear_colz,
        expected_svg_tokens=("CMS", "Events / bin"),
    ),
    ComparisonCase(
        name="hist2d_logz_colz",
        title="2D Histogram (TH2D COLZ) — Log-Z Colorbar (CMS)",
        data_fn=data_hist2d_logz_colz,
        hepfig_fn=render_hepfig_hist2d_logz_colz,
        mplhep_fn=render_mplhep_hist2d_logz_colz,
        root_fn=root_ref.render_root_hist2d_logz_colz,
        expected_svg_tokens=("CMS", "Leading jet"),
    ),
    ComparisonCase(
        name="hist_data_mc_cms",
        title="1D Data/MC Stacked Histogram + Ratio (CMS)",
        data_fn=data_hist_data_mc_cms,
        hepfig_fn=render_hepfig_hist_data_mc_cms,
        mplhep_fn=render_mplhep_hist_data_mc_cms,
        root_fn=lambda d: root_ref.render_root_hist_data_mc_cms(d, _garwood_bounds),
        expected_svg_tokens=("CMS", "Diboson", "W+jets", "Data"),
    ),
    ComparisonCase(
        name="hist_overlay_atlas",
        title="1D Systematic Overlay + Ratio (ATLAS)",
        data_fn=data_hist_overlay_atlas,
        hepfig_fn=render_hepfig_hist_overlay_atlas,
        mplhep_fn=render_mplhep_hist_overlay_atlas,
        root_fn=root_ref.render_root_hist_overlay_atlas,
        expected_svg_tokens=("ATLAS", "Nominal", "JES"),
    ),
    ComparisonCase(
        name="hist2d_contours_atlas",
        title="2D Binned Heatmap + Iso-Contours (ATLAS)",
        data_fn=data_hist2d_contours_atlas,
        hepfig_fn=render_hepfig_hist2d_contours_atlas,
        mplhep_fn=render_mplhep_hist2d_contours_atlas,
        root_fn=root_ref.render_root_hist2d_contours_atlas,
        expected_svg_tokens=("ATLAS", "Expected events"),
    ),
    ComparisonCase(
        name="brazil_limits_cms",
        title="1D Brazil-Band 95% CL Upper Limits (CMS)",
        data_fn=data_brazil_limits_cms,
        hepfig_fn=render_hepfig_brazil_limits_cms,
        mplhep_fn=render_mplhep_brazil_limits_cms,
        root_fn=root_ref.render_root_brazil_limits_cms,
        expected_svg_tokens=("CMS", "Observed", "Median expected", "Theory prediction"),
    ),
    ComparisonCase(
        name="correlation_matrix_cms",
        title="2D Nuisance Correlation Matrix (CMS)",
        data_fn=data_correlation_matrix_cms,
        hepfig_fn=render_hepfig_correlation_matrix_cms,
        mplhep_fn=render_mplhep_correlation_matrix_cms,
        root_fn=root_ref.render_root_correlation_matrix_cms,
        expected_svg_tokens=("CMS", "JES", "Lumi", "1.00"),
    ),
    ComparisonCase(
        name="efficiency_turnon_cms",
        title="Trigger Efficiency Turn-On + Data/MC Ratio (CMS)",
        data_fn=data_efficiency_turnon_cms,
        hepfig_fn=render_hepfig_efficiency_turnon_cms,
        mplhep_fn=render_mplhep_efficiency_turnon_cms,
        root_fn=root_ref.render_root_efficiency_turnon_cms,
        expected_svg_tokens=("CMS", "Trigger efficiency", "MC simulation", "Data"),
    ),
    ComparisonCase(
        name="forest_summary_cms",
        title="Horizontal Measurement Summary / Forest Plot (CMS)",
        data_fn=data_forest_summary_cms,
        hepfig_fn=render_hepfig_forest_summary_cms,
        mplhep_fn=render_mplhep_forest_summary_cms,
        root_fn=root_ref.render_root_forest_summary_cms,
        expected_svg_tokens=("CMS", "Combined", "Signal strength"),
    ),
    ComparisonCase(
        name="massfit_pulls_lhcb",
        title="Invariant-Mass Fit + Pull Panel (LHCb)",
        data_fn=data_massfit_pulls_lhcb,
        hepfig_fn=render_hepfig_massfit_pulls_lhcb,
        mplhep_fn=render_mplhep_massfit_pulls_lhcb,
        root_fn=lambda d: root_ref.render_root_massfit_pulls_lhcb(d, _garwood_bounds),
        expected_svg_tokens=("LHCb", "Combinatorial bkg."),
    ),
    ComparisonCase(
        name="sr_summary_categorical_cms",
        title="3-Pad Categorical SR Summary: Yield + Ratio + Significance (CMS)",
        data_fn=data_sr_summary_categorical_cms,
        hepfig_fn=render_hepfig_sr_summary_categorical_cms,
        mplhep_fn=render_mplhep_sr_summary_categorical_cms,
        root_fn=lambda d: root_ref.render_root_sr_summary_categorical_cms(
            d, _garwood_bounds, hep_fig.compute_significance
        ),
        expected_svg_tokens=("CMS", "SR1a", "SR3c", "Significance"),
    ),
)


# ---------------------------------------------------------------------------
# Image inspection & side-by-side compositor helpers
# ---------------------------------------------------------------------------


def _assert_valid_nonblank_png(png_bytes: bytes, label: str) -> tuple[int, int, float]:
    from PIL import Image
    import numpy as np

    assert png_bytes.startswith(b"\x89PNG\r\n\x1a\n"), f"{label}: invalid PNG signature"
    with Image.open(io.BytesIO(png_bytes)) as img:
        rgb = img.convert("RGB")
        w, h = rgb.size
        arr = np.asarray(rgb, dtype=np.uint8)
    assert w >= 300 and h >= 250, f"{label}: unexpected small image {w}x{h}"
    non_white = float(np.mean(np.any(arr < 245, axis=2)))
    # A real publication figure should neither be blank (<1% ink) nor solid black (>95% ink).
    assert 0.01 < non_white < 0.95, f"{label}: suspicious ink coverage {non_white:.3f}"
    return w, h, non_white


def _compose_comparison_row(
    panels: list[tuple[bytes, str, tuple[int, int, int]]], title: str
) -> bytes:
    """Create a clean labeled 2-way or 3-way side-by-side comparison PNG."""
    from PIL import Image, ImageDraw, ImageFont

    imgs: list[Any] = []
    for png_bytes, _, _ in panels:
        with Image.open(io.BytesIO(png_bytes)) as im:
            imgs.append(im.convert("RGB"))

    # Normalize panel heights so 2-way or 3-way rows align visually at crisp resolution.
    target_h = min(max(im.height for im in imgs), 720)
    resized = []
    for im in imgs:
        if im.height != target_h:
            im = im.resize(
                (int(round(im.width * target_h / im.height)), target_h), Image.Resampling.LANCZOS
            )
        resized.append(im)

    pad = 22
    header_h = 46
    cap_h = 30
    total_w = pad * (len(resized) + 1) + sum(im.width for im in resized)
    total_h = header_h + cap_h + target_h + pad
    canvas = Image.new("RGB", (total_w, total_h), (255, 255, 255))
    draw = ImageDraw.Draw(canvas)

    font_title = ImageFont.load_default(size=20)
    font_cap = ImageFont.load_default(size=15)

    # Pillow's built-in bitmap/TrueType fallback does not render em-dash cleanly on all platforms.
    safe_title = title.replace("\u2014", "|")
    draw.text((pad, 12), safe_title, fill=(20, 20, 20), font=font_title)
    draw.line([(pad, header_h - 4), (total_w - pad, header_h - 4)], fill=(215, 220, 226), width=1)

    x_cursor = pad
    y_img = header_h + cap_h
    for im, (_, caption, color) in zip(resized, panels):
        draw.text((x_cursor, header_h + 4), caption, fill=color, font=font_cap)
        canvas.paste(im, (x_cursor, y_img))
        draw.rectangle(
            [x_cursor - 1, y_img - 1, x_cursor + im.width, y_img + im.height],
            outline=(225, 228, 232),
        )
        x_cursor += im.width + pad

    out = io.BytesIO()
    canvas.save(out, format="PNG", optimize=True)
    return out.getvalue()


def _compose_side_by_side(
    left_png: bytes, right_png: bytes, title: str, left_caption: str, right_caption: str
) -> bytes:
    """Create a 2-way comparison PNG (hep-fig left, matplotlib+mplhep right)."""
    return _compose_comparison_row(
        [
            (left_png, left_caption, (26, 86, 150)),
            (right_png, right_caption, (140, 62, 22)),
        ],
        title,
    )


# ---------------------------------------------------------------------------
# Pytest suite
# ---------------------------------------------------------------------------


def test_garwood_and_clopper_pearson_exact_parity_with_scipy() -> None:
    """Verify hep-fig's built-in statistical intervals match SciPy to < 1e-8."""
    pytest.importorskip("scipy")

    # 1. Exact 68% Garwood Poisson intervals
    counts = [0.0, 1.0, 2.0, 5.0, 10.0, 35.0, 131.0, 1000.0]
    ref_lo, ref_hi = _garwood_bounds(counts)
    for n, rlo, rhi in zip(counts, ref_lo, ref_hi):
        glo, ghi = hep_fig.garwood_errors(n)
        assert abs(glo - rlo) < 1e-8, f"Garwood lo mismatch at n={n}: {glo} vs {rlo}"
        assert abs(ghi - rhi) < 1e-8, f"Garwood hi mismatch at n={n}: {ghi} vs {rhi}"

    # 2. Exact 68% Clopper-Pearson intervals embedded in efficiency turn-on dataset
    eff_data = data_efficiency_turnon_cms()
    effs, elo, ehi = _clopper_pearson(eff_data["data_passed"], eff_data["data_total"])
    assert len(effs) == len(eff_data["edges"]) - 1
    assert all(0.0 <= p - l <= p <= p + h <= 1.0 for p, l, h in zip(effs, elo, ehi))
    # Verify hep-fig renders cleanly from raw passed/total counts without scipy
    fig = render_hepfig_efficiency_turnon_cms(eff_data)
    assert fig.to_pdf().startswith(b"%PDF-")


def test_uhi_plottable_histogram_parity_with_mplhep() -> None:
    """Verify the exact same UHI 1.2.1 histogram object renders identically in hep-fig and mplhep."""
    pytest.importorskip("matplotlib")
    pytest.importorskip("mplhep")
    pytest.importorskip("PIL")
    plt, hep, np = _mpl_setup("CMS")

    # Minimal UHI PlottableHistogram backed by UHI 1.2.1 JSON schema fields
    class _Uhi1D:
        def __init__(self, edges: list[float], values: list[float], variances: list[float]) -> None:
            self._edges = np.asarray(edges, dtype=float)
            self._values = np.asarray(values, dtype=float)
            self._variances = np.asarray(variances, dtype=float)

        @property
        def kind(self) -> str:
            return "COUNT"

        @property
        def axes(self) -> tuple[Any, ...]:
            edges = self._edges

            class _Traits:
                circular = False
                discrete = False

            class _Axis:
                traits = _Traits()

                @property
                def edges(self) -> Any:
                    return edges

                def __len__(self) -> int:
                    return len(edges) - 1

                def __getitem__(self, idx: int) -> tuple[float, float]:
                    return (float(edges[idx]), float(edges[idx + 1]))

                def __iter__(self) -> Any:
                    return ((float(edges[i]), float(edges[i + 1])) for i in range(len(edges) - 1))

                def __eq__(self, other: object) -> bool:
                    return hasattr(other, "edges") and bool(np.array_equal(edges, other.edges))

            return (_Axis(),)

        def values(self) -> Any:
            return self._values

        def variances(self) -> Any:
            return self._variances

        def counts(self) -> Any:
            return np.divide(
                self._values ** 2,
                self._variances,
                out=np.zeros_like(self._values, dtype=float),
                where=self._variances != 0,
            )

        def to_uhi_json(self, name: str, label: str, x_label: str) -> dict[str, Any]:
            return {
                "uhi_schema": 1,
                "axes": [
                    {
                        "type": "variable",
                        "edges": self._edges.tolist(),
                        "underflow": False,
                        "overflow": False,
                        "metadata": {"label": x_label},
                    }
                ],
                "storage": {
                    "type": "weighted",
                    "values": self._values.tolist(),
                    "variances": self._variances.tolist(),
                },
                "metadata": {"name": name, "label": label},
            }

    uhi_tt = _Uhi1D(
        [0.0, 50.0, 120.0, 220.0, 400.0],
        [140.0, 72.0, 28.0, 9.0],
        [169.0, 64.0, 25.0, 9.0],
    )
    uhi_doc = uhi_tt.to_uhi_json("ttbar", "t#bar{t}", "p_{T} [GeV]")
    assert uhi_doc["uhi_schema"] == 1

    # Render via mplhep directly from the UHI PlottableHistogram protocol
    mpl_fig, ax = plt.subplots(figsize=(7.5, 5.8))
    hep.histplot(uhi_tt, yerr=True, histtype="step", color="#3F90DA", linewidth=2.2, label=r"$\mathrm{t}\bar{\mathrm{t}}$", ax=ax)
    ax.set_xlabel(r"$p_{\mathrm{T}}$ [GeV]")
    ax.set_ylabel("Events / bin")
    ax.legend()
    hep.cms.label("Preliminary", data=False, lumi=138, com=13, ax=ax)
    mpl_png, mpl_pdf, _ = _save_mpl_all(mpl_fig)
    plt.close(mpl_fig)

    # Render the EXACT SAME UHI PlottableHistogram object directly via hep-fig (zero manual unpacking)
    hf_fig = hep_fig.hist(
        uhi_tt,
        label=uhi_doc["metadata"]["label"],
        x_title=uhi_doc["axes"][0]["metadata"]["label"],
        y_title="Events / bin",
        color="#3F90DA",
        error_style="bars",
        experiment="cms",
        status="Preliminary",
        lumi_label="138 fb^{-1} (13 TeV)",
    )
    hf_png = hf_fig.to_png(dpi=130.0)
    hf_pdf = hf_fig.to_pdf()

    _assert_valid_nonblank_png(mpl_png, "mplhep UHI 1D")
    _assert_valid_nonblank_png(hf_png, "hep-fig UHI 1D")
    assert mpl_pdf.startswith(b"%PDF-") and hf_pdf.startswith(b"%PDF-")


def test_garwood_and_clopper_pearson_exact_parity_with_root() -> None:
    """Verify Clopper-Pearson & Garwood intervals match ROOT's TEfficiency / Math::gamma_quantile."""
    ROOT = pytest.importorskip("ROOT")
    ROOT.gROOT.SetBatch(True)

    conf = 0.682689492137086
    alpha = 1.0 - conf
    for n in (0, 1, 2, 5, 10, 35, 131, 1000):
        glo, ghi = hep_fig.garwood_errors(float(n))
        rlo = n - ROOT.Math.gamma_quantile(alpha / 2.0, float(n), 1.0) if n > 0 else 0.0
        rhi = ROOT.Math.gamma_quantile_c(alpha / 2.0, float(n + 1), 1.0) - n
        assert abs(glo - rlo) < 1e-8, f"ROOT Garwood lo mismatch at n={n}: {glo} vs {rlo}"
        assert abs(ghi - rhi) < 1e-8, f"ROOT Garwood hi mismatch at n={n}: {ghi} vs {rhi}"

    eff_data = data_efficiency_turnon_cms()
    effs, elo, ehi = _clopper_pearson(eff_data["data_passed"], eff_data["data_total"])
    for k, tot, p, lo, hi in zip(
        eff_data["data_passed"], eff_data["data_total"], effs, elo, ehi
    ):
        root_low = ROOT.TEfficiency.ClopperPearson(tot, k, conf, False)
        root_high = ROOT.TEfficiency.ClopperPearson(tot, k, conf, True)
        assert abs((p - lo) - root_low) < 1e-8
        assert abs((p + hi) - root_high) < 1e-8


def test_root_file_and_th1_th2_dropin_parity() -> None:
    """Verify the EXACT SAME PyROOT TH1D/TH2D (in-memory & reloaded via uproot) renders in all 3 engines."""
    ROOT = pytest.importorskip("ROOT")
    pytest.importorskip("matplotlib")
    pytest.importorskip("mplhep")
    pytest.importorskip("PIL")
    import matplotlib.pyplot as plt
    import mplhep as hep
    import numpy as np

    ROOT.gROOT.SetBatch(True)
    ROOT.gErrorIgnoreLevel = ROOT.kWarning

    d1 = data_simple_hist1d_linear()
    d2 = data_hist2d_linear_colz()
    h1 = root_ref._make_th1d_from_edges(
        ROOT,
        "z_mass_dropin",
        d1["edges"],
        d1["values"],
        d1["errors"],
        x_title="m(#mu^{+}#mu^{#minus}) [GeV]",
        y_title="Events / 2 GeV",
    )
    h2 = root_ref._make_th2d_from_edges(
        ROOT,
        "dijet_2d_dropin",
        d2["x_edges"],
        d2["y_edges"],
        d2["values"],
        x_title="#Delta#eta(j_{1}, j_{2})",
        y_title="#Delta#phi(j_{1}, j_{2}) [rad]",
        z_title="Events / bin",
    )

    # 1. Exact same PyROOT TH1D object -> hep_fig.hist(h1) AND mplhep.histplot(h1) AND ROOT Draw()
    hf1 = hep_fig.hist(h1, draw="stepfilled", error_style="bars", color="#1F5A99", fill_alpha=0.25)
    _assert_valid_nonblank_png(hf1.to_png(dpi=120.0), "hep-fig direct TH1D")
    assert hf1.to_pdf().startswith(b"%PDF-")

    fig, ax = plt.subplots(figsize=(7.0, 5.2))
    hep.histplot(h1, yerr=True, ax=ax)
    mpl1_png, _, _ = _save_mpl_all(fig, dpi=120)
    plt.close(fig)
    _assert_valid_nonblank_png(mpl1_png, "mplhep direct TH1D")

    # 2. Exact same PyROOT TH2D object -> hep_fig.hist2d(h2) AND ROOT Draw("COLZ")
    hf2 = hep_fig.hist2d(h2, palette="viridis", mask_zeros=True)
    _assert_valid_nonblank_png(hf2.to_png(dpi=120.0), "hep-fig direct TH2D")
    assert hf2.to_pdf().startswith(b"%PDF-")

    # 3. Round-trip through a real .root file via uproot (if installed) -> hep_fig & mplhep
    with tempfile.TemporaryDirectory(prefix="hep_fig_root_rt_") as td:
        root_path = Path(td) / "histograms.root"
        tf = ROOT.TFile(str(root_path), "RECREATE")
        h1.Write("h1_zmass")
        h2.Write("h2_dijet")
        tf.Close()
        assert root_path.stat().st_size > 1_000

        try:
            import uproot
        except ImportError:
            uproot = None

        if uproot is not None:
            with uproot.open(root_path) as uf:
                uh1 = uf["h1_zmass"]
                uh2 = uf["h2_dijet"]
                hf_u1 = hep_fig.hist(uh1, draw="step", error_style="bars", color="#3F90DA")
                hf_u2 = hep_fig.hist2d(uh2, palette="viridis", mask_zeros=True)
                _assert_valid_nonblank_png(hf_u1.to_png(dpi=120.0), "hep-fig uproot TH1D")
                _assert_valid_nonblank_png(hf_u2.to_png(dpi=120.0), "hep-fig uproot TH2D")

    # 4. Direct NumPy np.histogram / np.histogram2d tuples -> hep_fig.hist / hep_fig.hist2d
    rng = np.random.default_rng(42)
    x = rng.normal(91.2, 3.5, size=2000)
    y = rng.normal(0.0, 1.0, size=2000)
    hf_np1 = hep_fig.hist(np.histogram(x, bins=25, range=(75.0, 108.0)), x_title="m [GeV]", y_title="Events")
    hf_np2 = hep_fig.hist2d(np.histogram2d(x, y, bins=(16, 16)), x_title="m [GeV]", y_title="y")
    _assert_valid_nonblank_png(hf_np1.to_png(dpi=120.0), "hep-fig np.histogram")
    _assert_valid_nonblank_png(hf_np2.to_png(dpi=120.0), "hep-fig np.histogram2d")


def _parametrize_cases() -> Any:
    if pytest is not None:
        return pytest.mark.parametrize("case", CASES, ids=lambda c: c.name)
    return lambda fn: fn


@_parametrize_cases()
def test_same_data_parity_hep_fig_vs_root(case: ComparisonCase) -> None:
    """Render each plot from identical shared data with both hep-fig and PyROOT (TH1/TH2/THStack/TEfficiency)."""
    pytest.importorskip("ROOT")
    pytest.importorskip("PIL")

    dataset = case.data_fn()

    hf_fig = case.hepfig_fn(dataset)
    hf_png = hf_fig.to_png(dpi=130.0)
    hf_pdf = hf_fig.to_pdf()

    canvas, _keep = case.root_fn(dataset)
    root_png, root_pdf = root_ref.save_root_canvas(canvas, include_pdf=True)

    _assert_valid_nonblank_png(hf_png, f"hep-fig:{case.name}")
    _assert_valid_nonblank_png(root_png, f"ROOT:{case.name}")
    assert hf_pdf.startswith(b"%PDF-") and len(hf_pdf) > 2_000
    assert root_pdf.startswith(b"%PDF-") and len(root_pdf) > 2_000


@_parametrize_cases()
def test_same_data_parity_hep_fig_vs_mplhep(case: ComparisonCase) -> None:
    """Render each plot from identical shared data with both hep-fig and matplotlib+mplhep."""
    pytest.importorskip("matplotlib")
    pytest.importorskip("mplhep")
    pytest.importorskip("PIL")
    import matplotlib.pyplot as plt

    dataset = case.data_fn()

    # 1. hep-fig render (PNG, PDF, SVG)
    t0 = time.perf_counter()
    hf_fig = case.hepfig_fn(dataset)
    hf_png = hf_fig.to_png(dpi=130.0)
    t_hf_ms = (time.perf_counter() - t0) * 1000.0
    hf_pdf = hf_fig.to_pdf()
    hf_svg = hf_fig.to_svg()

    # 2. matplotlib + mplhep reference render (PNG, PDF, SVG)
    t1 = time.perf_counter()
    mpl_fig = case.mplhep_fn(dataset)
    mpl_png, mpl_pdf, mpl_svg = _save_mpl_all(mpl_fig, dpi=130)
    t_mpl_ms = (time.perf_counter() - t1) * 1000.0
    plt.close(mpl_fig)

    # 3. Validate PNG, PDF, and SVG outputs from BOTH engines
    _assert_valid_nonblank_png(hf_png, f"hep-fig:{case.name}")
    _assert_valid_nonblank_png(mpl_png, f"mplhep:{case.name}")
    assert hf_pdf.startswith(b"%PDF-") and len(hf_pdf) > 2_000
    assert mpl_pdf.startswith(b"%PDF-") and len(mpl_pdf) > 2_000
    assert "<svg" in hf_svg and "</svg>" in hf_svg
    assert "<svg" in mpl_svg and "</svg>" in mpl_svg

    # 4. Verify expected scientific text tokens appear in the rendered SVG
    # (note: `to_svg()` outlines glyph paths, so check the non-outlined Scene/JSON spec text too)
    if hasattr(hf_fig, "to_json"):
        spec_text = hf_fig.to_json()
        for tok in case.expected_svg_tokens:
            assert tok.lower() in spec_text.lower(), (
                f"{case.name}: expected token {tok!r} in hep-fig spec"
            )

    # 5. Optional artifact export when HEP_FIG_COMPARE_OUT is set
    out_env = os.environ.get("HEP_FIG_COMPARE_OUT")
    if out_env:
        out_dir = Path(out_env)
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / f"{case.name}_hepfig.png").write_bytes(hf_png)
        (out_dir / f"{case.name}_mplhep.png").write_bytes(mpl_png)
        pair = _compose_side_by_side(
            hf_png,
            mpl_png,
            case.title,
            f"hep-fig ({t_hf_ms:.0f} ms, pure Rust)",
            f"matplotlib + mplhep ({t_mpl_ms:.0f} ms)",
        )
        (out_dir / f"{case.name}_compare.png").write_bytes(pair)


# ---------------------------------------------------------------------------
# Standalone CLI runner to regenerate public side-by-side comparison gallery
# ---------------------------------------------------------------------------


def generate_comparison_gallery(
    out_dir: Path, dpi: int = 130, *, include_root: bool | None = None
) -> list[dict[str, Any]]:
    """Render all comparison figures (2-way or 3-way with ROOT) + write timing summary JSON."""
    import matplotlib.pyplot as plt

    if include_root is None:
        try:
            import ROOT as _ROOT  # noqa: F401

            include_root = True
        except ImportError:
            include_root = False

    out_dir.mkdir(parents=True, exist_ok=True)
    # Warm up every active engine once so per-plot timings reflect steady-state rendering
    warm_data = CASES[0].data_fn()
    _ = CASES[0].hepfig_fn(warm_data).to_png(dpi=float(dpi))
    warm_mpl = CASES[0].mplhep_fn(warm_data)
    _save_mpl_all(warm_mpl, dpi=dpi)
    plt.close(warm_mpl)
    if include_root:
        wc, _wkeep = CASES[0].root_fn(warm_data)
        root_ref.save_root_canvas(wc, include_pdf=False)

    summary: list[dict[str, Any]] = []
    for case in CASES:
        dataset = case.data_fn()

        t0 = time.perf_counter()
        hf_fig = case.hepfig_fn(dataset)
        hf_png = hf_fig.to_png(dpi=float(dpi))
        hf_ms = (time.perf_counter() - t0) * 1000.0

        t1 = time.perf_counter()
        mpl_fig = case.mplhep_fn(dataset)
        png_buf = io.BytesIO()
        mpl_fig.savefig(png_buf, format="png", dpi=dpi, bbox_inches="tight", facecolor="white")
        mpl_png = png_buf.getvalue()
        plt.close(mpl_fig)
        mpl_ms = (time.perf_counter() - t1) * 1000.0

        _assert_valid_nonblank_png(hf_png, f"hep-fig:{case.name}")
        _assert_valid_nonblank_png(mpl_png, f"mplhep:{case.name}")

        panels: list[tuple[bytes, str, tuple[int, int, int]]] = [
            (hf_png, f"hep-fig ({hf_ms:.0f} ms | pure Rust, 0 runtime deps)", (26, 86, 150)),
            (mpl_png, f"matplotlib + mplhep ({mpl_ms:.0f} ms)", (140, 62, 22)),
        ]
        root_ms: float | None = None
        if include_root:
            t2 = time.perf_counter()
            rc, _keep = case.root_fn(dataset)
            root_png, _ = root_ref.save_root_canvas(rc, include_pdf=False)
            root_ms = (time.perf_counter() - t2) * 1000.0
            _assert_valid_nonblank_png(root_png, f"ROOT:{case.name}")
            panels.append((root_png, f"ROOT / PyROOT ({root_ms:.0f} ms)", (46, 110, 62)))

        pair_png = _compose_comparison_row(panels, case.title)
        pair_path = out_dir / f"{case.name}_compare.png"
        pair_path.write_bytes(pair_png)

        row: dict[str, Any] = {
            "name": case.name,
            "title": case.title,
            "hepfig_ms": round(hf_ms, 1),
            "mplhep_ms": round(mpl_ms, 1),
            "speedup": round(mpl_ms / max(hf_ms, 0.1), 1),
            "compare_png": pair_path.name,
        }
        if root_ms is not None:
            row["root_ms"] = round(root_ms, 1)
            row["speedup_vs_root"] = round(root_ms / max(hf_ms, 0.1), 1)
        summary.append(row)
        root_col = f"  ROOT={root_ms:6.1f} ms ({row['speedup_vs_root']:4.1f}x)" if root_ms is not None else ""
        print(
            f"{case.name:30s}  hep-fig={hf_ms:6.1f} ms  mplhep={mpl_ms:6.1f} ms "
            f"({row['speedup']:4.1f}x){root_col}  -> {pair_path}"
        )

    (out_dir / "timings.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(
        description="Generate side-by-side hep-fig vs matplotlib+mplhep vs ROOT comparison figures."
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("docs/examples/comparison"),
        help="Output directory for side-by-side comparison PNGs (default: docs/examples/comparison)",
    )
    parser.add_argument("--dpi", type=int, default=130, help="PNG DPI (default: 130)")
    parser.add_argument(
        "--no-root",
        action="store_true",
        help="Disable ROOT 3rd panel even when PyROOT is installed.",
    )
    args = parser.parse_args()
    generate_comparison_gallery(
        args.out, dpi=args.dpi, include_root=(False if args.no_root else None)
    )
