//! The Combine-style impacts figure (`plotImpacts.py`): pages of parameters, each a row with its fit and pull on
//! the left and its ±1σ impacts on the POI on the right, and the rounded best-fit POI at the top right.
//!
//! A page is a 20 cm wide canvas cut into horizontal bands, one per parameter, alternating grey and white. Two
//! frames share the bands: the pulls on the left (a fixed ±2.9σ range) and the impacts on the right (symmetric about
//! zero, 10% wider than the page's largest impact). The parameter order, pulls and rounding are in
//! [`crate::impacts`].

use std::path::PathBuf;

use crate::impacts::{self, Row};
use crate::plots::{Experiment, Theme};
use crate::render::axis::{self, pixel, HorizontalAxis};
use crate::render::colors::{self, K_AZURE, K_BLUE, K_GREEN, K_ORANGE};
use crate::render::graph::{self, Look, Point};
use crate::render::legend::{Entry, Legend};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::styles::{Figure, ImpactsOptions, Preset};

/// The canvas in pixels and the size of a pixel in points (the page is 20 cm wide).
const WIDTH: f64 = 696.0;
const HEIGHT: f64 = 572.0;
const PT_PER_PX: f64 = 566.929 / WIDTH;
/// Margins as fractions of the canvas: left (where the pulls frame starts), right, bottom, top.
const MARGIN_LEFT: f64 = 0.343;
const MARGIN_RIGHT: f64 = 0.0343;
const MARGIN_BOTTOM: f64 = 0.10;
const MARGIN_TOP: f64 = 0.06;
/// Where the pulls frame ends and the impacts frame starts.
const SPLIT: f64 = 0.7;
/// The pulls frame shows this many pre-fit σ either side of the nominal.
const PULL_RANGE: f64 = 2.9;
/// Opacity of the impact boxes.
const BOX_ALPHA: f64 = 0.7;

fn colour(index: i32) -> Color {
    colors::root(index).unwrap_or(Color::BLACK)
}

/// The colour index a parameter's name is written in, by its constraint type.
fn kind_colour(kind: &str) -> i32 {
    match kind {
        "Gaussian" => 1,
        "Poisson" => 8,
        "AsymmetricGaussian" => 9,
        "Unconstrained" => 39,
        _ => 2,
    }
}

/// The +1σ and -1σ impact colours for the fit method.
fn impact_colours(method: Option<&str>) -> (Color, Color) {
    match method {
        Some("hesse") => (colour(K_BLUE), colour(K_ORANGE - 3)),
        Some("robust") => (colour(K_AZURE - 5), colour(K_GREEN + 1)),
        _ => (colour(46), colour(38)),
    }
}

/// `v^{+h}_{-l}` in PDG rounding.
fn with_errors(v: f64, lo: f64, hi: f64) -> String {
    let (v, up, down) = impacts::rounded(v, hi - v, v - lo);
    format!("{v}^{{#plus{up}}}_{{#minus{down}}}")
}

/// Everything the pages share.
struct Setup<'a> {
    o: &'a ImpactsOptions,
    poi: String,
    poi_fit: [f64; 3],
    hi_colour: Color,
    lo_colour: Color,
    pad: PadRect,
    text: Pad,
    font: u16,
    line: Stroke,
    grid: Stroke,
}

impl Setup<'_> {
    fn display<'n>(&'n self, name: &'n str) -> &'n str {
        self.o
            .translate
            .iter()
            .find(|(from, _)| from == name)
            .map_or(name, |(_, to)| to.as_str())
    }
}

/// A text anchored at the whole pixel at (x, y).
fn label(s: &str, x: f64, y: f64, size: f64, font: u16, align: u8) -> Latex<'_> {
    Latex::new(s, pixel(x), pixel(y), size, font, align)
}

