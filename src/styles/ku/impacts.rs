//! Custom grouped nuisance impacts / scale-factor figures: one figure per nuisance group, drawn in ROOT's classic
//! single-pad style.
//!
//! - Groups: a parameter belongs to a group when its name contains one of the group's strings; the two catch-all
//!   groups take every parameter except `prop_*`, one ordered by name and one by impact; empty groups are skipped.
//! - Plotted values: with a datacard (and without `--pulls`) a Gaussian parameter that has an lnN line is shown as
//!   the scale factor k^θ with errors k^(θ±σ) - k^θ (negatives set to 0), k being the entry of its line farthest
//!   from 1. Unconstrained parameters (rate parameters) always show their fitted value, everything else θ ± σ.
//! - Layout: the canvas is max(1000, 20 N + 600) by max(600, 20 N + 200) for N parameters, with margins 0.08 left,
//!   0.04 right, 0.06 top and 0.2 bottom. The x bins carry the parameters' display labels, cut beyond 45
//!   characters and drawn vertically, at a size that shrinks with N. The y range is the span of the error bars
//!   widened on both sides.
//! - Marks: the points with their error bars, a dashed reference line at 1 when some point is a scale factor and at
//!   0 when some point is a pull, the CMS label, and a column with the raw names at the left edge when some label
//!   is shorter than its name.
//!
//! The datacard reading, plotted values, labels, groups and layout numbers are written clean-room from a behaviour
//! specification, `custom_impacts.md` (section numbers below refer to it), which is kept outside the repository
//! because it lists the script's label and group tables. Those tables are output data: [`GROUPS`], [`NAMED`],
//! [`TNP_STEPS`], [`SUB_TOKENS`] and [`CATEGORIES`].

use std::collections::HashMap;

use crate::impacts::{Impacts, Param};
use crate::render::axis::{linear, VerticalAxis};
use crate::render::graph::{self, Look, Point};
use crate::render::pad::PadRect;
use crate::render::{Canvas, Color, Stroke};
use crate::styles::painter::{
    drawable, f32v, label, theme, Painter, BIN_LABEL, PAGE_WIDTH, VERTICAL,
};
use crate::styles::{read, Figure, ImpactsOptions, Preset};

/// The nuisance groups, one figure each in this order: name, the substrings that select a parameter (none: every
/// parameter but `prop_*`), and whether the points go by name (otherwise by impact on r).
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

/// What the y of a point stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// k^θ, a multiplicative factor.
    Factor,
    /// θ itself.
    Theta,
    /// The fitted value of a free (Unconstrained) parameter.
    AsFitted,
}

/// One plotted parameter: its name, where it sits, how far its error bar reaches below and above, and what it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Plotted {
    pub name: String,
    pub y: f64,
    pub below: f64,
    pub above: f64,
    pub reading: Reading,
}

/// The number that starts at byte `at` of `s`, as its length: an optional sign, then digits, a point and digits,
/// or else digits alone.
fn number_at(s: &[u8], at: usize) -> Option<usize> {
    let digits = |from: usize| {
        s[from.min(s.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let start = at + usize::from(matches!(s.get(at), Some(b'+' | b'-')));
    let whole = digits(start);
    if s.get(start + whole) == Some(&b'.') {
        let fraction = digits(start + whole + 1);
        if fraction > 0 {
            return Some(start + whole + 1 + fraction - at);
        }
    }
    (whole > 0).then_some(start + whole - at)
}

/// The numbers of a text, left to right without overlap (`custom_impacts.md` section 1); no exponents.
fn numbers(s: &str) -> impl Iterator<Item = f64> + '_ {
    let b = s.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < b.len() {
            if let Some(len) = number_at(b, at) {
                let text = &s[at..at + len];
                at += len;
                return Some(text.parse().unwrap_or(0.0));
            }
            at += 1;
        }
        None
    })
}

/// The first number in a text.
fn first_number(s: &str) -> Option<f64> {
    numbers(s).next()
}

/// Every number in a text.
fn all_numbers(s: &str) -> Vec<f64> {
    numbers(s).collect()
}

/// The value farthest from 1 (the earliest on a tie).
fn farthest_from_one(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    values.into_iter().fold(None, |best, v| match best {
        Some(b) if (v - 1.0).abs() <= (b - 1.0f64).abs() => Some(b),
        _ => Some(v),
    })
}

