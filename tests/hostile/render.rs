//! Drawing engine stress tests: axes, TLatex text, colors, contours, and canvas.

use hep_fig::render::axis::{
    self, BracketTierSpec, CategoricalAxis, HorizontalAxis, Side, VerticalAxis,
};
use hep_fig::render::contour::{contour_label_placement, delaunay_to_grid, extract_contours};
use hep_fig::render::curve::smooth_curve;
use hep_fig::render::delaunay::{triangulate, Interpolator};
use hep_fig::render::graph::{self, Look, Point};
use hep_fig::render::hist::{self, Bin};
use hep_fig::render::legend::{UnifiedLegend, UnifiedLegendEntry};
use hep_fig::render::pad::{self, PadRect};
use hep_fig::render::zaxis::{gradient, paint_boxes, paint_boxes_reversed};
use hep_fig::render::{marker, Canvas, Color, Latex, Pad, Stroke};

use crate::soon;

const NAN: f64 = f64::NAN;
const INF: f64 = f64::INFINITY;
/// Non-finite, extreme, and degenerate float values for stress testing.
const ODD: [f64; 14] = [
    0.0,
    -0.0,
    NAN,
    INF,
    -INF,
    1e300,
    -1e300,
    f64::MAX,
    f64::MIN,
    1e19,
    -1e25,
    1e-300,
    5e-324,
    4.5e15,
];
const PAD: Pad = Pad {
    height: 700.0,
    ttf_height: 700.0,
};

fn canvas() -> Canvas {
    Canvas::new(900.0, 700.0, 0.63)
}

/// Measures and renders a TLatex label on a thread with the standard 2 MiB test stack.
fn label(text: &str) -> String {
    let text = text.to_string();
    let what = format!("{} ({} bytes)", &text[..text.len().min(40)], text.len());
    soon(&what, move || {
        let mut c = canvas();
        let latex = Latex::new(&text, 300.0, 200.0, 0.05, 42, 22);
        latex.size(&PAD);
        latex.draw(&mut c, &PAD);
        c.svg()
    })
}

#[test]
fn colours_that_are_not_hexadecimal() {
    for text in [
        "漢", "€→", "#漢漢", "é1234", "#+1+2+3", "+12", "#-1-2-3", "", "#", "12345", "#1234567",
        "#12 34 ",
    ] {
        assert_eq!(Color::hex(text), None, "{text}");
    }
    assert_eq!(Color::hex(" ##fF0000 "), Some(Color::RED));
}

#[test]
fn labels_nested_without_end() {
    let deep = 10_000;
    for opening in [
        "^{",
        "_{",
        "x^{",
        "{",
        "#bf{",
        "#frac{",
        "#frac{a}{",
        "#frac{#bf{",
        "#splitline{",
        "#sqrt{",
        "#left(",
        "#color[2]{",
        "#tilde{",
        "#lower[1]{",
        "#frac{}^{",
        "#",
        "#color[",
        "#scale[0.9]{x_{",
    ] {
        label(&opening.repeat(deep));
        label(&format!("{}x{}", opening.repeat(40), "}".repeat(80)));
    }
    for closed in [
        "^{a}", "_{a}", "^{a}_{b}", "{}^{0}", "#frac{a}", "#bf{}", "}", "#frac",
    ] {
        label(&format!("x{}", closed.repeat(deep)));
    }
    // Unclosed nested commands must stay linear (not exponential) in parsing time.
    assert!(label(&"#frac{".repeat(60)).contains("#frac{#frac{"));
    // Realistic nesting depth still typesets cleanly.
    let scripts = label(&format!("{}x{}", "a^{".repeat(90), "}".repeat(90)));
    assert_eq!(scripts.matches("<text").count(), 91);
}

/// Renders a label and verifies SVG, outlined SVG, PNG, and PDF export all succeed.
fn saved(text: &str) -> String {
    let text = text.to_string();
    soon(&format!("{text:?}"), move || {
        let mut c = canvas();
        Latex::new(&text, 300.0, 200.0, 0.05, 42, 12).draw(&mut c, &PAD);
        c.to_svg_outlined().unwrap();
        c.to_pdf().unwrap();
        c.to_png(30.0).unwrap();
        c.svg()
    })
}

