"""End-to-end tests for the Python bindings and bundled CLI of hep-fig."""

from __future__ import annotations

import shutil
import subprocess
import sys
import sysconfig
from pathlib import Path

import hep_fig

ROOT = Path(__file__).resolve().parents[2]
INPUTS = ROOT / "docs" / "examples" / "inputs"


class _ArrayLike:
    """Minimal duck-typed NumPy-like array (verifies zero-dependency array support)."""

    def __init__(self, data: list[float]) -> None:
        self._data = data

    def tolist(self) -> list[float]:
        return list(self._data)


def test_metadata_and_schemas() -> None:
    assert isinstance(hep_fig.__version__, str) and "." in hep_fig.__version__
    plots = hep_fig.available_plots()
    assert len(plots) == 26
    assert {"figure", "dist1d", "plane2d", "curve1d", "table2d", "summary1d"}.issubset(plots)
    exps = hep_fig.available_experiments()
    assert set(["cms", "atlas", "lhcb", "alice", "dune", "none"]).issubset(exps)
    for name in plots:
        parsed = hep_fig.schema(name)
        assert isinstance(parsed, dict)
        assert "command" in parsed
        raw = hep_fig.schema(name, raw=True)
        assert isinstance(raw, str) and name in raw
    assert hep_fig.schema("hist1d") == hep_fig.schema("hist")

    try:
        hep_fig.schema("does_not_exist")
        raise AssertionError("expected KeyError")
    except KeyError:
        pass


def test_all_standard_figures_from_files_and_in_memory_exports(tmp_path: Path) -> None:
    builders = [
        ("brazil", hep_fig.brazil, INPUTS / "brazil.json"),
        ("nll", hep_fig.nll, INPUTS / "nll.json"),
        ("matrix", hep_fig.matrix, INPUTS / "matrix.json"),
        ("overlay", hep_fig.overlay, INPUTS / "overlay.json"),
        ("forest", hep_fig.forest, INPUTS / "forest.json"),
        ("gof", hep_fig.gof, INPUTS / "gof.json"),
        ("eff", hep_fig.eff, INPUTS / "eff.json"),
        ("roc", hep_fig.roc, INPUTS / "roc.json"),
        ("massfit", hep_fig.massfit, INPUTS / "massfit.json"),
        ("spectrum", hep_fig.spectrum, INPUTS / "spectrum.json"),
        ("hist", hep_fig.hist, INPUTS / "hist.json"),
        ("hist2d", hep_fig.hist2d, INPUTS / "hist2d.json"),
        ("points", hep_fig.points, INPUTS / "points_spec.json"),
    ]
    for kind, fn, path in builders:
        fig = fn(path)
        assert isinstance(fig, hep_fig.Figure)
        assert fig.kind == kind
        assert fig.num_pages == 1 and len(fig) == 1

        png = fig.to_png(dpi=100.0)
        assert png.startswith(b"\x89PNG\r\n\x1a\n")
        assert fig._repr_png_().startswith(b"\x89PNG\r\n\x1a\n")

        pdf = fig.to_pdf()
        assert pdf.startswith(b"%PDF-")

        svg = fig.to_svg()
        assert "<svg" in svg and "</svg>" in svg

        out_png = tmp_path / f"{kind}.png"
        written = fig.save(str(out_png), dpi=100.0)
        assert written == [str(out_png)]
        assert out_png.read_bytes().startswith(b"\x89PNG")


def test_cross_experiment_theme_overrides() -> None:
    for exp, status in [("cms", "Preliminary"), ("atlas", "Internal"), ("lhcb", "Preliminary"), ("alice", "Performance"), ("dune", "Simulation"), ("none", "")]:
        fig = hep_fig.brazil(INPUTS / "brazil.json", experiment=exp, status=status)
        assert fig.to_png(dpi=90.0).startswith(b"\x89PNG")


