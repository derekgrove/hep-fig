"""Unit tests for the Style C Hybrid Python API (builder, presets, KU namespace, and stats)."""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

import hep_fig
from hep_fig import (
    Figure,
    Panel,
    RenderedFigure,
    Sidebar,
    StackHandle,
    brazil_plot,
    compute_significance,
    data_mc,
    exclusion_overlay,
    garwood_errors,
    plane2d_plot,
    presets,
    sr_summary,
    syst_breakdown,
)


class _ArrayLike:
    """Zero-dependency NumPy-like 1D/2D array duck type."""

    def __init__(self, data: Any) -> None:
        self._data = data

    def tolist(self) -> Any:
        return self._data


class _ScalarLike:
    """Zero-dependency NumPy-like scalar duck type."""

    def __init__(self, value: float) -> None:
        self._value = value

    def item(self) -> float:
        return self._value


def test_garwood_errors_match_rust_reference_values() -> None:
    cases = [
        (0.0, 0.0, 1.841021645009),
        (1.0, 0.827246220977, 2.299526559116),
        (2.0, 1.291814560181, 2.637859623455),
        (5.0, 2.159691144407, 3.382472652147),
        (10.0, 3.108694439362, 4.266949761009),
        (131.0, 11.430901910684, 12.474672197587),
        (1000.0, 31.617498593435, 32.633323474836),
    ]
    for n, want_lo, want_hi in cases:
        lo, hi = garwood_errors(n)
        assert abs(lo - want_lo) < 1e-8, f"n={n}: lo={lo} vs {want_lo}"
        assert abs(hi - want_hi) < 1e-8, f"n={n}: hi={hi} vs {want_hi}"

    assert garwood_errors(-5.0) == (0.0, 0.0)
    assert garwood_errors(float("nan")) == (0.0, 0.0)


def test_significance_math_excess_deficit_and_methods() -> None:
    # Exact equality gives 0
    assert compute_significance(10.0, 10.0, 1.0) == 0.0
    assert compute_significance(5.0, 0.0, 1.0) == 0.0

    # Excess > 0, Deficit < 0 across all 3 methods
    for method in ("cousins_highland", "asymptotic", "pull"):
        z_hi = compute_significance(25.0, 10.0, 1.5, method=method)
        z_lo = compute_significance(2.0, 10.0, 1.5, method=method)
        assert z_hi > 2.0, f"{method}: expected strong positive significance, got {z_hi}"
        assert z_lo < -2.0, f"{method}: expected strong negative significance, got {z_lo}"

    # Zero count over significant background gives negative significance (never NaN/Inf)
    z_zero = compute_significance(0.0, 5.0, 0.5, method="cousins_highland")
    assert math.isfinite(z_zero) and z_zero < -2.0

    # Larger background uncertainty reduces |Z|
    z_small_err = compute_significance(25.0, 10.0, 0.5)
    z_large_err = compute_significance(25.0, 10.0, 5.0)
    assert z_small_err > z_large_err > 0.0

    # Zero background uncertainty matches exact Poisson tail
    z_pois = compute_significance(20.0, 10.0, 0.0, method="cousins_highland")
    assert 2.5 < z_pois < 3.5


