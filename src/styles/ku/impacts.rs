//! CascadesCombine's custom impacts figures (60032a6): `macro/plotImpacts.py` as `macro/run_plotImpacts.py` runs it,
//! one figure per nuisance group, drawn as ROOT 6.30 draws it (default style). Reproduced with its quirks:
//!
//! - groups (`NUISANCE_GROUPS`): Btag, PTISR (`_PTISR`), LepCat (SameSign, OSOF, LepHemi), LepID (IDISO, SIP3D), tnp,
//!   scale_rateParams (`scale_`), all_name (every parameter but `prop_*`, by name), all_impact (by impact); a
//!   parameter is in a group when its name contains one of the group's strings; groups with none are not drawn;
//! - absolute mode (the default with a datacard): a Gaussian parameter with an lnN line becomes the scale factor
//!   k^θ with errors k^(θ±σ) - k^θ (negative ones set to 0), k being the value on its datacard line farthest from 1
//!   (`-`, `0`, `0.0`, `1`, `1.0` skipped; `a/b` split); `shape` lines and anything else stay pulls (θ ± σ);
//!   Unconstrained parameters are rate parameters (their fitted value); the pull mode (`--pulls`, the macro's
//!   `--no-absolute`) plots θ ± σ for all;
//! - the canvas is max(1000, 20 N + 600) x max(600, 20 N + 200) for N parameters, margins left 0.08, right 0.04,
//!   top 0.06, bottom 0.2; x bins labelled with the parameters' TLatex names (`LABEL_OVERRIDES`, then the macro's
//!   rules, else the raw name), cut to 42 characters + "..." beyond 45, drawn vertically at
//!   0.065 - 0.055 x ((N - 10) / 60)^0.37 (at least 0.015); y from min(value - error) to max(value + error) widened
//!   by 12% of the span each side (0.2 |max| + 0.5 when they coincide);
//! - points (marker 20, size 0.95) with their errors, a dashed line at 1 when any point is a scale factor and at 0
//!   when any is a pull, "CMS Preliminary" (CMS bold italic), and, when any label is shorter than its raw name, the
//!   raw names in a column at the left edge (TLatex size 0.023, aligned top-left, at 0.12 + 0.78 (N - i - 0.5)/(N + 1)).
//!
//! The parts taken from the macro are clean-room stubs. Their behaviour specification, `custom_impacts.md`, is kept
//! outside the repository because it lists the macro's label and group tables.

use std::collections::HashMap;

use super::Ku;
use crate::impacts::{Impacts, Param};
use crate::render::axis::{self, pixel as pix, Side, VerticalAxis};
use crate::render::graph::{self, Look, Point};
use crate::render::pad::{clip, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::styles::{Figure, ImpactsOptions};

/// Clean-room stub (the nuisance groups: name, substrings, sort by name): custom_impacts.md section 5.
fn groups() -> &'static [(&'static str, &'static [&'static str], bool)] {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// How a point is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// k^θ, a multiplicative factor.
    Absolute,
    /// θ itself.
    Pull,
    /// An Unconstrained parameter's fitted value.
    RateParam,
}

/// One point: name, value, low and high errors, mode.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub value: f64,
    pub err_lo: f64,
    pub err_hi: f64,
    pub mode: Mode,
}

