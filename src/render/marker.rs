// Derived from ROOT 6.30 graf2d/postscript/src/TPDF.cxx and hist/histpainter/src/TGraphPainter.cxx (LGPL-2.1-or-later);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! ROOT's polymarkers as its PDF output draws them (`TPDF::DrawPolyMarker`, ROOT 6.30): a marker of size s is
//! 8 s pixels across; filled styles are filled, open ones stroked with line width 1.

use std::fmt::Write as _;

use super::canvas::{Canvas, Color, Stroke};

/// Pixels across a marker of size 1 (`kBASEMARKER`).
pub const BASE: f64 = 8.0;

/// Draw marker `style` of size `size` centred on (x, y) (canvas pixels).
pub fn draw(c: &mut Canvas, style: i32, x: f64, y: f64, size: f64, color: Color) {
    let style = style.abs();
    let ms = match style {
        4 => 24,
        6..=8 => 20,
        9..=19 => 1,
        s => s,
    };
    let m = match style {
        1 | 9..=19 => 1.0 / c.pt_per_px(),
        6 => 1.5 / c.pt_per_px(),
        7 => 3.0 / c.pt_per_px(),
        _ => size * BASE,
    };
    let (m2, m3, m4, m6) = (m / 2.0, m / 3.0, m / 2.0 * 1.333333333333, m / 6.0);
    let stroke = Stroke::solid(color, c.line_unit());
    let mut d = String::new();
    let mv = |d: &mut String, dx: f64, dy: f64| {
        let _ = write!(d, "M{:.4} {:.4} ", x + dx, y - dy);
    };
    let ln = |d: &mut String, dx: f64, dy: f64| {
        let _ = write!(d, "L{:.4} {:.4} ", x + dx, y - dy);
    };
    // offsets are in ROOT's PDF orientation (y up); `y - dy` turns them into canvas pixels
    let filled = matches!(ms, 20 | 21 | 22 | 23 | 29 | 33 | 34 | 43 | 45 | 47);
    match ms {
        1 => {
            mv(&mut d, -1.0 / c.pt_per_px(), 0.0);
            ln(&mut d, 0.0, 0.0);
        }
        2 => {
            mv(&mut d, -m2, 0.0);
            ln(&mut d, m2, 0.0);
            mv(&mut d, 0.0, -m2);
            ln(&mut d, 0.0, m2);
        }
        5 => {
            let k = m2 * 0.707;
            mv(&mut d, -k, -k);
            ln(&mut d, k, k);
            mv(&mut d, -k, k);
            ln(&mut d, k, -k);
        }
        3 | 31 => {
            let k = m2 * 0.707;
            mv(&mut d, -m2, 0.0);
            ln(&mut d, m2, 0.0);
            mv(&mut d, 0.0, -m2);
            ln(&mut d, 0.0, m2);
            mv(&mut d, -k, -k);
            ln(&mut d, k, k);
            mv(&mut d, -k, k);
            ln(&mut d, k, -k);
        }
        20 | 24 => {
            let _ = write!(
                d,
                "M{:.4} {:.4} C{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} C{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} Z",
                x - m2,
                y,
                x - m2,
                y - m4,
                x + m2,
                y - m4,
                x + m2,
                y,
                x + m2,
                y + m4,
                x - m2,
                y + m4,
                x - m2,
                y
            );
        }
        21 | 25 => {
            mv(&mut d, -m2, -m2);
            ln(&mut d, m2, -m2);
            ln(&mut d, m2, m2);
            ln(&mut d, -m2, m2);
            d.push('Z');
        }
        23 | 32 => {
            mv(&mut d, 0.0, -m2);
            ln(&mut d, m2, m2);
            ln(&mut d, -m2, m2);
            d.push('Z');
        }
        22 | 26 => {
            mv(&mut d, -m2, -m2);
            ln(&mut d, m2, -m2);
            ln(&mut d, 0.0, m2);
            d.push('Z');
        }
        27 | 33 => {
            mv(&mut d, 0.0, -m2);
            ln(&mut d, m3, 0.0);
            ln(&mut d, 0.0, m2);
            ln(&mut d, -m3, 0.0);
            d.push('Z');
        }
        28 | 34 => {
            for (i, (a, b)) in [
                (-m6, -m6),
                (-m6, -m2),
                (m6, -m2),
                (m6, -m6),
                (m2, -m6),
                (m2, m6),
                (m6, m6),
                (m6, m2),
                (-m6, m2),
                (-m6, m6),
                (-m2, m6),
                (-m2, -m6),
            ]
            .iter()
            .enumerate()
            {
                if i == 0 {
                    mv(&mut d, *a, *b);
                } else {
                    ln(&mut d, *a, *b);
                }
            }
            d.push('Z');
        }
        29 | 30 => {
            let pts = [
                (0.0, -m2),
                (-0.112255 * m, -0.15451 * m),
                (-0.47552 * m, -0.15451 * m),
                (-0.181635 * m, 0.05902 * m),
                (-0.29389 * m, 0.40451 * m),
                (0.0, 0.19098 * m),
                (0.29389 * m, 0.40451 * m),
                (0.181635 * m, 0.05902 * m),
                (0.47552 * m, -0.15451 * m),
                (0.112255 * m, -0.15451 * m),
            ];
            for (i, (a, b)) in pts.iter().enumerate() {
                if i == 0 {
                    mv(&mut d, *a, *b);
                } else {
                    ln(&mut d, *a, *b);
                }
            }
            d.push('Z');
        }
        _ => {
            // other styles: a plus
            mv(&mut d, -m2, 0.0);
            ln(&mut d, m2, 0.0);
            mv(&mut d, 0.0, -m2);
            ln(&mut d, 0.0, m2);
        }
    }
    if filled {
        c.path(d.trim_end(), Some(color), None);
    } else {
        c.path(d.trim_end(), None, Some(&stroke));
    }
}

/// Half the gap TGraphPainter leaves around a marker when it draws error bars: `Int_t(0.5 * 8 * size)` pixels,
/// times the style's factor (`cxx`/`cyy`, 1 for circles and squares, 0 for styles 40 and 41).
pub fn error_gap(style: i32, size: f64) -> (f64, f64) {
    // ROOT's `cxx`/`cyy` tables (TGraphPainter.cxx)
    const CXX: [f32; 30] = [
        1.0, 1.0, 0.5, 0.5, 1.0, 1.0, 0.5, 0.6, 1.0, 0.5, 0.5, 1.0, 0.5, 0.6, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0,
        0.5, 0.5, 0.5, 1.0,
    ];
    const CYY: [f32; 30] = [
        1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0,
        0.5, 0.5, 0.5, 1.0,
    ];
    let half = (0.5 * (size as f32 as f64) * BASE).trunc();
    let s = style.abs();
    if (20..=49).contains(&s) {
        (half * CXX[(s - 20) as usize] as f64, half * CYY[(s - 20) as usize] as f64)
    } else {
        (0.0, 0.0)
    }
}
