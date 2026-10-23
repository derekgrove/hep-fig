// The colour levels and the palette are derived from ROOT 6.30 hist/histpainter/src/THistPainter.cxx,
// hist/histpainter/src/TPaletteAxis.cxx and hist/hist/src/TH1.cxx (LGPL-2.1-or-later);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! The 2D yield tables of CascadesCombine's `PlotYields.x` (60032a6), as ROOT 6.30 draws a `TH2D` with option
//! `COLZ`.
//!
//! - a 1200x700 canvas, margins left and right 0.13, bottom 0.17, top 0.06, grid in x and y;
//! - one cell per (bin, process), coloured with ROOT's default palette (kBird, 20 levels), logarithmic for the
//!   yield, raw and effective tables; empty cells (and, on a log scale, cells below the scale) left white;
//! - every cell's value in red, `%.2g` below 1 and `%.3g` above (values under 1e-5 shown as 0 except in the yield
//!   and raw tables), size 0.04 less 0.0016 per bin beyond 10;
//! - Z_bi: the colour scale spans the signal Z_bi values only, and the "Total Bkg" row is covered by white boxes
//!   with its numbers in black;
//! - bin names along x (2/3 of 0.039 less 0.001 per bin beyond 5, tilted 20 degrees when one is wider than a bin),
//!   process titles along y;
//! - the palette on the right with the table's title, and "#bf{CMS} Preliminary" at (0.13, 0.947).

use crate::cutflow::{Kind, Mode, Table};
use crate::render::axis::{self, format_g, Side, VerticalAxis};
use crate::render::palette::level_color;
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::{dotted, pix, thin, Ku, H, PT, W};

const LEFT: f64 = 0.13;
const RIGHT: f64 = 0.13;
const BOTTOM: f64 = 0.17;
const TOP: f64 = 0.06;
/// Contour levels (`gStyle->GetNumberContours()`).
const NDIVZ: i32 = 20;
/// ROOT's PDF draws every filled box with a 0.4 pt outline of its own colour.
const BOX_LINE_PT: f64 = 0.4;

fn z_title(mode: Mode, lumi: i64) -> String {
    let scaled = format!("scaled to {lumi} fb^{{-1}}");
    match mode {
        Mode::Raw => "N_{events} passing category".into(),
        Mode::Zbi => "Z_{bi} for signal in category".into(),
        Mode::Yield => format!("N_{{events}} passing category {scaled}"),
        Mode::Effective => format!("Effective yield = yield^{{2}}/err^{{2}} for process in category {scaled}"),
        Mode::SoB => format!("#frac{{N_{{events}}}}{{N_{{TOT BKG}}}} for process in category {scaled}"),
        Mode::SoverSqrtB => format!("#frac{{N_{{events}}}}{{#sqrt{{N_{{TOT BKG}}}}}} for process in category {scaled}"),
    }
}

/// A text size that starts at `size` and loses `step` for every bin beyond `free`, never going below `floor`
/// (worked in single precision, as ROOT stores text sizes).
fn shrunk(size: f32, step: f32, free: usize, floor: f32, bins: usize) -> f64 {
    let beyond = bins.saturating_sub(free) as f32;
    (size - step * beyond).max(floor) as f64
}

/// A table entry as printed: two significant digits below 1, three from 1 up.
fn printed(v: f64) -> String {
    format_g(v, if v < 1.0 { 2 } else { 3 })
}

/// A filled box as ROOT's PDF draws it.
fn cell(c: &mut Canvas, x0: f64, y0: f64, x1: f64, y1: f64, color: Color) {
    let s = Stroke::solid(color, BOX_LINE_PT / PT);
    c.rect(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs(), Some(color), Some(&s));
}