#[test]
fn characters_xml_does_not_allow_are_left_out() {
    let plain = saved("ab");
    let control = (0..0x20).filter(|c| ![9, 10, 13].contains(c));
    for c in control
        .chain([0xfffe, 0xffff])
        .map(|c| char::from_u32(c).unwrap())
    {
        assert_eq!(saved(&format!("a{c}b")), plain, "{c:?}");
        assert!(!saved(&c.to_string()).contains("<text"), "{c:?}");
    }
    for kept in ['\u{7f}', '\u{85}', '\u{fffd}', '\u{10ffff}'] {
        assert!(saved(&format!("a{kept}b")).contains(kept), "{kept:?}");
    }
}

#[test]
fn labels_that_run_from_right_to_left() {
    for text in [
        "שלום",
        "שלום (100, 90)",
        "a שלום b (1)",
        "a\u{200f} (1, 2)",
        "\u{202e} (1, 2)",
        "a\u{202b} (1) b",
        "\u{202d}שלום (1)",
        "\u{2067}a (1), b\u{2069}",
        "الم (1, 2) < שָׁלוֹם",
        "#bf{שלום} #font[52]{a (שלום)}^{שלום}",
    ] {
        saved(text);
    }
}

#[test]
fn accents_after_a_sign_of_another_font_keep_their_letters() {
    // Count closed glyph outline subpaths beyond the white background rectangle.
    let curves = |text: &str| -> usize {
        let mut c = canvas();
        Latex::new(text, 300.0, 200.0, 0.05, 42, 12).draw(&mut c, &PAD);
        let svg = c.to_svg_outlined().unwrap();
        let paths = svg.split(" d=\"").skip(2);
        paths
            .map(|d| d[..d.find('"').unwrap()].matches('M').count())
            .sum()
    };
    let one_by_one = |text: &str| -> usize { text.chars().map(|c| curves(&c.to_string())).sum() };
    assert_eq!(curves("0<q<5GeV"), one_by_one("0<q<5GeV"));
    assert_eq!(curves("0<q\u{303}<5GeV"), one_by_one("0<q~<5GeV"));
    assert_eq!(curves("1>χ\u{303}mass"), one_by_one("1>χ~mass"));
    // Plain text without combining accents keeps Liberation Sans angle brackets.
    assert!(saved("p\u{304}<5\u{a0}\tGeV")
        .contains("<tspan font-family=\"Liberation Sans\">&lt;</tspan>"));
    for text in [
        "x\u{200b}\u{304}",
        "τ < q\u{307}\u{323}",
        "< 👩🏽",
        "a > 🇫🇷",
        "<aि",
        "<a≮",
        "<\u{1100}\u{1161}",
    ] {
        saved(text);
    }
}

#[test]
fn labels_with_odd_sizes() {
    for text in [
        "#scale[1e300]{x_{a}}",
        "#scale[-1e300]{#sqrt{x}}",
        "#scale[nan]{#frac{a}{b}}",
        "#scale[inf]{#hat{a}∼}",
        "#kern[1e300]{x}y",
        "#lower[inf]{x}y",
        "#font[65535]{x}",
        "#font[0]{x}",
    ] {
        label(text);
    }
    for v in ODD {
        for (size, height, angle) in [(v, 700.0, 0.0), (0.05, v, 30.0), (0.05, 700.0, v)] {
            soon(
                &format!("size {size}, pad {height}, angle {angle}"),
                move || {
                    let pad = Pad {
                        height,
                        ttf_height: height,
                    };
                    let mut c = canvas();
                    Latex::new("#Sigma_{i} x\ny", v, v, size, 42, 22)
                        .angle(angle)
                        .draw(&mut c, &pad);
                },
            );
        }
    }
}

#[test]
fn a_log_axis_without_two_positive_finite_ends_has_no_ticks() {
    for (low, high) in [
        (1.0, INF),
        (0.0, 1.0),
        (-1.0, 10.0),
        (10.0, 1.0),
        (5.0, 5.0),
        (NAN, 1.0),
        (1.0, NAN),
    ] {
        let divisions = axis::log(low, high, 6, 0.8);
        assert!(
            divisions.ticks.is_empty() && divisions.labels.is_empty(),
            "[{low}, {high}]"
        );
    }
}

