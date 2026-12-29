"""Hostile-input validation tests for the Python API: must render cleanly or raise ValueError/TypeError."""

from __future__ import annotations

import inspect
import itertools
import json
import math
import random
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Callable

import pytest

import hep_fig
from hep_fig import Figure, compute_significance, garwood_errors, presets

NAN, INF = math.nan, math.inf


def _layers(fig: Figure, panel: int = 0) -> list[dict[str, Any]]:
    return fig.to_dict()["panels"][panel]["layers"]


def _layer(fig: Figure, kind: str, panel: int = 0) -> dict[str, Any]:
    return next(layer for layer in _layers(fig, panel) if layer["kind"] == kind)


def _counts(data: Any = (5, 6), **data_kwargs: Any) -> Figure:
    """Build a minimal 2-bin figure containing a histogram model and data points."""
    fig = Figure()
    fig.main.add_hist([4.0, 5.0]).add_data(data, **data_kwargs)
    return fig


# ---- Mismatched array lengths ----


@pytest.mark.parametrize(
    ("add", "message"),
    [
        (lambda p: p.add_bars([1, 2, 3], edges=[0, 1]), r"edges must have length 4 for 3 bins \(got 2\)"),
        (lambda p: p.add_bars([1, 2, 3], x=[0, 1]), r"bar x length \(2\) != values length \(3\)"),
        (lambda p: p.add_band([1, 2, 3], [0, 1], [1, 2, 3]), r"band y_lo length \(2\) != x length \(3\)"),
        (lambda p: p.add_band(y=[1, 2], x_lo=[0, 1], x_hi=[1]), r"band x_hi length \(1\) != y length \(2\)"),
        (lambda p: p.add_curve([1, 2], [1]), "equal length"),
        (lambda p: p.add_error_rows([1, 2], y_positions=[1]), r"y_positions length \(1\)"),
        (lambda p: p.add_error_rows([1, 2], stat_lo=[1]), r"stat_lo length \(1\)"),
        (lambda p: p.add_data([1, 2], x=[1]), r"x length \(1\)"),
        (lambda p: p.add_data([1, 2], x=[1, 2], x_err=[1]), r"x_err length \(1\)"),
        (lambda p: p.add_data([1, 2], syst_lo=[1], syst_hi=[1]), r"syst_lo length \(1\)"),
        (lambda p: p.add_data([1, 2], edges=[0, 1]), "edges must have length 3"),
        (lambda p: p.add_hist([1, 2], edges=[0, 1]), "edges must have length 3"),
        (lambda p: p.add_stack({"a": [1, 2], "b": [1]}), "stack series 'b' has 1 bins, expected 2"),
        (lambda p: p.add_stack({"a": [1, 2]}).set_uncertainty([1, 2, 3]), "expected 2, got"),
        (lambda p: p.add_heatmap([[1, 2], [3]]), "rows of equal length"),
        (lambda p: p.add_heatmap(scatter=[[1, 2], [2, 3]]), "scatter needs 3 numbers per point"),
        (lambda p: p.add_contours([1.0], values=[[1, 2, 3], [3]]), "rows of equal length"),
        (lambda p: p.set_x_axis(range=[1, 2, 3]), "exactly 2 numbers"),
    ],
)
def test_arrays_of_unequal_length(add: Callable[[Any], Any], message: str) -> None:
    fig = Figure()
    panel = fig.main
    with pytest.raises(ValueError, match=message):
        add(panel)


@pytest.mark.parametrize("kind", ["ratio", "significance", "pull"])
@pytest.mark.parametrize(
    "kwargs",
    [
        {"x": [1]},
        {"x": [1, 2, 3]},
        {"edges": [0, 1]},
        {"data": [1]},
        {"model": [1, 2, 3]},
        {"model_err": [1]},
        {"data": [5], "model": [5], "edges": [0, 1, 2]},
    ],
)
def test_pads_refuse_other_binning(kind: str, kwargs: dict[str, Any]) -> None:
    fig = _counts()
    before = fig.to_json()
    with pytest.raises(ValueError):
        getattr(fig, f"add_{kind}_pad")(**kwargs)
    assert fig.to_json() == before, "a pad that failed must not stay in the figure"


