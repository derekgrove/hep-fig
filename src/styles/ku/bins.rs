//! What CascadesCombine reads from its channel names: the left-to-right order, the per-bin tick labels, the
//! bracketed tiers under the ratio pad and the header text. A port of PlottingHelpers.h (CascadesCombine 60032a6):
//! `BinTokens`, `SortBinNames`, `BinLabels::ShortBinLabel`, `BuildRISRNeighborMap`, `BuildBracketTiers` and
//! `BuildGroupTitle`.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::groups::Pattern;

/// The sort key of a channel name (`BinTokens::BinKey`).
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub run: i32,
    pub lep: i32,
    pub quality: i32,
    pub jets: i32,
    pub ptisr: i32,
    pub risr: i32,
    pub mperp: f64,
    pub flavor: i32,
    pub raw: String,
}

/// The first number after `prefix` in `s` (`regex_search(s, prefix(\d+))`).
fn number_after(s: &str, prefix: &str) -> Option<(usize, String)> {
    let mut from = 0;
    while let Some(p) = s[from..].find(prefix) {
        let at = from + p + prefix.len();
        let digits: String = s[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return Some((at, digits));
        }
        from += p + 1;
    }
    None
}

/// `_R(\d{n})(?:[^\d]|$)`: an R token with exactly `n` digits.
fn r_token(s: &str, n: usize) -> Option<i32> {
    let mut from = 0;
    while let Some(p) = s[from..].find("_R") {
        let at = from + p + 2;
        let digits: String = s[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() == n {
            return digits.parse().ok();
        }
        from += p + 1;
    }
    None
}

/// Every `_R<digits>` token (followed by a non-digit or the end) in `s`: (start, end, value).
fn r_tokens(s: &str) -> Vec<(usize, usize, i32)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(p) = s[from..].find("_R") {
        let at = from + p + 2;
        let digits: String = s[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            out.push((from + p, at + digits.len(), digits.parse().unwrap_or(0)));
            from = at + digits.len();
        } else {
            from += p + 1;
        }
    }
    out
}

pub fn key(bin: &str) -> Key {
    let run = if bin.contains("Run3") { 1 } else if bin.contains("Run2") { 0 } else { 99 };
    let b = bin.as_bytes();
    let lep = (0..b.len().saturating_sub(3))
        .find(|&i| b[i] == b'_' && b[i + 1].is_ascii_digit() && b[i + 2] == b'L' && b[i + 3] == b'_')
        .map_or(99, |i| (b[i + 1] - b'0') as i32 - 2);
    let quality = if bin.contains("Bronze") {
        0
    } else if bin.contains("Silver") {
        1
    } else if bin.contains("Gold") {
        2
    } else {
        99
    };
    let jets = if bin.contains("0J") { 0 } else if bin.contains("1J") { 1 } else { 2 };
    let ptisr = number_after(bin, "_P").and_then(|(_, d)| d.parse().ok()).unwrap_or(9999);
    let risr = r_token(bin, 2).or_else(|| r_token(bin, 1).map(|v| v * 10)).unwrap_or(999);
    let mperp = if bin.contains("Btag") {
        1e6
    } else if number_after(bin, "_Mlt").is_some() {
        0.0
    } else {
        // _M(\d+)_(\d+) gives the low edge, else _M(\d+) followed by _ or the end
        let mut from = 0;
        let mut found = None;
        let mut single = None;
        while let Some(p) = bin[from..].find("_M") {
            let at = from + p + 2;
            let d: String = bin[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if !d.is_empty() {
                let after = &bin[at + d.len()..];
                let v: f64 = d.parse().unwrap_or(0.0);
                if found.is_none() && after.starts_with('_') && after[1..].starts_with(|c: char| c.is_ascii_digit()) {
                    found = Some(v);
                }
                if single.is_none() && (after.is_empty() || after.starts_with('_')) {
                    single = Some(v);
                }
            }
            from += p + 1;
        }
        found.or(single).unwrap_or(500.0)
    };
    let flavor = [
        ("OS_ee", 0),
        ("OS_emu", 1),
        ("OS_mumu", 2),
        ("OSOFa", 3),
        ("OSO", 3),
        ("OSSFa", 4),
        ("OSSF", 4),
        ("OS_", 5),
        ("SSa", 6),
        ("SS", 6),
        ("Btag", 7),
    ]
    .iter()
    .find(|(t, _)| bin.contains(t))
    .map_or(8, |(_, r)| *r);
    Key { run, lep, quality, jets, ptisr, risr, mperp, flavor, raw: bin.to_string() }
}

/// `BinTokens::KeyLess`.
fn less(a: &Key, b: &Key) -> std::cmp::Ordering {
    (a.run, a.lep, a.quality, a.jets, a.ptisr, a.risr)
        .cmp(&(b.run, b.lep, b.quality, b.jets, b.ptisr, b.risr))
        .then(a.mperp.partial_cmp(&b.mperp).unwrap_or(std::cmp::Ordering::Equal))
        .then(a.flavor.cmp(&b.flavor))
        .then(a.raw.cmp(&b.raw))
}

/// `SortBinNames`: run, leptons, quality, jets, PTISR, RISR, M-perp, flavour, then the name.
pub fn sort(bins: &mut [String]) {
    bins.sort_by(|a, b| less(&key(a), &key(b)));
}

/// `BinLabels::ShortBinLabel`: the tick label of one bin.
pub fn short_label(bin: &str) -> String {
    if bin.contains("Btag") {
        return "b-tag".into();
    }
    let flav = [
        ("OS_ee", "e^{+}e^{-}"),
        ("OS_emu", "e^{#pm}#mu^{#mp}"),
        ("OS_mumu", "#mu^{+}#mu^{-}"),
        ("OSOFa", "e^{#pm}#mu^{#mp}"),
        ("OSSFa", "#it{l}^{+}#it{l}^{-}"),
        ("OS_", "#it{l}^{+}#it{l}^{-}"),
        ("SSa", "#it{l}^{#pm}#it{l}^{#pm}"),
        ("SS", "#it{l}^{#pm}#it{l}^{#pm}"),
        ("_31", "Lep Split 3+1"),
        ("_22", "Lep Split 2+2"),
    ];
    flav.iter().find(|(t, _)| bin.contains(t)).map_or(bin.to_string(), |(_, l)| l.to_string())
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

/// One span of bins under one bracket (1-based, inclusive).
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub first: usize,
    pub last: usize,
    pub label: String,
    pub side: String,
}

/// The bracket tiers, innermost (M-perp) first, and which variable each one is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tiers {
    pub tiers: Vec<Vec<Span>>,
    pub names: Vec<&'static str>,
}

