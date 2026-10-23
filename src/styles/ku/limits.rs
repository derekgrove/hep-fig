// The cell colours (the z range and the colour levels) are derived from ROOT 6.30 hist/histpainter/src/THistPainter.cxx
// (LGPL-2.1-or-later); translated to Rust and modified for hepfig, 2026. See NOTICE.

//! The limit figures of CascadesCombine's `macro/PlotLimitJSON.C` (60032a6, ROOT 6.30) for TChiWZ without the
//! observed contour, as `launchCollectLimits.sh` runs it: two canvases, `can_MC` (LSP mass against parent mass)
//! and `can_dM` (mass splitting against parent mass).
//!
//! What the macro does, quirks included:
//! - each plane is a TH2D of 1/r interpolated from the points as `TGraph2D::Interpolate` does (linear in Delaunay
//!   triangles with ROOT's choice of diagonal in grid cells: [`crate::render::delaunay`], written clean-room), gaps
//!   filled from the neighbouring bin to the right (then above), and inverted back to r; the `can_MC` plane stops
//!   below the smallest mass splitting of the input;
//! - the parent-mass axis starts at 0 with max(MP) + 2 bins up to max(MP) + 1 (`m_min_MP` is never set, so it stays
//!   -1); the `can_MC` y axis has max(MP) + 1 - min(MC) bins from min(MC) + 1 to max(MC) + 1;
//! - the colours are r x the TChiWZ cross section ([`super::xsec`], fb) on a log scale, palette kViridis, 20 levels;
//!   `can_dM`'s colours come from the observed limits, its contours from the expected ones;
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
    /// The mass extremes over all points, whichever limits they have (`docs/cleanroom/limits_contours.md` section 2);
    /// -1 each without points.
    fn new(points: &'a [Point]) -> Plane<'a> {
        let extreme = |f: fn(&Point) -> i64, largest: bool| {
            let values = points.iter().map(f);
            if largest { values.max() } else { values.min() }.unwrap_or(-1)
        };
        Plane {
            points,
            max_mp: extreme(|p| p.mp, true),
            min_mc: extreme(|p| p.mc, false),
            max_mc: extreme(|p| p.mc, true),
            min_dm: extreme(|p| p.mp - p.mc, false),
            max_dm: extreme(|p| p.mp - p.mc, true),
        }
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

    /// The r grid of one limit kind on the MC plane or (`dm`) the dM plane (`docs/cleanroom/limits_contours.md`
    /// section 3): 1/r interpolated at the cell centres, empty cells filled from the right then from above, and
    /// turned back into r.
    fn hist(&self, k: Kind, dm: bool) -> Hist {
        let axis = |bins: i64, min: i64, max: i64| Axis { n: bins.max(1) as usize, min: min as f64, max: max as f64 };
        let x = axis(self.max_mp + 2, 0, self.max_mp + 1);
        let y = if dm {
            axis(self.max_dm + 1 - self.min_dm, self.min_dm + 1, self.max_dm + 1)
        } else {
            axis(self.max_mp + 1 - self.min_mc, self.min_mc + 1, self.max_mc + 1)
        };
        let surface = self.graph(k, |p| if dm { (p.mp - p.mc) as f64 } else { p.mc as f64 });
        let mut c: Vec<Vec<f64>> = (0..x.n)
            .map(|i| {
                let cx = x.center(i);
                (0..y.n)
                    .map(|j| {
                        let cy = y.center(j);
                        if !dm && cx - cy < self.min_dm as f64 {
                            0.0
                        } else {
                            surface.interpolate(cx, cy)
                        }
                    })
                    .collect()
            })
            .collect();
        // from the right: columns left to right, each top down, once the column has had a covered cell
        for i in 0..x.n {
            let (left, right) = c.split_at_mut(i + 1);
            let column = &mut left[i];
            let mut covered = false;
            for j in (0..y.n).rev() {
                if column[j] > 0.0 {
                    covered = true;
                } else if covered {
                    if let Some(v) = right.iter().map(|r| r[j]).find(|&v| v > 0.0) {
                        column[j] = v;
                    }
                }
            }
        }
        // from above: rows bottom up, each left to right, once the row has had a covered cell
        for j in 0..y.n {
            let mut covered = false;
            for column in c.iter_mut() {
                if column[j] > 0.0 {
                    covered = true;
                } else if covered {
                    if let Some(&v) = column[j + 1..].iter().find(|&&v| v > 0.0) {
                        column[j] = v;
                    }
                }
            }
        }
        for v in c.iter_mut().flatten() {
            if *v > 0.0 {
                *v = 1.0 / *v;
            }
        }
        Hist { x, y, c }
    }

    /// The contour points of one limit kind on one plane (`docs/cleanroom/limits_contours.md` section 4).
    fn contour(&self, k: Kind, dm: bool) -> Vec<(f64, f64)> {
        edges(&self.hist(k, dm), dm)
    }
}

/// The contour of a grid (`docs/cleanroom/limits_contours.md` section 4): the left edges of the excluded region
/// (rows bottom up), then its right edges (rows top down), as cell centres. On the dM plane (`dm`) a stretch that
/// opens on an excluded cell records nothing.
fn edges(h: &Hist, dm: bool) -> Vec<(f64, f64)> {
    let (nx, ny) = (h.x.n, h.y.n);
    let at = |i: usize, j: usize| (h.x.center(i), h.y.center(j));
    let excluded = |v: f64| v > 0.0 && v <= 1.0;
    let mut out = Vec::new();
    for j in 0..ny {
        // after_empty: the previous cell was empty; open: inside a stretch that opened on an allowed cell
        let (mut after_empty, mut open) = (false, false);
        for i in 0..nx {
            let v = h.c[i][j];
            if v <= 0.0 {
                (after_empty, open) = (true, false);
                continue;
            }
            if open || after_empty {
                if excluded(v) {
                    if open || !dm {
                        out.push(at(i, j));
                    }
                    break;
                }
                open = true;
            }
            after_empty = false;
        }
    }
    for j in (0..ny).rev() {
        let mut allowed_right = false;
        for i in (0..nx).rev() {
            let v = h.c[i][j];
            if v > 1.0 {
                allowed_right = true;
            } else if excluded(v) && allowed_right {
                out.push(at(i, j));
                break;
            }
        }
    }
    out
}

/// Turn r into a cross-section limit: every filled bin times the TChiWZ cross section at its parent mass.
fn scale_by_xsec(h: &mut Hist) {
    for (ix, column) in h.c.iter_mut().enumerate() {
        let sigma = xsec::tchiwz(h.x.center(ix));
        column.iter_mut().filter(|v| **v > 0.0).for_each(|v| *v *= sigma);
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
    // the key: a solid line for the expected contour with dotted ones just above and below it for ±1σ
    ndc_latex(&mut c, &text, "expected #pm 1 #sigma", 0.23, 0.25, 0.035, 12);
    ndc_line(&mut c, 0.18, 0.25, 0.22, 0.25, &stroke(magenta, 2.0, 1));
    for y in [0.262, 0.238] {
        ndc_line(&mut c, 0.18, y, 0.22, y, &stroke(magenta1, 2.0, 3));
    }
    let can_dm = c;

    // the macro's names, <file>_can_MC and <file>_can_dM (no dots: the output extension is appended)
    let stem = limits.name.replace('.', "_");
    Ok(vec![
        Figure { name: format!("{stem}_can_MC").into(), pages: vec![can_mc] },
        Figure { name: format!("{stem}_can_dM").into(), pages: vec![can_dm] },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid given top row first, as in `docs/cleanroom/limits_contours.md` section 4.1.
    fn grid(nx: usize, xmax: f64, rows_top_first: &[&[f64]]) -> Hist {
        let ny = rows_top_first.len();
        let c = (0..nx).map(|i| (0..ny).map(|j| rows_top_first[ny - 1 - j][i]).collect()).collect();
        Hist { x: Axis { n: nx, min: 0.0, max: xmax }, y: Axis { n: ny, min: 1.0, max: 1.0 + 2.0 * ny as f64 }, c }
    }

    #[test]
    fn contours_of_grids_spec_section_4() {
        type Points = Vec<(f64, f64)>;
        let cases: [(Hist, Points, Points); 6] = [
            (
                grid(3, 30.0, &[&[1.0, 1.35, 0.45], &[0.0, 2.01, 0.94]]),
                vec![(25.0, 2.0), (5.0, 4.0)],
                vec![(25.0, 2.0), (5.0, 4.0)],
            ),
            (
                grid(5, 50.0, &[&[2.05, 1.0, 0.0, 1.83, 0.51], &[1.57, 1.0, 2.28, 0.0, 1.0]]),
                vec![(45.0, 2.0), (45.0, 4.0), (15.0, 4.0), (15.0, 2.0)],
                vec![(45.0, 4.0), (15.0, 4.0), (15.0, 2.0)],
            ),
            (
                grid(6, 60.0, &[&[0.0, 0.0, 0.78, 1.74, -0.5, 0.0], &[0.0, 0.7, 0.0, 0.03, 1.82, 0.84]]),
                vec![(15.0, 2.0), (25.0, 4.0), (25.0, 4.0), (35.0, 2.0)],
                vec![(25.0, 4.0), (35.0, 2.0)],
            ),
            (
                grid(3, 30.0, &[&[1.45, 1.65, 2.01], &[0.0, 2.01, -0.5], &[1.0, 0.26, 2.31]]),
                vec![(15.0, 2.0)],
                vec![(15.0, 2.0)],
            ),
            (
                grid(
                    6,
                    60.0,
                    &[
                        &[0.0, 0.49, 0.89, 0.6, 1.0, 1.61],
                        &[1.46, 0.37, 0.0, 0.0, 0.33, 0.0],
                        &[0.59, 2.28, 1.67, 0.01, 1.78, 1.2],
                    ],
                ),
                vec![(45.0, 4.0), (15.0, 6.0), (45.0, 6.0), (35.0, 2.0)],
                vec![(45.0, 6.0), (35.0, 2.0)],
            ),
            (
                grid(
                    7,
                    70.0,
                    &[
                        &[0.88, 0.0, 0.0, 1.08, 0.98, 0.0, 2.29],
                        &[0.28, 0.0, 1.29, 1.53, 1.0, 0.0, 0.57],
                        &[0.77, 1.08, 1.14, 0.29, 0.42, 0.66, 0.27],
                    ],
                ),
                vec![(45.0, 4.0), (45.0, 6.0), (45.0, 6.0), (5.0, 4.0), (5.0, 2.0)],
                vec![(45.0, 4.0), (45.0, 6.0), (45.0, 6.0), (5.0, 4.0), (5.0, 2.0)],
            ),
        ];
        for (i, (h, mc, dm)) in cases.iter().enumerate() {
            assert_eq!(&edges(h, false), mc, "grid {i}, MC plane");
            assert_eq!(&edges(h, true), dm, "grid {i}, dM plane");
        }
    }

    fn point(mp: i64, mc: i64, r: [f64; 4]) -> Point {
        Point {
            key: String::new(),
            mp,
            mc,
            exp0: Some(r[0]),
            exp_up: Some(r[1]),
            exp_down: Some(r[2]),
            obs: Some(r[3]),
        }
    }

    /// `small_grid` of section 5: five parent masses, four LSP masses each.
    fn small_grid() -> Vec<Point> {
        let exp0 = [
            0.26, 0.32, 0.38, 0.44, 0.51, 0.57, 0.63, 0.69, 0.76, 0.82, 0.88, 0.94, 1.01, 1.07, 1.13, 1.19, 1.26, 1.32,
            1.38, 1.44,
        ];
        (0..20)
            .map(|i| {
                let mp = 10 + 5 * (i as i64 / 4);
                let r = exp0[i];
                point(mp, mp - 2 - 2 * (i as i64 % 4), [r, 1.4 * r, 0.7 * r, 1.1 * r])
            })
            .collect()
    }

    #[test]
    fn planes_spec_section_5() {
        let points = small_grid();
        let plane = Plane::new(&points);
        assert_eq!([plane.max_mp, plane.min_mc, plane.max_mc, plane.min_dm, plane.max_dm], [30, 2, 28, 2, 8]);
        let h = plane.hist(Kind::Exp, false);
        assert_eq!((h.x.n, h.x.min, h.x.max, h.y.n, h.y.min, h.y.max), (32, 0.0, 31.0, 29, 3.0, 29.0));
        assert_eq!(h.c.iter().flatten().filter(|v| **v != 0.0).count(), 347);
        let h = plane.hist(Kind::Exp, true);
        assert_eq!((h.y.n, h.y.min, h.y.max), (7, 3.0, 9.0));
        assert_eq!(h.c.iter().flatten().filter(|v| **v != 0.0).count(), 126);
        assert!((h.c[10][5] - 0.437045).abs() < 1e-6 && (h.c[30][0] - 1.275634).abs() < 1e-6);
        let near = |got: Vec<(f64, f64)>, want: &[(f64, f64)]| {
            got.len() == want.len()
                && got.iter().zip(want).all(|(a, b)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9)
        };
        let dm_exp =
            [(20.828125, 7.714285714286), (21.796875, 6.857142857143), (21.796875, 6.0), (22.765625, 5.142857142857)];
        let dm_exp = [&dm_exp[..], &[(22.765625, 4.285714285714), (23.734375, 3.428571428571)]].concat();
        assert!(near(plane.contour(Kind::Exp, true), &dm_exp));
        let dm_obs =
            [(18.890625, 7.714285714286), (19.859375, 6.857142857143), (19.859375, 6.0), (20.828125, 5.142857142857)];
        let dm_obs = [&dm_obs[..], &[(21.796875, 4.285714285714), (21.796875, 3.428571428571)]].concat();
        assert!(near(plane.contour(Kind::Obs, true), &dm_obs));
        let mc = plane.contour(Kind::Exp, false);
        assert_eq!(mc.len(), 42);
        assert!(near(mc[..2].to_vec(), &[(10.171875, 3.448275862069), (10.171875, 4.344827586207)]));
        assert!(near(mc[40..].to_vec(), &[(20.828125, 4.344827586207), (20.828125, 3.448275862069)]));

        // one point (no triangles): an empty plane; no points: every extreme -1
        let one = [point(12, 9, [0.5; 4])];
        let plane = Plane::new(&one);
        let h = plane.hist(Kind::Exp, false);
        assert_eq!((h.x.n, h.y.n, h.y.min, h.y.max), (14, 4, 10.0, 10.0));
        assert!(h.c.iter().flatten().all(|v| *v == 0.0) && plane.contour(Kind::Exp, true).is_empty());
        let none = Plane::new(&[]);
        assert_eq!([none.max_mp, none.min_mc, none.max_mc, none.min_dm, none.max_dm], [-1; 5]);
    }
}