/// The lnN values and shape flags of a datacard (`custom_impacts.md` section 2), by the first word of each line.
pub fn parse_datacard(text: &str) -> (HashMap<String, f64>, HashMap<String, bool>) {
    let (mut lnn, mut shape) = (HashMap::new(), HashMap::new());
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let [name, kind, rest @ ..] = &words[..] else {
            continue;
        };
        let (kind, lower) = (kind.to_lowercase(), line.to_lowercase());
        let flag = shape.entry(name.to_string()).or_insert(false);
        *flag |= kind.contains("shape") || lower.contains("shape");
        if !(kind.contains("lnn") || lower.contains("lnn")) {
            continue;
        }
        let pieces = rest.iter().flat_map(|w| w.split('/')).map(str::trim);
        let mut candidates: Vec<f64> = pieces
            .filter(|p| !matches!(*p, "-" | "0" | "0.0" | "1" | "1.0"))
            .filter_map(first_number)
            .collect();
        if candidates.is_empty() {
            candidates = all_numbers(line);
        }
        if let Some(v) = farthest_from_one(candidates) {
            lnn.insert(name.to_string(), v);
        }
    }
    (lnn, shape)
}

/// The plotted value of a parameter (`custom_impacts.md` section 3): rate parameters and shape or non-Gaussian
/// parameters as fitted; in absolute mode a Gaussian parameter with lnN value k > 0 as k^θ.
fn plot_value(
    p: &Param,
    lnn: &HashMap<String, f64>,
    shape: &HashMap<String, bool>,
    absolute: bool,
) -> Plotted {
    let [lo, best, hi] = p.fit;
    let (below, above) = ((best - lo).max(0.0), (hi - best).max(0.0));
    let kind = p.kind.to_lowercase();
    let make = |y, down, up, reading| Plotted {
        name: p.name.clone(),
        y,
        below: down,
        above: up,
        reading,
    };
    if kind == "unconstrained" || kind == "rateparam" {
        return make(best, below, above, Reading::AsFitted);
    }
    let k = lnn
        .get(&p.name)
        .copied()
        .filter(|_| absolute && kind == "gaussian");
    match k {
        Some(k) if k > 0.0 && shape.get(&p.name) != Some(&true) => {
            let v = k.powf(best);
            make(
                v,
                (v - k.powf(best - below)).max(0.0),
                (k.powf(best + above) - v).max(0.0),
                Reading::Factor,
            )
        }
        _ => make(best, below, above, Reading::Theta),
    }
}

/// Labels of parameters known by name.
const NAMED: [(&str, &str); 12] = [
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

/// Tag-and-probe steps: what follows `tnp_el` / `tnp_mu`, and how it is written.
const TNP_STEPS: [(&str, &str); 6] = [
    ("ISO_over_ID", "ISO/ID"),
    ("ID_over_BLP", "ID/BLP"),
    ("BLP_over_COL", "BLP/COL"),
    ("NOT_ID_nor_ISO", "not ID nor ISO"),
    ("NOT_Prompt_ISOID", "not Prompt ISOID"),
    ("Prompt_ISOID", "Prompt ISOID"),
];

/// Sub-tokens of the per-era kappas and how they are written.
const SUB_TOKENS: [(&str, &str); 9] = [
    ("lPTISR", "-ISR"),
    ("hPTISR", "+ISR"),
    ("Silver", "Silver"),
    ("LFElec", "LFe"),
    ("HFElec", "HFe"),
    ("LFMuon", "LF#mu"),
    ("HFMuon", "HF#mu"),
    ("Elec", "e"),
    ("Muon", "#mu"),
];

/// Per-era kappa categories and their labels.
const CATEGORIES: [(&str, &str); 4] = [
    ("Btag", "B-tag"),
    ("PTISR", "p_{T}^{ISR}"),
    ("OSOF", "OSOF"),
    ("SameSign", "SS"),
];

fn lookup<'t>(table: &[(&str, &'t str)], key: &str) -> Option<&'t str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// `Run<d>_` at the start of `s`: the digit and what follows.
fn era(s: &str) -> Option<(char, &str)> {
    let rest = s.strip_prefix("Run")?;
    let d = rest.chars().next().filter(char::is_ascii_digit)?;
    Some((d, rest[1..].strip_prefix('_')?))
}

/// The label of a fakes scale (`scale_FAKES_Run<d>_<LF|HF><Elec|Muon>`).
fn fakes_label(name: &str) -> Option<String> {
    let (d, source) = era(name.strip_prefix("scale_FAKES_")?)?;
    let (kind, lepton) = (source.get(..2)?, source.get(2..)?);
    if !matches!(kind, "LF" | "HF") {
        return None;
    }
    let lepton = match lepton {
        "Elec" => "e",
        "Muon" => "#mu",
        _ => return None,
    };
    Some(format!("#theta_{{Fakes}}^{{Run-{d},{kind}{lepton}}}"))
}

