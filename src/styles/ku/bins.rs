//! What the KU stack figures read from channel names: the left-to-right order, the per-bin tick labels, the
//! bracketed tiers under the ratio pad and the header text.
//!
//! The rules (CascadesCombine's channel naming) are to be written clean-room from the behaviour specification
//! `docs/cleanroom/bins_and_brackets.md`; the functions below are stubs until then.

use std::collections::{BTreeMap, BTreeSet};

use crate::groups::Pattern;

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

/// Clean-room stub (channel order): `docs/cleanroom/bins_and_brackets.md` sections 1 and 2.
pub fn sort(_bins: &mut [String]) {
    todo!("clean-room rewrite: docs/cleanroom/bins_and_brackets.md")
}

/// Clean-room stub (tick label of a bin): `docs/cleanroom/bins_and_brackets.md` section 3.
pub fn short_label(_bin: &str) -> String {
    todo!("clean-room rewrite: docs/cleanroom/bins_and_brackets.md")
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

/// Clean-room stub (RISR neighbour table): `docs/cleanroom/bins_and_brackets.md` section 5.
pub fn risr_neighbours(_groups: &[Pattern]) -> BTreeMap<String, BTreeSet<i32>> {
    todo!("clean-room rewrite: docs/cleanroom/bins_and_brackets.md")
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

/// Clean-room stub (bracket tiers): `docs/cleanroom/bins_and_brackets.md` section 4.
pub fn tiers(_bins: &[String], _group: &Pattern, _neighbours: &BTreeMap<String, BTreeSet<i32>>) -> Tiers {
    todo!("clean-room rewrite: docs/cleanroom/bins_and_brackets.md")
}

/// Clean-room stub (figure header): `docs/cleanroom/bins_and_brackets.md` section 6.
pub fn title(_group: &Pattern, _all: &[Pattern], _tiers: &Tiers, _bins: &[String]) -> String {
    todo!("clean-room rewrite: docs/cleanroom/bins_and_brackets.md")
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
    }
}
