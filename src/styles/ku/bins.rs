//! What the KU stack figures read from channel names: the left-to-right order, the per-bin tick labels, the
//! bracketed tiers under the ratio pad and the header text.
//!
//! Written clean-room from the behaviour specification `docs/cleanroom/bins_and_brackets.md` (sections 1-7); the
//! section numbers below refer to it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use crate::groups::Pattern;

/// The digits `s` starts with.
pub fn leading_digits(s: &str) -> &str {
    let end = s.find(|c: char| !c.is_ascii_digit());
    &s[..end.unwrap_or(s.len())]
}

/// Every place in `s` where `marker` (which starts with `_`, so two of them never overlap) is directly followed by
/// at least one digit, left to right: the byte offset of the marker and the whole digit run after it.
pub fn tagged<'a>(s: &'a str, marker: &'a str) -> impl Iterator<Item = (usize, &'a str)> + 'a {
    s.match_indices(marker).filter_map(move |(at, _)| {
        let digits = leading_digits(&s[at + marker.len()..]);
        (!digits.is_empty()).then_some((at, digits))
    })
}

/// The digits of the first `marker` in `s` that has any.
fn first_tagged<'a>(s: &'a str, marker: &'a str) -> Option<&'a str> {
    tagged(s, marker).next().map(|(_, digits)| digits)
}

/// The R tokens of `s` (section 1): `_R` and its digits, as numbers (0 when they do not fit).
fn r_values(s: &str) -> impl Iterator<Item = i32> + '_ {
    tagged(s, "_R").map(|(_, digits)| digits.parse().unwrap_or(0))
}

/// RISR of a name (section 1): the first two-digit R token, else ten times the first one-digit one.
pub fn risr_of(s: &str) -> Option<i64> {
    let with_len = |len: usize| {
        tagged(s, "_R")
            .map(|(_, d)| d)
            .find(|d| d.len() == len)?
            .parse::<i64>()
            .ok()
    };
    with_len(2).or_else(|| with_len(1).map(|v| 10 * v))
}

/// Stand-ins for attributes a name does not carry: larger than every real value, so such names order last.
const NO_CLASS: i64 = 99;
const NO_PTISR: i64 = 9999;
const NO_RISR: i64 = 999;
/// M-perp of b-tag bins and of names without one.
const MPERP_BTAG: f64 = 1_000_000.0;
const MPERP_NONE: f64 = 500.0;
/// The flavour rank of names that match none of [`FLAVOURS`].
const OTHER_FLAVOUR: i64 = FLAVOURS.len() as i64;
/// Flavour tokens in rank order; the first one a name contains decides.
const FLAVOURS: [&str; 8] = [
    "OS_ee", "OS_emu", "OS_mumu", "OSO", "OSSF", "OS_", "SS", "Btag",
];

/// The digit d of the first `_<d>L` in `s` followed by `_` (or, when `or_end`, by the end of `s`).
fn lepton_digit(s: &str, or_end: bool) -> Option<i64> {
    let b = s.as_bytes();
    (0..b.len().saturating_sub(2)).find_map(|i| {
        let tail = match b.get(i + 3) {
            Some(&c) => c == b'_',
            None => or_end,
        };
        (b[i] == b'_' && b[i + 1].is_ascii_digit() && b[i + 2] == b'L' && tail)
            .then(|| i64::from(b[i + 1] - b'0'))
    })
}

/// M-perp of a name (section 1): b-tag, `_Mlt<digits>` (0), the lower edge of the first `_M<a>_<b>` range, else the
/// first `_M<digits>` that ends a token, else [`MPERP_NONE`].
fn mperp_of(s: &str) -> f64 {
    if s.contains("Btag") {
        return MPERP_BTAG;
    }
    if first_tagged(s, "_Mlt").is_some() {
        return 0.0;
    }
    let mut ending = None;
    for (at, digits) in tagged(s, "_M") {
        let value: f64 = digits.parse().unwrap_or(0.0);
        match &s.as_bytes()[at + 2 + digits.len()..] {
            [b'_', d, ..] if d.is_ascii_digit() => return value,
            [] | [b'_', ..] => {
                ending.get_or_insert(value);
            }
            _ => {}
        }
    }
    ending.unwrap_or(MPERP_NONE)
}

/// What a channel name says about its bin (section 1); absent values hold the stand-ins above.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Attrs {
    /// run, lepton class, quality, jets, PTISR, RISR, M-perp: the order that both sorting and the tier contexts use
    levels: [f64; 7],
    flavour: i64,
}

/// Positions in [`Attrs::levels`].
const RUN: usize = 0;
const LEP: usize = 1;
const QUALITY: usize = 2;
const JETS: usize = 3;
const PTISR: usize = 4;
const RISR: usize = 5;
const MPERP: usize = 6;

