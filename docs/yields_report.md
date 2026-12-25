# Yields report

`hep-fig yields-report` puts one or more finished studies on one HTML page: a table with the yields of all bins, the same
numbers in 3D and 2D, the distributions inside a bin and, if you have limits, the exclusion contour. The page is a single file
and works offline, so you can mail it or keep it next to your results.

Try it with the two example runs, then open `compare.html` in a browser:

```bash
hep-fig yields-report docs/examples/inputs/yields_report/current docs/examples/inputs/yields_report/tight --out compare.html
```

[Make a run](#make-a-run) · [Make the page](#make-the-page) · [Read the page](#read-the-page) · [All keys](#all-keys) ·
[Runs that share a page](#runs-that-share-a-page) · [Page format](#page-format)

## Make a run

A **run** is one finished study, for example your analysis with one choice of lepton ID. It is a folder with up to three files:

| file | holds |
|---|---|
| `yields.json` | background and signal in every bin; the only file you need |
| `hists.json` | distributions inside the bins, e.g. the lepton pT |
| `limits.json` | expected 95% CL limits, for the contour |

This is a complete `yields.json` with one era, two processes, one signal and two bins:

```json
{
  "schema": "hep-fig/bin-yields",
  "version": "1.0",
  "label": "Current ID",
  "eras": [{"key": "2018", "lumi_fb": 59.8, "energy_tev": 13}],
  "processes": [{"key": "top", "label": "Top"}, {"key": "wjets", "label": "W+jets"}],
  "models": [{"key": "slepton", "label": "Slepton pairs", "x_title": "m_slepton [GeV]", "y_title": "Δm [GeV]"}],
  "signals": [{"key": "slepton_200_20", "model": "slepton", "x": 200, "y": 20}],
  "dimensions": [{"key": "met", "label": "pTmiss", "unit": "GeV"}],
  "bins": [
    {"key": "low", "at": {"met": [150, 200]}},
    {"key": "high", "at": {"met": [200, null]}}
  ],
  "background": {
    "era":     [0, 0, 0],
    "bin":     [0, 0, 1],
    "process": [0, 1, 0],
    "raw":     [400, 90, 30],
    "value":   [40.0, 45.0, 3.0],
    "error":   [2.0, 4.7, 0.55]
  },
  "signal": {
    "era": [0, 0], "bin": [0, 1], "signal": [0, 0],
    "raw": [100, 250], "value": [1.0, 2.5], "error": [0.1, 0.16]
  }
}
```

First the file names its eras, processes, signals and bins. A model is a family of signals, and a signal is one point of it, here
m = 200 GeV and Δm = 20 GeV. A dimension is something the bins cut on, and `at` says where a bin lies.

Then come two tables, `background` and `signal`, written as columns. `era`, `bin`, `process` and `signal` are positions in the
lists above, counted from 0. So the second row of `background` reads: in 2018, in the bin `low`, `wjets` has 90 simulated events,
which stand for 45.0 ± 4.7 expected events.

- `raw` is the number of simulated events. Leave out cells without events; `raw` is never 0.
- `value` is the expected yield, with all weights and the luminosity of the era applied: the sum of the weights.
- `error` is its statistical error: the square root of the sum of the squared weights.

### From NumPy arrays

This script needs only NumPy and hep-fig. It makes a run with two eras from arrays with one entry per event, and then the page:

```python
import json
from pathlib import Path

import hep_fig
import numpy as np

# Invented events, one entry per event. Yours come from your ntuples, after the selection of the analysis.
rng = np.random.default_rng(1)

def toy(events, kind, mean_met, expected):
    return {
        "era": rng.integers(0, 2, events),  # position in "eras" below
        kind: rng.integers(0, 2, events),  # position in "processes" or "signals"
        "muons": rng.random(events) < 0.5,
        "met": 150 + rng.exponential(mean_met, events),
        "pt": 5 + rng.exponential(15, events),
        "weight": np.full(events, expected / events),
    }

background, signal = toy(5000, "process", 50, 850), toy(1500, "signal", 120, 20)

# Two flavours times three ranges of pTmiss. None is an open end.
edges = [150, 200, 300, None]
bins = [
    {"key": f"{flavour}_met{low}", "at": {"flavour": flavour, "met": [low, high]}}
    for flavour in ("ee", "μμ")
    for low, high in zip(edges, edges[1:])
]
for events in (background, signal):  # the position of each event in `bins`
    events["bin"] = 3 * events["muons"] + np.digitize(events["met"], edges[1:-1])

def add_up(events, columns):
    """One row for every cell with events: its positions, the number of events, the sum of weights and its error."""
    cells, row = np.unique([events[name] for name in columns], axis=1, return_inverse=True)
    row, weight = row.ravel(), events["weight"]
    return {
        **dict(zip(columns, cells.tolist())),
        "raw": np.bincount(row).tolist(),
        "value": np.bincount(row, weight).tolist(),
        "error": np.sqrt(np.bincount(row, weight**2)).tolist(),
    }

yields = {
    "schema": "hep-fig/bin-yields",
    "version": "1.0",
    "label": "My first run",
    "eras": [{"key": "2017", "lumi_fb": 41.5, "energy_tev": 13}, {"key": "2018", "lumi_fb": 59.8, "energy_tev": 13}],
    "processes": [{"key": "top", "label": "Top"}, {"key": "wjets", "label": "W+jets"}],
    "models": [{"key": "slepton", "label": "Slepton pairs", "x_title": "m_slepton [GeV]", "y_title": "Δm [GeV]"}],
    "signals": [
        {"key": "slepton_200_20", "model": "slepton", "x": 200, "y": 20},
        {"key": "slepton_250_20", "model": "slepton", "x": 250, "y": 20},
    ],
    "dimensions": [{"key": "flavour", "label": "Flavour"}, {"key": "met", "label": "pTmiss", "unit": "GeV"}],
    "bins": bins,
    "background": add_up(background, ["era", "bin", "process"]),
    "signal": add_up(signal, ["era", "bin", "signal"]),
}

run = Path("runs/first")
run.mkdir(parents=True, exist_ok=True)
(run / "yields.json").write_text(json.dumps(yields), encoding="utf-8")
hep_fig.yields_report(run, out="first.html")
```

### From a pandas table

If you have a table `df` with one row per event and the columns `era`, `bin`, `process` (the keys) and `weight`, pandas adds up
the events. Then the keys must become positions in the lists of `yields`, which is the same as in the script above:

```python
cells = df.groupby(["era", "bin", "process"], as_index=False).agg(
    raw=("weight", "size"), value=("weight", "sum"), error=("weight", lambda w: (w**2).sum() ** 0.5)
)
for column, entries in {"era": yields["eras"], "bin": yields["bins"], "process": yields["processes"]}.items():
    cells[column] = cells[column].map({entry["key"]: i for i, entry in enumerate(entries)})
yields["background"] = cells.to_dict("list")
```

The signal works the same way, with `signal` in place of `process`.

### Distributions and limits

`hists.json` holds two tables for each variable, one for the background and one for the signal. The file has its own lists of keys,
and the positions count in these lists:

```json
{
  "schema": "hep-fig/bin-hists",
  "version": "1.0",
  "eras": ["2018"],
  "bins": ["low", "high"],
  "processes": ["top", "wjets"],
  "signals": ["slepton_200_20"],
  "variables": [{
    "key": "pt", "label": "pT", "unit": "GeV", "object": "Lepton",
    "edges": [5, 10, 20, 50],
    "background": {"era": [0, 0, 0, 0], "bin": [0, 0, 0, 1], "process": [0, 0, 1, 0], "slot": [1, 2, 1, 4], "value": [30.0, 50.0, 90.0, 6.0]},
    "signal": {"bin": [0, 1, 1], "signal": [0, 0, 0], "slot": [1, 1, 3], "value": [2.0, 4.0, 1.0]}
  }]
}
```

`slot` 0 is the underflow, 1 the first histogram bin and `len(edges)` the overflow. This is what `np.digitize(values, edges)`
returns. `value` is the sum of the weights in this slot. Signal histograms are summed over all eras.

With the arrays from above, `add_up` counts the slots like everything else:

```python
pt_edges = [5, 10, 20, 50]

def histogram(events, columns):
    """The sum of weights in every filled slot."""
    table = add_up({**events, "slot": np.digitize(events["pt"], pt_edges)}, [*columns, "slot"])
    return {name: table[name] for name in [*columns, "slot", "value"]}

hists = {
    "schema": "hep-fig/bin-hists",
    "version": "1.0",
    **{name: [entry["key"] for entry in yields[name]] for name in ("eras", "bins", "processes", "signals")},
    "variables": [{
        "key": "pt", "label": "pT", "unit": "GeV", "object": "Lepton", "edges": pt_edges,
        "background": histogram(background, ["era", "bin", "process"]),
        "signal": histogram(signal, ["bin", "signal"]),
    }],
}
(run / "hists.json").write_text(json.dumps(hists), encoding="utf-8")
```

`limits.json` holds one `[x, y, r]` per point and model. A signal is expected to be excluded where r is below 1:

```json
{
  "schema": "hep-fig/limits",
  "version": "1.0",
  "points": {"slepton": [[150, 10, 0.31], [150, 20, 0.35], [200, 10, 0.74], [200, 20, 0.82], [250, 10, 1.5], [250, 20, 1.7]]}
}
```

[`make_runs.py`](examples/inputs/yields_report/make_runs.py) writes all three files of the example runs from NumPy arrays.

## Make the page

```bash
hep-fig yields-report runs/first                                          # writes yields_report.html
hep-fig yields-report runs/loose runs/tight --out compare.html            # up to 9 runs on one page
hep-fig yields-report "Loose ID=runs/loose" "Tight ID=runs/tight"         # other names for the runs
hep-fig yields-report runs/loose --show region=2ℓ --out loose_2l.pdf      # static 3D figure of one run
```

| option | meaning |
|---|---|
| `-o`, `--out FILE` | `.html` for the page (default `yields_report.html`); `.pdf`, `.png` or `.svg` for a static 3D figure of one run |
| `--title TEXT` | heading; the names of the runs without it |
| `--show DIM=VALUE` | start with this part of the bins, e.g. `region=2ℓ`, `met=150-200` or `met=300-inf`; can be given several times |
| `--rows DIM`, `--columns DIM` | dimensions of the table; `--columns compact` puts all bins into a compact grid |
| `--signal KEY` | signal to start with |
| `--background NAME` | split the background by `process` (default) or `source` |
| `--view NAME` | page only: start with `table` (default), `3d` or `2d` |
| `--log-z`, `--match-z` | logarithmic scale; the same scale for signal and background |
| `--contour-open` | page only: open the exclusion contour from the start |
| `--no-limits`, `--no-hists` | leave `limits.json` or `hists.json` out |
| `--allow-mismatch eras` | accept runs that cover different eras |
| `--theme NAME` | page only: colours `cms_light` (default), `paper` or `slate` |
| `--yaw DEG`, `--pitch DEG`, `--dpi N` | static figure only: camera, and resolution of a PNG (20 to 1200, default 200) |

The static figure adds up all eras and all bins that lie in the same place. It leaves control bins out, unless you choose a part
that has only these. With `--columns compact` it shows the rows only.

![Static 3D figure of the example run](examples/figures/yields_report.png)

In Python the options have the same names; `limits=False` and `hists=False` leave these files out. A range in `show` can be a pair,
e.g. `{"met": [300, None]}`. The first argument is a folder, a list of folders, or a dict with names for the runs:

```python
hep_fig.yields_report({"Loose ID": "runs/loose", "Tight ID": "runs/tight"}, out="compare.html", show={"region": "2ℓ"})
figure = hep_fig.yields_report("runs/loose", return_figure=True)    # static 3D figure, shown by Jupyter
```

## Read the page

- **Slice** steps through the parts of the bins that `view.split` names, e.g. region by region. **Yield Table**, **3D** and **2D**
  show the same bins and the same numbers.
- **Weighted** is the expected yield, **Raw** the number of simulated events, **Effective** the number of events with equal weights
  that would have the same relative error, **S/B** signal over background. A ratio to a negative background means nothing and is
  shown as "—".
- Click a bin to select it. Below the table you then see its cuts, its numbers and the distributions inside it. The arrow keys
  move the selection. A click on ▸ opens a column into its bins, or the background into its processes.
- With several runs, the buttons next to the title or the keys 1 to 9 switch between them; the selected bin stays selected.
- The **Eras** buttons choose what is added up. Limits, contours and signal distributions always hold all eras, and say so.
- With limits, key **L** or the button **« Contour** opens the contour. Click a point to choose this signal. r always belongs to
  the chosen run and to exactly this point; "—" means that the run has no limit there.
- **Options** has the rows and columns, the control bins, scales, colours, and under **About** where the numbers come from.
- **Export** saves the table and the figures as PNG files.

All sums are sums of the numbers in your files, and negative yields stay negative. Background yields and limits are exact. Signal
yields are right to 0.05% in each era, and their errors to 0.1%. The distributions are there to look at: a slot can be off by
0.4% for backgrounds, and by 3% of the highest slot for signals.

## All keys

hep-fig refuses unknown keys, wrong positions, repeated rows and numbers that make no sense. The message names the file and the
place, e.g. `runs/first/yields.json: background.bin[3]: 7 is not a position in "bins" (it has 6 entries)`.

A `key` is a name that nothing else in the same list has. In the tables below, `?` marks what may be left out. Labels are shown as
they are: write "Δm", not "#Delta m". Every file may be gzipped (`yields.json.gz`).

**`yields.json`**: `"schema": "hep-fig/bin-yields"`, `"version": "1.0"`

| key | needed | meaning |
|---|---|---|
| `label` | yes | short name of the run |
| `experiment`, `status` | no | stamp on the figures, e.g. `CMS` and `Simulation`; no stamp without `experiment` |
| `eras` | yes | `{key, lumi_fb?, energy_tev?, label?}` |
| `processes` | yes | parts of the background, `{key, label?, color?}`; colours as `"#6C77A6"` |
| `sources` | no | second split of the background, e.g. by the origin of the leptons, `{key, label?, color?, fake?}`; sources with `"fake": true` make up the fake share |
| `models` | with signals | `{key, label?, color?, x_title?, y_title?, x_range?, y_range?}`; titles and ranges of the contour axes. In the titles `_` starts a subscript and brackets hold the unit: `"m_slepton [GeV]"` |
| `signals` | no | `{key, model, x?, y?, label?}`; `x` and `y` are the place in the contour plane and come together. Without `label` a signal is called after its model and place, e.g. `Slepton pairs (200, 20)` |
| `dimensions` | yes | what the bins are cut on, `{key, label?, short?, unit?}`; `short` is for tight places |
| `bins` | yes | `{key, at, control?, object?}`. `at` gives for each dimension a text or a range `[low, high]`; `null` is an open end; a dimension that the bin does not cut on is left out. One dimension has either texts or ranges. `"control": true` keeps the bin out of the sums until the reader asks for control bins. `object` is what the distributions count in this bin, e.g. `"e±"` |
| `control_label` | no | name of the control bins, e.g. `"b-tagged sidebands"`; without it `control bins` |
| `background` | yes | columns `era`, `bin`, `process`, `source` (exactly when there are `sources`), `raw`, `value`, `error` |
| `signal` | with signals | columns `era`, `bin`, `signal`, `raw`, `value`, `error` |
| `view` | no | how the page opens: `split` (up to two dimensions to step through), `rows`, `columns` (a dimension or `"compact"`), `start` (`{dimension: value}`), `signal`. Without it the first dimension makes the rows and the second the columns, there is nothing to step through, and the first signal is chosen |
| `provenance` | no | how the run was made: any names and values, shown under "About" |

`raw` and `error` may be left out, but then in both tables. `value` may be zero or negative, `error` may not be negative.

**`hists.json`**: `"schema": "hep-fig/bin-hists"`, `"version": "1.0"`

| key | needed | meaning |
|---|---|---|
| `eras`, `bins`, `processes`, `sources`, `signals` | as in `yields.json` | keys from `yields.json`, all or some, in any order |
| `variables` | yes | `{key, label?, unit?, object?, edges, lines?, background, signal?}`; `object` is what is counted when the bin does not say it |
| `variables[].lines` | no | vertical lines, `{x, label?, color?, hide_for?}`; `hide_for` lists bin objects without this line |
| `variables[].background` | yes | columns `era`, `bin`, `process`, `source`, `slot`, `value`; `yields.json` must have a yield for this era, bin and process |
| `variables[].signal` | no | columns `bin`, `signal`, `slot`, `value`; `yields.json` must have a yield for this bin and signal |

**`limits.json`**: `"schema": "hep-fig/limits"`, `"version": "1.0"`

| key | needed | meaning |
|---|---|---|
| `points` | yes | for each model a list of `[x, y, r]` with the expected 95% CL limit r on the signal strength. Points without a signal in `yields.json` are fine; they make the contour smoother. Two signals of the model must not lie at the same point, because r would belong to both |
| `contour` | no | for each model the lines of r = 1 as lists of `[x, y]`, if you have worked them out yourself, for example for a figure in a paper. The page then draws exactly these. Without them it interpolates r in a straight way between the points |
| `references` | no | contours to compare with, `{label, color?, points}`, drawn dashed on pages with a single run |
| `provenance` | no | how the limits were made; stays in the file, the page does not show it |

## Runs that share a page

A page compares runs bin by bin, so every number needs its partner. The runs must have the same bins (keys, cuts and control bins),
dimensions, processes and sources, in the same order, and must both have `raw` and `error` or both lack them. They must have the
same eras with the same luminosity, unless you accept other eras with `--allow-mismatch eras`. A signal that two runs share must have
the same model, `x` and `y`. If something differs, hep-fig lists all differences and how much background they hold.

Signals, distributions and limits may differ: the page says what a run lacks. Labels, colours, titles, ranges and `view` come from
the first run; hep-fig prints a note if labels, titles or ranges of another run differ.

## Page format

For maintainers. The page is HTML with one `<script type="application/json" id="hep-fig-page">` that holds
`{css, data, viewer, meta, runs: [{name: stream}]}`. Every text and every stream is gzipped and written in base64. Empty streams are
there too: if one is missing, the page is damaged. [`loader.js`](../src/yields_report/assets/loader.js) unpacks them, [`data.js`](../src/yields_report/assets/data.js) decodes
the numbers, and [`viewer.js`](../src/yields_report/assets/viewer.js) draws them. A page carries its own copy of these scripts, so
old pages keep working when the format changes.

`meta` is JSON with all names, defaults, background yields, limits and contour lines
([`metadata`](../src/yields_report/page.rs) writes it). Signal yields and histograms are too many for JSON. They are packed into
streams by [`encode.rs`](../src/yields_report/encode.rs), for each run:

- A *cell* is one (bin, signal, era), a *pair* one (signal, bin). Both are counted in this order, over the signals of all runs.
- A yield is stored as Q = floor(1024 ln(yield) + ½), an error as E = floor(512 ln(error) + ½). L(n) is floor(1024 ln(n) + ½).
- Numbers are little-endian. Those that can be negative are in two's complement: `a`, `f`, `vx` and `hr`. *Planes*: all first
  bytes, then all second bytes. *Bits*: the first entry is the highest bit.
- A *slot* is one place of a histogram, underflow and overflow included. Slots are counted through all variables of the run.
- Files without `raw` have n = 1 in every filled cell. Without `error` the streams `e` and `ex` are empty.

| stream | holds | stored as |
|---|---|---|
| `occ` or `chg` | which cells follow: all filled ones, or those that differ from the run `signal.base` | bits; every bin starts a new byte |
| `n`, `nx` | number of events n of these cells. With `chg`: difference + 128, and n = 0 for a cell that is empty in this run | 8 bits; if it does not fit, 255 (with `chg`: 0) and n in `nx`, 32 bits |
| `a`, `f` | a guess for Q − L(n): `a[signal, era] + f[bin, era]` | 16 bits, planes |
| `vh`, `vl`, `vx` | d = Q − guess, for the cells with n > 0. The guess is L(n) + a + f, or Q₀ + L(n) − L(n₀) for a cell that is filled in the base run | 128 + (d >> 4) in `vh`, 8 bits, and d & 15 in `vl`, 4 bits, the first one high; if it does not fit, `vh` is 0 and `vx` has all of d, 32 bits |
| `e`, `ex` | E − ((2Q − L(n) + 2) >> 2) − `signal.p0`, for the cells with n > 0. Those with n = 1 are left out if `signal.e1`: error = yield | 8 bits; if it does not fit, 255 and 32 bits in `ex` |
| `xi`, `xv`, `xe` | cells whose yield or error is zero, negative or extreme: number of the cell, yield, error | 32 bits; 32-bit floats |
| `hp` | which pairs with events have a histogram | bits |
| `hr` | for each variable and each of these pairs: ln(sum of all \|slots\| / sum of the pair's yields), in steps like Q. If a yield of the pair is in `xi`, ln(sum) | 16 bits, planes |
| `hs` | which of them have the same histograms in an earlier run (`hists.same_as`, in this order, until one has them); asked only where that run has a histogram for the pair and the same events | bits |
| `hm` | for the others, from few events to many (equal ones in the order of the pairs; more than 2²⁰ − 1 count as 2²⁰ − 1): which slots are filled | bits, one mask per pair; the first byte of all pairs, then the second |
| `hc`, `ho` | their contents, 63 √(\|slot\| / h), at least 1; only the ratios count. h is the highest inner slot, or the highest of all if the inner ones are empty, or more if `ho` would not fit. If rounding changes the sum of a histogram by more than 2%, every slot, from low to high, passes its error on to the next one, and a slot that ends at 0 counts as empty. `hc` inner slots, `ho` underflow and overflow. The highest bit marks a negative slot | 8 bits; 16 bits, planes |
| `bo`, `be`, `bc`, `bs`, `bv` | background slots, ordered by bin, era, part, slot: first row of every bin, era, part (processes, then sources), slot, content | 32, 8, 16, 16 bits and 32-bit float with 7 binary digits; planes except `bo`, `be` |

Change `encode.rs`, `data.js` and this table together. `node tests/js/check_page.js PAGE RUN [RUN ...]` compares every number and
name on a page with the files it was made from. `check_viewer.js`, in the same folder and with the same arguments, uses the page
like a reader and compares what it shows.
