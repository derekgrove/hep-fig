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

use std::collections::HashMap;

use super::Ku;
use crate::impacts::{Impacts, Param};
use crate::render::axis::{self, pixel as pix, Side, VerticalAxis};
use crate::render::graph::{self, Look, Point};
use crate::render::pad::{clip, PadRect};
use crate::render::{Canvas, Color, Latex, Stroke};
use crate::styles::{Figure, ImpactsOptions};

/// One `NUISANCE_GROUPS` entry: name, substrings (empty: every parameter), sort by name.
const GROUPS: [(&str, &[&str], bool); 8] = [
    ("Btag", &["Btag"], false),
    ("PTISR", &["_PTISR"], false),
    ("LepCat", &["SameSign", "OSOF", "LepHemi"], false),
    ("LepID", &["IDISO", "SIP3D"], false),
    ("tnp", &["tnp"], false),
    ("scale_rateParams", &["scale_"], false),
    ("all_name", &[], true),
    ("all_impact", &[], false),
];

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

/// Python's `re.search(r'[-+]?\d*\.\d+|[-+]?\d+', s)`: the first number in `s`.
fn first_number(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let digits = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    for start in 0..b.len() {
        let mut i = start;
        if b[i] == b'+' || b[i] == b'-' {
            i += 1;
        }
        // [-+]?\d*\.\d+
        let after = digits(i);
        if after < b.len() && b[after] == b'.' {
            let end = digits(after + 1);
            if end > after + 1 {
                return s[start..end].parse().ok();
            }
        }
        // [-+]?\d+
        if after > i {
            return s[start..after].parse().ok();
        }
    }
    None
}

/// Every number in `s`, as `float_re.findall` finds them.
fn all_numbers(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let b = rest.as_bytes();
        let mut found = None;
        for start in 0..b.len() {
            let mut i = start;
            if b[i] == b'+' || b[i] == b'-' {
                i += 1;
            }
            let mut after = i;
            while after < b.len() && b[after].is_ascii_digit() {
                after += 1;
            }
            if after < b.len() && b[after] == b'.' {
                let mut end = after + 1;
                while end < b.len() && b[end].is_ascii_digit() {
                    end += 1;
                }
                if end > after + 1 {
                    found = Some((start, end));
                    break;
                }
            }
            if after > i {
                found = Some((start, after));
                break;
            }
        }
        match found {
            Some((a, e)) => {
                if let Ok(v) = rest[a..e].parse() {
                    out.push(v);
                }
                rest = &rest[e..];
            }
            None => break,
        }
    }
    out
}

/// The value farthest from 1 (the first of equals, as Python's stable sort keeps them).
fn farthest_from_one(v: &[f64]) -> Option<f64> {
    let mut best: Option<f64> = None;
    for &x in v {
        if best.is_none_or(|b| (x - 1.0).abs() > (b - 1.0).abs()) {
            best = Some(x);
        }
    }
    best
}

/// `parse_datacard_for_lnN_and_shape`: per nuisance, the representative lnN value and whether it is a shape.
pub fn parse_datacard(text: &str) -> (HashMap<String, f64>, HashMap<String, bool>) {
    let mut lnn = HashMap::new();
    let mut shape: HashMap<String, bool> = HashMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 2 {
            continue;
        }
        let name = tokens[0];
        let kind = tokens[1].to_lowercase();
        let lower = line.to_lowercase();
        let is_shape = kind.contains("shape") || lower.contains("shape");
        let prev = shape.get(name).copied().unwrap_or(false);
        shape.insert(name.to_string(), is_shape || prev);
        if kind.contains("lnn") || lower.contains("lnn") {
            let mut floats = Vec::new();
            for tok in &tokens[2..] {
                for p in tok.split('/') {
                    let p = p.trim();
                    if ["-", "0", "0.0", "1", "1.0"].contains(&p) {
                        continue;
                    }
                    if let Some(v) = first_number(p) {
                        floats.push(v);
                    }
                }
            }
            if floats.is_empty() {
                floats = all_numbers(line);
            }
            if let Some(v) = farthest_from_one(&floats) {
                lnn.insert(name.to_string(), v);
            }
        }
    }
    (lnn, shape)
}