def test_uncertainty_of_another_binning_is_not_used() -> None:
    fig = Figure()
    fig.main.add_stack({"a": [4, 6]}).set_uncertainty([1.0, 2.0])
    with pytest.raises(ValueError, match="model_err"):
        fig.add_ratio_pad(data=[11], model=[10], edges=[0, 2])
    fig.add_ratio_pad(data=[11], model=[10], model_err=[2.5], edges=[0, 2])
    assert _layer(fig, "hist", 1)["errors_lo"] == [0.25]


@pytest.mark.parametrize("side", ["errors_lo", "errors_hi"])
def test_errors_with_one_side_only(side: str) -> None:
    """When only one error side is supplied, mirror it to both sides for pad calculations to match the engine."""
    fig = _counts(**{side: [1.0, 2.0]})
    fig.add_ratio_pad()
    ratio = _layer(fig, "data", 1)
    assert ratio["errors_lo"] == ratio["errors_hi"] == [1.0 / 4.0, 2.0 / 5.0]
    fig.render()


# ---- Non-numeric and wrong-dimensionality inputs ----


@pytest.mark.parametrize("values", [{0: 5.0, 1: 6.0}, {"a": 1}, 5, 5.0, None, "12", b"12", object(), [[1, 2]], [None]])
def test_values_that_are_no_list_of_numbers(values: Any) -> None:
    panel = Figure().main
    with pytest.raises(TypeError):
        panel.add_hist(values)
    with pytest.raises(TypeError):
        panel.add_data(values)


@pytest.mark.parametrize("contour", [5, [1, 2, 3], [[1]], [[[1]], [[2]]], {"x": [1]}, "ab", zip([1], [2]), [{"a": 1}]])
def test_contours_that_are_no_lines(contour: Any) -> None:
    with pytest.raises((TypeError, ValueError)):
        Figure().main.add_contour_pair("CMS", obs=contour)


def test_lines_with_gaps() -> None:
    fig = Figure()
    fig.main.add_contour_pair("CMS", obs=([1, 2, NAN, 4, 5, INF, 7], [1, 2, 3, 4, 5, 6, 7]))
    segments = next(layer["segments"] for layer in _layers(fig) if "segments" in layer)
    assert segments == [[[1.0, 1.0], [2.0, 2.0]], [[4.0, 4.0], [5.0, 5.0]]]
    fig.render()


def test_one_shot_iterators_are_read_once() -> None:
    def once(*values: Any) -> Any:
        return (value for value in values)

    lists, iterators = Figure(), Figure()
    for fig, make in ((lists, lambda *v: list(v)), (iterators, once)):
        fig.main.add_stack({"a": make(1, 2)}, edges=make(0, 1, 2)).set_uncertainty(make(0.1, 0.2))
        fig.main.add_data(make(1, 2), edges=make(0, 1, 2)).set_x_categories(make("a", "b"))
        fig.add_ratio_pad(edges=make(0, 1, 2))
        fig.add_significance_pad(edges=make(0, 1, 2))
        fig.add_pull_pad(x=make(0.5, 1.5))
    assert iterators.to_json() == lists.to_json()

    summary = presets.sr_summary(
        categories=once("a", "b"), backgrounds={"s": [1, 2]}, data=[1, 2], dividers=once(1.0)
    )
    assert all(any(layer["kind"] == "vline" for layer in panel["layers"]) for panel in summary.to_dict()["panels"])


def test_x_axis_categories() -> None:
    fig = Figure()
    fig.main.add_hist([1, 2]).set_x_axis(categories=["a", "b"])
    axis = fig.to_dict()["panels"][0]["x_axis"]
    assert axis["categories"] == ["a", "b"]
    fig.render()


# ---- Empty, extreme, and non-finite numbers ----


