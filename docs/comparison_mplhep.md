# `hep-fig` vs `matplotlib` + `mplhep` vs `ROOT`

Three-way public parity tests comparing **`hep-fig`** (pure-Rust native vector renderer, zero Python runtime dependencies) against **`matplotlib` + `mplhep`** and **`ROOT` / PyROOT** across **14 representative HEP figures** — from everyday linear/log 1D & 2D histograms to stacked Data/MC ratio plots, contours, limits, correlation matrices, trigger turn-ons, forest summaries, mass fits, and 3-pad categorical signal-region summaries — all rendered from the **exact same underlying data**.

Every plot below is generated directly by [`tests/python/test_mplhep_comparison.py`](../tests/python/test_mplhep_comparison.py) (with PyROOT reference renderers in [`tests/python/_root_reference.py`](../tests/python/_root_reference.py)).

## Drop-in histogram inputs

`hep_fig.hist(...)` and `hep_fig.hist2d(...)` directly accept PyROOT `TH1`/`TH2` objects, UHI `PlottableHistogram` objects (`uproot`, `hist`, `boost_histogram`), and NumPy `(counts, edges)` / `(H, xedges, yedges)` tuples with zero extra dependencies:

```python
# Pass the exact same histogram object to ROOT, mplhep, or hep-fig:
h1.Draw("HIST E1")                              # ROOT / PyROOT TH1D
hep.histplot(h1, yerr=True)                     # matplotlib + mplhep
hep_fig.hist(h1, draw="stepfilled", error_style="bars").save("z_peak.pdf")

# Same for 2D histograms (TH2D, uproot TH2, hist.Hist, or np.histogram2d):
h2.Draw("COLZ")                                 # ROOT / PyROOT TH2D
hep.hist2dplot(h2)                              # matplotlib + mplhep
hep_fig.hist2d(h2, log_z=True, palette="viridis").save("dijet_2d.pdf")
```

## Run the parity test suite

The test suite automatically skips optional engines (`matplotlib`/`mplhep`, `scipy`, `ROOT`) that are not installed in the current environment, and runs every installed comparison in full:

```bash
pytest -v tests/python/test_mplhep_comparison.py
```

Regenerate all 14 three-way side-by-side comparison PNGs (or 2-way with `--no-root`) and `timings.json`:

```bash
python tests/python/test_mplhep_comparison.py --out docs/examples/comparison
```

### What is verified

1. **Exact statistical parity vs SciPy & ROOT**:
   - 68.27% CL Garwood Poisson intervals (`hep_fig.garwood_errors`) match both `scipy.stats.chi2.ppf` and `ROOT.Math.gamma_quantile` to `< 1e-8` across `N = 0, 1, 2, 5, 10, 35, 131, 1000`.
   - 68.27% CL Clopper-Pearson efficiency intervals from raw `passed` / `total` counts match both `scipy.stats.beta.ppf` and `ROOT.TEfficiency.ClopperPearson` to `< 1e-8`.
2. **Drop-in object & file round-trip parity**:
   - The **exact same** PyROOT `TH1D`/`TH2D` (in-memory and reloaded from a real `.root` file via `uproot`), UHI 1.2.1 `PlottableHistogram`, and `np.histogram`/`np.histogram2d` tuples render cleanly in `hep-fig`, `mplhep`, and `ROOT`.
3. **Same-data visual & vector output parity across 14 plot families (linear, log-y, log-x+log-y, linear-z, log-z; CMS, ATLAS, LHCb themes)**:
   - Every engine consumes the exact same shared dataset dictionary and produces validated non-blank PNG and vector PDF (`%PDF-`) outputs (plus SVG for `hep-fig` and `matplotlib`).

## Summary & steady-state render times

Measured on Apple Silicon (`hep-fig` release build vs `matplotlib 3.11.1` + `mplhep 1.3.1` vs `ROOT 6.38.04`, 130 DPI PNG, after warm-up; see [`examples/comparison/timings.json`](examples/comparison/timings.json)):