def test_kwargs_and_array_like_duck_typing(tmp_path: Path) -> None:
    out_pdf = tmp_path / "brazil_kw.pdf"
    fig = hep_fig.brazil(
        x=_ArrayLike([200, 400, 600]),
        exp=_ArrayLike([12.0, 5.0, 2.2]),
        exp_m1=_ArrayLike([8.5, 3.6, 1.6]),
        exp_p1=_ArrayLike([17.0, 7.1, 3.1]),
        obs=_ArrayLike([13.5, 4.7, 2.5]),
        x_title="m_{X} [GeV]",
        lumi_label="138 fb^{-1} (13 TeV)",
        out=out_pdf,
    )
    assert out_pdf.read_bytes().startswith(b"%PDF-")
    assert fig.kind == "brazil"

    # Generic 1D & 2D histograms from raw samples, log scales on all axes, grids, and contours
    h1 = hep_fig.hist1d(
        samples=_ArrayLike([12, 18, 25, 34, 48, 62, 88, 120, 180, 240, 410]),
        bins=8,
        log_x=True,
        log_y=True,
        grid=True,
        minor_grid=True,
        color="crimson",
        style="longdash",
        hatch="/",
        stats_box=True,
        experiment="none",
    )
    assert h1.to_png(dpi=90.0).startswith(b"\x89PNG")

    h2 = hep_fig.hist2d(
        x=_ArrayLike([10, 15, 22, 35, 50, 75, 110, 160, 220, 310]),
        y=_ArrayLike([12, 19, 28, 42, 61, 88, 130, 190, 260, 380]),
        bins=[5, 5],
        log_x=True,
        log_y=True,
        log_z=True,
        palette="inferno",
        grid=True,
        minor_grid=True,
        contours=3,
        experiment="none",
    )
    assert h2.to_png(dpi=90.0).startswith(b"\x89PNG")

    # Dense 2D mass-plane with auto-rasterization, custom palette stops, discrete n_levels,
    # shaded band + compound 3-line legend, auto-corner legend, rotated annotation, unclipped markers
    h2_dense = hep_fig.hist2d(INPUTS / "hist2d_bands.json")
    pdf_bytes = h2_dense.to_pdf()
    assert pdf_bytes.startswith(b"%PDF-")
    assert len(pdf_bytes) < 120_000  # compact rasterized PDF for 100x100 = 10k cells!
    assert h2_dense.to_png(dpi=100.0).startswith(b"\x89PNG")