@pytest.mark.parametrize("bad", [NAN, INF, -INF])
def test_undefined_numbers_do_not_reach_the_figure(bad: float) -> None:
    fig = Figure()
    fig.main.add_hist([1.0, bad])
    for draw in (
        fig.to_json,
        fig.render,
        lambda: hep_fig.hist({"edges": [0, 1, 2], "values": [1, bad]}),
        lambda: hep_fig.hist2d({"x_edges": [0, 1], "y_edges": [0, 1], "values": [[bad]]}),
        lambda: presets.ku.points({"x": [bad]}),
    ):
        with pytest.raises(ValueError, match="not JSON compliant"):
            draw()


def test_undefined_cells_and_bins_are_left_out() -> None:
    fig = Figure()
    fig.main.add_heatmap([[1.0, NAN], [INF, None]])
    assert _layer(fig, "heatmap")["values"] == [[1.0, None], [None, None]]
    fig.render()

    fig = Figure()
    fig.main.add_hist([4.0, 0.0, -1.0], edges=[0, 1, 2, 3]).add_data([4, 5, 6], edges=[0, 1, 2, 3])
    fig.add_ratio_pad()
    fig.add_significance_pad()
    fig.add_pull_pad()
    assert "NaN" not in fig.to_json() and "Infinity" not in fig.to_json()
    fig.render()


def test_empty_input() -> None:
    fig = Figure()
    fig.main.add_hist([]).add_data([]).add_curve([], []).add_bars([]).add_contour_pair("CMS", obs=[])
    fig.render()
    with pytest.raises(ValueError):
        Figure().main.add_stack({})
    with pytest.raises(ValueError):
        presets.sr_summary(categories=[], backgrounds={"a": []})
    with pytest.raises(ValueError):
        hep_fig.hist({"edges": [0], "values": []})


@pytest.mark.parametrize("log", [False, True])
def test_cut_arrow_starts_on_its_line(log: bool) -> None:
    """Without explicit bins or x_range, place the cut arrow using the engine's auto-inferred point range."""
    fig = Figure()
    fig.main.set_x_axis(log=log).add_curve([1.0, 10.0], [3.0, 4.0]).add_cut_arrow(2.0)
    drawn = fig.to_svg()
    start = _layer(fig, "arrow")["x1"]
    margin = 0.04 if log else 0.05
    inside = math.log10(2.0) if log else (2.0 - 1.0) / 9.0
    assert start == pytest.approx((inside + margin) / (1.0 + 2.0 * margin))
    assert "<svg" in drawn


@pytest.mark.parametrize(
    "setup",
    [
        lambda p: p,
        lambda p: p.set_x_axis(log=True),
        lambda p: p.set_x_axis(range=(2, 2)),
        lambda p: p.set_x_axis(range=(5, 0)),
        lambda p: p.set_x_axis(range=(-1, 5), log=True),
        lambda p: p.add_curve([3], [3]),
        lambda p: p.add_curve([-1, 0], [3, 4]).set_x_axis(log=True),
        lambda p: p.add_annotation("note", 1, 2),
    ],
)
@pytest.mark.parametrize("x", [-2.0, 0.0, 1e300])
def test_cut_arrow_on_odd_axes(setup: Callable[[Any], Any], x: float) -> None:
    fig = Figure()
    setup(fig.main)
    fig.main.add_cut_arrow(x)
    arrow = _layer(fig, "arrow")
    assert all(math.isfinite(arrow[key]) for key in ("x1", "x2", "y1", "y2"))


# ---- Statistics ----


def test_garwood_errors_of_huge_counts() -> None:
    start = time.perf_counter()
    for n in (9.9e7, 1e8, 1.01e8, 1e9, 1e12, 1e18, 1e300):
        lo, hi = garwood_errors(n)
        assert lo == pytest.approx(math.sqrt(n), rel=2e-4)
        assert hi == pytest.approx(math.sqrt(n), rel=2e-4)
    assert time.perf_counter() - start < 20.0
    for n in (NAN, INF, -INF, -1.0):
        assert garwood_errors(n) == (0.0, 0.0)
    assert garwood_errors(0)[0] == 0.0
    assert garwood_errors(0)[1] == pytest.approx(1.8410216450100005)


