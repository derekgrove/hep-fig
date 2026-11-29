# hep-fig

Up to version 0.4.1 this crate was published as `hepfig`.

Fit figures without ROOT, in CascadesCombine's look, from CascadesCombine's files or from our own tools' files:

| command | draws | like CascadesCombine's | from |
|---|---|---|---|
| `hep-fig stack` | pre/post-fit stack plots, one per channel group | `PlotFitDiagnostics.x` | `fitDiagnostics.Test.root`, or combine-fit's `diagnostics.json` |
| `hep-fig significance` | expected significance per signal | `PlotSignificances.x` (`Significance.pdf`) | a run's `Significance_datacards.txt`, combine-fit's `significance --json`, or cascades_yields' `significance_full.json` / `SIGNIFICANCE.md` |
| `hep-fig cutflow2d` | 2D yield tables (yield, raw, effective, Zbi, S/sqrt(B), S/B) per channel group | `PlotYields.x` (`<group>_Cutflow2D_<table>.pdf`) | a run's `flattened.json`, or cascades_yields' `yields_<Run>.json` |
| `hep-fig impacts` | nuisance pulls and impacts, pages of 30 parameters | Combine's `plotImpacts.py` as `launchImpacts.sh` runs it (`impacts.pdf`) | combineTool's `impacts.json`, or combine-fit's `impacts` output |
| `hep-fig impacts --style custom` | post-fit scale factors per nuisance group | `macro/plotImpacts.py` via `macro/run_plotImpacts.py` (`<group>.pdf`) | the same `impacts.json` and the datacard |
| `hep-fig limits` | cross-section limit planes with expected ±1σ contours | `macro/PlotLimitJSON.C` (`can_MC`, `can_dM`) | CollectLimits' `datacards_Limits.json`, or combine-fit's `limits --json` |
| `hep-fig zscore` | post-fit z-score distributions with a Gaussian and pulls | `macro/PlotZscore.C` (`<histogram>.pdf`) | Zscore.x's `Analysis.root` |
| `hep-fig tables` | cascades_yields' yield tables (a Sum column, labels, R_ISR brackets) | `plot_yields.py --style derek --sum-col` (`<table>_Cutflow2D_<mode>.pdf`) | yields JSON, tables file, labels JSON |
| `hep-fig points` | significances of one or more fits per signal | cascades_yields' `points_plot` (`tools/analysis.py`) | a JSON spec of the fits |

