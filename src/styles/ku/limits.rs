//! CascadesCombine's `macro/PlotLimitJSON.C` (60032a6, ROOT 6.30) for TChiWZ without the observed contour, as
//! `launchCollectLimits.sh` runs it: two canvases, `can_MC` (LSP mass against parent mass) and `can_dM` (mass
//! splitting against parent mass).
//!
//! What the macro does, quirks included:
//! - each plane is a TH2D of 1/r interpolated from the points as `TGraph2D::Interpolate` does (linear in Delaunay
//!   triangles with ROOT's choice of diagonal in grid cells: [`crate::render::delaunay`], written clean-room), gaps
//!   filled from the neighbouring bin to the right (then above), and inverted back to r; the `can_MC` plane stops
//!   below the smallest mass splitting of the input;
//! - the parent-mass axis starts at 0 with max(MP) + 2 bins up to max(MP) + 1 (`m_min_MP` is never set, so it stays
//!   -1); the `can_MC` y axis has max(MP) + 1 - min(MC) bins from min(MC) + 1 to max(MC) + 1;
//! - the colours are r x the TChiWZ cross section ([`super::xsec`], fb) on a log scale, palette kViridis, 20 levels;
//!   `can_dM`'s colours come from the observed limits (the macro's "hack"), its contours from the expected ones;
//! - the contours are, row by row, the first bin from the left (then the last from the right, top down) where
//!   r <= 1, drawn as smooth curves (`TGraph::Draw("C")`): expected solid (width 5), ±1σ dashed (width 4); colour
//!   7043 (undefined in ROOT, so white) in `can_MC`, magenta in `can_dM`;
//! - `can_MC` keeps the histogram title "h_exp_MC"; `can_dM` shows x 100-500, y 3-150 with a grid;
//! - the axis titles are TMathText strings, which ROOT's PDF output draws with TLatex after turning `\` into `#`
//!   (so `\~{\chi}` prints as "#~{" and a Symbol chi); the decay-chain texts (`DrawMathText`) do not appear in PDFs.

use super::Ku;
use super::xsec;
use crate::limits::{Limits, Point};
use crate::render::axis::{self, pixel as pix, HorizontalAxis, Side, VerticalAxis};
use crate::render::colors;
use crate::render::curve::smooth_curve;
use crate::render::delaunay::Interpolator;
use crate::render::pad::PadRect;
use crate::render::zaxis::{level_index, viridis, PaletteAxis};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::styles::Figure;

/// The drawn canvas of `TCanvas(700, 600)`.
const W: f64 = 696.0;
const H: f64 = 572.0;
const PT: f64 = 566.929_133_858_267_7 / W;
const LEFT: f64 = 0.15;
const RIGHT: f64 = 0.2;
const BOTTOM: f64 = 0.15;
const TOP: f64 = 0.07;
const NDIVZ: i32 = 20;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Exp,
    Up,
    Down,
    Obs,
}

fn value(p: &Point, k: Kind) -> Option<f64> {
    match k {
        Kind::Exp => p.exp0,
        Kind::Up => p.exp_up,
        Kind::Down => p.exp_down,
        Kind::Obs => p.obs,
    }
}

/// A fixed-bin axis (TAxis).
#[derive(Clone, Copy)]
struct Axis {
    n: usize,
    min: f64,
    max: f64,
}

impl Axis {
    fn width(&self) -> f64 {
        (self.max - self.min) / self.n as f64
    }
    /// The centre of bin `i` (0-based), as TAxis::GetBinCenter computes it.
    fn center(&self, i: usize) -> f64 {
        let w = self.width();
        self.min + i as f64 * w + 0.5 * w
    }
    fn low(&self, bin: usize) -> f64 {
        self.min + (bin as f64 - 1.0) * self.width()
    }
    fn find(&self, x: f64) -> usize {
        if x < self.min {
            0
        } else if x >= self.max || x.is_nan() {
            self.n + 1
        } else {
            1 + (self.n as f64 * (x - self.min) / (self.max - self.min)) as usize
        }
    }
    /// `SetRangeUser` then `SetRange`: the first and last bins shown, which can be the underflow (0) and overflow
    /// (n + 1) bins when the range reaches beyond the axis.
    fn range_user(&self, lo: f64, hi: f64) -> (usize, usize) {
        let mut first = self.find(lo) as i64;
        let mut last = self.find(hi) as i64;
        if self.low(first as usize + 1) <= lo {
            first += 1;
        }
        if self.low(last as usize) >= hi {
            last -= 1;
        }
        let cells = self.n as i64 + 1;
        if last < first || (first < 0 && last < 0) || (first > cells && last > cells) || (first == 0 && last == 0) {
            (1, self.n)
        } else {
            (first.max(0) as usize, last.min(cells) as usize)
        }
    }
}

