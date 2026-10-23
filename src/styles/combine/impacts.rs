// Derived from Combine (HiggsAnalysis-CombinedLimit) v10.3.1 scripts/plotImpacts.py (Apache-2.0, see LICENSE-APACHE);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! Combine's `plotImpacts.py` (v10.3.1) as CascadesCombine's `launchImpacts.sh` runs it
//! (`plotImpacts.py --sort impact -i impacts.json -o impacts`), drawn as ROOT 6.30 draws it:
//!
//! - `plot.ModTDRStyle(l=0.4, b=0.10, width=700, height=600)`: a 696x572-pixel canvas (a 20 cm wide page), margins
//!   top 0.06, bottom 0.10, left 0.4 and right 0.04 of the shorter side;
//! - pages of 30 parameters, each a row: alternating grey (colour 18) and white `TPaveText` bands across the whole
//!   canvas, the row number at the left edge (Helvetica-Bold, size 0.02);
//! - left pad (frame up to x = 0.7): the fit as (θ̂ - θ_I)/σ_I with its error bar (marker 20, size 0.7, line width
//!   2), the pull (θ̂ - θ_I)/sqrt(σ_I² - σ²) as a blue × (marker 5, size 0.8), x from -2.9 to 2.9, the parameter
//!   names as y labels coloured by type;
//! - right pad: the ±1σ impacts on the POI as boxes (colours 46 and 38 at 70% opacity) over ±1.1 x the page's
//!   largest impact;
//! - "CMS Internal", the legend, and the PDG-rounded best fit r̂ = x^{+u}_{-d} at the top right.
//!
//! The parameter order, pulls (`diffPullAsym`) and rounding are in [`crate::impacts`].

use crate::impacts::{self, Row};
use crate::render::axis::{self, pixel as pix, HorizontalAxis};
use crate::render::colors;
use crate::render::graph::{self, Look, Point};
use crate::render::legend::{Entry, Legend};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::styles::{Figure, ImpactsOptions};

/// The drawn canvas of `TCanvas(700, 600)`: 4 and 28 pixels less.
const W: f64 = 696.0;
const H: f64 = 572.0;
/// Points per pixel: ROOT's PDF page is 20 cm wide.
const PT: f64 = 566.929_133_858_267_7 / W;

/// ModTDRStyle margins as gStyle keeps them (`Float_t`).
fn margins() -> (f64, f64, f64, f64) {
    let scale_w = 600.0f64 / 700.0;
    let f = |v: f64| v as f32 as f64;
    (f(0.4 * scale_w), f(0.04 * scale_w), f(0.10), f(0.06))
}

/// TDR style's title offset of x axes: 0.5 * (1.2 * (h * b - 0.6 * title_px)) / title_px.
fn title_x_offset() -> f64 {
    let title_px = 0.05 * 600.0;
    (0.5 * (1.2 * (600.0 * 0.10 - 0.6 * title_px)) / title_px) as f32 as f64
}

fn dotted(c: &Canvas) -> Stroke {
    Stroke { color: Color::BLACK, width: c.line_unit(), dash: Some(vec![1.0 / PT, 2.0 / PT]) }
}

/// The colour index plotImpacts.py gives a parameter type.
fn type_color(kind: &str) -> i32 {
    match kind {
        "Gaussian" => 1,
        "Poisson" => 8,
        "AsymmetricGaussian" => 9,
        "Unconstrained" => 39,
        _ => 2,
    }
}

fn color(i: i32) -> Color {
    colors::root(i).unwrap_or(Color::BLACK)
}