/// `BuildRISRNeighborMap`: every R value seen in the YAML for each include pattern shape (R token replaced).
pub fn risr_neighbours(groups: &[Pattern]) -> BTreeMap<String, BTreeSet<i32>> {
    let mut out: BTreeMap<String, BTreeSet<i32>> = BTreeMap::new();
    for g in groups {
        for inc in &g.include {
            let toks = r_tokens(inc);
            if let Some(&(_, _, raw)) = toks.first() {
                let v = if raw < 10 { raw * 10 } else { raw };
                out.entry(r_shape(inc)).or_default().insert(v);
            }
        }
    }
    out
}

fn r_shape(s: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (a, b, _) in r_tokens(s) {
        out.push_str(&s[last..a]);
        out.push_str("_R{X}");
        last = b;
    }
    out.push_str(&s[last..]);
    out
}

fn all_same(spans: &[Span]) -> bool {
    spans.len() <= 1 || spans.iter().all(|s| s.label == spans[0].label)
}

/// Consecutive runs of bins for which `same(i-1, i)` holds: (first, last) 1-based.
fn runs(n: usize, same: impl Fn(usize, usize) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=n {
        if i == n || !same(i - 1, i) {
            out.push((start + 1, i));
            start = i;
        }
    }
    out
}

/// `BuildBracketTiers`.
pub fn tiers(bins: &[String], group: &Pattern, neighbours: &BTreeMap<String, BTreeSet<i32>>) -> Tiers {
    let n = bins.len();
    let mut out = Tiers::default();
    if n == 0 {
        return out;
    }
    let k: Vec<Key> = bins.iter().map(|b| key(b)).collect();
    let parent_r = |a: &Key, b: &Key| a.run == b.run && a.lep == b.lep && a.quality == b.quality && a.jets == b.jets && a.ptisr == b.ptisr;
    let parent_m = |a: &Key, b: &Key| parent_r(a, b) && a.risr == b.risr;

    // M-perp
    {
        let raw = runs(n, |a, b| parent_m(&k[a], &k[b]) && k[a].mperp == k[b].mperp);
        let mut spans = Vec::new();
        for (s, &(first, last)) in raw.iter().enumerate() {
            let cur = &k[first - 1];
            let next = k
                .iter()
                .enumerate()
                .filter(|(i, o)| *i != first - 1 && parent_m(cur, o) && o.mperp > cur.mperp)
                .map(|(_, o)| o.mperp as i64)
                .min()
                .unwrap_or(999_999);
            let has_next = next > 0 && (next as f64) < 1e5;
            let label = if cur.mperp >= 1e5 {
                "b-tag".to_string()
            } else if cur.mperp == 0.0 {
                if has_next { format!("[0,{next}]") } else { "M_{#perp}  low".into() }
            } else {
                let lo = cur.mperp as i64;
                if has_next { format!("[{lo},{next}]") } else { format!(" > {lo}") }
            };
            spans.push(Span { first, last, label, side: if s == 0 { "M_{#perp}".into() } else { String::new() } });
        }
        if !all_same(&spans) {
            out.tiers.push(spans);
            out.names.push("Mperp");
        }
    }
    // R_ISR
    {
        let raw = runs(n, |a, b| parent_r(&k[a], &k[b]) && k[a].risr == k[b].risr);
        let yaml_next = |max: i32| -> Option<i32> {
            let mut all = BTreeSet::new();
            for inc in &group.include {
                if !r_tokens(inc).is_empty() {
                    if let Some(set) = neighbours.get(&r_shape(inc)) {
                        all.extend(set.iter().copied());
                    }
                }
            }
            all.range(max + 1..).next().copied()
        };
        let mut spans = Vec::new();
        for (s, &(first, last)) in raw.iter().enumerate() {
            let cur = &k[first - 1];
            let lo = cur.risr;
            if lo >= 999 {
                continue;
            }
            let next = k
                .iter()
                .enumerate()
                .filter(|(i, o)| *i != first - 1 && parent_r(cur, o) && o.risr > cur.risr)
                .map(|(_, o)| o.risr)
                .min()
                .unwrap_or(999);
            let hi = if next < 999 {
                next as f64 / 100.0
            } else {
                yaml_next(lo).filter(|v| *v > 0).map_or(1.0, |v| v as f64 / 100.0)
            };
            spans.push(Span {
                first,
                last,
                label: format!("[{},{}]", g6(lo as f64 / 100.0), g6(hi)),
                side: if s == 0 { "R_{ISR}".into() } else { String::new() },
            });
        }
        if !all_same(&spans) {
            out.tiers.push(spans);
            out.names.push("RISR");
        }
    }
    // p_T^ISR
    {
        let raw = runs(n, |a, b| {
            let (x, y) = (&k[a], &k[b]);
            x.run == y.run && x.lep == y.lep && x.quality == y.quality && x.jets == y.jets && x.ptisr == y.ptisr
        });
        let mut spans = Vec::new();
        for (s, &(first, last)) in raw.iter().enumerate() {
            let lo = k[first - 1].ptisr;
            if lo >= 9999 {
                continue;
            }
            let label = match raw.get(s + 1) {
                Some(&(nf, _)) if k[nf - 1].ptisr < 9999 && {
                    let (a, b) = (&k[first - 1], &k[nf - 1]);
                    a.run == b.run && a.lep == b.lep && a.quality == b.quality && a.jets == b.jets
                } =>
                {
                    format!("[{lo},{}]", k[nf - 1].ptisr)
                }
                _ => format!(" > {lo}"),
            };
            spans.push(Span { first, last, label, side: if s == 0 { "p_{T}^{ISR}".into() } else { String::new() } });
        }
        if !all_same(&spans) {
            out.tiers.push(spans);
            out.names.push("PTISR");
        }
    }
    // jets, quality, leptons, run
    type Label = fn(&Key) -> String;
    type Same = fn(&Key, &Key) -> bool;
    let simple: [(&'static str, Label, Same); 4] = [
        (
            "Jets",
            |k| match k.jets {
                0 => "0J".into(),
                1 => "1J".into(),
                2 => "J-incl".into(),
                _ => String::new(),
            },
            |a, b| a.run == b.run && a.lep == b.lep && a.quality == b.quality && a.jets == b.jets,
        ),
        (
            "Quality",
            |k| match k.quality {
                0 => "Bronze".into(),
                1 => "Silver".into(),
                2 => "Gold".into(),
                _ => String::new(),
            },
            |a, b| a.run == b.run && a.lep == b.lep && a.quality == b.quality,
        ),
        ("Lep", |k| format!("{}L", k.lep + 2), |a, b| a.run == b.run && a.lep == b.lep),
        (
            "Run",
            |k| match k.run {
                0 => "Run 2".into(),
                1 => "Run 3".into(),
                _ => String::new(),
            },
            |a, b| a.run == b.run,
        ),
    ];
    for (name, label, same) in simple {
        let spans: Vec<Span> = runs(n, |a, b| same(&k[a], &k[b]))
            .into_iter()
            .map(|(first, last)| Span { first, last, label: label(&k[first - 1]), side: String::new() })
            .filter(|s| !s.label.is_empty())
            .collect();
        if !all_same(&spans) {
            out.tiers.push(spans);
            out.names.push(name);
        }
    }
    out
}

/// The first `_P<digits>` value in a group's include patterns (`ExtractPTISRBoundary`).
fn ptisr_boundary(p: &Pattern) -> Option<i32> {
    p.include.iter().find_map(|inc| number_after(inc, "_P").and_then(|(_, d)| d.parse().ok()))
}

/// `BuildGroupTitle`: the header text, e.g. "Run-2, 2L, Bronze, 0J, p_{T}^{ISR} > 350".
pub fn title(group: &Pattern, all: &[Pattern], tiers: &Tiers, bins: &[String]) -> String {
    let bracketed: HashSet<&str> = tiers.names.iter().copied().collect();
    let nm = group.name.as_str();
    let mut parts: Vec<String> = Vec::new();
    if !bracketed.contains("Run") {
        if nm.contains("Run3") {
            parts.push("Run-3".into());
        } else if nm.contains("Run2") {
            parts.push("Run-2".into());
        }
    }
    if !bracketed.contains("Lep") {
        // _(\d)L(?:_|$)
        let b = nm.as_bytes();
        if let Some(i) = (0..b.len().saturating_sub(2))
            .find(|&i| b[i] == b'_' && b[i + 1].is_ascii_digit() && b[i + 2] == b'L' && (i + 3 == b.len() || b[i + 3] == b'_'))
        {
            parts.push(format!("{}L", b[i + 1] as char));
        }
    }
    if !bracketed.contains("Quality") {
        for q in ["Gold", "Silver", "Bronze"] {
            if nm.contains(q) {
                parts.push(q.into());
                break;
            }
        }
    }
    if !bracketed.contains("Jets") {
        let mut seen = BTreeSet::new();
        for b in bins {
            if b.contains("0J") {
                seen.insert("0J");
            } else if b.contains("1J") {
                seen.insert("1J");
            } else if b.contains("Jincl") {
                seen.insert("J-incl");
            }
        }
        if seen.len() == 1 {
            parts.push(seen.into_iter().next().unwrap_or_default().into());
        }
    }
    if !bracketed.contains("PTISR") {
        let own = all.iter().find(|p| p.name == nm).and_then(ptisr_boundary).unwrap_or(-1);
        let partner_name = if nm.contains("Low_PTISR") {
            nm.replace("Low_PTISR", "High_PTISR")
        } else if nm.contains("High_PTISR") {
            nm.replace("High_PTISR", "Low_PTISR")
        } else {
            String::new()
        };
        let partner = all.iter().find(|p| p.name == partner_name).and_then(ptisr_boundary).unwrap_or(-1);
        if own > 0 && partner > 0 && own < partner {
            parts.push(format!("p_{{T}}^{{ISR}}: [{own}, {partner}]"));
        } else if own > 0 {
            parts.push(format!("p_{{T}}^{{ISR}} > {own}"));
        }
    }
    if !bracketed.contains("RISR") {
        let seen: BTreeSet<i32> = group.include.iter().flat_map(|inc| r_tokens(inc).into_iter().map(|t| t.2)).collect();
        if seen.len() == 1 {
            let v = *seen.iter().next().unwrap_or(&0);
            let r = if v >= 10 { v as f64 / 100.0 } else { v as f64 / 10.0 };
            parts.push(format!("R_{{ISR}} > {}", g6(r)));
        }
    }
    if nm.contains("Btag") {
        parts.push("b-tag".into());
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_labels() {
        let mut bins: Vec<String> = [
            "Bin_Run2_2L_Bronze_0J_P350_R85_M30_OS_ee",
            "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_SS",
            "Bin_Run2_2L_Bronze_0J_P350_R8_M15_30_OS_emu",
            "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_OS_ee",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        sort(&mut bins);
        assert_eq!(bins[0], "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_OS_ee");
        assert_eq!(bins[1], "Bin_Run2_2L_Bronze_0J_P350_R8_Mlt15_SS");
        assert_eq!(bins[3], "Bin_Run2_2L_Bronze_0J_P350_R85_M30_OS_ee");
        assert_eq!(short_label(&bins[1]), "#it{l}^{#pm}#it{l}^{#pm}");
        assert_eq!(g6(0.85), "0.85");
        assert_eq!(g6(1.0), "1");
        assert_eq!(key("Bin_Run2_2L_Bronze_0J_P250_R75_M20_30_OS_ee").mperp, 20.0);
        assert_eq!(key("Bin_Run2_2L_Silver_R7_M35_OS_mumu").mperp, 35.0);
    }
}