ROOT files are read with [hep-root](https://crates.io/crates/hep-root); no ROOT install. One command serves both
kinds of input, so a CascadesCombine run and our tools give figures you can lay side by side.

## Install

```
cargo install --git https://gitlab.cern.ch/dgrove/hep-fig.git
```

(or `cargo build --release` and use `target/release/hep-fig`). Everything it needs, fonts included, is inside the
binary.

## `hep-fig stack`

From a CascadesCombine run directory (finds `datacards/*/fitDiagnostics.Test.root` and `configs/*FDpattern*.yaml`),
writing the framework's layout `plots/<group>/can_stack_shapes_{prefit,fit_b}_<group>.pdf`:

```
hep-fig stack runs/run_X --out plots
```

From the files themselves:

```
hep-fig stack run_X/datacards/SIG/fitDiagnostics.Test.root --groups run_X/configs/FDpattern_examples_FDpattern.yaml --out plots
hep-fig stack combine_fit_out/diagnostics.json --groups groups.toml --out plots
```

One figure, one file (the extension picks the format: `.pdf`, `.png`, `.svg`):

```
hep-fig stack run_X --group Run2_4L_Silver --fit prefit --out 4L_prefit.pdf
```

PNGs of everything, post-fit only:

```
hep-fig stack run_X --fit fit_b --format png --dpi 300 --out plots_png
```

Which groups have channels:

```
hep-fig stack run_X --list
```

A channel of several bins (a template of more than one bin, or the binned observable of a parametric channel) is
drawn bin by bin from either input, each bin a column named `<channel>__b<k>`, k from 1, in bin order; a channel of
one bin keeps its name. From a `fitDiagnostics` file a bin's yield is its content times its width, since Combine
writes events per unit of the observable, and the empty bins a channel ends in are left out: Combine gives every
template channel as many bins as the widest has, so a narrower one ends in bins that are not on the card (no data,
and no yield or uncertainty as large as the 1e-7 below which a process counts as absent). For a card without shapes
lines (a counting card) Combine leaves the file's shapes directories empty, and so does combine-fit's `combine`: hep-fig
says so and stops. `shapes * * FAKE` in the card fills them, and combine-fit's `diagnostics.json` has the channels
either way.

For channels that are not named as the style expects (the `ku` style reads the order of the channels, the tick
labels, the brackets and the heading from CascadesCombine's bin names), say them outright in a labels file. Without
`--groups`, its figures are the groups:

```
hep-fig stack diagnostics.json --labels labels.json --fit prefit --out stack.pdf
```

```json
{"figures": [{
  "name": "2L_Silver",
  "heading": "2L Silver, p_{T}^{ISR} #geq 250",
  "channels": ["bin_a", "bin_b", "bin_c", "bin_d"],
  "ticks": ["e^{+}e^{-}", "#mu^{+}#mu^{-}", "e^{+}e^{-}", "#mu^{+}#mu^{-}"],
  "tiers": [{"caption": "M_{#perp}", "brackets": [[1, 2, "[0,15]"], [3, 4, "#geq 15"]]}]
}]}
```

`channels` are the figure's channels from left to right; `ticks` the text under each (none are drawn when they are
all the same); `tiers` the rows of brackets under them, the row nearest the axis first, each bracket covering the
channels `first` to `last` (the leftmost is 1) with a text under it and the tier's `caption` left of its first
bracket; `heading` the text at the top right. `heading`, `ticks` and `tiers` may be left out.

All options: `hep-fig --help`, `hep-fig significance --help`, `hep-fig cutflow2d --help`, `hep-fig impacts --help`,
`hep-fig limits --help`, `hep-fig zscore --help`, `hep-fig tables --help`, `hep-fig points --help`.

| option | meaning |
|---|---|
| `--groups FILE` | channel groups and process merges: an FDpattern `.yaml` or a `.toml` (below) |
| `--fit LIST` | `prefit`, `fit_b`, `fit_s`, comma separated (default `prefit,fit_b`) |
| `--labels FILE` | each figure's channels in order, tick labels, brackets and heading, said outright (above) |
| `--group NAME` | only this group (repeatable, `*` and `?` allowed) |
| `--style NAME` | the look; `ku` (default) is CascadesCombine's |
| `--out PATH` | a directory (default `plots`), or one file when exactly one figure is made |
| `--format EXT` | `pdf` (default), `png` or `svg` inside an `--out` directory |
| `--dpi N` | PNG resolution (default 200) |
| `--processes FILE` | your own legend labels and colours (below) |
| `--list` | list the groups that match any channel, then stop |

## `hep-fig significance`

From a CascadesCombine run directory (reads `Significance_datacards.txt`, like the framework: the first 20 signals),
writing `plots/Significance.pdf`:

```
hep-fig significance runs/run_X --out plots
```

From our own tools: combine-fit's JSON (`combine-fit significance <cards> --expected --json sig.json`) makes one figure;
cascades_yields' results directory (its `significance_full.json`) makes one per combination and run,
`Significance_<combination>_<run>.pdf`:

```
hep-fig significance sig.json --out Significance.pdf
hep-fig significance regionsets/<set>/rvr_results --out plots
hep-fig significance regionsets/<set>/rvr_results --set "All regions Run3" --out allregions_run3.pdf
```

`--list` shows the combinations and runs an input has; `--set NAME` (repeatable, `*` and `?` allowed) picks some.
`SIGNIFICANCE.md` works too (its column headers become the axis labels).

The look: a 1200x700 canvas, y from 0 to 5 whatever the values (the framework's `SetRangeUser(0, 5)`; points above 5
are not drawn, their numbers are), each value printed as `%.3f` next to its point, signals along x as bin labels
tilted by 20 degrees when one is wider than its bin. Labels are the framework's titles: `#tilde{#chi}^{0}_{2}
#tilde{#chi}^{#pm}_{1} m1, m2, m3` for TChiWZ points, the process table's title if it has one, else the name.

## `hep-fig cutflow2d`

From a CascadesCombine run directory (reads `flattened.json`, `configs/*FDpattern*.yaml`, and the luminosity
run_combine.py gave PlotYields from the run's `*.debug` log), all six tables of every group:

```
hep-fig cutflow2d runs/run_X --out plots
```

From cascades_yields' yields (the same layout as `flattened.json`), with the groups file and the luminosity
(which only goes into the colour-axis title):

```
hep-fig cutflow2d regionsets/<set>/rvr_results/yields_Run3.json \
    --groups regionsets/<set>/framework_files/Run3/FDpattern_<set>_run3.yaml \
    --lumi 62 --out plots
```

Pick tables and groups, or one file:

```
hep-fig cutflow2d run_X --group 'A1_P200*' --mode yield,Zbi --format png --out tables
hep-fig cutflow2d run_X --group A1_P200_350_R70_80 --mode yield --out yield.pdf
hep-fig cutflow2d run_X --list
```

| option | meaning |
|---|---|
| `--groups FILE` | channel groups and process merges (FDpattern `.yaml` or groups `.toml`, below) |
| `--lumi N` | the luminosity named in the colour-axis title, fb^-1 (needed unless a run directory's log has it) |
| `--mode LIST` | `yield`, `raw`, `effective`, `Zbi`, `SoverSqrtB`, `SoB`, comma separated (default all) |
| `--group NAME` | only this group (repeatable, `*` and `?` allowed) |
| `--out`, `--format`, `--dpi`, `--style`, `--processes`, `--list` | as for `stack` |

What the tables hold (PlottingTools.h `MakeAndPlotCutflow2D`): the group's bins left to right in name order; its
processes merged per bin by the groups file's merge rules; rows bottom to top: signals, data, "Total Bkg" (the sum
of the backgrounds, errors in quadrature), backgrounds, each in name order. A process is data if its name has
`data`/`Data`, signal if it has `SMS` or `Cascades` or starts with `TChi` (cascades_yields' SMS names), background
otherwise. With data in the input the signals are dropped and there is no Zbi table, as in the framework. Cells:

| table | signal and background rows | Total Bkg row | colour scale |
|---|---|---|---|
| `yield` | weighted yield | B | log |
| `raw` | unweighted events | sum of the backgrounds' events | log |
| `effective` | yield^2 / error^2 | B^2 / error_B^2 | log |
| `SoB` | yield / B | 1 | linear |
| `SoverSqrtB` | yield / sqrt(B) (data: its yield) | sqrt(B) | linear |
| `Zbi` | Z_bi of the signal over B with a 3% background uncertainty (signals only) | B, boxed, in black | linear, over the signals' Z_bi |

Numbers are printed as the framework prints them: `%.2g` below 1, `%.3g` above, values under 1e-5 shown as 0
except in the yield and raw tables (so negative Z_bi values show as 0).

## `hep-fig impacts`

Combine's impacts plot (`plotImpacts.py`, Combine v10.3.1), which is where CascadesCombine's pulls are shown, as
`launchImpacts.sh` makes it (`--sort impact -o impacts`), from combineTool's `impacts.json` or combine-fit's (`combine-fit
impacts`, the same layout); one multi-page `impacts.pdf`:

```
hep-fig impacts runs/run_X/datacards/SMS_TChiWZ_Run2_SMS_50000_45000/impacts.json --out impacts.pdf
```

Each page holds 30 parameters, ordered by their impact on the POI: the fit (θ̂-θ_I)/σ_I with its error bar, the pull
(θ̂-θ_I)/sqrt(σ_I²-σ²) as a blue × (none where the post-fit error exceeds the pre-fit one), the ±1σ impacts on r̂ as
red and blue bars, alternating grey rows with their numbers, "CMS Internal" and r̂ with its PDG-rounded errors.
Unconstrained parameters show their fitted value in the row instead of a point, their names in Combine's colour for
the type. plotImpacts.py's options: `--sort impact|constraint|pull`, `--per-page N`, `--poi NAME`, `--cms-label TEXT`,
`--translate FILE` (JSON of display names), `--relative`, `--blind`. PNG and SVG give one file per page
(`impacts_page0.png`, ...). A run directory draws every `datacards/*/impacts.json`, each in `<out>/<mass point>/`.

CascadesCombine's own impacts macro (`macro/plotImpacts.py` as `macro/run_plotImpacts.py` runs it): one figure per
nuisance group (Btag, PTISR, LepCat, LepID, tnp, scale_rateParams, all_name, all_impact), each `<group>.pdf`:

```
hep-fig impacts runs/run_X/datacards/SMS_TChiWZ_Run2_SMS_50000_45000/impacts.json --style custom --out plots
```

It reproduces the macro, quirks included: Gaussian parameters with an lnN line are shown as scale factors k^θ, with k
the value on the datacard line farthest from 1 (so a parameter whose line has one large kappa, e.g. JES at 2924, gets
a scale factor of 81 and stretches the y axis of the all_* figures); the labels are the macro's TLatex names, cut to
42 characters + "..." beyond 45; the raw names are written in a column at the left edge when any label is shorter
than its name; the canvas grows with the number of parameters. The datacard is `<mass point>.txt` next to
`impacts.json`, as `run_plotImpacts.py` finds it, or `--datacard FILE`; without one every point is a pull (the
macro's `--no-absolute`, also `--pulls`). `--group NAME` (repeatable, wildcards) draws only some groups.

## `hep-fig limits`

The limit planes of CascadesCombine's `macro/PlotLimitJSON.C` (TChiWZ, expected contours, as `launchCollectLimits.sh`
runs it): `<name>_can_MC` (LSP mass against parent mass) and `<name>_can_dM` (mass splitting against parent mass),
the 95% CL cross-section limit (r x the wino C1N2 cross section, fb) as a kViridis colour map on a log scale, with
the expected and ±1σ contours drawn as smooth curves. From CollectLimits' `datacards_Limits.json`, combine-fit's
`limits --json` (keyed by signal name), or a run directory (its `datacards_Limits.json`):

```
hep-fig limits runs/run_X/datacards_Limits.json --out plots
hep-fig limits combine_fit_out/limits.json --format png --out plots
```

The planes are interpolated as ROOT's TGraph2D does: Delaunay triangles on exact predicates, with ROOT's choice of
diagonal in the cells of a regular grid (where either diagonal is Delaunay), and the plane through each triangle
(`src/render/delaunay.rs`, a clean-room implementation checked against the previous ROOT-derived one by
`tests/delaunay_oracle.rs`). The macro's own steps are kept: gap filling, the parent-mass axis from 0 (its minimum is
never set), can_dM coloured by the observed limits but contoured by the expected ones, can_dM's 100-500 x 3-150 range,
colour 7043 (undefined in ROOT, so white) for can_MC's contours. Points all on one line (e.g. a single parent mass, as
in most real runs) give ROOT's empty frame.

## `hep-fig zscore`

From Zscore.x's `Analysis.root` (or the `datacards/<mass point>/` directory or run directory holding it), one figure
per histogram, `<histogram>.pdf`, as CascadesCombine's `macro/PlotZscore.C` draws them:

```
hep-fig zscore runs/run_X/datacards/SMS_TChiWZ_Run2_SMS_50000_45000/Analysis.root --out plots
hep-fig zscore runs/run_X/datacards/SMS_TChiWZ_Run2_SMS_50000_45000 --hist histz --out histz.pdf
```

Each figure: the histogram as points with error bars, zoomed to ±0.5 ceil(2 max |centre of a filled bin|); over it
the Gaussian with the histogram's mean and standard deviation (its stored statistics), scaled to its integral, the
legend giving μ and σ with their errors as `%.3f`; below, (data - model)/error per bin from -5 to 5. `--list` shows
the histograms, `--hist NAME` (repeatable, wildcards) picks some. The macro's quirks are kept: a zoom reaching past
the axis keeps the overflow (underflow) bin, which is drawn and sets the y scale (histzdl, histzdu); an empty
histogram gives ROOT's page (y from 0 to 1, "0.000 ± 0.000", a lower pad with no width).

## `hep-fig tables`

The yield tables cascades_yields draws for every region and run (`tools/analysis.py` `yield_tables`), as
`plot_yields.py --style derek --sum-col --no-root` draws them with ROOT: the tables of `hep-fig cutflow2d` with a first
column "Sum" (all the table's bins merged: yields and raw events added, errors in quadrature, each table's formula
applied to the merged numbers), set off by a thick line, Derek's labels, and the page cropped to the drawing. From the
three files `yield_tables` writes:

```
hep-fig tables yields.json --tables tables.yaml --labels labels.json --lumi 137.93 --out regionsets/<set>/rvr_results/yield_tables
```

| input | what |
|---|---|
| `yields.json` | `{bin: {process: {"nominal": [raw, yield, error]}}}`; a process is a signal if its name has `SMS` or `Cascades` |
| `--tables FILE` | `{"bins": [{"name": table, "include": [bins]}]}` (JSON or YAML, the FDpattern layout; `--config` works too) |
| `--labels FILE` | JSON with `process_labels` (row labels), `bin_labels` (column labels), `risr_upper` (upper R_ISR edge per bin) and `group_titles` (titles), each optional |
| `--lumi N` | fb^-1, printed as `%g` in the yield table's colour-axis title (137.93 for Run 2, 283.10 for Run 3) |
| `--cms-label TEXT` | the text at the top left (default `#bf{CMS} Simulation`) |
| `--mode LIST` | which tables (default `yield,raw`; also `effective`, `Zbi`, `SoverSqrtB`, `SoB`) |

It writes `<table>_Cutflow2D_yield.pdf` and `<table>_Cutflow2D_raw.pdf` per table. The look: a 1200x900 canvas,
margins 0.19, 0.14, 0.30, 0.07; column labels tilted down by 20 degrees (a bin without a `bin_labels` entry gets a short
form of its name: M⊥ range, S-jet p_T cut, lepton pair); row labels from `process_labels` (else an SMS signal's LSP
mass and mass splitting, else the name without `_Run2`/`_Run3`); the numbers' size shrunk to fit the cells; when the
table spans several R_ISR bins, a bracket per run of columns with the same R_ISR and "R_ISR lo-hi" under it; the
title at the top right (`group_titles`, else the table's name; PTISR and RISR written as p_T^ISR and R_ISR); the page
cut to the drawing with 6 points around it, as `pdfcrop --margins 6` does. Sums are taken as Python's `sum()` takes
them (compensated) and the yields are kept as written, so every printed number is plot_yields.py's.

From Rust (the library): `hep_fig::styles::ku::yield_tables` returns the figures, `write_yield_tables` writes the PDFs.

## `hep-fig points`

cascades_yields' significance plots (`tools/analysis.py` `points_plot`, the ROOT half `draw_points`): for each signal
with a value, one marker per fit, its value printed above it, a legend when there are several fits, the page cropped
to the drawing. The input is the JSON spec `points_plot` writes:

```
hep-fig points spec.json --out regionsets/<set>/rvr_results/significance_plots/All_regions_Run2.pdf
```

```json
{"title": "All regions [Run2], signal #times 5",
 "series": [["All regions", {"TChiWZ_300_250": 5.42, "Cascades_180": null}]],
 "signals": ["Cascades_180", "TChiWZ_300_250"],
 "labels": {"TChiWZ_300_250": "TChiWZ 300/250"}}
```

`series` holds one to four fits as `[legend, {signal: Z or null}]`; signals without a value in any fit are left out;
`labels` (optional) are the axis labels, a signal without one is labelled by its name; `path` (optional) is used when
there is no `--out`. The look: a 1600x700 canvas, y from 0 to 1.45 x the largest value with ROOT's grid, markers size
1.5 (square kAzure+2, triangle kRed+1, circle black, triangle down kGreen+2, in fit order) offset by 0.22 of a bin
from fit to fit, values as `%.2f`, "#bf{CMS} Simulation" and the title at the top.

From Rust: `hep_fig::styles::ku::points` returns the figure, `write_points` writes it.

## Groups: YAML or TOML

The FDpattern YAML is read as it is. The same thing in TOML (one `[[group]]` per figure, `[[merge]]` rules for the
processes, in order):

```toml
[[group]]
name = "Run2_2L_Bronze_0J_Low_PTISR_Low_RISR"
include = ["*Run2*2L_Bronze_0J_P250_R7_*", "*Run2*2L_Bronze_0J_P250_R75_*"]
exclude = ["*Btag*"]

[[merge]]
name = "top_Run2"
include = ["top*Run2*"]
exclude = ["*FAKE*"]
```

Turn an FDpattern into that TOML to edit it:

```
hep-fig groups run_X/configs/FDpattern_examples_FDpattern.yaml > groups.toml
```

combine-fit's `--groups` TOML is the same layout, so one file drives both tools. Matching is the framework's: a channel is
in a group when an include pattern matches the whole name (`*`, `?`) and no exclude pattern matches anywhere in it; a
process goes to the first merge rule that takes it (`fnmatch`); merged yields add, their errors add in quadrature.

## The `ku` style

The default style draws CascadesCombine's figures (60032a6, ROOT 6.30): the significance and cutflow2d looks are
described in their sections above. For the stack plots it reproduces PlotFitDiagnostics, including its quirks:

- 1200x700 canvas (a 20 cm wide PDF page), stack pad on top, ratio pad below;
- backgrounds ordered by yield (largest on top), every bin floored to the smallest positive content; the red
  "SM total" is the sum of the floored processes;
- "Bkg unc." is the per-process errors in quadrature (no correlations), hatched in both pads and drawn over the data,
  each hatch line where ROOT's `TPad::PaintHatches` puts it (anchored at the pad corner, whole-pixel pad heights);
- log y from max(0.9 x smallest content, 0.5) to 1.8 x largest single process or data bin;
- ratio = data / SM total with ROOT's division errors, its range set by the points and never inside [0.6, 1.4];
- tick labels (e⁺e⁻, e±μ∓, ...), bracketed tiers (M⊥, R_ISR, p_T^ISR, jets, quality, leptons) and the header
  ("Run-2, 2L, Bronze, 0J, p_T^ISR > 350") built from the channel and group names;
- ROOT's text layout (TLatex rules, whole-pixel sizes) in Helvetica, the legend in Times;
- ROOT's page: the 566.9 x 318.5 pt drawing on a 567 x 319 pt page, in its lower-left corner (PDF, PNG and SVG alike).

Legend labels and colours are the framework's (`src/styles/ku/processes.toml`); the significance and cutflow2d
axis labels use the same titles. To change or add some, write a TOML with the same layout and pass it with
`--processes` (in `significance` and `cutflow2d` a label given this way wins over every built-in rule):

```toml
[process."ttbar_Run3"]
label = "t#bar{t}"
color = "#6FB87F"
```

Labels use ROOT's `#` syntax (`#mu`, `#pm`, `^{}`, `_{}`, `#frac{}{}`, `#bf{}`, `#it{}`).

The style is one directory, `src/styles/ku/` (`mod.rs` stack plots, `significance.rs`, `cutflow2d.rs`, `impacts.rs`
the custom impacts macro, `limits.rs` and `xsec.rs` PlotLimitJSON, `zscore.rs` PlotZscore, `yield_tables.rs` and
`points.rs` cascades_yields' tables and points). Removing it means
deleting that directory and its line in `src/styles/mod.rs`; inputs, groups, tables and the drawing engine (text
layout, axes, palettes, graphs and legends in `src/render/`) do not depend on it. Combine's own impacts plot is
the `combine` style, `src/styles/combine/`, the default of `hep-fig impacts`.

## How closely the figures match

Every figure was compared with the framework's own PDFs, primitive by primitive (each text: string, pixel position,
size and angle; each filled box: colour and geometry; each line) and as images:

- significance: 23 runs, all texts and lines identical;
- cutflow2d: 1074 tables (31 runs, all six kinds), all 350,815 texts identical (every printed number, label and
  title), all coloured cells and palette boxes identical; 29 tables differ by one axis tick drawn twice on itself;
- stack: 44 figures, every text within 0.12 px of ROOT's position (two thirds exactly on it);
- impacts (Combine): both pages of the reference, all 191 texts on ROOT's anchor, all 655 lines, 141 boxes and 47
  markers identical;
- impacts (custom): the 8 group figures and the pull-mode page, all 771 texts on ROOT's anchor, all 1480 lines and
  175 markers identical;
- limits: both canvases of the 87-point grid and of the empty 17-point file, every colour cell (111,568 and 55,422)
  and line identical, contour points within 0.0014 px, all texts on ROOT's anchor;
- zscore: all 27 histograms of the reference file, every text, line and marker identical.
- tables: the 232 yield and raw tables of three region sets (ROOT 6.38, plot_yields.py run as cascades_yields runs it),
  every printed string identical (every number, label and title; the M⊥ sign is drawn, not text); compared as images,
  the same layout, colours and numbers, within a point of ROOT's positions;
- points: the 99 significance plots of those sets and multi-fit ones (two to four fits), every printed string
  identical, the images the same to the pixel but for the fonts.

The new figures' Symbol glyphs (Greek, ±, minus) sit up to 0.6 px from ROOT's anchor, by design (below).

Text sits where ROOT puts it because hep-fig lays text out with the metrics of ROOT's own font files (FreeSans,
FreeSerif, symbol.ttf from ROOT 6.30: advances, control boxes, its rule for trailing blanks) in FreeType's
fixed-point arithmetic, and anchors it on the whole pixel ROOT truncates to.

## What differs from the framework's PDFs

- Fonts are embedded (ROOT's PDFs name Helvetica/Times/Symbol and leave them to the viewer, so a viewer that
  substitutes fonts, e.g. poppler, shows ROOT's "CMS" regular and its l upright; hep-fig always shows them as ROOT
  asks, bold and italic). ROOT's page is a rotated A4 page cropped to 567 x 319 pt; hep-fig's is an unrotated
  567 x 319 pt page with the drawing in the same place, so both display and rasterise alike.
- Glyph shapes: the framework's PDFs leave Helvetica/Times/Symbol to the viewer; hep-fig embeds TeX Gyre Heros/Termes,
  so outlines differ slightly (and a Symbol glyph is a TeX Gyre Termes one, centred in the Symbol glyph's width).
- Viewers that substitute ROOT's non-embedded Helvetica (poppler's `pdftoppm`, for one) draw the framework's
  smallest labels up to half a point lower than their nominal place, which is where hep-fig draws them.
- Significance labels of TChiWZ points: hep-fig follows CascadesCombine 60032a6, which divides the masses in signal
  names by 100 (`SMS_TChiWZ_SMS_30000_25000` gives "300, 300, 250"). Runs made with a framework build from before
  that change (e.g. the 21-22 September 2026 runs) print "30000, 30000, 25000"; names whose parent mass is below
  10000 (older runs, cascades_yields) are printed as they are. `--processes` sets any label you want.
- Significance from combine-fit: the values are combine-fit's (they agree with Combine's to about 1e-5, so a printed
  `%.3f` value can differ in its last digit).
