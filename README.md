# hep-fig

Analysis-agnostic publication figures for HEP statistical fits, without a ROOT installation.

> **Visual Reference:** See the **[Figure Gallery](docs/figures.md)** for rendered examples of every figure type alongside minimal CLI commands and self-contained input snippets, and **[`hep-fig` vs `matplotlib` + `mplhep` vs `ROOT`](docs/comparison_mplhep.md)** for reproducible 3-way side-by-side parity tests across 14 plot families from the exact same underlying data.

| Command | Produces | Primary Input(s) |
|---|---|---|
| `hep-fig stack` | Pre/post-fit stacked histograms with data, uncertainty band, brackets, and ratio panel | Combine `fitDiagnostics.Test.root` or `diagnostics.json` |
| `hep-fig significance` | Expected discovery significance per signal benchmark | `significance.json`, `significance_full.json`, `Significance_datacards.txt`, or `SIGNIFICANCE.md` |
| `hep-fig points` | Multi-fit expected significance comparison (1–4 series) | JSON specification (`points_spec.json`) |
| `hep-fig cutflow2d` | 2D yield and sensitivity tables (`yield`, `raw`, `effective`, `SoB`, `SoverSqrtB`, `Zbi`) | `yields.json` / `flattened.json` + groups TOML/YAML |
| `hep-fig tables` | Cropped 2D yield tables with a leading `Sum` column, custom labels, and brackets | `yields.json` + tables TOML/YAML + labels JSON |
| `hep-fig yields-report` | One offline HTML page for up to 9 finished studies: yield table, 3D and 2D views, distributions inside every bin, and an optional 95% CL exclusion contour; or a static 3D figure of one study | One folder per study with `yields.json` and optional `hists.json` and `limits.json` ([guide](docs/yields_report.md)) |
| `hep-fig impacts` | Combine-style nuisance pulls and ±1σ POI impacts (pages of 30 parameters) | `impacts.json` (combineTool or combine-fit) |
| `hep-fig impacts --style custom` | Grouped post-fit nuisance scale factors or pulls | `impacts.json` (+ optional datacard) |
| `hep-fig limits` | 2D mass-plane 95% CL upper limits with expected ±1σ and observed contours (`can_MC`, `can_dM`), fractional-mass support, 19 reversible palettes, and auto-rasterized dense PDFs | CollectLimits or combine-fit `limits.json` (+ optional `--xsec`) |
| `hep-fig zscore` | Post-fit z-score (pull) distributions with Gaussian overlay and residual panel | ROOT file with top-level `TH1` histograms (`Analysis.root`) |
| `hep-fig brazil` | 1D Brazil-band 95% CL upper limits (customizable ±1σ/±2σ bands, expected, observed, theory) | JSON specification (`brazil.json`) |
| `hep-fig nll` | 1D profile likelihood / NLL scan (−2 Δ ln *L* vs. POI, 68%/95% CL lines) | JSON specification (`nll.json`) |
| `hep-fig matrix` | 2D correlation, covariance, or migration matrix heatmap (19+ custom palettes, auto-rotated labels, `n_levels`/`z_levels`, optional `log_z`, colour bar) | JSON specification (`matrix.json`) |
| `hep-fig overlay` | 1D continuous-axis histogram overlay & systematic shape comparison with ratio pad | JSON specification (`overlay.json`) |
| `hep-fig forest` | Horizontal measurement summary / forest plot (inner stat + outer total bars) | JSON specification (`forest.json`) |
| `hep-fig gof` | Goodness-of-fit toy distribution with shaded tail, observed arrow, χ² curve, and *p*-value | JSON specification (`gof.json`) |
| `hep-fig eff` | Efficiency / trigger turn-on curves (exact Clopper-Pearson intervals) and ratio pad | JSON specification (`eff.json`) |
| `hep-fig roc` | ROC / classifier performance curves with automatic trapezoidal AUC & working points | JSON specification (`roc.json`) |
| `hep-fig massfit` | Invariant-mass / observable fit with component PDFs and lower pull panel | JSON specification (`massfit.json`) |
| `hep-fig spectrum` | Data spectrum / $R_{AA}$ with stat bars, syst boxes, theory bands, and global norm box | JSON specification (`spectrum.json`) |
| `hep-fig hist` (`hist1d`) | Generic 1D histogram (pre-binned or raw samples; mixed stack groups + overlays + Garwood Poisson data; step, filled, hatched, bar, points; log-x/y; grids; auto-legend; unclipped outlined markers) | JSON specification (`hist.json`) |
| `hep-fig hist2d` | Generic 2D histogram / Dalitz / contour-only exclusion plane (optional heatmap or raw x/y; log-x/y/z; 19+ custom palettes & `n_levels`; auto-rasterized dense PDFs; shaded bands; overlay alpha/zorder; auto-corner legend; rotated annotations; unclipped border markers) | JSON specification (`hist2d.json`) |
| `hep-fig dist1d` | **Core archetype:** 1D binned distributions, stacked Data/MC, multi-region SR summaries & systematic breakdowns (0–2 auto ratio/pull/significance pads, categorical ticks, brackets, Garwood errors, cut arrows) | JSON specification (`dist1d.json`) |
| `hep-fig plane2d` | **Core archetype:** 2D parameter & exclusion planes (optional heatmap or Delaunay scatter, discrete/reversed colorbar, smoothed/labeled contours, hatched forbidden wedges, LEP bands, insets, external sidebars) | JSON specification (`plane2d.json`) |
| `hep-fig curve1d` | **Core archetype:** 1D continuous curves, vertical or transposed horizontal Brazil bands, Clopper-Pearson efficiencies, ROCs, NLL scans, spectra, dual axes & ratio pads | JSON specification (`curve1d.json`) |
| `hep-fig table2d` | **Core archetype:** 2D categorical correlation/migration matrices & yield tables with auto-rotated labels, contrast-aware annotations, dividers & brackets | JSON specification (`table2d.json`) |
| `hep-fig summary1d` | **Core archetype:** 1D horizontal forest/impacts or vertical significance/pull summaries (unbounded series, stat+syst bars, signed bars, ref bands) | JSON specification (`summary1d.json`) |
| `hep-fig figure` | **Declarative Scene IR:** arbitrary multi-panel (`single`/`stack_v`/`grid`/`inset`), right sidebar, dual axes & 15 z-ordered layer types | JSON specification (`figure.json`) |
| `hep-fig schema` | Machine-readable JSON input schema and CLI syntax for any of the 27 figures (for scripts & LLMs) | `[figure]` or `--all` |