def test_fit_framework_wrappers(tmp_path: Path) -> None:
    stack_out = tmp_path / "stack.png"
    assert hep_fig.stack(
        INPUTS / "diagnostics.json",
        labels=INPUTS / "stack_labels.json",
        processes=INPUTS / "processes.toml",
        fit="fit_b",
        out=stack_out,
        dpi=100,
    ) == [str(stack_out)]
    assert stack_out.read_bytes().startswith(b"\x89PNG")

    sig_out = tmp_path / "sig.pdf"
    assert hep_fig.significance(INPUTS / "significance.json", out=sig_out) == [str(sig_out)]
    assert sig_out.read_bytes().startswith(b"%PDF-")

    cf_out = tmp_path / "cutflow.png"
    assert hep_fig.cutflow2d(
        INPUTS / "yields.json",
        groups=INPUTS / "cutflow_groups.toml",
        lumi=138,
        mode="yield",
        sum_row=["Top + VV=ttbar,diboson@diboson"],
        out=cf_out,
        dpi=100,
    ) == [str(cf_out)]
    assert cf_out.read_bytes().startswith(b"\x89PNG")

    tab_out = tmp_path / "tables.png"
    assert hep_fig.tables(
        INPUTS / "yields.json",
        tables=INPUTS / "cutflow_groups.toml",
        labels=INPUTS / "table_labels.json",
        lumi=138,
        mode="yield",
        out=tab_out,
        dpi=100,
    ) == [str(tab_out)]
    assert tab_out.read_bytes().startswith(b"\x89PNG")

    imp_out = tmp_path / "impacts.pdf"
    assert hep_fig.impacts(INPUTS / "impacts.json", out=imp_out) == [str(imp_out)]
    assert imp_out.read_bytes().startswith(b"%PDF-")

    lim_dir = tmp_path / "limits"
    lim_files = hep_fig.limits(
        INPUTS / "limits.json",
        xsec=INPUTS / "xsec.csv",
        palette="ylgnbu_r",
        n_levels=12,
        rasterize=True,
        format="pdf",
        out=lim_dir,
    )
    assert len(lim_files) == 2
    for f in lim_files:
        pdf_bytes = Path(f).read_bytes()
        assert pdf_bytes.startswith(b"%PDF-")
        assert len(pdf_bytes) < 120_000

    # Verify cross-plot auto-legend, annotations, unclipped outlined markers, and matrix palettes from Python
    h1_auto = hep_fig.hist(
        edges=[0, 1, 2, 3, 4, 5],
        y_range=[0.0, 100.0],
        legend_pos="auto",
        legend_alpha=0.82,
        clip_markers=False,
        annotations=[{"text": "Peak", "x": 4.2, "y": 90.0, "angle": -15.0}],
        histograms=[
            {"label": "Right peak", "values": [2, 4, 6, 85, 100], "draw": "stepfilled"},
            {"label": "Points", "values": [0, 5, 12, 88, 100], "draw": "points", "marker": "diamond", "marker_edge_color": "white"},
        ],
    )
    assert h1_auto.to_png(dpi=90.0).startswith(b"\x89PNG")

    mat_custom = hep_fig.matrix(
        x_labels=["A", "B", "C"],
        values=[[0.85, 0.12, 0.03], [0.10, 0.80, 0.10], [0.02, 0.14, 0.84]],
        palette="ylgnbu_r",
        n_levels=10,
        log_z=True,
        annotations=[{"text": "Diag", "x": 1.5, "y": 1.5, "angle": -45.0}],
    )
    assert mat_custom.to_png(dpi=90.0).startswith(b"\x89PNG")

    zs_out = tmp_path / "zscore.png"
    assert hep_fig.zscore(INPUTS / "zscore.root", hist="histz", out=zs_out, dpi=100) == [str(zs_out)]
    assert zs_out.read_bytes().startswith(b"\x89PNG")


def test_cli_in_process_and_module_entrypoint(tmp_path: Path) -> None:
    out_svg = tmp_path / "cli_roc.svg"
    code = hep_fig.cli(["roc", str(INPUTS / "roc.json"), "--out", str(out_svg)])
    assert code == 0
    assert "<svg" in out_svg.read_text(encoding="utf-8")

    # Verify `python -m hep_fig --version` and `hep-fig` console script in this venv
    proc = subprocess.run([sys.executable, "-m", "hep_fig", "--version"], capture_output=True, text=True, check=True)
    assert f"hep-fig {hep_fig.__version__}" in proc.stdout

    scripts_dir = sysconfig.get_path("scripts") or str(Path(sys.executable).parent)
    console_bin = shutil.which("hep-fig", path=scripts_dir) or shutil.which("hep-fig", path=str(Path(sys.executable).parent))
    if console_bin:
        proc2 = subprocess.run([console_bin, "schema", "brazil"], capture_output=True, text=True, check=True)
        assert "hep-fig brazil" in proc2.stdout


