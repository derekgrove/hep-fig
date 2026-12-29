//! The Combine-style impacts figure (`plotImpacts.py`): pages of parameters, each a row with its fit and pull on
//! the left and its ±1σ impacts on the POI on the right, and the rounded best-fit POI at the top right.
//!
//! A page is a 20 cm wide canvas cut into horizontal bands, one per parameter, alternating grey and white. Two
//! frames share the bands: the pulls on the left (a fixed ±2.9σ range) and the impacts on the right (symmetric about
//! zero, 10% wider than the page's largest impact). The parameter order, pulls and rounding are in
//! [`crate::impacts`].

use std::collections::HashSet;

use crate::impacts::{self, Row};
use crate::plots::{Experiment, Theme};
use crate::render::axis::{linear, HorizontalAxis};
use crate::render::colors::{self, K_AZURE, K_BLUE, K_GREEN, K_ORANGE};
use crate::render::graph::{self, Look, Point};
use crate::render::legend::{Entry, Legend};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color};
use crate::styles::painter::{label, text_width, Painter};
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
    experiment: Experiment,
    poi: &'a str,
    poi_fit: [f64; 3],
    hi_colour: Color,
    lo_colour: Color,
}

impl Setup<'_> {
    fn display<'n>(&'n self, name: &'n str) -> &'n str {
        let mut names = self.o.translate.iter();
        names
            .find(|(from, _)| from == name)
            .map_or(name, |(_, to)| to.as_str())
    }

    /// A row's +1σ and -1σ impacts as the right frame shows them (relative to the POI's errors with `--relative`).
    fn impacts(&self, r: &Row) -> (f64, f64) {
        if self.o.relative {
            (r.impact_rel_hi, r.impact_rel_lo)
        } else {
            (r.impact_hi, r.impact_lo)
        }
    }
}

/// The impacts figure of one impacts file: one figure, one page per `per_page` parameters.
pub(super) fn draw(file: &impacts::Impacts, o: &ImpactsOptions) -> Result<Vec<Figure>, String> {
    if file.params.is_empty() {
        return Err("the impacts file has no parameters".into());
    }
    let first = file.pois.first().map(|(name, _)| name);
    let poi = o.poi.as_ref().or(first);
    let poi = poi.ok_or("the impacts file has no POI")?;
    let rows = impacts::rows(file, poi, o.sort)?;
    let fit = file.pois.iter().find(|(name, _)| name == poi);
    let poi_fit = fit.map(|(_, fit)| *fit).unwrap_or_default();
    if o.relative && (poi_fit[2] - poi_fit[1] == 0.0 || poi_fit[1] - poi_fit[0] == 0.0) {
        return Err("relative impacts requested, but the uncertainty on the POI is zero".into());
    }
    let (hi_colour, lo_colour) = impact_colours(file.method.as_deref());
    let setup = Setup {
        o,
        experiment: o.experiment.unwrap_or_default(),
        poi,
        poi_fit,
        hi_colour,
        lo_colour,
    };
    let per_page = o.per_page.max(1);
    let mut kinds_seen = HashSet::new();
    let pages = rows.chunks(per_page).enumerate().map(|(i, rows)| {
        kinds_seen.extend(rows.iter().map(|r| r.param.kind.as_str()));
        page(&setup, rows, i * per_page, kinds_seen.len() > 1)
    });
    Ok(vec![Figure {
        name: "impacts".into(),
        pages: pages.collect(),
    }])
}

/// The colour of the band of row `k`, counted from the bottom.
fn band(k: usize) -> Color {
    if k.is_multiple_of(2) {
        colour(18)
    } else {
        Color::WHITE
    }
}