/// `compute_plot_values`.
fn plot_value(p: &Param, lnn: &HashMap<String, f64>, shape: &HashMap<String, bool>, absolute: bool) -> Entry {
    let [low, cen, high] = p.fit;
    let err_lo = (cen - low).max(0.0);
    let err_hi = (high - cen).max(0.0);
    let kind = p.kind.to_lowercase();
    let entry = |value, err_lo, err_hi, mode| Entry { name: p.name.clone(), value, err_lo, err_hi, mode };
    if kind == "unconstrained" || kind == "rateparam" {
        return entry(cen, err_lo, err_hi, Mode::RateParam);
    }
    if shape.get(&p.name).copied().unwrap_or(false) {
        return entry(cen, err_lo, err_hi, Mode::Pull);
    }
    if absolute && kind == "gaussian" {
        if let Some(&k) = lnn.get(&p.name) {
            if k <= 0.0 {
                return entry(cen, err_lo, err_hi, Mode::Pull);
            }
            let val = k.powf(cen);
            let val_hi = k.powf(cen + err_hi);
            let val_lo = k.powf(cen - err_lo);
            return entry(val, (val - val_lo).max(0.0), (val_hi - val).max(0.0), Mode::Absolute);
        }
    }
    entry(cen, err_lo, err_hi, Mode::Pull)
}

/// `LABEL_OVERRIDES`, then `parse_nuisance_name`, then the raw name (`get_display_label`).
pub fn display_label(name: &str) -> String {
    const OVERRIDES: [(&str, &str); 12] = [
        ("scale_triboson", "#kappa_{tri-boson}"),
        ("MuR", "#kappa_{#mu_{R}}"),
        ("MuF", "#kappa_{#mu_{F}}"),
        ("PDF", "#kappa_{PDF}"),
        ("PileUp", "#kappa_{Pileup}"),
        ("Prefire", "#kappa_{Prefire}"),
        ("METtrig", "#kappa_{MET trig}"),
        ("METUncer_UnClust", "#kappa_{MET unclust.}"),
        ("JesUncer_CMS_scale_j_Total", "#kappa_{JES}"),
        ("JerUncertaintySetTotal", "#kappa_{JER}"),
        ("BtagLF", "#kappa_{b-tag}^{LF}"),
        ("BtagHF", "#kappa_{b-tag}^{HF}"),
    ];
    if let Some((_, l)) = OVERRIDES.iter().find(|(n, _)| *n == name) {
        return l.to_string();
    }
    parse_name(name).unwrap_or_else(|| name.to_string())
}

