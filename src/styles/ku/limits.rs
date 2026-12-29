//! 2D mass-plane exclusion limit figures: two canvases, `can_MC` (daughter mass `m_2` against parent mass `m_1`) and
//! `can_dM` (mass splitting `#Delta m = m_1 - m_2` against parent mass `m_1`).
//!
//! - Each plane interpolates `1/r` over Delaunay triangles ([`crate::render::delaunay`]), fills boundary gaps from
//!   the right and above, and inverts back to `r`; the `can_MC` plane stays below the smallest mass splitting of the
//!   input (`docs/cleanroom/limits_contours.md`).
//! - When a cross-section table (`--xsec FILE`) is supplied, filled bins are scaled to `r * sigma(m_1)` (fb);
//!   otherwise the signal-strength upper limit `r` is plotted directly on a log kViridis scale (20 levels).
//! - Expected and ±1σ exclusion contours (`r <= 1`) are drawn as smooth curves: solid for expected, dashed for ±1σ.

use std::ops::Range;

use super::xsec::XsecTable;
use super::Ku;
use crate::limits::{Limits, Point};
use crate::plots::{RasterMode, Theme, PAPER_WIDTH};
use crate::render::axis::{linear, HorizontalAxis, VerticalAxis};
use crate::render::colors;
use crate::render::curve::smooth_curve;
use crate::render::delaunay::Interpolator;
use crate::render::hist;
use crate::render::pad::PadRect;
use crate::render::zaxis::{self, PaletteAxis};
use crate::render::{Canvas, Color, Stroke};
use crate::styles::painter::{f32v, page, span, theme, Painter};
use crate::styles::{palette_named, Figure, LimitsOptions, Preset};

/// The drawn canvas of `TCanvas(700, 600)`.
const W: f64 = 696.0;
const H: f64 = 572.0;
const PT: f64 = PAPER_WIDTH / W;
const LEFT: f64 = 0.15;
const RIGHT: f64 = 0.2;
const BOTTOM: f64 = 0.15;
const TOP: f64 = 0.07;
/// Whole-GeV axes use 1 bin/GeV up to this limit, and [`COARSE_BINS`] beyond it.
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
    /// Center of bin `i` (0-based), matching `TAxis::GetBinCenter`.
    fn center(&self, i: usize) -> f64 {
        self.edge(i) + 0.5 * self.width()
    }
    /// Lower edge of bin `i` (0-based), equal to the upper edge of bin `i - 1`.
    fn edge(&self, i: usize) -> f64 {
        self.min + i as f64 * self.width()
    }
}

/// A TH2D: contents[x][y].
struct Hist {
    x: Axis,
    y: Axis,
    c: Vec<Vec<f64>>,
}

/// Mass-plane coordinate bounds over all input points.
struct Plane<'a> {
    points: &'a [Point],
    /// Min/max bounds for parent mass, daughter mass, and mass splitting `mp - mc`.
    mp: (f64, f64),
    mc: (f64, f64),
    dm: (f64, f64),
}