def test_fluent_builder_data_mc_and_auto_ratio_significance_pads(tmp_path: Path) -> None:
    edges = _ArrayLike([200, 250, 300, 350, 400])
    zvv = _ArrayLike([40.0, 20.0, 8.0, 2.0])
    wjets = _ArrayLike([10.0, 5.0, 2.0, 0.0])
    bkg_elo = _ArrayLike([5.0, 3.0, 1.5, 0.4])
    bkg_ehi = _ArrayLike([6.0, 3.5, 2.0, 0.5])
    sig = _ArrayLike([3.0, 8.0, 12.0, 5.0])
    obs = _ArrayLike([52.0, 23.0, 14.0, 0.0])  # includes N=0 bin!

    fig = Figure(experiment="cms", status="Preliminary", lumi="137 fb^{-1} (13 TeV)")
    assert isinstance(fig, Figure)
    assert fig.kind == "figure" and len(fig) == 1

    p = fig.panel(
        x_title="p_{T}^{miss} [GeV]",
        y_title="Events / bin",
        edges=edges,
        log_y=True,
        y_range=(0.05, 5e4),
    )
    assert isinstance(p, Panel)
    handle = p.add_stack([("Z(#nu#bar{#nu})+jets", zvv, "#5790FC"), ("W+jets", wjets, "#F89C20")])
    assert isinstance(handle, StackHandle)
    assert handle.set_uncertainty(bkg_elo, bkg_ehi, hatch="/", label="SM unc.") is handle

    p.add_signal("TChiWZ (600, 1)", sig, color="#D62728", style="dashed")
    p.add_data(obs, label="Data", error_mode="garwood")
    p.add_cut_arrow(x=_ScalarLike(300.0), direction="right", color="#E91E63", label="SR")
    p.legend(pos="top-right", ncols=2)

    ratio_pad = fig.add_ratio_pad(y_title="Data / Pred.", y_range=(0.0, 2.5), offscale_arrows=True)
    sig_pad = fig.add_significance_pad(y_title="Significance", y_range=(-3.0, 3.0))
    assert len(fig.panels) == 3
    assert fig.main is p
    assert ratio_pad is fig.panels[1]
    assert sig_pad is fig.panels[2]

    spec = fig.to_dict()
    assert spec["experiment"] == "cms"
    assert spec["status"] == "Preliminary"
    assert spec["lumi_label"] == "137 fb^{-1} (13 TeV)"
    assert spec["layout"]["kind"] == "stack_v"
    assert spec["layout"]["shared_x"] is True
    assert spec["layout"]["heights"] == [3.0, 1.0, 1.0]
    assert len(spec["panels"]) == 3

    # Panel 0 layers: hist_stack, signal hist, data, vline, resolved axes arrow
    p0 = spec["panels"][0]
    assert p0["legend"]["ncol"] == 2
    kinds_p0 = [ly["kind"] for ly in p0["layers"]]
    assert kinds_p0 == ["hist_stack", "hist", "data", "vline", "arrow"]
    assert p0["layers"][2]["offscale_arrows"] is False
    arrow = p0["layers"][-1]
    assert arrow["coords"] == "axes"
    assert abs(arrow["x1"] - 0.5) < 1e-9  # 300 is midpoint of [200, 400]
    assert arrow["x2"] > arrow["x1"]
    assert arrow["text"] == "SR"

    # Panel 1 (ratio): hline + relative uncertainty hist + ratio data preserving N=0 Garwood bar
    p1 = spec["panels"][1]
    assert [ly["kind"] for ly in p1["layers"]] == ["hline", "hist", "data"]
    r_unc = p1["layers"][1]
    assert r_unc["draw"] == "none" and r_unc["error_style"] == "hatch"
    assert abs(r_unc["errors_lo"][0] - 5.0 / 50.0) < 1e-9
    assert abs(r_unc["errors_hi"][0] - 6.0 / 50.0) < 1e-9
    r_data = p1["layers"][2]
    assert abs(r_data["values"][0] - 52.0 / 50.0) < 1e-9
    assert r_data["values"][3] == 0.0
    assert r_data["errors_lo"][3] == 0.0
    assert abs(r_data["errors_hi"][3] - 1.841021645009 / 2.0) < 1e-6
    assert r_data["draw_zero_bars"] is True
    assert r_data["offscale_arrows"] is True

    # Panel 2 (significance): inherited shared x_axis title & valid finite signed bars
    p2 = spec["panels"][2]
    assert p2["x_axis"]["title"] == "p_{T}^{miss} [GeV]"
    sig_bars = p2["layers"][1]
    assert sig_bars["kind"] == "bars"
    assert sig_bars["values"][2] > 0.0  # obs=14 > model=10
    assert sig_bars["values"][3] < 0.0  # obs=0 < model=2

    # Valid RFC-8259 JSON round-trip & file export
    json_path = tmp_path / "spec.json"
    text = fig.to_json(json_path)
    assert json.loads(json_path.read_text(encoding="utf-8")) == spec
    assert Figure.from_json(json_path).to_dict() == spec
    assert Figure.from_json(text).to_dict() == spec


