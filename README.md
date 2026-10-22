# hepfig

Fit figures without ROOT, in CascadesCombine's look, from CascadesCombine's files or from our own tools' files:

| command | draws | like CascadesCombine's | from |
|---|---|---|---|
| `hepfig stack` | pre/post-fit stack plots, one per channel group | `PlotFitDiagnostics.x` | `fitDiagnostics.Test.root`, or cardfit's `diagnostics.json` |
| `hepfig significance` | expected significance per signal | `PlotSignificances.x` (`Significance.pdf`) | a run's `Significance_datacards.txt`, cardfit's `significance --json`, or cascades_yields' `significance_full.json` / `SIGNIFICANCE.md` |
| `hepfig cutflow2d` | 2D yield tables (yield, raw, effective, Zbi, S/sqrt(B), S/B) per channel group | `PlotYields.x` (`<group>_Cutflow2D_<table>.pdf`) | a run's `flattened.json`, or cascades_yields' `yields_<Run>.json` |

ROOT files are read with [hep-root](https://crates.io/crates/hep-root); no ROOT install. One command serves both
kinds of input, so a CascadesCombine run and our tools give figures you can lay side by side.

## Install

```
cargo install --path ~/Code/hepfig
```

(or `cargo build --release` and use `target/release/hepfig`). Everything it needs, fonts included, is inside the
binary.

## `hepfig stack`

From a CascadesCombine run directory (finds `datacards/*/fitDiagnostics.Test.root` and `configs/*FDpattern*.yaml`),
writing the framework's layout `plots/<group>/can_stack_shapes_{prefit,fit_b}_<group>.pdf`:

```
hepfig stack ~/data/CascadesCombine_runs/run_X --out plots
```

From the files themselves:

```
hepfig stack run_X/datacards/SIG/fitDiagnostics.Test.root --groups run_X/configs/FDpattern_examples_FDpattern.yaml --out plots
hepfig stack cardfit_out/diagnostics.json --groups groups.toml --out plots
```

One figure, one file (the extension picks the format: `.pdf`, `.png`, `.svg`):

```
hepfig stack run_X --group Run2_4L_Silver --fit prefit --out 4L_prefit.pdf
```

PNGs of everything, post-fit only:

```
hepfig stack run_X --fit fit_b --format png --dpi 300 --out plots_png
```

Which groups have channels:

```
hepfig stack run_X --list
```

All options: `hepfig --help`, `hepfig significance --help`, `hepfig cutflow2d --help`.

| option | meaning |
|---|---|
| `--groups FILE` | channel groups and process merges: an FDpattern `.yaml` or a `.toml` (below) |
| `--fit LIST` | `prefit`, `fit_b`, `fit_s`, comma separated (default `prefit,fit_b`) |
| `--group NAME` | only this group (repeatable, `*` and `?` allowed) |
| `--style NAME` | the look; `ku` (default) is CascadesCombine's |
| `--out PATH` | a directory (default `plots`), or one file when exactly one figure is made |
| `--format EXT` | `pdf` (default), `png` or `svg` inside an `--out` directory |
| `--dpi N` | PNG resolution (default 200) |
| `--processes FILE` | your own legend labels and colours (below) |
| `--list` | list the groups that match any channel, then stop |

## `hepfig significance`

From a CascadesCombine run directory (reads `Significance_datacards.txt`, like the framework: the first 20 signals),
writing `plots/Significance.pdf`:

```
hepfig significance ~/research_results/cascades_combine/21_09_2026/twoL_gg_eratio_A1_A5/run_twoL_gg_eratio_A1_P200_noLeadVeto_run2TChiWZ_20260921 --out plots
```

From our own tools: cardfit's JSON (`cardfit significance <cards> --expected --json sig.json`) makes one figure;
cascades_yields' results directory (its `significance_full.json`) makes one per combination and run,
`Significance_<combination>_<run>.pdf`:

```
hepfig significance sig.json --out Significance.pdf
hepfig significance ~/Code/cascades_yields/regionsets/zach_original/rvr_results --out plots
hepfig significance ~/Code/cascades_yields/regionsets/zach_original/rvr_results --set "All regions Run3" --out allregions_run3.pdf
```

`--list` shows the combinations and runs an input has; `--set NAME` (repeatable, `*` and `?` allowed) picks some.
`SIGNIFICANCE.md` works too (its column headers become the axis labels).

The look: a 1200x700 canvas, y from 0 to 5 whatever the values (the framework's `SetRangeUser(0, 5)`; points above 5
are not drawn, their numbers are), each value printed as `%.3f` next to its point, signals along x as bin labels
tilted by 20 degrees when one is wider than its bin. Labels are the framework's titles: `#tilde{#chi}^{0}_{2}
#tilde{#chi}^{#pm}_{1} m1, m2, m3` for TChiWZ points, the process table's title if it has one, else the name.

## `hepfig cutflow2d`

From a CascadesCombine run directory (reads `flattened.json`, `configs/*FDpattern*.yaml`, and the luminosity
run_combine.py gave PlotYields from the run's `*.debug` log), all six tables of every group:

```
hepfig cutflow2d ~/research_results/cascades_combine/16_10_2026/cy_3L_Gold_xcheck/run_cy_3L_Gold_xcheck --out plots
```

From cascades_yields' yields (the same layout as `flattened.json`), with the groups file and the luminosity
(which only goes into the colour-axis title):

```
hepfig cutflow2d ~/Code/cascades_yields/regionsets/zach_original/rvr_results/yields_Run3.json \
    --groups ~/Code/cascades_yields/regionsets/zach_original/framework_files/Run3/FDpattern_zach_original_run3.yaml \
    --lumi 62 --out plots
```

Pick tables and groups, or one file:

```
hepfig cutflow2d run_X --group 'A1_P200*' --mode yield,Zbi --format png --out tables
hepfig cutflow2d run_X --group A1_P200_350_R70_80 --mode yield --out yield.pdf
hepfig cutflow2d run_X --list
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
hepfig groups run_X/configs/FDpattern_examples_FDpattern.yaml > groups.toml
```

cardfit's `--groups` TOML is the same layout, so one file drives both tools. Matching is the framework's: a channel is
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

The style is one directory, `src/styles/ku/` (`mod.rs` stack plots, `significance.rs`, `cutflow2d.rs`). Removing it
means deleting that directory and its line in `src/styles/mod.rs`; inputs, groups, tables and the drawing engine
(ROOT's text layout, axes and palette in `src/render/`) do not depend on it.

## How closely the figures match

Every figure was compared with the framework's own PDFs, primitive by primitive (each text: string, pixel position,
size and angle; each filled box: colour and geometry; each line) and as images:

- significance: 23 runs, all texts and lines identical;
- cutflow2d: 1074 tables (31 runs, all six kinds), all 350,815 texts identical (every printed number, label and
  title), all coloured cells and palette boxes identical; 29 tables differ by one axis tick drawn twice on itself;
- stack: 44 figures, every text within 0.12 px of ROOT's position (two thirds exactly on it).

Text sits where ROOT puts it because hepfig lays text out with the metrics of ROOT's own font files (FreeSans,
FreeSerif, symbol.ttf from ROOT 6.30: advances, control boxes, its rule for trailing blanks) in FreeType's
fixed-point arithmetic, and anchors it on the whole pixel ROOT truncates to.

## What differs from the framework's PDFs

- Fonts are embedded (ROOT's PDFs name Helvetica/Times/Symbol and leave them to the viewer, so a viewer that
  substitutes fonts, e.g. poppler, shows ROOT's "CMS" regular and its l upright; hepfig always shows them as ROOT
  asks, bold and italic). ROOT's page is a rotated A4 page cropped to 567 x 319 pt; hepfig's is an unrotated
  567 x 319 pt page with the drawing in the same place, so both display and rasterise alike.
- Glyph shapes: the framework's PDFs leave Helvetica/Times/Symbol to the viewer; hepfig embeds TeX Gyre Heros/Termes,
  so outlines differ slightly (and a Symbol glyph is a TeX Gyre Termes one, centred in the Symbol glyph's width).
- Viewers that substitute ROOT's non-embedded Helvetica (poppler's `pdftoppm`, for one) draw the framework's
  smallest labels up to half a point lower than their nominal place, which is where hepfig draws them.
- Significance labels of TChiWZ points: hepfig follows CascadesCombine 60032a6, which divides the masses in signal
  names by 100 (`SMS_TChiWZ_SMS_30000_25000` gives "300, 300, 250"). Runs made with a framework build from before
  that change (e.g. the 21-22 September 2026 runs) print "30000, 30000, 25000"; names whose parent mass is below
  10000 (older runs, cascades_yields) are printed as they are. `--processes` sets any label you want.
- Significance from cardfit: the values are cardfit's (they agree with Combine's to about 1e-5, so a printed
  `%.3f` value can differ in its last digit).
