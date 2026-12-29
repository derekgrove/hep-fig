//! 2D mass-plane exclusion limit figures: two canvases, `can_MC` (daughter mass `m_2` against parent mass `m_1`) and
//! `can_dM` (mass splitting `#Delta m = m_1 - m_2` against parent mass `m_1`).
//!
//! - Each plane interpolates `1/r` over Delaunay triangles ([`crate::render::delaunay`]), fills boundary gaps from
//!   the right and above, and inverts back to `r`; the `can_MC` plane stays below the smallest mass splitting of the
//!   input (`docs/cleanroom/limits_contours.md`).
//! - When a cross-section table (`--xsec FILE`) is supplied, filled bins are scaled to `r * sigma(m_1)` (fb);
//!   otherwise the signal-strength upper limit `r` is plotted directly on a log kViridis scale (20 levels).
//! - Expected and ±1σ exclusion contours (`r <= 1`) are drawn as smooth curves: solid for expected, dashed for ±1σ.

use super::xsec::XsecTable;
use super::Ku;
use crate::limits::{Limits, Point};
use crate::plots::{Experiment, NamedPalette, RasterMode, Theme, TitleAlign};
use crate::render::axis::{self, pixel as pix, HorizontalAxis, Side, VerticalAxis};
use crate::render::colors;
use crate::render::curve::smooth_curve;
use crate::render::delaunay::Interpolator;
use crate::render::hist;
use crate::render::pad::{Frame, PadRect};
use crate::render::zaxis::{self, PaletteAxis};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::styles::{Figure, LimitsOptions, Preset};

/// The drawn canvas of `TCanvas(700, 600)`.
const W: f64 = 696.0;
const H: f64 = 572.0;
const PT: f64 = 566.929_133_858_267_7 / W;
const LEFT: f64 = 0.15;
const RIGHT: f64 = 0.2;
const BOTTOM: f64 = 0.15;
const TOP: f64 = 0.07;
const NDIVZ: i32 = 20;
/// An axis of whole masses has one bin per GeV up to this many, and [`COARSE_BINS`] beyond.
const MAX_GEV_BINS: f64 = 5000.0;
const COARSE_BINS: usize = 2000;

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
    /// The bins a zoom to [lo, hi] shows (see [`hist::zoom_bins`]).
    fn zoom(&self, lo: f64, hi: f64) -> (usize, usize) {
        hist::zoom_bins(self.n, |i| self.low(i), lo, hi)
    }
}

/// A TH2D: contents[x][y].
struct Hist {
    x: Axis,
    y: Axis,
    c: Vec<Vec<f64>>,
}

/// The mass-plane extremes over all input points.
struct Plane<'a> {
    points: &'a [Point],
    min_mp: f64,
    max_mp: f64,
    min_mc: f64,
    max_mc: f64,
    min_dm: f64,
    max_dm: f64,
}