/// A TH2D: contents[x][y].
struct Hist {
    x: Axis,
    y: Axis,
    c: Vec<Vec<f64>>,
}

impl Hist {
    /// The content of bin (ix, iy), 1-based; the underflow and overflow bins are empty.
    fn get(&self, ix: usize, iy: usize) -> f64 {
        if ix == 0 || iy == 0 || ix > self.x.n || iy > self.y.n {
            return 0.0;
        }
        self.c[ix - 1][iy - 1]
    }
}

/// The masses as the macro's Limit class keeps them.
struct Plane<'a> {
    points: &'a [Point],
    max_mp: i64,
    min_mc: i64,
    max_mc: i64,
    min_dm: i64,
    max_dm: i64,
}

impl<'a> Plane<'a> {
    fn new(points: &'a [Point]) -> Plane<'a> {
        let max_mp = points.iter().map(|p| p.mp).max().unwrap_or(-1);
        let min_mc = points.iter().map(|p| p.mc).min().unwrap_or(-1);
        let max_mc = points.iter().map(|p| p.mc).max().unwrap_or(-1);
        let min_dm = points.iter().map(|p| p.mp - p.mc).min().unwrap_or(-1);
        let max_dm = points.iter().map(|p| p.mp - p.mc).max().unwrap_or(-1);
        Plane { points, max_mp, min_mc, max_mc, min_dm, max_dm }
    }

    /// The TGraph2D of 1/r (r where r <= 0) over (MP, y(point)).
    fn graph(&self, k: Kind, y: impl Fn(&Point) -> f64) -> Interpolator {
        let (mut xs, mut ys, mut zs) = (Vec::new(), Vec::new(), Vec::new());
        for p in self.points {
            if let Some(r) = value(p, k) {
                xs.push(p.mp as f64);
                ys.push(y(p));
                zs.push(if r > 0.0 { 1.0 / r } else { r });
            }
        }
        Interpolator::new(&xs, &ys, &zs)
    }

    /// `Get2DHist_MCvMP` / `Get2DHist_dMvMP`.
    fn hist(&self, k: Kind, dm: bool) -> Hist {
        // m_min_MP stays -1
        let x = Axis { n: (self.max_mp + 2).max(1) as usize, min: 0.0, max: (self.max_mp + 1) as f64 };
        let y = if dm {
            Axis { n: (self.max_dm + 1 - self.min_dm).max(1) as usize, min: (self.min_dm + 1) as f64, max: (self.max_dm + 1) as f64 }
        } else {
            Axis { n: (self.max_mp + 1 - self.min_mc).max(1) as usize, min: (self.min_mc + 1) as f64, max: (self.max_mc + 1) as f64 }
        };
        let g = if dm { self.graph(k, |p| (p.mp - p.mc) as f64) } else { self.graph(k, |p| p.mc as f64) };
        let mut c = vec![vec![0.0; y.n]; x.n];
        for (ix, col) in c.iter_mut().enumerate() {
            let mp = x.center(ix);
            for (iy, v) in col.iter_mut().enumerate() {
                let yy = y.center(iy);
                if !dm && mp - yy < self.min_dm as f64 {
                    break;
                }
                *v = g.interpolate(mp, yy);
            }
        }
        // fill in missing entries: from the right, rows from the top; then from above
        for ix in 0..x.n {
            let mut filled = false;
            for iy in (0..y.n).rev() {
                if c[ix][iy] > 0.0 {
                    filled = true;
                }
                if c[ix][iy] <= 0.0 && filled {
                    if let Some(v) = (ix + 1..x.n).map(|xx| c[xx][iy]).find(|v| *v > 0.0) {
                        c[ix][iy] = v;
                    }
                }
            }
        }
        for iy in 0..y.n {
            let mut filled = false;
            for col in c.iter_mut() {
                if col[iy] > 0.0 {
                    filled = true;
                }
                if col[iy] <= 0.0 && filled {
                    if let Some(v) = (iy + 1..y.n).map(|yy| col[yy]).find(|v| *v > 0.0) {
                        col[iy] = v;
                    }
                }
            }
        }
        for col in c.iter_mut() {
            for v in col.iter_mut() {
                if *v > 0.0 {
                    *v = 1.0 / *v;
                }
            }
        }
        Hist { x, y, c }
    }

    /// `Get2DContour_MCvMP` / `Get2DContour_dMvMP`: the contour's points.
    fn contour(&self, k: Kind, dm: bool) -> Vec<(f64, f64)> {
        let h = self.hist(k, dm);
        let (nx, ny) = (h.x.n, h.y.n);
        let mut pts = Vec::new();
        for iy in 0..ny {
            let (mut b_zero, mut b_on) = (false, false);
            for ix in 0..nx {
                let v = h.c[ix][iy];
                if v <= 0.0 {
                    b_zero = true;
                    b_on = false;
                }
                if v > 0.0 && b_zero {
                    if v <= 1.0 {
                        // the MC plane keeps this point, the dM plane does not
                        if !dm {
                            pts.push((h.x.center(ix), h.y.center(iy)));
                        }
                        break;
                    }
                    b_zero = false;
                    b_on = true;
                }
                if v <= 1.0 && b_on {
                    pts.push((h.x.center(ix), h.y.center(iy)));
                    break;
                }
            }
        }
        for iy in (0..ny).rev() {
            let mut b_on = false;
            for ix in (0..nx).rev() {
                let v = h.c[ix][iy];
                if v > 1.0 {
                    b_on = true;
                }
                if v <= 1.0 && v > 0.0 && b_on {
                    pts.push((h.x.center(ix), h.y.center(iy)));
                    break;
                }
            }
        }
        pts
    }
}

/// r x the TChiWZ cross section in every filled bin (`Plot2DHist_*`).
fn scale_by_xsec(h: &mut Hist) {
    for ix in 0..h.x.n {
        let xsec = xsec::tchiwz(h.x.center(ix));
        for v in h.c[ix].iter_mut() {
            if *v > 0.0 {
                *v *= xsec;
            }
        }
    }
}

fn dash(style: i32) -> Option<Vec<f64>> {
    // gStyle line style strings, divided by 4 in TPDF (points)
    let pt = PT;
    match style {
        2 => Some(vec![3.0 / pt, 3.0 / pt]),
        3 => Some(vec![1.0 / pt, 2.0 / pt]),
        7 => Some(vec![5.0 / pt, 5.0 / pt]),
        _ => None,
    }
}

fn stroke(color: Color, width: f64, style: i32) -> Stroke {
    Stroke { color, width: width * 0.75 / PT, dash: dash(style) }
}

/// What one canvas shows.
struct View<'a> {
    hist: &'a Hist,
    xr: (usize, usize),
    yr: (usize, usize),
    xtitle: &'a str,
    ytitle: &'a str,
    ztitle: &'a str,
    grid: bool,
    /// MC: the frame is outlined twice and the axes come before the palette.
    mc: bool,
}