impl Attrs {
    fn of(name: &str) -> Attrs {
        let first_of = |words: &[&str]| {
            words
                .iter()
                .position(|w| name.contains(w))
                .map(|i| i as i64)
        };
        let run = first_of(&["Run2", "Run3"]).map(|_| i64::from(name.contains("Run3")));
        let lep = lepton_digit(name, false).map(|d| d - 2);
        let quality = first_of(&["Bronze", "Silver", "Gold"]);
        let jets = first_of(&["0J", "1J"]).unwrap_or(2);
        let ptisr = first_tagged(name, "_P").map(|d| d.parse().unwrap_or(i64::MAX));
        let risr = risr_of(name);
        let levels = [
            run.unwrap_or(NO_CLASS) as f64,
            lep.unwrap_or(NO_CLASS) as f64,
            quality.unwrap_or(NO_CLASS) as f64,
            jets as f64,
            ptisr.unwrap_or(NO_PTISR) as f64,
            risr.unwrap_or(NO_RISR) as f64,
            mperp_of(name),
        ];
        Attrs {
            levels,
            flavour: first_of(&FLAVOURS).unwrap_or(OTHER_FLAVOUR),
        }
    }

    /// Whether two bins agree on the first `k` levels.
    fn agree(&self, other: &Attrs, k: usize) -> bool {
        self.levels[..k] == other.levels[..k]
    }

    fn level(&self, at: usize) -> i64 {
        self.levels[at] as i64
    }

    fn has_ptisr(&self) -> bool {
        self.level(PTISR) < NO_PTISR
    }

    fn has_risr(&self) -> bool {
        self.level(RISR) != NO_RISR
    }
}

/// A name as (channel, bin): `<channel>__b<k>` is bin k of a channel of several bins (combine-fit's names for them,
/// and the fitDiagnostics reader's); any other name is a channel, bin 0.
fn bin_of(name: &str) -> (&str, u64) {
    let numbered = name
        .rsplit_once("__b")
        .filter(|(_, k)| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()));
    match numbered.and_then(|(channel, k)| Some((channel, k.parse().ok()?))) {
        Some(bin) => bin,
        None => (name, 0),
    }
}

/// Channel order (section 2): by the levels, then the flavour, then the name byte by byte. The bins of one channel
/// follow each other by their number, so bin 10 comes after bin 9 and not after bin 1.
pub fn sort(bins: &mut [String]) {
    let order = |a: &(Attrs, &String), b: &(Attrs, &String)| -> Ordering {
        let levels =
            a.0.levels
                .iter()
                .zip(&b.0.levels)
                .map(|(x, y)| x.total_cmp(y))
                .find(|o| o.is_ne());
        let by_attributes = levels
            .unwrap_or(Ordering::Equal)
            .then(a.0.flavour.cmp(&b.0.flavour));
        by_attributes
            .then_with(|| bin_of(a.1).cmp(&bin_of(b.1)))
            .then_with(|| a.1.cmp(b.1))
    };
    let mut keyed: Vec<(Attrs, &String)> = bins.iter().map(|b| (Attrs::of(b), b)).collect();
    keyed.sort_by(order);
    let sorted: Vec<String> = keyed.into_iter().map(|(_, b)| b.clone()).collect();
    bins.clone_from_slice(&sorted);
}

/// Tick labels (section 3): the first token the name contains.
const TICK_LABELS: [(&str, &str); 9] = [
    ("OS_ee", "e^{+}e^{-}"),
    ("OS_emu", "e^{#pm}#mu^{#mp}"),
    ("OS_mumu", "#mu^{+}#mu^{-}"),
    ("OSOFa", "e^{#pm}#mu^{#mp}"),
    ("OSSFa", "#it{l}^{+}#it{l}^{-}"),
    ("OS_", "#it{l}^{+}#it{l}^{-}"),
    ("SS", "#it{l}^{#pm}#it{l}^{#pm}"),
    ("_31", "Lep Split 3+1"),
    ("_22", "Lep Split 2+2"),
];

/// The tick label of a bin (section 3): b-tag, else the first matching token's label, else the name.
pub fn short_label(bin: &str) -> String {
    if bin.contains("Btag") {
        return "b-tag".into();
    }
    TICK_LABELS
        .iter()
        .find(|(token, _)| bin.contains(token))
        .map_or(bin, |(_, label)| label)
        .to_string()
}

/// C++ `ostream << double` with the default precision (6 significant digits, no trailing zeros).
pub fn g6(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let e = v.abs().log10().floor() as i32;
    if !(-5..6).contains(&e) {
        let s = format!("{:.5e}", v);
        let (m, x) = s.split_once('e').unwrap_or((&s, "0"));
        let m = m.trim_end_matches('0').trim_end_matches('.');
        let x: i32 = x.parse().unwrap_or(0);
        return format!("{m}e{}{:02}", if x < 0 { '-' } else { '+' }, x.abs());
    }
    let decimals = (5 - e).max(0) as usize;
    let s = format!("{:.*}", decimals, v);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// One bracket drawn under the ratio pad.
#[derive(Debug, Clone, PartialEq)]
pub struct Bracket {
    /// The bins it covers, counting the leftmost bin of the figure as bin 1.
    pub bins: RangeInclusive<usize>,
    /// The text centred under it.
    pub text: String,
    /// The variable's name, written left of the axis; only on the leftmost bracket of a tier, and not always there.
    pub caption: String,
}

/// One row of brackets and the tier variable (a name from [`VARIABLES`]) that it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Tier {
    pub variable: &'static str,
    pub brackets: Vec<Bracket>,
}