/// One page: the rows `rows`, numbered from `first` + 1.
fn page(s: &Setup, rows: &[Row], first: usize, type_legend: bool) -> Canvas {
    let pad = PadRect::canvas(WIDTH, HEIGHT);
    let frame = |left: f64, right: f64, reach: f64| {
        let n = rows.len() as f64;
        pad.frame(
            left,
            right,
            MARGIN_BOTTOM,
            MARGIN_TOP,
            -reach,
            reach,
            0.0,
            n,
        )
    };
    let largest = |m: f64, (hi, lo): (f64, f64)| m.max(hi.abs()).max(lo.abs());
    let reach = rows.iter().map(|r| s.impacts(r)).fold(0.0, largest);
    let reach = if reach > 0.0 { 1.1 * reach } else { 1e-6 };
    let pulls = frame(MARGIN_LEFT, 1.0 - SPLIT, PULL_RANGE);
    let right = frame(SPLIT, MARGIN_RIGHT, reach);

    let mut canvas = Canvas::new(WIDTH, HEIGHT, PT_PER_PX);
    canvas.set_page(567.0, 466.0);
    let theme = Theme {
        frame_width: 1.0,
        ..Theme::for_experiment(s.experiment, None, None, None, None)
    };
    let mut p = Painter::new(canvas, pad, pulls, &theme);
    for k in (0..rows.len()).rev() {
        let (top, bottom) = (pulls.py(k as f64 + 1.0), pulls.py(k as f64));
        p.canvas.root_box(0.0, top, WIDTH, bottom, band(k), 1.0);
        let number = (first + rows.len() - k).to_string();
        let y = 0.5 * (top + bottom);
        label(&number, 0.005 * WIDTH, y, 0.02, 62, 12).draw(&mut p.canvas, &p.text);
    }
    draw_pulls(s, &mut p, rows);
    p.frame = right;
    draw_impacts(s, &mut p, rows);
    draw_header(s, &mut p, &pulls, &right);
    draw_legends(s, &mut p, type_legend);
    p.canvas
}

/// The rows from the top with their slots: slot k (0 at the bottom) is y in [k, k + 1].
fn slots(rows: &[Row]) -> impl Iterator<Item = (usize, &Row)> {
    (0..rows.len()).rev().zip(rows)
}

/// The names of the parameters and the frame with their fits and pulls.
fn draw_pulls(s: &Setup, p: &mut Painter, rows: &[Row]) {
    let f = p.frame;
    draw_axes(p, 506, true);
    let title = "#scale[0.7]{(#hat{#theta}-#theta_{I})/#sigma_{I} \
                 #color[4]{(#hat{#theta}-#theta_{I})/#sqrt{#sigma_{I}^{2} - #sigma^{2}}}}";
    draw_title(p, title);
    let name_x = f.x0 - 3.0 * 0.007 * (f.x1 - f.x0);
    let mut fits = Vec::new();
    let mut pulls = Vec::new();
    for (k, r) in slots(rows) {
        let bottom = k as f64;
        let y = f.py(bottom + 0.5);
        let (kind, name) = (kind_colour(&r.param.kind), s.display(&r.param.name));
        p.write(&format!("#color[{kind}]{{{name}}}"), name_x, y, 0.014, 32);
        if !r.param.constrained() {
            // the fitted value in place of the pull
            let (x0, x1) = (f.px(-PULL_RANGE + 0.001), f.px(PULL_RANGE - 0.001));
            let (y0, y1) = (f.py(bottom + 0.995), f.py(bottom + 0.005));
            p.canvas.root_box(x0, y0, x1, y1, band(k), 1.0);
            let [lo, v, hi] = r.param.fit;
            p.write(&with_errors(v, lo, hi), f.px(0.0), y, 0.02, 22);
            continue;
        }
        fits.push(Point {
            x: r.scaled,
            y: bottom + 0.7,
            exl: r.scaled_lo,
            exh: r.scaled_hi,
            ..Point::default()
        });
        if r.pull_ok {
            pulls.push(Point {
                x: r.pull,
                y: bottom + 0.3,
                ..Point::default()
            });
        }
    }
    // the cover boxes reach onto the frame's left edge
    p.left_line();
    let fit_look = Look {
        marker_style: 20,
        marker_size: 0.7,
        marker_color: Color::BLACK,
        line_color: Color::BLACK,
        line_width: 2.0,
        end_error_size: 2.0,
    };
    graph::asymm_errors(&mut p.canvas, &f, &fits, &fit_look);
    let pull_look = Look {
        marker_style: 5,
        marker_size: 0.8,
        marker_color: colour(4),
        ..fit_look
    };
    graph::markers(&mut p.canvas, &f, &pulls, &pull_look);
}

