# Figure Gallery

Every figure type `hep-fig` produces, rendered from self-contained synthetic inputs in [`examples/inputs/`](examples/inputs/). Every command below runs directly from the repository root without a ROOT installation and supports `.pdf`, `.png`, and `.svg` outputs (`--format` / `--out`).

Run `hep-fig schema <figure>` (or `hep-fig schema --all`) to print machine-readable JSON input schemas and CLI syntax for scripts or LLM-assisted figure generation.

To regenerate all 26 figures, cross-experiment theme previews, and synthetic binary inputs (`limits.json`, `zscore.root`) in one step:

```bash
cargo run --example render_gallery
```

> **Cross-Tool Parity:** See **[`hep-fig` vs `matplotlib` + `mplhep` vs `ROOT`](comparison_mplhep.md)** (backed by [`tests/python/test_mplhep_comparison.py`](../tests/python/test_mplhep_comparison.py)) for 3-way side-by-side rendered comparisons produced from the exact same underlying data across 14 HEP plot families (linear/log 1D & 2D histograms, stacks, ratios, contours, limits, matrices, efficiencies, fits, and SR summaries).

## Cross-Experiment Themes (`--experiment`)

Every plot supports collaboration-authentic styling modeled on official LHC/HEP guidelines and `mplhep` via `--experiment cms|atlas|lhcb|alice|dune|none` and `--status TEXT` (or `"experiment"` / `"status"` / `"label_loc"` / `"extra_lines"` in JSON and Python). The four examples below render the exact same [`brazil.json`](examples/inputs/brazil.json) input under each LHC experiment's typography, stamp formatting, label placement, ticks, grid, and legend conventions:

| CMS (`--experiment cms`) | ATLAS (`--experiment atlas`) |
|---|---|
| **CMS** *Preliminary* above frame, sans-serif (TeX Gyre Heros), dotted grid, framed legend.<br>`hep-fig brazil docs/examples/inputs/brazil.json --experiment cms --status Preliminary --out theme_cms.png`<br><br>![CMS experiment theme](examples/figures/theme_cms.png) | ***ATLAS*** Internal (bold-italic) inside top-left with luminosity below, right/top axis titles, no grid, frameless legend.<br>`hep-fig brazil docs/examples/inputs/brazil.json --experiment atlas --status Internal --out theme_atlas.png`<br><br>![ATLAS experiment theme](examples/figures/theme_atlas.png) |
| **LHCb (`--experiment lhcb`)**<br>Serif typography (TeX Gyre Termes / Times) across all ticks, titles, and legend, `LHCb Preliminary` inside top-left, thicker frame, frameless legend.<br>`hep-fig brazil docs/examples/inputs/brazil.json --experiment lhcb --status Preliminary --out theme_lhcb.png`<br><br>![LHCb experiment theme](examples/figures/theme_lhcb.png) | **ALICE (`--experiment alice`)**<br>Bold upright **ALICE** Performance inside top-left, right/top axis titles, no grid, frameless legend.<br>`hep-fig brazil docs/examples/inputs/brazil.json --experiment alice --status Performance --out theme_alice.png`<br><br>![ALICE experiment theme](examples/figures/theme_alice.png) |

## Gallery