def test_phase0_plot_fixes_from_python(tmp_path: Path) -> None:
    # 1. hist: mixed stacked backgrounds + unstacked signal + hatched uncertainty + Garwood N=0 on log_y + title clearance
    h_mixed = hep_fig.hist(
        experiment="cms",
        lumi_label="138 fb^{-1} (13 TeV)",
        title="Mixed Stack + Signal + Garwood Data",
        edges=[0, 10, 20, 30, 40],
        stacked=True,
        log_y=True,
        y_range=[0.1, 200.0],
        histograms=[
            {"label": "DY", "values": [20, 40, 30, 5], "color": "skyblue"},
            {"label": "t#bar{t}", "values": [10, 20, 15, 2], "color": "orange"},
            {"label": "Bkg unc.", "values": [30, 60, 45, 7], "errors": [5, 8, 7, 2], "draw": "none", "error_style": "hatch", "error_hatch": "x", "color": "#444444"},
            {"label": "Signal", "values": [3, 12, 18, 6], "draw": "step", "stacked": False, "color": "crimson", "style": "dashed"},
            {"label": "Data", "values": [28, 62, 40, 0], "draw": "points", "error_mode": "garwood", "color": "black"},
        ],
    )
    h_svg = h_mixed.to_svg()
    assert "<svg" in h_svg and "NaN" not in h_svg
    assert h_mixed.to_png(dpi=90.0).startswith(b"\x89PNG")

    # 2. hist2d: contour/band-only mode without `values`, overlay alpha + zorder, title clearance
    h2_plane = hep_fig.hist2d(
        experiment="cms",
        lumi_label="138 fb^{-1} (13 TeV)",
        title="Exclusion Overlay Plane",
        x_title="m_{1} [GeV]",
        y_title="#Delta m [GeV]",
        legend_pos="auto",
        bands=[{"label": "LEP", "polygon": [[100, 1], [103.5, 1], [103.5, 40], [100, 40]], "color": "#94a4a2", "alpha": 0.4}],
        overlays=[
            {"label": "Contour A", "x": [100, 200, 300], "y": [5, 25, 12], "color": "#0072B2", "style": "solid", "zorder": 2},
            {"label": "", "x": [100, 200, 300], "y": [5, 25, 12], "color": "#0072B2", "style": "solid", "line_width": 6.0, "alpha": 0.3, "zorder": -1},
        ],
    )
    assert h2_plane.to_png(dpi=90.0).startswith(b"\x89PNG")

    # 3. brazil: configurable CMS 2024+ colourblind bands, ATLAS blue dashed theory, legend_title
    br = hep_fig.brazil(
        experiment="atlas",
        x=[200, 300, 400, 500],
        exp=[12.0, 6.5, 4.1, 3.0],
        exp_m1=[8.6, 4.7, 3.0, 2.2],
        exp_p1=[17.0, 9.2, 5.8, 4.3],
        exp_m2=[6.4, 3.5, 2.2, 1.6],
        exp_p2=[23.0, 12.6, 8.0, 6.0],
        obs=[14.2, 6.0, 4.6, 2.8],
        theory=[85.0, 24.0, 7.2, 2.3],
        band_1s_color="#85D1FB",
        band_2s_color="#FFDF7F",
        theory_color="#0072B2",
        theory_style="dashed",
        obs_label="Observed (95% CL)",
        legend_title="95% CL upper limits",
    )
    assert br.to_png(dpi=90.0).startswith(b"\x89PNG")

    # 4. matrix: 20x20 nuisance correlation matrix with auto -90 deg labels and custom sizes
    n = 20
    mat = hep_fig.matrix(
        x_labels=[f"CMS_jes_Source_{i:02d}" for i in range(n)],
        values=[[1.0 if r == c else 0.25 / (1 + abs(r - c)) for c in range(n)] for r in range(n)],
        show_values=False,
    )
    assert mat.to_png(dpi=90.0).startswith(b"\x89PNG")

    # 5. overlay: custom width/height + experiment theme applied to main & ratio pads
    ov = hep_fig.overlay(
        experiment="atlas",
        width=1050,
        height=620,
        edges=[0, 50, 100, 150, 200],
        series=[
            {"label": "Nom", "values": [100, 200, 150, 80], "errors": [10, 14, 12, 9]},
            {"label": "Alt", "values": [94, 212, 140, 85], "style": "dashed"},
        ],
    )
    assert ov.to_png(dpi=90.0).startswith(b"\x89PNG")

    # 6. limits: fractional .5 GeV masses + observed contour
    frac_limits = tmp_path / "frac_limits.json"
    pts = {}
    for m1 in (100, 125, 150, 175, 200):
        for dm_str, dm in (("2p5", 2.5), ("5", 5.0), ("7p5", 7.5), ("10", 10.0)):
            m2 = m1 - dm
            m2_str = f"{m2:.1f}".replace(".0", "").replace(".", "p")
            r = 0.4 + ((m1 - 100) / 100.0) * 1.1
            pts[f"sig_{m1}_{m2_str}"] = {"exp0": r, "exp+1": 1.3 * r, "exp-1": 0.75 * r, "obs": 1.05 * r}
    import json

    frac_limits.write_text(json.dumps(pts), encoding="utf-8")
    out_lim = tmp_path / "frac_out"
    files = hep_fig.limits(frac_limits, format="svg", out=out_lim)
    assert len(files) == 2
    for f in files:
        assert "<svg" in Path(f).read_text(encoding="utf-8")