@pytest.mark.parametrize("bkg", [1e6, 9e7, 1e9, 1e12])
@pytest.mark.parametrize("sigmas", [-3.0, 3.0])
def test_significance_of_huge_counts(bkg: float, sigmas: float) -> None:
    root = math.sqrt(bkg)
    for method in ("cousins_highland", "asymptotic", "pull"):
        exact = compute_significance(bkg + sigmas * root, bkg, method=method)
        assert exact == pytest.approx(sigmas, rel=0.01)
        with_error = compute_significance(bkg + sigmas * root, bkg, root, method=method)
        assert with_error == pytest.approx(sigmas / math.sqrt(2.0), rel=0.01)


@pytest.mark.parametrize("method", ["cousins_highland", "asymptotic", "pull"])
def test_significance_has_the_sign_of_the_excess(method: str) -> None:
    numbers = (NAN, INF, -INF, -1.0, 0.0, 0.5, 3.0, 1e4, 1e9, 1e12)
    for obs, bkg, err in itertools.product(numbers, (*numbers, 1e-9, 1e-100), (*numbers, 1e-9, 1e-100)):
        z = compute_significance(obs, bkg, err, method=method)
        assert math.isfinite(z), (obs, bkg, err)
        assert z * (obs - bkg) >= 0.0 or not math.isfinite(obs - bkg), (obs, bkg, err, z)


# ---- Histogram objects ----


class _Axis:
    def __init__(self, edges: list[float], label: str = "") -> None:
        self._edges, self.label = edges, label

    def edges(self) -> list[float]:
        return self._edges


class _Histogram:
    """Minimal duck-typed UHI PlottableHistogram stub."""

    def __init__(self, values: Any, *edges: list[float], variances: Any = None) -> None:
        self.axes = [_Axis(e, "p_T") for e in edges]
        self._values, self._variances = values, variances

    def values(self) -> Any:
        return self._values

    def variances(self) -> Any:
        return self._variances


@pytest.fixture
def specs(monkeypatch: pytest.MonkeyPatch) -> list[dict[str, Any]]:
    """Capture spec dicts dispatched to the native engine without rendering."""
    seen: list[dict[str, Any]] = []
    monkeypatch.setattr(hep_fig, "render_json", lambda kind, text: seen.append(json.loads(text)))
    return seen


def test_histogram_that_does_not_fit_its_edges() -> None:
    with pytest.raises(ValueError):
        hep_fig.hist(_Histogram([1, 2, 3], [0, 1]))
    for values in ([[1, 2]], [[1], [2]], [[1, 2], [3]], [], [[], []]):
        with pytest.raises(ValueError):
            hep_fig.hist2d(_Histogram(values, [0, 1, 2], [0, 1, 2]))


def test_histogram_with_another_dimension() -> None:
    with pytest.raises(ValueError, match="expects a 1D histogram"):
        hep_fig.hist(_Histogram([[1]], [0, 1], [0, 1]))
    with pytest.raises(ValueError, match="expects a 2D histogram"):
        hep_fig.hist2d(_Histogram([1], [0, 1]))


def test_histogram_orientation_and_errors(specs: list[dict[str, Any]]) -> None:
    hep_fig.hist2d(_Histogram([[1, 2, 3], [4, 5, 6]], [0, 1, 2], [0, 1, 2, 3]))
    assert specs[-1]["values"] == [[1, 4], [2, 5], [3, 6]]
    hep_fig.hist(_Histogram([1, 2], [0, 1, 2], variances=[4, -1]))
    assert specs[-1]["errors"] == [2.0, 0.0]
    hep_fig.hist(_Histogram([1, 2], [0, 1, 2], variances=[0, 0]))
    assert "errors" not in specs[-1]