| # | Figure | Axes / Theme | `hep-fig` | `matplotlib` + `mplhep` | `ROOT` | vs `mplhep` | vs `ROOT` |
|---:|---|---|---:|---:|---:|---:|---:|
| 1 | [Simple 1D Histogram — Linear Axes](#1-simple-1d-histogram--linear-axes-cms) | Lin X / Lin Y (CMS) | 9.8 ms | 111.2 ms | 12.8 ms | 11.4× | 1.3× |
| 2 | [Simple 1D Histogram — Log-Y Axis](#2-simple-1d-histogram--log-y-axis-cms) | Lin X / Log Y (CMS) | 13.1 ms | 137.7 ms | 16.0 ms | 10.5× | 1.2× |
| 3 | [1D Jet Cross-Section Spectrum — Log-X & Log-Y](#3-1d-jet-cross-section-spectrum--log-x--log-y-axes-cms) | Log X / Log Y (CMS) | 10.1 ms | 140.1 ms | 51.4 ms | 13.8× | 5.1× |
| 4 | [Simple 2D Histogram (`TH2D COLZ`) — Linear Z](#4-simple-2d-histogram-th2d-colz--linear-z-cms) | Lin X,Y,Z (CMS) | 13.3 ms | 168.8 ms | 30.4 ms | 12.7× | 2.3× |
| 5 | [2D Histogram (`TH2D COLZ`) — Log-Z Colorbar](#5-2d-histogram-th2d-colz--log-z-colorbar-cms) | Lin X,Y / Log Z (CMS) | 12.8 ms | 189.7 ms | 17.6 ms | 14.8× | 1.4× |
| 6 | [1D Data/MC Stacked Histogram + Ratio](#6-1d-datamc-stacked-histogram--ratio-cms) | Var bins / Log Y (CMS) | 21.9 ms | 684.7 ms | 71.5 ms | 31.2× | 3.3× |
| 7 | [1D Systematic Overlay + Ratio](#7-1d-systematic-overlay--ratio-atlas) | Lin X,Y (ATLAS) | 11.0 ms | 349.6 ms | 15.8 ms | 31.7× | 1.4× |
| 8 | [2D Binned Heatmap + Iso-Contours](#8-2d-binned-heatmap--iso-contours-atlas) | Lin X,Y,Z (ATLAS) | 23.2 ms | 240.7 ms | 18.9 ms | 10.4× | 0.8× |
| 9 | [1D Brazil-Band 95% CL Upper Limits](#9-1d-brazil-band-95-cl-upper-limits-cms) | Lin X / Log Y (CMS) | 10.3 ms | 137.0 ms | 22.8 ms | 13.3× | 2.2× |
| 10 | [2D Nuisance Correlation Matrix](#10-2d-nuisance-correlation-matrix-cms) | Cat X,Y / Diverging Z (CMS) | 13.0 ms | 163.5 ms | 28.3 ms | 12.6× | 2.2× |
| 11 | [Trigger Efficiency Turn-On + Data/MC Ratio](#11-trigger-efficiency-turn-on--datamc-ratio-cms) | Var bins / Lin Y (CMS) | 12.6 ms | 140.9 ms | 36.1 ms | 11.2× | 2.9× |
| 12 | [Horizontal Measurement Summary / Forest Plot](#12-horizontal-measurement-summary--forest-plot-cms) | Lin X / Cat Y (CMS) | 7.4 ms | 132.5 ms | 24.9 ms | 17.9× | 3.4× |
| 13 | [Invariant-Mass Fit + Pull Panel](#13-invariant-mass-fit--pull-panel-lhcb) | Lin X,Y (LHCb serif) | 12.0 ms | 233.3 ms | 34.1 ms | 19.5× | 2.8× |
| 14 | [3-Pad Categorical SR Summary: Yield + Ratio + Significance](#14-3-pad-categorical-sr-summary-yield--ratio--significance-cms) | Cat X / Log Y (CMS) | 32.3 ms | 237.8 ms | 26.1 ms | 7.4× | 0.8× |

---

## Side-by-Side Comparisons (`hep-fig` | `matplotlib + mplhep` | `ROOT`)

### 1. Simple 1D Histogram — Linear Axes (CMS)

Everyday single 1D histogram ($Z \to \mu^+\mu^-$ invariant mass peak, 30 uniform bins, linear x & y axes, `Sumw2` statistical error bars):

![Simple 1D Histogram — Linear Axes (CMS)](examples/comparison/simple_hist1d_linear_compare.png)

```python
fig = hep_fig.hist(
    edges=edges, values=values, errors=errors,
    label="Z #rightarrow #mu^{+}#mu^{#minus} (MC)",
    draw="stepfilled", color="#1F5A99", fill_color="#3F90DA", fill_alpha=0.28,
    error_style="bars", error_color="#1F5A99",
    x_title="m(#mu^{+}#mu^{#minus}) [GeV]", y_title="Events / 2 GeV", y_range=[0.0, 520.0],
    experiment="cms", status="Preliminary", lumi_label="138 fb^{-1} (13 TeV)",
)
# Or directly from a PyROOT TH1D / uproot / hist object: hep_fig.hist(h_zmass, draw="stepfilled", error_style="bars")
```

### 2. Simple 1D Histogram — Log-Y Axis (CMS)

Leading jet $p_{\mathrm{T}}$ spectrum spanning 4 orders of magnitude on a logarithmic y-axis with statistical error bars:

![Simple 1D Histogram — Log-Y Axis (CMS)](examples/comparison/simple_hist1d_logy_compare.png)

```python
fig = hep_fig.hist(
    edges=edges, values=values, errors=errors,
    label="Inclusive jets (anti-k_{T})",
    draw="stepfilled", color="#1F5A99", fill_color="#3F90DA", fill_alpha=0.22,
    error_style="bars", log_y=True, y_range=[0.3, 2.5e4],
    x_title="Leading jet p_{T} [GeV]", y_title="Events / 20 GeV",
    experiment="cms", status="Preliminary", lumi_label="138 fb^{-1} (13 TeV)",
)
```

### 3. 1D Jet Cross-Section Spectrum — Log-X & Log-Y Axes (CMS)

Variable-binned inclusive jet cross section spanning 2 decades in $p_{\mathrm{T}}$ (`20`–`2000` GeV) and 7 decades in $\mathrm{d}\sigma/\mathrm{d}p_{\mathrm{T}}$ with both log-x and log-y axes, grid lines, NLO theory uncertainty band, and data points:

![1D Jet Cross-Section Spectrum — Log-X & Log-Y Axes (CMS)](examples/comparison/spectrum_logx_logy_compare.png)

```python
fig = hep_fig.hist(
    edges=edges, log_x=True, log_y=True, x_range=[20.0, 2000.0], y_range=[2e-3, 1.5e6], grid=True,
    x_title="Jet p_{T} [GeV]", y_title="d#sigma / dp_{T} [pb / GeV]",
    experiment="cms", status="Preliminary", lumi_label="138 fb^{-1} (13 TeV)",
    histograms=[
        {"label": "NLO pQCD #pm scale", "values": theory, "errors": theory_err, "draw": "step", "color": "#3F90DA", "error_style": "band"},
        {"label": "Data (|y| < 0.5)", "values": data, "errors": data_err, "draw": "points", "color": "#000000", "error_style": "bars"},
    ],
)
```

### 4. Simple 2D Histogram (`TH2D COLZ`) — Linear Z (CMS)

20×20 binned 2D dijet $(\Delta\eta, \Delta\phi)$ distribution on a linear z Viridis color scale with zero-count bins masked white:

![Simple 2D Histogram (TH2D COLZ) — Linear Z (CMS)](examples/comparison/hist2d_linear_colz_compare.png)

```python
fig = hep_fig.hist2d(
    x_edges=x_edges, y_edges=y_edges, values=values,
    palette="viridis", log_z=False, z_range=[0.0, 120.0], mask_zeros=True,
    x_title="#Delta#eta(j_{1}, j_{2})", y_title="#Delta#phi(j_{1}, j_{2}) [rad]", z_title="Events / bin",
    experiment="cms", status="Preliminary", lumi_label="138 fb^{-1} (13 TeV)",
)
# Or directly from a PyROOT TH2D / uproot / hist object: hep_fig.hist2d(h2, palette="viridis", mask_zeros=True)
```

### 5. 2D Histogram (`TH2D COLZ`) — Log-Z Colorbar (CMS)

22×22 binned dijet kinematic triangle ($p_{\mathrm{T},2} \le p_{\mathrm{T},1}$) spanning 4 orders of magnitude on a logarithmic z-axis (`SetLogz()` / `LogNorm` / `log_z=True`) with empty bins masked white:

![2D Histogram (TH2D COLZ) — Log-Z Colorbar (CMS)](examples/comparison/hist2d_logz_colz_compare.png)

```python
fig = hep_fig.hist2d(
    x_edges=x_edges, y_edges=y_edges, values=values,
    palette="viridis", log_z=True, z_range=[0.8, 1.5e4], mask_zeros=True,
    x_title="Leading jet p_{T,1} [GeV]", y_title="Subleading jet p_{T,2} [GeV]", z_title="Events / bin",
    experiment="cms", status="Preliminary", lumi_label="138 fb^{-1} (13 TeV)",
)
```

### 6. 1D Data/MC Stacked Histogram + Ratio (CMS)

Variable-binned $p_{\mathrm{T}}^{\mathrm{miss}}$ stack (3 backgrounds, hatched SM uncertainty, dashed BSM signal, Garwood Poisson data, log-y main pad, and `Data / Pred.` ratio pad) from the exact same arrays:

![1D Data/MC Stacked Histogram + Ratio (CMS)](examples/comparison/hist_data_mc_cms_compare.png)

```python
# hep-fig (zero matplotlib/scipy/ROOT dependencies; Garwood errors & ratio pad computed automatically)
fig = hep_fig.data_mc(
    edges=edges,
    backgrounds={"Diboson": diboson, "W+jets": wjets, "t#bar{t}": ttbar},
    bkg_colors=["#832DB6", "#FFA90E", "#3F90DA"],
    bkg_err=bkg_err,
    data=data,
    signals=[("m(#tilde{#chi}) = 400 GeV", signal, "#BD1F01", "dashed")],
    experiment="cms", status="Preliminary", lumi="138 fb^{-1} (13 TeV)",
    x_title="p_{T}^{miss} [GeV]", y_title="Events / bin",
    log_y=True, y_range=(0.2, 4e3), ratio=True, ratio_range=(0.0, 2.2),
)
fig.save("data_mc.pdf")
```

### 7. 1D Systematic Overlay + Ratio (ATLAS)

Continuous-axis nominal vs JES $\pm 1\sigma$ shape variations on linear axes with MC statistical error band and lower `Var. / Nom.` ratio pad:

![1D Systematic Overlay + Ratio (ATLAS)](examples/comparison/hist_overlay_atlas_compare.png)

```python
fig = hep_fig.overlay(
    experiment="atlas", status="Internal", lumi_label="#sqrt{s} = 13 TeV, 140 fb^{-1}",
    edges=edges, x_title="m_{T} [GeV]", y_title="Events / bin",
    ratio=True, ratio_title="Var. / Nom.", ratio_range=[0.75, 1.25],
    series=[
        {"label": "Nominal", "values": nominal, "errors": nom_err, "color": "#0072B2", "fill_alpha": 0.20},
        {"label": "JES +1#sigma", "values": jes_up, "color": "#D55E00", "style": "dashed"},
        {"label": "JES #minus1#sigma", "values": jes_dn, "color": "#009E73", "style": "dotted"},
    ],
)
```

### 8. 2D Binned Heatmap + Iso-Contours (ATLAS)

24×24 kinematic-plane density map with Viridis colorbar and iso-contours (`[15, 35, 55, 75]`):

![2D Binned Heatmap + Iso-Contours (ATLAS)](examples/comparison/hist2d_contours_atlas_compare.png)

```python
fig = hep_fig.plane2d_plot(
    values=values, x_edges=x_edges, y_edges=y_edges,
    contour_levels=[15.0, 35.0, 55.0, 75.0], contour_labels=True, contour_color="#FFFFFF",
    palette="viridis", log_z=False, z_range=(0.0, 95.0),
    x_title="m(#tilde{g}) [GeV]", y_title="m(#tilde{#chi}_{1}^{0}) [GeV]", z_title="Expected events",
    experiment="atlas", status="Simulation Internal", lumi="#sqrt{s} = 13 TeV, 140 fb^{-1}",
)
fig.main.set_header(label_loc="above")
```

### 9. 1D Brazil-Band 95% CL Upper Limits (CMS)

$\pm 1\sigma$ / $\pm 2\sigma$ expected bands, dashed median expected, observed curve with markers, and red theory curve on a log-y axis:

![1D Brazil-Band 95% CL Upper Limits (CMS)](examples/comparison/brazil_limits_cms_compare.png)

```python
fig = hep_fig.brazil_plot(
    x=masses, exp=exp, exp_m1=exp_m1, exp_p1=exp_p1, exp_m2=exp_m2, exp_p2=exp_p2,
    obs=obs, theory=theory, y_range=(0.01, 30.0), log_y=True,
    band_1s_color="#60BA64", band_2s_color="#F5D33F",
    experiment="cms", status="Preliminary", lumi="138 fb^{-1} (13 TeV)",
)
```

### 10. 2D Nuisance Correlation Matrix (CMS)

6×6 symmetric correlation matrix in $[-1, 1]$ with diverging `RdBu` colormap, colorbar, rotated labels, and contrast-aware cell annotations:

![2D Nuisance Correlation Matrix (CMS)](examples/comparison/correlation_matrix_cms_compare.png)

```python
fig = hep_fig.table2d(
    experiment="cms", status="Preliminary", lumi_label="138 fb^{-1} (13 TeV)",
    x_labels=labels, y_labels=labels, values=corr_matrix,
    palette="rdbu", z_range=[-1.0, 1.0], z_title="Correlation #rho",
    annotate=True, fmt=".2f", x_label_angle=-35.0,
)
```

### 11. Trigger Efficiency Turn-On + Data/MC Ratio (CMS)

Variable-width binned efficiency curves computed directly from raw `passed` / `total` counts (exact 68% CL Clopper-Pearson intervals matching `ROOT.TEfficiency` and `scipy.stats.beta`, with zero dependencies) plus a lower `Data / MC` scale-factor ratio pad:

![Trigger Efficiency Turn-On + Data/MC Ratio (CMS)](examples/comparison/efficiency_turnon_cms_compare.png)

```python
fig = hep_fig.eff(
    experiment="cms", status="Preliminary", lumi_label="138 fb^{-1} (13 TeV)",
    x_title="Leading lepton p_{T} [GeV]", y_title="Trigger efficiency", y_range=[0.0, 1.22],
    ratio=True, ratio_title="Data / MC", ratio_range=[0.75, 1.25], legend_pos="bottom-right",
    series=[
        {"label": "MC simulation", "edges": edges, "passed": mc_passed, "total": mc_total, "color": "#3F90DA", "marker": "open_square"},
        {"label": "Data", "edges": edges, "passed": data_passed, "total": data_total, "color": "#000000", "marker": "circle"},
    ],
)
```

### 12. Horizontal Measurement Summary / Forest Plot (CMS)

Six channels + highlighted combined result with thick inner stat bars, thin capped total bars, shaded SM prediction band, and right-aligned asymmetric uncertainties:

![Horizontal Measurement Summary / Forest Plot (CMS)](examples/comparison/forest_summary_cms_compare.png)

```python
fig = hep_fig.forest(
    experiment="cms", status="Preliminary", lumi_label="138 fb^{-1} (13 TeV)",
    x_title="Signal strength #mu = #sigma / #sigma_{SM}", x_range=[0.45, 1.65],
    ref_value=1.0, ref_err=0.05, ref_label="SM (1.00 #pm 0.05)",
    entries=entries,
)
```

### 13. Invariant-Mass Fit + Pull Panel (LHCb)

LHCb serif typography (`TeX Gyre Termes` / `font=132`), Poisson data points, total fit PDF, shaded signal and dotted background components, and automatic lower pull panel:

![Invariant-Mass Fit + Pull Panel (LHCb)](examples/comparison/massfit_pulls_lhcb_compare.png)

```python
fig = hep_fig.massfit(
    experiment="lhcb", status="Preliminary", lumi_label="6 fb^{-1} (13 TeV)",
    x_title="m(K^{+}#pi^{#minus}) [GeV]", y_title="Candidates / (11.3 MeV)",
    edges=edges, counts=counts, fit_x=fit_x, fit_y=fit_tot, fit_label="Total fit", fit_color="#1F5A99",
    components=[
        {"label": "B^{0} #rightarrow K^{+}#pi^{#minus}", "y": fit_sig, "color": "#BD1F01", "style": "dashed", "fill_alpha": 0.16},
        {"label": "Combinatorial bkg.", "y": fit_bkg, "color": "#3D9350", "style": "dotted"},
    ],
)
```

### 14. 3-Pad Categorical SR Summary: Yield + Ratio + Significance (CMS)

Multi-region categorical signal-region summary with stacked SM backgrounds, hatched SM uncertainty, BSM signal overlay, Garwood data, vertical region dividers, `Data / Pred.` ratio pad, and signed Cousins-Highland significance pad:

![3-Pad Categorical SR Summary: Yield + Ratio + Significance (CMS)](examples/comparison/sr_summary_categorical_cms_compare.png)

```python
fig = hep_fig.sr_summary(
    categories=categories,
    backgrounds=[("Diboson", diboson, "#832DB6"), ("W+jets", wjets, "#FFA90E"), ("t#bar{t}", ttbar, "#3F90DA")],
    bkg_err=bkg_err, data=data,
    signals=[("m(#tilde{#chi}) = 250 GeV", signal, "#BD1F01", "dashed")],
    dividers=[3.0, 6.0], bottom="both", log_y=True, y_range=(0.2, 2e3),
    experiment="cms", status="Preliminary", lumi="138 fb^{-1} (13 TeV)",
)
```