/// The impacts figure of one impacts file: one figure, one page per `per_page` parameters.
pub(super) fn draw(file: &impacts::Impacts, o: &ImpactsOptions) -> Result<Vec<Figure>, String> {
    if file.params.is_empty() {
        return Err("the impacts file has no parameters".into());
    }
    let poi = o.poi.clone().unwrap_or_else(|| file.pois[0].0.clone());
    let rows = impacts::rows(file, &poi, o.sort)?;
    let poi_fit = file
        .pois
        .iter()
        .find(|(n, _)| *n == poi)
        .map(|(_, f)| *f)
        .unwrap_or_default();
    if o.relative && (poi_fit[2] - poi_fit[1] == 0.0 || poi_fit[1] - poi_fit[0] == 0.0) {
        return Err("relative impacts requested, but the uncertainty on the POI is zero".into());
    }
    let (hi_colour, lo_colour) = impact_colours(file.method.as_deref());
    let pad = PadRect::canvas(WIDTH, HEIGHT);
    let unit = 0.75 / PT_PER_PX;
    let exp = o.experiment.unwrap_or(Experiment::Cms);
    let theme = Theme::for_experiment(exp, None, None, None, None);
    let font = if o.preset == Preset::Generic || o.experiment == Some(Experiment::Lhcb) {
        theme.font
    } else {
        42
    };
    let setup = Setup {
        o,
        poi,
        poi_fit,
        hi_colour,
        lo_colour,
        pad,
        text: pad.text(),
        font,
        line: Stroke::solid(Color::BLACK, unit),
        grid: Stroke {
            color: Color::BLACK,
            width: unit,
            dash: Some(vec![1.0 / PT_PER_PX, 2.0 / PT_PER_PX]),
        },
    };
    let mut kinds_seen: Vec<&str> = Vec::new();
    let mut pages = Vec::new();
    for (p, page_rows) in rows.chunks(o.per_page.max(1)).enumerate() {
        for r in page_rows {
            if !kinds_seen.contains(&r.param.kind.as_str()) {
                kinds_seen.push(&r.param.kind);
            }
        }
        pages.push(page(
            &setup,
            page_rows,
            p * o.per_page.max(1),
            kinds_seen.len() > 1,
        ));
    }
    Ok(vec![Figure {
        name: PathBuf::from("impacts"),
        pages,
    }])
}