@pytest.mark.parametrize("junk", [5, [1, 2, 3], ([1, 2], [0, 1]), ([], [0]), (1, 2), object(), [object()], {1, 2}])
def test_objects_that_are_no_histogram(junk: Any) -> None:
    with pytest.raises((TypeError, ValueError)):
        hep_fig.hist(junk)
    with pytest.raises((TypeError, ValueError)):
        hep_fig.hist2d(junk)


def test_numpy_arrays_of_any_type() -> None:
    np = pytest.importorskip("numpy")

    def spec(values: Any) -> str:
        fig = Figure()
        fig.main.add_hist(values).add_data(values)
        fig.add_ratio_pad()
        return fig.to_json()

    expected = spec([1.0, 0.0, 1.0])
    for dtype in (bool, np.int8, np.uint64, np.float16, np.float32, np.longdouble, object):
        assert spec(np.array([1, 0, 1], dtype=dtype)) == expected
    assert spec(np.array([1, 9, 0, 9, 1])[::2]) == expected
    assert spec(np.ma.array([1.0, 0.0, 1.0], mask=False)) == expected

    for bad in (
        np.array(3.0),
        np.array([[1, 2]]),
        np.ma.array([1.0, 2.0], mask=[False, True]),
        np.array([1, None], dtype=object),
        np.array([1 + 2j]),
    ):
        with pytest.raises(TypeError):
            spec(bad)
    with pytest.raises(ValueError):
        spec(np.array(["a", "b"]))
    empty = Figure()
    empty.main.add_hist(np.zeros(0)).add_heatmap(np.zeros((0, 3)))
    empty.to_json()


def test_single_precision_count_is_computed_in_double_precision() -> None:
    np = pytest.importorskip("numpy")
    assert garwood_errors(np.float32(7.0)) == garwood_errors(7.0)


def test_pandas_input() -> None:
    pd = pytest.importorskip("pandas")
    fig = Figure()
    fig.main.add_hist(pd.Series([1.0, 2.0], index=[7, 3]))
    assert _layer(fig, "hist")["values"] == [1.0, 2.0]
    for table in (pd.DataFrame({0: [5.0, 6.0], 1: [7.0, 8.0]}), pd.DataFrame({"a": [1.0]})):
        with pytest.raises(TypeError, match="1D sequence of numbers"):
            fig.main.add_hist(table)


def test_boost_histograms(specs: list[dict[str, Any]]) -> None:
    bh = pytest.importorskip("boost_histogram")
    weighted = bh.Histogram(bh.axis.Variable([0, 1, 5]), storage=bh.storage.Weight())
    weighted.fill([0.5, 0.6, 3, 99, -4], weight=[1, 2, -4, 5, 6])
    hep_fig.hist(weighted)
    assert specs[-1]["values"] == [3.0, -4.0]
    assert specs[-1]["errors"] == [pytest.approx(math.sqrt(5.0)), 4.0]

    words = bh.Histogram(bh.axis.StrCategory(["a", "b"]))
    words.fill(["a", "a", "b"])
    hep_fig.hist(words)
    assert specs[-1]["values"] == [2.0, 1.0]

    plane = bh.Histogram(bh.axis.Regular(2, 0, 2), bh.axis.Regular(3, 0, 3))
    plane.fill([0.5, 1.5, 1.5], [0.5, 2.5, 2.5])
    hep_fig.hist2d(plane)
    assert specs[-1]["values"] == [[1, 0], [0, 0], [0, 2]]


def test_boost_histogram_without_bins() -> None:
    bh = pytest.importorskip("boost_histogram")
    with pytest.raises(ValueError):
        hep_fig.hist(bh.Histogram(bh.axis.StrCategory([], growth=True)))


# ---- Size ----


def test_long_input() -> None:
    n = 100_000
    start = time.perf_counter()
    fig = Figure()
    fig.main.add_curve(range(n), range(n)).add_hist(range(n))
    fig.render()
    assert len(_layer(fig, "hist")["edges"]) == n + 1
    assert time.perf_counter() - start < 60.0


# ---- Rollback on failed calls ----


