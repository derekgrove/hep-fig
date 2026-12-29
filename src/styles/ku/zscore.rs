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
use crate::plots::PAPER_WIDTH;
use crate::render::axis::{linear, HorizontalAxis, VerticalAxis};
use crate::render::graph::{self, Look, Point};
use crate::render::hist::{self, Bin, ErrorLook};
use crate::render::legend::{Entry, Legend};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Stroke};
use crate::styles::painter::{f32v, Painter, HIST_LINE};
use crate::styles::{Figure, Preset};
use crate::zscore::Histogram;

/// The drawn canvas of `TCanvas(900, 800)`.
const W: f64 = 896.0;
const H: f64 = 772.0;
const PT: f64 = PAPER_WIDTH / W;
/// Axis label and title sizes: upper pad, then lower pad.
const UPPER_LABEL: f64 = 0.04;
const UPPER_TITLE: f64 = 0.045;
const LOWER_LABEL: f64 = 0.085;
const LOWER_TITLE: f64 = 0.09;
/// ROOT line width 1 in canvas pixels.
const LINE: f64 = 0.75 / PT;
const BLUE: Color = Color(0.0, 0.0, 1.0);

pub(super) fn draw(ku: &Ku, h: &Histogram) -> Result<Vec<Figure>, String> {
    if h.bins() == 0 {
        return Err(format!("{}: no bins", h.name));
    }
    // Treat bins with non-finite or overflow-prone contents/variances as empty.
    let mut h = h.clone();
    for v in h.contents.iter_mut().chain(&mut h.sumw2) {
        if !(1.25 * *v).is_finite() {
            *v = 0.0;
        }
    }
    let h = &h;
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

    let mut canvas = Canvas::new(W, H, PT);
    // Match ROOT's whole-point page rounding (488.47 x 566.93 -> 488 x 567).
    canvas.set_page((W * PT).round(), (H * PT).round());
    let pad = PadRect::of_canvas(W, H, 0.0, 0.30, 1.0, 1.0);
    let (first, last) = hist::zoom_bins(h.bins(), |i| h.low_edge(i), -half_width, half_width);
    let largest = (first..=last)
        .map(|i| h.content(i))
        .fold(-f64::MAX, f64::max);
    // Match THistPainter: degenerate equal axis limits fall back to 0..1.
    let ymax = if 0.0 >= largest { 1.0 } else { largest * 1.25 };
    let (xmin, xmax) = (h.low_edge(first), h.low_edge(last) + h.width(last));
    let widths = [xmax - xmin, h.xaxis.max - h.xaxis.min];
    if xmin >= xmax || !h.edges.iter().chain(&widths).all(|v| v.is_finite()) {
        return Err(format!("{}: the bin edges do not rise", h.name));
    }
    let margin = f32v(0.1);
    let frame = pad.frame(margin, margin, f32v(0.02), margin, xmin, xmax, 0.0, ymax);
    let mut p = Painter::new(canvas, pad, frame, &ku.theme());
    draw_histogram(&mut p, ku, h, (first, last));
    hist::function(
        &mut p.canvas,
        &frame,
        h.xaxis.min,
        h.xaxis.max,
        100,
        &model,
        &Stroke::solid(BLUE, 3.0 * LINE),
    );
    let mut legend = Legend::new(0.133, 0.65, 0.42, 0.87);
    legend.text_size = f32v(0.033);
    legend.entries = vec![
        Entry {
            option: "lep".into(),
            line: Some((Color::BLACK, 1.0)),
            marker: Some((20, 1.0, Color::BLACK)),
            graph: true,
            ..Entry::text("Data (background-only fit)")
        },
        Entry {
            option: "l".into(),
            line: Some((BLUE, 3.0)),
            ..Entry::text("Gaussian model")
        },
        Entry::text(&format!("#mu = {centre:.3} #pm {:.3}", h.mean_error())),
        Entry::text(&format!(
            "#sigma = {spread:.3} #pm {:.3}",
            h.std_dev_error()
        )),
    ];
    legend.draw(&mut p.canvas, &pad);
    let stamp = ku.stamp("Preliminary", "#bf{CMS} #it{Preliminary}");
    p.write(&stamp, pad.x(margin), pad.y(1.0 - margin + 0.011), 0.05, 11);
    p.canvas.end_clip();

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
    draw_pulls(&mut p, half_width, &pulls);
    Ok(vec![Figure {
        name: h.name.clone().into(),
        pages: vec![p.canvas],
    }])
}

/// Draws the upper pad's histogram (`first..=last`) and axes, leaving the pad clip active.
fn draw_histogram(p: &mut Painter, ku: &Ku, h: &Histogram, (first, last): (usize, usize)) {
    let (pad, f) = (p.pad, p.frame);
    p.blank_pad();
    p.canvas.begin_clip(pad.x, pad.y, pad.w, pad.h);
    p.frame_box();
    let xdiv = linear(f.xmin, f.xmax, h.xaxis.ndivisions);
    let ydiv = linear(f.ymin, f.ymax, h.yaxis.ndivisions);
    p.draw_grid(&xdiv, &ydiv);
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
        hist::errors_e1(&mut p.canvas, &f, &bins, &look);
    } else {
        // no bin with an error: THistPainter drops the error option and draws the outline
        hist::outline(&mut p.canvas, &f, &bins, &p.line);
    }
    // Classic KU mode preserves the ROOT histogram's own axis font numbers.
    let theme_font = p.font;
    let font = |own: i16| match ku.preset {
        Preset::Generic => theme_font,
        Preset::Ku => own as u16,
    };
    p.draw_bottom_axis(&HorizontalAxis {
        tick_size: h.xaxis.tick_length,
        label_offset: h.xaxis.label_offset,
        font: font(h.xaxis.label_font),
        ..p.bottom_axis(&xdiv, 0.0)
    });
    p.draw_left_axis(&VerticalAxis {
        tick_size: h.yaxis.tick_length,
        label_offset: h.yaxis.label_offset,
        font: font(h.yaxis.label_font),
        ..p.left_axis(&ydiv, f32v(UPPER_LABEL))
    });
    p.font = font(h.yaxis.title_font);
    p.y_title("Fit bins / 0.25", f32v(UPPER_TITLE), 1.0);
    p.font = theme_font;
}

