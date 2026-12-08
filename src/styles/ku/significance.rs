//! Expected-significance figures: one marker per signal with its value printed next to it, and signals along x as
//! bin labels.
//!
//! - a 1200x700 canvas, margins left 0.08, right 0.04, bottom 0.12, top 0.08, grid in x and y;
//! - y from 0 to 5 whatever the values (the code's `SetRangeUser(0, 5)` replaces its 1.3 x max), title
//!   "Exp. Significance", 510 divisions;
//! - x labels at 2/3 of size 0.035, tilted by 20 degrees when one is wider than its bin (ROOT's rule);
//! - markers (full circle, size 1.1) only inside the frame; values as `%.3f` at size 0.032, 2% of the x range
//!   right of and 0.1 above each point;
//! - "#bf{CMS} Simulation Preliminary" at (0.085, 0.938), size 0.04.

use crate::plots::TitleAlign;
use crate::render::axis::{self, Side, VerticalAxis};
use crate::render::latex::LINE_UNIT;
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::significance::Set;
use crate::styles::Preset;

use super::{dotted, pix, thin, Ku, H, PT, W};

const LEFT: f64 = 0.08;
const RIGHT: f64 = 0.04;
const BOTTOM: f64 = 0.12;
const TOP: f64 = 0.08;
/// TH1's default line colour (ROOT 602).
const HIST_LINE: Color = Color(0.0, 0.0, 0.6);

pub(super) fn draw(ku: &Ku, set: &Set) -> Result<Canvas, String> {
    let n = set.points.len();
    if n == 0 {
        return Err(format!(
            "{}: no signals",
            if set.name.is_empty() {
                "significance"
            } else {
                &set.name
            }
        ));
    }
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

    let pad = Pad {
        height: H,
        ttf_height: H,
    };
    let (x0, x1, top, bottom) = (LEFT * W, (1.0 - RIGHT) * W, TOP * H, (1.0 - BOTTOM) * H);
    let (umin, umax) = (0.5, n as f64 + 0.5);
    let max_z = set
        .points
        .iter()
        .map(|p| p.z)
        .filter(|z| z.is_finite())
        .fold(0.0f64, f64::max);
    let (vmin, vmax) = if is_generic && max_z > 4.2 {
        (0.0, (max_z * 1.25).ceil())
    } else {
        (0.0, 5.0)
    };
    let ux = |u: f64| x0 + (u - umin) / (umax - umin) * (x1 - x0);
    let uy = |v: f64| bottom - (v - vmin) / (vmax - vmin) * (bottom - top);
    let black = if is_generic {
        Stroke::solid(Color::BLACK, frame_w * LINE_UNIT)
    } else {
        thin(Color::BLACK)
    };

    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).ceil(), (H * PT).ceil());
    c.rect(
        x0,
        top,
        x1 - x0,
        bottom - top,
        Some(Color::WHITE),
        Some(&black),
    );

    // the grid first (THistPainter paints it before the histogram), with the axis lines
    let ydiv = axis::linear(vmin, vmax, 510);
    c.line(x0, bottom, x1, bottom, &black);
    if draw_grid {
        for t in axis::label_ticks(n).iter().filter(|t| t.rank == 0) {
            let x = x0 + t.at * (x1 - x0);
            c.line(x, top, x, bottom, &dotted());
        }
    }
    c.line(x0, bottom, x0, top, &black);
    if draw_grid {
        for t in ydiv.ticks.iter().filter(|t| t.rank == 0) {
            let y = bottom - t.at * (bottom - top);
            c.line(x1, y, x0, y, &dotted());
        }
    }
    // the frame histogram (all zero: a line along the x axis, covered by it), bin by bin as ROOT draws it
    let mut hist = vec![(x0, bottom)];
    for i in 1..=n {
        let x = ux(i as f64 + 0.5);
        hist.extend([(x, bottom), (x, bottom)]);
    }
    hist.pop();
    c.polyline(&hist, &Stroke::solid(HIST_LINE, LINE_UNIT));

    // x axis: bin labels, then a tick at every bin edge
    c.line(x0, bottom, x1, bottom, &black);
    let labels: Vec<String> = set
        .points
        .iter()
        .map(|p| {
            p.label
                .clone()
                .unwrap_or_else(|| ku.significance_label(&p.signal))
        })
        .collect();
    let label_size = (0.035f32 as f64) * 0.66666;
    let bin_px = (x1 - x0) / n as f64;
    let angle = if n > 50 {
        90.0
    } else if labels.iter().any(|l| {
        Latex::new(l, 0.0, 0.0, label_size, font, 12)
            .size(&pad)
            .width
            >= bin_px
    }) {
        -20.0
    } else {
        0.0
    };
    let align = match angle as i32 {
        0 => 23,
        -20 => 12,
        _ => 32,
    };
    let y_label = bottom + 3.0 * 0.005 * (bottom - top);
    for (i, l) in labels.iter().enumerate() {
        Latex::new(
            l,
            pix(ux(i as f64 + 1.0)),
            pix(y_label),
            label_size,
            font,
            align,
        )
        .angle(angle)
        .draw(&mut c, &pad);
    }
    let xtick = 0.03 * (x1 - x0) / W * H;
    for t in axis::label_ticks(n) {
        let x = x0 + t.at * (x1 - x0);
        c.line(
            x,
            bottom - xtick * 0.5f64.powi(t.rank as i32),
            x,
            bottom,
            &black,
        );
    }

    // y axis
    VerticalAxis {
        x: x0,
        bottom,
        top,
        canvas: (W, H),
        side: Side::Left,
        divisions: &ydiv,
        log: false,
        tick_size: 0.03,
        label_size: 0.035,
        label_offset: 0.005,
        font,
        grid_to: None,
    }
    .draw(&mut c, &pad, &black, &dotted());
    let title_x = x0 - 1.6 * 0.035 * 1.03 * W;
    let (title_y, y_align) = match title_align {
        TitleAlign::Center => (0.5 * (top + bottom), 22),
        TitleAlign::End => (top, 32),
    };
    Latex::new(
        "Exp. Significance",
        pix(title_x),
        pix(title_y),
        0.035,
        font,
        y_align,
    )
    .angle(90.0)
    .draw(&mut c, &pad);

    // the points, and their values
    for (i, p) in set.points.iter().enumerate() {
        if p.z >= vmin && p.z <= vmax {
            c.circle(ux(i as f64 + 1.0), uy(p.z), 1.1 * 4.0, Color::BLACK);
        }
    }
    // each value printed up and to the right of its point, by 2% of the axis ranges
    let nudge = ((umax - umin) * 0.02, (vmax - vmin) * 0.02);
    for (i, p) in set.points.iter().enumerate() {
        let at = (ux(i as f64 + 1.0 + nudge.0), uy(p.z + nudge.1));
        Latex::new(
            &format!("{:.3}", p.z),
            pix(at.0),
            pix(at.1),
            0.032,
            font,
            12,
        )
        .draw(&mut c, &pad);
    }

    let default_stamp = if is_generic {
        theme.experiment.format_stamp("Simulation Preliminary")
    } else {
        "#bf{CMS} Simulation Preliminary".to_string()
    };
    let exp_lbl = ku.exp_label.as_deref().unwrap_or(&default_stamp);
    if !exp_lbl.is_empty() {
        Latex::new(
            exp_lbl,
            pix(0.085 * W),
            pix((1.0 - 0.938) * H),
            0.04,
            font,
            11,
        )
        .draw(&mut c, &pad);
    }
    Ok(c)
}