/// An include pattern cut apart at its R tokens: the literal text before, between and after them. Two patterns
/// have the same shape (section 5) exactly when these pieces are equal.
fn shape(pattern: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut piece_start = 0;
    for (at, digits) in tagged(pattern, "_R") {
        pieces.push(pattern[piece_start..at].to_string());
        piece_start = at + 2 + digits.len();
    }
    pieces.push(pattern[piece_start..].to_string());
    pieces
}

/// The RISR values the include patterns of all groups offer, collected per pattern shape (section 5).
#[derive(Debug, Clone, Default)]
pub struct RisrNeighbours {
    by_shape: BTreeMap<Vec<String>, BTreeSet<i32>>,
}

impl RisrNeighbours {
    /// Every value the patterns of `group` that have an R token share a shape with.
    fn for_group(&self, group: &Pattern) -> BTreeSet<i32> {
        let shapes = group
            .include
            .iter()
            .map(|p| shape(p))
            .filter(|pieces| pieces.len() > 1);
        shapes
            .filter_map(|s| self.by_shape.get(&s))
            .flatten()
            .copied()
            .collect()
    }
}

/// The neighbour table (section 5): each include pattern with an R token puts the value of its first R token (ten
/// times a single digit) under its shape.
pub fn risr_neighbours(groups: &[Pattern]) -> RisrNeighbours {
    let mut table = RisrNeighbours::default();
    for pattern in groups.iter().flat_map(|g| &g.include) {
        if let Some(v) = r_values(pattern).next() {
            let value = if v < 10 { 10 * v } else { v };
            table
                .by_shape
                .entry(shape(pattern))
                .or_default()
                .insert(value);
        }
    }
    table
}

/// The raw spans of a context (section 4.1), as bin numbers counted from 1: the stretches of neighbouring bins in
/// which every bin agrees with the one before it on the first `shared` levels.
fn raw_spans(attrs: &[Attrs], shared: usize) -> Vec<RangeInclusive<usize>> {
    let mut before = 0;
    let mut spans = Vec::new();
    for stretch in attrs.chunk_by(|a, b| a.agree(b, shared)) {
        spans.push(before + 1..=before + stretch.len());
        before += stretch.len();
    }
    spans
}

/// The tier variables, innermost first: recorded name, side label, and how many levels a span's bins share.
const VARIABLES: [(&str, &str, usize); 7] = [
    ("Mperp", "M_{#perp}", 7),
    ("RISR", "R_{ISR}", 6),
    ("PTISR", "p_{T}^{ISR}", 5),
    ("Jets", "", 4),
    ("Quality", "", 3),
    ("Lep", "", 2),
    ("Run", "", 1),
];

/// What the span labels of one figure need to know.
struct Figure<'a> {
    bins: &'a [Attrs],
    /// The values stored under the shapes of the group's include patterns.
    risr_table: &'a BTreeSet<i32>,
}

impl Figure<'_> {
    /// The smallest value of `level` above `above` among the bins other than `head` that agree with it on the
    /// levels before `level`.
    fn next_value(
        &self,
        head: usize,
        level: usize,
        above: f64,
        valid: impl Fn(&Attrs) -> bool,
    ) -> Option<f64> {
        let h = &self.bins[head];
        (0..self.bins.len())
            .filter(|&i| i != head)
            .map(|i| &self.bins[i])
            .filter(|b| b.agree(h, level) && valid(b) && b.levels[level] > above)
            .map(|b| b.levels[level])
            .min_by(f64::total_cmp)
    }

    /// The label of span `j` of the raw spans `raw` of the variable at `index` in [`VARIABLES`], or None when the
    /// span is dropped.
    fn label(&self, index: usize, raw: &[RangeInclusive<usize>], j: usize) -> Option<String> {
        let head = raw[j].start() - 1;
        let h = &self.bins[head];
        let label = match index {
            0 => {
                let m = h.levels[MPERP];
                let upper = self
                    .next_value(head, MPERP, m, |_| true)
                    .map(|u| u.trunc() as i64);
                let upper = upper.filter(|&u| 0 < u && u < 100_000);
                match upper {
                    _ if m >= 100_000.0 => "b-tag".to_string(),
                    Some(u) => format!("[{},{u}]", m.trunc() as i64),
                    None if m == 0.0 => "M_{#perp}  low".to_string(),
                    None => format!(" > {}", m.trunc() as i64),
                }
            }
            1 => {
                if !h.has_risr() {
                    return None;
                }
                let r = h.levels[RISR];
                let upper = self
                    .next_value(head, RISR, r, Attrs::has_risr)
                    .or_else(|| {
                        self.risr_table
                            .iter()
                            .map(|&v| f64::from(v))
                            .find(|&v| v > r)
                    })
                    .map_or(1.0, |v| v / 100.0);
                format!("[{},{}]", g6(r / 100.0), g6(upper))
            }
            2 => {
                if !h.has_ptisr() {
                    return None;
                }
                let next = raw.get(j + 1).map(|span| &self.bins[span.start() - 1]);
                match next.filter(|b| b.has_ptisr() && b.agree(h, PTISR)) {
                    Some(b) => format!("[{},{}]", h.level(PTISR), b.level(PTISR)),
                    None => format!(" > {}", h.level(PTISR)),
                }
            }
            3 => ["0J", "1J", "J-incl"][h.level(JETS) as usize].to_string(),
            4 => ["Bronze", "Silver", "Gold"]
                .get(h.level(QUALITY) as usize)?
                .to_string(),
            5 => format!("{}L", h.level(LEP) + 2),
            _ => ["Run 2", "Run 3"].get(h.level(RUN) as usize)?.to_string(),
        };
        Some(label)
    }
}