#[test]
fn axes_over_odd_ranges() {
    for a in ODD {
        for b in ODD {
            soon(&format!("axes over {a}..{b}"), move || {
                axis::optimize(a, b, 10);
                let pen = Stroke::solid(Color::BLACK, 1.0);
                for divisions in [axis::linear(a, b, 510), axis::log(a, b, 10, 0.8)] {
                    assert!(
                        divisions.ticks.iter().all(|t| t.at.is_finite()),
                        "{divisions:?}"
                    );
                    let mut c = canvas();
                    VerticalAxis {
                        x: 100.0,
                        bottom: 600.0,
                        top: 50.0,
                        canvas: (900.0, 700.0),
                        side: Side::Left,
                        divisions: &divisions,
                        log: false,
                        tick_size: 0.03,
                        label_size: 0.04,
                        label_offset: 0.005,
                        font: 42,
                        grid_to: None,
                    }
                    .draw(&mut c, &PAD, &pen, &pen);
                    HorizontalAxis {
                        y: 600.0,
                        left: a,
                        right: b,
                        pad_w: 900.0,
                        pad_h: 700.0,
                        divisions: &divisions,
                        tick_size: 0.03,
                        down: false,
                        labels: true,
                        label_size: 0.04,
                        label_offset: 0.005,
                        font: 42,
                        grid_to: None,
                    }
                    .draw(&mut c, &PAD, &pen, &pen);
                }
            });
        }
    }
    assert_eq!(axis::format_g(0.5, usize::MAX), "0.5");
    assert!(axis::linear(-f64::MAX, f64::MAX, 510).labels.is_empty());
    assert!(!axis::linear(0.0, 5e-324, 510).ticks.is_empty());
    for ndiv in [i32::MIN, i32::MAX, -510, 0] {
        let labels = axis::linear(0.0, 1.0, ndiv).labels;
        assert_eq!(labels.is_empty(), ndiv == 0, "{ndiv}");
    }
}

#[test]
fn frames_the_wrong_way_round() {
    for (low, high) in [
        (1.0, 0.0),
        (NAN, 1.0),
        (0.0, NAN),
        (INF, -INF),
        (1e300, -1e300),
    ] {
        let f = PadRect::canvas(900.0, 700.0).frame(0.1, 0.1, 0.1, 0.1, low, high, low, high);
        let mut c = canvas();
        let bins = [0.0, 0.5].map(|low| Bin {
            low,
            high: low + 0.5,
            content: 3.0 * low,
            error: 1.0,
        });
        hist::outline(&mut c, &f, &bins, &Stroke::solid(Color::BLACK, 1.0));
        let points = [Point {
            x: 0.5,
            y: 0.5,
            exl: 9.0,
            exh: 9.0,
            eyl: 9.0,
            eyh: 9.0,
        }];
        graph::error_boxes(&mut c, &f, &points, Color::RED, 0.5);
        graph::asymm_errors(
            &mut c,
            &f,
            &points,
            &Look {
                marker_style: 20,
                marker_size: 1.0,
                marker_color: Color::BLACK,
                line_color: Color::BLACK,
                line_width: 1.0,
                end_error_size: 2.0,
            },
        );
        f.clip((-1.0, 0.2), (2.0, 0.7));
        pad::clip((-1.0, 0.2), (2.0, 0.7), (low, low, high, high));
    }
}

#[test]
fn hatches_of_odd_boxes() {
    for pattern in ["x", "+", "..O"] {
        for v in ODD {
            soon(&format!("hatch {pattern} at {v}"), move || {
                let mut c = canvas();
                let pen = Color::BLACK;
                c.hatch_rect(v, 10.0, 50.0, 40.0, pattern, pen, 1.0, 8.0, 1.0);
                c.hatch_rect(10.0, v, 50.0, 40.0, pattern, pen, 1.0, 8.0, 0.5);
                c.hatch_rect(10.0, 10.0, v, 40.0, pattern, pen, 1.0, 8.0, 1.0);
                c.hatch_rect(10.0, 10.0, 50.0, v, pattern, pen, 1.0, 8.0, 1.0);
                c.hatch_rect(10.0, 10.0, 50.0, 40.0, pattern, pen, v, 8.0, v);
                c.hatch_rect(10.0, 10.0, 50.0, 40.0, pattern, pen, 1.0, v, 1.0);
                c.hatch_polygon(
                    &[(0.0, 0.0), (v, 0.0), (9.0, v)],
                    pattern,
                    pen,
                    1.0,
                    8.0,
                    1.0,
                );
                assert!(c.svg().len() < 400 << 20);
            });
        }
    }
}