/// The label of a per-era kappa `Run<d>_<category>[_<sub-token>...]`, the raw name when the category is unknown.
fn era_label(name: &str, d: char, rest: &str) -> String {
    let mut parts = rest.split('_');
    let category = parts.next().unwrap_or_default();
    let subs: Vec<&str> = parts.collect();
    if matches!(category, "IDISO" | "SIP3D") && !subs.is_empty() {
        let lepton = if subs.iter().any(|t| t.contains("Elec")) {
            "e"
        } else {
            "#mu"
        };
        return format!("#kappa_{{{category}}}^{{Run-{d},{lepton}}}");
    }
    if category == "4L" && subs.first() == Some(&"LepHemi") {
        return format!("#kappa_{{LepHemi}}^{{Run-{d},4L}}");
    }
    let Some(label) = lookup(&CATEGORIES, category) else {
        return name.to_string();
    };
    let written: Vec<&str> = subs
        .iter()
        .map(|t| lookup(&SUB_TOKENS, t).unwrap_or(t))
        .collect();
    let mut upper = format!("Run-{d}");
    if !written.join(",").is_empty() {
        upper = format!("{upper},{}", written.join(","));
    }
    // PTISR (spec custom_impacts.md 4.2): superscript first, then the subscript; every other category the reverse
    if category == "PTISR" {
        format!("#kappa^{{{upper}}}_{{{label}}}")
    } else {
        format!("#kappa_{{{label}}}^{{{upper}}}")
    }
}

/// The display label of a parameter (`custom_impacts.md` section 4), the raw name when no rule applies.
pub fn display_label(name: &str) -> String {
    if let Some(label) = lookup(&NAMED, name) {
        return label.to_string();
    }
    if let Some(label) = fakes_label(name) {
        return label;
    }
    for (prefix, lepton) in [("tnp_el", "e"), ("tnp_mu", "#mu")] {
        if let Some(step) = name.strip_prefix(prefix).filter(|s| !s.is_empty()) {
            return lookup(&TNP_STEPS, step).map_or_else(
                || name.to_string(),
                |d| format!("#kappa_{{TnP {lepton}}}^{{{d}}}"),
            );
        }
    }
    if let Some(rest) = name.strip_prefix("scale_") {
        if !rest.is_empty() && rest.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return format!(
                "#theta_{{{}}}",
                rest.replace("diboson", "di-boson")
                    .replace("triboson", "tri-boson")
            );
        }
    }
    match era(name) {
        Some((d, rest)) if !rest.is_empty() => era_label(name, d, rest),
        _ => name.to_string(),
    }
}

/// `s` itself when it has at most `max` characters, else its first `max - 3` characters followed by `...`.
fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max - 3).collect::<String>())
    }
}

/// Whether TLatex accepts a label (`CheckLatexSyntax`: balanced braces); ROOT draws nothing for one it rejects.
fn latex_ok(s: &str) -> bool {
    let depth = s.chars().try_fold(0u32, |depth, c| match c {
        '{' => Some(depth + 1),
        '}' => depth.checked_sub(1),
        _ => Some(depth),
    });
    depth == Some(0)
}

pub(super) fn draw(impacts: &Impacts, o: &ImpactsOptions) -> Result<Vec<Figure>, String> {
    // scale factors need the datacard's lnN values; without a datacard every Gaussian parameter is a pull
    let absolute = !o.pulls && o.datacard.is_some();
    let (lnn, shape) = match &o.datacard {
        Some(card) if absolute => read(card, |text| Ok(parse_datacard(text)))?,
        _ => Default::default(),
    };
    let wanted =
        |g: &str| o.groups.is_empty() || o.groups.iter().any(|w| crate::groups::wildcard(w, g));
    let mut figures = Vec::new();
    for (name, subs, by_name) in GROUPS.iter().filter(|g| wanted(g.0)) {
        let entries = group_entries(impacts, subs, *by_name, &lnn, &shape, absolute);
        if entries.is_empty() {
            continue;
        }
        figures.push(Figure {
            name: (*name).into(),
            pages: vec![draw_group(&entries, o)],
        });
    }
    if figures.is_empty() {
        return Err("no nuisance group has parameters in this file".into());
    }
    Ok(figures)
}

