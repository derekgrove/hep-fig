"""The yields report from Python and from the command line: options, errors, and every number on a page against its files."""

from __future__ import annotations

import base64
import gzip
import itertools
import json
import os
import random
import re
import shlex
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest

import hep_fig

ROOT = Path(__file__).resolve().parents[2]
EXAMPLES = ROOT / "docs" / "examples" / "inputs" / "yields_report"
CURRENT, TIGHT = EXAMPLES / "current", EXAMPLES / "tight"
GUIDE = (ROOT / "docs" / "yields_report.md").read_text(encoding="utf-8")
SCHEMAS = {"yields": "hep-fig/bin-yields", "hists": "hep-fig/bin-hists", "limits": "hep-fig/limits"}

# Without Node.js these tests are skipped on a laptop, but fail in CI: there nobody would notice that they never run.
HAS_NODE = shutil.which("node") is not None or "CI" in os.environ
needs_node = pytest.mark.skipif(not HAS_NODE, reason="needs Node.js to run the scripts of the page")


def answer(script: str, page: Path, *runs: Path) -> str:
    """What a script of tests/js finds wrong on a page, or nothing."""
    command = ["node", ROOT / "tests" / "js" / script, page, *runs]
    result = subprocess.run([str(part) for part in command], capture_output=True, text=True, encoding="utf-8", check=False)
    return "" if result.returncode == 0 and result.stdout.endswith("OK\n") else result.stdout + result.stderr


def problems(page: Path, *runs: Path) -> str:
    """Compares a page with the files of its runs: every number and text in it, and what a reader sees."""
    return answer("check_page.js", page, *runs) or answer("check_viewer.js", page, *runs)


def metadata(page: str) -> dict[str, Any]:
    """Everything on a page but the packed numbers."""
    holder = re.search(r'id="hep-fig-page">(.*?)</script>', page, re.DOTALL)
    assert holder
    return json.loads(gzip.decompress(base64.b64decode(json.loads(holder[1])["meta"])))


def write_run(folder: Path, files: dict[str, Any], pack: bool = False) -> Path:
    folder.mkdir(parents=True)
    for name, content in files.items():
        data = json.dumps({"schema": SCHEMAS[name], "version": "1.0", **content}).encode()
        (folder / f"{name}.json{'.gz' if pack else ''}").write_bytes(gzip.compress(data) if pack else data)
    return folder


def changed_run(folder: Path, change: Any, file: str = "yields") -> Path:
    """A copy of the example run `current` in which `change` has edited one file."""
    shutil.copytree(CURRENT, folder)
    path = folder / f"{file}.json"
    content = json.loads(path.read_text(encoding="utf-8"))
    change(content)
    path.write_text(json.dumps(content), encoding="utf-8")
    return folder


# ---------------------------------------------------------------- Python


def test_a_page_with_two_runs(tmp_path: Path) -> None:
    out = tmp_path / "compare.html"
    assert hep_fig.yields_report([CURRENT, TIGHT], out=out) == [str(out)]
    page = out.read_text(encoding="utf-8")
    assert page == hep_fig.yields_report([str(CURRENT), TIGHT], return_html=True)
    assert "http://" not in page and "https://" not in page
    assert "<title>Current ID vs Tight ID" in page
    assert [run["label"] for run in metadata(page)["runs"]] == ["Current ID", "Tight ID"]


def test_names_and_heading_can_be_given() -> None:
    page = hep_fig.yields_report({"Loose": CURRENT, "p < 5": TIGHT}, title="A < B & C", return_html=True)
    meta = metadata(page)
    assert [run["label"] for run in meta["runs"]] == ["Loose", "p < 5"]
    assert meta["title"] == "A < B & C" and "<title>A &lt; B &amp; C" in page