#[test]
fn legends_with_odd_swatches() {
    for hatch in ["/", "xx", "+", "..", "漢"] {
        for v in ODD {
            soon(&format!("swatch {hatch} of {v}"), move || {
                let entry = UnifiedLegendEntry::new("a").with_hatch(hatch, Color::RED, 0.5);
                let legend = UnifiedLegend::new(vec![entry]);
                let mut c = canvas();
                legend.draw_at(&mut c, PAD, v, v);
                let tall = legend.clone().swatch_h(v).row_height(Some(v));
                tall.draw_at(&mut c, PAD, 10.0, 10.0);
                legend.swatch_w(v).draw_at(&mut c, PAD, 10.0, 10.0);
            });
        }
    }
}

#[test]
fn pages_without_a_sensible_size_are_errors() {
    let failed = |width: f64, height: f64, scale: f64, dpi: f64| {
        soon(
            &format!("{width} x {height} at {scale}, {dpi} dpi"),
            move || {
                let mut c = Canvas::new(width, height, scale);
                [
                    c.to_png(dpi).is_err(),
                    c.to_pdf().is_err(),
                    c.to_svg_outlined().is_err(),
                    c.crop_to_ink(1.0).is_err(),
                ]
            },
        )
    };
    for dpi in [1e9, 0.0, -5.0, NAN, INF] {
        assert!(failed(900.0, 700.0, 0.63, dpi)[0], "{dpi} dpi");
    }
    for (width, height, scale) in [(0.0, 0.0, 1.0), (-5.0, 10.0, 1.0), (1e-9, 1e-9, 1.0)] {
        assert_eq!(
            failed(width, height, scale, 72.0),
            [true; 4],
            "{width} x {height} at {scale}"
        );
    }
    // Degenerate inputs should return safely without panicking.
    for v in ODD {
        failed(v, 10.0, 1.0, 72.0);
        failed(10.0, 10.0, v, 72.0);
    }
}

#[test]
fn contours_of_odd_grids() {
    let steps = [0.0, 1.0, 2.0, 3.0];
    let hill = |x: f64, y: f64| (x - 1.4).powi(2) + (y - 1.6).powi(2);
    let grid: Vec<Vec<f64>> = steps
        .iter()
        .map(|&y| steps.iter().map(|&x| hill(x, y)).collect())
        .collect();
    assert_eq!(extract_contours(&steps, &steps, &grid, 1.0, false).len(), 1);
    for v in ODD {
        let grid = grid.clone();
        soon(&format!("contours at {v}"), move || {
            for smooth in [false, true] {
                let mut found = extract_contours(&steps, &steps, &grid, v, smooth);
                for k in 0..4 {
                    // Single hostile corner, column, or row.
                    let mut holed = grid.clone();
                    holed[k][3 - k] = v;
                    found.extend(extract_contours(&steps, &steps, &holed, 1.0, smooth));
                    let mut moved = steps;
                    moved[k] = v;
                    found.extend(extract_contours(&moved, &steps, &grid, 1.0, smooth));
                    found.extend(extract_contours(&steps, &moved, &grid, 1.0, smooth));
                }
                for line in &found {
                    assert!(line.points.len() >= 2);
                    assert!(!line.closed || line.points.first() == line.points.last());
                    contour_label_placement(line, (0.0, 3.0), (0.0, 3.0));
                    contour_label_placement(line, (v, 3.0), (0.0, v));
                }
            }
            smooth_curve(
                &[0.0, v, 2.0, 3.0],
                &[1.0, 2.0, v, 0.0],
                (0.0, 0.0, 3.0, 3.0),
            );
            smooth_curve(&steps, &[1.0, 2.0, 0.5, 0.0], (0.0, v, 3.0, v));
        });
    }
}

#[test]
fn contours_of_grids_without_cells() {
    let two = [0.0, 1.0];
    let none: [Vec<f64>; 0] = [];
    assert!(extract_contours(&[], &[], &none, 1.0, true).is_empty());
    assert!(extract_contours(&two, &two, &none, 1.0, true).is_empty());
    assert!(extract_contours(&two, &two, &[vec![0.0, 2.0], vec![0.0]], 1.0, true).is_empty());
    assert!(extract_contours(&[0.0], &two, &[vec![0.0], vec![2.0]], 1.0, true).is_empty());
}

