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
    assert len(plots) == 20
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