/// Clean-room stub (the first number in a text): custom_impacts.md section 1.
fn first_number(_s: &str) -> Option<f64> {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// Clean-room stub (every number in a text): custom_impacts.md section 1.
fn all_numbers(_s: &str) -> Vec<f64> {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// Clean-room stub (lnN values and shape flags of a datacard): custom_impacts.md section 2.
pub fn parse_datacard(_text: &str) -> (HashMap<String, f64>, HashMap<String, bool>) {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// Clean-room stub (the plotted value of a parameter): custom_impacts.md section 3.
fn plot_value(_p: &Param, _lnn: &HashMap<String, f64>, _shape: &HashMap<String, bool>, _absolute: bool) -> Entry {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// Clean-room stub (the display label of a parameter): custom_impacts.md section 4.
pub fn display_label(_name: &str) -> String {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// `shorten_label(s, 45)`.
fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max - 3).collect::<String>())
    }
}

/// Whether TLatex accepts a label (`CheckLatexSyntax`: balanced braces); ROOT draws nothing for one it rejects.
fn latex_ok(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

pub(super) fn draw(_ku: &Ku, impacts: &Impacts, o: &ImpactsOptions) -> Result<Vec<Figure>, String> {
    // absolute mode needs the datacard; without one run_plotImpacts.py falls back to --no-absolute
    let absolute = !o.pulls && o.datacard.is_some();
    let (lnn, shape) = match (&o.datacard, absolute) {
        (Some(card), true) => {
            let text = std::fs::read_to_string(card).map_err(|e| format!("{}: {e}", card.display()))?;
            parse_datacard(&text)
        }
        _ => (HashMap::new(), HashMap::new()),
    };
    let wanted = |g: &str| o.groups.is_empty() || o.groups.iter().any(|w| crate::groups::wildcard(w, g));
    let mut figures = Vec::new();
    for (name, subs, by_name) in groups().iter().filter(|g| wanted(g.0)) {
        let entries = group_entries(impacts, subs, *by_name, &lnn, &shape, absolute);
        if entries.is_empty() {
            continue;
        }
        figures.push(Figure { name: (*name).into(), pages: vec![draw_group(&entries)] });
    }
    if figures.is_empty() {
        return Err("no nuisance group has parameters in this file".into());
    }
    Ok(figures)
}

/// The figure of one group (`draw_impacts_graph`).
fn draw_group(entries: &[Entry]) -> Canvas {
    let n = entries.len();
    let nf = n as f64;
    let (ymin, ymax) = y_range(entries);
    // TH1::SetMinimum/SetMaximum keep doubles; the canvas is ww - 4 by wh - 28 pixels
    let (ww, wh) = canvas_request(n);
    let cw = ww - 4.0;
    let ch = wh - 28.0;
    let pt = 566.929_133_858_267_7 / cw;
    let mut c = Canvas::new(cw, ch, pt);
    c.set_page((cw * pt).round(), (ch * pt).round());
    let pad = PadRect::canvas(cw, ch);
    let text = pad.text();
    let f32v = |v: f64| v as f32 as f64;
    let f = pad.frame(f32v(0.08), f32v(0.04), f32v(0.2), f32v(0.06), 0.5, nf + 0.5, ymin, ymax);
    let unit = c.line_unit();
    let black = Stroke::solid(Color::BLACK, unit);

    // frame: filled white and outlined
    c.root_box(f.x0, f.top, f.x1, f.bottom, Color::WHITE, 1.0);
    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, None, Some(&black));
    // the empty histogram ("HIST"): its zero contents as a line, kept inside the frame
    let y0 = f.py(0.0f64.clamp(ymin, ymax));
    let mut hist = vec![(f.x0, y0)];
    for i in 1..=n {
        let x = f.px(i as f64 + 0.5);
        hist.extend([(x, y0), (x, y0)]);
    }
    hist.pop();
    c.polyline(&hist, &Stroke::solid(Color(0.0, 0.0, 0.6), unit));

    // x axis: the vertical bin labels, then a tick at every bin edge
    let labels: Vec<String> = entries.iter().map(|e| shorten(&display_label(&e.name), 45)).collect();
    let label_size = f32v(x_label_size(n));
    let x_axis = |c: &mut Canvas, with_labels: bool| {
        c.line(f.x0, f.bottom, f.x1, f.bottom, &black);
        if with_labels {
            let y = pix(f.bottom + 3.0 * f32v(0.005) * (f.bottom - f.top));
            for (i, l) in labels.iter().enumerate() {
                if latex_ok(l) {
                    Latex::new(l, pix(f.px(i as f64 + 1.0)), y, label_size * 0.66666, 42, 32).angle(90.0).draw(c, &text);
                }
            }
        }
        let tick = f32v(0.03) * (f.x1 - f.x0) / cw * ch;
        for t in axis::label_ticks(n) {
            let x = f.x0 + t.at * (f.x1 - f.x0);
            c.line(x, f.bottom - tick * 0.5f64.powi(t.rank as i32), x, f.bottom, &black);
        }
    };
    x_axis(&mut c, true);
    // y axis
    let ydiv = axis::linear(ymin, ymax, 405);
    let y_axis = |c: &mut Canvas, label_size: f64| {
        VerticalAxis {
            x: f.x0,
            bottom: f.bottom,
            top: f.top,
            canvas: (cw, ch),
            side: Side::Left,
            divisions: &ydiv,
            log: false,
            tick_size: f32v(0.03),
            label_size,
            label_offset: f32v(0.005),
            font: 42,
            grid_to: None,
        }
        .draw(c, &text, &black, &black);
    };
    y_axis(&mut c, f32v(0.03));
    let any_absolute = entries.iter().any(|e| e.mode != Mode::Pull);
    let any_pull = entries.iter().any(|e| e.mode == Mode::Pull);
    let ytitle = match (any_absolute, any_pull) {
        (true, false) => "post-fit scale factor #pm uncertainty",
        (false, true) => "post-fit pull (#theta) #pm uncertainty",
        _ => "value (mix of pulls and absolute scale factors)",
    };
    let title_x = f.x0 - 1.6 * f32v(0.037) * f32v(0.92) * cw;
    Latex::new(ytitle, pix(title_x), pix(0.5 * (f.top + f.bottom)), f32v(0.037), 42, 22).angle(90.0).draw(&mut c, &text);

    // the points
    let points: Vec<Point> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| Point { x: (i + 1) as f64, y: e.value, exl: 0.0, exh: 0.0, eyl: e.err_lo, eyh: e.err_hi })
        .collect();
    let look = Look {
        marker_style: 20,
        marker_size: f32v(0.95),
        marker_color: Color::BLACK,
        line_color: Color::BLACK,
        line_width: 1.0,
        end_error_size: 2.0,
    };
    graph::asymm_errors(&mut c, &f, &points, &look);
    // reference lines (TLine, style 7: 5 pt dashes), clipped to the pad
    let dashed = Stroke { color: Color::BLACK, width: unit, dash: Some(vec![5.0 / pt, 5.0 / pt]) };
    let (pad_ymin, pad_ymax) = (ymin - f32v(0.2) * (ymax - ymin) / (1.0 - f32v(0.2) - f32v(0.06)), ymax + f32v(0.06) * (ymax - ymin) / (1.0 - f32v(0.2) - f32v(0.06)));
    let (pad_xmin, pad_xmax) = (0.5 - f32v(0.08) * nf / (1.0 - f32v(0.08) - f32v(0.04)), nf + 0.5 + f32v(0.04) * nf / (1.0 - f32v(0.08) - f32v(0.04)));
    let reference = |c: &mut Canvas, y: f64| {
        if let Some((a, b)) = clip((0.5, y), (nf + 0.5, y), (pad_xmin, pad_ymin, pad_xmax, pad_ymax)) {
            c.line(f.px(a.0), f.py(a.1), f.px(b.0), f.py(b.1), &dashed);
        }
    };
    if any_pull {
        reference(&mut c, 0.0);
    }
    if any_absolute {
        reference(&mut c, 1.0);
    }
    Latex::new("#bf{#it{CMS}} Preliminary", pix(pad.x(0.07)), pix(pad.y(0.96)), f32v(0.036), 42, 11).draw(&mut c, &text);
    draw_name_column(&mut c, &pad, &text, entries, &labels);
    // RedrawAxis: the axes again, without labels
    x_axis(&mut c, false);
    y_axis(&mut c, 0.0);
    c
}

