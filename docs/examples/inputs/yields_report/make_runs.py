"""Writes the two example runs, `current` and `tight`: the same toy events with a looser and a tighter lepton ID.

    python make_runs.py [FOLDER]

All numbers are invented. The script shows how the three files of a run follow from NumPy arrays with one entry per event."""
import json
import sys
from pathlib import Path

import numpy as np

ERAS = [{"key": "2017", "lumi_fb": 41.5, "energy_tev": 13}, {"key": "2018", "lumi_fb": 59.8, "energy_tev": 13}]
PROCESSES = [
    {"key": "top", "label": "Top", "color": "#6C77A6"},
    {"key": "wjets", "label": "W+jets", "color": "#6FB87F"},
    {"key": "diboson", "label": "Diboson", "color": "#99498A"},
]
SOURCES = [{"key": "prompt", "label": "Prompt lepton"}, {"key": "fake", "label": "Fake lepton", "fake": True}]
MODELS = [
    {"key": "slepton", "label": "Slepton pairs", "x_title": "m_slepton [GeV]", "y_title": "Δm [GeV]"},
    {"key": "wino", "label": "Wino pairs", "x_title": "m_wino [GeV]", "y_title": "Δm [GeV]"},
]
DIMENSIONS = [{"key": "region", "label": "Region"}, {"key": "flavour", "label": "Flavour"}, {"key": "met", "label": "pTmiss", "unit": "GeV"}]
BINS = [
    {"key": "2l_ee_met150", "at": {"region": "2ℓ", "flavour": "ee", "met": [150, 200]}, "object": "e±"},
    {"key": "2l_ee_met200", "at": {"region": "2ℓ", "flavour": "ee", "met": [200, 300]}, "object": "e±"},
    {"key": "2l_ee_met300", "at": {"region": "2ℓ", "flavour": "ee", "met": [300, None]}, "object": "e±"},
    {"key": "2l_mm_met150", "at": {"region": "2ℓ", "flavour": "μμ", "met": [150, 200]}, "object": "μ±"},
    {"key": "2l_mm_met200", "at": {"region": "2ℓ", "flavour": "μμ", "met": [200, 300]}, "object": "μ±"},
    {"key": "2l_mm_met300", "at": {"region": "2ℓ", "flavour": "μμ", "met": [300, None]}, "object": "μ±"},
    {"key": "3l_met150", "at": {"region": "3ℓ", "met": [150, 250]}},
    {"key": "3l_met250", "at": {"region": "3ℓ", "met": [250, None]}},
    {"key": "2l_btag", "at": {"region": "2ℓ", "met": [150, None]}, "control": True},
    {"key": "3l_btag", "at": {"region": "3ℓ", "met": [150, None]}, "control": True},
]
VARIABLES = [
    {"key": "pt", "label": "pT", "unit": "GeV", "object": "Lepton", "edges": [5, 10, 20, 30, 50, 100], "lines": [{"x": 10, "label": "low-pT ID below"}]},
    {"key": "eta", "label": "η", "object": "Lepton", "edges": [-2.5, -1.5, -0.5, 0.5, 1.5, 2.5], "lines": [{"x": -1.5, "label": "barrel | endcap", "hide_for": ["μ±"]}, {"x": 1.5, "hide_for": ["μ±"]}]},
]


def toy(sample, name, era, n, total, met, pt, btag=0.02, fake=0.0, negative=0.0):
    """Toy events of one sample in one era: arrays with one entry per event, for up to three leptons each."""
    rng = np.random.default_rng([era, *name.encode()])
    three, muons, tagged, met = rng.random(n) < 0.2, rng.random(n) < 0.55, rng.random(n) < btag, 150 + rng.exponential(met, n)
    return {
        "era": np.full(n, era),
        "sample": np.full(n, sample),
        "bin": np.select([tagged & three, tagged, three], [9, 8, 6 + (met >= 250)], 3 * muons + np.digitize(met, [200, 300])),
        "source": (rng.random(n) < fake).astype(int),
        "weight": total * ERAS[era]["lumi_fb"] / 100 / n * np.where(rng.random(n) < negative, -1, 1),
        "leptons": 2 + three,
        "pt": 5 + rng.exponential(pt, (n, 3)),
        "eta": rng.normal(0, 1.3, (n, 3)),
        "luck": rng.random(n),
    }


def join(samples):
    return {name: np.concatenate([events[name] for events in samples]) for name in samples[0]}


def cells(weight, **at):
    """Add up events: one row per filled cell. `at` holds the position of each event, e.g. era=..., bin=..., process=..."""
    where, row = np.unique(np.stack(list(at.values())), axis=1, return_inverse=True)
    row = row.reshape(-1)
    table = {name: positions.tolist() for name, positions in zip(at, where)}
    table["raw"] = np.bincount(row).tolist()
    table["value"] = [float(f"{v:.4g}") for v in np.bincount(row, weight)]
    table["error"] = [float(f"{v:.4g}") for v in np.sqrt(np.bincount(row, weight**2))]
    return table