@pytest.mark.parametrize(
    "call",
    [
        lambda f: f.panel(x_range=(1, 2, 3)),
        lambda f: f.grid(0, 2),
        lambda f: f.grid("a", 1),
        lambda f: f.inset([0, 1, 2]),
        lambda f: f.set_layout("grid", rows="x"),
        lambda f: f.main.add_stack({"a": [1, 2], "b": ["x", 2]}),
        lambda f: f.main.add_stack([("a", [1, 2]), 5]),
        lambda f: f.main.add_hist([1], edges=["a", "b"]),
        lambda f: f.main.add_cut_arrow(1, direction="up"),
        lambda f: f.main.add_cut_arrow(1, y_frac="top"),
        lambda f: f.main.add_heatmap([[1, "x"]]),
    ],
)
def test_failed_call_leaves_the_figure_alone(call: Callable[[Figure], Any]) -> None:
    fig = _counts()
    before = fig.to_json()
    with pytest.raises((TypeError, ValueError)):
        call(fig)
    assert fig.to_json() == before
    fig.render()


def test_without_the_native_module() -> None:
    """Unbuilt checkouts can still construct Figure specs and raise ImportError when rendering."""
    code = """
import sys
sys.modules["hep_fig._native"] = None
import hep_fig
fig = hep_fig.data_mc(edges=[0, 1, 2], backgrounds={"a": [1, 2]}, data=[1, 2])
assert fig.to_json()
ku = hep_fig.presets.ku
for call in (fig.render, fig.to_svg, lambda: hep_fig.hist({}), lambda: ku.stack("a.root"), lambda: ku.points({}),
             lambda: hep_fig.cli([]), lambda: hep_fig.schema("hist"), hep_fig.RenderedFigure):
    try:
        call()
    except ImportError as error:
        assert "maturin" in str(error)
    else:
        raise AssertionError("no ImportError")
"""
    package = str(Path(hep_fig.__file__).resolve().parents[1])
    done = subprocess.run([sys.executable, "-c", code], cwd=package, capture_output=True, text=True, check=False)
    assert done.returncode == 0, done.stderr


# ---- Random calls ----


def _random_value(rng: random.Random) -> Any:
    number = rng.choice([0, 1, 2, 2.5, -3.0, 1e-300, 1e12, 1e300, NAN, INF, True])
    numbers = [rng.choice([0, 1, 2, 5.5, -3.0, 1e6, NAN]) for _ in range(rng.choice([0, 1, 2, 2, 3, 3]))]
    return rng.choice(
        [
            number,
            numbers,
            tuple(numbers),
            [numbers, numbers],
            {"a": numbers, "b": [1, 2]},
            {"x": numbers, "y": numbers},
            [("a", numbers), {"label": "b", "values": numbers}],
            rng.choice(["red", "#12", "solid", "", "log", "ratio", "$\\frac{", "a" * 500]),
            None,
            rng.choice([True, False]),
            object(),
        ]
    )


def _random_call(rng: random.Random, target: Any) -> None:
    names = [name for name in dir(type(target)) if name.startswith(("add_", "set_", "legend", "sidebar_", "grid"))]
    method = getattr(target, rng.choice(names))
    required, optional = [], []
    for name, parameter in inspect.signature(method).parameters.items():
        (required if parameter.default is parameter.empty else optional).append(name)
    names = required + rng.sample(optional, min(len(optional), rng.choice([0, 0, 1, 2, 4])))
    method(**{name: _random_value(rng) for name in names})


@pytest.mark.parametrize("block", range(10))
def test_random_calls_draw_or_raise(block: int) -> None:
    """Randomized API sequences either raise expected validation errors or leave a renderable Figure."""
    ordinary = (TypeError, ValueError, KeyError, IndexError, AttributeError, OverflowError)
    for seed in range(block * 60, block * 60 + 60):
        rng = random.Random(seed)
        fig = Figure()
        for _ in range(rng.randrange(1, 9)):
            target = rng.choice([fig, fig.main, fig.main, fig.sidebar_right()])
            try:
                _random_call(rng, target)
            except ordinary:
                pass
        try:
            fig.to_svg()
        except ordinary:
            pass