def test_v1_scene_archetypes_builder_and_workflow_in_memory(tmp_path: Path) -> None:
    # 1. All 5 semantic archetypes + figure schema minimal examples render end-to-end
    for kind, fn in (
        ("figure", hep_fig.figure),
        ("dist1d", hep_fig.dist1d),
        ("plane2d", hep_fig.plane2d),
        ("curve1d", hep_fig.curve1d),
        ("table2d", hep_fig.table2d),
        ("summary1d", hep_fig.summary1d),
    ):
        spec = hep_fig.schema(kind)["minimal_example"]
        fig = fn(spec)
        assert isinstance(fig, hep_fig.Figure)
        assert fig.to_png(dpi=90.0).startswith(b"\x89PNG")
        assert fig.to_pdf().startswith(b"%PDF-")
        out_p = tmp_path / f"arch_{kind}.png"
        fig.save(out_p, dpi=90.0)
        assert out_p.read_bytes().startswith(b"\x89PNG")

    # 2. Style C Hybrid Python Builder + Presets render end-to-end through Rust src/scene/
    f_dmc = hep_fig.data_mc(
        edges=[0, 50, 100, 150, 200],
        backgrounds={"Z+jets": [40, 25, 10, 2], "t#bar{t}": [20, 12, 4, 1]},
        bkg_err=[6.0, 4.0, 2.0, 0.8],
        data=[58, 39, 15, 0],
        experiment="atlas",
        lumi="#sqrt{s} = 13 TeV, 139 fb^{-1}",
        log_y=True,
    )
    f_dmc.main.add_signal("Signal", [5, 10, 12, 6], style="dashed", color="#D62728")
    f_dmc.main.add_cut_arrow(100.0, direction="right", label="SR")
    out_dmc = tmp_path / "dmc.png"
    f_dmc.save(out_dmc, dpi=100.0)
    assert out_dmc.read_bytes().startswith(b"\x89PNG")
    assert f_dmc.to_pdf().startswith(b"%PDF-")

    f_ov = hep_fig.exclusion_overlay(
        x_title="m(#tilde{#chi}_{1}^{#pm}) [GeV]",
        y_title="#Delta m [GeV]",
        x_range=(80, 260),
        y_range=(0.25, 100),
        log_y=True,
        lep_mass=92.4,
        kinematic_wedge=True,
        sidebar=True,
    )
    f_ov.main.add_contour_pair("Analysis A", obs=[(100, 1), (180, 8), (150, 40)], exp=[(105, 1), (190, 8), (160, 40)], glow=True)
    f_ov.sidebar.add_note("Synthetic overlay check")
    assert f_ov.to_png(dpi=90.0).startswith(b"\x89PNG")

    f_sr = hep_fig.sr_summary(
        categories=["SR1", "SR2", "SR3", "SR4"],
        backgrounds={"Bkg A": [30, 15, 6, 2], "Bkg B": [10, 5, 2, 0.5]},
        bkg_err=[4.0, 2.5, 1.2, 0.6],
        data=[42, 18, 9, 0],
        brackets=[("Region", [(1, 2, "Low"), (3, 4, "High")])],
        bottom="both",
    )
    assert f_sr.to_png(dpi=90.0).startswith(b"\x89PNG")

    f_sys = hep_fig.syst_breakdown(
        categories=["SR1", "SR2", "SR3"],
        total=[0.25, 0.18, 0.32],
        components={"JES": [0.15, 0.10, 0.22], "MC stat": [0.12, 0.11, 0.18]},
        experiment="atlas",
    )
    assert f_sys.to_png(dpi=90.0).startswith(b"\x89PNG")

    # 3. Workflow commands return in-memory multi-page PyFigure + support --preset generic
    wf_stack = hep_fig.stack(
        INPUTS / "diagnostics.json",
        labels=INPUTS / "stack_labels.json",
        processes=INPUTS / "processes.toml",
        fit="fit_b",
        experiment="atlas",
        preset="generic",
        return_figure=True,
    )
    assert isinstance(wf_stack, hep_fig.Figure)
    assert wf_stack.num_pages >= 1
    assert wf_stack.to_png(dpi=90.0).startswith(b"\x89PNG")

    wf_imp = hep_fig.impacts(INPUTS / "impacts.json", return_figure=True)
    assert isinstance(wf_imp, hep_fig.Figure)
    assert wf_imp.num_pages >= 1
    assert wf_imp.to_pdf().startswith(b"%PDF-")

    wf_lim = hep_fig.limits(INPUTS / "limits.json", experiment="atlas", preset="generic", return_figure=True)
    assert isinstance(wf_lim, hep_fig.Figure)
    assert wf_lim.num_pages == 2
    assert wf_lim.to_png(dpi=90.0, page=1).startswith(b"\x89PNG")