- Tables: the M⊥ sign (`#font[122]{^}`) is drawn with two strokes (the embedded fonts have no ⊥), a little taller
  than Symbol's; cropped pages can be a point larger or smaller than pdfcrop's (its whole points are counted from
  ROOT's page, hep-fig's from the drawing).
- Cutflow2D palettes: ROOT draws the top tick of a linear palette twice when it falls on the axis end, depending on
  rounding; hep-fig always does (invisible either way).
- From combine-fit's `diagnostics.json` the pre-fit yields equal Combine's (to 6e-8), but the uncertainties are combine-fit's
  (linear propagation) and the post-fit numbers are combine-fit's own fit, which can be a different minimum than
  Combine's; the band and post-fit stacks then differ in the numbers, not in the look.
- Only the layout with data (all FitDiagnostics plots have data) is drawn.
- Impacts: the reference impacts.json is combine-fit's, which labels rate parameters Gaussian; the Unconstrained branch
  (value text in the row, colour 39, the types legend) is drawn as plotImpacts.py does but has no reference. The
  `--checkboxes`, `--color-groups` and `--summary` pages of plotImpacts.py are not drawn.
- Limits: TChiWZ only (what launchCollectLimits.sh runs); the decay-chain texts the macro draws with TMathText do not
  appear in ROOT's PDFs and are not drawn.