/// The canvas up to the texts: frame, cells, axes, palette (in the order ROOT paints `COLZ` for each canvas).
fn paint_hist(v: &View) -> (Canvas, crate::render::pad::Frame) {
    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).ceil(), (H * PT).ceil());
    let canvas = PadRect::canvas(W, H);
    let text = canvas.text();
    let black = Stroke::solid(Color::BLACK, c.line_unit());
    let grid = Stroke { color: Color::BLACK, width: c.line_unit(), dash: dash(3) };
    let h = v.hist;
    let (xmin, xmax) = (h.x.low(v.xr.0), h.x.low(v.xr.1 + 1));
    let (ymin, ymax) = (h.y.low(v.yr.0), h.y.low(v.yr.1 + 1));
    let f = canvas.frame(LEFT, RIGHT, BOTTOM, TOP, xmin, xmax, ymin, ymax);
    for _ in 0..if v.mc { 2 } else { 1 } {
        c.root_box(f.x0, f.top, f.x1, f.bottom, Color::WHITE, 1.0);
        c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, None, Some(&black));
    }
    // the z range (THistPainter::TableInit, then PaintColorLevels; derived from ROOT 6.30
    // hist/histpainter/src/THistPainter.cxx, LGPL-2.1-or-later, modified for hepfig, 2026, see NOTICE)
    let (mut zlo, mut zhi) = (f64::INFINITY, f64::NEG_INFINITY);
    for ix in v.xr.0..=v.xr.1 {
        for iy in v.yr.0..=v.yr.1 {
            let z = h.get(ix, iy);
            zlo = zlo.min(z);
            zhi = zhi.max(z);
        }
    }
    let palette = viridis();
    let mut z_range = None;
    if zhi > 0.0 {
        let hmin = if zlo <= 0.0 || zlo >= zhi { (0.001 * zhi).min(1.0) } else { zlo };
        let (lmin, lmax) = (hmin.log10(), zhi.log10());
        let dz = lmax - lmin;
        let scale = if dz != 0.0 { NDIVZ as f64 / dz } else { 1.0 };
        for iy in v.yr.0..=v.yr.1 {
            for ix in v.xr.0..=v.xr.1 {
                let z = h.get(ix, iy);
                if z == 0.0 {
                    continue;
                }
                let z = if z > 0.0 { z.log10() } else { lmin };
                if z < lmin {
                    continue;
                }
                let level = (0.01 + (z - lmin) * scale) as i32;
                let color = palette[level_index(level, NDIVZ, palette.len())];
                let (x0, x1) = (h.x.low(ix).max(xmin), h.x.low(ix + 1).min(xmax));
                let (y0, y1) = (h.y.low(iy).max(ymin), h.y.low(iy + 1).min(ymax));
                c.root_box(f.px(x0), f.py(y1), f.px(x1), f.py(y0), color, 1.0);
            }
        }
        z_range = Some((hmin, zhi));
    }
    let pal = |c: &mut Canvas| {
        if let Some((hmin, hmax)) = z_range {
            PaletteAxis {
                x1: f.x1 + 0.1 * 0.05 * W,
                x2: f.x1 + 0.05 * W,
                bottom: f.bottom,
                top: f.top,
                canvas: (W, H),
                colors: &palette,
                ndivz: NDIVZ,
                hmin,
                hmax,
                log: true,
                label_size: 0.045,
                label_offset: 0.005,
                font: 42,
                tick_size: 0.03,
                title: v.ztitle,
                title_size: 0.05,
                title_offset: 1.15f32 as f64,
            }
            .draw(c, &text);
        }
    };
    if !v.mc {
        pal(&mut c);
    }
    // x axis and title (centred), y axis and title (centred, turned)
    let xd = axis::linear(xmin, xmax, 510);
    HorizontalAxis {
        y: f.bottom,
        left: f.x0,
        right: f.x1,
        pad_w: W,
        pad_h: H,
        divisions: &xd,
        tick_size: 0.03,
        down: false,
        labels: true,
        label_size: 0.045,
        label_offset: 0.005,
        font: 42,
        grid_to: if v.grid { Some(f.top) } else { None },
    }
    .draw(&mut c, &text, &black, &grid);
    let xt = v.xtitle.replace('\\', "#");
    let ty = f.bottom + 1.6 * 0.05 * (1.08f32 as f64) * H;
    Latex::new(&xt, pix(0.5 * (f.x0 + f.x1)), pix(ty), 0.05, 42, 22).draw(&mut c, &text);
    let yd = axis::linear(ymin, ymax, 510);
    VerticalAxis {
        x: f.x0,
        bottom: f.bottom,
        top: f.top,
        canvas: (W, H),
        side: Side::Left,
        divisions: &yd,
        log: false,
        tick_size: 0.03,
        label_size: 0.045,
        label_offset: 0.005,
        font: 42,
        grid_to: if v.grid { Some(f.x1) } else { None },
    }
    .draw(&mut c, &text, &black, &grid);
    let yt = v.ytitle.replace('\\', "#");
    let tx = f.x0 - 1.6 * 0.05 * (1.12f32 as f64) * W;
    Latex::new(&yt, pix(tx), pix(0.5 * (f.top + f.bottom)), 0.05, 42, 22).angle(90.0).draw(&mut c, &text);
    if v.mc {
        pal(&mut c);
    }
    (c, f)
}