def test_ratio_pad_handles_zero_model_bin_without_nan_or_inf() -> None:
    fig = Figure()
    p = fig.panel(edges=[0, 1, 2, 3])
    p.add_stack({"Bkg": [10.0, 0.0, 5.0]}).set_uncertainty([1.0, 0.0, 0.5])
    p.add_data([12.0, 1.0, 0.0])
    fig.add_ratio_pad()

    raw = fig.to_json()  # allow_nan=False enforced inside to_json()
    spec = json.loads(raw)
    r_data = spec["panels"][1]["layers"][2]
    # Only the 2 valid bins (model > 0) are emitted via x centers
    assert r_data["x"] == [0.5, 2.5]
    assert len(r_data["values"]) == 2
    assert r_data["values"][0] == 1.2
    assert r_data["values"][1] == 0.0
    assert r_data["errors_hi"][1] > 0.3


def test_pull_pad_bars_and_points() -> None:
    fig = Figure()
    p = fig.panel(edges=[0, 10, 20, 30])
    p.add_stack({"SM": [100.0, 50.0, 25.0]}).set_uncertainty([10.0, 5.0, 2.5])
    p.add_data([120.0, 50.0, 15.0])
    fig.add_pull_pad(style="bars")
    fig.add_pull_pad(style="points", y_title="Pull (pts)")

    spec = fig.to_dict()
    bars = spec["panels"][1]["layers"][1]
    assert bars["kind"] == "bars"
    assert bars["values"][0] > 1.0
    assert bars["values"][1] == 0.0
    assert bars["values"][2] < -1.0

    pts = spec["panels"][2]["layers"][1]
    assert pts["kind"] == "data"
    assert pts["errors"] == [1.0, 1.0, 1.0]
    assert pts["offscale_arrows"] is True


def test_exclusion_overlay_sidebar_contours_and_forbidden_wedge() -> None:
    # Mix of contour formats: (xs, ys) with NaN split, (N, 2) polyline, and multi-segment list
    sus23_obs = (_ArrayLike([100.0, 150.0, float("nan"), 160.0, 200.0]), _ArrayLike([5.0, 15.0, float("nan"), 20.0, 8.0]))
    sus23_exp = _ArrayLike([[100.0, 4.0], [150.0, 14.0], [190.0, 7.0]])
    atl21_obs = [[[110.0, 2.0], [170.0, 25.0], [210.0, 10.0]]]

    fig = exclusion_overlay(
        x_title="m(#tilde{#chi}_{1}^{#pm}) [GeV]",
        y_title="#Delta m(#tilde{#chi}_{1}^{#pm}, #tilde{#chi}_{1}^{0}) [GeV]",
        x_range=(80, 260),
        y_range=(0.25, 100),
        log_y=True,
        lep_mass=92.4,
        lep_label="LEP2 #tilde{#chi}_{1}^{#pm} (92.4 GeV)",
        kinematic_wedge=True,
        wedge_label="m(#tilde{#chi}_{1}^{0}) < 0",
        sidebar=True,
        suptitle="Compressed Higgsinos",
        header_left="#bf{CMS + ATLAS} SUSY Survey",
        header_right="95% CL (#sqrt{s} = 13 TeV, Run 2)",
    )
    fig.main.add_contour_pair(
        "CMS-SUS-23-003",
        obs=sus23_obs,
        exp=sus23_exp,
        color="#111111",
        width=2.8,
        glow=True,
        zorder=20,
    )
    fig.main.add_contour_pair("ATLAS 2106.01676", obs=atl21_obs, color="#D62728", width=2.1, zorder=16)
    fig.sidebar.add_note("Native (m_{#tilde{#chi}_{1}^{#pm}}, #Delta m^{#pm}) plane.")

    assert isinstance(fig.sidebar, Sidebar)
    spec = fig.to_dict()
    assert spec["experiment"] == "none"
    assert spec["header_left"] == "#bf{CMS + ATLAS} SUSY Survey"
    assert spec["sidebar"]["side"] == "right"
    assert [b["kind"] for b in spec["sidebar"]["blocks"]] == ["style_key", "legend", "note"]
    # Style key has obs, exp, and LEP patch entries
    assert len(spec["sidebar"]["blocks"][0]["entries"]) == 3
    # Panel 0 legend suppressed automatically when sidebar legend owns panel 0
    p0 = spec["panels"][0]
    assert p0["legend"]["pos"] == "none"

    kinds = [ly["kind"] for ly in p0["layers"]]
    assert kinds == ["vspan", "band", "annotation", "curve", "curve", "curve"]
    # LEP2 vspan has crisp dotted border edge
    lep_span = p0["layers"][0]
    assert lep_span["edge_color"] == "#666666"
    assert lep_span["edge_style"] == "dotted"
    # Forbidden wedge uses light hatch + translucent white pill behind label
    wedge_layer = p0["layers"][1]
    assert wedge_layer["color"] == "#EAECEE"
    assert wedge_layer["hatch"] == "/"
    assert wedge_layer["hatch_color"] == "#B5BCC4"
    wedge_poly = wedge_layer["polygons"][0]
    assert len(wedge_poly) > 10
    wedge_ann = p0["layers"][2]
    assert wedge_ann["bg"] == "#FFFFFF"
    assert wedge_ann["bg_alpha"] == 0.82
    # NaN-separated obs split cleanly into 2 finite segments with glow
    obs_curve = p0["layers"][4]
    assert len(obs_curve["segments"]) == 2
    assert obs_curve["glow_alpha"] > 0.0
    assert obs_curve["label"] == "CMS-SUS-23-003"
    # Expected partner has no duplicate legend label
    exp_curve = p0["layers"][3]
    assert "label" not in exp_curve
    assert exp_curve["style"] == "dashed"