#[test]
fn triangulations_of_odd_points() {
    for v in ODD {
        soon(&format!("triangles with {v}"), move || {
            let x = [0.0, 1.0, 1.0, 0.0, v, 0.5, v];
            let y = [0.0, 0.0, 1.0, 1.0, 0.5, v, v];
            let z = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, v];
            let surface = Interpolator::new(&x, &y, &z);
            for at in [(0.5, 0.5), (v, 0.5), (0.5, v), (v, v)] {
                surface.interpolate(at.0, at.1);
            }
            let points: Vec<(f64, f64, f64)> = (0..7).map(|k| (x[k], y[k], z[k])).collect();
            for log in [false, true] {
                if let Ok(grid) = delaunay_to_grid(&points, 5, 4, None, None, log) {
                    assert_eq!((grid.values.len(), grid.values[0].len()), (4, 5));
                }
                let _ = delaunay_to_grid(&points, 5, 4, Some((v, 1.0)), Some((0.0, v)), log);
            }
        });
    }
    // Collinear points and duplicate points at the same coordinate.
    assert!(triangulate(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0], [3.0, 3.0]]).is_empty());
    assert!(triangulate(&[[1.0, 1.0]; 9]).is_empty());
    assert_eq!(Interpolator::new(&[], &[], &[]).interpolate(0.0, 0.0), 0.0);
}

#[test]
fn colour_bars_without_colours() {
    assert!(gradient(&[], &[], &[], &[], 20).is_empty());
    let mut c = canvas();
    let empty = c.svg();
    for levels in [i32::MIN, -1, 0, 5] {
        paint_boxes(&mut c, (0.0, 9.0), (90.0, 0.0), &[], levels);
        paint_boxes_reversed(&mut c, (0.0, 9.0), (90.0, 0.0), &[], levels);
    }
    paint_boxes(&mut c, (0.0, 9.0), (90.0, 0.0), &[Color::RED], 0);
    paint_boxes(&mut c, (0.0, 9.0), (90.0, 0.0), &[Color::RED], i32::MIN);
    assert_eq!(c.svg(), empty);
}

#[test]
fn markers_and_bin_labels_of_odd_sizes() {
    for v in ODD {
        soon(&format!("markers and bin labels at {v}"), move || {
            let mut c = canvas();
            for style in [i32::MIN, -1, 0, 1, 5, 20, 24, 29, 34, 99, i32::MAX] {
                marker::draw(&mut c, style, v, 5.0, 1.0, Color::BLACK);
                marker::draw(&mut c, style, 5.0, 5.0, v, Color::BLACK);
                marker::error_gap(style, v);
            }
            let labels = || vec!["a_{1}".to_string(), String::new(), "漢".to_string()];
            for axis in [
                CategoricalAxis::new(v, 800.0, 600.0, labels()),
                CategoricalAxis::new(100.0, v, v, labels()).angle(45.0),
                CategoricalAxis::new(100.0, 800.0, 600.0, labels()).angle(v),
                CategoricalAxis::new(100.0, 800.0, 600.0, labels()).label_size(v),
                CategoricalAxis::new(100.0, 800.0, 600.0, labels()).tick_len(v),
                CategoricalAxis::new(100.0, 800.0, 600.0, Vec::new()).line_width(v),
            ] {
                axis.needed_bottom_margin(PAD);
                axis.draw(&mut c, PAD);
            }
            let spans = vec![
                (0, 1, "none".into()),
                (3, 1, "backwards".into()),
                (1, usize::MAX, "all".into()),
                (usize::MAX, usize::MAX, "beyond".into()),
            ];
            let tiers = [BracketTierSpec::new("caption", spans)];
            axis::draw_bracket_tiers(&mut c, 100.0, 800.0, 3, &tiers, v, 0.03, PAD);
            axis::draw_bracket_tiers(&mut c, v, 800.0, 3, &tiers, 600.0, 0.03, PAD);
            axis::draw_bracket_tiers(&mut c, 100.0, 800.0, 3, &tiers, 600.0, v, PAD);
        });
    }
}