/// The contours (`TGraph::Draw("same C")`) and the legend's lines.
fn paint_contours(c: &mut Canvas, f: &crate::render::pad::Frame, lines: &[(Vec<(f64, f64)>, Stroke)]) {
    for (pts, s) in lines {
        let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().copied().unzip();
        for pl in smooth_curve(&xs, &ys, (f.ux_min(), f.uy_min(), f.ux_max(), f.uy_max())) {
            let px: Vec<(f64, f64)> = pl.iter().map(|&(x, y)| (f.px(x), f.py(y))).collect();
            c.polyline(&px, s);
        }
    }
}

/// `THistPainter::PaintTitle` with the Modern style: the histogram title centred at the top, in a hollow box sized
/// to the text.
fn paint_title(c: &mut Canvas, text: &Pad, title: &str) {
    if title.is_empty() {
        return;
    }
    // PaintTitle measures with a bare TLatex (gStyle's text font, 62); the pave draws in the title font (42)
    let size = |s: f64, font: u16| Latex::new(title, 0.0, 0.0, s, font, 22).size(text);
    // the Modern style's title font size, 0.05 (`SetTitleSize(0.05, "")`)
    let mut ht = 1.1 * 0.05f32 as f64;
    let fs = size(ht, 62);
    ht = ht.max(1.2 * fs.height().trunc() / H);
    let wt = (0.02 + fs.width.trunc() / W).min(0.7);
    let (x1, x2) = (0.5 - wt / 2.0, 0.5 + wt / 2.0);
    let (y1, y2) = (0.995 - ht, 0.995);
    // TPaveText::PaintPrimitives: size 0.85 of the line's height, smaller if the text is wider than 92% of the box
    let mut ts = 0.85 * (y2 - y1);
    let longest = size(ts, 42).width.trunc() / W;
    if longest > 0.92 * (x2 - x1) {
        ts *= 0.92 * (x2 - x1) / longest;
    }
    let canvas = PadRect::canvas(W, H);
    Latex::new(title, pix(canvas.x(0.5 * (x1 + x2))), pix(canvas.y(0.5 * (y1 + y2))), ts, 42, 22).draw(c, text);
}