/// The frame with the impacts: boxes over the grid, then the ticks and grid lines again on top.
fn draw_impacts(s: &Setup, p: &mut Painter, rows: &[Row]) {
    let f = p.frame;
    draw_axes(p, 505, true);
    let poi = s.display(s.poi);
    let mut title = format!("#Delta#hat{{{poi}}}");
    if s.o.relative {
        title += &format!("/#sigma_{{{poi}}}");
    }
    draw_title(p, &title);
    let mut boxes = |side: fn((f64, f64)) -> f64, color: Color| {
        let boxes = slots(rows).map(|(k, r)| Point {
            x: 0.0,
            y: k as f64 + 0.5,
            exl: 0.0,
            exh: side(s.impacts(r)),
            eyl: 0.5,
            eyh: 0.5,
        });
        let boxes: Vec<Point> = boxes.collect();
        graph::error_boxes(&mut p.canvas, &f, &boxes, color, BOX_ALPHA);
    };
    boxes(|(hi, _)| hi, s.hi_colour);
    boxes(|(_, lo)| lo, s.lo_colour);
    draw_axes(p, 505, false);
}

/// Above the frames: the experiment with the figure's status, and the fitted POI.
fn draw_header(s: &Setup, p: &mut Painter, pulls: &Frame, right: &Frame) {
    let margin = MARGIN_TOP * HEIGHT;
    let y = pulls.top - 0.2 * margin;
    let (name, name_font, status_font) = match s.experiment {
        Experiment::Cms => ("CMS", 62, 52),
        Experiment::Atlas => ("ATLAS", 72, 42),
        Experiment::Lhcb => ("LHCb", 132, 132),
        Experiment::Alice => ("ALICE", 62, 42),
        Experiment::Dune => ("DUNE", 62, 42),
        Experiment::None => ("", 62, 42),
    };
    label(name, pulls.x0, y, 0.048, name_font, 11).draw(&mut p.canvas, &p.text);
    let after_name = if name.is_empty() {
        0.0
    } else if s.o.preset == Preset::Generic || s.experiment != Experiment::Cms {
        text_width(name, 0.048, name_font, &p.text) + 8.0
    } else {
        0.28 * (pulls.x1 - pulls.x0)
    };
    let x = pulls.x0 + after_name;
    label(&s.o.cms_label, x, y, 0.0365, status_font, 11).draw(&mut p.canvas, &p.text);
    if !s.o.blind {
        let [lo, v, hi] = s.poi_fit;
        let fitted = format!("#hat{{{}}} = {}", s.display(s.poi), with_errors(v, lo, hi));
        p.write(&fitted, right.x1, pulls.top - 0.27 * margin, 0.036, 31);
    }
}

fn draw_legends(s: &Setup, p: &mut Painter, types: bool) {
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
            marker: Some((5, 0.8, colour(4))),
            ..Entry::text("Pull")
        },
        boxed("-1#sigma Impact", s.lo_colour, BOX_ALPHA),
    ];
    legend.draw(&mut p.canvas, &p.pad);
    if types {
        let mut legend = Legend::new(0.01, 0.94, 0.333, 0.99);
        legend.columns = 2;
        legend.entries = ["Gaussian", "Poisson", "AsymmetricGaussian", "Unconstrained"]
            .map(|kind| boxed(kind, colour(kind_colour(kind)), 1.0))
            .into();
        legend.draw(&mut p.canvas, &p.pad);
    }
}

/// The outline and axes of the painter's frame: the bottom axis with its grid lines, the top axis with its ticks
/// pointing down, and the left edge; without `labels`, the axes alone and no numbers.
fn draw_axes(p: &mut Painter, ndiv: i32, labels: bool) {
    if labels {
        p.outline(None);
    }
    let f = p.frame;
    let divisions = linear(f.xmin, f.xmax, ndiv);
    let bottom = HorizontalAxis {
        tick_size: 0.02,
        labels,
        grid_to: Some(f.top),
        ..p.bottom_axis(&divisions, 0.03)
    };
    let top = HorizontalAxis {
        y: f.top,
        down: true,
        labels: false,
        grid_to: None,
        ..bottom
    };
    p.draw_bottom_axis(&bottom);
    p.draw_bottom_axis(&top);
    p.left_line();
}

/// The frame's x title: right-aligned to its right edge, centred about 31 pixels below it.
fn draw_title(p: &mut Painter, title: &str) {
    p.write(title, p.frame.x1, p.frame.bottom + 31.0, 0.04, 32);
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

    #[test]
    fn a_file_without_a_poi_is_an_error() {
        let file = impacts::Impacts {
            pois: Vec::new(),
            ..impacts::parse(SAMPLE).unwrap()
        };
        let error = draw(&file, &ImpactsOptions::default()).err();
        assert_eq!(error.unwrap(), "the impacts file has no POI");
    }
}