def test_grid_inset_secondary_axes_and_all_15_layer_kinds() -> None:
    fig = Figure(experiment="atlas", status="Internal", suptitle="Grid + Inset + All Layers", footnote="ATLAS Run 2")
    p_left, p_right = fig.grid(1, 2, col_gap=40.0)
    assert p_left.set_title("Left Panel") is p_left
    assert p_right.set_title("Right Panel") is p_right
    inset_p = fig.inset([0.55, 0.55, 0.40, 0.38], parent=p_right)

    p_left.set_x2("Top X [GeV]", range=(0, 100), tick_dir="out")
    p_left.set_y2("Efficiency", range=(0.0, 1.0), color="#D62728")
    p_left.add_heatmap(
        values=[[1.0, 2.0], [3.0, float("nan")]],
        x_edges=[0, 1, 2],
        y_edges=[0, 1, 2],
        palette="ylgnbu",
        reversed=True,
        z_levels=[0.5, 1.0, 2.0, 5.0],
        z_title="#sigma_{obs}/#sigma_{SUSY}",
        custom_stops=[(0.0, "#ffffd9"), (1.0, "#081d58")],
    )
    p_left.add_contours([1.0, 2.0], labels=True, color="#FFFFFF")
    p_left.add_hspan(0.2, 0.5, color="#CCCCCC", alpha=0.3)
    p_left.add_arrow(0.5, 0.5, 1.2, 1.4, text="Benchmark", box=True, box_bg="#FFFFFF", box_border="#222222")
    p_left.add_data([0.4, 0.8], x=[0.5, 1.5], x_err=True, axis="y2", label="Eff.")

    p_right.add_error_rows([1.02, 0.95], stat_lo=[0.1, 0.1], stat_hi=[0.1, 0.1], tot_lo=[0.2, 0.15], tot_hi=[0.2, 0.15])
    inset_p.add_curve([0, 1, 2], [0.1, 0.4, 0.9], label="Zoom")

    spec = fig.to_dict()
    assert spec["layout"] == {"kind": "grid", "rows": 1, "cols": 2, "shared_x": False, "col_gap": 40.0}
    assert len(spec["panels"]) == 3
    assert spec["panels"][0]["title"] == "Left Panel"
    assert spec["panels"][1]["title"] == "Right Panel"
    assert spec["panels"][2]["inset"] == {"parent": 1, "rect": [0.55, 0.55, 0.40, 0.38]}
    assert spec["panels"][0]["colorbar"]["reversed"] is True
    assert spec["panels"][0]["y2_axis"]["color"] == "#D62728"
    assert spec["panels"][0]["x2_axis"]["title"] == "Top X [GeV]"
    hm = spec["panels"][0]["layers"][0]
    assert hm["values"] == [[1.0, 2.0], [3.0, None]]
    assert spec["panels"][0]["layers"][4]["x_err"] is True
    assert spec["panels"][1]["layers"][0]["kind"] == "error_rows"
    # Ensure strict JSON compliance
    json.loads(fig.to_json())


