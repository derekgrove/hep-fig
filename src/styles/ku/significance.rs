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

use crate::render::axis;
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color};
use crate::significance::Set;
use crate::styles::painter::{bin_label_turn, drawable, page, Painter, BIN_LABEL};
use crate::styles::Preset;

use super::{Ku, H, PT, W};

const LEFT: f64 = 0.08;
const RIGHT: f64 = 0.04;
const BOTTOM: f64 = 0.12;
const TOP: f64 = 0.08;

pub(super) fn draw(ku: &Ku, set: &Set) -> Result<Canvas, String> {
    let n = set.points.len();
    if n == 0 {
        let name = match set.name.as_str() {
            "" => "significance",
            name => name,
        };
        return Err(format!("{name}: no signals"));
    }
    let highest = set
        .points
        .iter()
        .map(|p| p.z)
        .filter(|&z| drawable(z))
        .fold(0.0f64, f64::max);
    let ymax = if ku.preset == Preset::Generic && highest > 4.2 {
        (highest * 1.25).ceil()
    } else {
        5.0
    };
    let theme = ku.theme();
    let canvas = PadRect::canvas(W, H);
    let f = canvas.frame(LEFT, RIGHT, BOTTOM, TOP, 0.5, n as f64 + 0.5, 0.0, ymax);
    let mut p = Painter::new(page(W, H, PT), canvas, f, &theme);
    p.outline(Some(Color::WHITE));

    // the grid first (THistPainter paints it before the histogram), with the axis lines
    let ydiv = axis::linear(0.0, ymax, 510);
    let (columns, rows) = (axis::label_ticks(n), &ydiv.ticks);
    p.bottom_line();
    for t in columns.iter().filter(|t| theme.grid && t.rank == 0) {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        p.canvas.line(x, f.top, x, f.bottom, &p.grid);
    }
    p.left_line();
    for t in rows.iter().filter(|t| theme.grid && t.rank == 0) {
        let y = f.bottom - t.at * (f.bottom - f.top);
        p.canvas.line(f.x1, y, f.x0, y, &p.grid);
    }
    p.empty_histogram(n, f.bottom);

    p.bottom_line();
    let labels: Vec<String> = set
        .points
        .iter()
        .map(|point| match &point.label {
            Some(given) => given.clone(),
            None => ku.label(&point.signal),
        })
        .collect();
    let label_size = (0.035f32 as f64) * BIN_LABEL;
    let room = (f.x1 - f.x0) / n as f64;
    let turn = bin_label_turn(&labels, label_size, p.font, room, &p.text);
    p.bin_labels(&labels, label_size, turn);
    p.bin_ticks(n, 0.03, false);
    p.draw_left_axis(&p.left_axis(&ydiv, 0.035));
    p.y_title("Exp. Significance", 0.035, 1.03);

    let points = || {
        let values = (1..).zip(set.points.iter().map(|point| point.z));
        values.filter(|&(_, z)| drawable(z))
    };
    for (i, z) in points() {
        if z >= 0.0 && z <= ymax {
            p.canvas
                .circle(f.px(i as f64), f.py(z), 1.1 * 4.0, Color::BLACK);
        }
    }
    // each value printed up and to the right of its point, by 2% of the axis ranges
    for (i, z) in points() {
        let (x, y) = (f.px(i as f64 + n as f64 * 0.02), f.py(z + ymax * 0.02));
        p.write(&format!("{z:.3}"), x, y, 0.032, 12);
    }
    let stamp = ku.stamp("Simulation Preliminary", "#bf{CMS} Simulation Preliminary");
    p.write(&stamp, 0.085 * W, (1.0 - 0.938) * H, 0.04, 11);
    Ok(p.canvas)
}