/// One page: the rows `rows`, numbered from `first` + 1.
fn page(s: &Setup, rows: &[Row], first: usize, type_legend: bool) -> Canvas {
    let mut c = Canvas::new(WIDTH, HEIGHT, PT_PER_PX);
    c.set_page(567.0, 466.0);
    let n = rows.len();
    let rows_y = n as f64;
    let pulls = s.pad.frame(
        MARGIN_LEFT,
        1.0 - SPLIT,
        MARGIN_BOTTOM,
        MARGIN_TOP,
        -PULL_RANGE,
        PULL_RANGE,
        0.0,
        rows_y,
    );
    let reach = rows
        .iter()
        .map(|r| impacts_of(s, r))
        .fold(0.0f64, |m, (hi, lo)| m.max(hi.abs()).max(lo.abs()));
    let reach = if reach > 0.0 { 1.1 * reach } else { 1e-6 };
    let right = s.pad.frame(
        SPLIT,
        MARGIN_RIGHT,
        MARGIN_BOTTOM,
        MARGIN_TOP,
        -reach,
        reach,
        0.0,
        rows_y,
    );

    // rows are numbered from the top; slot k (0 at the bottom) is y in [k, k + 1]
    let slot = |i: usize| (n - 1 - i) as f64;
    let band = |k: f64| {
        if (k as usize).is_multiple_of(2) {
            colour(18)
        } else {
            Color::WHITE
        }
    };
    for (i, _) in rows.iter().enumerate() {
        let k = slot(i);
        let (top, bottom) = (pulls.py(k + 1.0), pulls.py(k));
        c.root_box(0.0, top, WIDTH, bottom, band(k), 1.0);
        let number = (first + i + 1).to_string();
        label(&number, 0.005 * WIDTH, 0.5 * (top + bottom), 0.02, 62, 12).draw(&mut c, &s.text);
    }

    // ---- the pulls frame
    frame_axes(&mut c, s, &pulls, 506, true);
    let title = "#scale[0.7]{(#hat{#theta}-#theta_{I})/#sigma_{I} \
                 #color[4]{(#hat{#theta}-#theta_{I})/#sqrt{#sigma_{I}^{2} - #sigma^{2}}}}";
    axis_title(&mut c, s, &pulls, title);
    let name_x = pulls.x0 - 3.0 * 0.007 * (pulls.x1 - pulls.x0);
    let mut fits = Vec::new();
    let mut pull_points = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let k = slot(i);
        let name = format!(
            "#color[{}]{{{}}}",
            kind_colour(&r.param.kind),
            s.display(&r.param.name)
        );
        let y = pulls.py(k + 0.5);
        label(&name, name_x, y, 0.014, s.font, 32).draw(&mut c, &s.text);
        if r.param.constrained() {
            fits.push(Point {
                x: r.scaled,
                y: k + 0.7,
                exl: r.scaled_lo,
                exh: r.scaled_hi,
                eyl: 0.0,
                eyh: 0.0,
            });
            if r.pull_ok {
                pull_points.push(Point {
                    x: r.pull,
                    y: k + 0.3,
                    ..Point::default()
                });
            }
        } else {
            // the fitted value in place of the pull
            let (x0, x1) = (pulls.px(-PULL_RANGE + 0.001), pulls.px(PULL_RANGE - 0.001));
            c.root_box(
                x0,
                pulls.py(k + 0.995),
                x1,
                pulls.py(k + 0.005),
                band(k),
                1.0,
            );
            let [lo, v, hi] = r.param.fit;
            let value = with_errors(v, lo, hi);
            label(&value, pulls.px(0.0), y, 0.02, s.font, 22).draw(&mut c, &s.text);
        }
    }
    // the cover boxes reach onto the frame's left edge
    c.line(pulls.x0, pulls.bottom, pulls.x0, pulls.top, &s.line);
    let fit_look = Look {
        marker_style: 20,
        marker_size: 0.7,
        marker_color: Color::BLACK,
        line_color: Color::BLACK,
        line_width: 2.0,
        end_error_size: 2.0,
    };
    graph::asymm_errors(&mut c, &pulls, &fits, &fit_look);
    let blue = colour(4);
    let pull_look = Look {
        marker_style: 5,
        marker_size: 0.8,
        marker_color: blue,
        line_color: blue,
        ..fit_look
    };
    graph::markers(&mut c, &pulls, &pull_points, &pull_look);

    // ---- the impacts frame: boxes over the grid, then the ticks and grid lines again on top
    frame_axes(&mut c, s, &right, 505, true);
    let poi = s.display(&s.poi);
    let mut title = format!("#Delta#hat{{{poi}}}");
    if s.o.relative {
        title += &format!("/#sigma_{{{poi}}}");
    }
    axis_title(&mut c, s, &right, &title);
    let boxes = |side: fn((f64, f64)) -> f64| -> Vec<Point> {
        let mut out = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let width = side(impacts_of(s, r));
            out.push(Point {
                x: 0.0,
                y: slot(i) + 0.5,
                exl: 0.0,
                exh: width,
                eyl: 0.5,
                eyh: 0.5,
            });
        }
        out
    };
    graph::error_boxes(&mut c, &right, &boxes(|(hi, _)| hi), s.hi_colour, BOX_ALPHA);
    graph::error_boxes(&mut c, &right, &boxes(|(_, lo)| lo), s.lo_colour, BOX_ALPHA);
    frame_axes(&mut c, s, &right, 505, false);

    // ---- header and legends
    let top_margin = MARGIN_TOP * HEIGHT;
    let cms_y = pulls.top - 0.2 * top_margin;
    let exp = s.o.experiment.unwrap_or(crate::plots::Experiment::Cms);
    let (exp_word, exp_font, status_font) = match exp {
        crate::plots::Experiment::Cms => ("CMS", 62, 52),
        crate::plots::Experiment::Atlas => ("ATLAS", 72, 42),
        crate::plots::Experiment::Lhcb => ("LHCb", 132, 132),
        crate::plots::Experiment::Alice => ("ALICE", 62, 42),
        crate::plots::Experiment::Dune => ("DUNE", 62, 42),
        crate::plots::Experiment::None => ("", 62, 42),
    };
    if !exp_word.is_empty() {
        label(exp_word, pulls.x0, cms_y, 0.048, exp_font, 11).draw(&mut c, &s.text);
    }
    let label_x = if exp_word.is_empty() {
        pulls.x0
    } else if s.o.preset == Preset::Generic || !matches!(exp, Experiment::Cms) {
        let w = label(exp_word, 0.0, 0.0, 0.048, exp_font, 11)
            .size(&s.text)
            .width;
        pulls.x0 + w + 8.0
    } else {
        pulls.x0 + 0.28 * (pulls.x1 - pulls.x0)
    };
    if !s.o.cms_label.is_empty() {
        label(&s.o.cms_label, label_x, cms_y, 0.0365, status_font, 11).draw(&mut c, &s.text);
    }
    if !s.o.blind {
        let [lo, v, hi] = s.poi_fit;
        let text = format!("#hat{{{poi}}} = {}", with_errors(v, lo, hi));
        label(
            &text,
            right.x1,
            pulls.top - 0.27 * top_margin,
            0.036,
            s.font,
            31,
        )
        .draw(&mut c, &s.text);
    }
    let boxed = |label: &str, fill: Color, alpha: f64| Entry {
        option: "F".into(),
        fill: Some((fill, alpha)),
        line: Some((Color::BLACK, 1.0)),
        ..Entry::text(label)
    };
    let mut legend = Legend::new(0.02, 0.02, 0.35, 0.09);
    legend.columns = 2;
    legend.entries = vec![
        Entry {
            option: "LP".into(),
            line: Some((Color::BLACK, 2.0)),
            marker: Some((20, 0.7, Color::BLACK)),
            graph: true,
            ..Entry::text("Fit")
        },
        boxed("+1#sigma Impact", s.hi_colour, BOX_ALPHA),
        Entry {
            option: "P".into(),
            marker: Some((5, 0.8, blue)),
            ..Entry::text("Pull")
        },
        boxed("-1#sigma Impact", s.lo_colour, BOX_ALPHA),
    ];
    legend.draw(&mut c, &s.pad);
    if type_legend {
        let mut types = Legend::new(0.01, 0.94, 0.333, 0.99);
        types.columns = 2;
        types.entries = ["Gaussian", "Poisson", "AsymmetricGaussian", "Unconstrained"]
            .iter()
            .map(|k| boxed(k, colour(kind_colour(k)), 1.0))
            .collect();
        types.draw(&mut c, &s.pad);
    }
    c
}

