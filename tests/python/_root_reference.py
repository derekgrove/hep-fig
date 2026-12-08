"""PyROOT reference renderers for 3-way parity tests: ``hep-fig`` vs ``matplotlib+mplhep`` vs ``ROOT``.

Each renderer consumes the exact same shared dataset dictionary used by ``hep-fig`` and
``matplotlib`` + ``mplhep`` in ``test_mplhep_comparison.py`` and builds an equivalent
publication-style ``ROOT.TCanvas`` using native ROOT primitives (``TH1D``, ``TH2D``, ``THStack``,
``TGraph``, ``TGraphAsymmErrors``, ``TEfficiency``, ``TPad``, ``TLegend``, ``TLatex``).

This module imports ``ROOT`` lazily inside helper functions so ``test_mplhep_comparison.py``
imports cleanly even in Python environments where ROOT is not installed.
"""

from __future__ import annotations

import array
import math
import tempfile
from pathlib import Path
from typing import Any

_UID = 0


def _uid(prefix: str) -> str:
    global _UID
    _UID += 1
    return f"{prefix}_{_UID}"


def _root_color(ROOT: Any, hex_color: str) -> int:
    return int(ROOT.TColor.GetColor(hex_color))


def _setup_root_style(ROOT: Any, *, font: int = 42) -> None:
    ROOT.gROOT.SetBatch(True)
    ROOT.gErrorIgnoreLevel = ROOT.kWarning
    style = ROOT.gStyle
    style.SetOptStat(0)
    style.SetOptTitle(0)
    style.SetCanvasColor(0)
    style.SetCanvasBorderMode(0)
    style.SetPadColor(0)
    style.SetPadBorderMode(0)
    style.SetFrameFillColor(0)
    style.SetFrameBorderMode(0)
    style.SetFrameLineWidth(2)
    style.SetPadTickX(1)
    style.SetPadTickY(1)
    style.SetTextFont(font)
    style.SetLabelFont(font, "XYZ")
    style.SetTitleFont(font, "XYZ")
    style.SetLegendBorderSize(0)
    style.SetLegendFillColor(0)
    style.SetLegendFont(font)
    style.SetEndErrorSize(0)
    style.SetHatchesSpacing(1.2)
    style.SetHatchesLineWidth(1)


def _set_root_viridis(ROOT: Any) -> None:
    ROOT.gStyle.SetPalette(ROOT.kViridis)
    ROOT.gStyle.SetNumberContours(255)


def _set_root_rdbu(ROOT: Any) -> None:
    """Install ColorBrewer RdBu_r diverging palette (-1 dark blue -> 0 white -> +1 dark red)."""
    stops = array.array(
        "d", [0.00, 0.10, 0.20, 0.30, 0.40, 0.50, 0.60, 0.70, 0.80, 0.90, 1.00]
    )
    # ColorBrewer RdBu_r RGB stops matching matplotlib 'RdBu_r' and hep-fig 'rdbu'
    hexes = [
        "#053061",
        "#2166AC",
        "#4393C3",
        "#92C5DE",
        "#D1E5F0",
        "#F7F7F7",
        "#FDDBC7",
        "#F4A582",
        "#D6604D",
        "#B2182B",
        "#67001F",
    ]
    r = array.array("d", [int(h[1:3], 16) / 255.0 for h in hexes])
    g = array.array("d", [int(h[3:5], 16) / 255.0 for h in hexes])
    b = array.array("d", [int(h[5:7], 16) / 255.0 for h in hexes])
    ROOT.TColor.CreateGradientColorTable(len(stops), stops, r, g, b, 255)
    ROOT.gStyle.SetNumberContours(255)


def _make_th1d_from_edges(
    ROOT: Any,
    name: str,
    edges: list[float],
    values: list[float],
    errors: list[float] | None = None,
    *,
    x_title: str = "",
    y_title: str = "",
    sumw2: bool = True,
) -> Any:
    arr = array.array("d", [float(e) for e in edges])
    h = ROOT.TH1D(_uid(name), f";{x_title};{y_title}", len(edges) - 1, arr)
    h.SetDirectory(0)
    if sumw2:
        h.Sumw2()
    for i, val in enumerate(values, start=1):
        h.SetBinContent(i, float(val))
        if sumw2:
            if errors is not None:
                h.SetBinError(i, float(errors[i - 1]))
            else:
                h.SetBinError(i, 0.0)
    return h


def _make_th2d_from_edges(
    ROOT: Any,
    name: str,
    x_edges: list[float],
    y_edges: list[float],
    values_yx: list[list[float]],
    *,
    x_title: str = "",
    y_title: str = "",
    z_title: str = "",
) -> Any:
    xarr = array.array("d", [float(e) for e in x_edges])
    yarr = array.array("d", [float(e) for e in y_edges])
    h = ROOT.TH2D(
        _uid(name),
        f";{x_title};{y_title};{z_title}",
        len(x_edges) - 1,
        xarr,
        len(y_edges) - 1,
        yarr,
    )
    h.SetDirectory(0)
    for iy, row in enumerate(values_yx, start=1):
        for ix, val in enumerate(row, start=1):
            h.SetBinContent(ix, iy, float(val))
    return h


def _draw_header(
    ROOT: Any,
    keep: list[Any],
    *,
    experiment: str = "CMS",
    status: str = "Preliminary",
    lumi: str = "138 fb^{-1} (13 TeV)",
    left: float = 0.14,
    right: float = 0.96,
    top_y: float = 0.935,
    size: float = 0.044,
    font: int = 42,
    inside_atlas: bool = False,
    inside_lhcb: bool = False,
) -> None:
    lat = ROOT.TLatex()
    lat.SetNDC(True)
    lat.SetTextFont(font)
    keep.append(lat)

    bold_font = 62 if font == 42 else 132
    ital_font = 52 if font == 42 else 132

    if inside_atlas:
        lat_a = ROOT.TLatex()
        lat_a.SetNDC(True)
        lat_a.SetTextFont(72)
        lat_a.SetTextSize(size * 1.12)
        lat_a.DrawLatex(left + 0.04, top_y - 0.09, "ATLAS")
        keep.append(lat_a)
        lat_s = ROOT.TLatex()
        lat_s.SetNDC(True)
        lat_s.SetTextFont(42)
        lat_s.SetTextSize(size * 1.02)
        lat_s.DrawLatex(left + 0.18, top_y - 0.09, status)
        keep.append(lat_s)
        if lumi:
            lat_l = ROOT.TLatex()
            lat_l.SetNDC(True)
            lat_l.SetTextFont(42)
            lat_l.SetTextSize(size * 0.88)
            lat_l.DrawLatex(left + 0.04, top_y - 0.155, lumi)
            keep.append(lat_l)
        return

    if inside_lhcb:
        lat_e = ROOT.TLatex()
        lat_e.SetNDC(True)
        lat_e.SetTextFont(132)
        lat_e.SetTextSize(size * 1.25)
        lat_e.DrawLatex(left + 0.04, top_y - 0.10, f"#bf{{{experiment}}}")
        keep.append(lat_e)
        if status:
            lat_s = ROOT.TLatex()
            lat_s.SetNDC(True)
            lat_s.SetTextFont(132)
            lat_s.SetTextSize(size * 0.96)
            lat_s.DrawLatex(left + 0.04, top_y - 0.165, status)
            keep.append(lat_s)
        if lumi:
            lat_l = ROOT.TLatex()
            lat_l.SetNDC(True)
            lat_l.SetTextFont(132)
            lat_l.SetTextAlign(31)
            lat_l.SetTextSize(size * 0.92)
            lat_l.DrawLatex(right, top_y, lumi)
            keep.append(lat_l)
        return

    if experiment:
        lat_e = ROOT.TLatex()
        lat_e.SetNDC(True)
        lat_e.SetTextFont(bold_font if experiment != "ATLAS" else 72)
        lat_e.SetTextAlign(11)
        lat_e.SetTextSize(size * 1.15)
        lat_e.DrawLatex(left, top_y, experiment)
        keep.append(lat_e)
        if status:
            lat_s = ROOT.TLatex()
            lat_s.SetNDC(True)
            lat_s.SetTextFont(ital_font if experiment == "CMS" else font)
            lat_s.SetTextAlign(11)
            lat_s.SetTextSize(size * 0.96)
            dx = 0.090 if experiment == "CMS" else 0.135
            lat_s.DrawLatex(left + dx, top_y, status)
            keep.append(lat_s)
    if lumi:
        lat_l = ROOT.TLatex()
        lat_l.SetNDC(True)
        lat_l.SetTextFont(font)
        lat_l.SetTextAlign(31)
        lat_l.SetTextSize(size * 0.90)
        lat_l.DrawLatex(right, top_y, lumi)
        keep.append(lat_l)