def test_style_c_presets_return_customizable_figures() -> None:
    # 1. data_mc
    f_dmc = data_mc(
        edges=[0, 10, 20, 30],
        backgrounds={"Z+jets": [20, 40, 15], "t#bar{t}": [5, 10, 4]},
        bkg_err=([3, 5, 2], [4, 6, 3]),
        data=[24, 53, 18],
        signals={"Sig": [2, 8, 5]},
        ratio=True,
        significance=True,
        lumi="138 fb^{-1} (13 TeV)",
    )
    assert isinstance(f_dmc, Figure)
    f_dmc.main.add_cut_arrow(10, direction="right", label="SR")
    d_dmc = f_dmc.to_dict()
    assert len(d_dmc["panels"]) == 3
    assert d_dmc["layout"]["kind"] == "stack_v"

    # 2. sr_summary with brackets, dividers, and bottom="both"
    cats = [f"SR{i}" for i in range(1, 21)]
    f_sr = sr_summary(
        categories=cats,
        backgrounds={"Top": [10.0] * 20, "VV": [5.0] * 20},
        bkg_err=[2.0] * 20,
        data=[14.0] * 10 + [16.0] * 10,
        brackets=[("Region", [(1, 10, "Low p_{T}"), (11, 20, "High p_{T}")])],
        dividers=[10],
        bottom="both",
    )
    d_sr = f_sr.to_dict()
    assert d_sr["width"] >= 740.0
    assert len(d_sr["panels"]) == 3
    assert d_sr["panels"][2]["x_axis"]["categories"] == cats
    assert d_sr["panels"][2]["x_axis"]["brackets"][0]["spans"] == [[1, 10, "Low p_{T}"], [11, 20, "High p_{T}"]]
    # Divider vline added to all 3 pads
    for pad_dict in d_sr["panels"]:
        assert any(ly["kind"] == "vline" and ly["x"] == 10.0 for ly in pad_dict["layers"])

    # 3. syst_breakdown
    f_sys = syst_breakdown(
        categories=["SR1", "SR2", "SR3"],
        total=[12.0, 18.0, 25.0],
        components={"JES": [6.0, 10.0, 15.0], "Theory": [8.0, 11.0, 16.0]},
        dividers=[2],
    )
    d_sys = f_sys.to_dict()
    assert d_sys["experiment"] == "atlas"
    assert [ly["kind"] for ly in d_sys["panels"][0]["layers"]] == ["hist", "hist", "hist", "hist", "vline"]
    assert d_sys["panels"][0]["layers"][0]["draw"] == "stepfilled"
    assert d_sys["panels"][0]["layers"][0]["width"] == 0.0
    assert d_sys["panels"][0]["layers"][1]["draw"] == "step"
    assert d_sys["panels"][0]["layers"][1]["color"] == "#000000"
    assert "label" not in d_sys["panels"][0]["layers"][1]
    assert d_sys["panels"][0]["layers"][2]["draw"] == "step"

    # 4. brazil_plot
    f_br = brazil_plot(
        x=[200, 400, 600],
        exp=[10.0, 4.0, 1.5],
        exp_m1=[7.0, 2.8, 1.0],
        exp_p1=[14.0, 5.6, 2.1],
        exp_m2=[5.0, 2.0, 0.7],
        exp_p2=[19.0, 7.8, 3.0],
        obs=[11.0, 3.8, 1.7],
        theory=[50.0, 8.0, 1.2],
    )
    d_br = f_br.to_dict()
    assert [ly["kind"] for ly in d_br["panels"][0]["layers"]] == ["band", "band", "curve", "curve", "curve"]

    # 5. plane2d_plot with Delaunay scatter + reversed colorbar + contours
    f_p2 = plane2d_plot(
        scatter=[[100, 10, 0.8], [200, 10, 1.5], [150, 40, 2.2], [250, 50, 4.0]],
        nx=40,
        ny=40,
        delaunay_log_z=True,
        contour_levels=[1.0, 2.0],
        reversed_colorbar=True,
        z_title="#sigma_{obs}/#sigma_{SUSY}",
    )
    d_p2 = f_p2.to_dict()
    assert [ly["kind"] for ly in d_p2["panels"][0]["layers"]] == ["heatmap", "contours"]
    assert d_p2["panels"][0]["colorbar"]["reversed"] is True