/// Draws the lower pull pad over the zoomed x-axis range.
fn draw_pulls(p: &mut Painter, half_width: f64, pulls: &[Point]) {
    let pad = PadRect::of_canvas(W, H, 0.0, 0.0, 1.0, 0.30);
    // an empty histogram zooms to [0, 0]: TPad::Range refuses that range, so the pad keeps its default
    // [0, 1] x [0, 1], the axes span the whole pad, and only the frame box uses the frame's own (empty) range
    let degenerate = half_width <= 0.0;
    let (g, frame_box) = if degenerate {
        let g = pad.frame(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0);
        let empty = Frame {
            x1: pad.x(0.0),
            top: pad.y(5.0),
            bottom: pad.y(-5.0),
            ..g
        };
        (g, empty)
    } else {
        let (side, bottom, top) = (f32v(0.1), f32v(0.30), f32v(0.04));
        let g = pad.frame(side, side, bottom, top, -half_width, half_width, -5.0, 5.0);
        (g, g)
    };
    p.enter(pad, frame_box);
    p.blank_pad();
    p.frame_box();
    p.frame = g;
    // ROOT's PDF clips a pad's texts to the pad (lines it clips itself; the degenerate frame box above is not)
    p.canvas.begin_clip(pad.x, pad.y, pad.w, pad.h);
    let (xdiv, ydiv) = (linear(g.xmin, g.xmax, 510), linear(g.ymin, g.ymax, 510));
    p.draw_grid(&xdiv, &ydiv);
    if !degenerate {
        // Empty 1-bin frame histogram drawing the baseline at y = 0.
        let y = g.py(0.0);
        p.canvas
            .line(g.x0, y, g.x1, y, &Stroke::solid(HIST_LINE, LINE));
    }
    let axes = |p: &mut Painter, label_size: f64| {
        let (tick_size, label_offset) = (f32v(0.03), f32v(0.005));
        p.draw_bottom_axis(&HorizontalAxis {
            tick_size,
            label_offset,
            ..p.bottom_axis(&xdiv, label_size)
        });
        if label_size > 0.0 {
            p.x_title("Post-fit #it{Z}_{corr} scores", f32v(LOWER_TITLE), 1.0);
        }
        p.draw_left_axis(&VerticalAxis {
            tick_size,
            label_offset,
            ..p.left_axis(&ydiv, label_size)
        });
        if label_size > 0.0 {
            // Always center the pull-pad y-axis title regardless of theme alignment.
            let x = g.x0 - 1.6 * f32v(LOWER_TITLE) * f32v(0.4) * pad.w;
            let y = 0.5 * (g.top + g.bottom);
            p.write_up("#frac{Data - Model}{Error}", x, y, f32v(LOWER_TITLE), 22);
        }
    };
    axes(p, f32v(LOWER_LABEL));
    let look = Look {
        marker_style: 20,
        marker_size: 1.0,
        marker_color: Color::BLACK,
        line_color: Color::BLACK,
        line_width: 1.0,
        end_error_size: 2.0,
    };
    graph::asymm_errors(&mut p.canvas, &g, pulls, &look);
    // RedrawAxis: ticks again, no labels
    axes(p, 0.0);
    p.canvas.end_clip();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zscore::Axis;

    fn histogram(contents: [f64; 5]) -> Histogram {
        let axis = Axis {
            ndivisions: 510,
            label_font: 42,
            label_offset: 0.005,
            label_size: 0.035,
            tick_length: 0.03,
            title_offset: 1.0,
            title_size: 0.035,
            title_font: 42,
            bins: 3,
            min: -1.5,
            max: 1.5,
        };
        Histogram {
            name: "h".into(),
            title: String::new(),
            xaxis: axis,
            yaxis: axis,
            edges: vec![],
            entries: 5.0,
            tsumw: 0.0,
            tsumw2: 0.0,
            tsumwx: 0.0,
            tsumwx2: 0.0,
            contents: contents.into(),
            sumw2: vec![],
        }
    }

    fn svg(h: &Histogram) -> String {
        draw(&Ku::new(), h).unwrap()[0].pages[0].svg()
    }

    #[test]
    fn a_bin_that_holds_no_number_is_empty() {
        let want = svg(&histogram([0.0, 1.0, 3.0, 0.0, 0.0]));
        assert!(!want.contains("NaN"));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
            assert_eq!(svg(&histogram([0.0, 1.0, 3.0, bad, 0.0])), want, "{bad}");
        }
    }

    #[test]
    fn edges_that_do_not_rise_are_an_error() {
        let edges = |edges: [f64; 4]| Histogram {
            edges: edges.into(),
            ..histogram([0.0, 1.0, 0.0, 0.0, 0.0])
        };
        // Bin edges entirely below the axis range (so `first` would exceed `last`).
        let mut apart = edges([0.0, 1.0, 2.0, 3.0]);
        (apart.xaxis.min, apart.xaxis.max) = (100.0, 103.0);
        for h in [edges([0.0; 4]), edges([-1.0, f64::NAN, 0.5, 1.0]), apart] {
            let error = draw(&Ku::new(), &h).err();
            assert_eq!(error.unwrap(), "h: the bin edges do not rise");
        }
    }
}
