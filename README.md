# hepfig

Fit figures without ROOT. `hepfig stack` draws the FitDiagnostics stack plots that CascadesCombine's
`PlotFitDiagnostics.x` draws (one figure per channel group, pre-fit and post-fit), in the same look, from either

- a Combine `fitDiagnostics.Test.root` (read with [hep-root](https://crates.io/crates/hep-root), no ROOT), or
- cardfit's `diagnostics.json` (`cardfit diagnostics <card> --out DIR`).

One command serves both, so a CascadesCombine run and a cardfit fit give figures you can lay side by side.

## Install

```
cargo install --path ~/Code/hepfig
```

(or `cargo build --release` and use `target/release/hepfig`). Everything it needs, fonts included, is inside the
binary.

## Use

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

All options: `hepfig --help`.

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

It reproduces PlotFitDiagnostics (CascadesCombine 60032a6, ROOT 6.30), including its quirks:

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

Legend labels and colours are the framework's (`src/styles/ku/processes.toml`). To change or add some, write a TOML
with the same layout and pass it with `--processes`:

```toml
[process."ttbar_Run3"]
label = "t#bar{t}"
color = "#6FB87F"
```

Labels use ROOT's `#` syntax (`#mu`, `#pm`, `^{}`, `_{}`, `#frac{}{}`, `#bf{}`, `#it{}`).

The style is one directory, `src/styles/ku/`. Removing it means deleting that directory and its line in
`src/styles/mod.rs`; inputs, groups and the drawing engine do not depend on it.

## What differs from the framework's PDFs

- Fonts are embedded (ROOT's PDFs name Helvetica/Times/Symbol and leave them to the viewer, so a viewer that
  substitutes fonts, e.g. poppler, shows ROOT's "CMS" regular and its l upright; hepfig always shows them as ROOT
  asks, bold and italic). ROOT's page is a rotated A4 page cropped to 567 x 319 pt; hepfig's is an unrotated
  567 x 319 pt page with the drawing in the same place, so both display and rasterise alike.
- Glyph positions can differ by a pixel (0.5 pt): ROOT lays text out with hinted FreeSans metrics; hepfig uses Adobe's
  Helvetica metrics.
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
| `src/styles/ku/` | the KU look: layout, channel order, brackets, header, process table |
| `src/render/` | SVG canvas saved as PDF (svg2pdf) / PNG (resvg) / SVG, fonts, ROOT TLatex layout |

The canvas save path is adapted from cardfit's plot engine (`cardfit/src/plots/canvas.rs`).

## Licences

Code: MIT. Embedded fonts: TeX Gyre Heros and TeX Gyre Termes (GUST Font License,
`assets/fonts/GUST-FONT-LICENSE.txt`), Liberation Sans for `<` and `>` (SIL Open Font License 1.1,
`assets/fonts/LICENSE_LIBERATION`). Text metrics: Adobe's core-14 AFM files (`assets/metrics`, free to use and
distribute with their `readme.txt`).