pub(super) fn draw(ku: &Ku, t: &Table, lumi: i64) -> Result<Canvas, String> {
    let (nx, ny) = (t.bins.len(), t.rows.len());
    if nx == 0 || ny == 0 {
        return Err(format!("{}: nothing to draw", t.group));
    }
    let pad = Pad { height: H, ttf_height: H };
    let (x0, x1, top, bottom) = (LEFT * W, (1.0 - RIGHT) * W, TOP * H, (1.0 - BOTTOM) * H);
    let ux = |u: f64| x0 + (u - 0.5) / nx as f64 * (x1 - x0);
    let uy = |v: f64| bottom - (v - 0.5) / ny as f64 * (bottom - top);
    let black = thin(Color::BLACK);
    let log = t.mode.log();

    // ---- the colour scale, as THistPainter and TH2::GetMinimum/GetMaximum give it
    let values = || t.rows.iter().flat_map(|r| r.values.iter().copied());
    let cmin = values().fold(f64::MAX, f64::min);
    let cmax = values().fold(f64::MIN, f64::max);
    let (mut hmin, hmax) = match t.z_range {
        Some((lo, hi)) => (lo, hi),
        None => (cmin, cmax),
    };
    if log && t.z_range.is_none() && cmin <= 0.0 && cmin < cmax && cmax > 0.0 {
        hmin = (0.001 * cmax).min(1.0); // PaintInitH stores this minimum
    }
    // PaintColorLevels
    let (mut zmin, mut zmax) = (hmin, hmax);
    if zmax - zmin <= 0.0 {
        zmax += 0.1 * zmax.abs();
        zmin -= 0.1 * zmin.abs();
    }
    let paint_cells = !log || zmin > 0.0;
    if log && paint_cells {
        zmin = zmin.log10();
        zmax = zmax.log10();
    }
    let scale = if zmax - zmin != 0.0 { NDIVZ as f64 / (zmax - zmin) } else { 1.0 };

    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).ceil(), (H * PT).ceil());
    cell(&mut c, x0, top, x1, bottom, Color::WHITE);
    c.rect(x0, top, x1 - x0, bottom - top, None, Some(&black));

    if paint_cells {
        for (iy, row) in t.rows.iter().enumerate() {
            for (ix, &v) in row.values.iter().enumerate() {
                if v == 0.0 && (zmin >= 0.0 || log) {
                    continue;
                }
                let z = if log {
                    if v > 0.0 {
                        v.log10()
                    } else {
                        zmin
                    }
                } else {
                    v
                };
                if z < zmin {
                    continue;
                }
                let level = (0.01 + (z - zmin) * scale) as i32;
                let (xl, xh) = (ux(ix as f64 + 0.5), ux(ix as f64 + 1.5));
                let (yl, yh) = (uy(iy as f64 + 0.5), uy(iy as f64 + 1.5));
                cell(&mut c, xl, yh, xh, yl, level_color(level, NDIVZ));
            }
        }
    }

    // ---- x axis: bin names, then a tick and a grid line at every bin edge
    c.line(x0, bottom, x1, bottom, &black);
    let xsize = shrunk(0.039, 0.001, 5, 0.015, nx) * 0.66666;
    let bin_px = (x1 - x0) / nx as f64;
    let angle = if nx > 50 {
        90.0
    } else if t.bins.iter().any(|b| Latex::new(b, 0.0, 0.0, xsize, 42, 12).size(&pad).width >= bin_px) {
        -20.0
    } else {
        0.0
    };
    let align = match angle as i32 {
        0 => 23,
        -20 => 12,
        _ => 32,
    };
    for (i, b) in t.bins.iter().enumerate() {
        let y = bottom + 3.0 * 0.005 * (bottom - top);
        Latex::new(b, pix(ux(i as f64 + 1.0)), pix(y), xsize, 42, align).angle(angle).draw(&mut c, &pad);
    }
    let xtick = 0.03 * (x1 - x0) / W * H;
    for t in axis::label_ticks(nx) {
        let x = x0 + t.at * (x1 - x0);
        c.line(x, bottom - xtick * 0.5f64.powi(t.rank as i32), x, bottom, &black);
        if t.rank == 0 {
            c.line(x, top, x, bottom, &dotted());
        }
    }

    // ---- y axis: process titles, then ticks and grid lines at the row edges
    c.line(x0, bottom, x0, top, &black);
    let ysize = 0.035f32 as f64 * 0.66666;
    for (i, r) in t.rows.iter().enumerate() {
        let label = ku.cutflow_label(&r.name);
        let x = x0 - 3.0 * 0.005 * (x1 - x0);
        Latex::new(&label, pix(x), pix(uy(i as f64 + 1.0)), ysize, 42, 32).draw(&mut c, &pad);
    }
    let ytick = 0.03 * (bottom - top) / H * W;
    for t in axis::label_ticks(ny) {
        let y = bottom - t.at * (bottom - top);
        c.line(x0 + ytick * 0.5f64.powi(t.rank as i32), y, x0, y, &black);
        if t.rank == 0 {
            c.line(x1, y, x0, y, &dotted());
        }
    }

    // ---- the palette (TPaletteAxis) and its axis
    let (px0, px1) = (x1 + 0.1 * 0.05 * W, x1 + 0.05 * W);
    let (mut wmin, mut wmax) = (hmin, hmax);
    let (mut wlmin, mut wlmax) = (wmin, wmax);
    if wlmax - wlmin <= 0.0 {
        let mz = if wlmin * 0.1 == 0.0 { 0.1 } else { wlmin * 0.1 };
        wlmin -= mz;
        wlmax += mz;
        wmin = wlmin;
        wmax = wlmax;
    }
    if log {
        if wmin <= 0.0 && wmax > 0.0 {
            wmin = (0.001 * wmax).min(1.0);
        }
        wlmin = wmin.log10();
        wlmax = wmax.log10();
    }
    // the contour levels (TH1::SetContour)
    let (mut cl, mut ch) = (hmin, hmax);
    if cl == ch && cl != 0.0 {
        ch += 0.01 * ch.abs();
        cl -= 0.01 * cl.abs();
    }
    if log {
        if cl <= 0.0 {
            cl = 0.001 * ch;
        }
        cl = cl.log10();
        ch = ch.log10();
    }
    let dzc = (ch - cl) / NDIVZ as f64;
    let ws = wlmax - wlmin;
    let pscale = NDIVZ as f64 / ws;
    let py = |w: f64| bottom - (w - wlmin) / ws * (bottom - top);
    if ws > 0.0 && ws.is_finite() {
        for i in 0..NDIVZ {
            let w1 = (cl + dzc * i as f64).max(wlmin);
            let w2 = if i < NDIVZ - 1 { cl + dzc * (i + 1) as f64 } else { wlmax };
            if w2 <= wlmin {
                continue;
            }
            let level = (0.01 + (w1 - wlmin) * pscale) as i32;
            cell(&mut c, px0, py(w2), px1, py(w1), level_color(level, NDIVZ));
        }
        let (aw0, aw1) = if log { (10f64.powf(wlmin), 10f64.powf(wlmax)) } else { (wmin, wmax) };
        let mut div = if log { axis::log(aw0, aw1, 10, (bottom - top) / H) } else { axis::linear(aw0, aw1, 10) };
        // TPaletteAxis hands TGaxis its ends after an NDC round trip, which mostly leaves a sliver of axis above a
        // last label that sits on the top; TGaxis then draws that tick a second time (on itself)
        if !log && div.labels.last().is_some_and(|l| (l.at - 1.0).abs() < 1e-9) {
            div.ticks.push(axis::Tick { at: 1.0, rank: 0 });
        }
        VerticalAxis {
            x: px1,
            bottom,
            top,
            canvas: (W, H),
            side: Side::Right,
            divisions: &div,
            log,
            tick_size: 0.03,
            label_size: 0.03,
            label_offset: 0.005,
            font: 42,
            grid_to: None,
        }
        .draw(&mut c, &pad, &black, &dotted());
        if div.exponent != 0 {
            let x = px1 + 0.005 * W;
            Latex::new(&format!("#times10^{{{}}}", div.exponent), pix(x), pix(top - 0.1 * 0.03 * H), 0.03, 42, 11).draw(&mut c, &pad);
        }
    }
    let title = z_title(t.mode, lumi);
    Latex::new(&title, pix(px1 + 1.6 * 0.03 * 1.03 * W), pix(0.5 * (top + bottom)), 0.03, 42, 22).angle(90.0).draw(&mut c, &pad);

    // ---- the numbers: red, centred in their cells; ratio tables print anything under 1e-5 as 0. In the Z_bi table
    // the background totals are not significances: their cells are masked white (all but a rim 0.3% of a cell wide
    // at the sides and 0.6% of a cell tall at the top and bottom) and the numbers written in black.
    let size = shrunk(0.04, 0.0016, 10, 0.01, nx);
    let counts = matches!(t.mode, Mode::Yield | Mode::Raw);
    for (iy, row) in t.rows.iter().enumerate() {
        let masked = t.mode == Mode::Zbi && row.kind == Kind::Total;
        let (below, above) = (iy as f64 + 0.5, iy as f64 + 1.5);
        for (ix, &v) in row.values.iter().enumerate() {
            let (left, right) = (ix as f64 + 0.5, ix as f64 + 1.5);
            if masked {
                cell(&mut c, ux(left + 0.003), uy(above - 0.006), ux(right - 0.003), uy(below + 0.006), Color::WHITE);
            }
            let text = printed(if !counts && v < 1e-5 { 0.0 } else { v });
            let ink = if masked { Color::BLACK } else { Color::RED };
            let (x, y) = (pix(ux(ix as f64 + 1.0)), pix(uy(iy as f64 + 1.0)));
            Latex::new(&text, x, y, size, 42, 22).color(ink).draw(&mut c, &pad);
        }
    }

    Latex::new("#bf{CMS} Preliminary", pix(0.13 * W), pix((1.0 - 0.947) * H), 0.04, 42, 11).draw(&mut c, &pad);
    Ok(c)
}