def test_dropin_histogram_object_coercion() -> None:
    """Zero-dependency duck-typing for PyROOT TH1/TH2, UHI/uproot histograms, and np.histogram tuples."""

    class _MockAxis:
        def __init__(self, edges: list[float], title: str = "", callable_edges: bool = False) -> None:
            self._edges = edges
            self._title = title
            self.label = title
            self._callable = callable_edges

        def GetBinLowEdge(self, i: int) -> float:
            return self._edges[i - 1]

        def GetBinUpEdge(self, i: int) -> float:
            return self._edges[i]

        def GetTitle(self) -> str:
            return self._title

        @property
        def edges(self):
            return (lambda: self._edges) if self._callable else self._edges

    class _MockTH1:
        def __init__(self) -> None:
            self._x = _MockAxis([0.0, 20.0, 50.0, 100.0], "p_{T} [GeV]")
            self._y = _MockAxis([0.0, 1.0], "Events")
            self._v = [120.0, 64.0, 18.0]
            self._e = [11.0, 8.0, 4.2]

        def GetDimension(self) -> int:
            return 1

        def GetNbinsX(self) -> int:
            return len(self._v)

        def GetXaxis(self) -> _MockAxis:
            return self._x

        def GetYaxis(self) -> _MockAxis:
            return self._y

        def GetBinContent(self, i: int) -> float:
            return self._v[i - 1]

        def GetBinError(self, i: int) -> float:
            return self._e[i - 1]

    class _MockTH2:
        def __init__(self) -> None:
            self._x = _MockAxis([0.0, 1.0, 2.0, 3.0], "x")
            self._y = _MockAxis([0.0, 10.0, 20.0], "y")
            self._z = _MockAxis([0.0, 1.0], "Counts")
            # values[ix][iy]
            self._v = [[5.0, 12.0], [18.0, 7.0], [2.0, 15.0]]

        def GetDimension(self) -> int:
            return 2

        def GetNbinsX(self) -> int:
            return 3

        def GetNbinsY(self) -> int:
            return 2

        def GetXaxis(self) -> _MockAxis:
            return self._x

        def GetYaxis(self) -> _MockAxis:
            return self._y

        def GetZaxis(self) -> _MockAxis:
            return self._z

        def GetBinContent(self, ix: int, iy: int) -> float:
            return self._v[ix - 1][iy - 1]

    class _MockUhi1D:
        def __init__(self, callable_edges: bool) -> None:
            self.axes = (_MockAxis([0.0, 10.0, 25.0, 50.0], "m [GeV]", callable_edges),)

        def values(self) -> list[float]:
            return [42.0, 88.0, 19.0]

        def variances(self) -> list[float]:
            return [42.0, 88.0, 19.0]

    class _MockUhi2D:
        def __init__(self) -> None:
            self.axes = (
                _MockAxis([0.0, 1.0, 2.0, 3.0], "x", True),
                _MockAxis([0.0, 10.0, 20.0], "y", True),
            )

        def values(self) -> list[list[float]]:
            # UHI / uproot shape (nx, ny) = (3, 2)
            return [[5.0, 12.0], [18.0, 7.0], [2.0, 15.0]]

    # 1. PyROOT TH1 & TH2 duck-typed objects
    assert hep_fig.hist(_MockTH1(), draw="stepfilled", error_style="bars").to_png(dpi=90.0).startswith(b"\x89PNG")
    assert hep_fig.hist([_MockTH1(), _MockUhi1D(False)], log_y=True).to_png(dpi=90.0).startswith(b"\x89PNG")
    assert hep_fig.hist2d(_MockTH2(), log_z=True).to_png(dpi=90.0).startswith(b"\x89PNG")

    # 2. UHI / uproot / hist duck-typed 1D & 2D objects (both .edges property and .edges() method)
    assert hep_fig.hist(_MockUhi1D(False), color="#3F90DA").to_png(dpi=90.0).startswith(b"\x89PNG")
    assert hep_fig.hist(_MockUhi1D(True), log_y=True).to_png(dpi=90.0).startswith(b"\x89PNG")
    assert hep_fig.hist2d(_MockUhi2D(), palette="viridis").to_png(dpi=90.0).startswith(b"\x89PNG")

    # 3. NumPy-style (counts, edges) and (H, xedges, yedges) tuples
    assert hep_fig.hist(([10.0, 35.0, 22.0, 5.0], [0.0, 1.0, 2.0, 3.0, 4.0])).to_png(dpi=90.0).startswith(b"\x89PNG")
    assert hep_fig.hist2d(([[1.0, 4.0], [9.0, 2.0], [3.0, 6.0]], [0.0, 1.0, 2.0, 3.0], [0.0, 5.0, 10.0])).to_png(dpi=90.0).startswith(b"\x89PNG")


def test_yields3d_html_and_static_figure(tmp_path: Path) -> None:
    html = hep_fig.yields3d(
        INPUTS / "yields.json",
        sideband_label="b-tagged sidebands",
        return_html=True,
    )
    assert isinstance(html, str)
    assert "hf3d-root" in html
    assert "http://" not in html and "https://" not in html

    out_html = tmp_path / "yields3d.html"
    written = hep_fig.yields3d(INPUTS / "yields.json", out=out_html)
    assert written == [str(out_html)]
    assert "hf3d-root" in out_html.read_text(encoding="utf-8")

    fig = hep_fig.yields3d(INPUTS / "yields.json", return_figure=True)
    assert isinstance(fig, hep_fig.Figure)
    assert fig.to_png(dpi=90.0).startswith(b"\x89PNG")