/// The bracket tiers of a figure (section 4), from the axis outwards. A tier is kept when its brackets carry at
/// least two different texts (which needs at least two brackets).
pub fn tiers(bins: &[String], group: &Pattern, neighbours: &RisrNeighbours) -> Vec<Tier> {
    let attrs: Vec<Attrs> = bins.iter().map(|b| Attrs::of(b)).collect();
    let risr_table = neighbours.for_group(group);
    let figure = Figure {
        bins: &attrs,
        risr_table: &risr_table,
    };
    let mut kept = Vec::new();
    for (index, &(variable, caption, shared)) in VARIABLES.iter().enumerate() {
        let raw = raw_spans(&attrs, shared);
        let mut brackets = Vec::new();
        for (j, span) in raw.iter().enumerate() {
            if let Some(text) = figure.label(index, &raw, j) {
                let caption = if j == 0 { caption } else { "" }.to_string();
                brackets.push(Bracket {
                    bins: span.clone(),
                    text,
                    caption,
                });
            }
        }
        let texts: BTreeSet<&str> = brackets.iter().map(|b| b.text.as_str()).collect();
        if texts.len() > 1 {
            kept.push(Tier { variable, brackets });
        }
    }
    kept
}

/// A group's PTISR boundary: the number after `_P` in the first of its include patterns that has one.
fn ptisr_boundary(group: &Pattern) -> Option<i64> {
    group
        .include
        .iter()
        .find_map(|p| first_tagged(p, "_P"))
        .map(|d| d.parse().unwrap_or(i64::MAX))
}

