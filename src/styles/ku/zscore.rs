//! Post-fit z-score (pull) distribution figures: one figure per 1D histogram in `Analysis.root`, written
//! `<histogram>.pdf`.
//!
//! - a 900x800 TCanvas (896x772 pixels drawn, a 20 cm wide page), ROOT's default style;
//! - upper pad (canvas 0.3-1, bottom margin 0.02, grid): the histogram as `E1` points (marker 20), x zoomed to
//!   ±0.5·ceil(2·max |centre of a filled bin|) (the whole bins that range overlaps), y from 0 to 1.25 x the
//!   largest bin in that range; the Gaussian N/(σ√2π)·exp(-½((x-μ)/σ)²) in blue (width 3), μ and σ the histogram's
//!   mean and standard deviation (`GetMean`, `GetStdDev`), N its integral x the bin width, drawn over the
//!   histogram's whole x range with 100 points;
//! - the legend (0.133-0.42 x 0.65-0.87, size 0.033) with μ ± its error and σ ± its error as `%.3f`;
//!   "#bf{CMS} #it{Preliminary}" above the frame;
//! - lower pad (canvas 0-0.3, top margin 0.04, bottom 0.30, grid): (data - model)/error at each bin with an error,
//!   error bar 1, y from -5 to 5, title and label sizes 0.09 and 0.085.
//!
//! Empty histograms come out as ROOT draws them: no x zoom (the range reset), y from 0 to 1, the bins as a flat
//! outline, the Gaussian (0/0) on the frame's lower edge, and a lower pad with no width.

use std::f64::consts::PI;

use super::Ku;
use crate::plots::TitleAlign;
use crate::render::axis::{self, pixel as pix, HorizontalAxis, Side, VerticalAxis};
use crate::render::graph::{self, Look, Point};
use crate::render::hist::{self, Bin, ErrorLook};
use crate::render::legend::{Entry, Legend};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Stroke};
use crate::styles::{Figure, Preset};
use crate::zscore::Histogram;

/// The drawn canvas of `TCanvas(900, 800)`.
const W: f64 = 896.0;
const H: f64 = 772.0;
/// Points per pixel: ROOT's PDF page is 20 cm wide.
const PT: f64 = 566.929_133_858_267_7 / W;
/// Axis label and title sizes: upper pad, then lower pad.
const UPPER_LABEL: f64 = 0.04;
const UPPER_TITLE: f64 = 0.045;
const LOWER_LABEL: f64 = 0.085;
const LOWER_TITLE: f64 = 0.09;
/// ROOT's default histogram line colour (602) of the lower pad's frame histogram.
const HIST_LINE: Color = Color(0.0, 0.0, 0.6);

fn f32v(v: f64) -> f64 {
    v as f32 as f64
}

fn dotted(c: &Canvas) -> Stroke {
    Stroke {
        color: Color::BLACK,
        width: c.line_unit(),
        dash: Some(vec![1.0 / PT, 2.0 / PT]),
    }
}