fn ndc_latex(c: &mut Canvas, text: &Pad, s: &str, x: f64, y: f64, size: f64, align: u8) {
    let canvas = PadRect::canvas(W, H);
    Latex::new(s, pix(canvas.x(x)), pix(canvas.y(y)), size, 42, align).draw(c, text);
}

fn ndc_line(c: &mut Canvas, x1: f64, y1: f64, x2: f64, y2: f64, s: &Stroke) {
    let canvas = PadRect::canvas(W, H);
    c.line(canvas.x(x1), canvas.y(y1), canvas.x(x2), canvas.y(y2), s);
}

pub(super) fn draw(_ku: &Ku, limits: &Limits) -> Result<Vec<Figure>, String> {
    let plane = Plane::new(&limits.points);
    let text = PadRect::canvas(W, H).text();
    let white = colors::root(colors::K_WHITE).unwrap_or(Color::WHITE);
    let magenta = colors::root(colors::K_MAGENTA).unwrap_or(Color::BLACK);
    let magenta1 = colors::root(colors::K_MAGENTA + 1).unwrap_or(Color::BLACK);

    // ---- MC vs MP
    let mut h = plane.hist(Kind::Exp, false);
    scale_by_xsec(&mut h);
    let view = View {
        hist: &h,
        xr: (1, h.x.n),
        yr: (1, h.y.n),
        xtitle: "m_{\\~{\\chi}^{\\pm}_{1}} [GeV]",
        ytitle: "m_{\\~{\\chi}^{0}_{1}} [GeV]",
        ztitle: "95% C.L. cross-section U.L. [fb]",
        grid: false,
        mc: true,
    };
    let (mut c, f) = paint_hist(&view);
    ndc_latex(&mut c, &text, "138 fb^{-1} (13 TeV)", 0.8, 0.95, 0.04, 31);
    ndc_latex(&mut c, &text, "#bf{#it{CMS}} work-in-progress", 0.16, 0.95, 0.04, 11);
    // colour 7043 is not defined: ROOT's PDF writes white
    let lines = vec![
        (plane.contour(Kind::Exp, false), stroke(white, 5.0, 1)),
        (plane.contour(Kind::Up, false), stroke(white, 4.0, 7)),
        (plane.contour(Kind::Down, false), stroke(white, 4.0, 7)),
    ];
    paint_contours(&mut c, &f, &lines);
    ndc_latex(&mut c, &text, "expected #pm 1 #sigma", 0.23, 0.83, 0.035, 12);
    ndc_line(&mut c, 0.18, 0.83, 0.22, 0.83, &stroke(white, 2.0, 1));
    ndc_line(&mut c, 0.18, 0.842, 0.22, 0.842, &stroke(white, 2.0, 3));
    ndc_line(&mut c, 0.18, 0.818, 0.22, 0.818, &stroke(white, 2.0, 3));
    paint_title(&mut c, &text, "h_exp_MC");
    let can_mc = c;

    // ---- dM vs MP: colours from the observed limits, contours from the expected ones
    let mut h = plane.hist(Kind::Obs, true);
    scale_by_xsec(&mut h);
    let view = View {
        hist: &h,
        xr: h.x.range_user(100.0, 500.0),
        yr: h.y.range_user(3.0, 150.0),
        xtitle: "m_{( \\~{\\chi}^{\\pm}_{1}, \\~{\\chi}^{0}_{2})} [GeV]",
        ytitle: "\\Delta m(\\~{\\chi}^{\\pm}_{1}, \\~{\\chi}^{0}_{1}) [GeV]",
        ztitle: "95% CL upper limit [fb]",
        grid: true,
        mc: false,
    };
    let (mut c, f) = paint_hist(&view);
    ndc_latex(&mut c, &text, "#bf{CMS} #it{Preliminary}", 0.16, 0.95, 0.04, 11);
    let lines = vec![
        (plane.contour(Kind::Exp, true), stroke(magenta, 5.0, 1)),
        (plane.contour(Kind::Up, true), stroke(magenta1, 4.0, 7)),
        (plane.contour(Kind::Down, true), stroke(magenta1, 4.0, 7)),
    ];
    paint_contours(&mut c, &f, &lines);
    let (exppos, lgap) = (0.25, 0.842 - 0.83);
    ndc_latex(&mut c, &text, "expected #pm 1 #sigma", 0.23, exppos, 0.035, 12);
    ndc_line(&mut c, 0.18, exppos, 0.22, exppos, &stroke(magenta, 2.0, 1));
    ndc_line(&mut c, 0.18, exppos + lgap, 0.22, exppos + lgap, &stroke(magenta1, 2.0, 3));
    ndc_line(&mut c, 0.18, exppos - lgap, 0.22, exppos - lgap, &stroke(magenta1, 2.0, 3));
    let can_dm = c;

    // the macro's names, <file>_can_MC and <file>_can_dM (no dots: the output extension is appended)
    let stem = limits.name.replace('.', "_");
    Ok(vec![
        Figure { name: format!("{stem}_can_MC").into(), pages: vec![can_mc] },
        Figure { name: format!("{stem}_can_dM").into(), pages: vec![can_dm] },
    ])
}