/// The figure of one group.
fn draw_group(entries: &[Plotted], options: &ImpactsOptions) -> Canvas {
    let n = entries.len();
    let (ymin, ymax) = y_range(entries);
    // the canvas is 4 x 28 pixels smaller than the window
    let (ww, wh) = canvas_request(n);
    let (cw, ch) = (ww - 4.0, wh - 28.0);
    let pt = PAGE_WIDTH / cw;
    let mut canvas = Canvas::new(cw, ch, pt);
    canvas.set_page((cw * pt).round(), (ch * pt).round());
    let pad = PadRect::canvas(cw, ch);
    let [left, right, bottom, top] = [0.08, 0.04, 0.2, 0.06].map(f32v);
    let f = pad.frame(left, right, bottom, top, 0.5, n as f64 + 0.5, ymin, ymax);
    let mut p = Painter::new(canvas, pad, f, &theme(Preset::Ku, None));
    p.frame_box();
    // the empty histogram ("HIST"): its zero contents as a line, kept inside the frame
    p.empty_histogram(n, f.py(0.0f64.clamp(ymin, ymax)));

    let labels: Vec<String> = entries
        .iter()
        .map(|e| shorten(&display_label(&e.name), 45))
        .collect();
    let accepted = labels
        .iter()
        .map(|l| if latex_ok(l) { l.as_str() } else { "" });
    p.bottom_line();
    p.bin_labels(
        &accepted.collect::<Vec<_>>(),
        f32v(x_label_size(n)) * BIN_LABEL,
        VERTICAL,
    );
    p.bin_ticks(n, f32v(0.03), false);
    let ydiv = linear(ymin, ymax, 405);
    let y_axis = |p: &mut Painter, label_size: f64| {
        p.draw_left_axis(&VerticalAxis {
            tick_size: f32v(0.03),
            label_offset: f32v(0.005),
            ..p.left_axis(&ydiv, label_size)
        });
    };
    y_axis(&mut p, f32v(0.03));
    // entries is never empty here, so pulls == 0 and pulls == n exclude each other
    let pulls = entries
        .iter()
        .filter(|e| e.reading == Reading::Theta)
        .count();
    let title = if pulls == 0 {
        "post-fit scale factor #pm uncertainty"
    } else if pulls == n {
        "post-fit pull (#theta) #pm uncertainty"
    } else {
        "value (mix of pulls and absolute scale factors)"
    };
    p.y_title(title, f32v(0.037), f32v(0.92));

    let points: Vec<Point> = (1..)
        .zip(entries)
        .map(|(i, e)| Point {
            x: i as f64,
            y: e.y,
            exl: 0.0,
            exh: 0.0,
            eyl: e.below,
            eyh: e.above,
        })
        .collect();
    let look = Look {
        marker_style: 20,
        marker_size: f32v(0.95),
        marker_color: Color::BLACK,
        line_color: Color::BLACK,
        line_width: 1.0,
        end_error_size: 2.0,
    };
    graph::asymm_errors(&mut p.canvas, &f, &points, &look);
    // reference lines (TLine, style 7: 5 pt dashes), where the pad shows them
    let dashes = Stroke::dashed(Color::BLACK, p.canvas.line_unit(), vec![5.0 / pt; 2]);
    for (y, wanted) in [(0.0, pulls > 0), (1.0, pulls < n)] {
        let row = f.py(y);
        if wanted && (0.0..=ch).contains(&row) {
            p.canvas.line(f.x0, row, f.x1, row, &dashes);
        }
    }
    let (stamp, font) = match options.experiment {
        Some(experiment) => (
            experiment.format_stamp(&options.cms_label),
            theme(Preset::Generic, Some(experiment)).font,
        ),
        None => ("#bf{#it{CMS}} Preliminary".into(), p.font),
    };
    label(&stamp, pad.x(0.07), pad.y(0.96), f32v(0.036), font, 11).draw(&mut p.canvas, &p.text);

    // the raw names in a column at the left edge, when some label is shorter than its name
    let length = |s: &str| s.chars().count();
    let mut shown = entries.iter().zip(&labels);
    if shown.any(|(e, l)| length(l) < length(&e.name)) {
        for (i, e) in entries.iter().enumerate() {
            let y = 0.12 + 0.78 * (n as f64 - i as f64 - 0.5) / (n as f64 + 1.0);
            p.write(&e.name, pad.x(0.01), pad.y(y), f32v(0.023), 13);
        }
    }
    // RedrawAxis: the axes again, without labels
    p.bottom_line();
    p.bin_ticks(n, f32v(0.03), false);
    y_axis(&mut p, 0.0);
    p.canvas
}

/// The points of one group in drawing order (`custom_impacts.md` sections 3 and 5): the parameters whose name
/// contains one of `substrings` (none: every parameter but `prop_*`), by name or by decreasing impact on r.
fn group_entries(
    impacts: &Impacts,
    substrings: &[&str],
    by_name: bool,
    lnn: &HashMap<String, f64>,
    shape: &HashMap<String, bool>,
    absolute: bool,
) -> Vec<Plotted> {
    let mut chosen: Vec<&Param> = impacts
        .params
        .iter()
        .filter(|p| match substrings {
            [] => !p.name.starts_with("prop_"),
            _ => substrings.iter().any(|s| p.name.contains(s)),
        })
        .collect();
    if by_name {
        chosen.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    } else {
        // a name's impact is the first chosen parameter's of that name
        let mut impact: HashMap<&str, f64> = HashMap::new();
        for p in &chosen {
            impact
                .entry(p.name.as_str())
                .or_insert_with(|| p.impact("r").unwrap_or(0.0));
        }
        chosen.sort_by(|a, b| impact[b.name.as_str()].total_cmp(&impact[a.name.as_str()]));
    }
    chosen
        .into_iter()
        .map(|p| plot_value(p, lnn, shape, absolute))
        .collect()
}