pub(super) fn draw(ku: &Ku, h: &Histogram) -> Result<Vec<Figure>, String> {
    if h.bins() == 0 {
        return Err(format!("{}: no bins", h.name));
    }
    // the model: a normal density with the histogram's mean and spread, scaled to its area (events x bin width)
    let (centre, spread) = (h.mean(), h.std_dev());
    let height = h.integral() * h.width(1) / (spread * (2.0 * PI).sqrt());
    let model = |x: f64| {
        let z = (x - centre) / spread;
        height * (-(z * z) / 2.0).exp()
    };

    // the x zoom: symmetric about 0, out to the first half-integer at or beyond every filled bin's centre
    let reach = (1..=h.bins())
        .filter(|&i| h.content(i) > 0.0)
        .map(|i| h.center(i).abs())
        .fold(0.0f64, f64::max);
    let half_width = (2.0 * reach).ceil() / 2.0;
    let (first, last) = hist::zoom_bins(h.bins(), |i| h.low_edge(i), -half_width, half_width);
    let ymax_hist = (first..=last)
        .map(|i| h.content(i))
        .fold(-f64::MAX, f64::max)
        * 1.25;
    // THistPainter: minimum 0 and maximum set; equal limits become 0..1
    let (ymin_u, ymax_u) = if 0.0 >= ymax_hist {
        (0.0, 1.0)
    } else {
        (0.0, ymax_hist)
    };
    let (fx0, fx1) = (h.low_edge(first), h.low_edge(last) + h.width(last));

    let is_generic = ku.preset == Preset::Generic;
    let theme = ku.theme();
    let font = if is_generic { theme.font } else { 42 };
    let draw_grid = if is_generic { theme.grid } else { true };
    let title_align = if is_generic {
        theme.title_align
    } else {
        TitleAlign::Center
    };
    let frame_w = if is_generic { theme.frame_width } else { 1.0 };

    let mut c = Canvas::new(W, H, PT);
    // ROOT rounds the page to whole points (488.47 x 566.93 -> 488 x 567)
    c.set_page((W * PT).round(), (H * PT).round());
    let black = Stroke::solid(Color::BLACK, frame_w * c.line_unit());
    let grid = dotted(&c);

    // ---- upper pad
    let upper = PadRect::of_canvas(W, H, 0.0, 0.30, 1.0, 1.0);
    let ut = upper.text();
    c.root_box(
        upper.x,
        upper.y,
        upper.x + upper.w,
        upper.y + upper.h,
        Color::WHITE,
        1.0,
    );
    c.begin_clip(upper.x, upper.y, upper.w, upper.h);
    let f = upper.frame(
        f32v(0.1),
        f32v(0.1),
        f32v(0.02),
        f32v(0.1),
        fx0,
        fx1,
        ymin_u,
        ymax_u,
    );
    frame_box(&mut c, &f, &black);
    let xdiv = pad_axis(f.xmin, f.xmax, h.xaxis.ndivisions, 0.1, 0.1);
    let ydiv = pad_axis(f.ymin, f.ymax, h.yaxis.ndivisions, 0.02, 0.1);
    if draw_grid {
        hist::grid_only(&mut c, &f, &xdiv, &ydiv, &black, &grid);
    }
    let bins: Vec<Bin> = (first..=last)
        .map(|i| Bin {
            low: h.low_edge(i),
            high: h.low_edge(i) + h.width(i),
            content: h.content(i),
            error: h.error(i),
        })
        .collect();
    if bins.iter().any(|b| b.error > 0.0) {
        let look = ErrorLook {
            marker_style: 20,
            marker_size: 1.0,
            color: Color::BLACK,
            line_width: 1.0,
            end_error_size: 2.0,
            error_x: 0.5,
        };
        hist::errors_e1(&mut c, &f, &bins, &look);
    } else {
        // no bin with an error: THistPainter drops the error option and draws the outline
        hist::outline(&mut c, &f, &bins, &black);
    }
    let x_font = if is_generic {
        font
    } else {
        h.xaxis.label_font as u16
    };
    let y_font = if is_generic {
        font
    } else {
        h.yaxis.label_font as u16
    };
    let yt_font = if is_generic {
        font
    } else {
        h.yaxis.title_font as u16
    };
    HorizontalAxis {
        y: f.bottom,
        left: f.x0,
        right: f.x1,
        pad_w: upper.w,
        pad_h: upper.h,
        divisions: &xdiv,
        tick_size: h.xaxis.tick_length,
        down: false,
        labels: false,
        label_size: 0.0,
        label_offset: h.xaxis.label_offset,
        font: x_font,
        grid_to: None,
    }
    .draw(&mut c, &ut, &black, &grid);
    VerticalAxis {
        x: f.x0,
        bottom: f.bottom,
        top: f.top,
        canvas: (upper.w, upper.h),
        side: Side::Left,
        divisions: &ydiv,
        log: false,
        tick_size: h.yaxis.tick_length,
        label_size: f32v(UPPER_LABEL),
        label_offset: h.yaxis.label_offset,
        font: y_font,
        grid_to: None,
    }
    .draw(&mut c, &ut, &black, &grid);
    y_title(
        &mut c,
        &f,
        &upper,
        "Fit bins / 0.25",
        f32v(UPPER_TITLE),
        1.0,
        yt_font,
        title_align,
    );
    // the Gaussian, over the histogram's whole range
    let blue = Stroke::solid(Color(0.0, 0.0, 1.0), 3.0 * c.line_unit());
    hist::function(&mut c, &f, h.xaxis.min, h.xaxis.max, 100, &model, &blue);
    // legend
    let mut leg = Legend::new(0.133, 0.65, 0.42, 0.87);
    leg.text_size = f32v(0.033);
    leg.entries = vec![
        Entry {
            label: "Data (background-only fit)".into(),
            option: "lep".into(),
            line: Some((Color::BLACK, 1.0)),
            fill: None,
            marker: Some((20, 1.0, Color::BLACK)),
            graph: true,
        },
        Entry {
            label: "Gaussian model".into(),
            option: "l".into(),
            line: Some((Color(0.0, 0.0, 1.0), 3.0)),
            fill: None,
            marker: None,
            graph: false,
        },
        Entry::text(&format!("#mu = {centre:.3} #pm {:.3}", h.mean_error())),
        Entry::text(&format!(
            "#sigma = {spread:.3} #pm {:.3}",
            h.std_dev_error()
        )),
    ];
    leg.draw(&mut c, &upper);
    let (left, top) = (f32v(0.1), 1.0 - f32v(0.1));
    let default_stamp = if is_generic {
        theme.experiment.format_stamp("Preliminary")
    } else {
        "#bf{CMS} #it{Preliminary}".to_string()
    };
    let exp_lbl = ku.exp_label.as_deref().unwrap_or(&default_stamp);
    if !exp_lbl.is_empty() {
        Latex::new(
            exp_lbl,
            pix(upper.x(left)),
            pix(upper.y(top + 0.011)),
            0.05,
            font,
            11,
        )
        .draw(&mut c, &ut);
    }
    c.end_clip();

    // ---- lower pad
    let lower = PadRect::of_canvas(W, H, 0.0, 0.0, 1.0, 0.30);
    let lt = lower.text();
    c.root_box(
        lower.x,
        lower.y,
        lower.x + lower.w,
        lower.y + lower.h,
        Color::WHITE,
        1.0,
    );
    // an empty histogram zooms to [0, 0]: TPad::Range refuses that range, so the pad keeps its default
    // [0, 1] x [0, 1], the axes span the whole pad, and only the frame box uses the frame's own (empty) range
    let degenerate = half_width <= 0.0;
    let (g, gxdiv, gydiv) = if degenerate {
        let g = lower.frame(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0);
        let box_ = Frame {
            x1: lower.x(0.0),
            top: lower.y(5.0),
            bottom: lower.y(-5.0),
            ..g
        };
        frame_box(&mut c, &box_, &black);
        (
            g,
            hist::pad_linear(0.0, 1.0, 510, 0.0, 1.0),
            hist::pad_linear(0.0, 1.0, 510, 0.0, 1.0),
        )
    } else {
        let g = lower.frame(
            f32v(0.1),
            f32v(0.1),
            f32v(0.30),
            f32v(0.04),
            -half_width,
            half_width,
            -5.0,
            5.0,
        );
        frame_box(&mut c, &g, &black);
        (
            g,
            pad_axis(g.xmin, g.xmax, 510, 0.1, 0.1),
            pad_axis(g.ymin, g.ymax, 510, 0.30, 0.04),
        )
    };
    // ROOT's PDF clips a pad's texts to the pad (lines it clips itself; the degenerate frame box above is not)
    c.begin_clip(lower.x, lower.y, lower.w, lower.h);
    if draw_grid {
        hist::grid_only(&mut c, &g, &gxdiv, &gydiv, &black, &grid);
    }
    // the frame histogram (one empty bin): a line at 0
    if !degenerate {
        c.line(
            g.x0,
            g.py(0.0),
            g.x1,
            g.py(0.0),
            &Stroke::solid(HIST_LINE, c.line_unit()),
        );
    }
    let lower_axes = |c: &mut Canvas, labels: bool| {
        let size = if labels { f32v(LOWER_LABEL) } else { 0.0 };
        HorizontalAxis {
            y: g.bottom,
            left: g.x0,
            right: g.x1,
            pad_w: lower.w,
            pad_h: lower.h,
            divisions: &gxdiv,
            tick_size: f32v(0.03),
            down: false,
            labels,
            label_size: size,
            label_offset: f32v(0.005),
            font,
            grid_to: None,
        }
        .draw(c, &lt, &black, &grid);
        if labels {
            let ylabel = 1.6 * f32v(LOWER_TITLE) * 1.0 * lower.h;
            let (xt_x, xt_align) = match title_align {
                TitleAlign::Center => (0.5 * (g.x0 + g.x1), 22),
                TitleAlign::End => (g.x1, 32),
            };
            Latex::new(
                "Post-fit #it{Z}_{corr} scores",
                pix(xt_x),
                pix(g.bottom + ylabel),
                f32v(LOWER_TITLE),
                font,
                xt_align,
            )
            .draw(c, &lt);
        }
        VerticalAxis {
            x: g.x0,
            bottom: g.bottom,
            top: g.top,
            canvas: (lower.w, lower.h),
            side: Side::Left,
            divisions: &gydiv,
            log: false,
            tick_size: f32v(0.03),
            label_size: size,
            label_offset: f32v(0.005),
            font,
            grid_to: None,
        }
        .draw(c, &lt, &black, &grid);
        if labels {
            y_title(
                c,
                &g,
                &lower,
                "#frac{Data - Model}{Error}",
                f32v(LOWER_TITLE),
                f32v(0.4),
                font,
                TitleAlign::Center,
            );
        }
    };
    lower_axes(&mut c, true);
    let pulls: Vec<Point> = (1..=h.bins())
        .filter(|&i| h.error(i) > 0.0)
        .map(|i| {
            let x = h.center(i);
            Point {
                x,
                y: (h.content(i) - model(x)) / h.error(i),
                exl: 0.0,
                exh: 0.0,
                eyl: 1.0,
                eyh: 1.0,
            }
        })
        .collect();
    let look = Look {
        marker_style: 20,
        marker_size: 1.0,
        marker_color: Color::BLACK,
        line_color: Color::BLACK,
        line_width: 1.0,
        end_error_size: 2.0,
    };
    graph::asymm_errors(&mut c, &g, &pulls, &look);
    // RedrawAxis: ticks again, no labels
    lower_axes(&mut c, false);
    c.end_clip();

    Ok(vec![Figure {
        name: h.name.clone().into(),
        pages: vec![c],
    }])
}