def test_options_reach_the_page() -> None:
    page = hep_fig.yields_report(
        CURRENT,
        contour_open=True,
        theme="slate",
        view="3d",
        show={"region": "3ℓ", "met": [150, 250]},
        rows="met",
        columns="compact",
        signal="wino_150_5",
        background="source",
        log_z=True,
        match_z=True,
        return_html=True,
    )
    assert metadata(page)["view"] == {
        "split": ["region"],
        "rows": "met",
        "columns": "compact",
        "start": {"region": "3ℓ", "met": "150–250"},
        "signal": "wino_150_5",
        "mode": "3d",
        "background": "source",
        "theme": "slate",
        "log_z": True,
        "match_z": True,
        "contour_open": True,
    }
    page = hep_fig.yields_report(CURRENT, show={"met": (300, None)}, return_html=True)
    assert metadata(page)["view"]["start"] == {"met": "300–∞"}


def test_limits_and_histograms_can_be_left_out() -> None:
    (run,) = metadata(hep_fig.yields_report(CURRENT, return_html=True))["runs"]
    assert run["limits"] and run["hists"]
    (run,) = metadata(hep_fig.yields_report(CURRENT, limits=False, hists=False, return_html=True))["runs"]
    assert run["limits"] is None and run["hists"] is None


def test_the_static_figure(tmp_path: Path) -> None:
    figure = hep_fig.yields_report(CURRENT, show={"region": "2ℓ"}, return_figure=True)
    assert isinstance(figure, hep_fig.Figure) and figure.kind == "yields-report" and len(figure) == 1
    assert figure.to_svg() != hep_fig.yields_report(CURRENT, yaw=60, pitch=40, return_figure=True).to_svg()
    for name, start in (("a.png", b"\x89PNG"), ("a.pdf", b"%PDF"), ("a.svg", b"<svg")):
        assert hep_fig.yields_report(CURRENT, out=tmp_path / name, dpi=60) == [str(tmp_path / name)]
        assert (tmp_path / name).read_bytes().startswith(start)
    with pytest.raises(ValueError, match="one run"):
        hep_fig.yields_report([CURRENT, TIGHT], return_figure=True)


def test_only_one_kind_of_result() -> None:
    with pytest.raises(ValueError, match="choose one of out, return_html and return_figure"):
        hep_fig.yields_report(CURRENT, out="page.html", return_html=True)


# ---------------------------------------------------------------- command line


def test_the_command_writes_a_page(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capfd: pytest.CaptureFixture[str]) -> None:
    monkeypatch.chdir(tmp_path)
    assert hep_fig.cli(["yields-report", f"Loose={CURRENT}", str(TIGHT)]) == 0
    assert "yields_report.html" in capfd.readouterr().out
    page = Path("yields_report.html").read_text(encoding="utf-8")
    assert [run["label"] for run in metadata(page)["runs"]] == ["Loose", "Tight ID"]