pub(super) fn draw(file: &impacts::Impacts, o: &ImpactsOptions) -> Result<Vec<Figure>, String> {
    let poi = o.poi.clone().unwrap_or_else(|| file.pois[0].0.clone());
    let poi_fit = file.pois.iter().find(|(n, _)| *n == poi).map(|(_, f)| *f).ok_or(format!("no POI '{poi}' in the file"))?;
    let rows = impacts::rows(file, &poi, o.sort)?;
    if rows.is_empty() {
        return Err("the impacts file has no parameters".into());
    }
    if o.relative && !(poi_fit[2] - poi_fit[1] > 0.0 && poi_fit[1] - poi_fit[0] > 0.0) {
        return Err("relative impacts requested, but the uncertainty on the POI is zero".into());
    }
    let translate = |name: &str| o.translate.iter().find(|(k, _)| k == name).map_or(name.to_string(), |(_, v)| v.clone());
    let show = o.per_page.max(1);
    let n_pages = rows.len().div_ceil(show);
    let mut seen: Vec<String> = Vec::new();
    let mut pages = Vec::new();
    for page in 0..n_pages {
        let pdata = &rows[show * page..(show * (page + 1)).min(rows.len())];
        for r in pdata {
            if !seen.contains(&r.param.kind) {
                seen.push(r.param.kind.clone());
            }
        }
        pages.push(draw_page(pdata, page, show, &poi, poi_fit, o, &seen, &translate, file.method.as_deref()));
    }
    Ok(vec![Figure { name: "impacts".into(), pages }])
}