/// An axis over a frame whose pad has margins `lo` and `hi` along it, ticks placed as TGaxis places them.
fn pad_axis(amin: f64, amax: f64, ndiv: i32, lo: f32, hi: f32) -> axis::Divisions {
    let (r1, r2) = hist::pad_range(amin, amax, lo, hi);
    hist::pad_linear(amin, amax, ndiv, r1, r2)
}

/// TFrame: a white box with a black outline.
fn frame_box(c: &mut Canvas, f: &Frame, black: &Stroke) {
    c.root_box(f.x0, f.top, f.x1, f.bottom, Color::WHITE, 1.0);
    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        None,
        Some(black),
    );
}

/// A y-axis title (centred or top-aligned per theme, turned 90 degrees).
#[allow(clippy::too_many_arguments)]
fn y_title(
    c: &mut Canvas,
    f: &Frame,
    pad: &PadRect,
    text: &str,
    size: f64,
    offset: f64,
    font: u16,
    align_mode: TitleAlign,
) {
    let x = f.x0 - 1.6 * size * offset * pad.w;
    let (y, align) = match align_mode {
        TitleAlign::Center => (0.5 * (f.top + f.bottom), 22),
        TitleAlign::End => (f.top, 32),
    };
    Latex::new(text, pix(x), pix(y), size, font, align)
        .angle(90.0)
        .draw(c, &pad.text());
}