/// Python's `\w`: letters, digits, underscore (ASCII here; the names are ASCII).
fn word(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// `parse_nuisance_name`.
fn parse_name(name: &str) -> Option<String> {
    let run = |s: &str| -> Option<(String, String)> {
        // (Run\d)_
        let b = s.as_bytes();
        if s.len() >= 5 && s.starts_with("Run") && b[3].is_ascii_digit() && b[4] == b'_' {
            Some((s[..4].to_string(), s[5..].to_string()))
        } else {
            None
        }
    };
    // scale_FAKES_<Run\d>_<LF|HF><Elec|Muon>
    if let Some(rest) = name.strip_prefix("scale_FAKES_") {
        if let Some((era, tail)) = run(rest) {
            for hf in ["LF", "HF"] {
                for (flav, f) in [("Elec", "e"), ("Muon", "#mu")] {
                    if tail == format!("{hf}{flav}") {
                        return Some(format!("#theta_{{Fakes}}^{{{},{hf}{f}}}", era.replace("Run", "Run-")));
                    }
                }
            }
        }
    }
    // tnp_(el|mu)(.+)
    for (prefix, flav) in [("tnp_el", "e"), ("tnp_mu", "#mu")] {
        if let Some(desc) = name.strip_prefix(prefix) {
            if !desc.is_empty() {
                let label = match desc {
                    "ISO_over_ID" => "ISO/ID",
                    "ID_over_BLP" => "ID/BLP",
                    "BLP_over_COL" => "BLP/COL",
                    "NOT_ID_nor_ISO" => "not ID nor ISO",
                    "NOT_Prompt_ISOID" => "not Prompt ISOID",
                    "Prompt_ISOID" => "Prompt ISOID",
                    _ => return None,
                };
                return Some(format!("#kappa_{{TnP {flav}}}^{{{label}}}"));
            }
        }
    }
    // scale_(\w+)
    if let Some(bkg) = name.strip_prefix("scale_") {
        if word(bkg) {
            return Some(format!("#theta_{{{}}}", bkg.replace("diboson", "di-boson").replace("triboson", "tri-boson")));
        }
    }
    // (Run\d)_(.+)
    let (era, rest) = run(name)?;
    if rest.is_empty() {
        return None;
    }
    let era = era.replace("Run", "Run-");
    let tokens: Vec<&str> = rest.split('_').collect();
    let (category, remainder) = (tokens[0], &tokens[1..]);
    let token = |t: &str| -> String {
        match t {
            "lPTISR" => "-ISR",
            "hPTISR" => "+ISR",
            "Silver" => "Silver",
            "LFElec" => "LFe",
            "HFElec" => "HFe",
            "LFMuon" => "LF#mu",
            "HFMuon" => "HF#mu",
            "Elec" => "e",
            "Muon" => "#mu",
            other => other,
        }
        .to_string()
    };
    if (category == "IDISO" || category == "SIP3D") && !remainder.is_empty() {
        let flav_token = remainder.join("_");
        let flav = if flav_token.contains("Elec") { "e" } else { "#mu" };
        return Some(format!("#kappa_{{{category}}}^{{{era},{flav}}}"));
    }
    if category == "4L" && remainder.first() == Some(&"LepHemi") {
        return Some(format!("#kappa_{{LepHemi}}^{{{era},4L}}"));
    }
    let cat = match category {
        "Btag" => "B-tag",
        "PTISR" => "p_{T}^{ISR}",
        "OSOF" => "OSOF",
        "SameSign" => "SS",
        _ => return None,
    };
    let sub: Vec<String> = remainder.iter().map(|t| token(t)).collect();
    let sub = sub.join(",");
    Some(if cat.contains('^') {
        if sub.is_empty() {
            format!("#kappa^{{{era}}}_{{{cat}}}")
        } else {
            format!("#kappa^{{{era},{sub}}}_{{{cat}}}")
        }
    } else if sub.is_empty() {
        format!("#kappa_{{{cat}}}^{{{era}}}")
    } else {
        format!("#kappa_{{{cat}}}^{{{era},{sub}}}")
    })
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
    for (name, subs, by_name) in GROUPS.iter().filter(|g| wanted(g.0)) {
        let params: Vec<&Param> = if subs.is_empty() {
            impacts.params.iter().filter(|p| !p.name.starts_with("prop_")).collect()
        } else {
            impacts.params.iter().filter(|p| subs.iter().any(|s| p.name.contains(s))).collect()
        };
        if params.is_empty() {
            continue;
        }
        let mut entries: Vec<Entry> = params.iter().map(|p| plot_value(p, &lnn, &shape, absolute)).collect();
        if *by_name {
            entries.sort_by(|a, b| a.name.cmp(&b.name));
        } else {
            // by impact_r, largest first (the first parameter of that name, 0 without one)
            let impact = |n: &str| params.iter().find(|p| p.name == n).and_then(|p| p.impact("r")).unwrap_or(0.0);
            entries.sort_by(|a, b| impact(&b.name).total_cmp(&impact(&a.name)));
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
    // y range
    let ymin0 = entries.iter().map(|e| e.value - e.err_lo).fold(f64::INFINITY, f64::min);
    let ymax0 = entries.iter().map(|e| e.value + e.err_hi).fold(f64::NEG_INFINITY, f64::max);
    let close = (ymin0 - ymax0).abs() <= 1e-9 * ymin0.abs().max(ymax0.abs());
    let delta = if close { ymax0.abs() * 0.2 + 0.5 } else { 0.12 * if ymax0 - ymin0 != 0.0 { ymax0 - ymin0 } else { 1.0 } };
    let (ymin, ymax) = (ymin0 - delta, ymax0 + delta);
    // TH1::SetMinimum/SetMaximum keep doubles; the canvas is ww - 4 by wh - 28 pixels
    let cw = 1000.0f64.max(20.0 * nf + 600.0) - 4.0;
    let ch = 600.0f64.max(20.0 * nf + 200.0) - 28.0;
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
    let xfrac = ((nf - 10.0) / (70.0 - 10.0)).max(0.0);
    let label_size = f32v((0.065 - (0.065 - 0.01) * xfrac.powf(0.37)).max(0.015));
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
    // the raw names at the left edge when a label is shorter than its name
    if labels.iter().zip(entries).any(|(l, e)| l.chars().count() < e.name.chars().count()) {
        for (i, e) in entries.iter().enumerate() {
            let y = nf - i as f64 - 0.5;
            let v = 0.12 + 0.78 * (y / (nf + 1.0));
            Latex::new(&e.name, pix(pad.x(0.01)), pix(pad.y(v)), f32v(0.023), 42, 13).draw(&mut c, &text);
        }
    }
    // RedrawAxis: the axes again, without labels
    x_axis(&mut c, false);
    y_axis(&mut c, 0.0);
    c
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