#[allow(clippy::too_many_arguments)]
fn draw_page(
    pdata: &[Row],
    page: usize,
    show: usize,
    poi: &str,
    poi_fit: [f64; 3],
    o: &ImpactsOptions,
    seen: &[String],
    translate: &dyn Fn(&str) -> String,
    method: Option<&str>,
) -> Canvas {
    let (l, r, b, t) = margins();
    let n = pdata.len();
    let nf = n as f64;
    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).round(), (H * PT).round());
    let canvas = PadRect::canvas(W, H);
    let text: Pad = canvas.text();
    let black = Stroke::solid(Color::BLACK, c.line_unit());
    let grid = dotted(&c);

    // the row bands and their numbers (TPaveText over the whole width, in the canvas)
    let h = (1.0 - t - b) / nf;
    for i in 0..n {
        let y1 = b + i as f64 * h;
        let y2 = y1 + h;
        let fill = if i % 2 == 0 { color(18) } else { Color::WHITE };
        c.root_box(0.0, canvas.y(y2), W, canvas.y(y1), fill, 1.0);
        let label = format!("{}", n - i + page * show);
        let margin = 0.005f32 as f64;
        Latex::new(&label, pix(canvas.x(margin)), pix(canvas.y(0.5 * (y1 + y2))), 0.02, 62, 12).draw(&mut c, &text);
    }

    // ---- left pad: the pulls frame
    let right0 = (1.0f64 - 0.7) as f32 as f64;
    let f0 = canvas.frame(l, right0, b, t, -2.9, 2.9, 0.0, nf);
    let unconstrained: Vec<usize> = (0..n).filter(|&p| !pdata[p].param.constrained()).map(|p| n - (p + 1)).collect();
    paint_frame_axes(&mut c, &f0, &text, &black, &grid, 506, 0.03, Some("#scale[0.7]{(#hat{#theta}-#theta_{I})/#sigma_{I} #color[4]{(#hat{#theta}-#theta_{I})/#sqrt{#sigma_{I}^{2} - #sigma^{2}}}}"), false);
    // y labels: the parameter names, coloured by type (alphanumeric axis: 2/3 of the label size, right-aligned
    // 3 label offsets left of the axis)
    let label_x = pix(f0.x0 - 3.0 * 0.007f32 as f64 * (f0.x1 - f0.x0));
    let size = 0.021f32 as f64 * 0.66666;
    for (p, row) in pdata.iter().enumerate() {
        let i = n - (p + 1);
        let label = format!("#color[{}]{{{}}}", type_color(&row.param.kind), translate(&row.param.name));
        Latex::new(&label, label_x, pix(f0.py(i as f64 + 0.5)), size, 42, 32).draw(&mut c, &text);
    }
    // unconstrained parameters: their row cleared in the pulls pad, the fitted value written in it
    for &i in &unconstrained {
        let y1 = b + i as f64 * h + 0.005;
        let y2 = b + (i + 1) as f64 * h - 0.005;
        let fill = if i % 2 == 0 { color(18) } else { Color::WHITE };
        c.root_box(canvas.x(l + 0.001), canvas.y(y2), canvas.x(0.7 - 0.001), canvas.y(y1), fill, 1.0);
    }
    for &i in &unconstrained {
        let row = &pdata[n - 1 - i];
        let fit = row.param.fit;
        let (s_nom, s_hi, s_lo) = impacts::rounded(fit[1], fit[2] - fit[1], fit[1] - fit[0]);
        let x1 = l + (1.0 - right0 - l) / 2.0;
        let y1 = b + (i as f64 + 0.5) * h;
        let s = format!("{s_nom}^{{#plus{s_hi}}}_{{#minus{s_lo}}}");
        Latex::new(&s, pix(canvas.x(x1)), pix(canvas.y(y1)), 0.02, 42, 22).draw(&mut c, &text);
    }
    // the fit and the pull
    let mut fit_points = vec![Point::default(); n];
    let mut pull_points = vec![Point { x: 0.0, y: 9999.0, ..Point::default() }; n];
    for (p, row) in pdata.iter().enumerate() {
        let i = n - (p + 1);
        if row.param.constrained() {
            fit_points[i] = Point { x: row.sc_fit, y: i as f64 + 0.7, exl: row.sc_fit_lo, exh: row.sc_fit_hi, eyl: 0.0, eyh: 0.0 };
            if row.pull_ok {
                pull_points[i] = Point { x: row.pull, y: i as f64 + 0.3, ..Point::default() };
            }
        } else {
            fit_points[i] = Point { x: 0.0, y: 9999.0, ..Point::default() };
        }
    }
    let fit_look = Look {
        marker_style: 20,
        marker_size: 0.7,
        marker_color: Color::BLACK,
        line_color: Color::BLACK,
        line_width: 2.0,
        end_error_size: 2.0,
    };
    graph::asymm_errors(&mut c, &f0, &fit_points, &fit_look);
    let pull_look = Look { marker_style: 5, marker_size: 0.8, marker_color: color(4), ..fit_look };
    graph::markers(&mut c, &f0, &pull_points, &pull_look);
    // CMS logo (DrawCMSLogo, iPosX = 0: above the frame, "Internal" a quarter of the frame width further right)
    let y_logo = 1.0 - t + 0.2 * t;
    Latex::new("CMS", pix(canvas.x(l)), pix(canvas.y(y_logo)), 0.8 * t, 62, 11).draw(&mut c, &text);
    let x_extra = l + 0.25 * (1.0 - l - right0);
    Latex::new(&o.cms_label, pix(canvas.x(x_extra)), pix(canvas.y(y_logo)), 0.76 * 0.8 * t, 52, 11).draw(&mut c, &text);

    // ---- right pad: the impacts
    let mut max_impact = pdata.iter().map(|row| {
        let (hi, lo) = hi_lo(row, o.relative);
        hi.abs().max(lo.abs())
    }).fold(0.0f64, f64::max);
    if max_impact == 0.0 {
        max_impact = 1e-6;
    }
    let f1 = canvas.frame(0.7f32 as f64, r, b, t, -max_impact * 1.1, max_impact * 1.1, 0.0, nf);
    let title = if o.relative {
        format!("#Delta#hat{{{p}}}/#sigma_{{{p}}}", p = translate(poi))
    } else {
        format!("#Delta#hat{{{}}}", translate(poi))
    };
    paint_frame_axes(&mut c, &f1, &text, &black, &grid, 505, 0.03, Some(&title), false);
    let (hi_color, lo_color) = match method {
        Some("hesse") => (color(colors::K_BLUE), color(colors::K_ORANGE - 3)),
        Some("robust") => (color(colors::K_AZURE - 5), color(colors::K_GREEN + 1)),
        _ => (color(46), color(38)),
    };
    let mut hi_points = vec![Point::default(); n];
    let mut lo_points = vec![Point::default(); n];
    for (p, row) in pdata.iter().enumerate() {
        let i = n - (p + 1);
        let (hi, lo) = hi_lo(row, o.relative);
        hi_points[i] = Point { x: 0.0, y: i as f64 + 0.5, exl: 0.0, exh: hi, eyl: 0.5, eyh: 0.5 };
        lo_points[i] = Point { x: 0.0, y: i as f64 + 0.5, exl: -lo, exh: 0.0, eyl: 0.5, eyh: 0.5 };
    }
    graph::error_boxes(&mut c, &f1, &hi_points, hi_color, 0.7);
    graph::error_boxes(&mut c, &f1, &lo_points, lo_color, 0.7);
    // RedrawAxis: the axes again (no labels, no title), over the boxes
    paint_frame_axes(&mut c, &f1, &text, &black, &grid, 505, 0.0, None, true);

    // legend (in the right pad, which spans the canvas)
    let mut legend = Legend::new(0.02, 0.02, 0.35, 0.09);
    legend.columns = 2;
    legend.entries = vec![
        Entry {
            label: "Fit".into(),
            option: "LP".into(),
            line: Some((Color::BLACK, 2.0)),
            fill: None,
            marker: Some((20, 0.7, Color::BLACK)),
            graph: true,
        },
        Entry { label: "+1#sigma Impact".into(), option: "F".into(), line: Some((Color::BLACK, 1.0)), fill: Some((hi_color, 0.7)), marker: None, graph: true },
        Entry { label: "Pull".into(), option: "P".into(), line: None, fill: None, marker: Some((5, 0.8, color(4))), graph: true },
        Entry { label: "-1#sigma Impact".into(), option: "F".into(), line: Some((Color::BLACK, 1.0)), fill: Some((lo_color, 0.7)), marker: None, graph: true },
    ];
    legend.draw(&mut c, &canvas);
    // the types legend when the file has more than one type
    if seen.len() > 1 {
        let mut types = Legend::new(0.01, 0.94, l - 0.01, 0.99);
        types.columns = 2;
        for (name, col) in [("Gaussian", 1), ("Poisson", 8), ("AsymmetricGaussian", 9), ("Unconstrained", 39)] {
            types.entries.push(Entry {
                label: name.into(),
                option: "F".into(),
                line: Some((Color::BLACK, 1.0)),
                fill: Some((color(col), 1.0)),
                marker: None,
                graph: false,
            });
        }
        types.draw(&mut c, &canvas);
    }
    // r̂ (DrawTitle, align 3: right edge of the right pad's frame)
    if !o.blind {
        let (s_nom, s_hi, s_lo) = impacts::rounded(poi_fit[1], poi_fit[2] - poi_fit[1], poi_fit[1] - poi_fit[0]);
        let s = format!("#hat{{{}}} = {s_nom}^{{#plus{s_hi}}}_{{#minus{s_lo}}}", translate(poi));
        Latex::new(&s, pix(canvas.x(1.0 - r)), pix(canvas.y(1.0 - t + 0.27 * t)), 0.6 * t, 42, 31).draw(&mut c, &text);
    }
    c
}