impl<'a> Plane<'a> {
    /// The mass extremes over all points, whichever limits they have (`docs/cleanroom/limits_contours.md` section 2);
    /// -1 each without points.
    fn new(points: &'a [Point]) -> Plane<'a> {
        let extreme = |f: fn(&Point) -> f64, largest: bool| {
            let mut values = points.iter().map(f).filter(|v| v.is_finite());
            let Some(first) = values.next() else {
                return -1.0;
            };
            values.fold(
                first,
                |acc, v| if largest { acc.max(v) } else { acc.min(v) },
            )
        };
        Plane {
            points,
            min_mp: extreme(|p| p.mp, false),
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
                xs.push(p.mp);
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
        let has_frac = self
            .points
            .iter()
            .any(|p| (p.mp - p.mp.round()).abs() > 1e-9 || (p.mc - p.mc.round()).abs() > 1e-9);
        let (x, y) = if has_frac {
            let x_max = self.max_mp.ceil() + 1.0;
            let x_bins = (x_max * 2.0).round().clamp(1.0, 2000.0) as usize;
            let x = Axis {
                n: x_bins,
                min: 0.0,
                max: x_max,
            };
            let (y_min, y_max) = if dm {
                (self.min_dm.floor(), self.max_dm.ceil() + 0.5)
            } else {
                (self.min_mc.floor(), self.max_mc.ceil() + 0.5)
            };
            let y_bins = ((y_max - y_min) * 2.0).round().clamp(1.0, 2000.0) as usize;
            let y = Axis {
                n: y_bins,
                min: y_min,
                max: y_max,
            };
            (x, y)
        } else {
            // one bin per GeV; whole numbers of any size, so the arithmetic stays in f64
            let axis = |bins: f64, min: f64, max: f64| Axis {
                n: if bins <= MAX_GEV_BINS {
                    bins.max(1.0) as usize
                } else {
                    COARSE_BINS
                },
                min,
                max,
            };
            let (max_mp, min_mc) = (self.max_mp.round(), self.min_mc.round());
            let max_mc = self.max_mc.round();
            let (min_dm, max_dm) = (self.min_dm.round(), self.max_dm.round());
            let x = axis(max_mp + 2.0, 0.0, max_mp + 1.0);
            let y = if dm {
                axis(max_dm + 1.0 - min_dm, min_dm + 1.0, max_dm + 1.0)
            } else {
                axis(max_mp + 1.0 - min_mc, min_mc + 1.0, max_mc + 1.0)
            };
            (x, y)
        };
        let surface = self.graph(k, |p| if dm { p.mp - p.mc } else { p.mc });
        let mut c: Vec<Vec<f64>> = (0..x.n)
            .map(|i| {
                let cx = x.center(i);
                (0..y.n)
                    .map(|j| {
                        let cy = y.center(j);
                        if !dm && cx - cy < self.min_dm {
                            0.0
                        } else {
                            surface.interpolate(cx, cy)
                        }
                    })
                    .collect()
            })
            .collect();
        // from the right: down each column, a cell under a covered one takes the nearest value right of it
        let mut nearest = vec![0.0; y.n];
        for column in c.iter_mut().rev() {
            let mut covered = false;
            for (v, near) in column.iter_mut().zip(&mut nearest).rev() {
                if *v > 0.0 {
                    (covered, *near) = (true, *v);
                } else if covered && *near > 0.0 {
                    *v = *near;
                }
            }
        }
        // from above: along each row, a cell right of a covered one takes the nearest value above it
        let mut nearest = vec![0.0; x.n];
        for j in (0..y.n).rev() {
            let mut covered = false;
            for (column, near) in c.iter_mut().zip(&mut nearest) {
                let v = &mut column[j];
                if *v > 0.0 {
                    (covered, *near) = (true, *v);
                } else if covered && *near > 0.0 {
                    *v = *near;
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

/// Scale every filled bin by the user-supplied cross-section table at its parent mass.
fn scale_by_xsec(h: &mut Hist, table: &XsecTable) {
    for (ix, column) in h.c.iter_mut().enumerate() {
        let sigma = table.at(h.x.center(ix));
        column
            .iter_mut()
            .filter(|v| **v > 0.0)
            .for_each(|v| *v *= sigma);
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
    Stroke {
        color,
        width: width * 0.75 / PT,
        dash: dash(style),
    }
}

/// What one canvas shows.
struct View<'a> {
    hist: &'a Hist,
    xr: (usize, usize),
    yr: (usize, usize),
    xtitle: &'a str,
    ytitle: &'a str,
    ztitle: &'a str,
    palette: &'a [Color],
    ndivz: i32,
    rasterize: RasterMode,
    grid: bool,
    font: u16,
    title_align: TitleAlign,
    frame_width: f64,
    /// MC: the frame is outlined twice and the axes come before the palette.
    mc: bool,
}

/// The canvas up to the texts: frame, cells, axes, palette (in the order ROOT paints `COLZ` for each canvas).
fn paint_hist(v: &View) -> Result<(Canvas, Frame), String> {
    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).ceil(), (H * PT).ceil());
    let canvas = PadRect::canvas(W, H);
    let text = canvas.text();
    let black = Stroke::solid(Color::BLACK, v.frame_width * c.line_unit());
    let grid = Stroke {
        color: Color::BLACK,
        width: c.line_unit(),
        dash: dash(3),
    };
    let h = v.hist;
    let (xmin, xmax) = (h.x.low(v.xr.0), h.x.low(v.xr.1 + 1));
    let (ymin, ymax) = (h.y.low(v.yr.0), h.y.low(v.yr.1 + 1));
    let f = canvas.frame(LEFT, RIGHT, BOTTOM, TOP, xmin, xmax, ymin, ymax);
    for _ in 0..if v.mc { 2 } else { 1 } {
        c.root_box(f.x0, f.top, f.x1, f.bottom, Color::WHITE, 1.0);
        c.rect(
            f.x0,
            f.top,
            f.x1 - f.x0,
            f.bottom - f.top,
            None,
            Some(&black),
        );
    }
    let z_range = paint_cells(&mut c, &f, h, v.xr, v.yr, v.palette, v.ndivz, v.rasterize)?;
    let pal = |c: &mut Canvas| {
        if let Some((hmin, hmax)) = z_range {
            PaletteAxis {
                x1: f.x1 + 0.1 * 0.05 * W,
                x2: f.x1 + 0.05 * W,
                bottom: f.bottom,
                top: f.top,
                canvas: (W, H),
                colors: v.palette,
                ndivz: v.ndivz,
                hmin,
                hmax,
                log: true,
                label_size: 0.045,
                label_offset: 0.005,
                font: v.font,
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
    // x axis and title (centred or end-aligned per theme), y axis and title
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
        font: v.font,
        grid_to: if v.grid { Some(f.top) } else { None },
    }
    .draw(&mut c, &text, &black, &grid);
    let xt = v.xtitle.replace('\\', "#");
    let ty = f.bottom + 1.6 * 0.05 * (1.08f32 as f64) * H;
    let (xt_x, xt_align) = match v.title_align {
        TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
        TitleAlign::End => (f.x1, 32),
    };
    Latex::new(&xt, pix(xt_x), pix(ty), 0.05, v.font, xt_align).draw(&mut c, &text);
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
        font: v.font,
        grid_to: if v.grid { Some(f.x1) } else { None },
    }
    .draw(&mut c, &text, &black, &grid);
    let yt = v.ytitle.replace('\\', "#");
    let tx = f.x0 - 1.6 * 0.05 * (1.12f32 as f64) * W;
    let (yt_y, yt_align) = match v.title_align {
        TitleAlign::Center => (0.5 * (f.top + f.bottom), 22),
        TitleAlign::End => (f.top, 32),
    };
    Latex::new(&yt, pix(tx), pix(yt_y), 0.05, v.font, yt_align)
        .angle(90.0)
        .draw(&mut c, &text);
    if v.mc {
        pal(&mut c);
    }
    Ok((c, f))
}

/// The cells of the bins `xr` x `yr` (1-based, inclusive; bins 0 and n + 1 are empty) on a log colour scale in
/// `ndivz` levels of `palette`, each clipped to the frame; returns the scale's (minimum, maximum), or none when
/// nothing is positive and no cell is drawn. Dense grids are optionally embedded as a lossless compressed PNG
/// layer while axes, contours, and labels remain pure vector.
#[allow(clippy::too_many_arguments)]
fn paint_cells(
    c: &mut Canvas,
    f: &Frame,
    h: &Hist,
    xr: (usize, usize),
    yr: (usize, usize),
    palette: &[Color],
    ndivz: i32,
    rasterize: RasterMode,
) -> Result<Option<(f64, f64)>, String> {
    let content = |ix: usize, iy: usize| {
        let inside = (1..=h.x.n).contains(&ix) && (1..=h.y.n).contains(&iy);
        if inside {
            h.c[ix - 1][iy - 1]
        } else {
            0.0
        }
    };
    let shown =
        || (xr.0..=xr.1).flat_map(move |ix| (yr.0..=yr.1).map(move |iy| (ix, iy, content(ix, iy))));
    let (mut lo, hi) = shown().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (_, _, v)| {
        (lo.min(v), hi.max(v))
    });
    if hi.is_nan() || hi <= 0.0 {
        return Ok(None);
    }
    if lo <= 0.0 || lo >= hi {
        lo = (0.001 * hi).min(1.0);
    }
    let level_opt = |v: f64| -> Option<i32> {
        if v == 0.0 || (v > 0.0 && v < lo) {
            None
        } else if v < 0.0 {
            Some(0)
        } else {
            Some(zaxis::level_of(v, lo, hi, true, ndivz))
        }
    };

    let nx_shown = xr.1.saturating_sub(xr.0) + 1;
    let ny_shown = yr.1.saturating_sub(yr.0) + 1;
    let use_raster = match rasterize {
        RasterMode::Always => true,
        RasterMode::Never => false,
        RasterMode::Auto => nx_shown.saturating_mul(ny_shown) > 2500,
    };

    if use_raster {
        let mut rgba = vec![0u8; nx_shown * ny_shown * 4];
        for iy in yr.0..=yr.1 {
            let py = yr.1 - iy; // PNG row 0 is the top of the frame
            let row_off = py * nx_shown * 4;
            for ix in xr.0..=xr.1 {
                let Some(level) = level_opt(content(ix, iy)) else {
                    continue;
                };
                let col = palette[zaxis::level_index(level, ndivz, palette.len())];
                let off = row_off + (ix - xr.0) * 4;
                rgba[off] = (col.0.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[off + 1] = (col.1.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[off + 2] = (col.2.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[off + 3] = 255;
            }
        }
        c.raster_rgba(
            f.x0,
            f.top,
            f.x1 - f.x0,
            f.bottom - f.top,
            nx_shown as u32,
            ny_shown as u32,
            &rgba,
        )?;
    } else {
        let clamp_x = |x: f64| f.px(f.ux(x).clamp(f.ux_min(), f.ux_max()));
        let clamp_y = |y: f64| f.py(f.uy(y).clamp(f.uy_min(), f.uy_max()));
        // Horizontal run-length merge of adjacent identical-colour cells for compact vector PDFs
        for iy in yr.0..=yr.1 {
            let (y1, y2) = (clamp_y(h.y.low(iy)), clamp_y(h.y.low(iy + 1)));
            if y1 == y2 {
                continue;
            }
            let mut ix = xr.0;
            while ix <= xr.1 {
                let Some(level) = level_opt(content(ix, iy)) else {
                    ix += 1;
                    continue;
                };
                let start = ix;
                ix += 1;
                while ix <= xr.1 && level_opt(content(ix, iy)) == Some(level) {
                    ix += 1;
                }
                let colour = palette[zaxis::level_index(level, ndivz, palette.len())];
                let (x1, x2) = (clamp_x(h.x.low(start)), clamp_x(h.x.low(ix)));
                if x1 != x2 {
                    c.root_box(x1, y2, x2, y1, colour, 1.0);
                }
            }
        }
    }
    Ok(Some((lo, hi)))
}

/// The contours (`TGraph::Draw("same C")`) and the legend's lines.
fn paint_contours(c: &mut Canvas, f: &Frame, lines: &[(Vec<(f64, f64)>, Stroke)]) {
    for (pts, s) in lines {
        let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().copied().unzip();
        for pl in smooth_curve(&xs, &ys, (f.ux_min(), f.uy_min(), f.ux_max(), f.uy_max())) {
            let px: Vec<(f64, f64)> = pl.iter().map(|&(x, y)| (f.px(x), f.py(y))).collect();
            c.polyline(&px, s);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ndc_latex_font(
    c: &mut Canvas,
    text: &Pad,
    s: &str,
    x: f64,
    y: f64,
    size: f64,
    font: u16,
    align: u8,
) {
    let canvas = PadRect::canvas(W, H);
    Latex::new(s, pix(canvas.x(x)), pix(canvas.y(y)), size, font, align).draw(c, text);
}

fn ndc_line(c: &mut Canvas, x1: f64, y1: f64, x2: f64, y2: f64, s: &Stroke) {
    let canvas = PadRect::canvas(W, H);
    c.line(canvas.x(x1), canvas.y(y1), canvas.x(x2), canvas.y(y2), s);
}

#[allow(clippy::too_many_arguments)]
fn draw_contour_key(
    c: &mut Canvas,
    text: &Pad,
    x: f64,
    y: f64,
    solid_color: Color,
    band_color: Color,
    show_obs: bool,
    font: u16,
    framed: bool,
) {
    let canvas = PadRect::canvas(W, H);
    let row_step = 0.055;
    let box_x = canvas.x(x - 0.012);
    let box_y = canvas.y(y + 0.032);
    let box_w = canvas.x(x + 0.255) - box_x;
    let bot_ndc = if show_obs {
        y - row_step - 0.032
    } else {
        y - 0.032
    };
    let box_h = canvas.y(bot_ndc) - box_y;
    if framed {
        let border = Stroke::solid(Color(0.75, 0.75, 0.75), c.line_unit());
        c.rect(
            box_x,
            box_y,
            box_w,
            box_h,
            Some(Color::WHITE),
            Some(&border),
        );
    } else {
        c.root_box(
            box_x,
            box_y,
            box_x + box_w,
            box_y + box_h,
            Color::WHITE,
            0.86,
        );
    }
    let exp_y = if show_obs {
        ndc_latex_font(c, text, "observed", x + 0.05, y, 0.035, font, 12);
        ndc_line(c, x, y, x + 0.04, y, &stroke(Color::BLACK, 2.5, 1));
        y - row_step
    } else {
        y
    };
    ndc_latex_font(
        c,
        text,
        "expected #pm 1 #sigma",
        x + 0.05,
        exp_y,
        0.035,
        font,
        12,
    );
    ndc_line(c, x, exp_y, x + 0.04, exp_y, &stroke(solid_color, 2.5, 1));
    ndc_line(
        c,
        x,
        exp_y + 0.012,
        x + 0.04,
        exp_y + 0.012,
        &stroke(band_color, 2.0, 3),
    );
    ndc_line(
        c,
        x,
        exp_y - 0.012,
        x + 0.04,
        exp_y - 0.012,
        &stroke(band_color, 2.0, 3),
    );
}

fn data_x_range(h: &Hist, plane: &Plane) -> (usize, usize) {
    if plane.min_mp >= 0.0 && plane.min_mp < plane.max_mp {
        let (a, b) = h.x.zoom(plane.min_mp, plane.max_mp);
        (a.max(1), b.min(h.x.n))
    } else {
        (1, h.x.n)
    }
}

pub(super) fn draw(
    ku: &Ku,
    limits: &Limits,
    options: &LimitsOptions,
) -> Result<Vec<Figure>, String> {
    let xsec = match &options.xsec {
        Some(path) => Some(XsecTable::load(path)?),
        None => None,
    };
    let plane = Plane::new(&limits.points);
    let has_obs = limits.points.iter().any(|p| p.obs.is_some());
    let text = PadRect::canvas(W, H).text();
    let magenta = colors::root(colors::K_MAGENTA).unwrap_or(Color::BLACK);
    let magenta1 = colors::root(colors::K_MAGENTA + 1).unwrap_or(Color::BLACK);
    let xtitle = options.x_title.as_deref().unwrap_or("m_{1} [GeV]");
    let ytitle = options.y_title.as_deref().unwrap_or("m_{2} [GeV]");
    let dmtitle = options.dm_title.as_deref().unwrap_or("#Delta m [GeV]");
    let default_z = if xsec.is_some() {
        "95% CL cross-section upper limit [fb]"
    } else {
        "95% CL upper limit on r"
    };
    let ztitle = options.z_title.as_deref().unwrap_or(default_z);

    let eff_exp = options.experiment.or(ku.experiment);
    let themed =
        options.preset == Preset::Generic || ku.preset == Preset::Generic || eff_exp.is_some();
    let theme = themed
        .then(|| Theme::for_experiment(eff_exp.unwrap_or(Experiment::Cms), None, None, None, None));
    let font = theme.map_or(42, |t| t.font);
    let grid = theme.is_none_or(|t| t.grid);
    let title_align = theme.map_or(TitleAlign::Center, |t| t.title_align);
    let frame_width = theme.map_or(1.0, |t| t.frame_width);
    let legend_frame = theme.is_none_or(|t| t.legend_frame);

    let default_cms = theme.map_or_else(
        || "#bf{CMS} #it{Preliminary}".to_string(),
        |t| t.experiment.format_stamp("Preliminary"),
    );
    let cms = options
        .cms_label
        .as_deref()
        .or(ku.exp_label.as_deref())
        .unwrap_or(&default_cms);
    let lumi = options.lumi_label.as_deref();

    let (pal_kind, pal_rev) = match &options.palette {
        Some(name) => NamedPalette::parse_strict(name).ok_or_else(|| {
            format!(
                "unknown --palette '{name}' (available: {}, optionally with _r suffix)",
                NamedPalette::ALL_NAMES.join(", ")
            )
        })?,
        None => (NamedPalette::Viridis, false),
    };
    let palette = pal_kind.colors(pal_rev);
    let ndivz = options.n_levels.unwrap_or(NDIVZ as usize).clamp(2, 255) as i32;

    let decorate = |c: &mut Canvas, f: &Frame, contours: &[(Vec<(f64, f64)>, Stroke)]| {
        paint_contours(c, f, contours);
        if let Some(t) = theme {
            let header_bot =
                t.draw_experiment_header(c, &text, f, cms, lumi.unwrap_or(""), &[], 0.04);
            let key_y = if t.label_loc.is_inside_left() {
                (1.0 - (header_bot + 16.0) / H).clamp(0.24, 0.85)
            } else {
                0.85
            };
            draw_contour_key(
                c,
                &text,
                0.18,
                key_y,
                magenta,
                magenta1,
                has_obs,
                font,
                legend_frame,
            );
        } else {
            ndc_latex_font(c, &text, cms, 0.15, 0.95, 0.04, 42, 11);
            if let Some(l) = lumi {
                ndc_latex_font(c, &text, l, 0.80, 0.95, 0.04, 42, 31);
            }
            draw_contour_key(c, &text, 0.18, 0.85, magenta, magenta1, has_obs, 42, true);
        }
    };

    // ---- m2 vs m1 (can_MC)
    let mut h = plane.hist(Kind::Exp, false);
    if let Some(table) = &xsec {
        scale_by_xsec(&mut h, table);
    }
    let view = View {
        hist: &h,
        xr: data_x_range(&h, &plane),
        yr: (1, h.y.n),
        xtitle,
        ytitle,
        ztitle,
        palette: &palette,
        ndivz,
        rasterize: options.rasterize,
        grid,
        font,
        title_align,
        frame_width,
        mc: true,
    };
    let (mut c, f) = paint_hist(&view)?;
    let mut lines = vec![
        (plane.contour(Kind::Exp, false), stroke(magenta, 5.0, 1)),
        (plane.contour(Kind::Up, false), stroke(magenta1, 4.0, 7)),
        (plane.contour(Kind::Down, false), stroke(magenta1, 4.0, 7)),
    ];
    if has_obs {
        lines.push((
            plane.contour(Kind::Obs, false),
            stroke(Color::BLACK, 5.0, 1),
        ));
    }
    decorate(&mut c, &f, &lines);
    let can_mc = c;

    // ---- dM vs m1 (can_dM): colours from observed limits when present, else expected; observed + expected contours
    let mut h = plane.hist(if has_obs { Kind::Obs } else { Kind::Exp }, true);
    if let Some(table) = &xsec {
        scale_by_xsec(&mut h, table);
    }
    let view = View {
        hist: &h,
        xr: data_x_range(&h, &plane),
        yr: (1, h.y.n),
        xtitle,
        ytitle: dmtitle,
        ztitle,
        palette: &palette,
        ndivz,
        rasterize: options.rasterize,
        grid,
        font,
        title_align,
        frame_width,
        mc: false,
    };
    let (mut c, f) = paint_hist(&view)?;
    let mut lines = vec![
        (plane.contour(Kind::Exp, true), stroke(magenta, 5.0, 1)),
        (plane.contour(Kind::Up, true), stroke(magenta1, 4.0, 7)),
        (plane.contour(Kind::Down, true), stroke(magenta1, 4.0, 7)),
    ];
    if has_obs {
        lines.push((plane.contour(Kind::Obs, true), stroke(Color::BLACK, 5.0, 1)));
    }
    decorate(&mut c, &f, &lines);
    let can_dm = c;

    let stem = limits.name.replace('.', "_");
    Ok(vec![
        Figure {
            name: format!("{stem}_can_MC").into(),
            pages: vec![can_mc],
        },
        Figure {
            name: format!("{stem}_can_dM").into(),
            pages: vec![can_dm],
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid given top row first, as in `docs/cleanroom/limits_contours.md` section 4.1.
    fn grid(nx: usize, xmax: f64, rows_top_first: &[&[f64]]) -> Hist {
        let ny = rows_top_first.len();
        let c = (0..nx)
            .map(|i| (0..ny).map(|j| rows_top_first[ny - 1 - j][i]).collect())
            .collect();
        Hist {
            x: Axis {
                n: nx,
                min: 0.0,
                max: xmax,
            },
            y: Axis {
                n: ny,
                min: 1.0,
                max: 1.0 + 2.0 * ny as f64,
            },
            c,
        }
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
                grid(
                    5,
                    50.0,
                    &[&[2.05, 1.0, 0.0, 1.83, 0.51], &[1.57, 1.0, 2.28, 0.0, 1.0]],
                ),
                vec![(45.0, 2.0), (45.0, 4.0), (15.0, 4.0), (15.0, 2.0)],
                vec![(45.0, 4.0), (15.0, 4.0), (15.0, 2.0)],
            ),
            (
                grid(
                    6,
                    60.0,
                    &[
                        &[0.0, 0.0, 0.78, 1.74, -0.5, 0.0],
                        &[0.0, 0.7, 0.0, 0.03, 1.82, 0.84],
                    ],
                ),
                vec![(15.0, 2.0), (25.0, 4.0), (25.0, 4.0), (35.0, 2.0)],
                vec![(25.0, 4.0), (35.0, 2.0)],
            ),
            (
                grid(
                    3,
                    30.0,
                    &[&[1.45, 1.65, 2.01], &[0.0, 2.01, -0.5], &[1.0, 0.26, 2.31]],
                ),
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
                vec![
                    (45.0, 4.0),
                    (45.0, 6.0),
                    (45.0, 6.0),
                    (5.0, 4.0),
                    (5.0, 2.0),
                ],
                vec![
                    (45.0, 4.0),
                    (45.0, 6.0),
                    (45.0, 6.0),
                    (5.0, 4.0),
                    (5.0, 2.0),
                ],
            ),
        ];
        for (i, (h, mc, dm)) in cases.iter().enumerate() {
            assert_eq!(&edges(h, false), mc, "grid {i}, MC plane");
            assert_eq!(&edges(h, true), dm, "grid {i}, dM plane");
        }
    }

    fn point(mp: f64, mc: f64, r: [f64; 4]) -> Point {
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

    /// `small_grid` of section 5: five parent masses, four daughter masses each.
    fn small_grid() -> Vec<Point> {
        let exp0 = [
            0.26, 0.32, 0.38, 0.44, 0.51, 0.57, 0.63, 0.69, 0.76, 0.82, 0.88, 0.94, 1.01, 1.07,
            1.13, 1.19, 1.26, 1.32, 1.38, 1.44,
        ];
        (0..20)
            .map(|i| {
                let mp = (10 + 5 * (i / 4)) as f64;
                let r = exp0[i];
                point(
                    mp,
                    mp - 2.0 - 2.0 * (i % 4) as f64,
                    [r, 1.4 * r, 0.7 * r, 1.1 * r],
                )
            })
            .collect()
    }

    #[test]
    fn planes_spec_section_5() {
        let points = small_grid();
        let plane = Plane::new(&points);
        assert_eq!(
            [
                plane.max_mp,
                plane.min_mc,
                plane.max_mc,
                plane.min_dm,
                plane.max_dm
            ],
            [30.0, 2.0, 28.0, 2.0, 8.0]
        );
        let h = plane.hist(Kind::Exp, false);
        assert_eq!(
            (h.x.n, h.x.min, h.x.max, h.y.n, h.y.min, h.y.max),
            (32, 0.0, 31.0, 29, 3.0, 29.0)
        );
        assert_eq!(h.c.iter().flatten().filter(|v| **v != 0.0).count(), 347);
        let h = plane.hist(Kind::Exp, true);
        assert_eq!((h.y.n, h.y.min, h.y.max), (7, 3.0, 9.0));
        assert_eq!(h.c.iter().flatten().filter(|v| **v != 0.0).count(), 126);
        assert!((h.c[10][5] - 0.437045).abs() < 1e-6 && (h.c[30][0] - 1.275634).abs() < 1e-6);
        let near = |got: Vec<(f64, f64)>, want: &[(f64, f64)]| {
            got.len() == want.len()
                && got
                    .iter()
                    .zip(want)
                    .all(|(a, b)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9)
        };
        let dm_exp = [
            (20.828125, 7.714285714286),
            (21.796875, 6.857142857143),
            (21.796875, 6.0),
            (22.765625, 5.142857142857),
        ];
        let dm_exp = [
            &dm_exp[..],
            &[(22.765625, 4.285714285714), (23.734375, 3.428571428571)],
        ]
        .concat();
        assert!(near(plane.contour(Kind::Exp, true), &dm_exp));
        let dm_obs = [
            (18.890625, 7.714285714286),
            (19.859375, 6.857142857143),
            (19.859375, 6.0),
            (20.828125, 5.142857142857),
        ];
        let dm_obs = [
            &dm_obs[..],
            &[(21.796875, 4.285714285714), (21.796875, 3.428571428571)],
        ]
        .concat();
        assert!(near(plane.contour(Kind::Obs, true), &dm_obs));
        let mc = plane.contour(Kind::Exp, false);
        assert_eq!(mc.len(), 42);
        assert!(near(
            mc[..2].to_vec(),
            &[(10.171875, 3.448275862069), (10.171875, 4.344827586207)]
        ));
        assert!(near(
            mc[40..].to_vec(),
            &[(20.828125, 4.344827586207), (20.828125, 3.448275862069)]
        ));

        // one point (no triangles): an empty plane; no points: every extreme -1
        let one = [point(12.0, 9.0, [0.5; 4])];
        let plane = Plane::new(&one);
        let h = plane.hist(Kind::Exp, false);
        assert_eq!((h.x.n, h.y.n, h.y.min, h.y.max), (14, 4, 10.0, 10.0));
        assert!(
            h.c.iter().flatten().all(|v| *v == 0.0) && plane.contour(Kind::Exp, true).is_empty()
        );
        let none = Plane::new(&[]);
        assert_eq!(
            [
                none.max_mp,
                none.min_mc,
                none.max_mc,
                none.min_dm,
                none.max_dm
            ],
            [-1.0; 5]
        );
    }

    #[test]
    fn rasterized_limits_pdf_embeds_image_and_png_renders_colored_pixels_with_custom_palette() {
        // Dense grid: m1 in 100..260, m2 in 20..240 => >2500 Delaunay cells (triggers auto-rasterization!)
        let mut pts = Vec::new();
        for m1 in (100..=260).step_by(20) {
            for dm in [20, 40, 80, 120] {
                let m2 = m1 - dm;
                if m2 >= 20 {
                    let r = 0.25 + ((m1 - 100) as f64 / 160.0) * 1.4;
                    pts.push(point(
                        m1 as f64,
                        m2 as f64,
                        [r, 1.3 * r, 0.75 * r, 1.05 * r],
                    ));
                }
            }
        }
        let limits = Limits {
            name: "test_plane".into(),
            points: pts,
        };
        let opts = LimitsOptions {
            palette: Some("ylgnbu_r".into()),
            n_levels: Some(12),
            rasterize: RasterMode::Auto,
            ..LimitsOptions::default()
        };
        let figs = draw(&Ku::new(), &limits, &opts).unwrap();
        assert_eq!(figs.len(), 2);
        let mc_canvas = &figs[0].pages[0];
        let svg = mc_canvas.svg();
        assert!(
            svg.contains("data:image/png;base64,"),
            "expected auto-rasterized heatmap in dense limits plane"
        );
        let pdf = mc_canvas.to_pdf().unwrap();
        assert!(
            pdf.windows(15).any(|w| w == b"/Subtype /Image"),
            "PDF should embed ImageXObject for dense limits plane"
        );
        assert!(
            pdf.len() < 120_000,
            "rasterized dense limits PDF should stay compact, got {} bytes",
            pdf.len()
        );

        // Verify resvg actually renders coloured heatmap pixels in the PNG output
        let png = mc_canvas.to_png(100.0).unwrap();
        let img = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        let non_gray_pixels = img
            .pixels()
            .iter()
            .filter(|p| {
                let (r, g, b) = (p.red() as i32, p.green() as i32, p.blue() as i32);
                p.alpha() == 255 && ((r - g).abs() > 15 || (g - b).abs() > 15 || (r - b).abs() > 15)
            })
            .count();
        assert!(
            non_gray_pixels > 4000,
            "expected coloured raster heatmap pixels in limits PNG, got {non_gray_pixels}"
        );

        // Also verify vector mode works cleanly with horizontal RLE
        let vec_opts = LimitsOptions {
            rasterize: RasterMode::Never,
            ..opts
        };
        let vec_figs = draw(&Ku::new(), &limits, &vec_opts).unwrap();
        assert!(!vec_figs[0].pages[0]
            .svg()
            .contains("data:image/png;base64,"));
    }

    #[test]
    fn fractional_masses_and_observed_contour_draw_on_both_planes() {
        let mut pts = Vec::new();
        for m1 in [100.0, 125.0, 150.0, 175.0, 200.0] {
            for dm in [2.5, 5.0, 7.5, 10.0] {
                let m2 = m1 - dm;
                let exp0 = 0.4 + ((m1 - 100.0) / 100.0) * 1.1;
                let obs = 0.45 + ((m1 - 100.0) / 100.0) * 1.1;
                pts.push(point(m1, m2, [exp0, 1.3 * exp0, 0.75 * exp0, obs]));
            }
        }
        let limits = Limits {
            name: "frac_obs".into(),
            points: pts,
        };
        let figs = draw(&Ku::new(), &limits, &LimitsOptions::default()).unwrap();
        assert_eq!(figs.len(), 2);
        for fig in &figs {
            let svg = fig.pages[0].svg();
            assert!(!svg.contains("NaN"));
            assert!(
                svg.contains(">observed<"),
                "expected observed legend entry in {}",
                fig.name.display()
            );
            assert!(svg.contains("expected"));
        }

        // Without obs values, legend omits "observed"
        let no_obs_pts: Vec<Point> = limits
            .points
            .into_iter()
            .map(|mut p| {
                p.obs = None;
                p
            })
            .collect();
        let figs_no_obs = draw(
            &Ku::new(),
            &Limits {
                name: "no_obs".into(),
                points: no_obs_pts,
            },
            &LimitsOptions::default(),
        )
        .unwrap();
        assert!(!figs_no_obs[0].pages[0].svg().contains(">observed<"));
    }

    #[test]
    fn generic_preset_and_themes_customize_limits_while_ku_stays_unchanged() {
        let limits = Limits {
            name: "themed_limits".into(),
            points: small_grid(),
        };
        let ku_figs = draw(&Ku::new(), &limits, &LimitsOptions::default()).unwrap();
        let ku_svg = ku_figs[0].pages[0].svg();
        assert!(ku_svg.contains(">CMS<"));

        let atlas_opts = LimitsOptions {
            experiment: Some(Experiment::Atlas),
            preset: Preset::Generic,
            lumi_label: Some("140 fb^{-1} (13 TeV)".into()),
            ..LimitsOptions::default()
        };
        let atlas_figs = draw(&Ku::new(), &limits, &atlas_opts).unwrap();
        let atlas_svg = atlas_figs[0].pages[0].svg();
        assert!(!atlas_svg.contains("NaN") && !atlas_svg.contains("inf"));
        assert!(atlas_svg.contains(">ATLAS<") && atlas_svg.contains("140 fb"));
        assert!(atlas_figs[0].pages[0]
            .to_png(100.0)
            .unwrap()
            .starts_with(b"\x89PNG"));

        let lhcb_opts = LimitsOptions {
            experiment: Some(Experiment::Lhcb),
            preset: Preset::Generic,
            ..LimitsOptions::default()
        };
        let lhcb_figs = draw(&Ku::new(), &limits, &lhcb_opts).unwrap();
        let lhcb_svg = lhcb_figs[0].pages[0].svg();
        assert!(lhcb_svg.contains("LHCb") && lhcb_svg.contains("TeX Gyre Termes"));
    }

    #[test]
    fn whole_masses_get_a_bin_per_gev_up_to_a_limit() {
        let grid = |mp: f64| {
            let h = Plane::new(&[point(mp, mp - 10.0, [2.0; 4])]).hist(Kind::Exp, false);
            ((h.x.n, h.x.max), (h.y.n, h.y.min, h.y.max))
        };
        assert_eq!(grid(300.0), ((302, 301.0), (11, 291.0, 291.0)));
        assert_eq!(grid(4998.0), ((5000, 4999.0), (11, 4989.0, 4989.0)));
        assert_eq!(grid(4999.0), ((2000, 5000.0), (11, 4990.0, 4990.0)));
        assert_eq!(grid(1e300).0, (2000, 1e300));
    }
}