- Zscore: on an empty histogram's page hep-fig keeps the lower y title's fraction bar ROOT clips (it lies off the
  page, so it does not show).

## Layout of the code

| path | what |
|---|---|
| `src/shapes.rs` | per-channel yields of a fit (the neutral input), Garwood intervals |
| `src/input/fitdiag.rs` | `fitDiagnostics.root` reader (hep-root's histograms and graphs) |
| `src/input/combine_fit.rs` | `diagnostics.json` reader |
| `src/groups.rs` | FDpattern YAML / TOML groups and merges |
| `src/stack.rs` | the histograms of one stack figure (framework merging rules) |
| `src/significance.rs` | significance inputs: `Significance_datacards.txt`, combine-fit / cascades_yields JSON, SIGNIFICANCE.md |
| `src/cutflow.rs` | per-bin yields (`flattened.json` layout), groups and merges, the six tables |
| `src/stats.rs` | special functions (incomplete beta and gamma, erfc), normal quantile, Z_bi |
| `src/impacts.rs` | combineTool `impacts.json`, plotImpacts.py's pulls, ranking and PDG rounding |
| `src/limits.rs` | CollectLimits / combine-fit limits JSON, mass decoding |
| `src/zscore.rs` | `Analysis.root` histograms with their stored statistics (read by hep-root) |
| `src/cmd/` | the `impacts`, `limits`, `zscore`, `tables` and `points` subcommands, multi-page saving |
| `src/styles/ku/` | the KU look: layouts of CascadesCombine's figures, channel order, brackets, header, process table, cross sections; cascades_yields' tables and points (`yield_tables.rs`, `points.rs`) |
| `src/styles/combine/` | Combine's plotImpacts.py look |
| `src/render/` | SVG canvas saved as PDF (svg2pdf, multi-page with pdf-writer) / PNG (resvg) / SVG, fonts, `#` text layout, axes, pads and frames, graphs and markers, legends, histograms and function curves, smooth curves, Delaunay interpolation, colour indices, kBird and kViridis palettes |

The canvas save path is adapted from combine-fit's plot engine (`combine-fit/src/plots/canvas.rs`).

## Licences

hep-fig is licensed under the MIT License (`LICENSE`). `NOTICE` lists what it carries from elsewhere, and `hep-fig
licences` prints the licence, that list, and the licences of the embedded fonts and metrics:

- Fonts: TeX Gyre Heros and Termes (GUST Font License, i.e. LPPL-1.3c or later, `assets/fonts/LPPL-1.3c.txt`) and
  Liberation Sans for `<` and `>` (OFL-1.1), unmodified.
- Text metrics: Adobe's core-14 AFM files (Adobe's AFM licence, `assets/metrics/readme.txt`), and measurements of
  ROOT's own font files, GNU FreeFont and URW's Symbol (`assets/metrics/rootfonts.txt`, numbers only, no outlines).