def test_render_cache_and_invalidation(monkeypatch: Any) -> None:
    calls: list[str] = []

    class _FakeRendered:
        num_pages = 1
        kind = "figure"

        def __init__(self, spec_json: str) -> None:
            self.spec_json = spec_json

        def to_svg(self, page: int = 0) -> str:
            return f"<svg>{page}</svg>"

        def to_png(self, dpi: float = 200.0, page: int = 0) -> bytes:
            return b"\x89PNG\r\n\x1a\n"

        def to_pdf(self) -> bytes:
            return b"%PDF-1.7"

        def _repr_png_(self) -> bytes:
            return b"\x89PNG\r\n\x1a\n"

        def save(self, path: str, dpi: float = 200.0) -> list[str]:
            return [path]

    def _fake_render(spec_json: str) -> _FakeRendered:
        calls.append(spec_json)
        return _FakeRendered(spec_json)

    monkeypatch.setattr(hep_fig.builder, "_native_render_figure", _fake_render)

    fig = Figure(experiment="cms")
    fig.main.add_curve([0, 1], [1, 2], label="A")
    r1 = fig.render()
    r2 = fig.render()
    assert r1 is r2 and len(calls) == 1
    assert fig.to_svg() == "<svg>0</svg>"
    assert fig.to_png().startswith(b"\x89PNG")
    assert fig.to_pdf().startswith(b"%PDF-")
    assert fig._repr_png_().startswith(b"\x89PNG")
    assert fig.save("out.pdf") == ["out.pdf"]
    assert len(calls) == 1  # all export calls reused cached render!

    # Mutating panel invalidates cache automatically
    fig.main.add_hline(1.5)
    r3 = fig.render()
    assert r3 is not r1 and len(calls) == 2

    # Mutating sidebar invalidates cache automatically
    fig.sidebar_right().add_note("Updated")
    r4 = fig.render()
    assert r4 is not r3 and len(calls) == 3


def test_presets_ku_namespace_and_top_level_exports() -> None:
    assert hasattr(hep_fig, "presets")
    assert hasattr(presets, "ku")
    for name in ("stack", "tables", "cutflow2d", "impacts", "limits", "significance", "points", "zscore"):
        assert callable(getattr(presets.ku, name))
        assert callable(getattr(hep_fig, name))
    for alias in ("figure", "dist1d", "plane2d", "curve1d", "table2d", "summary1d"):
        assert callable(getattr(hep_fig, alias))
    assert issubclass(RenderedFigure, Figure)


def test_top_level_alias_routing(monkeypatch: Any) -> None:
    seen: list[tuple[str, dict[str, Any]]] = []

    def _fake_render_json(kind: str, spec_json: str) -> Any:
        seen.append((kind, json.loads(spec_json)))
        return {"kind": kind}

    monkeypatch.setattr(hep_fig, "render_json", _fake_render_json)

    # All 5 core semantic archetypes always route directly to their archetype kind
    hep_fig.dist1d(edges=[0, 1, 2], backgrounds=[{"label": "SM", "values": [3, 4]}])
    hep_fig.plane2d(values=[[1, 2], [3, 4]])
    hep_fig.curve1d(x=[1, 2], bands=[{"y_lo": [0.5, 0.4], "y_hi": [1.5, 1.4]}])
    hep_fig.table2d(values=[[1.0]])
    hep_fig.summary1d(rows=[{"label": "A", "value": 1.0}])
    assert [k for k, _ in seen] == ["dist1d", "plane2d", "curve1d", "table2d", "summary1d"]

    # figure() routes directly to "figure" for both Figure builders and raw Scene IR dicts
    seen.clear()
    fig = data_mc(edges=[0, 1, 2], backgrounds={"SM": [10, 20]}, data=[11, 18])
    hep_fig.figure(fig)
    hep_fig.figure({"panels": [{"layers": []}]})
    assert [k for k, _ in seen] == ["figure", "figure"]