/// A row's +1σ and -1σ impacts as the right frame shows them (relative to the POI's errors with `--relative`).
fn impacts_of(s: &Setup, r: &Row) -> (f64, f64) {
    if s.o.relative {
        (r.impact_rel_hi, r.impact_rel_lo)
    } else {
        (r.impact_hi, r.impact_lo)
    }
}

/// A frame's outline and axes: the bottom axis with its grid lines (and, with `labels`, its numbers), the top axis
/// with its ticks pointing down, and the left edge.
fn frame_axes(c: &mut Canvas, s: &Setup, f: &Frame, ndiv: i32, labels: bool) {
    if labels {
        c.rect(
            f.x0,
            f.top,
            f.x1 - f.x0,
            f.bottom - f.top,
            None,
            Some(&s.line),
        );
    }
    let divisions = axis::linear(f.xmin, f.xmax, ndiv);
    let axis = |y: f64, down: bool, labels: bool, grid_to: Option<f64>| HorizontalAxis {
        y,
        left: f.x0,
        right: f.x1,
        pad_w: WIDTH,
        pad_h: HEIGHT,
        divisions: &divisions,
        tick_size: 0.02,
        down,
        labels,
        label_size: 0.03,
        label_offset: 0.005,
        font: s.font,
        grid_to,
    };
    axis(f.bottom, false, labels, Some(f.top)).draw(c, &s.text, &s.line, &s.grid);
    axis(f.top, true, false, None).draw(c, &s.text, &s.line, &s.grid);
    c.line(f.x0, f.bottom, f.x0, f.top, &s.line);
}

/// A frame's x title: right-aligned to its right edge, centred about 31 pixels below it.
fn axis_title(c: &mut Canvas, s: &Setup, f: &Frame, title: &str) {
    label(title, f.x1, f.bottom + 31.0, 0.04, s.font, 32).draw(c, &s.text);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"POIs": [{"name": "r", "fit": [0.5, 1.0, 1.6]}],
      "params": [
        {"name": "a", "fit": [-0.8, -0.2, 0.4], "prefit": [-1, 0, 1], "type": "Gaussian", "r": [0.8, 1.0, 1.3],
         "impact_r": 0.3},
        {"name": "norm", "fit": [0.7, 1.1, 1.5], "prefit": [0, 1, 2], "type": "Unconstrained", "r": [0.9, 1.0, 1.1],
         "impact_r": 0.1},
        {"name": "b", "fit": [-1.2, 0.5, 2.2], "prefit": [-1, 0, 1], "type": "Poisson", "r": [1.05, 1.0, 0.95],
         "impact_r": 0.05}]}"#;

    #[test]
    fn pages_rows_and_legends() {
        let file = impacts::parse(SAMPLE).unwrap();
        let o = ImpactsOptions {
            per_page: 2,
            ..ImpactsOptions::default()
        };
        let figs = draw(&file, &o).unwrap();
        assert_eq!(figs.len(), 1);
        assert_eq!(figs[0].pages.len(), 2);
        let first = figs[0].pages[0].svg();
        let second = figs[0].pages[1].svg();
        // the unconstrained parameter shows its fitted value; the page with two types has the type legend
        assert!(first.contains(">Gaussian<") && first.contains(">Unconstrained<"));
        // the second page numbers its row 3
        assert!(second.contains(">3<"));
        let relative = ImpactsOptions {
            relative: true,
            ..o.clone()
        };
        assert!(draw(&file, &relative).is_ok());
        let empty = impacts::Impacts {
            params: Vec::new(),
            ..file.clone()
        };
        assert!(draw(&empty, &o).is_err());
    }

    #[test]
    fn method_colours() {
        assert_eq!(impact_colours(None), (colour(46), colour(38)));
        assert_eq!(impact_colours(Some("robust")).0, Color(0.2, 0.4, 0.8));
        assert_eq!(
            with_errors(5.134302896065165, 0.0, 21.225081113984782),
            "5^{#plus16}_{#minus5}"
        );
    }
}