def save_root_canvas(canvas: Any, *, include_pdf: bool = True) -> tuple[bytes, bytes]:
    """Save a ROOT TCanvas to PNG (and optionally PDF) bytes via a temporary directory."""
    with tempfile.TemporaryDirectory(prefix="hep_fig_root_") as td:
        png_path = Path(td) / "plot.png"
        canvas.Update()
        canvas.SaveAs(str(png_path))
        png_bytes = png_path.read_bytes()
        pdf_bytes = b""
        if include_pdf:
            pdf_path = Path(td) / "plot.pdf"
            canvas.SaveAs(str(pdf_path))
            pdf_bytes = pdf_path.read_bytes()
    canvas.Close()
    return png_bytes, pdf_bytes


# ---------------------------------------------------------------------------
# Group A: Simple 1D & 2D histograms (linear, log-y, log-x+log-y, linear-z, log-z)
# ---------------------------------------------------------------------------


def render_root_simple_hist1d_linear(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_hist1d_lin"), "", 900, 680)
    c.SetMargin(0.14, 0.04, 0.13, 0.09)

    h_fill = _make_th1d_from_edges(
        ROOT,
        "z_peak_fill",
        d["edges"],
        d["values"],
        d["errors"],
        x_title="m(#mu^{+}#mu^{#minus}) [GeV]",
        y_title="Events / 2 GeV",
    )
    h_fill.SetLineColor(_root_color(ROOT, "#1F5A99"))
    h_fill.SetLineWidth(2)
    h_fill.SetFillColor(_root_color(ROOT, "#C8DFF5"))
    h_fill.SetMaximum(520.0)
    h_fill.SetMinimum(0.0)
    h_fill.GetXaxis().SetTitleSize(0.048)
    h_fill.GetXaxis().SetLabelSize(0.042)
    h_fill.GetXaxis().SetTitleOffset(1.15)
    h_fill.GetYaxis().SetTitleSize(0.048)
    h_fill.GetYaxis().SetLabelSize(0.042)
    h_fill.GetYaxis().SetTitleOffset(1.30)
    h_fill.Draw("HIST")
    keep.append(h_fill)

    h_err = h_fill.Clone(_uid("z_peak_err"))
    h_err.SetDirectory(0)
    h_err.SetFillStyle(0)
    h_err.SetLineColor(_root_color(ROOT, "#1F5A99"))
    h_err.SetLineWidth(2)
    h_err.SetMarkerStyle(0)
    h_err.Draw("E1 SAME")
    keep.append(h_err)

    leg = ROOT.TLegend(0.57, 0.77, 0.93, 0.87)
    leg.SetTextSize(0.040)
    leg.AddEntry(h_fill, "Z #rightarrow #mu^{+}#mu^{#minus} (MC)", "fl")
    leg.Draw()
    keep.append(leg)

    _draw_header(ROOT, keep, experiment="CMS", status="Preliminary", lumi="138 fb^{-1} (13 TeV)")
    c.RedrawAxis()
    return c, keep


def render_root_simple_hist1d_logy(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_hist1d_logy"), "", 900, 680)
    c.SetMargin(0.14, 0.04, 0.13, 0.09)
    c.SetLogy(1)

    h = _make_th1d_from_edges(
        ROOT,
        "jet_pt",
        d["edges"],
        d["values"],
        d["errors"],
        x_title="Leading jet p_{T} [GeV]",
        y_title="Events / 20 GeV",
    )
    h.SetLineColor(_root_color(ROOT, "#1F5A99"))
    h.SetLineWidth(2)
    h.SetFillColor(_root_color(ROOT, "#D5E6F7"))
    h.SetMinimum(0.3)
    h.SetMaximum(2.5e4)
    h.GetXaxis().SetTitleSize(0.048)
    h.GetXaxis().SetLabelSize(0.042)
    h.GetXaxis().SetTitleOffset(1.15)
    h.GetYaxis().SetTitleSize(0.048)
    h.GetYaxis().SetLabelSize(0.042)
    h.GetYaxis().SetTitleOffset(1.25)
    h.Draw("HIST")
    keep.append(h)

    h_err = h.Clone(_uid("jet_pt_err"))
    h_err.SetDirectory(0)
    h_err.SetFillStyle(0)
    h_err.SetLineColor(_root_color(ROOT, "#1F5A99"))
    h_err.SetLineWidth(2)
    h_err.SetMarkerStyle(0)
    h_err.Draw("E1 SAME")
    keep.append(h_err)

    leg = ROOT.TLegend(0.55, 0.77, 0.93, 0.87)
    leg.SetTextSize(0.040)
    leg.AddEntry(h, "Inclusive jets (anti-k_{T})", "fl")
    leg.Draw()
    keep.append(leg)

    _draw_header(ROOT, keep, experiment="CMS", status="Preliminary", lumi="138 fb^{-1} (13 TeV)")
    c.RedrawAxis()
    return c, keep


def render_root_spectrum_logx_logy(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_logxy"), "", 900, 680)
    c.SetMargin(0.14, 0.04, 0.13, 0.09)
    c.SetLogx(1)
    c.SetLogy(1)
    c.SetGridx(1)
    c.SetGridy(1)

    edges = d["edges"]
    h_th = _make_th1d_from_edges(
        ROOT,
        "nlo_pqcd",
        edges,
        d["theory"],
        d["theory_err"],
        x_title="Jet p_{T} [GeV]",
        y_title="d#sigma / dp_{T} [pb / GeV]",
    )
    h_th.SetLineColor(_root_color(ROOT, "#3F90DA"))
    h_th.SetLineWidth(2)
    h_th.SetFillColor(_root_color(ROOT, "#C8DFF5"))
    h_th.SetMinimum(2e-3)
    h_th.SetMaximum(1.5e6)
    h_th.GetXaxis().SetMoreLogLabels(False)
    h_th.GetXaxis().SetTitleSize(0.048)
    h_th.GetXaxis().SetLabelSize(0.042)
    h_th.GetXaxis().SetTitleOffset(1.15)
    h_th.GetYaxis().SetTitleSize(0.048)
    h_th.GetYaxis().SetLabelSize(0.042)
    h_th.GetYaxis().SetTitleOffset(1.25)

    # Frame first so theory error band + step outline + data points layer cleanly
    h_frame = h_th.Clone(_uid("logxy_frame"))
    h_frame.SetDirectory(0)
    h_frame.Reset()
    h_frame.SetMinimum(2e-3)
    h_frame.SetMaximum(1.5e6)
    h_frame.Draw("AXIS")
    keep.append(h_frame)

    h_band = h_th.Clone(_uid("nlo_band"))
    h_band.SetDirectory(0)
    h_band.SetFillColor(_root_color(ROOT, "#C8DFF5"))
    h_band.SetLineColor(_root_color(ROOT, "#3F90DA"))
    h_band.SetMarkerSize(0)
    h_band.Draw("E2 SAME")
    keep.append(h_band)

    h_line = h_th.Clone(_uid("nlo_line"))
    h_line.SetDirectory(0)
    h_line.SetFillStyle(0)
    h_line.SetLineColor(_root_color(ROOT, "#3F90DA"))
    h_line.SetLineWidth(2)
    h_line.Draw("HIST SAME")
    keep.append(h_line)

    n = len(d["data"])
    g_data = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        xc = 0.5 * (edges[i] + edges[i + 1])
        ex = 0.5 * (edges[i + 1] - edges[i])
        y = float(d["data"][i])
        ey = float(d["data_err"][i])
        g_data.SetPoint(i, xc, y)
        g_data.SetPointError(i, ex, ex, min(ey, 0.9 * y), ey)
    g_data.SetMarkerStyle(20)
    g_data.SetMarkerSize(1.05)
    g_data.SetMarkerColor(ROOT.kBlack)
    g_data.SetLineColor(ROOT.kBlack)
    g_data.SetLineWidth(2)
    g_data.Draw("PZ SAME")
    keep.append(g_data)

    leg = ROOT.TLegend(0.55, 0.72, 0.93, 0.87)
    leg.SetTextSize(0.039)
    leg.AddEntry(g_data, "Data (|y| < 0.5)", "pe")
    leg.AddEntry(h_band, "NLO pQCD #pm scale", "lf")
    leg.Draw()
    keep.append(leg)

    _draw_header(ROOT, keep, experiment="CMS", status="Preliminary", lumi="138 fb^{-1} (13 TeV)")
    c.RedrawAxis()
    return c, keep


def render_root_hist2d_linear_colz(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    _set_root_viridis(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_h2d_lin"), "", 900, 720)
    c.SetMargin(0.13, 0.19, 0.13, 0.09)

    h2 = _make_th2d_from_edges(
        ROOT,
        "h2d_lin",
        d["x_edges"],
        d["y_edges"],
        d["values"],
        x_title="#Delta#eta(j_{1}, j_{2})",
        y_title="#Delta#phi(j_{1}, j_{2}) [rad]",
        z_title="Events / bin",
    )
    h2.SetMinimum(0.0)
    h2.SetMaximum(120.0)
    h2.GetXaxis().SetTitleSize(0.046)
    h2.GetXaxis().SetLabelSize(0.040)
    h2.GetXaxis().SetTitleOffset(1.15)
    h2.GetYaxis().SetTitleSize(0.046)
    h2.GetYaxis().SetLabelSize(0.040)
    h2.GetYaxis().SetTitleOffset(1.20)
    h2.GetZaxis().SetTitleSize(0.044)
    h2.GetZaxis().SetLabelSize(0.038)
    h2.GetZaxis().SetTitleOffset(1.30)
    h2.Draw("COLZ")
    keep.append(h2)

    _draw_header(
        ROOT,
        keep,
        experiment="CMS",
        status="Preliminary",
        lumi="138 fb^{-1} (13 TeV)",
        left=0.13,
        right=0.81,
        top_y=0.935,
    )
    c.RedrawAxis()
    return c, keep


def render_root_hist2d_logz_colz(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    _set_root_viridis(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_h2d_logz"), "", 900, 720)
    c.SetMargin(0.13, 0.19, 0.13, 0.09)
    c.SetLogz(1)

    h2 = _make_th2d_from_edges(
        ROOT,
        "h2d_logz",
        d["x_edges"],
        d["y_edges"],
        d["values"],
        x_title="Leading jet p_{T,1} [GeV]",
        y_title="Subleading jet p_{T,2} [GeV]",
        z_title="Events / bin",
    )
    h2.SetMinimum(0.8)
    h2.SetMaximum(1.5e4)
    h2.GetXaxis().SetTitleSize(0.046)
    h2.GetXaxis().SetLabelSize(0.040)
    h2.GetXaxis().SetTitleOffset(1.15)
    h2.GetYaxis().SetTitleSize(0.046)
    h2.GetYaxis().SetLabelSize(0.040)
    h2.GetYaxis().SetTitleOffset(1.25)
    h2.GetZaxis().SetTitleSize(0.044)
    h2.GetZaxis().SetLabelSize(0.038)
    h2.GetZaxis().SetTitleOffset(1.35)
    h2.Draw("COLZ")
    keep.append(h2)

    _draw_header(
        ROOT,
        keep,
        experiment="CMS",
        status="Preliminary",
        lumi="138 fb^{-1} (13 TeV)",
        left=0.13,
        right=0.81,
        top_y=0.935,
    )
    c.RedrawAxis()
    return c, keep


# ---------------------------------------------------------------------------
# Group B & C: Multi-pad stacks, overlays, contours, limits, matrices, fits
# ---------------------------------------------------------------------------


def render_root_hist_data_mc_cms(
    d: dict[str, Any], garwood_fn: Any
) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_datamc"), "", 900, 780)

    p1 = ROOT.TPad(_uid("p1"), "", 0.0, 0.30, 1.0, 1.0)
    p1.SetMargin(0.14, 0.04, 0.03, 0.11)
    p1.SetLogy(1)
    p2 = ROOT.TPad(_uid("p2"), "", 0.0, 0.0, 1.0, 0.30)
    p2.SetMargin(0.14, 0.04, 0.34, 0.04)
    p1.Draw()
    p2.Draw()
    keep.extend([p1, p2])

    edges = d["edges"]
    n = len(edges) - 1
    total = [0.0] * n
    for _, vals, _ in d["backgrounds"]:
        for i, v in enumerate(vals):
            total[i] += v

    p1.cd()
    h_frame = _make_th1d_from_edges(
        ROOT, "dmc_frame", edges, [0.0] * n, y_title="Events / bin"
    )
    h_frame.SetMinimum(0.2)
    h_frame.SetMaximum(4e3)
    h_frame.GetXaxis().SetLabelSize(0.0)
    h_frame.GetYaxis().SetTitleSize(0.062)
    h_frame.GetYaxis().SetLabelSize(0.054)
    h_frame.GetYaxis().SetTitleOffset(1.00)
    h_frame.Draw("AXIS")
    keep.append(h_frame)

    hs = ROOT.THStack(_uid("hs_dmc"), "")
    bkg_hists: list[tuple[str, Any]] = []
    for (_, vals, hex_col), lbl in zip(d["backgrounds"], d["bkg_labels_root"]):
        hb = _make_th1d_from_edges(ROOT, f"bkg_{lbl}", edges, vals)
        hb.SetFillColor(_root_color(ROOT, hex_col))
        hb.SetLineColor(ROOT.kBlack)
        hb.SetLineWidth(1)
        hs.Add(hb)
        bkg_hists.append((lbl, hb))
        keep.append(hb)
    hs.Draw("HIST SAME")
    keep.append(hs)

    # Hatched SM total uncertainty band
    g_unc = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        xc = 0.5 * (edges[i] + edges[i + 1])
        ex = 0.5 * (edges[i + 1] - edges[i])
        g_unc.SetPoint(i, xc, total[i])
        g_unc.SetPointError(i, ex, ex, min(d["bkg_err"][i], total[i] * 0.99), d["bkg_err"][i])
    g_unc.SetFillColor(_root_color(ROOT, "#333333"))
    g_unc.SetFillStyle(3354)
    g_unc.SetLineWidth(0)
    g_unc.Draw("E2 SAME")
    keep.append(g_unc)

    # Signal overlay
    h_sig = _make_th1d_from_edges(ROOT, "sig_dmc", edges, d["signal"])
    h_sig.SetLineColor(_root_color(ROOT, "#BD1F01"))
    h_sig.SetLineWidth(3)
    h_sig.SetLineStyle(7)
    h_sig.SetFillStyle(0)
    h_sig.Draw("HIST SAME")
    keep.append(h_sig)

    # Garwood Poisson Data
    elo, ehi = garwood_fn(d["data"])
    g_data = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        xc = 0.5 * (edges[i] + edges[i + 1])
        ex = 0.5 * (edges[i + 1] - edges[i])
        g_data.SetPoint(i, xc, d["data"][i])
        g_data.SetPointError(i, ex, ex, elo[i], ehi[i])
    g_data.SetMarkerStyle(20)
    g_data.SetMarkerSize(1.05)
    g_data.SetMarkerColor(ROOT.kBlack)
    g_data.SetLineColor(ROOT.kBlack)
    g_data.SetLineWidth(2)
    g_data.Draw("PZ SAME")
    keep.append(g_data)

    leg = ROOT.TLegend(0.45, 0.58, 0.93, 0.85)
    leg.SetNColumns(2)
    leg.SetTextSize(0.044)
    leg.AddEntry(g_data, "Data", "pe")
    for lbl, hb in reversed(bkg_hists):
        leg.AddEntry(hb, lbl, "f")
    leg.AddEntry(g_unc, "SM unc.", "f")
    leg.AddEntry(h_sig, "m(#tilde{#chi}) = 400 GeV", "l")
    leg.Draw()
    keep.append(leg)

    _draw_header(
        ROOT, keep, experiment="CMS", status="Preliminary", lumi="138 fb^{-1} (13 TeV)", top_y=0.92, size=0.058
    )
    p1.RedrawAxis()

    # Ratio pad
    p2.cd()
    h_rframe = _make_th1d_from_edges(
        ROOT, "dmc_rframe", edges, [0.0] * n, x_title="p_{T}^{miss} [GeV]", y_title="Data / Pred."
    )
    h_rframe.SetMinimum(0.0)
    h_rframe.SetMaximum(2.2)
    h_rframe.GetXaxis().SetTitleSize(0.145)
    h_rframe.GetXaxis().SetLabelSize(0.125)
    h_rframe.GetXaxis().SetTitleOffset(1.05)
    h_rframe.GetYaxis().SetTitleSize(0.135)
    h_rframe.GetYaxis().SetLabelSize(0.115)
    h_rframe.GetYaxis().SetTitleOffset(0.46)
    h_rframe.GetYaxis().SetNdivisions(505)
    h_rframe.Draw("AXIS")
    keep.append(h_rframe)

    g_runc = ROOT.TGraphAsymmErrors(n)
    g_rdat = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        xc = 0.5 * (edges[i] + edges[i + 1])
        ex = 0.5 * (edges[i + 1] - edges[i])
        rel = d["bkg_err"][i] / total[i] if total[i] > 0 else 0.0
        g_runc.SetPoint(i, xc, 1.0)
        g_runc.SetPointError(i, ex, ex, rel, rel)
        g_rdat.SetPoint(i, xc, d["data"][i] / total[i])
        g_rdat.SetPointError(i, ex, ex, elo[i] / total[i], ehi[i] / total[i])
    g_runc.SetFillColor(_root_color(ROOT, "#333333"))
    g_runc.SetFillStyle(3354)
    g_runc.SetLineWidth(0)
    g_runc.Draw("E2 SAME")
    keep.append(g_runc)

    line1 = ROOT.TLine(edges[0], 1.0, edges[-1], 1.0)
    line1.SetLineStyle(2)
    line1.SetLineColor(_root_color(ROOT, "#666666"))
    line1.Draw()
    keep.append(line1)

    g_rdat.SetMarkerStyle(20)
    g_rdat.SetMarkerSize(1.0)
    g_rdat.SetMarkerColor(ROOT.kBlack)
    g_rdat.SetLineColor(ROOT.kBlack)
    g_rdat.SetLineWidth(2)
    g_rdat.Draw("PZ SAME")
    keep.append(g_rdat)
    p2.RedrawAxis()

    return c, keep


def render_root_hist_overlay_atlas(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_ovl"), "", 900, 780)

    p1 = ROOT.TPad(_uid("p1"), "", 0.0, 0.30, 1.0, 1.0)
    p1.SetMargin(0.14, 0.04, 0.03, 0.08)
    p2 = ROOT.TPad(_uid("p2"), "", 0.0, 0.0, 1.0, 0.30)
    p2.SetMargin(0.14, 0.04, 0.34, 0.04)
    p1.Draw()
    p2.Draw()
    keep.extend([p1, p2])

    edges = d["edges"]
    n = len(edges) - 1

    p1.cd()
    h_frame = _make_th1d_from_edges(ROOT, "ovl_frame", edges, [0.0] * n, y_title="Events / bin")
    h_frame.SetMinimum(0.0)
    h_frame.SetMaximum(235.0)
    h_frame.GetXaxis().SetLabelSize(0.0)
    h_frame.GetYaxis().SetTitleSize(0.062)
    h_frame.GetYaxis().SetLabelSize(0.054)
    h_frame.GetYaxis().SetTitleOffset(1.00)
    h_frame.Draw("AXIS")
    keep.append(h_frame)

    h_band = _make_th1d_from_edges(ROOT, "ovl_nom_band", edges, d["nominal"], d["nom_err"])
    h_band.SetFillColor(_root_color(ROOT, "#C5E0F2"))
    h_band.SetLineColor(_root_color(ROOT, "#0072B2"))
    h_band.SetLineWidth(3)
    h_band.SetMarkerSize(0)
    h_band.Draw("E2 SAME")
    keep.append(h_band)

    h_nom = _make_th1d_from_edges(ROOT, "ovl_nom", edges, d["nominal"])
    h_nom.SetLineColor(_root_color(ROOT, "#0072B2"))
    h_nom.SetLineWidth(3)
    h_nom.SetFillStyle(0)
    h_nom.Draw("HIST SAME")
    keep.append(h_nom)

    h_up = _make_th1d_from_edges(ROOT, "ovl_up", edges, d["jes_up"])
    h_up.SetLineColor(_root_color(ROOT, "#D55E00"))
    h_up.SetLineWidth(3)
    h_up.SetLineStyle(7)
    h_up.SetFillStyle(0)
    h_up.Draw("HIST SAME")
    keep.append(h_up)

    h_dn = _make_th1d_from_edges(ROOT, "ovl_dn", edges, d["jes_dn"])
    h_dn.SetLineColor(_root_color(ROOT, "#009E73"))
    h_dn.SetLineWidth(3)
    h_dn.SetLineStyle(3)
    h_dn.SetFillStyle(0)
    h_dn.Draw("HIST SAME")
    keep.append(h_dn)

    leg = ROOT.TLegend(0.58, 0.62, 0.92, 0.87)
    leg.SetTextSize(0.048)
    leg.AddEntry(h_band, "Nominal", "lf")
    leg.AddEntry(h_up, "JES +1#sigma", "l")
    leg.AddEntry(h_dn, "JES #minus1#sigma", "l")
    leg.Draw()
    keep.append(leg)

    _draw_header(
        ROOT,
        keep,
        experiment="ATLAS",
        status="Internal",
        lumi="#sqrt{s} = 13 TeV, 140 fb^{-1}",
        inside_atlas=True,
        top_y=0.92,
        size=0.054,
    )
    p1.RedrawAxis()

    p2.cd()
    h_rf = _make_th1d_from_edges(
        ROOT, "ovl_rf", edges, [0.0] * n, x_title="m_{T} [GeV]", y_title="Var. / Nom."
    )
    h_rf.SetMinimum(0.75)
    h_rf.SetMaximum(1.25)
    h_rf.GetXaxis().SetTitleSize(0.145)
    h_rf.GetXaxis().SetLabelSize(0.125)
    h_rf.GetXaxis().SetTitleOffset(1.05)
    h_rf.GetYaxis().SetTitleSize(0.135)
    h_rf.GetYaxis().SetLabelSize(0.115)
    h_rf.GetYaxis().SetTitleOffset(0.46)
    h_rf.GetYaxis().SetNdivisions(505)
    h_rf.Draw("AXIS")
    keep.append(h_rf)

    g_rband = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        xc = 0.5 * (edges[i] + edges[i + 1])
        ex = 0.5 * (edges[i + 1] - edges[i])
        rel = d["nom_err"][i] / d["nominal"][i]
        g_rband.SetPoint(i, xc, 1.0)
        g_rband.SetPointError(i, ex, ex, rel, rel)
    g_rband.SetFillColor(_root_color(ROOT, "#C5E0F2"))
    g_rband.SetLineWidth(0)
    g_rband.Draw("E2 SAME")
    keep.append(g_rband)

    line1 = ROOT.TLine(edges[0], 1.0, edges[-1], 1.0)
    line1.SetLineStyle(2)
    line1.SetLineColor(_root_color(ROOT, "#666666"))
    line1.Draw()
    keep.append(line1)

    h_rup = _make_th1d_from_edges(
        ROOT, "ovl_rup", edges, [u / v for u, v in zip(d["jes_up"], d["nominal"])]
    )
    h_rup.SetLineColor(_root_color(ROOT, "#D55E00"))
    h_rup.SetLineWidth(3)
    h_rup.SetLineStyle(7)
    h_rup.Draw("HIST SAME")
    keep.append(h_rup)

    h_rdn = _make_th1d_from_edges(
        ROOT, "ovl_rdn", edges, [dn / v for dn, v in zip(d["jes_dn"], d["nominal"])]
    )
    h_rdn.SetLineColor(_root_color(ROOT, "#009E73"))
    h_rdn.SetLineWidth(3)
    h_rdn.SetLineStyle(3)
    h_rdn.Draw("HIST SAME")
    keep.append(h_rdn)
    p2.RedrawAxis()

    return c, keep


def render_root_hist2d_contours_atlas(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    _set_root_viridis(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_h2d_cont"), "", 900, 720)
    c.SetMargin(0.13, 0.19, 0.13, 0.09)

    h2 = _make_th2d_from_edges(
        ROOT,
        "h2d_cont",
        d["x_edges"],
        d["y_edges"],
        d["values"],
        x_title="m(#tilde{g}) [GeV]",
        y_title="m(#tilde{#chi}_{1}^{0}) [GeV]",
        z_title="Expected events",
    )
    h2.SetMinimum(0.0)
    h2.SetMaximum(95.0)
    h2.GetXaxis().SetTitleSize(0.046)
    h2.GetXaxis().SetLabelSize(0.040)
    h2.GetXaxis().SetTitleOffset(1.15)
    h2.GetYaxis().SetTitleSize(0.046)
    h2.GetYaxis().SetLabelSize(0.040)
    h2.GetYaxis().SetTitleOffset(1.25)
    h2.GetZaxis().SetTitleSize(0.044)
    h2.GetZaxis().SetLabelSize(0.038)
    h2.GetZaxis().SetTitleOffset(1.28)
    h2.Draw("COLZ")
    keep.append(h2)

    h_cont = h2.Clone(_uid("h2d_cont_lines"))
    h_cont.SetDirectory(0)
    levels = array.array("d", [float(lv) for lv in d["levels"]])
    h_cont.SetContour(len(levels), levels)
    h_cont.SetLineColor(ROOT.kWhite)
    h_cont.SetLineWidth(2)
    h_cont.Draw("CONT3 SAME")
    keep.append(h_cont)

    _draw_header(
        ROOT,
        keep,
        experiment="ATLAS",
        status="Simulation Internal",
        lumi="#sqrt{s} = 13 TeV, 140 fb^{-1}",
        left=0.13,
        right=0.81,
        top_y=0.935,
    )
    c.RedrawAxis()
    return c, keep


def render_root_brazil_limits_cms(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_brazil"), "", 900, 680)
    c.SetMargin(0.14, 0.04, 0.13, 0.09)
    c.SetLogy(1)

    xs = d["x"]
    n = len(xs)

    h_frame = ROOT.TH1D(
        _uid("br_frame"),
        ";m_{X} [GeV];95% CL upper limit on #sigma [pb]",
        10,
        xs[0],
        xs[-1],
    )
    h_frame.SetDirectory(0)
    h_frame.SetMinimum(0.01)
    h_frame.SetMaximum(30.0)
    h_frame.GetXaxis().SetTitleSize(0.048)
    h_frame.GetXaxis().SetLabelSize(0.042)
    h_frame.GetXaxis().SetTitleOffset(1.15)
    h_frame.GetYaxis().SetTitleSize(0.048)
    h_frame.GetYaxis().SetLabelSize(0.042)
    h_frame.GetYaxis().SetTitleOffset(1.25)
    h_frame.Draw("AXIS")
    keep.append(h_frame)

    g2 = ROOT.TGraphAsymmErrors(n)
    g1 = ROOT.TGraphAsymmErrors(n)
    gexp = ROOT.TGraph(n)
    gobs = ROOT.TGraph(n)
    gth = ROOT.TGraph(n)
    for i in range(n):
        x = float(xs[i])
        e = float(d["exp"][i])
        g2.SetPoint(i, x, e)
        g2.SetPointError(i, 0.0, 0.0, e - d["exp_m2"][i], d["exp_p2"][i] - e)
        g1.SetPoint(i, x, e)
        g1.SetPointError(i, 0.0, 0.0, e - d["exp_m1"][i], d["exp_p1"][i] - e)
        gexp.SetPoint(i, x, e)
        gobs.SetPoint(i, x, float(d["obs"][i]))
        gth.SetPoint(i, x, float(d["theory"][i]))

    g2.SetFillColor(_root_color(ROOT, "#F5D33F"))
    g2.SetLineWidth(0)
    g2.Draw("3 SAME")

    g1.SetFillColor(_root_color(ROOT, "#60BA64"))
    g1.SetLineWidth(0)
    g1.Draw("3 SAME")

    gexp.SetLineColor(ROOT.kBlack)
    gexp.SetLineWidth(2)
    gexp.SetLineStyle(7)
    gexp.Draw("L SAME")

    gobs.SetLineColor(ROOT.kBlack)
    gobs.SetLineWidth(2)
    gobs.SetMarkerStyle(20)
    gobs.SetMarkerSize(0.95)
    gobs.SetMarkerColor(ROOT.kBlack)
    gobs.Draw("LP SAME")

    gth.SetLineColor(_root_color(ROOT, "#BD1F01"))
    gth.SetLineWidth(2)
    gth.Draw("L SAME")
    keep.extend([g2, g1, gexp, gobs, gth])

    leg = ROOT.TLegend(0.55, 0.60, 0.93, 0.87)
    leg.SetTextSize(0.036)
    leg.AddEntry(gobs, "Observed", "lp")
    leg.AddEntry(gexp, "Median expected", "l")
    leg.AddEntry(g1, "68% expected", "f")
    leg.AddEntry(g2, "95% expected", "f")
    leg.AddEntry(gth, "Theory prediction", "l")
    leg.Draw()
    keep.append(leg)

    _draw_header(ROOT, keep, experiment="CMS", status="Preliminary", lumi="138 fb^{-1} (13 TeV)")
    c.RedrawAxis()
    return c, keep


def render_root_correlation_matrix_cms(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    _set_root_rdbu(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_corr"), "", 900, 740)
    c.SetMargin(0.18, 0.19, 0.18, 0.09)

    labels = d["labels"]
    n = len(labels)
    h2 = ROOT.TH2D(_uid("h_corr"), ";;;Correlation #rho", n, 0, n, n, 0, n)
    h2.SetDirectory(0)
    for i, lbl in enumerate(labels, start=1):
        h2.GetXaxis().SetBinLabel(i, lbl)
        h2.GetYaxis().SetBinLabel(n - i + 1, lbl)
    for iy_top in range(n):
        for ix in range(n):
            val = float(d["values"][iy_top][ix])
            h2.SetBinContent(ix + 1, n - iy_top, val)

    h2.SetMinimum(-1.0)
    h2.SetMaximum(1.0)
    h2.GetXaxis().SetLabelSize(0.044)
    h2.GetXaxis().LabelsOption("d")
    h2.GetYaxis().SetLabelSize(0.044)
    h2.GetZaxis().SetTitleSize(0.044)
    h2.GetZaxis().SetLabelSize(0.038)
    h2.GetZaxis().SetTitleOffset(1.30)
    h2.Draw("COLZ")
    keep.append(h2)

    # Contrast-aware cell text matching hep-fig and mplhep
    lat = ROOT.TLatex()
    lat.SetTextFont(42)
    lat.SetTextAlign(22)
    lat.SetTextSize(0.036)
    for iy_top in range(n):
        for ix in range(n):
            val = float(d["values"][iy_top][ix])
            lat.SetTextColor(ROOT.kWhite if abs(val) > 0.55 else ROOT.kBlack)
            lat.DrawLatex(ix + 0.5, (n - iy_top) - 0.5, f"{val:.2f}")
    keep.append(lat)

    _draw_header(
        ROOT,
        keep,
        experiment="CMS",
        status="Preliminary",
        lumi="138 fb^{-1} (13 TeV)",
        left=0.18,
        right=0.81,
        top_y=0.935,
    )
    c.RedrawAxis()
    return c, keep


def render_root_efficiency_turnon_cms(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_eff"), "", 900, 780)

    p1 = ROOT.TPad(_uid("p1"), "", 0.0, 0.30, 1.0, 1.0)
    p1.SetMargin(0.14, 0.04, 0.03, 0.11)
    p2 = ROOT.TPad(_uid("p2"), "", 0.0, 0.0, 1.0, 0.30)
    p2.SetMargin(0.14, 0.04, 0.34, 0.04)
    p1.Draw()
    p2.Draw()
    keep.extend([p1, p2])

    edges = d["edges"]
    n = len(edges) - 1

    # Build genuine unweighted ROOT.TEfficiency objects (exact 68.27% CL Clopper-Pearson!)
    h_mc_p = _make_th1d_from_edges(
        ROOT, "mc_pass", edges, [float(v) for v in d["mc_passed"]], sumw2=False
    )
    h_mc_t = _make_th1d_from_edges(
        ROOT, "mc_tot", edges, [float(v) for v in d["mc_total"]], sumw2=False
    )
    h_da_p = _make_th1d_from_edges(
        ROOT, "da_pass", edges, [float(v) for v in d["data_passed"]], sumw2=False
    )
    h_da_t = _make_th1d_from_edges(
        ROOT, "da_tot", edges, [float(v) for v in d["data_total"]], sumw2=False
    )
    eff_mc = ROOT.TEfficiency(h_mc_p, h_mc_t)
    eff_mc.SetStatisticOption(ROOT.TEfficiency.kFCP)
    eff_mc.SetConfidenceLevel(0.682689492137086)
    eff_da = ROOT.TEfficiency(h_da_p, h_da_t)
    eff_da.SetStatisticOption(ROOT.TEfficiency.kFCP)
    eff_da.SetConfidenceLevel(0.682689492137086)
    keep.extend([h_mc_p, h_mc_t, h_da_p, h_da_t, eff_mc, eff_da])

    p1.cd()
    h_frame = _make_th1d_from_edges(
        ROOT, "eff_frame", edges, [0.0] * n, y_title="Trigger efficiency"
    )
    h_frame.SetMinimum(0.0)
    h_frame.SetMaximum(1.22)
    h_frame.GetXaxis().SetLabelSize(0.0)
    h_frame.GetYaxis().SetTitleSize(0.062)
    h_frame.GetYaxis().SetLabelSize(0.054)
    h_frame.GetYaxis().SetTitleOffset(1.00)
    h_frame.Draw("AXIS")
    keep.append(h_frame)

    line_top = ROOT.TLine(edges[0], 1.0, edges[-1], 1.0)
    line_top.SetLineStyle(2)
    line_top.SetLineColor(_root_color(ROOT, "#888888"))
    line_top.Draw()
    keep.append(line_top)

    g_mc = eff_mc.CreateGraph()
    g_mc.SetLineColor(_root_color(ROOT, "#3F90DA"))
    g_mc.SetLineWidth(2)
    g_mc.SetMarkerStyle(25)
    g_mc.SetMarkerSize(1.05)
    g_mc.SetMarkerColor(_root_color(ROOT, "#3F90DA"))
    g_mc.Draw("PZ SAME")

    g_da = eff_da.CreateGraph()
    g_da.SetLineColor(ROOT.kBlack)
    g_da.SetLineWidth(2)
    g_da.SetMarkerStyle(20)
    g_da.SetMarkerSize(1.05)
    g_da.SetMarkerColor(ROOT.kBlack)
    g_da.Draw("PZ SAME")
    keep.extend([g_mc, g_da])

    leg = ROOT.TLegend(0.56, 0.14, 0.93, 0.34)
    leg.SetTextSize(0.048)
    leg.AddEntry(g_mc, "MC simulation", "pe")
    leg.AddEntry(g_da, "Data", "pe")
    leg.Draw()
    keep.append(leg)

    _draw_header(
        ROOT, keep, experiment="CMS", status="Preliminary", lumi="138 fb^{-1} (13 TeV)", top_y=0.92, size=0.058
    )
    p1.RedrawAxis()

    # Ratio pad: Data / MC
    p2.cd()
    h_rf = _make_th1d_from_edges(
        ROOT, "eff_rf", edges, [0.0] * n, x_title="Leading lepton p_{T} [GeV]", y_title="Data / MC"
    )
    h_rf.SetMinimum(0.75)
    h_rf.SetMaximum(1.25)
    h_rf.GetXaxis().SetTitleSize(0.145)
    h_rf.GetXaxis().SetLabelSize(0.125)
    h_rf.GetXaxis().SetTitleOffset(1.05)
    h_rf.GetYaxis().SetTitleSize(0.135)
    h_rf.GetYaxis().SetLabelSize(0.115)
    h_rf.GetYaxis().SetTitleOffset(0.46)
    h_rf.GetYaxis().SetNdivisions(505)
    h_rf.Draw("AXIS")
    keep.append(h_rf)

    line1 = ROOT.TLine(edges[0], 1.0, edges[-1], 1.0)
    line1.SetLineStyle(2)
    line1.SetLineColor(_root_color(ROOT, "#666666"))
    line1.Draw()
    keep.append(line1)

    g_rat = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        xc = 0.5 * (edges[i] + edges[i + 1])
        ex = 0.5 * (edges[i + 1] - edges[i])
        pm = eff_mc.GetEfficiency(i + 1)
        pd = eff_da.GetEfficiency(i + 1)
        mlo, mhi = eff_mc.GetEfficiencyErrorLow(i + 1), eff_mc.GetEfficiencyErrorUp(i + 1)
        dlo, dhi = eff_da.GetEfficiencyErrorLow(i + 1), eff_da.GetEfficiencyErrorUp(i + 1)
        r = pd / pm if pm > 0 else 1.0
        rlo = r * math.hypot(dlo / pd if pd > 0 else 0.0, mhi / pm if pm > 0 else 0.0)
        rhi = r * math.hypot(dhi / pd if pd > 0 else 0.0, mlo / pm if pm > 0 else 0.0)
        g_rat.SetPoint(i, xc, r)
        g_rat.SetPointError(i, ex, ex, rlo, rhi)
    g_rat.SetMarkerStyle(20)
    g_rat.SetMarkerSize(1.0)
    g_rat.SetMarkerColor(ROOT.kBlack)
    g_rat.SetLineColor(ROOT.kBlack)
    g_rat.SetLineWidth(2)
    g_rat.Draw("PZ SAME")
    keep.append(g_rat)
    p2.RedrawAxis()

    return c, keep


def render_root_forest_summary_cms(d: dict[str, Any]) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_forest"), "", 900, 680)
    c.SetMargin(0.16, 0.04, 0.13, 0.09)

    n = len(d["labels"])
    # Reserve 1 extra empty top bin for a clean non-overlapping legend bar
    h_frame = ROOT.TH2D(
        _uid("for_frame"),
        ";Signal strength #mu = #sigma / #sigma_{SM};",
        10,
        0.45,
        1.88,
        n + 1,
        0.0,
        float(n + 1),
    )
    h_frame.SetDirectory(0)
    for i, lbl in enumerate(d["labels_root"]):
        h_frame.GetYaxis().SetBinLabel(n - i, lbl)
    h_frame.GetYaxis().SetBinLabel(n + 1, "")
    h_frame.GetXaxis().SetTitleSize(0.048)
    h_frame.GetXaxis().SetLabelSize(0.042)
    h_frame.GetXaxis().SetTitleOffset(1.15)
    h_frame.GetYaxis().SetLabelSize(0.050)
    h_frame.GetYaxis().SetTickLength(0.0)
    h_frame.Draw("AXIS")
    keep.append(h_frame)

    # SM band 1.00 +/- 0.05 (green matching hep-fig and mplhep)
    sm_box = ROOT.TBox(0.95, 0.0, 1.05, float(n))
    sm_box.SetFillColor(_root_color(ROOT, "#D5EBD6"))
    sm_box.SetLineWidth(0)
    sm_box.Draw("SAME")
    keep.append(sm_box)

    sm_line = ROOT.TLine(1.0, 0.0, 1.0, float(n))
    sm_line.SetLineStyle(7)
    sm_line.SetLineWidth(2)
    sm_line.SetLineColor(_root_color(ROOT, "#2E7D32"))
    sm_line.Draw()
    keep.append(sm_line)

    # Divider above Combined row
    div = ROOT.TLine(0.45, 1.0, 1.88, 1.0)
    div.SetLineColor(_root_color(ROOT, "#BBBBBB"))
    div.SetLineWidth(1)
    div.Draw()
    keep.append(div)

    # Points + inner thick stat + outer capped total bars
    ROOT.gStyle.SetEndErrorSize(4)
    g_tot = ROOT.TGraphAsymmErrors(n - 1)
    g_stat = ROOT.TGraphAsymmErrors(n - 1)
    for i in range(n - 1):
        y = (n - 1 - i) + 0.5
        v = float(d["values"][i])
        g_tot.SetPoint(i, v, y)
        g_tot.SetPointError(i, d["tot_lo"][i], d["tot_hi"][i], 0.0, 0.0)
        g_stat.SetPoint(i, v, y)
        g_stat.SetPointError(i, d["stat_lo"][i], d["stat_hi"][i], 0.0, 0.0)

    g_tot.SetLineColor(ROOT.kBlack)
    g_tot.SetLineWidth(2)
    g_tot.SetMarkerStyle(20)
    g_tot.SetMarkerSize(1.05)
    g_tot.Draw("PE SAME")

    g_stat.SetLineColor(_root_color(ROOT, "#3F90DA"))
    g_stat.SetLineWidth(5)
    g_stat.SetMarkerStyle(20)
    g_stat.SetMarkerSize(1.05)
    g_stat.SetMarkerColor(ROOT.kBlack)
    g_stat.Draw("PZ SAME")
    keep.extend([g_tot, g_stat])

    # Combined row highlighted in red
    g_ctot = ROOT.TGraphAsymmErrors(1)
    g_ctot.SetPoint(0, d["values"][-1], 0.5)
    g_ctot.SetPointError(0, d["tot_lo"][-1], d["tot_hi"][-1], 0.0, 0.0)
    g_ctot.SetLineColor(_root_color(ROOT, "#BD1F01"))
    g_ctot.SetLineWidth(2)
    g_ctot.SetMarkerStyle(21)
    g_ctot.SetMarkerSize(1.15)
    g_ctot.SetMarkerColor(_root_color(ROOT, "#BD1F01"))
    g_ctot.Draw("PE SAME")

    g_cstat = ROOT.TGraphAsymmErrors(1)
    g_cstat.SetPoint(0, d["values"][-1], 0.5)
    g_cstat.SetPointError(0, d["stat_lo"][-1], d["stat_hi"][-1], 0.0, 0.0)
    g_cstat.SetLineColor(_root_color(ROOT, "#BD1F01"))
    g_cstat.SetLineWidth(5)
    g_cstat.SetMarkerStyle(21)
    g_cstat.SetMarkerSize(1.15)
    g_cstat.SetMarkerColor(_root_color(ROOT, "#BD1F01"))
    g_cstat.Draw("PZ SAME")
    keep.extend([g_ctot, g_cstat])

    # Right-aligned numeric values
    lat = ROOT.TLatex()
    lat.SetTextFont(42)
    lat.SetTextAlign(32)
    lat.SetTextSize(0.034)
    for i in range(n):
        y = (n - 1 - i) + 0.5
        v, lo, hi = d["values"][i], d["tot_lo"][i], d["tot_hi"][i]
        lat.SetTextColor(_root_color(ROOT, "#BD1F01") if i == n - 1 else ROOT.kBlack)
        lat.DrawLatex(1.85, y, f"{v:.2f}^{{+{hi:.2f}}}_{{#minus{lo:.2f}}}")
    keep.append(lat)

    leg = ROOT.TLegend(0.18, 0.815, 0.94, 0.895)
    leg.SetNColumns(3)
    leg.SetTextSize(0.032)
    leg.AddEntry(g_stat, "Stat. unc.", "l")
    leg.AddEntry(g_tot, "Total unc.", "pe")
    leg.AddEntry(sm_box, "SM (1.00 #pm 0.05)", "lf")
    leg.Draw()
    keep.append(leg)

    _draw_header(
        ROOT, keep, experiment="CMS", status="Preliminary", lumi="138 fb^{-1} (13 TeV)", left=0.16
    )
    c.RedrawAxis()
    ROOT.gStyle.SetEndErrorSize(0)
    return c, keep


def render_root_massfit_pulls_lhcb(
    d: dict[str, Any], garwood_fn: Any
) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT, font=132)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_mfit"), "", 900, 780)

    p1 = ROOT.TPad(_uid("p1"), "", 0.0, 0.30, 1.0, 1.0)
    p1.SetMargin(0.14, 0.04, 0.03, 0.08)
    p2 = ROOT.TPad(_uid("p2"), "", 0.0, 0.0, 1.0, 0.30)
    p2.SetMargin(0.14, 0.04, 0.34, 0.04)
    p1.Draw()
    p2.Draw()
    keep.extend([p1, p2])

    edges = d["edges"]
    n = len(edges) - 1
    fit_x = d["fit_x"]
    nf = len(fit_x)

    p1.cd()
    h_frame = _make_th1d_from_edges(
        ROOT, "mf_frame", edges, [0.0] * n, y_title="Candidates / (11.3 MeV)"
    )
    h_frame.SetMinimum(0.0)
    h_frame.SetMaximum(310.0)
    h_frame.GetXaxis().SetLabelSize(0.0)
    h_frame.GetYaxis().SetTitleSize(0.062)
    h_frame.GetYaxis().SetLabelSize(0.054)
    h_frame.GetYaxis().SetTitleOffset(1.00)
    h_frame.Draw("AXIS")
    keep.append(h_frame)

    # Shaded signal PDF polygon
    g_sig_fill = ROOT.TGraph(nf + 2)
    g_sig_fill.SetPoint(0, fit_x[0], 0.0)
    for i in range(nf):
        g_sig_fill.SetPoint(i + 1, fit_x[i], d["fit_sig"][i])
    g_sig_fill.SetPoint(nf + 1, fit_x[-1], 0.0)
    g_sig_fill.SetFillColor(_root_color(ROOT, "#F6D4CE"))
    g_sig_fill.SetLineWidth(0)
    g_sig_fill.Draw("F SAME")
    keep.append(g_sig_fill)

    g_sig = ROOT.TGraph(nf, array.array("d", fit_x), array.array("d", d["fit_sig"]))
    g_sig.SetLineColor(_root_color(ROOT, "#BD1F01"))
    g_sig.SetLineWidth(2)
    g_sig.SetLineStyle(7)
    g_sig.Draw("L SAME")

    g_bkg = ROOT.TGraph(nf, array.array("d", fit_x), array.array("d", d["fit_bkg"]))
    g_bkg.SetLineColor(_root_color(ROOT, "#3D9350"))
    g_bkg.SetLineWidth(2)
    g_bkg.SetLineStyle(3)
    g_bkg.Draw("L SAME")

    g_tot = ROOT.TGraph(nf, array.array("d", fit_x), array.array("d", d["fit_tot"]))
    g_tot.SetLineColor(_root_color(ROOT, "#1F5A99"))
    g_tot.SetLineWidth(3)
    g_tot.Draw("L SAME")
    keep.extend([g_sig, g_bkg, g_tot])

    elo, ehi = garwood_fn(d["counts"])
    g_data = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        xc = 0.5 * (edges[i] + edges[i + 1])
        g_data.SetPoint(i, xc, d["counts"][i])
        g_data.SetPointError(i, 0.0, 0.0, elo[i], ehi[i])
    g_data.SetMarkerStyle(20)
    g_data.SetMarkerSize(0.95)
    g_data.SetMarkerColor(ROOT.kBlack)
    g_data.SetLineColor(ROOT.kBlack)
    g_data.SetLineWidth(2)
    g_data.Draw("PZ SAME")
    keep.append(g_data)

    leg = ROOT.TLegend(0.56, 0.58, 0.93, 0.87)
    leg.SetTextFont(132)
    leg.SetTextSize(0.046)
    leg.AddEntry(g_data, "Data", "pe")
    leg.AddEntry(g_tot, "Total fit", "l")
    leg.AddEntry(g_sig, "B^{0} #rightarrow K^{+}#pi^{#minus}", "lf")
    leg.AddEntry(g_bkg, "Combinatorial bkg.", "l")
    leg.Draw()
    keep.append(leg)

    _draw_header(
        ROOT,
        keep,
        experiment="LHCb",
        status="Preliminary",
        lumi="6 fb^{-1} (13 TeV)",
        font=132,
        inside_lhcb=True,
        top_y=0.935,
        size=0.056,
    )
    p1.RedrawAxis()

    # Pull pad
    p2.cd()
    h_pf = _make_th1d_from_edges(
        ROOT, "mf_pframe", edges, [0.0] * n, x_title="m(K^{+}#pi^{#minus}) [GeV]", y_title="Pull"
    )
    h_pf.SetMinimum(-3.5)
    h_pf.SetMaximum(3.5)
    h_pf.GetXaxis().SetTitleSize(0.145)
    h_pf.GetXaxis().SetLabelSize(0.125)
    h_pf.GetXaxis().SetTitleOffset(1.05)
    h_pf.GetYaxis().SetTitleSize(0.145)
    h_pf.GetYaxis().SetLabelSize(0.115)
    h_pf.GetYaxis().SetTitleOffset(0.44)
    h_pf.GetYaxis().SetNdivisions(505)
    h_pf.Draw("AXIS")
    keep.append(h_pf)

    b2 = ROOT.TBox(edges[0], -2.0, edges[-1], 2.0)
    b2.SetFillColor(_root_color(ROOT, "#ECECEC"))
    b2.SetLineWidth(0)
    b2.Draw("SAME")
    b1 = ROOT.TBox(edges[0], -1.0, edges[-1], 1.0)
    b1.SetFillColor(_root_color(ROOT, "#D8D8D8"))
    b1.SetLineWidth(0)
    b1.Draw("SAME")
    keep.extend([b2, b1])

    l0 = ROOT.TLine(edges[0], 0.0, edges[-1], 0.0)
    l0.SetLineColor(_root_color(ROOT, "#555555"))
    l0.Draw()
    keep.append(l0)

    # Interpolate fit_tot at bin centers for pulls
    def _interp(xv: float) -> float:
        for k in range(nf - 1):
            if fit_x[k] <= xv <= fit_x[k + 1]:
                t = (xv - fit_x[k]) / (fit_x[k + 1] - fit_x[k])
                return d["fit_tot"][k] + t * (d["fit_tot"][k + 1] - d["fit_tot"][k])
        return d["fit_tot"][-1]

    pulls = []
    for i in range(n):
        xc = 0.5 * (edges[i] + edges[i + 1])
        mu = _interp(xc)
        pulls.append((d["counts"][i] - mu) / max(math.sqrt(mu), 1.0))

    h_pull = _make_th1d_from_edges(ROOT, "mf_pull", edges, pulls)
    h_pull.SetFillColor(_root_color(ROOT, "#4C72B0"))
    h_pull.SetLineColor(_root_color(ROOT, "#1F3B66"))
    h_pull.SetLineWidth(1)
    h_pull.SetBarWidth(0.75)
    h_pull.SetBarOffset(0.125)
    h_pull.Draw("B SAME")
    keep.append(h_pull)
    p2.RedrawAxis()

    return c, keep


def render_root_sr_summary_categorical_cms(
    d: dict[str, Any], garwood_fn: Any, sig_fn: Any
) -> tuple[Any, list[Any]]:
    import ROOT

    _setup_root_style(ROOT)
    keep: list[Any] = []
    c = ROOT.TCanvas(_uid("c_srsum"), "", 1080, 820)

    p1 = ROOT.TPad(_uid("p1"), "", 0.0, 0.44, 1.0, 1.0)
    p1.SetMargin(0.11, 0.03, 0.02, 0.12)
    p1.SetLogy(1)
    p2 = ROOT.TPad(_uid("p2"), "", 0.0, 0.24, 1.0, 0.44)
    p2.SetMargin(0.11, 0.03, 0.06, 0.04)
    p3 = ROOT.TPad(_uid("p3"), "", 0.0, 0.0, 1.0, 0.24)
    p3.SetMargin(0.11, 0.03, 0.34, 0.06)
    p1.Draw()
    p2.Draw()
    p3.Draw()
    keep.extend([p1, p2, p3])

    cats = d["categories"]
    n = len(cats)
    edges = [float(i) for i in range(n + 1)]
    total = [a + b + cc for a, b, cc in zip(d["diboson"], d["wjets"], d["ttbar"])]
    elo, ehi = garwood_fn(d["data"])

    # Top pad: stacked yields
    p1.cd()
    h_frame = _make_th1d_from_edges(ROOT, "sr_frame", edges, [0.0] * n, y_title="Events / bin")
    h_frame.SetMinimum(0.2)
    h_frame.SetMaximum(2e3)
    h_frame.GetXaxis().SetLabelSize(0.0)
    h_frame.GetYaxis().SetTitleSize(0.068)
    h_frame.GetYaxis().SetLabelSize(0.060)
    h_frame.GetYaxis().SetTitleOffset(0.76)
    h_frame.Draw("AXIS")
    keep.append(h_frame)

    hs = ROOT.THStack(_uid("hs_sr"), "")
    b_entries = []
    for name, vals, col in [
        ("Diboson", d["diboson"], "#832DB6"),
        ("W+jets", d["wjets"], "#FFA90E"),
        ("t#bar{t}", d["ttbar"], "#3F90DA"),
    ]:
        hb = _make_th1d_from_edges(ROOT, f"sr_{name}", edges, vals)
        hb.SetFillColor(_root_color(ROOT, col))
        hb.SetLineColor(ROOT.kBlack)
        hb.SetLineWidth(1)
        hs.Add(hb)
        b_entries.append((name, hb))
        keep.append(hb)
    hs.Draw("HIST SAME")
    keep.append(hs)

    g_unc = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        g_unc.SetPoint(i, i + 0.5, total[i])
        g_unc.SetPointError(i, 0.5, 0.5, min(d["bkg_err"][i], total[i] * 0.99), d["bkg_err"][i])
    g_unc.SetFillColor(_root_color(ROOT, "#333333"))
    g_unc.SetFillStyle(3354)
    g_unc.SetLineWidth(0)
    g_unc.Draw("E2 SAME")
    keep.append(g_unc)

    h_sig = _make_th1d_from_edges(ROOT, "sr_sig", edges, d["signal"])
    h_sig.SetLineColor(_root_color(ROOT, "#BD1F01"))
    h_sig.SetLineWidth(3)
    h_sig.SetLineStyle(7)
    h_sig.Draw("HIST SAME")
    keep.append(h_sig)

    g_data = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        g_data.SetPoint(i, i + 0.5, d["data"][i])
        g_data.SetPointError(i, 0.0, 0.0, elo[i], ehi[i])
    g_data.SetMarkerStyle(20)
    g_data.SetMarkerSize(1.05)
    g_data.SetMarkerColor(ROOT.kBlack)
    g_data.SetLineColor(ROOT.kBlack)
    g_data.SetLineWidth(2)
    g_data.Draw("PZ SAME")
    keep.append(g_data)

    for div_x in d["dividers"]:
        dl = ROOT.TLine(div_x, 0.2, div_x, 2e3)
        dl.SetLineStyle(2)
        dl.SetLineColor(_root_color(ROOT, "#888888"))
        dl.Draw()
        keep.append(dl)

    leg = ROOT.TLegend(0.48, 0.62, 0.95, 0.85)
    leg.SetNColumns(2)
    leg.SetTextSize(0.050)
    leg.AddEntry(g_data, "Data", "pe")
    for lbl, hb in reversed(b_entries):
        leg.AddEntry(hb, lbl, "f")
    leg.AddEntry(g_unc, "SM unc.", "f")
    leg.AddEntry(h_sig, "m(#tilde{#chi}) = 250 GeV", "l")
    leg.Draw()
    keep.append(leg)

    _draw_header(
        ROOT,
        keep,
        experiment="CMS",
        status="Preliminary",
        lumi="138 fb^{-1} (13 TeV)",
        left=0.11,
        right=0.97,
        top_y=0.91,
        size=0.066,
    )
    p1.RedrawAxis()

    # Middle pad: Data / Pred.
    p2.cd()
    h_rf = _make_th1d_from_edges(ROOT, "sr_rf", edges, [0.0] * n, y_title="Data / Pred.")
    h_rf.SetMinimum(0.0)
    h_rf.SetMaximum(2.2)
    h_rf.GetXaxis().SetLabelSize(0.0)
    h_rf.GetYaxis().SetTitleSize(0.165)
    h_rf.GetYaxis().SetLabelSize(0.155)
    h_rf.GetYaxis().SetTitleOffset(0.31)
    h_rf.GetYaxis().SetNdivisions(504)
    h_rf.Draw("AXIS")
    keep.append(h_rf)

    g_runc = ROOT.TGraphAsymmErrors(n)
    g_rdat = ROOT.TGraphAsymmErrors(n)
    for i in range(n):
        rel = d["bkg_err"][i] / total[i]
        g_runc.SetPoint(i, i + 0.5, 1.0)
        g_runc.SetPointError(i, 0.5, 0.5, rel, rel)
        g_rdat.SetPoint(i, i + 0.5, d["data"][i] / total[i])
        g_rdat.SetPointError(i, 0.0, 0.0, elo[i] / total[i], ehi[i] / total[i])
    g_runc.SetFillColor(_root_color(ROOT, "#333333"))
    g_runc.SetFillStyle(3354)
    g_runc.SetLineWidth(0)
    g_runc.Draw("E2 SAME")
    keep.append(g_runc)

    lr1 = ROOT.TLine(0.0, 1.0, float(n), 1.0)
    lr1.SetLineStyle(2)
    lr1.SetLineColor(_root_color(ROOT, "#666666"))
    lr1.Draw()
    keep.append(lr1)

    for div_x in d["dividers"]:
        dl = ROOT.TLine(div_x, 0.0, div_x, 2.2)
        dl.SetLineStyle(2)
        dl.SetLineColor(_root_color(ROOT, "#888888"))
        dl.Draw()
        keep.append(dl)

    g_rdat.SetMarkerStyle(20)
    g_rdat.SetMarkerSize(0.95)
    g_rdat.SetMarkerColor(ROOT.kBlack)
    g_rdat.SetLineColor(ROOT.kBlack)
    g_rdat.SetLineWidth(2)
    g_rdat.Draw("PZ SAME")
    keep.append(g_rdat)
    p2.RedrawAxis()

    # Bottom pad: signed Cousins-Highland significance
    p3.cd()
    h_sf = _make_th1d_from_edges(ROOT, "sr_sf", edges, [0.0] * n, y_title="Significance")
    for i, cat in enumerate(cats, start=1):
        h_sf.GetXaxis().SetBinLabel(i, cat)
    h_sf.SetMinimum(-3.0)
    h_sf.SetMaximum(3.0)
    h_sf.GetXaxis().SetLabelSize(0.175)
    h_sf.GetYaxis().SetTitleSize(0.150)
    h_sf.GetYaxis().SetLabelSize(0.140)
    h_sf.GetYaxis().SetTitleOffset(0.34)
    h_sf.GetYaxis().SetNdivisions(505)
    h_sf.Draw("AXIS")
    keep.append(h_sf)

    l0 = ROOT.TLine(0.0, 0.0, float(n), 0.0)
    l0.SetLineColor(_root_color(ROOT, "#666666"))
    l0.Draw()
    keep.append(l0)

    for div_x in d["dividers"]:
        dl = ROOT.TLine(div_x, -3.0, div_x, 3.0)
        dl.SetLineStyle(2)
        dl.SetLineColor(_root_color(ROOT, "#888888"))
        dl.Draw()
        keep.append(dl)

    sigs = [sig_fn(obs, exp, err) for obs, exp, err in zip(d["data"], total, d["bkg_err"])]
    h_pos = _make_th1d_from_edges(ROOT, "sr_spos", edges, [s if s >= 0 else 0.0 for s in sigs])
    h_pos.SetFillColor(_root_color(ROOT, "#C84B31"))
    h_pos.SetLineColor(_root_color(ROOT, "#7A2817"))
    h_pos.SetBarWidth(0.62)
    h_pos.SetBarOffset(0.19)
    h_pos.Draw("B SAME")

    h_neg = _make_th1d_from_edges(ROOT, "sr_sneg", edges, [s if s < 0 else 0.0 for s in sigs])
    h_neg.SetFillColor(_root_color(ROOT, "#3A7CA5"))
    h_neg.SetLineColor(_root_color(ROOT, "#1E4B68"))
    h_neg.SetBarWidth(0.62)
    h_neg.SetBarOffset(0.19)
    h_neg.Draw("B SAME")
    keep.extend([h_pos, h_neg])
    p3.RedrawAxis()

    return c, keep