def test_panel_set_title_offscale_defaults_and_preset_polish(monkeypatch: Any) -> None:
    # 1. Panel.set_title sets/clears title and invalidates render cache
    render_calls = 0

    def _fake_render(_spec_json: str) -> Any:
        nonlocal render_calls
        render_calls += 1
        return {"call": render_calls}

    monkeypatch.setattr(hep_fig.builder, "_native_render_figure", _fake_render)

    fig = Figure()
    p = fig.main
    assert p.set_title("SR-A") is p
    assert fig.to_dict()["panels"][0]["title"] == "SR-A"
    fig.render()
    assert render_calls == 1
    p.set_title("SR-B")
    assert fig.to_dict()["panels"][0]["title"] == "SR-B"
    fig.render()
    assert render_calls == 2
    p.set_title(None)
    assert "title" not in fig.to_dict()["panels"][0]
    fig.render()
    assert render_calls == 3

    # 2. offscale_arrows defaults: False on main add_data, True on ratio & pull pads
    f_dmc = data_mc(
        edges=[0, 10, 20],
        backgrounds={"SM": [10.0, 2.0]},
        data=[12.0, 0.0],
        legend_size=0.026,
        legend_frame=True,
    )
    d_dmc = f_dmc.to_dict()
    main_data = next(ly for ly in d_dmc["panels"][0]["layers"] if ly["kind"] == "data")
    ratio_data = next(ly for ly in d_dmc["panels"][1]["layers"] if ly["kind"] == "data")
    assert main_data["offscale_arrows"] is False
    assert ratio_data["offscale_arrows"] is True
    assert d_dmc["panels"][0]["legend"]["size"] == 0.026
    assert d_dmc["panels"][0]["legend"]["frame"] is True

    # 3. sr_summary: main offscale_arrows=False, ratio offscale_arrows=True, legend_size/frame
    f_sr = sr_summary(
        categories=["SR1", "SR2"],
        backgrounds={"SM": [10.0, 1.5]},
        data=[9.0, 0.0],
        legend_size=0.024,
        legend_frame=False,
    )
    d_sr = f_sr.to_dict()
    sr_main_data = next(ly for ly in d_sr["panels"][0]["layers"] if ly["kind"] == "data")
    sr_ratio_data = next(ly for ly in d_sr["panels"][1]["layers"] if ly["kind"] == "data")
    assert sr_main_data["offscale_arrows"] is False
    assert sr_ratio_data["offscale_arrows"] is True
    assert d_sr["panels"][0]["legend"]["size"] == 0.024
    assert d_sr["panels"][0]["legend"]["frame"] is False

    # 4. syst_breakdown: legend_size/frame + custom/disabled total_edge_color
    f_sys_custom = syst_breakdown(
        categories=["SR1", "SR2"],
        total=[15.0, 22.0],
        components={"JES": [10.0, 12.0]},
        total_edge_color="#112233",
        legend_size=0.025,
        legend_frame=True,
    )
    d_sys_custom = f_sys_custom.to_dict()
    assert d_sys_custom["panels"][0]["legend"]["size"] == 0.025
    assert d_sys_custom["panels"][0]["legend"]["frame"] is True
    assert d_sys_custom["panels"][0]["layers"][0]["draw"] == "stepfilled"
    assert d_sys_custom["panels"][0]["layers"][0]["width"] == 0.0
    assert d_sys_custom["panels"][0]["layers"][1]["draw"] == "step"
    assert d_sys_custom["panels"][0]["layers"][1]["color"] == "#112233"
    assert "label" not in d_sys_custom["panels"][0]["layers"][1]

    f_sys_no_edge = syst_breakdown(
        categories=["SR1", "SR2"],
        total=[15.0, 22.0],
        components={"JES": [10.0, 12.0]},
        total_edge_color=None,
    )
    d_sys_no_edge = f_sys_no_edge.to_dict()
    assert [ly["kind"] for ly in d_sys_no_edge["panels"][0]["layers"]] == ["hist", "hist"]
    assert d_sys_no_edge["panels"][0]["layers"][0]["width"] == 1.6

    # 5. exclusion_overlay: legend_size/frame with sidebar=True and sidebar=False
    f_ov_sb = exclusion_overlay(
        x_range=(80, 260),
        y_range=(1, 100),
        sidebar=True,
        legend_size=0.023,
        legend_frame=False,
    )
    d_ov_sb = f_ov_sb.to_dict()
    sb_leg = next(b for b in d_ov_sb["sidebar"]["blocks"] if b["kind"] == "legend")
    assert sb_leg["size"] == 0.023
    assert sb_leg["frame"] is False

    f_ov_inline = exclusion_overlay(
        x_range=(80, 260),
        y_range=(1, 100),
        sidebar=False,
        legend_size=0.027,
        legend_frame=True,
    )
    d_ov_inline = f_ov_inline.to_dict()
    assert d_ov_inline["panels"][0]["legend"]["size"] == 0.027
    assert d_ov_inline["panels"][0]["legend"]["frame"] is True