| Rendered Figure | Command & Inputs |
|---|---|
| **1. Stack Plot** (`hep-fig stack`)<br>Log-scale stacked backgrounds sorted by yield, red SM total, hatched uncertainty band, observed data with Garwood errors, ratio pad, and multi-tier brackets.<br><br>![Stack plot with ratio panel and bracket tiers](examples/figures/stack.png) | `hep-fig stack docs/examples/inputs/diagnostics.json --labels docs/examples/inputs/stack_labels.json --processes docs/examples/inputs/processes.toml --fit fit_b --out stack.png`<br><br>Inputs: [diagnostics.json](examples/inputs/diagnostics.json) · [stack_labels.json](examples/inputs/stack_labels.json) · [processes.toml](examples/inputs/processes.toml)<br>[Minimal input snippet ↓](#1-stack-plot) |
| **2. Expected Significance** (`hep-fig significance`)<br>Expected discovery significance per signal benchmark with printed `%.3f` values and custom labels via `--processes`.<br><br>![Expected significance per signal point](examples/figures/significance.png) | `hep-fig significance docs/examples/inputs/significance.json --processes docs/examples/inputs/processes.toml --out significance.png`<br><br>Inputs: [significance.json](examples/inputs/significance.json) · [processes.toml](examples/inputs/processes.toml)<br>[Minimal input snippet ↓](#2-expected-significance) |
| **3. Multi-Fit Significance Comparison** (`hep-fig points`)<br>Compares expected significance across 1 to 4 fits or channels per signal with distinct markers, value labels, legend, and cropped page.<br><br>![Multi-fit significance comparison points](examples/figures/points.png) | `hep-fig points docs/examples/inputs/points_spec.json --out points.png`<br><br>Input: [points_spec.json](examples/inputs/points_spec.json)<br>[Minimal input snippet ↓](#3-multi-fit-significance-comparison) |
| **4. 2D Yield Table** (`hep-fig cutflow2d --mode yield`)<br>Log-scale kBird heat map of per-bin yields across backgrounds, bold **Total Bkg** with thick horizontal dividers, and signals. Supports 6 modes (`yield`, `raw`, `effective`, `SoB`, `SoverSqrtB`, `Zbi`) and repeatable `--sum-row` subtotals.<br><br>![2D yield table](examples/figures/cutflow2d_yield.png) | `hep-fig cutflow2d docs/examples/inputs/yields.json --groups docs/examples/inputs/cutflow_groups.toml --processes docs/examples/inputs/processes.toml --lumi 138 --mode yield --out cutflow2d_yield.png`<br><br>Inputs: [yields.json](examples/inputs/yields.json) · [cutflow_groups.toml](examples/inputs/cutflow_groups.toml) · [processes.toml](examples/inputs/processes.toml)<br>[Minimal input snippet ↓](#4-2d-yield-and-sensitivity-tables-cutflow2d) |
| **5. 2D Sensitivity Table** (`hep-fig cutflow2d --mode Zbi`)<br>Linear-scale *Z*<sub>bi</sub> per bin for every signal (3% background uncertainty), with bold **Total Bkg** boxed in black along the bottom row.<br><br>![2D Zbi sensitivity table](examples/figures/cutflow2d_zbi.png) | `hep-fig cutflow2d docs/examples/inputs/yields.json --groups docs/examples/inputs/cutflow_groups.toml --processes docs/examples/inputs/processes.toml --lumi 138 --mode Zbi --out cutflow2d_zbi.png`<br><br>Uses the same inputs as row 4. Pass `--signal PATTERN` if signal names do not match the default `sig*`/`*signal*` rule.<br>[Minimal input snippet ↓](#4-2d-yield-and-sensitivity-tables-cutflow2d) |
| **6. Styled Yield Table with Sum Column & Custom Sum Rows** (`hep-fig tables`)<br>Cropped 2D yield table with a leading bold **Sum** column (compensated summation, errors in quadrature), bold horizontal summary dividers for custom `sum_rows` (**Top + VV**) and **Total Bkg**, custom labels, and automatic widening for dense tables.<br><br>![Styled yield table with Sum column and custom sum rows](examples/figures/tables_yield.png) | `hep-fig tables docs/examples/inputs/yields.json --tables docs/examples/inputs/cutflow_groups.toml --labels docs/examples/inputs/table_labels.json --lumi 138 --mode yield --out tables_yield.png`<br><br>Inputs: [yields.json](examples/inputs/yields.json) · [cutflow_groups.toml](examples/inputs/cutflow_groups.toml) · [table_labels.json](examples/inputs/table_labels.json)<br>[Minimal input snippet ↓](#5-styled-yield-table-with-sum-column-and-custom-sum-rows) |
| **7. Nuisance Impacts — Combine Style** (`hep-fig impacts`)<br>Multi-page nuisance pulls, constraints, and ±1σ POI impacts matching Combine's `plotImpacts.py`, with PDG-rounded POI header and unconstrained rate parameters.<br><br>![Combine-style nuisance impacts figure](examples/figures/impacts_combine.png) | `hep-fig impacts docs/examples/inputs/impacts.json --translate docs/examples/inputs/impacts_translate.json --out impacts_combine.png`<br><br>Inputs: [impacts.json](examples/inputs/impacts.json) · [impacts_translate.json](examples/inputs/impacts_translate.json)<br>[Minimal input snippet ↓](#6-nuisance-impacts-combine-and-custom-styles) |
| **8. Grouped Scale Factors / Pulls** (`hep-fig impacts --style custom`)<br>Single-pad post-fit scale factors (*k*<sup>θ</sup> from datacard `lnN` priors) or pulls (`--pulls`) grouped by systematic category.<br><br>![Custom grouped nuisance scale factors figure](examples/figures/impacts_custom.png) | `hep-fig impacts docs/examples/inputs/impacts.json --style custom --datacard docs/examples/inputs/datacard.txt --group all_impact --out impacts_custom.png`<br><br>Inputs: [impacts.json](examples/inputs/impacts.json) · [datacard.txt](examples/inputs/datacard.txt)<br>[Minimal input snippet ↓](#6-nuisance-impacts-combine-and-custom-styles) |
| **9. 2D Mass-Plane Limits — (*m*₁, *m*₂)** (`hep-fig limits`)<br>Delaunay-interpolated 95% CL upper limits on a log colour scale (19 reversible palettes via `--palette`, discrete `--n-levels`, auto-rasterized dense PDFs via `--rasterize`) with smooth expected and ±1σ exclusion contours (`<name>_can_MC`). Scales *r* by `--xsec` when given, or plots *r* directly.<br><br>![2D mass-mass exclusion limit plane](examples/figures/limits_mc.png) | `hep-fig limits docs/examples/inputs/limits.json --xsec docs/examples/inputs/xsec.csv --lumi-label "138 fb^{-1} (13 TeV)" --format png --out limits_out`<br><br>Inputs: [limits.json](examples/inputs/limits.json) · [xsec.csv](examples/inputs/xsec.csv)<br>[Minimal input snippet ↓](#7-2d-mass-plane-limits) |
| **10. 2D Mass-Splitting Limits — (*m*₁, Δ*m*)** (`hep-fig limits`)<br>Companion mass-splitting plane (`<name>_can_dM`) written alongside `can_MC` by the same `hep-fig limits` command.<br><br>![2D mass-splitting exclusion limit plane](examples/figures/limits_dm.png) | `hep-fig limits docs/examples/inputs/limits.json --xsec docs/examples/inputs/xsec.csv --x-title "m_{1} [GeV]" --dm-title "#Delta m [GeV]" --lumi-label "138 fb^{-1} (13 TeV)" --format png --out limits_out`<br><br>Omit `--xsec` to plot the 95% CL upper limit on signal strength *r* directly.<br>[Minimal input snippet ↓](#7-2d-mass-plane-limits) |
| **11. Post-Fit Z-Score Pull Distribution** (`hep-fig zscore`)<br>Top-level ROOT `TH1` pull distribution read natively via `hep-root`, overlaid with a Gaussian from the stored histogram mean and standard deviation plus a `(Data − Model)/Error` ratio pad.<br><br>![Post-fit z-score pull distribution with Gaussian overlay](examples/figures/zscore.png) | `hep-fig zscore docs/examples/inputs/zscore.root --hist histz --out zscore.png`<br><br>Input: [zscore.root](examples/inputs/zscore.root) (generated without ROOT via `hep_root::write` in [examples/render_gallery.rs](../examples/render_gallery.rs))<br>[Details ↓](#8-post-fit-z-score-pull-distribution) |
| **12. 1D Brazil-Band Exclusion Limits** (`hep-fig brazil`)<br>95% CL upper limits vs. a 1D parameter with ±1σ green and ±2σ yellow bands, dashed median expected, solid observed curve with markers, optional theory curve and ±1σ band, and optional reference line.<br><br>![1D Brazil-band 95% CL exclusion limit plot](examples/figures/brazil.png) | `hep-fig brazil docs/examples/inputs/brazil.json --out brazil.png`<br><br>Input: [brazil.json](examples/inputs/brazil.json) · Schema: `hep-fig schema brazil`<br>[Minimal input snippet ↓](#9-1d-brazil-band-exclusion-limits) |
| **13. 1D Profile Likelihood / NLL Scan** (`hep-fig nll`)<br>Negative log-likelihood scan (−2 Δ ln *L* vs. POI) supporting multiple overlaid curves (stat+syst, stat-only, expected), dashed 68% and 95% CL lines, and optional best-fit interval callout.<br><br>![1D profile likelihood scan with 68% and 95% CL lines](examples/figures/nll.png) | `hep-fig nll docs/examples/inputs/nll.json --out nll.png`<br><br>Input: [nll.json](examples/inputs/nll.json) · Schema: `hep-fig schema nll`<br>[Minimal input snippet ↓](#10-1d-profile-likelihood--nll-scan) |
| **14. 2D Correlation / Migration Matrix** (`hep-fig matrix`)<br>Square or rectangular heatmap supporting all 19 reversible palettes (`rdbu` default, `viridis`, `bird`, `ylgnbu_r`, ...), custom `palette_stops`, discrete `n_levels`/`z_levels`, optional `log_z`, auto-contrasting cell numbers, reference dividers, rotated annotations, and colour bar.<br><br>![2D parameter correlation matrix heatmap](examples/figures/matrix.png) | `hep-fig matrix docs/examples/inputs/matrix.json --out matrix.png`<br><br>Input: [matrix.json](examples/inputs/matrix.json) · Schema: `hep-fig schema matrix`<br>[Minimal input snippet ↓](#11-2d-correlation--migration-matrix) |
| **15. 1D Histogram Overlay & Shape Comparison** (`hep-fig overlay`)<br>Continuous-axis stepped histograms with optional unit-area normalization, translucent uncertainty bands, custom line styles, and a lower ratio pad comparing variations against a reference.<br><br>![1D normalized histogram overlay with systematic ratio pad](examples/figures/overlay.png) | `hep-fig overlay docs/examples/inputs/overlay.json --out overlay.png`<br><br>Input: [overlay.json](examples/inputs/overlay.json) · Schema: `hep-fig schema overlay`<br>[Minimal input snippet ↓](#12-1d-histogram-overlay--shape-comparison) |
| **16. Measurement Summary / Forest Plot** (`hep-fig forest`)<br>Horizontal summary of independent measurements with thick inner statistical bars, thin outer total bars with end caps, vertical reference prediction band, horizontal section dividers, and right-aligned numeric values.<br><br>![Horizontal measurement summary forest plot](examples/figures/forest.png) | `hep-fig forest docs/examples/inputs/forest.json --out forest.png`<br><br>Input: [forest.json](examples/inputs/forest.json) · Schema: `hep-fig schema forest`<br>[Minimal input snippet ↓](#13-measurement-summary--forest-plot) |
| **17. Goodness-of-Fit Distribution** (`hep-fig gof`)<br>Toy-experiment test-statistic histogram (from raw `toys` or pre-binned `edges`/`counts`), crimson shaded tail beyond the observed statistic, bold downward arrow, optional scaled χ² PDF overlay, and automatic *p*-value.<br><br>![Goodness-of-fit test-statistic distribution with observed arrow and p-value](examples/figures/gof.png) | `hep-fig gof docs/examples/inputs/gof.json --out gof.png`<br><br>Input: [gof.json](examples/inputs/gof.json) · Schema: `hep-fig schema gof`<br>[Minimal input snippet ↓](#14-goodness-of-fit-distribution) |
| **18. Efficiency / Trigger Turn-On Curves** (`hep-fig eff`)<br>Binned efficiency turn-on curves accepting either precomputed values or raw `passed`/`total` counts (exact 68% CL Clopper-Pearson intervals), dashed plateau line, and optional lower Data/MC scale-factor ratio pad.<br><br>![Trigger turn-on efficiency curves with Clopper-Pearson intervals and Data/MC ratio](examples/figures/eff.png) | `hep-fig eff docs/examples/inputs/eff.json --out eff.png`<br><br>Input: [eff.json](examples/inputs/eff.json) · Schema: `hep-fig schema eff`<br>[Minimal input snippet ↓](#15-efficiency--trigger-turn-on-curves) |
| **19. ROC / Classifier Performance Curves** (`hep-fig roc`)<br>Signal efficiency vs. background efficiency (or background rejection `1/ε_B`) on a log y-axis, with automatic trapezoidal AUC in the legend, random-classifier diagonal, and labelled working-point markers.<br><br>![ROC classifier performance curves with AUC and working points](examples/figures/roc.png) | `hep-fig roc docs/examples/inputs/roc.json --out roc.png`<br><br>Input: [roc.json](examples/inputs/roc.json) · Schema: `hep-fig schema roc`<br>[Minimal input snippet ↓](#16-roc--classifier-performance-curves) |
| **20. Invariant-Mass Fit & Pulls** (`hep-fig massfit`, shown in **LHCb** theme)<br>Binned data with Poisson error bars, smooth total fit curve, shaded/styled signal and background PDF components, and lower pull panel with ±1σ/±2σ reference bands. Shown here in LHCb serif (`TeX Gyre Termes`) styling.<br><br>![LHCb-styled invariant-mass fit with component PDFs and pull panel](examples/figures/massfit.png) | `hep-fig massfit docs/examples/inputs/massfit.json --out massfit.png`<br><br>Input: [massfit.json](examples/inputs/massfit.json) · Schema: `hep-fig schema massfit`<br>[Minimal input snippet ↓](#17-invariant-mass-fit--pulls) |
| **21. Spectrum / *R*<sub>AA</sub> with Stat Bars & Syst Boxes** (`hep-fig spectrum`, shown in **ALICE** theme)<br>Measured data points with vertical statistical bars and translucent outlined systematic uncertainty boxes, optional theory bands, reference unity line, and pinned global normalization uncertainty box.<br><br>![ALICE-styled nuclear modification factor R_AA with stat bars and syst boxes](examples/figures/spectrum.png) | `hep-fig spectrum docs/examples/inputs/spectrum.json --out spectrum.png`<br><br>Input: [spectrum.json](examples/inputs/spectrum.json) · Schema: `hep-fig schema spectrum`<br>[Minimal input snippet ↓](#18-spectrum--r_aa-with-stat-bars--syst-boxes) |
| **22. Generic 1D Histogram** (`hep-fig hist` / `hist1d`)<br>Simple, general-purpose 1D histogram accepting pre-binned `edges`/`values` or raw unbinned `samples` + `bins`, with `step`, `stepfilled`, `bar`, `points`, `line`, and `stacked` modes, named/hex/theme colours, hatch patterns, 8 line styles, log-x and log-y scales, major/minor grids, collision-avoiding `legend_pos: "auto"`, unclipped outlined markers, rotated annotations, reference cut lines, and optional stats box.<br><br>![Generic 1D log-log histogram with hatch, dashed outline, data points, minor grid, and cut line](examples/figures/hist.png) | `hep-fig hist docs/examples/inputs/hist.json --out hist.png`<br><br>Input: [hist.json](examples/inputs/hist.json) · Schema: `hep-fig schema hist`<br>[Minimal input snippet ↓](#19-generic-1d-histogram) |
| **23. 2D Phase-Space / Dalitz Density Map** (`hep-fig hist2d`, shown in **ATLAS** theme)<br>Continuous 2D binned heatmap with 19 reversible palettes (`viridis`, `bird`, `plasma`, `inferno`, `magma`, `cividis`, `turbo`, `coolwarm`, `rdbu`, `ylgnbu`, `ylorrd`, `pubu`, `pubugn`, `bupu`, `spectral`, `blues`, `reds`, `greens`, `greys` + `*_r`), custom `palette_stops`, zero-bin masking for kinematic boundaries, overlaid curves, and colour bar. Shown here in bold-italic **ATLAS** styling.<br><br>![ATLAS-styled 2D Dalitz phase-space density heatmap](examples/figures/hist2d.png) | `hep-fig hist2d docs/examples/inputs/hist2d.json --out hist2d.png`<br><br>Input: [hist2d.json](examples/inputs/hist2d.json) · Schema: `hep-fig schema hist2d`<br>[Minimal input snippet ↓](#20-generic-2d-histogram--dalitz-density-map) |
| **24. Generic 2D Histogram — Log-X, Log-Y, Log-Z + Grid + Contours** (`hep-fig hist2d`)<br>Generic 2D histogram demonstrating logarithmic scaling on all three axes (`log_x`, `log_y`, `log_z`), `inferno` palette, dashed major & minor over-cell grid lines, and marching-squares iso-contours. Also supports raw unbinned `(x, y)` binning, proportional `box` mode, and cell text values.<br><br>![Generic 2D log-x/log-y/log-z histogram with inferno palette, grid lines, and white iso-contours](examples/figures/hist2d_log.png) | `hep-fig hist2d docs/examples/inputs/hist2d_log.json --out hist2d_log.png`<br><br>Input: [hist2d_log.json](examples/inputs/hist2d_log.json) · Schema: `hep-fig schema hist2d`<br>[Minimal input snippet ↓](#20-generic-2d-histogram--dalitz-density-map) |
| **25. Dense 2D Plane — Bands, Auto-Legend, Rotated Labels & Rasterized PDF** (`hep-fig hist2d`)<br>100×100 auto-rasterized 20-level discrete `ylgnbu_r` heatmap (compact PDF with vector axes/contours), shaded ±1σ exclusion ribbon with compound 3-line expected swatch, frameless auto-corner legend (`legend_pos: "auto"`), dynamically rotated diagonal label (`slope: 1.0`), and unclipped frame-border markers (`clip_markers: false`).<br><br>![Dense 2D plane with 20-level YlGnBu_r palette, shaded band, compound legend, rotated diagonal annotation, and unclipped frame-border diamonds](examples/figures/hist2d_bands.png) | `hep-fig hist2d docs/examples/inputs/hist2d_bands.json --out hist2d_bands.png`<br><br>Input: [hist2d_bands.json](examples/inputs/hist2d_bands.json) · Schema: `hep-fig schema hist2d`<br>[Minimal input snippet ↓](#20-generic-2d-histogram--dalitz-density-map) |
| **26. Yields Report** (`hep-fig yields-report`)<br>Signal and background of a finished study in every bin as 3D bars, split by process or source. The same command puts up to 9 studies on one offline HTML page with yield table, 3D and 2D views, distributions inside every bin, and exclusion contour.<br><br>![Signal and background yields of one study as 3D bars over flavour and missing momentum](examples/figures/yields_report.png) | `hep-fig yields-report docs/examples/inputs/yields_report/current --out yields_report.png`<br><br>`hep-fig yields-report docs/examples/inputs/yields_report/current docs/examples/inputs/yields_report/tight --out compare.html`<br><br>Inputs: [current/](examples/inputs/yields_report/current/) · [tight/](examples/inputs/yields_report/tight/) · Guide: [yields_report.md](yields_report.md)<br>[Minimal input snippet ↓](#21-yields-report) |

---

## Minimal Input Snippets

### 1. Stack Plot

```bash
hep-fig stack docs/examples/inputs/diagnostics.json \
  --labels docs/examples/inputs/stack_labels.json \
  --processes docs/examples/inputs/processes.toml \
  --fit fit_b --out stack.png
```

`diagnostics.json` (excerpt — full file: [`examples/inputs/diagnostics.json`](examples/inputs/diagnostics.json)):

```json
{
  "bins": ["sr_lo_ee", "sr_lo_mumu", "sr_mid_ee", "sr_mid_mumu"],
  "data": {"sr_lo_ee": 412, "sr_lo_mumu": 458},
  "fit_b": {
    "bins": {
      "sr_lo_ee": {
        "processes": {"ttbar": [185.0, 14.2], "DY": [148.0, 12.1]},
        "total_background": [421.0, 19.5]
      }
    }
  }
}
```

`stack_labels.json` (excerpt — full file: [`examples/inputs/stack_labels.json`](examples/inputs/stack_labels.json)):

```json
{
  "figures": [{
    "name": "dilepton_regions",
    "heading": "2#it{l} Analysis, 138 fb^{-1} (13 TeV)",
    "channels": ["sr_lo_ee", "sr_lo_mumu", "sr_mid_ee", "sr_mid_mumu"],
    "ticks": ["e^{+}e^{-}", "#mu^{+}#mu^{-}", "e^{+}e^{-}", "#mu^{+}#mu^{-}"],
    "tiers": [
      {"caption": "p_{T}(ll)", "brackets": [[1, 2, "[50, 100]"], [3, 4, "[100, 200]"]]},
      {"caption": "Cat.", "brackets": [[1, 4, "Control"]]}
    ]
  }]
}
```

### 2. Expected Significance

```bash
hep-fig significance docs/examples/inputs/significance.json \
  --processes docs/examples/inputs/processes.toml \
  --out significance.png
```

`significance.json` ([full file](examples/inputs/significance.json)):

```json
{
  "sig_m200": {"significance": 4.28, "q0": 18.32, "best_r": 1.0},
  "sig_m300": {"significance": 3.45, "q0": 11.90, "best_r": 1.0},
  "sig_m400": {"significance": 2.61, "q0": 6.81, "best_r": 1.0}
}
```

`processes.toml` ([full file](examples/inputs/processes.toml)):

```toml
[process."sig_m200"]
label = "Signal (m = 200 GeV)"
```

### 3. Multi-Fit Significance Comparison

```bash
hep-fig points docs/examples/inputs/points_spec.json --out points.png
```

`points_spec.json` ([full file](examples/inputs/points_spec.json)):

```json
{
  "title": "Expected significance, 138 fb^{-1} (13 TeV)",
  "series": [
    ["Channel A", {"sig_m200": 2.85, "sig_m300": 2.30}],
    ["Channel B", {"sig_m200": 3.12, "sig_m300": 2.58}],
    ["Combined",  {"sig_m200": 4.28, "sig_m300": 3.45}]
  ],
  "signals": ["sig_m200", "sig_m300"],
  "labels": {"sig_m200": "m_{X} = 200 GeV", "sig_m300": "m_{X} = 300 GeV"}
}
```

### 4. 2D Yield and Sensitivity Tables (`cutflow2d`)

```bash
hep-fig cutflow2d docs/examples/inputs/yields.json \
  --groups docs/examples/inputs/cutflow_groups.toml \
  --processes docs/examples/inputs/processes.toml \
  --lumi 138 --mode yield,Zbi --format png --out tables_out

# Optional repeatable custom summary rows with bold labels and horizontal dividers:
hep-fig cutflow2d docs/examples/inputs/yields.json \
  --groups docs/examples/inputs/cutflow_groups.toml --lumi 138 --mode yield \
  --sum-row "Top + VV=ttbar,diboson@diboson" --out cutflow_subtotals.png
```

`yields.json` (`{bin: {process: {"nominal": [raw, yield, err]}}}`, [full file](examples/inputs/yields.json)):

```json
{
  "SR_bin1": {
    "ttbar":    {"nominal": [4820, 185.0, 9.4]},
    "DY":       {"nominal": [3190, 148.0, 8.8]},
    "sig_m300": {"nominal": [980,  24.5,  1.4]}
  }
}
```

`cutflow_groups.toml` ([full file](examples/inputs/cutflow_groups.toml)):

```toml
[[group]]
name = "SignalRegion"
include = ["SR_*"]
```

### 5. Styled Yield Table with Sum Column and Custom Sum Rows

```bash
hep-fig tables docs/examples/inputs/yields.json \
  --tables docs/examples/inputs/cutflow_groups.toml \
  --labels docs/examples/inputs/table_labels.json \
  --lumi 138 --mode yield --out tables_yield.png
```

`table_labels.json` ([full file](examples/inputs/table_labels.json)):

```json
{
  "process_labels": {"ttbar": "t#bar{t}", "sig_m300": "Signal (m = 300 GeV)"},
  "bin_labels":     {"SR_bin1": "p_{T} [50, 100]", "SR_bin5": "p_{T} > 450 GeV"},
  "group_titles":   {"SignalRegion": "Signal Region Yield Summary"},
  "sum_rows": [
    {"name": "Top + VV", "include": ["ttbar", "diboson"], "after": "diboson"}
  ]
}
```

Omit `"include"` in a `sum_rows` entry (or pass `--sum-row "Subtotal@DY"`) to automatically sum every non-summary row visually above it since the preceding summary row.

### 6. Nuisance Impacts (Combine and Custom Styles)

```bash
# Combine plotImpacts.py style (default)
hep-fig impacts docs/examples/inputs/impacts.json \
  --translate docs/examples/inputs/impacts_translate.json \
  --out impacts_combine.png

# Custom grouped scale-factor style (omit --datacard or pass --pulls for pull mode)
hep-fig impacts docs/examples/inputs/impacts.json \
  --style custom --datacard docs/examples/inputs/datacard.txt \
  --group all_impact --out impacts_custom.png
```

`impacts.json` ([full file](examples/inputs/impacts.json)):

```json
{
  "POIs": [{"name": "r", "fit": [0.88, 1.04, 1.22]}],
  "method": "default",
  "params": [
    {
      "name": "JES", "type": "Gaussian",
      "prefit": [-1.0, 0.0, 1.0], "fit": [-0.52, 0.24, 0.96],
      "r": [0.95, 1.04, 1.14], "impact_r": 0.10
    },
    {
      "name": "scale_ttbar", "type": "Unconstrained",
      "prefit": [0.5, 1.0, 1.5], "fit": [0.91, 1.03, 1.16],
      "r": [1.10, 1.04, 0.98], "impact_r": 0.06
    }
  ]
}
```

`datacard.txt` ([full file](examples/inputs/datacard.txt)):

```text
JES    lnN 1.08 1.06 -
MuR    lnN 1.12 -    1.08
BtagHF lnN 1.05 1.04 -
```

### 7. 2D Mass-Plane Limits

```bash
hep-fig limits docs/examples/inputs/limits.json \
  --xsec docs/examples/inputs/xsec.csv \
  --lumi-label "138 fb^{-1} (13 TeV)" \
  --format png --out limits_out
```

`limits.json` (excerpt — signal name `*_m1_m2` or CollectLimits numeric key, [full file](examples/inputs/limits.json)):

```json
{
  "sig_200_180": {"exp-1": 0.42, "exp0": 0.58, "exp+1": 0.81, "obs": 0.55},
  "sig_400_260": {"exp-1": 0.56, "exp0": 0.78, "exp+1": 1.09, "obs": 0.73}
}
```

`xsec.csv` (optional; CSV/TSV/JSON/TOML, [full file](examples/inputs/xsec.csv)):

```csv
mass,xsec_fb
200,500.0
400,26.5
600,1.45
```

### 8. Post-Fit Z-Score Pull Distribution

```bash
hep-fig zscore docs/examples/inputs/zscore.root --hist histz --out zscore.png
```

Accepts any ROOT file containing top-level `TH1F`, `TH1D`, or `TH1I` histograms (for example [`examples/inputs/zscore.root`](examples/inputs/zscore.root), built without ROOT in [`examples/render_gallery.rs`](../examples/render_gallery.rs)). Pass `--list` to print all histograms along with their stored entries, mean, and standard deviation.

### 9. 1D Brazil-Band Exclusion Limits

```bash
hep-fig brazil docs/examples/inputs/brazil.json --out brazil.png
```

`brazil.json` (excerpt — [full file](examples/inputs/brazil.json)):

```json
{
  "lumi_label": "138 fb^{-1} (13 TeV)",
  "x_title": "Resonance mass m_{X} [GeV]",
  "y_title": "95% CL upper limit on #sigma #times B [fb]",
  "x": [200, 400, 600, 800, 1000],
  "exp": [26.0, 8.8, 3.8, 2.0, 1.25],
  "exp_m1": [18.8, 6.3, 2.7, 1.45, 0.90],
  "exp_p1": [36.4, 12.4, 5.4, 2.85, 1.80],
  "exp_m2": [14.0, 4.7, 2.05, 1.10, 0.68],
  "exp_p2": [49.0, 16.8, 7.3, 3.90, 2.45],
  "obs": [30.2, 9.6, 4.2, 2.25, 1.32],
  "theory": [140.0, 17.5, 3.4, 0.84, 0.25],
  "theory_label": "Theory (NLO #pm 1#sigma)"
}
```

### 10. 1D Profile Likelihood / NLL Scan

```bash
hep-fig nll docs/examples/inputs/nll.json --out nll.png
```

`nll.json` (excerpt — [full file](examples/inputs/nll.json)):

```json
{
  "lumi_label": "138 fb^{-1} (13 TeV)",
  "x_title": "Signal strength #mu",
  "best_fit_label": "#hat{#mu} = 1.04^{+0.17}_{-0.16}",
  "curves": [
    {"label": "Observed (stat. + syst.)", "x": [0.6, 0.8, 1.04, 1.3, 1.5], "y": [6.85, 2.08, 0.0, 2.26, 6.62]},
    {"label": "Observed (stat. only)",    "x": [0.7, 0.85, 1.04, 1.25, 1.4], "y": [7.25, 2.40, 0.0, 2.64, 7.30], "style": "dashed"}
  ]
}
```

### 11. 2D Correlation / Migration Matrix

```bash
hep-fig matrix docs/examples/inputs/matrix.json --out matrix.png
```

`matrix.json` (excerpt — [full file](examples/inputs/matrix.json)):

```json
{
  "lumi_label": "138 fb^{-1} (13 TeV)",
  "palette": "rdbu",
  "x_labels": ["#mu", "JES", "b-tag", "t#bar{t} norm"],
  "values": [
    [ 1.00, -0.36,  0.22, -0.58],
    [-0.36,  1.00, -0.19,  0.41],
    [ 0.22, -0.19,  1.00, -0.29],
    [-0.58,  0.41, -0.29,  1.00]
  ]
}
```

### 12. 1D Histogram Overlay & Shape Comparison

```bash
hep-fig overlay docs/examples/inputs/overlay.json --out overlay.png
```

`overlay.json` (excerpt — [full file](examples/inputs/overlay.json)):

```json
{
  "x_title": "Leading jet p_{T} [GeV]",
  "normalize": true,
  "ratio_title": "Var. / Nom.",
  "edges": [30, 55, 80, 110, 145, 185],
  "series": [
    {"label": "Nominal",          "values": [420, 860, 1120, 980, 740], "errors": [18, 25, 28, 26, 23]},
    {"label": "JES up (+1#sigma)",   "values": [372, 812, 1108, 1005, 782], "style": "dashed"},
    {"label": "JES down (-1#sigma)", "values": [468, 905, 1126, 948, 694],  "style": "dotted"}
  ]
}
```

### 13. Measurement Summary / Forest Plot

```bash
hep-fig forest docs/examples/inputs/forest.json --out forest.png
```

`forest.json` ([full file](examples/inputs/forest.json)):

```json
{
  "lumi_label": "138 fb^{-1} (13 TeV)",
  "x_title": "Signal strength #mu",
  "ref_value": 1.00, "ref_err": 0.04, "ref_label": "SM (1.00 #pm 0.04)",
  "entries": [
    {"label": "2#it{l} (e^{+}e^{-})", "value": 1.12, "stat": 0.16, "syst": 0.12},
    {"label": "3#it{l} category",     "value": 0.89, "stat": 0.19, "syst": 0.12},
    {"label": "Combined",             "value": 1.03, "stat_lo": 0.07, "stat_hi": 0.08, "syst_lo": 0.07, "syst_hi": 0.08, "bold": true, "divider_above": true}
  ]
}
```

### 14. Goodness-of-Fit Distribution

```bash
hep-fig gof docs/examples/inputs/gof.json --out gof.png
```

`gof.json` (pre-binned `edges`/`counts` or raw `toys` array — [full file](examples/inputs/gof.json)):

```json
{
  "lumi_label": "138 fb^{-1} (13 TeV)",
  "x_title": "Saturated test statistic t = -2 ln #lambda",
  "y_title": "Toy experiments / 2.0",
  "observed": 23.6,
  "ndof": 20,
  "edges": [4, 8, 12, 16, 20, 24, 28, 32, 36, 40],
  "counts": [3, 41, 141, 240, 238, 167, 94, 46, 20]
}
```

### 15. Efficiency / Trigger Turn-On Curves

```bash
hep-fig eff docs/examples/inputs/eff.json --out eff.png
```

`eff.json` (raw `passed`/`total` for exact Clopper-Pearson intervals, or precomputed `eff`/`err_lo`/`err_hi` — [full file](examples/inputs/eff.json)):

```json
{
  "x_title": "Offline lepton p_{T} [GeV]",
  "y_title": "Trigger efficiency",
  "ratio_ref": 1, "ratio_title": "Data / MC",
  "series": [
    {"label": "Data",       "edges": [15, 22, 26, 30, 38, 64, 125], "passed": [90, 294, 654, 1050, 1412, 1474], "total": [1500, 1500, 1500, 1500, 1500, 1500]},
    {"label": "Simulation", "edges": [15, 22, 26, 30, 38, 64, 125], "passed": [96, 315, 690, 1088, 1430, 1484], "total": [1500, 1500, 1500, 1500, 1500, 1500]}
  ]
}
```

### 16. ROC / Classifier Performance Curves

```bash
hep-fig roc docs/examples/inputs/roc.json --out roc.png
```

`roc.json` (excerpt — [full file](examples/inputs/roc.json)):

```json
{
  "lumi_label": "13 TeV",
  "show_auc": true,
  "curves": [
    {
      "label": "Graph NN",
      "sig_eff": [0.10, 0.40, 0.70, 0.90, 1.00],
      "bkg_eff": [0.00018, 0.0014, 0.0095, 0.075, 1.00],
      "working_points": [{"label": "Medium", "sig_eff": 0.80, "bkg_eff": 0.022}]
    },
    {
      "label": "Boosted Decision Tree", "style": "dashed",
      "sig_eff": [0.10, 0.40, 0.70, 0.90, 1.00],
      "bkg_eff": [0.00045, 0.0038, 0.025, 0.16, 1.00]
    }
  ]
}
```

### 17. Invariant-Mass Fit & Pulls

```bash
hep-fig massfit docs/examples/inputs/massfit.json --out massfit.png
# Override theme on any spec: --experiment cms|atlas|lhcb|alice|dune|none
```

`massfit.json` (excerpt — [full file](examples/inputs/massfit.json)):

```json
{
  "experiment": "lhcb",
  "status": "Preliminary",
  "lumi_label": "9 fb^{-1}",
  "extra_lines": ["B^{+} #rightarrow J/#psi K^{+}"],
  "x_title": "m(J/#psi K^{+}) [MeV/c^{2}]",
  "y_title": "Candidates / (7.5 MeV/c^{2})",
  "edges": [5160, 5200, 5240, 5280, 5320, 5360, 5400],
  "counts": [132, 85, 118, 648, 102, 31],
  "fit_x": [5160, 5200, 5240, 5280, 5320, 5360, 5400],
  "fit_y": [128, 88, 114, 655, 98, 32, 26],
  "components": [
    {"label": "Signal peak", "y": [0, 0, 72, 620, 62, 0, 0], "fill_alpha": 0.25, "style": "solid"},
    {"label": "Combinatorial", "y": [52, 46, 42, 35, 36, 32, 26], "style": "dashed"}
  ]
}
```

### 18. Spectrum / R_AA with Stat Bars & Syst Boxes

```bash
hep-fig spectrum docs/examples/inputs/spectrum.json --out spectrum.png
```

`spectrum.json` (excerpt — [full file](examples/inputs/spectrum.json)):

```json
{
  "experiment": "alice",
  "status": "Preliminary",
  "extra_lines": ["Pb#minusPb, #sqrt{s_{NN}} = 5.02 TeV", "|#eta| < 0.8"],
  "x_title": "p_{T} [GeV/c]", "y_title": "R_{AA}",
  "log_x": true, "ref_line": 1.0, "norm_err": 0.048,
  "series": [
    {"label": "0#minus10% central", "x": [1.1, 3.0, 7.5, 20.0], "y": [0.44, 0.35, 0.15, 0.37], "stat": [0.015, 0.013, 0.012, 0.028], "syst": [0.036, 0.028, 0.017, 0.034]}
  ]
}
```

### 19. Generic 1D Histogram

```bash
hep-fig hist docs/examples/inputs/hist.json --out hist.png
# Alias: `hep-fig hist1d ...`  |  Python: `hep_fig.hist(...)` / `hep_fig.hist1d(...)`
```

`hist.json` (accepts pre-binned `edges`/`values`, raw unbinned `samples` + `bins`, or multiple overlaid/stacked `histograms` — [full file](examples/inputs/hist.json)):

```json
{
  "experiment": "none",
  "lumi_label": "#sqrt{s} = 13.6 TeV",
  "x_title": "Jet p_{T} [GeV]", "y_title": "Events / bin",
  "log_x": true, "log_y": true,
  "grid": true, "minor_grid": true, "grid_style": "dashed",
  "edges": [10, 15, 22, 32, 46, 68, 100, 150, 220, 320, 460, 680, 1000],
  "vlines": [{"x": 100.0, "label": "p_{T} > 100 GeV", "color": "darkorange", "style": "dashdot"}],
  "histograms": [
    {"label": "Background MC", "values": [48000, 29500, 17200, "..."], "draw": "stepfilled", "color": "steelblue", "fill_alpha": 0.24, "hatch": "/"},
    {"label": "Signal (m_{X} = 400 GeV)", "values": [12, 26, 58, "..."], "draw": "step", "color": "crimson", "style": "longdash"},
    {"label": "Pseudo-data", "values": [47850, 29620, 17110, "..."], "draw": "points", "color": "black", "marker": "o", "poisson_errors": true}
  ]
}
```

### 20. Generic 2D Histogram & Dalitz Density Map

```bash
hep-fig hist2d docs/examples/inputs/hist2d.json --out hist2d.png
hep-fig hist2d docs/examples/inputs/hist2d_log.json --out hist2d_log.png
```

`hist2d_log.json` (excerpt — also accepts raw unbinned `x`/`y` arrays + `bins`, proportional `draw: "box"`, and `show_values: true`; [full file](examples/inputs/hist2d_log.json) · [Dalitz file](examples/inputs/hist2d.json)):

```json
{
  "experiment": "none",
  "lumi_label": "#sqrt{s} = 13.6 TeV",
  "x_title": "Leading jet p_{T} [GeV]", "y_title": "Subleading jet p_{T} [GeV]", "z_title": "Events / bin",
  "palette": "inferno",
  "log_x": true, "log_y": true, "log_z": true,
  "grid": true, "minor_grid": true, "grid_style": "dashed",
  "contours": [15, 90, 420, 1200],
  "x_edges": [10.0, 13.34, "..."], "y_edges": [10.0, 13.34, "..."],
  "values": [["..."]]
}
```

### 21. Yields Report

```bash
hep-fig yields-report docs/examples/inputs/yields_report/current --out yields_report.png     # static 3D figure
hep-fig yields-report docs/examples/inputs/yields_report/current --out yields_report.html    # interactive page
```

`current/yields.json` (excerpt, [full file](examples/inputs/yields_report/current/yields.json); the [guide](yields_report.md) has a complete small file and shows how to write one):

```json
{
  "schema": "hep-fig/bin-yields",
  "version": "1.0",
  "label": "Current ID",
  "bins": [
    {"key": "2l_ee_met150", "at": {"region": "2ℓ", "flavour": "ee", "met": [150, 200]}, "object": "e±"},
    {"key": "2l_ee_met200", "at": {"region": "2ℓ", "flavour": "ee", "met": [200, 300]}, "object": "e±"}
  ],
  "background": {"era": [0, 0], "bin": [0, 0], "process": [0, 0], "source": [0, 1], "raw": [60, 15], "value": [24.9, 6.225], "error": [3.215, 1.607]}
}
```