fn hi_lo(row: &Row, relative: bool) -> (f64, f64) {
    if relative {
        (row.impact_rel_hi, row.impact_rel_lo)
    } else {
        (row.impact_hi, row.impact_lo)
    }
}

/// A TH2's frame and axes as THistPainter paints them with TDR style: the frame box, the x axis (ticks up, grid,
/// labels of size `label_size` if non-zero, the title), the top axis (`SetTickx`), and the y axis line.
#[allow(clippy::too_many_arguments)]
fn paint_frame_axes(c: &mut Canvas, f: &Frame, text: &Pad, black: &Stroke, grid: &Stroke, ndiv: i32, label_size: f64, title: Option<&str>, redraw: bool) {
    if !redraw {
        // TFrame and THistPainter each outline the frame
        for _ in 0..2 {
            c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, None, Some(black));
        }
    }
    let d = axis::linear(f.xmin, f.xmax, ndiv);
    let bottom = HorizontalAxis {
        y: f.bottom,
        left: f.x0,
        right: f.x1,
        pad_w: W,
        pad_h: H,
        divisions: &d,
        tick_size: 0.02,
        down: false,
        labels: label_size > 0.0,
        label_size,
        label_offset: 0.005,
        font: 42,
        grid_to: Some(f.top),
    };
    bottom.draw(c, text, black, grid);
    if let Some(title) = title {
        let toffset = title_x_offset();
        let y = f.bottom + 1.6 * 0.04 * toffset * H;
        Latex::new(title, pix(f.x1), pix(y), 0.04, 42, 32).draw(c, text);
    }
    let top = HorizontalAxis { y: f.top, down: true, labels: false, grid_to: None, ..bottom };
    top.draw(c, text, black, grid);
    c.line(f.x0, f.bottom, f.x0, f.top, black);
}