def test_real_numpy_arrays_and_scalars() -> None:
    try:
        import numpy as np
    except ImportError:
        return

    edges = np.linspace(200.0, 600.0, 5, dtype=np.float32)
    zvv = np.array([50, 30, 15, 5], dtype=np.int64)
    ttbar = np.array([20.0, 12.0, 6.0, 2.0], dtype=np.float64)
    err = np.array([7.0, 4.5, 2.5, 1.0], dtype=np.float64)
    obs = np.array([72, 41, 22, 0], dtype=np.int64)

    fig = data_mc(
        edges=edges,
        backgrounds={"Z": zvv, "t#bar{t}": ttbar},
        bkg_err=err,
        data=obs,
        significance=True,
    )
    fig.main.add_cut_arrow(np.float64(300.0), direction="right", label="SR")
    parsed = json.loads(fig.to_json())
    assert len(parsed["panels"]) == 3

    # 2D NumPy contour arrays (both (N, 2) with N=2 and (xs, ys) tuple with NaN split)
    ov = exclusion_overlay(x_range=(80, 260), y_range=(0.25, 100), log_y=True, lep_mass=92.4, kinematic_wedge=True)
    ov.main.add_contour_pair(
        "2pt",
        obs=np.array([[100.0, 5.0], [200.0, 15.0]]),
        exp=(np.array([100.0, 200.0]), np.array([4.0, 12.0])),
    )
    ov_spec = json.loads(ov.to_json())
    curves = [ly for ly in ov_spec["panels"][0]["layers"] if ly["kind"] == "curve"]
    assert curves[0]["segments"] == [[[100.0, 4.0], [200.0, 12.0]]]
    assert curves[1]["segments"] == [[[100.0, 5.0], [200.0, 15.0]]]

    # 2D NumPy heatmap with NaN cell -> JSON null
    hm_fig = plane2d_plot(values=np.array([[1.0, np.nan], [2.0, 3.0]]), x_edges=np.array([0, 1, 2]), y_edges=np.array([0, 1, 2]))
    hm_spec = json.loads(hm_fig.to_json())
    assert hm_spec["panels"][0]["layers"][0]["values"] == [[1.0, None], [2.0, 3.0]]


def test_validation_errors() -> None:
    fig = Figure()
    p = fig.panel(edges=[0, 1, 2])
    try:
        p.add_stack({"A": [1, 2, 3]})
        raise AssertionError("expected ValueError for mismatched edges")
    except ValueError:
        pass

    try:
        p.add_bracket_tier("Bad", [(0, 2, "zero-based")])
        raise AssertionError("expected ValueError for 0-based bracket index")
    except ValueError:
        pass

    try:
        p.add_cut_arrow(1.0, direction="up")
        raise AssertionError("expected ValueError for invalid direction")
    except ValueError:
        pass

    try:
        sr_summary(categories=["SR1", "SR2"], backgrounds={"SM": [1, 2]}, data=[1, 2], bottom="unknown")
        raise AssertionError("expected ValueError for invalid bottom mode")
    except ValueError:
        pass