- Cutflow2D palettes: ROOT draws the top tick of a linear palette twice when it falls on the axis end, depending on
  rounding; hepfig always does (invisible either way).
- From cardfit's `diagnostics.json` the pre-fit yields equal Combine's (to 6e-8), but the uncertainties are cardfit's
  (linear propagation) and the post-fit numbers are cardfit's own fit, which can be a different minimum than
  Combine's; the band and post-fit stacks then differ in the numbers, not in the look.
- Only the layout with data (all FitDiagnostics plots have data) is drawn.

## Layout of the code

| path | what |
|---|---|
| `src/shapes.rs` | per-channel yields of a fit (the neutral input), Garwood intervals |
| `src/input/fitdiag.rs` | `fitDiagnostics.root` reader (hep-root + a `TGraphAsymmErrors` reader) |
| `src/input/cardfit.rs` | `diagnostics.json` reader |
| `src/groups.rs` | FDpattern YAML / TOML groups and merges |
| `src/stack.rs` | the histograms of one stack figure (framework merging rules) |
| `src/significance.rs` | significance inputs: `Significance_datacards.txt`, cardfit / cascades_yields JSON, SIGNIFICANCE.md |
| `src/cutflow.rs` | per-bin yields (`flattened.json` layout), groups and merges, the six tables |
| `src/stats.rs` | incomplete beta, normal quantile, Z_bi (ROOT's edge cases) |
| `src/styles/ku/` | the KU look: layouts of the three figures, channel order, brackets, header, process table |
| `src/render/` | SVG canvas saved as PDF (svg2pdf) / PNG (resvg) / SVG, fonts, ROOT TLatex layout, ROOT axes (TGaxis), kBird palette |

The canvas save path is adapted from cardfit's plot engine (`cardfit/src/plots/canvas.rs`).

## Licences

Code: MIT. Embedded fonts: TeX Gyre Heros and TeX Gyre Termes (GUST Font License,
`assets/fonts/GUST-FONT-LICENSE.txt`), Liberation Sans for `<` and `>` (SIL Open Font License 1.1,
`assets/fonts/LICENSE_LIBERATION`). Text metrics: measurements (advances, boxes) of ROOT 6.30's font files
(`assets/metrics/rootfonts.txt`; FreeSans and FreeSerif are GNU FreeFont, GPL-3.0-or-later with the font exception;
no outlines are included), and Adobe's core-14 AFM files for glyphs those lack (`assets/metrics`, free to use and
distribute with their `readme.txt`).