- Colour and marker values: ROOT's numbered colours and colour wheel, the anchors of its kBird palette, viridis
  (matplotlib's, CC0) as ROOT's kViridis samples it, and how far error bars stop short of each marker style, kept
  as data so that colour indices, palettes and markers look as they do in ROOT.
- The C1N2 cross sections are the LHC SUSY Cross Section Working Group's published NLO+NLL values.
- The KU style is hep-fig's own code that reproduces CascadesCombine's figures; its process titles and colours
  (`processes.toml`), custom-impacts labels and groups, and bin-label formats are taken from CascadesCombine's
  output so the figures match. In `processes.toml` the colours marked "ROOT 70xx" are RestFrames' palette (ROOT
  colours 7000-7074, GPL-2.0-or-later) and `fallback` is M. Petroff's CMS colour set (arXiv:2107.02270) followed by
  RestFrames' colours 7000-7074.
- The Combine style is hep-fig's own code that reproduces Combine's `plotImpacts.py` figure (Apache-2.0); it keeps
  that figure's layout numbers, colours, axis titles and PDG rounding rule so the figures match.
- Rust dependencies are under permissive licences (MIT, Apache-2.0, BSD, Zlib, BSL-1.0, Unlicense, 0BSD,
  Unicode-3.0); a binary distribution of hep-fig must include their copyright and licence notices.
