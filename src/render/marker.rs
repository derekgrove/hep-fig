//! Markers: the shapes and sizes of the point markers the figures use, and the gap error bars leave around them.
//!
//! A marker of size s fits in a box 8 s pixels across, centred on its point. Filled shapes are filled in the
//! marker colour; open shapes and line shapes are stroked with line width 1.

use super::canvas::{Canvas, Color, Stroke};

/// Half the extent of a marker of size 1, in pixels.
const HALF: f64 = 4.0;

/// The corners of a regular star with `n` points of radius `outer` (inner radius `inner`), one point straight up.
fn star(x: f64, y: f64, n: usize, outer: f64, inner: f64) -> Vec<(f64, f64)> {
    (0..2 * n)
        .map(|k| {
            let a = std::f64::consts::PI * k as f64 / n as f64;
            let r = if k % 2 == 0 { outer } else { inner };
            (x + r * a.sin(), y - r * a.cos())
        })
        .collect()
}

/// A plus sign whose arms are `a` thick (half `t`) and `r` long, as a closed outline.
fn thick_plus(x: f64, y: f64, r: f64, t: f64) -> Vec<(f64, f64)> {
    vec![
        (x - t, y - r),
        (x + t, y - r),
        (x + t, y - t),
        (x + r, y - t),
        (x + r, y + t),
        (x + t, y + t),
        (x + t, y + r),
        (x - t, y + r),
        (x - t, y + t),
        (x - r, y + t),
        (x - r, y - t),
        (x - t, y - t),
    ]
}

/// Draw marker `style` of size `size` centred on (x, y) (canvas pixels).
pub fn draw(c: &mut Canvas, style: i32, x: f64, y: f64, size: f64, color: Color) {
    let pen = Stroke::solid(color, c.line_unit());
    // the dots keep their size whatever the marker size
    let dot = |c: &mut Canvas, pt: f64| {
        let r = 0.5 * pt / c.pt_per_px();
        c.circle(x, y, r, color);
    };
    match style {
        1 => return dot(c, 1.0),
        6 => return dot(c, 1.5),
        7 => return dot(c, 3.0),
        _ => {}
    }
    if size <= 0.0 {
        return;
    }
    let r = HALF * size;
    // the arms of a cross reach as far from the centre as those of a plus
    let d = 0.7 * r;
    let plus = |c: &mut Canvas| {
        c.line(x - r, y, x + r, y, &pen);
        c.line(x, y - r, x, y + r, &pen);
    };
    let cross = |c: &mut Canvas| {
        c.line(x - d, y - d, x + d, y + d, &pen);
        c.line(x - d, y + d, x + d, y - d, &pen);
    };
    let shape = |c: &mut Canvas, pts: Vec<(f64, f64)>, filled: bool| {
        if filled {
            c.fill(&pts, color);
        } else {
            c.polygon(&pts, &pen);
        }
    };
    let square = vec![
        (x - r, y - r),
        (x + r, y - r),
        (x + r, y + r),
        (x - r, y + r),
    ];
    let up = vec![(x - r, y + r), (x + r, y + r), (x, y - r)];
    let down = vec![(x - r, y - r), (x + r, y - r), (x, y + r)];
    let w = r * 2.0 / 3.0;
    let diamond = vec![(x, y - r), (x + w, y), (x, y + r), (x - w, y)];
    match style {
        20 => c.circle(x, y, r, color),
        24 => {
            // two half circles
            let arc = format!("A{r:.4} {r:.4} 0 1 0");
            let d = format!(
                "M{:.4} {y:.4}{arc} {:.4} {y:.4}{arc} {:.4} {y:.4}Z",
                x - r,
                x + r,
                x - r
            );
            c.path(&d, None, Some(&pen));
        }
        21 | 25 => shape(c, square, style == 21),
        22 | 26 => shape(c, up, style == 22),
        23 | 32 => shape(c, down, style == 23),
        33 | 27 => shape(c, diamond, style == 33),
        34 | 28 => shape(c, thick_plus(x, y, r, r / 3.0), style == 34),
        29 | 30 => shape(c, star(x, y, 5, r, 0.382 * r), style == 29),
        5 => cross(c),
        3 | 31 => {
            plus(c);
            cross(c);
        }
        _ => plus(c),
    }
}

/// Matching open-outline marker style for a filled marker (`20->24`, `21->25`, `22->26`, `23->32`,
/// `33->27`, `29->30`, `34->28`), used to draw a contrasting edge around filled markers.
pub fn open_counterpart(style: i32) -> Option<i32> {
    match style {
        20 => Some(24),
        21 => Some(25),
        22 => Some(26),
        23 => Some(32),
        33 => Some(27),
        29 => Some(30),
        34 => Some(28),
        _ => None,
    }
}

/// Half the gap (x, y), in pixels, that error bars leave around a marker of `style` and `size`: the marker's half
/// size in whole pixels, less across the narrow shapes, none for dots and line shapes. The per-style fractions are
/// ROOT's (see NOTICE), so that error bars meet the markers where they do in ROOT's figures.
pub fn error_gap(style: i32, size: f64) -> (f64, f64) {
    let (across, along) = match style {
        22 | 23 | 26 | 32 => (0.5, 1.0),
        29 | 30 | 46..=48 => (0.5, 0.5),
        27 | 33 => (0.6, 1.0),
        40 | 41 => (0.0, 0.0),
        20..=49 => (1.0, 1.0),
        _ => (0.0, 0.0),
    };
    let half = HALF * size;
    ((across * half).floor(), (along * half).floor())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps() {
        for (style, size, gap) in [
            (20, 0.7, (2.0, 2.0)),
            (20, 1.0, (4.0, 4.0)),
            (21, 1.2, (4.0, 4.0)),
            (24, 1.0, (4.0, 4.0)),
            (22, 1.0, (2.0, 4.0)),
            (5, 0.8, (0.0, 0.0)),
            (40, 1.0, (0.0, 0.0)),
            (1, 1.0, (0.0, 0.0)),
        ] {
            assert_eq!(error_gap(style, size), gap, "{style} {size}");
        }
    }

    #[test]
    fn every_style_draws() {
        let mut c = Canvas::new(100.0, 100.0, 0.75);
        for style in 1..=50 {
            draw(&mut c, style, 50.0, 50.0, 1.0, Color::BLACK);
        }
        draw(&mut c, 20, 50.0, 50.0, 0.0, Color::BLACK);
        let svg = c.svg();
        assert!(svg.contains("<circle cx=\"50.0000\" cy=\"50.0000\" r=\"4.0000\""));
        // the cross of style 5 reaches 2.8 px each way at size 1
        assert!(svg.contains("x1=\"47.2000\" y1=\"47.2000\" x2=\"52.8000\" y2=\"52.8000\""));
    }
}