/// The y range of a group figure (`custom_impacts.md` section 6): the points with their errors, widened by 12% of
/// the span each side, or by 0.2 |top| + 0.5 when the span is nil. Ends no axis can show do not count.
fn y_range(entries: &[Plotted]) -> (f64, f64) {
    let ends = entries.iter().flat_map(|e| [e.y - e.below, e.y + e.above]);
    let ends = ends.filter(|&v| drawable(v));
    let (lo, hi) = ends
        .map(|v| (v, v))
        .reduce(|(lo, hi), (v, _)| (lo.min(v), hi.max(v)))
        .unwrap_or_default();
    let margin = if (lo - hi).abs() <= 1e-9 * lo.abs().max(hi.abs()) {
        0.2 * hi.abs() + 0.5
    } else {
        0.12 * (hi - lo)
    };
    (lo - margin, hi + margin)
}

/// The TCanvas size requested for `n` points.
fn canvas_request(n: usize) -> (f64, f64) {
    let n = n as f64;
    (
        (20.0 * n + 600.0).max(1000.0),
        (20.0 * n + 200.0).max(600.0),
    )
}

/// The x label size for `n` points: 0.065 up to 10, then shrinking, never below 0.015.
fn x_label_size(n: usize) -> f64 {
    if n <= 10 {
        return 0.065;
    }
    (0.065 - 0.055 * ((n as f64 - 10.0) / 60.0).powf(0.37)).max(0.015)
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
        assert_eq!(
            display_label("scale_FAKES_Run2_HFMuon"),
            "#theta_{Fakes}^{Run-2,HF#mu}"
        );
        assert_eq!(
            display_label("Run2_PTISR_2L_1J"),
            "#kappa^{Run-2,2L,1J}_{p_{T}^{ISR}}"
        );
        assert_eq!(
            display_label("Run2_Btag_2L_1J_PTISR"),
            "#kappa_{B-tag}^{Run-2,2L,1J,PTISR}"
        );
        assert_eq!(
            display_label("tnp_muNOT_Prompt_ISOID"),
            "#kappa_{TnP #mu}^{not Prompt ISOID}"
        );
        assert_eq!(
            display_label("Run2_IDISO_Muon"),
            "#kappa_{IDISO}^{Run-2,#mu}"
        );
        assert_eq!(
            display_label("Run2_4L_LepHemi"),
            "#kappa_{LepHemi}^{Run-2,4L}"
        );
        assert_eq!(display_label("scale_diboson"), "#theta_{di-boson}");
        assert_eq!(display_label("scale_triboson"), "#kappa_{tri-boson}");
        assert_eq!(display_label("tnp_elSomething"), "tnp_elSomething");
        assert_eq!(display_label("weird"), "weird");
        assert_eq!(
            shorten(&"x".repeat(50), 45),
            format!("{}...", "x".repeat(42))
        );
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
        assert_eq!(e.reading, Reading::Factor);
        assert!((e.y - 2f64.powf(2.4)).abs() < 1e-12);
        assert!((e.above - (2f64.powf(3.0) - 2f64.powf(2.4))).abs() < 1e-12);
        let e = plot_value(&p, &lnn, &HashMap::new(), false);
        assert_eq!(e.reading, Reading::Theta);
        assert!((e.below - 1.0).abs() < 1e-12);
    }

    #[test]
    fn numbers_spec_section_1() {
        for (text, want) in [
            ("3.", Some(3.0)),
            (".5", Some(0.5)),
            ("-.5", Some(-0.5)),
            ("+2", Some(2.0)),
            ("x1.3y", Some(1.3)),
            ("+-", None),
        ] {
            assert_eq!(first_number(text), want, "{text}");
        }
        assert_eq!(all_numbers("1e-3 2E+2"), vec![1.0, -3.0, 2.0, 2.0]);
    }

    #[test]
    fn datacards_spec_section_2() {
        let lnn_of = |text: &str| parse_datacard(text).0.get("A").copied();
        for (text, want) in [
            ("A lnN 1.05 0.90", Some(0.9)),
            ("A lnN 0.90 1.10", Some(1.1)),
            ("A lnN 1 1.0 0 0.0 -", Some(0.0)),
            ("A lnN - - - -", None),
            ("A lnN 1.0/1.2 0.8/1.0", Some(1.2)),
            ("A lnN 1.00 1.000", Some(1.0)),
            ("A lnN abc x1.3y", Some(1.3)),
            ("A lnN .5 -.5 +2 3.", Some(3.0)),
            ("A lnN 1e-3 2E2", Some(2.0)),
            ("A lnN 1.5\nA lnN 1.1", Some(1.1)),
            ("A lnU 1.5", None),
            ("A LNN 1.5", Some(1.5)),
            ("A gmN 10 1.5 lnN", Some(10.0)),
            ("A lnN -0.5", Some(-0.5)),
            ("A lnN 0.95 1.05", Some(0.95)),
            ("A lnN [1.2] 3/4", Some(4.0)),
            ("A\tlnN\t1.3\t-", Some(1.3)),
        ] {
            assert_eq!(lnn_of(text), want, "{text:?}");
        }
        let shape_of = |text: &str| parse_datacard(text).1.get("A").copied();
        for (text, want) in [
            ("A shape 1 -\nA lnN 1.2", Some(true)),
            ("A lnN 1.2\nA shape 1 -", Some(true)),
            ("A shape? 1", Some(true)),
            ("A param 0 1 # shape-like comment", Some(true)),
            ("A lnN", Some(false)),
            ("  # comment lnN 1.5", None),
            ("A", None),
        ] {
            assert_eq!(shape_of(text), want, "{text:?}");
        }
        assert_eq!(
            parse_datacard("A_lnN_x gauss 1.5").0.get("A_lnN_x"),
            Some(&1.5)
        );
        assert_eq!(
            parse_datacard("shapes * b f.root a b").1.get("shapes"),
            Some(&true)
        );
    }

    fn param(name: &str, kind: &str, fit: [f64; 3], impact_r: Option<f64>) -> Param {
        Param {
            name: name.into(),
            fit,
            prefit: [-1.0, 0.0, 1.0],
            kind: kind.into(),
            groups: vec![],
            poi: vec![],
            impact: impact_r.map(|v| ("r".to_string(), v)).into_iter().collect(),
        }
    }

    #[test]
    fn plot_values_spec_section_3() {
        let lnn: HashMap<String, f64> = [
            ("G", 1.2),
            ("H", 0.8),
            ("N", -1.5),
            ("O", 1.0),
            ("S", 1.3),
            ("U", 1.1),
            ("Z", 0.0),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .into();
        let shape: HashMap<String, bool> =
            [("G2".to_string(), false), ("S".to_string(), true)].into();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-11;
        for (name, kind, fit, absolute, value, lo, hi, mode) in [
            (
                "G",
                "Gaussian",
                [0.4, 1.2, 1.9],
                true,
                1.244564747204,
                0.168910990271,
                0.169418836965,
                Reading::Factor,
            ),
            (
                "G",
                "gaussian",
                [-0.3, 0.2, 0.2],
                true,
                1.037137289337,
                0.090364808338,
                0.0,
                Reading::Factor,
            ),
            (
                "G",
                "Gaussian",
                [1.0, 0.5, 0.0],
                true,
                1.09544511501,
                0.0,
                0.0,
                Reading::Factor,
            ),
            (
                "G",
                "Gaussian",
                [0.4, 1.2, 1.9],
                false,
                1.2,
                0.8,
                0.7,
                Reading::Theta,
            ),
            (
                "G",
                "Unconstrained",
                [-0.3, 0.2, 0.2],
                true,
                0.2,
                0.5,
                0.0,
                Reading::AsFitted,
            ),
            (
                "G",
                "Poisson",
                [0.4, 1.2, 1.9],
                true,
                1.2,
                0.8,
                0.7,
                Reading::Theta,
            ),
            (
                "H",
                "Gaussian",
                [0.4, 1.2, 1.9],
                true,
                0.765081999832,
                0.0,
                0.0,
                Reading::Factor,
            ),
            (
                "U",
                "Gaussian",
                [0.4, 1.2, 1.9],
                true,
                1.121169364141,
                0.082309245887,
                0.077352888299,
                Reading::Factor,
            ),
            (
                "O",
                "Gaussian",
                [-0.3, 0.2, 0.2],
                true,
                1.0,
                0.0,
                0.0,
                Reading::Factor,
            ),
            (
                "Z",
                "Gaussian",
                [0.4, 1.2, 1.9],
                true,
                1.2,
                0.8,
                0.7,
                Reading::Theta,
            ),
            (
                "N",
                "gaussian",
                [-0.3, 0.2, 0.2],
                true,
                0.2,
                0.5,
                0.0,
                Reading::Theta,
            ),
            (
                "S",
                "Gaussian",
                [0.4, 1.2, 1.9],
                true,
                1.2,
                0.8,
                0.7,
                Reading::Theta,
            ),
            (
                "S",
                "Unconstrained",
                [1.0, 0.5, 0.0],
                true,
                0.5,
                0.0,
                0.0,
                Reading::AsFitted,
            ),
            (
                "X",
                "Gaussian",
                [0.4, 1.2, 1.9],
                true,
                1.2,
                0.8,
                0.7,
                Reading::Theta,
            ),
            (
                "G2",
                "Gaussian",
                [-0.3, 0.2, 0.2],
                true,
                0.2,
                0.5,
                0.0,
                Reading::Theta,
            ),
        ] {
            let e = plot_value(&param(name, kind, fit, None), &lnn, &shape, absolute);
            assert!(
                near(e.y, value) && near(e.below, lo) && near(e.above, hi) && e.reading == mode,
                "{name} {kind} {fit:?}: {e:?}"
            );
        }
    }

    #[test]
    fn labels_spec_section_4() {
        for (name, label) in [
            ("BtagLF", "#kappa_{b-tag}^{LF}"),
            ("JesUncer_CMS_scale_j_Total", "#kappa_{JES}"),
            ("Run2_Btag_4L", "#kappa_{B-tag}^{Run-2,4L}"),
            ("Run2_Btag", "#kappa_{B-tag}^{Run-2}"),
            ("Run2_Btag_", "#kappa_{B-tag}^{Run-2}"),
            ("Run2_Btag_2L__1J", "#kappa_{B-tag}^{Run-2,2L,,1J}"),
            ("Run2_PTISR", "#kappa^{Run-2}_{p_{T}^{ISR}}"),
            ("Run2_OSOF_lPTISR_hPTISR", "#kappa_{OSOF}^{Run-2,-ISR,+ISR}"),
            ("Run2_SameSign_3L", "#kappa_{SS}^{Run-2,3L}"),
            ("Run3_SIP3D_Elec", "#kappa_{SIP3D}^{Run-3,e}"),
            ("Run2_SIP3D_x", "#kappa_{SIP3D}^{Run-2,#mu}"),
            ("Run2_IDISO_Muon_Elec", "#kappa_{IDISO}^{Run-2,e}"),
            ("Run3_4L_LepHemi_x", "#kappa_{LepHemi}^{Run-3,4L}"),
            ("Run2_PTISR_{x}", "#kappa^{Run-2,{x}}_{p_{T}^{ISR}}"),
            ("scale_FAKES_Run3_LFElec", "#theta_{Fakes}^{Run-3,LFe}"),
            ("scale_FAKES_Run2_HFTau", "#theta_{FAKES_Run2_HFTau}"),
            ("scale_FAKES_Run23_HFElec", "#theta_{FAKES_Run23_HFElec}"),
            ("tnp_elBLP_over_COL", "#kappa_{TnP e}^{BLP/COL}"),
            ("tnp_muNOT_ID_nor_ISO", "#kappa_{TnP #mu}^{not ID nor ISO}"),
        ] {
            assert_eq!(display_label(name), label, "{name}");
        }
        // names no rule takes
        for name in [
            "scale_x-y",
            "scale_",
            "scale_a.b",
            "Btag",
            "mur",
            "tnp_el",
            "tnp_mu",
            "tnp_tauISO_over_ID",
            "tnp_mu_Prompt_ISOID",
            "Run2_IDISO",
            "Run2_3L_LepHemi",
            "Run2_4L",
            "Run2_",
            "Run2",
            "RunX_Btag_2L",
            "Run23_Btag_2L",
            "run2_Btag_2L",
            "Run2_Other_2L",
            "Run2_btag_2L",
            "x_Run2_Btag_2L",
            "",
            "r",
            "imax",
        ] {
            assert_eq!(display_label(name), name);
        }
        let long = display_label("Run2_PTISR_LFElec_HFElec_LFMuon_HFMuon_Elec_Muon_Silver");
        assert_eq!(
            long,
            "#kappa^{Run-2,LFe,HFe,LF#mu,HF#mu,e,#mu,Silver}_{p_{T}^{ISR}}"
        );
        assert!(!latex_ok(&shorten(&long, 45)));
    }

    #[test]
    fn groups_spec_section_5() {
        let params = [
            ("Run2_Btag_2L_0J_PTISR", Some(0.02)),
            ("BtagHF", Some(0.05)),
            ("BtagLF", None),
            ("Run2_PTISR_2L_0J", Some(0.08)),
            ("Run2_SameSign_2L", Some(0.01)),
            ("Run2_OSOF_3L", Some(0.03)),
            ("Run2_4L_LepHemi", Some(-0.04)),
            ("Run2_IDISO_Muon", Some(0.03)),
            ("Run2_SIP3D_Elec", Some(0.03)),
            ("tnp_elISO_over_ID", Some(0.07)),
            ("scale_top", Some(0.2)),
            ("scale_FAKES_Run2_HFMuon", Some(0.09)),
            ("prop_binBin_x_bin0", Some(0.5)),
            ("MuR", Some(0.03)),
            ("MuR", Some(0.9)),
            ("aaa_first", Some(0.03)),
        ];
        let impacts = Impacts {
            pois: vec![],
            params: params
                .iter()
                .map(|&(n, i)| param(n, "Gaussian", [-1.0, 0.0, 1.0], i))
                .collect(),
            method: None,
        };
        let order = |group: &str| -> Vec<String> {
            let (_, subs, by_name) = GROUPS.iter().find(|g| g.0 == group).unwrap();
            group_entries(
                &impacts,
                subs,
                *by_name,
                &HashMap::new(),
                &HashMap::new(),
                false,
            )
            .into_iter()
            .map(|e| e.name)
            .collect()
        };
        assert_eq!(order("Btag"), ["BtagHF", "Run2_Btag_2L_0J_PTISR", "BtagLF"]);
        assert_eq!(
            order("PTISR"),
            ["Run2_PTISR_2L_0J", "Run2_Btag_2L_0J_PTISR"]
        );
        assert_eq!(
            order("LepCat"),
            ["Run2_OSOF_3L", "Run2_SameSign_2L", "Run2_4L_LepHemi"]
        );
        assert_eq!(order("LepID"), ["Run2_IDISO_Muon", "Run2_SIP3D_Elec"]);
        assert_eq!(
            order("scale_rateParams"),
            ["scale_top", "scale_FAKES_Run2_HFMuon"]
        );
        assert_eq!(
            order("all_name"),
            [
                "BtagHF",
                "BtagLF",
                "MuR",
                "MuR",
                "Run2_4L_LepHemi",
                "Run2_Btag_2L_0J_PTISR",
                "Run2_IDISO_Muon",
                "Run2_OSOF_3L",
                "Run2_PTISR_2L_0J",
                "Run2_SIP3D_Elec",
                "Run2_SameSign_2L",
                "aaa_first",
                "scale_FAKES_Run2_HFMuon",
                "scale_top",
                "tnp_elISO_over_ID",
            ]
        );
        assert_eq!(
            order("all_impact"),
            [
                "scale_top",
                "scale_FAKES_Run2_HFMuon",
                "Run2_PTISR_2L_0J",
                "tnp_elISO_over_ID",
                "BtagHF",
                "Run2_OSOF_3L",
                "Run2_IDISO_Muon",
                "Run2_SIP3D_Elec",
                "MuR",
                "MuR",
                "aaa_first",
                "Run2_Btag_2L_0J_PTISR",
                "Run2_SameSign_2L",
                "BtagLF",
                "Run2_4L_LepHemi",
            ]
        );
    }

    #[test]
    fn layout_spec_section_6() {
        for (n, w, h, size) in [
            (1, 1000.0, 600.0, 0.065),
            (10, 1000.0, 600.0, 0.065),
            (11, 1000.0, 600.0, 0.052909431363),
            (30, 1200.0, 800.0, 0.028370766964),
            (50, 1600.0, 1200.0, 0.017662107002),
            (71, 2020.0, 1620.0, 0.015),
        ] {
            assert_eq!(canvas_request(n), (w, h), "{n}");
            assert!((x_label_size(n) - size).abs() < 1e-12, "{n}");
        }
        let pt = |y, below, above| Plotted {
            name: String::new(),
            y,
            below,
            above,
            reading: Reading::Theta,
        };
        let near =
            |(a, b): (f64, f64), (c, d): (f64, f64)| (a - c).abs() < 1e-9 && (b - d).abs() < 1e-9;
        assert!(near(y_range(&[pt(1.0, 0.1, 0.2)]), (0.864, 1.236)));
        assert!(near(y_range(&[pt(0.0, 0.0, 0.0)]), (-0.5, 0.5)));
        assert!(near(y_range(&[pt(-2.0, 0.0, 0.0)]), (-2.9, -1.1)));
        assert!(near(
            y_range(&[pt(0.0, 1.0, 1.0), pt(0.5, 0.2, 0.3)]),
            (-1.24, 1.24)
        ));
        assert!(near(y_range(&[pt(1.0, 0.0, 1e-12)]), (0.3, 1.700000000001)));
        assert!(near(
            y_range(&[pt(1.0, 0.0, 0.0), pt(1.0000000001, 0.0, 0.0)]),
            (0.29999999998, 1.70000000012)
        ));
    }

    #[test]
    fn values_too_large_for_an_axis_do_not_set_its_range() {
        let point = |y: f64, below: f64, above: f64| Plotted {
            name: "p".into(),
            y,
            below,
            above,
            reading: Reading::Factor,
        };
        let ordinary = [point(0.0, 1.0, 1.0)];
        let huge = [f64::INFINITY, f64::NAN, 1e308, -1e308];
        let mixed = huge.map(|v| point(v, 0.0, 0.0));
        let mixed = [&ordinary[..], &mixed].concat();
        assert_eq!(y_range(&mixed), y_range(&ordinary));
        assert_eq!(y_range(&mixed[1..]), (-0.5, 0.5));
    }
}