impl<'a> Plane<'a> {
    /// Computes mass bounds over all points regardless of which limit quantiles are present
    /// (`docs/cleanroom/limits_contours.md` section 2); defaults to `(-1, -1)` when empty.
    fn new(points: &'a [Point]) -> Plane<'a> {
        let range = |coord: fn(&Point) -> f64| {
            let values = points.iter().map(coord).filter(|v| v.is_finite());
            span(values).unwrap_or((-1.0, -1.0))
        };
        Plane {
            points,
            mp: range(|p| p.mp),
            mc: range(|p| p.mc),
            dm: range(|p| p.mp - p.mc),
        }
    }

    /// Builds the `TGraph2D` surface of `1/r` (or `r` where `r <= 0`) over `(mp, y(point))`.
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

    /// Computes grid axes: 0.5 GeV bins when any mass is fractional, 1 GeV bins for whole-GeV
    /// planes up to [`MAX_GEV_BINS`], and [`COARSE_BINS`] beyond that.
    fn axes(&self, dm: bool) -> (Axis, Axis) {
        let (low, high) = if dm { self.dm } else { self.mc };
        let mut masses = self.points.iter().flat_map(|p| [p.mp, p.mc]);
        if masses.any(|m| (m - m.round()).abs() > 1e-9) {
            let axis = |min: f64, max: f64| Axis {
                n: ((max - min) * 2.0).round().clamp(1.0, COARSE_BINS as f64) as usize,
                min,
                max,
            };
            let x = axis(0.0, self.mp.1.ceil() + 1.0);
            return (x, axis(low.floor(), high.ceil() + 0.5));
        }
        let axis = |bins: f64, min: f64, max: f64| Axis {
            n: if bins <= MAX_GEV_BINS {
                bins.max(1.0) as usize
            } else {
                COARSE_BINS
            },
            min,
            max,
        };
        let (max_mp, low, high) = (self.mp.1.round(), low.round(), high.round());
        // The MC plane counts rows up to the parent mass even if its axis ends earlier.
        let rows = if dm { high } else { max_mp } + 1.0 - low;
        let x = axis(max_mp + 2.0, 0.0, max_mp + 1.0);
        (x, axis(rows, low + 1.0, high + 1.0))
    }

    /// Evaluates the `r` grid for one limit kind on the MC or dM plane
    /// (`docs/cleanroom/limits_contours.md` section 3): interpolates `1/r` at bin centers,
    /// fills boundary gaps from the right and then from above, and inverts back to `r`.
    fn hist(&self, k: Kind, dm: bool) -> Hist {
        let (x, y) = self.axes(dm);
        let surface = self.graph(k, |p| if dm { p.mp - p.mc } else { p.mc });
        if surface.triangles() == 0 {
            return Hist {
                x,
                y,
                c: vec![vec![0.0; y.n]; x.n],
            };
        }
        let xs: Vec<f64> = (0..x.n).map(|i| x.center(i)).collect();
        let ys: Vec<f64> = (0..y.n).map(|j| y.center(j)).collect();
        let min_dm = self.dm.0;
        let mut c = surface.interpolate_grid(&xs, &ys, |cx, cy| dm || cx - cy >= min_dm);
        // Fill from the right: in each column, an empty cell below a covered one copies the nearest value to its right.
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
        // Fill from above: in each row, an empty cell to the right of a covered one copies the nearest value above it.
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

    /// Extracts contour points for one limit kind on one plane (`docs/cleanroom/limits_contours.md` section 4).
    fn contour(&self, k: Kind, dm: bool) -> Vec<(f64, f64)> {
        if self.points.iter().filter(|p| value(p, k).is_some()).count() < 3 {
            return Vec::new();
        }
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

/// Builds a stroke for a contour or legend entry from ROOT line width and dash lengths in points.
fn pen(color: Color, width: f64, dashes: &[f64]) -> Stroke {
    Stroke {
        color,
        width: width * 0.75 / PT,
        dash: (!dashes.is_empty()).then(|| dashes.iter().map(|d| d / PT).collect()),
    }
}

/// Shared configuration for both limit planes (`can_MC` and `can_dM`).
struct Setup<'a> {
    options: &'a LimitsOptions,
    plane: Plane<'a>,
    has_obs: bool,
    xsec: Option<XsecTable>,
    palette: Vec<Color>,
    levels: i32,
    theme: Theme,
    /// True when an explicit experiment or generic preset selects the themed header over ROOT's plain one.
    themed: bool,
    stamp: String,
    /// Colors for the expected contour and its ±1σ band.
    expected: Color,
    band: Color,
}

pub(super) fn draw(
    ku: &Ku,
    limits: &Limits,
    options: &LimitsOptions,
) -> Result<Vec<Figure>, String> {
    let experiment = options.experiment.or(ku.experiment);
    let generic = options.preset == Preset::Generic || ku.preset == Preset::Generic;
    let theme = theme(Preset::Generic, experiment);
    let stamp = options.cms_label.as_ref().or(ku.exp_label.as_ref());
    let magenta = |i: i32| colors::root(colors::K_MAGENTA + i).unwrap_or(Color::BLACK);
    let setup = Setup {
        options,
        plane: Plane::new(&limits.points),
        has_obs: limits.points.iter().any(|p| p.obs.is_some()),
        xsec: options.xsec.as_deref().map(XsecTable::load).transpose()?,
        palette: palette_named(options.palette.as_deref().unwrap_or("viridis"))?,
        levels: options.n_levels.unwrap_or(20).clamp(2, 255) as i32,
        theme,
        themed: generic || experiment.is_some(),
        stamp: stamp
            .cloned()
            .unwrap_or_else(|| theme.experiment.format_stamp("Preliminary")),
        expected: magenta(0),
        band: magenta(1),
    };
    let stem = limits.name.replace('.', "_");
    let figure = |(dm, plane): (bool, &str)| {
        Ok(Figure {
            name: format!("{stem}_can_{plane}").into(),
            pages: vec![draw_plane(&setup, dm)?],
        })
    };
    [(false, "MC"), (true, "dM")]
        .into_iter()
        .map(figure)
        .collect()
}

/// Draws the MC plane (`m2` vs. `m1`, colored by expected limits) or, when `dm` is true,
/// the dM plane (`m1 - m2` vs. `m1`, colored by observed limits if present).
fn draw_plane(s: &Setup, dm: bool) -> Result<Canvas, String> {
    let plane = &s.plane;
    let mut lines = vec![
        (Kind::Exp, pen(s.expected, 5.0, &[])),
        (Kind::Up, pen(s.band, 4.0, &[5.0, 5.0])),
        (Kind::Down, pen(s.band, 4.0, &[5.0, 5.0])),
    ];
    if s.has_obs {
        lines.push((Kind::Obs, pen(Color::BLACK, 5.0, &[])));
    }
    let coloured = if dm && s.has_obs {
        Kind::Obs
    } else {
        Kind::Exp
    };
    let mut cells = plane.hist(coloured, dm);
    let contour = |kind: Kind| {
        if kind == coloured {
            edges(&cells, dm)
        } else {
            plane.contour(kind, dm)
        }
    };
    let contours: Vec<_> = lines.iter().map(|(kind, _)| contour(*kind)).collect();
    if let Some(table) = &s.xsec {
        for (i, column) in cells.c.iter_mut().enumerate() {
            let sigma = table.at(cells.x.center(i));
            column
                .iter_mut()
                .filter(|v| **v > 0.0)
                .for_each(|v| *v *= sigma);
        }
    }

    // Visible columns spanning the parent-mass range (when non-degenerate).
    let (mut first, mut last) = (1, cells.x.n);
    let (lightest, heaviest) = plane.mp;
    if lightest >= 0.0 && lightest < heaviest {
        let edge = |bin: usize| cells.x.edge(bin - 1);
        let (a, b) = hist::zoom_bins(cells.x.n, edge, lightest, heaviest);
        (first, last) = (a.max(1), b.min(cells.x.n));
    }
    let pad = PadRect::canvas(W, H);
    let (xmin, xmax) = (cells.x.edge(first - 1), cells.x.edge(last));
    let (ymin, ymax) = (cells.y.edge(0), cells.y.edge(cells.y.n));
    let f = pad.frame(LEFT, RIGHT, BOTTOM, TOP, xmin, xmax, ymin, ymax);
    let mut p = Painter::new(page(W, H, PT), pad, f, &s.theme);
    p.frame_box();
    if !dm {
        p.frame_box();
    }
    let z_range = paint_cells(s, &mut p, &cells, first - 1..last)?;
    // ROOT draws the color bar after the axes on the MC plane and before them on the dM plane.
    if dm {
        draw_palette(s, &mut p, z_range);
    }
    let (xdiv, ydiv) = (linear(xmin, xmax, 510), linear(ymin, ymax, 510));
    let text = |given: &Option<String>, default: &str| {
        let text = given.as_deref().unwrap_or(default);
        text.replace('\\', "#")
    };
    p.draw_bottom_axis(&HorizontalAxis {
        grid_to: p.has_grid.then_some(f.top),
        ..p.bottom_axis(&xdiv, 0.045)
    });
    let title = text(&s.options.x_title, "m_{1} [GeV]");
    p.x_title(&title, 0.05, f32v(1.08));
    p.draw_left_axis(&VerticalAxis {
        grid_to: p.has_grid.then_some(f.x1),
        ..p.left_axis(&ydiv, 0.045)
    });
    let title = if dm {
        text(&s.options.dm_title, "#Delta m [GeV]")
    } else {
        text(&s.options.y_title, "m_{2} [GeV]")
    };
    p.y_title(&title, 0.05, f32v(1.12));
    if !dm {
        draw_palette(s, &mut p, z_range);
    }

    for (points, (_, line)) in contours.iter().zip(&lines) {
        let (xs, ys): (Vec<f64>, Vec<f64>) = points.iter().copied().unzip();
        for curve in smooth_curve(&xs, &ys, (xmin, ymin, xmax, ymax)) {
            let curve: Vec<_> = curve.iter().map(|&(x, y)| (f.px(x), f.py(y))).collect();
            p.canvas.polyline(&curve, line);
        }
    }
    let lumi = s.options.lumi_label.as_deref().unwrap_or("");
    let mut key_y = 0.85;
    if s.themed {
        let canvas = &mut p.canvas;
        let theme = s.theme;
        let bottom = theme.draw_experiment_header(canvas, &p.text, &f, &s.stamp, lumi, &[], 0.04);
        if theme.label_loc.is_inside_left() {
            key_y = (1.0 - (bottom + 16.0) / H).clamp(0.24, 0.85);
        }
    } else {
        p.write(&s.stamp, pad.x(0.15), pad.y(0.95), 0.04, 11);
        p.write(lumi, pad.x(0.80), pad.y(0.95), 0.04, 31);
    }
    draw_key(s, &mut p, key_y);
    Ok(p.canvas)
}

/// Draws the color bar for `range` with its axis title.
fn draw_palette(s: &Setup, p: &mut Painter, range: Option<(f64, f64)>) {
    let Some((hmin, hmax)) = range else {
        return;
    };
    let title = match &s.options.z_title {
        Some(given) => given,
        None if s.xsec.is_some() => "95% CL cross-section upper limit [fb]",
        None => "95% CL upper limit on r",
    };
    let f = p.frame;
    PaletteAxis {
        x1: f.x1 + 0.1 * 0.05 * W,
        x2: f.x1 + 0.05 * W,
        bottom: f.bottom,
        top: f.top,
        canvas: (W, H),
        colors: &s.palette,
        ndivz: s.levels,
        hmin,
        hmax,
        log: true,
        label_size: 0.045,
        label_offset: 0.005,
        font: p.font,
        tick_size: 0.03,
        title,
        title_size: 0.05,
        title_offset: f32v(1.15),
    }
    .draw(&mut p.canvas, &p.text);
}

/// Paints columns `shown` (0-based) on a log color scale clipped to the frame.
/// Returns `Some((z_min, z_max))`, or `None` when no positive values exist. Dense grids can be
/// embedded as a lossless PNG layer while axes, contours, and labels stay vector.
fn paint_cells(
    s: &Setup,
    p: &mut Painter,
    h: &Hist,
    shown: Range<usize>,
) -> Result<Option<(f64, f64)>, String> {
    let values = h.c[shown.clone()].iter().flatten();
    let ends = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut lo, hi) = values.fold(ends, |(lo, hi), &v| (lo.min(v), hi.max(v)));
    if hi <= 0.0 {
        return Ok(None);
    }
    if lo <= 0.0 || lo >= hi {
        lo = (0.001 * hi).min(1.0);
    }
    let level = |v: f64| {
        if v == 0.0 || (v > 0.0 && v < lo) {
            None
        } else if v < 0.0 {
            Some(0)
        } else {
            Some(zaxis::level_of(v, lo, hi, true, s.levels))
        }
    };
    let color_of = |lvl| s.palette[zaxis::level_index(lvl, s.levels, s.palette.len())];

    let f = p.frame;
    let (columns, rows) = (shown.len(), h.y.n);
    let raster = match s.options.rasterize {
        RasterMode::Always => true,
        RasterMode::Never => false,
        RasterMode::Auto => columns * rows > 2500,
    };
    if raster {
        // Precompute the discrete RGBA lookup table once instead of per pixel (levels run 0..=s.levels).
        let lut: Vec<[u8; 4]> = (0..=s.levels)
            .map(|lvl| {
                let Color(r, g, b) = color_of(lvl);
                let [r, g, b] = [r, g, b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                [r, g, b, 255]
            })
            .collect();
        let mut rgba = vec![0u8; columns * rows * 4];
        let cols = &h.c[shown];
        let mut offset = 0usize;
        for j in (0..rows).rev() {
            for col in cols {
                let v = col[j];
                if v != 0.0 {
                    if let Some(lvl) = level(v) {
                        let idx = lvl.clamp(0, s.levels) as usize;
                        rgba[offset..offset + 4].copy_from_slice(&lut[idx]);
                    }
                }
                offset += 4;
            }
        }
        let (w, h) = (f.x1 - f.x0, f.bottom - f.top);
        let (columns, rows) = (columns as u32, rows as u32);
        p.canvas
            .raster_rgba(f.x0, f.top, w, h, columns, rows, &rgba)?;
        return Ok(Some((lo, hi)));
    }
    // Merge adjacent cells at the same level into one rectangle for compact vector PDFs.
    let column = |i: usize| f.px(h.x.edge(i).clamp(f.xmin, f.xmax));
    let row = |j: usize| f.py(h.y.edge(j).clamp(f.ymin, f.ymax));
    for j in 0..rows {
        let (bottom, top) = (row(j), row(j + 1));
        if bottom == top {
            continue;
        }
        let levels: Vec<Option<i32>> = h.c[shown.clone()].iter().map(|c| level(c[j])).collect();
        let mut end = shown.start;
        for run in levels.chunk_by(|a, b| a == b) {
            let start = end;
            end += run.len();
            let (x0, x1) = (column(start), column(end));
            if let Some(lvl) = run[0].filter(|_| x0 != x1) {
                p.canvas.root_box(x0, top, x1, bottom, color_of(lvl), 1.0);
            }
        }
    }
    Ok(Some((lo, hi)))
}

/// Draws the contour legend starting at pad fraction `y` (observed if present, then expected ± 1σ).
fn draw_key(s: &Setup, p: &mut Painter, y: f64) {
    const X: f64 = 0.18;
    const ROW: f64 = 0.055;
    let pad = p.pad;
    let expected = if s.has_obs { y - ROW } else { y };
    let (x0, x1) = (pad.x(X - 0.012), pad.x(X + 0.255));
    let (y0, y1) = (pad.y(y + 0.032), pad.y(expected - 0.032));
    if s.theme.legend_frame {
        let border = Stroke::solid(Color(0.75, 0.75, 0.75), p.canvas.line_unit());
        let (w, h) = (x1 - x0, y1 - y0);
        p.canvas
            .rect(x0, y0, w, h, Some(Color::WHITE), Some(&border));
    } else {
        p.canvas.root_box(x0, y0, x1, y1, Color::WHITE, 0.86);
    }
    let line = |p: &mut Painter, y: f64, pen: &Stroke| {
        let row = pad.y(y);
        p.canvas.line(pad.x(X), row, pad.x(X + 0.04), row, pen);
    };
    if s.has_obs {
        p.write("observed", pad.x(X + 0.05), pad.y(y), 0.035, 12);
        line(p, y, &pen(Color::BLACK, 2.5, &[]));
    }
    let (x, row) = (pad.x(X + 0.05), pad.y(expected));
    p.write("expected #pm 1 #sigma", x, row, 0.035, 12);
    line(p, expected, &pen(s.expected, 2.5, &[]));
    let band = pen(s.band, 2.0, &[1.0, 2.0]);
    line(p, expected + 0.012, &band);
    line(p, expected - 0.012, &band);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plots::Experiment;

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
            [plane.mp.1, plane.mc.0, plane.mc.1, plane.dm.0, plane.dm.1],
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
            [none.mp.1, none.mc.0, none.mc.1, none.dm.0, none.dm.1],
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