ROOT files are read natively via [hep-root](https://crates.io/crates/hep-root); no ROOT install is required. All outputs can be written as vector `.pdf`, `.svg`, or raster `.png` (`--format`, `--dpi`).

## Install

### Python (`pip`, includes both `import hep_fig` and the `hep-fig` CLI)

```bash
pip install hep-fig
```

Or build and install directly from source (requires Rust ≥ 1.91 and `maturin`):

```bash
pip install maturin
maturin develop --release
```

Every Python wheel is compiled as a single `abi3` (`cp39-abi3`) native extension supporting Python 3.9+, bundles all fonts and rendering engines with zero runtime dependencies (no ROOT or matplotlib required), and installs the `hep-fig` command-line executable on `$PATH`.

### Pure Rust CLI

```bash
cargo install hep-fig
```

Or install directly from Git (`cargo install --git https://gitlab.cern.ch/dgrove/hep-fig.git`) or build from source with `cargo build --release` and run `target/release/hep-fig`. Everything required for rendering, including embedded fonts and text metrics, is compiled into the binary (the `python` Cargo feature is opt-in, so Rust-only builds require no Python installation).

## Python API (`import hep_fig`)

`hep-fig` v1.0 provides a **Style C Hybrid Python API** built over a single declarative Rust Scene IR:

1. **1-line Style C presets** (`data_mc`, `sr_summary`, `exclusion_overlay`, `syst_breakdown`, `brazil_plot`, `plane2d_plot`) return a typed, customizable `hep_fig.Figure` builder so simple plots stay 5 lines and complex tweaks never hit a wall:

```python
import hep_fig

fig = hep_fig.data_mc(
    edges=[200, 250, 300, 350, 400, 500, 600, 800, 1200],
    backgrounds={"Z(#nu#bar{#nu})+jets": zvv, "W+jets": wjets, "t#bar{t}": ttbar},
    bkg_err=(bkg_elo, bkg_ehi),
    data=data_n,
    experiment="cms",
    lumi="137 fb^{-1} (13 TeV)",
    x_title="p_{T}^{miss} [GeV]",
    log_y=True,
    ratio_range=(0.0, 2.5),
)
fig.main.add_signal("TChiWZ (600, 1)", sig600, color="#D62728", style="dashed")
fig.main.add_cut_arrow(300, direction="right", label="SR")
fig.save("data_mc.pdf")          # .pdf, .png, or .svg (accepts str or pathlib.Path)
spec_json = fig.to_json()        # 1:1 declarative JSON spec for `hep-fig figure`
```

2. **Fluent multi-panel builder** (`hep_fig.Figure`, `.panel()`, `.grid(rows, cols)`, `.inset(...)`, `.add_ratio_pad()`, `.add_significance_pad()`, `.sidebar_right()`) composes arbitrary 1–3 pad stacks, multi-panel grids, zoomed insets, dual secondary axes (`x2`/`y2`), and right-sidebar comparison overlays.
3. **5 core semantic archetypes & 20 classic catalogue renderers** (`dist1d`, `plane2d`, `curve1d`, `table2d`, `summary1d`, `figure`, plus `brazil`, `nll`, `matrix`, `overlay`, `forest`, `gof`, `eff`, `roc`, `massfit`, `spectrum`, `hist`, `hist1d`, `hist2d`, `points`) all accept a Python `dict`, `.json` path, or keyword arguments (with zero-dependency NumPy duck-typing, plus direct PyROOT `TH1`/`TH2`, UHI/`uproot`/`hist`, and `np.histogram`/`np.histogram2d` drop-in support in `hist`/`hist2d`) and return a `Figure`:

- **Jupyter / IPython display:** `Figure` implements `_repr_png_()`, rendering inline with embedded fonts.
- **Fit-framework workflows & KU preset isolation:** `hep_fig.stack(...)`, `significance(...)`, `cutflow2d(...)`, `tables(...)`, `impacts(...)`, `limits(...)`, and `zscore(...)` (also grouped under `hep_fig.presets.ku`) support `preset="ku" | "generic"`, full cross-experiment themes (`experiment="atlas"`, etc.), and `return_figure=True` to return in-memory multi-page `Figure` objects without writing temporary files.
- **Schema discovery & LLM workflows:** `hep_fig.available_plots()` lists all 27 figure types, `hep_fig.available_experiments()` lists all 6 experiment themes (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`), `hep_fig.schema("dist1d")` returns the structured JSON schema as a `dict`, and `hep_fig.render(kind, spec)` dispatches generically by plot name.
- **In-process CLI:** `hep_fig.cli(["dist1d", "spec.json", "--out", "out.pdf"])` runs any CLI command in-process, or run `hep-fig` / `python -m hep_fig` from the shell.

## `hep-fig stack`

Draw pre-fit and/or post-fit stacked histograms from Combine's `fitDiagnostics.Test.root` (`--saveShapes`) or combine-fit's `diagnostics.json`:

```bash
hep-fig stack fitDiagnostics.Test.root --groups groups.toml --out plots
hep-fig stack diagnostics.json --groups groups.toml --fit fit_b --format png --dpi 300 --out plots_png
```

For arbitrary channel naming schemes, supply channel order, tick labels, bracket tiers, and heading directly via `--labels` (when `--groups` is omitted, the figures listed in `--labels` define the groups):

```bash
hep-fig stack diagnostics.json --labels labels.json --processes processes.toml --fit fit_b --out stack.pdf
```

```json
{
  "figures": [{
    "name": "dilepton_regions",
    "heading": "2#it{l} Analysis, 138 fb^{-1} (13 TeV)",
    "channels": ["sr_lo_ee", "sr_lo_mumu", "sr_hi_ee", "sr_hi_mumu"],
    "ticks": ["e^{+}e^{-}", "#mu^{+}#mu^{-}", "e^{+}e^{-}", "#mu^{+}#mu^{-}"],
    "tiers": [
      {"caption": "p_{T}(ll)", "brackets": [[1, 2, "[50, 100]"], [3, 4, "> 100 GeV"]]}
    ]
  }]
}
```

- Multi-bin channels (multi-bin templates or binned parametric observables) are expanded bin by bin as `<channel>__b<k>` (`k` starting from 1); single-bin channels keep their names. From `fitDiagnostics.root`, bin densities are multiplied by bin widths and trailing empty Combine padding bins are omitted. Counting cards without `shapes` lines leave shapes directories empty (`shapes * * FAKE` fills them, or use `diagnostics.json`).
- Correlated `total_background` histograms and asymmetric 68% Garwood data errors are preserved when provided by the input.

| Option | Meaning |
|---|---|
| `--groups FILE` | Channel groups and process merge rules (TOML or YAML; see [Groups](#groups-toml-or-yaml)) |
| `--labels FILE` | Explicit channel order, tick labels, bracket tiers, and heading (JSON) |
| `--fit LIST` | Fits to render: `prefit`, `fit_b`, `fit_s`, comma-separated (default `prefit,fit_b`) |
| `--group NAME` | Render only matching group(s) (repeatable; `*` and `?` wildcards) |
| `--signal PATTERN` | Wildcard pattern(s) identifying signal processes (repeatable; defaults to generic `sig*`/`signal*` matching) |
| `--style NAME` | Plotting style (default `ku`) |
| `--processes FILE` | Custom legend labels and colours (TOML; overrides built-in SM defaults) |
| `--out PATH` | Output directory (default `plots`), or a single `.pdf`/`.png`/`.svg` path when one figure is produced |
| `--format EXT` | Output format inside an `--out` directory: `pdf` (default), `png`, or `svg` |
| `--dpi N` | PNG resolution in DPI (default `200`) |
| `--list` | List matched channel groups and exit |

## `hep-fig significance`

Expected discovery significance per signal benchmark from single-set JSON (`{signal: {significance, q0, best_r}}`), multi-set JSON (`{combination: {run: {signal: {significance}}}}`), plain text (`<signal> <Z>` lines, first 20 valid lines), or Markdown tables (`| Combination | Run | <signal> ... |`):

```bash
hep-fig significance significance.json --processes processes.toml --out significance.pdf
hep-fig significance significance_full.json --set "All regions Run3" --out all_regions_run3.pdf
```

`--list` prints the available sets; `--set NAME` (repeatable, wildcards) selects subsets; `--processes FILE` overrides signal axis labels.

## `hep-fig points`

Compare expected significances across 1 to 4 fits or channels per signal from a JSON specification:

```bash
hep-fig points points_spec.json --out significance_comparison.pdf
```

```json
{
  "title": "Expected significance, 138 fb^{-1} (13 TeV)",
  "series": [
    ["Channel A", {"sig_m200": 2.85, "sig_m300": 2.30}],
    ["Combined",  {"sig_m200": 4.28, "sig_m300": 3.45}]
  ],
  "signals": ["sig_m200", "sig_m300"],
  "labels": {"sig_m200": "m_{X} = 200 GeV", "sig_m300": "m_{X} = 300 GeV"}
}
```

Signals with `null` or missing values across all fits are omitted. Each fit receives a distinct marker style and colour, values are printed as `%.2f`, a legend is added when comparing multiple fits, and the output page is cropped to the drawing.

From Rust: `hep_fig::styles::ku::points` and `hep_fig::styles::ku::write_points`.

## `hep-fig cutflow2d`

Per-group 2D yield and sensitivity tables (`yield`, `raw`, `effective`, `SoB`, `SoverSqrtB`, `Zbi`) from per-bin yields JSON (`{bin: {process: {"nominal": [raw, yield, error]}}}`):

```bash
hep-fig cutflow2d yields.json --groups groups.toml --lumi 138 --out plots
hep-fig cutflow2d yields.json --groups groups.toml --lumi 138 --mode yield,Zbi --format png --out tables
```

| Mode | Signal & Background Rows | `Total Bkg` Row | Colour Scale |
|---|---|---|---|
| `yield` | Weighted yield | $B$ | Log |
| `raw` | Unweighted events | $\sum N_{\text{raw}}$ | Log |
| `effective` | $y^2 / \sigma^2$ | $B^2 / \sigma_B^2$ | Log |
| `SoB` | $y / B$ | $1$ | Linear |
| `SoverSqrtB` | $y / \sqrt{B}$ (data: $y$) | $\sqrt{B}$ | Linear |
| `Zbi` | $Z_{\text{bi}}(S, B, \delta_B = 3\%)$ (signals only) | $B$ (boxed, black text) | Linear over signal $Z_{\text{bi}}$ |

Processes are classified as data if the name contains `data`/`Data`, signal if it matches `--signal PATTERN` (or the default generic `sig`/`sig_*`/`*signal*` rules), and background otherwise. When data is present, signals and the `Zbi` table are omitted. Summary rows (`Total Bkg` and any custom `--sum-row` subtotals) render with bold row labels and thick black horizontal dividers above and below.

Pass `--sum-row SPEC` (repeatable) to insert arbitrary subtotal or total rows anywhere in the table:
- `NAME` or `NAME@AFTER`: sums every non-summary row visually above it since the previous summary row (optionally placed immediately below `AFTER`, or `bottom`).
- `NAME=PAT1,PAT2` or `NAME=PAT1,PAT2@AFTER`: sums matching processes (wildcards `*`, `?`) with errors added in quadrature.

## `hep-fig tables`

Styled 2D yield tables adding a leading **Sum** column (all table bins merged via compensated summation, errors in quadrature, with each mode's formula applied to the merged totals), custom row/column labels, arbitrary `sum_rows` / `--sum-row` summary rows with thick horizontal dividers, optional bracket groupings, automatic widening for dense multi-column tables, and cropped pages:

```bash
hep-fig tables yields.json --tables groups.toml --labels table_labels.json --lumi 138 --out yield_tables
```

| Option | Meaning |
|---|---|
| `--tables FILE` | Table definitions and optional merge rules (TOML or YAML; also `--config`) |
| `--labels FILE` | Optional JSON with `process_labels`, `bin_labels`, `risr_upper`, `group_titles`, and `sum_rows` |
| `--sum-row SPEC` | Repeatable custom summary row (`NAME`, `NAME@AFTER`, `NAME=PAT1,PAT2@AFTER`), appended to any `sum_rows` in `--labels` |
| `--lumi N` | Integrated luminosity in $\text{fb}^{-1}$ printed on the yield colour axis |
| `--signal PATTERN` | Wildcard pattern(s) identifying signal processes (repeatable) |
| `--cms-label TEXT` | Top-left label (default `#bf{CMS} Simulation`) |
| `--mode LIST` | Table modes (default `yield,raw`; supports all 6 modes of `cutflow2d`) |

From Rust: `hep_fig::styles::ku::yield_tables`, `hep_fig::styles::ku::yield_tables_with_options`, and `hep_fig::styles::ku::write_yield_tables`.

## `hep-fig yields-report`

Compare finished studies bin by bin on one HTML page that works offline, or draw one of them as a static 3D figure:

```bash
hep-fig yields-report docs/examples/inputs/yields_report/current docs/examples/inputs/yields_report/tight --out compare.html
hep-fig yields-report docs/examples/inputs/yields_report/current --show region=2ℓ --out yields_report.pdf
```

In Python: `hep_fig.yields_report({"Current ID": "runs/current", "Tight ID": "runs/tight"}, out="compare.html")`. A study is a folder with a `yields.json`; **[Yields report](docs/yields_report.md)** shows how to write one from NumPy arrays or a pandas table, how to read the page, and all keys and options.

## `hep-fig impacts`

### Combine style (default)

Reproduces CMS Combine's `plotImpacts.py` layout from combineTool's or combine-fit's `impacts.json`, writing multi-page PDFs (or `<name>_page<i>` PNG/SVG files) of 30 parameters per page:

```bash
hep-fig impacts impacts.json --translate translate.json --out impacts.pdf
```

Options: `--sort impact|constraint|pull`, `--per-page N`, `--poi NAME`, `--cms-label TEXT`, `--translate FILE` (JSON `{"name": "label"}`), `--relative`, `--blind`.

### Custom grouped style (`--style custom`)

Draws grouped nuisance pulls or post-fit multiplicative scale factors ($k^{\hat{\theta}}$ using `lnN` widths from `--datacard FILE`), one figure per group:

```bash
hep-fig impacts impacts.json --style custom --datacard card.txt --out plots
hep-fig impacts impacts.json --style custom --pulls --group all_impact --out pulls.pdf
```

Without `--datacard` (or with `--pulls`), every Gaussian parameter is drawn as a pull $\hat{\theta} \pm \sigma$.

## `hep-fig limits`

2D mass-plane 95% CL upper limits with Delaunay interpolation, boundary gap filling, log kViridis colour map, and smooth expected ±1σ exclusion contours, producing `<name>_can_MC` ($m_2$ vs. $m_1$) and `<name>_can_dM` ($\Delta m$ vs. $m_1$):

```bash
# Signal-strength upper limit r directly
hep-fig limits limits.json --out plots

# Cross-section upper limit using a user-supplied mass -> xsec table (CSV/TSV/JSON/TOML)
hep-fig limits limits.json --xsec xsec.csv --lumi-label "138 fb^{-1} (13 TeV)" --out plots
```

Accepts CollectLimits numeric keys (`<m1*10000+m2>.0`) or signal names ending in `_<m1>_<m2>` (supporting `p` as a decimal separator, e.g. `sig_300_292p5`). Customize axis titles, labels, palettes, discretization, and dense-mesh rasterization with `--x-title`, `--y-title`, `--dm-title`, `--z-title`, `--cms-label`, `--lumi-label`, `--palette` (any of the 19 built-in colourmaps + `*_r`), `--n-levels`, and `--rasterize auto|true|false` (defaults to `auto`, embedding dense Delaunay grids as a lossless compressed PNG inside SVG/PDF while keeping axes, contours, and text pure vector).

## `hep-fig zscore`

Post-fit z-score (pull) distributions from top-level `TH1F`/`TH1D`/`TH1I` histograms in a ROOT file (e.g. `Analysis.root`), overlaying a Gaussian computed from the histogram's stored mean and standard deviation alongside a `(Data − Model) / Error` residual pad:

```bash
hep-fig zscore Analysis.root --out plots
hep-fig zscore Analysis.root --hist histz --out histz.pdf
hep-fig zscore Analysis.root --list
```

## Cross-Experiment Themes (`CMS`, `ATLAS`, `LHCb`, `ALICE`, `DUNE`, `none`)

`hep-fig` is experiment-agnostic and ships with built-in publication themes modeled on official LHC/HEP collaboration guidelines and [`mplhep`](https://github.com/scikit-hep/mplhep). Pass `--experiment cms|atlas|lhcb|alice|dune|none` and `--status TEXT` on the CLI (or `experiment="atlas"`, `status="Internal"` in Python / JSON) to switch typography, experiment stamp styling, label placement, ticks, grid, legend framing, and colour palettes:

| Theme | Font | Stamp Styling | Default Layout |
|---|---|---|---|
| `cms` | TeX Gyre Heros (sans-serif) | **CMS** *Preliminary* | Above frame (`loc=0`), Petroff palette |
| `atlas` | TeX Gyre Heros (sans-serif) | ***ATLAS*** Preliminary (bold-italic) | Inside top-left with $\sqrt{s}$ / lumi below (`loc=4`), right/top axis titles, frameless legend, no grid, CVD-safe Okabe-Ito palette |
| `lhcb` | TeX Gyre Termes (Times serif) | LHCb Preliminary (serif) | Inside top-left (`loc=1`), right/top axis titles, thicker frame, frameless legend, no grid, LHCb2 palette |
| `alice` | TeX Gyre Heros (sans-serif) | **ALICE** Preliminary (bold upright) | Inside top-left (`loc=1`), right/top axis titles, frameless legend, no grid |
| `dune` | TeX Gyre Heros (sans-serif) | **DUNE** Preliminary (bold upright) | Above frame (`loc=0`), right/top axis titles, frameless legend, Okabe-Ito palette |
| `none` | TeX Gyre Heros (sans-serif) | Unbranded (no experiment stamp) | Clean generic scientific styling |

```bash
hep-fig brazil   brazil.json   --experiment atlas --status Internal --out atlas_limit.pdf
hep-fig massfit  massfit.json  --experiment lhcb  --status Preliminary --out lhcb_fit.pdf
hep-fig spectrum spectrum.json --experiment alice --status Preliminary --out alice_raa.pdf
```

## Standard JSON-Driven Plot Catalogue & `hep-fig schema`

In addition to fit-framework outputs, `hep-fig` provides 12 self-contained, analysis-agnostic JSON-driven plots covering the most common HEP publication figures across CMS, ATLAS, LHCb, ALICE, and DUNE:

```bash
hep-fig brazil   brazil.json   --out brazil.pdf    # 1D 95% CL Brazil-band exclusion limits
hep-fig nll      nll.json      --out nll.pdf       # 1D profile likelihood (-2 Δ ln L) scan
hep-fig matrix   matrix.json   --out matrix.pdf    # 2D correlation / covariance / migration heatmap
hep-fig overlay  overlay.json  --out overlay.pdf   # 1D continuous histogram overlay + ratio pad
hep-fig forest   forest.json   --out forest.pdf    # Horizontal measurement summary (stat ⊕ syst)
hep-fig gof      gof.json      --out gof.pdf       # Goodness-of-fit toys + observed arrow + p-value
hep-fig eff      eff.json      --out eff.pdf       # Efficiency / turn-on curves (Clopper-Pearson) + ratio
hep-fig roc      roc.json      --out roc.pdf       # ROC / classifier performance curves + automatic AUC
hep-fig massfit  massfit.json  --out massfit.pdf   # Invariant-mass fit with PDFs + pull panel
hep-fig spectrum spectrum.json --out spectrum.pdf  # Data spectrum / R_AA (stat bars + syst boxes)
hep-fig hist     hist.json     --out hist.pdf      # Generic 1D histogram (step/fill/hatch/bar/points/stacked, log-x/y, grids)
hep-fig hist2d   hist2d.json   --out hist2d.pdf    # Generic 2D histogram / Dalitz / exclusion plane (log-x/y/z, 19+ custom palettes, bands, rasterize)
```

All 12 JSON-driven plots share consistent layout and styling primitives: named/hex/`C0..C9` colours, 8 line styles, named/single-character markers with optional `marker_edge_color` and `clip_markers: false` (keeping frame-border markers unclipped), independent major/minor x/y grids, vertical/horizontal reference lines (`vlines`/`hlines`), rotated free-form `annotations` (including data-slope `angle_data` / `slope`), and collision-avoiding `legend_pos: "auto"` with `legend_frame`, `legend_alpha`, `legend_bg`, `legend_size`, and explicit `legend_entries` overrides.

Inspect any figure's exact JSON specification and CLI options at any time (useful for both scripts and LLM workflows):

```bash
hep-fig schema           # list all 27 supported figure names
hep-fig schema hist      # print JSON fields and minimal example for `hist`
hep-fig schema --all     # dump all schemas
```

See the **[Figure Gallery](docs/figures.md)** for rendered examples and minimal JSON inputs for every figure.

## Groups: TOML or YAML

Channel groupings and process merge rules can be written in TOML (`[[group]]` / `[[merge]]`) or YAML (`bins:` / `processes: merge:`):

```toml
[[group]]
name = "SignalRegion"
include = ["SR_*"]
exclude = ["*veto*"]

[[merge]]
name = "ttbar"
include = ["ttbar*"]
exclude = ["*nonprompt*"]
```

Convert a YAML groups file to TOML with:

```bash
hep-fig groups groups.yaml > groups.toml
```

A channel joins a group when any `include` pattern matches the full channel name (`*`, `?`) and no `exclude` pattern matches anywhere in it. Each process goes to the first `merge` rule whose `include` matches (`fnmatch`) and `exclude` does not; merged yields sum linearly and errors add in quadrature.

## Process Labels & Colours (`--processes`)

Built-in SM background defaults live in [src/styles/ku/processes.toml](src/styles/ku/processes.toml). Override or add entries for any analysis with `--processes FILE` (entries use ROOT `#` markup such as `#mu`, `#pm`, `^{}`, `_{}`, `#bar{}`, `#bf{}`, `#it{}`):

```toml
[process."ttbar"]
label = "t#bar{t}"
color = "#6FB87F"

[process."sig_m300"]
label = "Signal (m = 300 GeV)"
```

## Code Layout

| Path | Responsibility |
|---|---|
| `src/shapes.rs` | Neutral per-channel fit yields and 68% Garwood intervals |
| `src/input/fitdiag.rs` | Combine `fitDiagnostics.root` reader via `hep-root` |
| `src/input/combine_fit.rs` | `diagnostics.json` reader |
| `src/groups.rs` | TOML/YAML channel grouping and process merge rules |
| `src/stack.rs` | Stack histogram preparation and generic signal classification |
| `src/significance.rs` | Significance readers (text, single/multi-set JSON, Markdown) |
| `src/cutflow.rs` | Per-bin yields and 6-mode 2D table computation |
| `src/stats.rs` | Special functions (incomplete beta/gamma, erfc), normal quantile, $Z_{\text{bi}}$ |
| `src/impacts.rs` | `impacts.json` parser, pull/impact ranking, PDG rounding |
| `src/limits.rs` | Limits JSON parser and mass-pair decoding |
| `src/zscore.rs` | Top-level ROOT `TH1` reader preserving stored statistics |
| `src/yields_report/` | The yields report: input files, which runs may share a page, contour lines, page and static figure; `assets/` holds the scripts and styles of the page |
| `src/scene/` | Declarative Scene IR (`spec/`, `layout.rs`, `render/`) and 5 core semantic archetypes (`dist1d`, `plane2d`, `curve1d`, `table2d`, `summary1d`) |
| `src/plots/` | Cross-experiment themes (`theme.rs`), 12 standardized JSON-driven HEP plots (`brazil`, `nll`, `matrix`, `overlay`, `forest`, `gof`, `eff`, `roc`, `massfit`, `spectrum`, `hist`, `hist2d`) drawn on a shared page and frame (`sheet.rs`), and `schema` registry |
| `src/cli.rs` & `src/cmd/` | Shared CLI implementation backing both the Rust binary and Python `hep-fig` console script |
| `src/files.rs` & `src/json.rs` | Input file lookup/loading helpers and typed JSON field accessors with file-path error context |
| `src/python.rs` | Optional PyO3 (`abi3-py39`) native module (`hep_fig._native`), `Figure`, `render_json`, and in-memory `render_workflow` |
| `python/hep_fig/` | Style C Hybrid Python API (`builder.py`, `presets.py`, `presets_ku.py`), typed wrappers, and console entry point |
| `src/styles/` | Theme-aware generic workflows (`--preset generic`) plus isolated KU/CMS (`--preset ku`) and Combine `plotImpacts.py` styles |
| `src/render/` | Pure-Rust SVG/PDF/PNG canvas, polygon clipping/hatching, embedded fonts, TLatex layout, categorical/bracket/secondary axes, unified multi-column legend, smoothed marching squares & Delaunay interpolation |
| `docs/figures.md` | Visual figure gallery with rendered PNGs and minimal commands |
| `docs/yields_report.md` | Yields report: guide, input files, and page format |
| `examples/render_gallery.rs` | Reproducible generator for all gallery fixtures and figures |
| `tests/hostile/` | Hostile-input stress suite across every subsystem: empty, extreme, negative, and malformed data, pathological labels, degenerate axes |
| `tests/python/test_hep_fig.py` | End-to-end Python API and bundled CLI tests |
| `tests/python/test_hostile_inputs.py` | Hostile-input validation tests for the Python builders and helpers |
| `tests/python/test_yields_report.py` | Yields report tests from Python and the CLI; with Node.js, `tests/js/` verifies generated pages and viewer rendering against input files |

## Licences

`hep-fig` is licensed under the MIT License ([LICENSE](LICENSE)). [NOTICE](NOTICE) lists third-party fonts, metrics, and palette data carried by the binary, and `hep-fig licences` prints all applicable licence texts:

- **Fonts:** TeX Gyre Heros and Termes (GUST Font License / LPPL-1.3c+, `assets/fonts/LPPL-1.3c.txt`) and Liberation Sans (OFL-1.1, `assets/fonts/LICENSE_LIBERATION`), unmodified.
- **Font metrics:** Adobe core-14 AFM files (`assets/metrics/readme.txt`) and measured advance/control-box metrics (`assets/metrics/rootfonts.txt`, numbers only, no outlines).
- **Palettes & markers:** ROOT colour indices, kBird palette anchors, kViridis (matplotlib viridis, CC0), M. Petroff's CMS colour set (arXiv:2107.02270), and RestFrames' palette colours (7000–7074, GPL-2.0-or-later) kept as data.
- **Combine style:** `src/styles/combine/` is `hep-fig`'s own code matching Combine's `plotImpacts.py` (Apache-2.0) layout conventions and PDG rounding rule.
- **Rust dependencies:** All crate dependencies use permissive licences (MIT, Apache-2.0, BSD, Zlib, BSL-1.0, Unlicense, 0BSD, Unicode-3.0).