def histogram(variable, events, **at):
    """Add up leptons: like `cells`, with a slot. Slot 0 is the underflow, slot len(edges) the overflow."""
    event, i = np.nonzero(np.arange(3) < events["leptons"][:, None])
    slot = np.searchsorted(variable["edges"], events[variable["key"]][event, i], side="right")
    table = cells(events["weight"][event], **{name: position[event] for name, position in at.items()}, slot=slot)
    del table["raw"], table["error"]
    return table


def text(value, indent=""):
    """JSON that people can read: short things and columns of numbers stay on one line."""
    flat, more = json.dumps(value, ensure_ascii=False), indent + "  "
    if len(flat) < 160 or (isinstance(value, list) and not isinstance(value[0], (dict, list))):
        return flat
    if isinstance(value, dict):
        return "{\n" + ",\n".join(f"{more}{json.dumps(k)}: {text(v, more)}" for k, v in value.items()) + f"\n{indent}}}"
    return "[\n" + ",\n".join(more + text(v, more) for v in value) + f"\n{indent}]"


def write_run(folder, label, masses, keep_prompt, keep_fake, reach):
    """One run: the events that pass the lepton ID, as yields, histograms and (invented) limits."""
    signals = [{"key": f"{m['key']}_{x}_{y}", "model": m["key"], "x": x, "y": y} for m in MODELS for x in masses for y in (5, 20)]

    def passing(samples):
        events = join(samples)
        ok = events["luck"] < np.where(events["source"] == 1, keep_fake, keep_prompt)
        return {name: values[ok] for name, values in events.items()}

    background = passing(
        [toy(0, "top", era, 900, 900, 60, 35, btag=0.6, fake=0.15) for era in (0, 1)]
        + [toy(1, "wjets", era, 400, 700, 45, 18, fake=0.9) for era in (0, 1)]
        + [toy(2, "diboson", era, 700, 400, 80, 40, fake=0.05, negative=0.08) for era in (0, 1)]
    )
    signal = passing([toy(i, s["key"], era, 80, 1500 * np.exp(-s["x"] / 40), 40 + 2 * s["y"], 5 + s["y"] / 2) for i, s in enumerate(signals) for era in (0, 1)])
    of_background = {"era": background["era"], "bin": background["bin"], "process": background["sample"], "source": background["source"]}

    yields = {
        "schema": "hep-fig/bin-yields", "version": "1.0", "label": label, "experiment": "CMS", "status": "Toy example",
        "eras": ERAS, "processes": PROCESSES, "sources": SOURCES, "models": MODELS, "signals": signals,
        "dimensions": DIMENSIONS, "bins": BINS, "control_label": "b-tagged sidebands",
        "view": {"split": ["region"], "rows": "flavour", "columns": "met", "start": {"region": "2ℓ"}, "signal": "slepton_150_20"},
        "provenance": {"made_by": "make_runs.py", "numbers": "invented", "lepton_id": f"keeps {keep_prompt:.0%} of prompt and {keep_fake:.0%} of fake leptons"},
        "background": cells(background["weight"], **of_background),
        "signal": cells(signal["weight"], era=signal["era"], bin=signal["bin"], signal=signal["sample"]),
    }
    hists = {
        "schema": "hep-fig/bin-hists", "version": "1.0",
        **{name: [x["key"] for x in yields[name]] for name in ("eras", "bins", "processes", "sources", "signals")},
        "variables": [
            {**v, "background": histogram(v, background, **of_background), "signal": histogram(v, signal, bin=signal["bin"], signal=signal["sample"])}
            for v in VARIABLES
        ],
    }

    def limit(x, y, shift):
        return float(f"{np.exp((x - reach) / 60 + np.log(y / 15) ** 2 / 2.5 + shift):.3g}")

    limits = {
        "schema": "hep-fig/limits", "version": "1.0",
        "points": {m["key"]: [[x, y, limit(x, y, 0.2 * i)] for x in range(100, masses[-1] + 1, 25) for y in (2, 5, 10, 20, 40)] for i, m in enumerate(MODELS)},
    }
    folder.mkdir(parents=True, exist_ok=True)
    for name, document in (("yields", yields), ("hists", hists), ("limits", limits)):
        (folder / f"{name}.json").write_text(text(document) + "\n", encoding="utf-8")


if __name__ == "__main__":
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent
    write_run(out / "current", "Current ID", (100, 150, 200), keep_prompt=1.0, keep_fake=1.0, reach=170)
    write_run(out / "tight", "Tight ID", (100, 150, 200, 250), keep_prompt=0.93, keep_fake=0.45, reach=185)