/// Clean-room stub (the points of one group, in drawing order): custom_impacts.md sections 3 and 5.
#[allow(clippy::too_many_arguments)]
fn group_entries(
    _impacts: &Impacts,
    _substrings: &[&str],
    _by_name: bool,
    _lnn: &HashMap<String, f64>,
    _shape: &HashMap<String, bool>,
    _absolute: bool,
) -> Vec<Entry> {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// Clean-room stub (the y range of a group figure): custom_impacts.md section 6.
fn y_range(_entries: &[Entry]) -> (f64, f64) {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// Clean-room stub (the TCanvas size requested for n points): custom_impacts.md section 6.
fn canvas_request(_n: usize) -> (f64, f64) {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// Clean-room stub (the x label size for n points): custom_impacts.md section 6.
fn x_label_size(_n: usize) -> f64 {
    todo!("clean-room rewrite: custom_impacts.md")
}

/// Clean-room stub (the raw names at the left edge): custom_impacts.md section 6.
fn draw_name_column(_c: &mut Canvas, _pad: &PadRect, _text: &Pad, _entries: &[Entry], _labels: &[String]) {
    todo!("clean-room rewrite: custom_impacts.md")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datacard_lnn_values() {
        let card = "\
# comment
imax 1
bin b1 b2
MuR lnN 1.05 - 0.95/1.10 12.0413
JES lnN - - 1 1.0
Btag shape 1 -
scale_x rateParam b1 p 1 [0,5]
";
        let (lnn, shape) = parse_datacard(card);
        assert_eq!(lnn.get("MuR"), Some(&12.0413));
        // every value skipped: the numbers anywhere on the line, the first farthest from 1 ("1" before "1.0")
        assert_eq!(lnn.get("JES"), Some(&1.0));
        assert_eq!(shape.get("Btag"), Some(&true));
        assert_eq!(shape.get("MuR"), Some(&false));
        assert!(!lnn.contains_key("Btag"));
    }

    #[test]
    fn numbers_like_python_re() {
        assert_eq!(first_number("0.95"), Some(0.95));
        assert_eq!(first_number("x-.5y"), Some(-0.5));
        assert_eq!(first_number("abc"), None);
        assert_eq!(all_numbers("[0,5] 1.5e3"), vec![0.0, 5.0, 1.5, 3.0]);
    }

    #[test]
    fn labels_like_the_macro() {
        assert_eq!(display_label("scale_FAKES_Run2_HFMuon"), "#theta_{Fakes}^{Run-2,HF#mu}");
        assert_eq!(display_label("Run2_PTISR_2L_1J"), "#kappa^{Run-2,2L,1J}_{p_{T}^{ISR}}");
        assert_eq!(display_label("Run2_Btag_2L_1J_PTISR"), "#kappa_{B-tag}^{Run-2,2L,1J,PTISR}");
        assert_eq!(display_label("tnp_muNOT_Prompt_ISOID"), "#kappa_{TnP #mu}^{not Prompt ISOID}");
        assert_eq!(display_label("Run2_IDISO_Muon"), "#kappa_{IDISO}^{Run-2,#mu}");
        assert_eq!(display_label("Run2_4L_LepHemi"), "#kappa_{LepHemi}^{Run-2,4L}");
        assert_eq!(display_label("scale_diboson"), "#theta_{di-boson}");
        assert_eq!(display_label("scale_triboson"), "#kappa_{tri-boson}");
        assert_eq!(display_label("tnp_elSomething"), "tnp_elSomething");
        assert_eq!(display_label("weird"), "weird");
        assert_eq!(shorten(&"x".repeat(50), 45), format!("{}...", "x".repeat(42)));
    }

    #[test]
    fn absolute_values() {
        let p = Param {
            name: "MuR".into(),
            fit: [1.4, 2.4, 3.0],
            prefit: [-1.0, 0.0, 1.0],
            kind: "Gaussian".into(),
            groups: vec![],
            poi: vec![],
            impact: vec![],
        };
        let lnn: HashMap<String, f64> = [("MuR".to_string(), 2.0)].into();
        let e = plot_value(&p, &lnn, &HashMap::new(), true);
        assert_eq!(e.mode, Mode::Absolute);
        assert!((e.value - 2f64.powf(2.4)).abs() < 1e-12);
        assert!((e.err_hi - (2f64.powf(3.0) - 2f64.powf(2.4))).abs() < 1e-12);
        let e = plot_value(&p, &lnn, &HashMap::new(), false);
        assert_eq!(e.mode, Mode::Pull);
        assert!((e.err_lo - 1.0).abs() < 1e-12);
    }
}