@pytest.mark.parametrize(
    ("args", "answers"),
    [
        ([], ["run"]),
        (["no/such/folder"], ["no/such/folder: no such folder"]),
        ([str(CURRENT / "yields.json")], ["a run is a folder, not a file"]),
        ([str(CURRENT), "--colour", "red"], ["--colour"]),
        ([str(CURRENT), "--theme", "pink"], ["pink", "cms_light, paper, slate"]),
        ([str(CURRENT), "--view", "4d"], ["4d", "table, 3d, 2d"]),
        ([str(CURRENT), "--rows", "mass"], ["mass", "region, flavour, met"]),
        ([str(CURRENT), "--columns", "mass"], ["mass", "region, flavour, met"]),
        ([str(CURRENT), "--show", "region=4ℓ"], ["4ℓ", "2ℓ, 3ℓ"]),
        ([str(CURRENT), "--show", "region"], ["--show"]),
        ([str(CURRENT), "--signal", "slepton_150_21"], ["slepton_150_21", "slepton_150_20"]),
        ([str(CURRENT), "--background", "colour"], ["colour", "process, source"]),
        ([str(CURRENT), "--allow-mismatch", "bins"], ["bins", "eras"]),
        ([str(CURRENT), "--yaw", "north"], ["--yaw", "north"]),
        ([str(CURRENT), "--out", "page.docx"], ["page.docx", ".html"]),
        ([str(CURRENT), "--out", "page.png", "--dpi", "100000"], ["--dpi 100000", "20 to 1200"]),
        ([str(CURRENT), str(CURRENT)], ["Current ID"]),
        ([f"run{i}={CURRENT}" for i in range(10)], ["9"]),
    ],
)
def test_command_errors_say_what_is_possible(
    args: list[str], answers: list[str], tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capfd: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(tmp_path)
    assert hep_fig.cli(["yields-report", *args]) == 1
    error = capfd.readouterr().err
    assert all(answer in error for answer in answers), error
    assert not list(tmp_path.iterdir())


def test_the_old_command_names_the_new_one(capfd: pytest.CaptureFixture[str]) -> None:
    assert hep_fig.cli(["yields3d", str(CURRENT)]) == 1
    assert "yields-report" in capfd.readouterr().err


# ---------------------------------------------------------------- errors in the files


@pytest.mark.parametrize(
    ("change", "answer"),
    [
        (lambda y: y["background"]["bin"].__setitem__(3, 57), 'background.bin[3]: 57 is not a position in "bins" (it has 10 entries)'),
        (lambda y: y["eras"][1].__setitem__("energy_tv", 13), 'unknown key "energy_tv" at eras[1]'),
        (lambda y: y.pop("schema"), "docs/yields_report.md"),
        (lambda y: y["signal"]["value"].__setitem__(0, float("nan")), "signal.value[0]: NaN"),
        (lambda y: [column.append(column[0]) for column in y["signal"].values()], "signal row 205 repeats row 0"),
    ],
)
def test_errors_name_file_and_place(change: Any, answer: str, tmp_path: Path) -> None:
    run = changed_run(tmp_path / "run", change)
    with pytest.raises(ValueError, match=re.escape(answer)) as error:
        hep_fig.yields_report(run, return_html=True)
    assert str(run / "yields.json") in str(error.value)


def test_runs_that_do_not_match_are_refused(tmp_path: Path) -> None:
    other_bins = changed_run(tmp_path / "bins", lambda y: y["bins"][2].update(key="other", at={"region": "2ℓ", "met": [300, 400]}))
    with pytest.raises(ValueError, match="cannot share a page") as error:
        hep_fig.yields_report({"A": CURRENT, "B": other_bins}, hists=False, return_html=True)
    assert 'bins: "B" has 1 bin that "A" lacks (1.9% of its background): other; 1 the other way round' in str(error.value)

    other_era = changed_run(tmp_path / "eras", lambda y: y["eras"][0].update(lumi_fb=3.5))
    with pytest.raises(ValueError, match="--allow-mismatch eras"):
        hep_fig.yields_report({"A": CURRENT, "B": other_era}, return_html=True)
    page = hep_fig.yields_report({"A": CURRENT, "B": other_era}, allow_mismatch="eras", return_html=True)
    assert [run["eras"][0]["lumi_fb"] for run in metadata(page)["runs"]] == [41.5, 3.5]


# ---------------------------------------------------------------- every number on a page


Cells = dict[tuple[int, ...], tuple[int, float, float]]  # position in the lists -> raw, value, error


def random_runs(seed: int, without: str) -> list[dict[str, Any]]:
    """The files of three runs that may share a page, full of what is hard to pack: negative, zero, tiny and huge yields, single
    events, empty cells, open ranges, and signals, histograms and limits that differ from run to run."""
    rng = random.Random(seed)
    lists = {
        "eras": [
            {"key": f"era{i}", "label": f"Era {i}", "lumi_fb": round(rng.uniform(1, 90), 2), "energy_tev": 13 if i % 2 else 13.6}
            for i in range(rng.randint(1, 4))
        ],
        "bins": [
            {
                "key": f"bin{i}",
                "control": i % 7 == 6,
                "object": "eμ"[i % 2],
                "at": {"region": "ab"[i % 2], "R": [round(0.1 * i, 1), None if i % 5 == 4 else 9]},
            }
            for i in range(rng.randint(3, 20))
        ],
        "processes": [{"key": f"process{i}", "label": f"Process\n{i}", "color": f"#0000{i}{i}"} for i in range(rng.randint(1, 4))],
        "sources": [{"key": "prompt", "label": "Prompt"}, {"key": "fake", "fake": True}],
    }
    signals = [{"key": f"point{i}", "model": "plane", "x": 100 + 25 * (i // 4), "y": 1 + 5 * (i % 4)} for i in range(rng.randint(2, 20))]
    signals.append({"key": "without a place", "model": "constructor"})
    edges = {"few": [0, 1, 2.5, 7], "many": [round(0.1 * i, 1) for i in range(rng.randint(20, 200))]}

    def numbers() -> tuple[int, float, float]:
        raw = rng.choice([1, 2, rng.randint(3, 300), rng.randint(10**5, 10**7)])
        value = rng.choice([1] * 17 + [-1, 0, 1e-20]) * raw * rng.lognormvariate(-3, 1)
        return raw, value, abs(value) / raw**0.5 * (rng.uniform(1, 1.5) if raw > 1 else 1)

    def filled(*sizes: int) -> Cells:
        return {cell: numbers() for cell in itertools.product(*map(range, sizes)) if rng.random() < 0.6}

    def varied(cells: Cells) -> Cells:
        return {cell: numbers() if rng.random() < 0.2 else old for cell, old in cells.items() if rng.random() < 0.95}

    def histogram(variable: str, names: str, cells: Any) -> dict[str, list[Any]]:
        """Some slots for every cell. The same cell looks the same in every run, which the page makes use of."""
        rows = []
        for cell in cells:
            own = random.Random(f"{seed} {variable} {cell}")
            slots = [slot for slot in range(len(edges[variable]) + 1) if own.random() < 0.4]
            rows += [(*cell, slot, own.choice([1] * 9 + [-1]) * own.expovariate(1)) for slot in slots]
        return columns(names, rows)

    def run(label: str, signals: list[dict[str, Any]], background: Cells, signal: Cells) -> dict[str, Any]:
        own = {**lists, "signals": signals}
        places = [(s["x"], s["y"]) for s in signals if "x" in s]
        files = {
            "yields": {
                "label": label,
                **own,
                # A line break in a title, and a key that every object of JavaScript knows.
                "models": [
                    {
                        "key": "plane",
                        "label": "Plane",
                        "color": "#0072B2",
                        "x_title": "mass of\nthe parent [GeV]",
                        "y_title": "Δm [GeV]",
                        "x_range": [0, 900],
                        "y_range": [0, 60],
                    },
                    {"key": "constructor"},
                ],
                "dimensions": [{"key": "region", "label": "Region"}, {"key": "R", "short": "r", "unit": "GeV"}],
                "control_label": "sidebands",
                "background": columns("era bin process source raw value error", [(*cell, *n) for cell, n in background.items()]),
                "signal": columns("era bin signal raw value error", [(*cell, *n) for cell, n in signal.items()]),
            },
            "hists": {
                **{name: [entry["key"] for entry in entries] for name, entries in own.items()},
                "variables": [
                    {
                        "key": key,
                        "edges": edges[key],
                        "background": histogram(key, "era bin process source slot value", background),
                        "signal": histogram(key, "bin signal slot value", sorted({cell[1:] for cell in signal})),
                    }
                    for key in edges
                ],
            },
            # The last three points have no signal.
            "limits": {"points": {"plane": [[x, y, round(rng.lognormvariate(0, 1), 4)] for x, y in [*places, (50, 1), (50, 6), (75, 1)]]}},
        }
        for part in without.split():
            leave_out(files, part)
        return files

    eras, bins, processes = (len(lists[name]) for name in ("eras", "bins", "processes"))
    background, signal = filled(eras, bins, processes, 1 if "sources" in without else 2), filled(eras, bins, len(signals))
    first = run("first", signals, background, signal)
    second = run("second", signals, varied(background), varied(signal))
    # The third run lacks the first signal and has one of its own.
    moved = {(era, b, s - 1): n for (era, b, s), n in varied(signal).items() if s > 0}
    own_signal = {"key": "own", "model": "plane", "x": 999, "y": 1}
    third = run("third", [*signals[1:], own_signal], varied(background), {**moved, (0, 0, len(signals) - 1): numbers()})
    if seed % 2:
        third = {"yields": third["yields"]}
    return [first, second, third]


def columns(names: str, rows: list[tuple[Any, ...]]) -> dict[str, list[Any]]:
    return {name: [row[i] for row in rows] for i, name in enumerate(names.split())}


def leave_out(files: dict[str, Any], part: str) -> None:
    """Take "raw", "error", "sources" or "signals" out of all files of a run."""
    yields, hists = files["yields"], files["hists"]
    for table in (yields["background"], yields.get("signal", {}), *(variable["background"] for variable in hists["variables"])):
        table.pop("source" if part == "sources" else part, None)
    if part == "sources":
        del yields["sources"], hists["sources"]
    if part == "signals":
        del yields["models"], yields["signals"], yields["signal"], hists["signals"], files["limits"]
        for variable in hists["variables"]:
            del variable["signal"]


@needs_node
@pytest.mark.parametrize("runs", [[CURRENT], [CURRENT, TIGHT], [TIGHT, CURRENT]], ids=["one", "two", "reversed"])
def test_every_number_of_the_example_runs(runs: list[Path], tmp_path: Path) -> None:
    page = tmp_path / "page.html"
    hep_fig.yields_report(runs, out=page)
    assert problems(page, *runs) == ""


@needs_node
@pytest.mark.parametrize("without", ["", "raw", "error", "raw error", "sources", "signals", "sources signals"])
@pytest.mark.parametrize("seed", [1, 2, 3])
def test_every_number_of_random_runs(seed: int, without: str, tmp_path: Path) -> None:
    runs = [write_run(tmp_path / str(i), files, pack=i == 1) for i, files in enumerate(random_runs(seed, without))]
    page = tmp_path / "page.html"
    hep_fig.yields_report(runs, out=page)
    assert problems(page, *runs) == ""


@needs_node
@pytest.mark.parametrize(("part", "message"), [("a", "ΣS: damaged data"), ("bv", "The distributions of this run are damaged")])
def test_a_page_says_that_a_part_of_its_data_is_missing(part: str, message: str, tmp_path: Path) -> None:
    html = hep_fig.yields_report(CURRENT, return_html=True)
    page = tmp_path / "page.html"
    page.write_text(html.replace(f'"{part}":', '"lost":'), encoding="utf-8")
    assert message in answer("check_viewer.js", page, CURRENT)


@needs_node
def test_reference_contours_are_drawn_for_one_run(tmp_path: Path, capfd: pytest.CaptureFixture[str]) -> None:
    published = {"label": "Published", "points": {"slepton": [[100, 10, 0.5], [150, 40, 1.0], [200, 10, 1.5]]}}
    run = changed_run(tmp_path / "run", lambda limits: limits.update(references=[published]), "limits")
    for runs, labels, note in (([run], ["Published"], False), ([run, TIGHT], [], True)):
        page = tmp_path / "page.html"
        hep_fig.yields_report(runs, out=page)
        assert [line["label"] for line in metadata(page.read_text(encoding="utf-8"))["runs"][0]["references"]] == labels
        assert ("reference contours are only drawn on pages with one run" in capfd.readouterr().err) == note
        assert problems(page, *runs) == ""


@needs_node
@pytest.mark.parametrize(
    ("answer", "file", "change"),
    [
        ("background yield, total", "yields", lambda y: y["background"]["value"].__setitem__(5, y["background"]["value"][5] + 0.01)),
        ("signal events, ", "yields", lambda y: y["signal"]["raw"].__setitem__(5, y["signal"]["raw"][5] + 1)),
        ("signal yield, ", "yields", lambda y: y["signal"]["value"].__setitem__(5, y["signal"]["value"][5] * 1.002)),
        ("signal histogram, pt", "hists", lambda h: h["variables"][0]["signal"]["slot"].__setitem__(0, 0)),
        ("variables: ", "hists", lambda h: h["variables"][0]["lines"][0].update(x=11)),
        ("limit, wino", "limits", lambda limits: limits["points"]["wino"][3].__setitem__(2, 9)),
        ("process 1, label", "yields", lambda y: y["processes"][1].update(label="Z+jets")),
        ("fake sources", "yields", lambda y: y["sources"][0].update(fake=True)),
    ],
)
def test_the_check_notices_what_differs(answer: str, file: str, change: Any, tmp_path: Path) -> None:
    page = tmp_path / "page.html"
    hep_fig.yields_report(CURRENT, out=page)
    assert answer in problems(page, changed_run(tmp_path / "changed", change, file))


# ---------------------------------------------------------------- docs/yields_report.md


def blocks(language: str) -> list[str]:
    return re.findall(rf"```{language}\n(.*?)```", GUIDE, re.DOTALL)


def test_the_small_files_in_the_guide_are_a_run(tmp_path: Path) -> None:
    for block in blocks("json"):
        name = next(name for name, schema in SCHEMAS.items() if schema == json.loads(block)["schema"])
        (tmp_path / f"{name}.json").write_text(block, encoding="utf-8")
    (run,) = metadata(hep_fig.yields_report(tmp_path, return_html=True))["runs"]
    assert run["hists"] and run["limits"]["slepton"]["lines"]


def test_the_guide_works_as_written(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    pytest.importorskip("numpy", reason="the examples in docs/yields_report.md need NumPy")
    monkeypatch.chdir(tmp_path)
    shutil.copytree(CURRENT, "runs/loose")
    shutil.copytree(TIGHT, "runs/tight")
    from_arrays, _, distributions, call = blocks("python")
    names: dict[str, Any] = {}
    for block in (from_arrays, distributions, call):
        exec(block, names)  # pylint: disable=exec-used
    assert Path("first.html").exists() and Path("compare.html").exists() and isinstance(names["figure"], hep_fig.Figure)
    run = json.loads(Path("runs/first/yields.json").read_text(encoding="utf-8"))
    assert sum(run["background"]["raw"]) == 5000 and sum(run["background"]["value"]) == pytest.approx(850)
    for line in "".join(blocks("bash")).splitlines():
        command = shlex.split(line.replace("docs/", f"{ROOT}/docs/"), comments=True)
        assert command[0] == "hep-fig" and hep_fig.cli(command[1:]) == 0, line


def test_the_guide_gives_the_same_table_with_pandas(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    np = pytest.importorskip("numpy", reason="the examples in docs/yields_report.md need NumPy")
    pd = pytest.importorskip("pandas", reason="the second example in docs/yields_report.md needs pandas")
    monkeypatch.chdir(tmp_path)
    from_arrays, from_pandas, *_ = blocks("python")
    names: dict[str, Any] = {}
    exec(from_arrays, names)  # pylint: disable=exec-used
    yields, events = names["yields"], names["background"]
    tables = [yields["background"]]
    lists = {"era": "eras", "bin": "bins", "process": "processes"}
    keys = {column: np.array([entry["key"] for entry in yields[name]])[events[column]] for column, name in lists.items()}
    names["df"] = pd.DataFrame({**keys, "weight": events["weight"]})
    exec(from_pandas, names)  # pylint: disable=exec-used
    tables.append(json.loads(json.dumps(names["yields"]["background"])))
    arrays, pandas = (sorted(zip(*(table[column] for column in ("era", "bin", "process", "raw", "value", "error")))) for table in tables)
    assert len(arrays) == len(pandas) and all(a == pytest.approx(b) for a, b in zip(arrays, pandas))