/// The figure header (section 6): run, leptons, quality, jets, PTISR, RISR (each unless a tier shows it), b-tag.
pub fn title(group: &Pattern, all: &[Pattern], tiers: &[Tier], bins: &[String]) -> String {
    let name = group.name.as_str();
    let shown = |variable: &str| tiers.iter().all(|t| t.variable != variable);
    let mut parts: Vec<String> = Vec::new();
    if shown("Run") {
        if name.contains("Run3") {
            parts.push("Run-3".into());
        } else if name.contains("Run2") {
            parts.push("Run-2".into());
        }
    }
    if shown("Lep") {
        if let Some(d) = lepton_digit(name, true) {
            parts.push(format!("{d}L"));
        }
    }
    if shown("Quality") {
        if let Some(q) = ["Gold", "Silver", "Bronze"]
            .iter()
            .find(|q| name.contains(*q))
        {
            parts.push(q.to_string());
        }
    }
    if shown("Jets") {
        let jets: BTreeSet<&str> = bins
            .iter()
            .filter_map(|b| {
                [("0J", "0J"), ("1J", "1J"), ("Jincl", "J-incl")]
                    .iter()
                    .find(|(t, _)| b.contains(t))
            })
            .map(|(_, label)| *label)
            .collect();
        if jets.len() == 1 {
            parts.extend(jets.iter().map(|j| j.to_string()));
        }
    }
    if shown("PTISR") {
        let boundary = |n: &str| all.iter().find(|g| g.name == n).and_then(ptisr_boundary);
        let partner = if name.contains("Low_PTISR") {
            Some(name.replace("Low_PTISR", "High_PTISR"))
        } else if name.contains("High_PTISR") {
            Some(name.replace("High_PTISR", "Low_PTISR"))
        } else {
            None
        };
        let own = boundary(name).filter(|&b| b > 0);
        let other = partner.and_then(|p| boundary(&p)).filter(|&b| b > 0);
        match (own, other) {
            (Some(a), Some(b)) if a < b => parts.push(format!("p_{{T}}^{{ISR}}: [{a}, {b}]")),
            (Some(a), _) => parts.push(format!("p_{{T}}^{{ISR}} > {a}")),
            _ => {}
        }
    }
    if shown("RISR") {
        let values: BTreeSet<i32> = group.include.iter().flat_map(|p| r_values(p)).collect();
        if let [v] = values.iter().copied().collect::<Vec<_>>()[..] {
            let x = if v >= 10 {
                f64::from(v) / 100.0
            } else {
                f64::from(v) / 10.0
            };
            parts.push(format!("R_{{ISR}} > {}", g6(x)));
        }
    }
    if name.contains("Btag") {
        parts.push("b-tag".into());
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn pattern(name: &str, include: &[&str]) -> Pattern {
        Pattern {
            name: name.into(),
            include: strings(include),
            exclude: vec![],
        }
    }

    #[test]
    fn order_and_labels() {
        let mut bins = strings(&[
            "Bin_Run2_2L_Bronze_0J_P350_R85_M30_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_SS",
            "Bin_Run2_2L_Bronze_0J_P350_R8_M15_30_OS_emu",
            "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_OS_ee",
        ]);
        sort(&mut bins);
        assert_eq!(bins[0], "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_OS_ee");
        assert_eq!(bins[1], "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_SS");
        assert_eq!(bins[3], "Bin_Run2_2L_Bronze_0J_P350_R85_M30_OS_ee");
        assert_eq!(short_label(&bins[1]), "#it{l}^{#pm}#it{l}^{#pm}");
        assert_eq!(g6(0.85), "0.85");
        assert_eq!(g6(1.0), "1");
    }

    /// Section 1: name, then run, lepton class, quality, jets, PTISR, RISR, M-perp, flavour (-1: absent / other).
    #[test]
    fn attributes_spec_section_1() {
        let cases: [(&str, [i64; 7], f64); 16] = [
            (
                "Bin_Run2_2L_Bronze_0J_P250_R75_M20_30_OS_emu",
                [0, 0, 0, 0, 250, 75, 1],
                20.0,
            ),
            (
                "Bin_Run2_2L_Bronze_0J_P250_R75_Mlt20_OS_ee",
                [0, 0, 0, 0, 250, 75, 0],
                0.0,
            ),
            (
                "Bin_Run2_2L_Bronze_0J_P250_R75_Btag",
                [0, 0, 0, 0, 250, 75, 7],
                1e6,
            ),
            (
                "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OSSF",
                [0, 1, 0, 0, 200, 60, 4],
                30.0,
            ),
            (
                "Bin_Run2_4L_Bronze_P200_R6_31",
                [0, 2, 0, 2, 200, 60, -1],
                500.0,
            ),
            (
                "Bin_2L_Bronze_0J_P250_R7_M20_30_OS_ee",
                [-1, 0, 0, 0, 250, 70, 0],
                20.0,
            ),
            (
                "Bin_Run2_2L_0J_P250_R7_M20_30_OS_ee",
                [0, 0, -1, 0, 250, 70, 0],
                20.0,
            ),
            (
                "Bin_Run2_2L_Bronze_0J_P250_R7_M45x",
                [0, 0, 0, 0, 250, 70, -1],
                500.0,
            ),
            (
                "Bin_Run2_2L_Bronze_0J_P250_R123_M20_OS_ee",
                [0, 0, 0, 0, 250, -1, 0],
                20.0,
            ),
            (
                "Bin_Run2_2L_Bronze_0J_P250_R9_R85_M20_OS_ee",
                [0, 0, 0, 0, 250, 85, 0],
                20.0,
            ),
            (
                "Bin_Run2_2L_Bronze_0J_Px_P300_R9_M20_OS_ee",
                [0, 0, 0, 0, 300, 90, 0],
                20.0,
            ),
            (
                "Bin_Run2_2L_Bronze_0J_P250_R9_M5_M10_20_OS_ee",
                [0, 0, 0, 0, 250, 90, 0],
                10.0,
            ),
            (
                "Bin_Run2_12L_Bronze_0J_P250_R9_M5_OS_ee",
                [0, -1, 0, 0, 250, 90, 0],
                5.0,
            ),
            (
                "Bin_Run3Run2_2L_Gold_Silver_0J1J_P250_R9_M5_SS_OS_ee",
                [1, 0, 1, 0, 250, 90, 0],
                5.0,
            ),
            (
                "Bin_Run2_2L_Bronze_0J_P0250_R09_M05_OS_ee",
                [0, 0, 0, 0, 250, 9, 0],
                5.0,
            ),
            ("", [-1, -1, -1, 2, -1, -1, -1], 500.0),
        ];
        for (name, v, m) in cases {
            let a = Attrs::of(name);
            let or = |x: i64, absent: i64| if x < 0 { absent } else { x };
            let want = [
                or(v[0], NO_CLASS),
                or(v[1], NO_CLASS),
                or(v[2], NO_CLASS),
                v[3],
                or(v[4], NO_PTISR),
            ];
            assert_eq!(
                (0..5).map(|i| a.level(i)).collect::<Vec<_>>(),
                want,
                "{name}"
            );
            assert_eq!(a.level(RISR), or(v[5], NO_RISR), "{name}");
            assert_eq!(a.flavour, or(v[6], OTHER_FLAVOUR), "{name}");
            assert_eq!(a.levels[MPERP], m, "{name}");
        }
    }

    #[test]
    fn sort_spec_section_2() {
        let want = strings(&[
            "Bin_Run2_2L_Bronze_0J_P0250_R09_M05_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R7_M20_30_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R7x_M20_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R7_M45",
            "Bin_Run2_2L_Bronze_0J_P250_R7_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R7_M45x",
            "Bin_Run2_2L_Bronze_0J_P250_R75_Mlt20_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R75_M20_30_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R75_M20_30_SS",
            "Bin_Run2_2L_Bronze_0J_P250_R75_Btag",
            "Bin_Run2_2L_Bronze_0J_P250_R9_M0_10_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R9_M0_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R9_M5_OS_ee_Mlt3",
            "Bin_Run2_2L_Bronze_10J_P250_R9_M5_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_R9_M10_20_M5_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P250_M20_30_OS_ee",
            "Bin_Run2_2L_Bronze_0J_R7_M20_30_OS_ee",
            "Bin_Run2_2L_Gold_0J_P250_R7_M20_30_OS_ee",
            "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OSOF",
            "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OSOFa",
            "Bin_Run2_4L_Bronze_P200_R6",
            "Bin_Run2_12L_Bronze_0J_P250_R9_M5_OS_ee",
            "Bin_Run3_2L_Bronze_0J_P250_R7_M20_30_OS_ee",
            "Bin_2L_Bronze_0J_P250_R7_M20_30_OS_ee",
            "OS_ee",
            "",
        ]);
        let mut bins: Vec<String> = want.iter().rev().cloned().collect();
        sort(&mut bins);
        assert_eq!(bins, want);
    }

    #[test]
    fn the_bins_of_a_channel_follow_each_other_by_number() {
        assert_eq!(bin_of("ch__b10"), ("ch", 10));
        assert_eq!(bin_of("a__b2__b3"), ("a__b2", 3));
        // not a numbered bin: the name is the channel
        for name in [
            "ch",
            "ch__b",
            "ch__bx1",
            "ch__b1x",
            "ch__b-1",
            "ch__b99999999999999999999999",
            "",
        ] {
            assert_eq!(bin_of(name), (name, 0));
        }
        let want = strings(&[
            "Bin_Run2_2L_Bronze_0J_P250_R7_M20_30_OS_ee__b2",
            "Bin_Run2_2L_Bronze_0J_P250_R7_M20_30_OS_ee__b10",
            "Bin_Run2_2L_Gold_0J_P250_R7_M20_30_OS_ee",
            "ch",
            "ch__b1",
            "ch__b2",
            "ch__b9",
            "ch__b10",
            "ch__b11",
            "ch__b100",
            "ch__b1x",
            "ch__bx",
            // the same bin written twice: by the name
            "other__b01",
            "other__b1",
        ]);
        for mut bins in [
            want.iter().rev().cloned().collect::<Vec<_>>(),
            want.iter()
                .skip(5)
                .chain(want.iter().take(5))
                .cloned()
                .collect(),
        ] {
            sort(&mut bins);
            assert_eq!(bins, want);
        }
    }

    #[test]
    fn tick_labels_spec_section_3() {
        for (name, label) in [
            (
                "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OSOFa",
                "e^{#pm}#mu^{#mp}",
            ),
            (
                "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OSOF",
                "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OSOF",
            ),
            (
                "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OSSFa",
                "#it{l}^{+}#it{l}^{-}",
            ),
            (
                "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OSSF",
                "#it{l}^{#pm}#it{l}^{#pm}",
            ),
            (
                "Bin_Run2_3L_Bronze_0J_P200_R6_M30_OS_x",
                "#it{l}^{+}#it{l}^{-}",
            ),
            ("Bin_Run2_4L_Bronze_P200_R6_22", "Lep Split 2+2"),
            ("Bin_Run2_2L_Bronze_0J_P250_R75_Btag", "b-tag"),
            ("", ""),
        ] {
            assert_eq!(short_label(name), label, "{name}");
        }
    }

    #[test]
    fn neighbours_spec_section_5() {
        let groups = [
            pattern("Run2_2L_N", &["*Run2*2L_N_P250_R7_*"]),
            pattern(
                "o",
                &[
                    "*Run2*2L_N_P250_R8_R95_*",
                    "*Run2*2L_N_P250_R9*",
                    "*Run2*2L_N_P250_R07_*",
                    "*x*",
                ],
            ),
        ];
        let table = risr_neighbours(&groups);
        let want: BTreeMap<Vec<String>, BTreeSet<i32>> = [
            (&["*Run2*2L_N_P250", "*"][..], vec![90]),
            (&["*Run2*2L_N_P250", "_*"][..], vec![70]),
            (&["*Run2*2L_N_P250", "", "_*"][..], vec![80]),
        ]
        .into_iter()
        .map(|(k, v)| (strings(k), v.into_iter().collect()))
        .collect();
        assert_eq!(table.by_shape, want);
        assert_eq!(table.for_group(&groups[0]), [70].into_iter().collect());
    }

    /// `first-last label [side]` per span, one string per tier, prefixed by the tier's name.
    fn render(t: &[Tier]) -> Vec<String> {
        t.iter()
            .map(|tier| {
                let spans: Vec<String> = tier
                    .brackets
                    .iter()
                    .map(|b| {
                        let side = if b.caption.is_empty() {
                            String::new()
                        } else {
                            format!(" side {}", b.caption)
                        };
                        format!("{}-{} {}{side}", b.bins.start(), b.bins.end(), b.text)
                    })
                    .collect();
                format!("{}: {}", tier.variable, spans.join("; "))
            })
            .collect()
    }

    fn check(
        group: &Pattern,
        all: &[Pattern],
        bins: &[&str],
        want_tiers: &[&str],
        want_title: &str,
    ) {
        let bins = strings(bins);
        let t = tiers(&bins, group, &risr_neighbours(all));
        assert_eq!(render(&t), want_tiers, "{}", group.name);
        assert_eq!(title(group, all, &t, &bins), want_title, "{}", group.name);
    }

    #[test]
    fn tiers_and_titles_spec_section_7() {
        let low = pattern(
            "Run2_2L_Bronze_0J_Low_PTISR_Mid_RISR",
            &[
                "*Run2*2L_Bronze_0J_P250_R8_*",
                "*Run2*2L_Bronze_0J_P250_R85_*",
            ],
        );
        let high = pattern(
            "Run2_2L_Bronze_0J_High_PTISR_Mid_RISR",
            &["*Run2*2L_Bronze_0J_P350_R8_*"],
        );
        let other = pattern(
            "other",
            &[
                "*Run2*2L_Bronze_0J_P250_R9_*",
                "*Run2*2L_Bronze_0J_P250_R95_*",
            ],
        );
        check(
            &low,
            &[low.clone(), high.clone(), other],
            &[
                "Bin_Run2_2L_Bronze_0J_P250_R8_Mlt15_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P250_R8_M15_30_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P250_R8_M30_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P250_R85_Mlt15_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P250_R85_M15_30_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P250_R85_M30_OS_ee",
            ],
            &[
                "Mperp: 1-1 [0,15] side M_{#perp}; 2-2 [15,30]; 3-3  > 30; 4-4 [0,15]; 5-5 [15,30]; 6-6  > 30",
                "RISR: 1-3 [0.8,0.85] side R_{ISR}; 4-6 [0.85,0.9]",
            ],
            "Run-2, 2L, Bronze, 0J, p_{T}^{ISR}: [250, 350]",
        );
        check(
            &low,
            std::slice::from_ref(&low),
            &[
                "Bin_Run2_2L_Bronze_0J_P250_R8_Mlt15_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P250_R85_Mlt15_OS_ee",
            ],
            &["RISR: 1-1 [0.8,0.85] side R_{ISR}; 2-2 [0.85,1]"],
            "Run-2, 2L, Bronze, 0J, p_{T}^{ISR} > 250",
        );
        check(
            &high,
            &[low.clone(), high.clone()],
            &[
                "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_SS",
            ],
            &[],
            "Run-2, 2L, Bronze, 0J, p_{T}^{ISR} > 350, R_{ISR} > 0.8",
        );
        let gold = pattern("Run2_3L_Gold", &["*Run2*3L_Gold_*"]);
        check(
            &gold,
            std::slice::from_ref(&gold),
            &[
                "Bin_Run2_3L_Gold_P200_R6_M30_OSOF",
                "Bin_Run2_3L_Gold_P200_R6_M30_OSSF",
                "Bin_Run2_3L_Gold_P200_R7_M30_OSSF",
                "Bin_Run2_3L_Gold_P300_R6_M30_OSSF",
                "Bin_Run2_3L_Gold_P300_R9_M30_OSSF",
            ],
            &[
                "RISR: 1-2 [0.6,0.7] side R_{ISR}; 3-3 [0.7,1]; 4-4 [0.6,0.9]; 5-5 [0.9,1]",
                "PTISR: 1-3 [200,300] side p_{T}^{ISR}; 4-5  > 300",
            ],
            "Run-2, 3L, Gold",
        );
        let all = pattern("Run2_Run3_all", &["*"]);
        check(
            &all,
            std::slice::from_ref(&all),
            &[
                "Bin_Run2_2L_Bronze_0J_P250_R8_M30_SS",
                "Bin_Run2_2L_Bronze_1J_P250_R8_M30_SS",
                "Bin_Run2_2L_Silver_0J_P250_R8_M30_SS",
                "Bin_Run2_3L_Bronze_0J_P250_R8_M30_SS",
                "Bin_Run3_2L_Bronze_0J_P250_R8_M30_SS",
                "Bin_Run3_2L_Bronze_Jincl_P250_R8_M30_SS",
            ],
            &[
                "Jets: 1-1 0J; 2-2 1J; 3-3 0J; 4-4 0J; 5-5 0J; 6-6 J-incl",
                "Quality: 1-2 Bronze; 3-3 Silver; 4-4 Bronze; 5-6 Bronze",
                "Lep: 1-3 2L; 4-4 3L; 5-6 2L",
                "Run: 1-4 Run 2; 5-6 Run 3",
            ],
            "",
        );
        let gold1j = pattern("Run2_2L_Gold_1J", &["*Run2*2L_Gold_1J_P250_R95_*"]);
        let one = std::slice::from_ref(&gold1j);
        check(
            &gold1j,
            one,
            &[
                "Bin_Run2_2L_Gold_1J_P250_R95_Mlt10_OS_ee",
                "Bin_Run2_2L_Gold_1J_P250_R95_Mlt10_SS",
                "Bin_Run2_2L_Gold_1J_P250_R95_M10_20_OS_ee",
                "Bin_Run2_2L_Gold_1J_P250_R95_M20_OS_ee",
                "Bin_Run2_2L_Gold_1J_P250_R95_M20_SS",
                "Bin_Run2_2L_Gold_1J_P250_R95_Btag",
            ],
            &["Mperp: 1-2 [0,10] side M_{#perp}; 3-3 [10,20]; 4-5  > 20; 6-6 b-tag"],
            "Run-2, 2L, Gold, 1J, p_{T}^{ISR} > 250, R_{ISR} > 0.95",
        );
        check(
            &gold1j,
            one,
            &[
                "Bin_Run2_2L_Gold_1J_P250_R95_Mlt10_OS_ee",
                "Bin_Run2_2L_Gold_1J_P250_R95_Btag",
            ],
            &["Mperp: 1-1 M_{#perp}  low side M_{#perp}; 2-2 b-tag"],
            "Run-2, 2L, Gold, 1J, p_{T}^{ISR} > 250, R_{ISR} > 0.95",
        );
        check(
            &gold1j,
            one,
            &[],
            &[],
            "Run-2, 2L, Gold, p_{T}^{ISR} > 250, R_{ISR} > 0.95",
        );
        let mixed = pattern("Run2_mixed", &["*Run2*"]);
        let one = std::slice::from_ref(&mixed);
        check(
            &mixed,
            one,
            &[
                "Bin_Run2_2L_Bronze_0J_P250_M30_SS",
                "Bin_Run2_2L_Bronze_0J_P350_R8_M30_SS",
                "Bin_Run2_2L_Bronze_0J_P350_R9_M30_SS",
            ],
            &[
                "RISR: 2-2 [0.8,0.9]; 3-3 [0.9,1]",
                "PTISR: 1-1 [250,350] side p_{T}^{ISR}; 2-3  > 350",
            ],
            "Run-2, 0J",
        );
        check(
            &mixed,
            one,
            &[
                "Bin_Run2_2L_Bronze_0J_P250_R8_Mlt_SS",
                "Bin_Run2_2L_Bronze_0J_P250_R8_SS",
                "Bin_Run2_2L_Bronze_0J_P250_R8_M600_SS",
                "Bin_Run2_Bronze_0J_P250_R8_M30_SS",
                "Bin_Run2_Bronze_0J_P250_R8_SS",
            ],
            &[
                "Mperp: 1-2 [500,600] side M_{#perp}; 3-3  > 600; 4-4 [30,500]; 5-5  > 500",
                "Lep: 1-3 2L; 4-5 101L",
            ],
            "Run-2, 0J",
        );
        check(
            &mixed,
            one,
            &[
                "Bin_Run2_2L_Bronze_0J_P250_R8_Mlt10_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P250_R8_Mlt10_SS",
                "Bin_Run2_2L_Bronze_0J_P250_R8_M10_20_OS_ee",
                "Bin_Run2_2L_Bronze_0J_P250_R8_M10_20_SS",
                "Bin_Run2_2L_Bronze_0J_P250_R8_M35_SS",
            ],
            &["Mperp: 1-2 [0,10] side M_{#perp}; 3-4 [10,35]; 5-5  > 35"],
            "Run-2, 0J",
        );
        let x = pattern("x", &["*"]);
        check(
            &x,
            std::slice::from_ref(&x),
            &[
                "Bin_Run2_2L_Gold_0J_P250_R8_M30_SS",
                "Bin_Run2_2L_0J_P250_R8_M30_SS",
                "Bin_Run3_2L_Gold_0J_P250_R8_M30_SS",
                "Bin_2L_0J_P250_R8_M30_SS",
            ],
            &["Run: 1-2 Run 2; 3-3 Run 3"],
            "0J",
        );
        let same = pattern("Run2_2L_Low_PTISR", &["*Run2*2L_P250_R8_*"]);
        check(
            &same,
            &[
                pattern("Run2_2L_Low_PTISR", &["*Run2*2L_P150_R8_*"]),
                same.clone(),
                pattern("Run2_2L_High_PTISR", &["*Run2*2L_P100_R8_*"]),
            ],
            &["Bin_Run2_2L_P250_R8_M30_SS"],
            &[],
            "Run-2, 2L, p_{T}^{ISR} > 150, R_{ISR} > 0.8",
        );
        let bin = ["Bin_Run2_2L_Gold_1J_P250_R8_M30_SS"];
        check(
            &pattern("Run3_Bronze_Gold_3L_x_12L_2Lx", &["*"]),
            &[],
            &[],
            &[],
            "Run-3, 3L, Gold",
        );
        check(
            &pattern("Run2_r", &["*Run2*_R8_*", "*Run2*_R80_*"]),
            &[],
            &bin,
            &[],
            "Run-2, 1J",
        );
        check(
            &pattern("Run2_r3", &["*Run2*_R123_*"]),
            &[],
            &bin,
            &[],
            "Run-2, 1J, R_{ISR} > 1.23",
        );
        check(
            &pattern("Run2Btag", &[]),
            &[],
            &bin,
            &[],
            "Run-2, 1J, b-tag",
        );
        check(
            &pattern("Run2_x_3L", &["*Run2*_2L_Bronze_0J_P250_R85_M30_*"]),
            &[],
            &bin,
            &[],
            "Run-2, 3L, 1J, R_{ISR} > 0.85",
        );
    }
}
