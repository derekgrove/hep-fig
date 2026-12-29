//! Expected significances per signal: the input of the significance figure.
//!
//! Read from:
//! - plain text (`Significance_datacards.txt`: one `<signal> <Z>` line per signal, up to 20 valid lines);
//! - single-set JSON (`{"<signal>": {"significance": Z, "q0": .., "best_r": ..}}` or `{"<signal>": Z}`);
//! - multi-set JSON (`significance_full.json`: `{"<combination>": {"<run>": {"<signal>": {"significance": Z, ..}}}}`,
//!   one figure per combination and run);
//! - Markdown tables (`SIGNIFICANCE.md`: `| Combination | Run | <signal> ... |`, `—` for missing entries).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::files;
use crate::json::Fields as _;

/// One signal's point.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// The signal's name as the input gives it.
    pub signal: String,
    pub z: f64,
    /// A display label given by the input itself (SIGNIFICANCE.md headers); `None`: the style makes one.
    pub label: Option<String>,
}

/// One figure's points.
#[derive(Debug, Clone, PartialEq)]
pub struct Set {
    /// Empty for a single-figure input; `<combination> <run>` for multi-set inputs.
    pub name: String,
    pub points: Vec<Point>,
}

/// Maximum number of signals read from a plain-text significance file.
pub const MAX_SIGNALS: usize = 20;

/// The file behind an input path (a file or a directory holding one of the supported significance files).
pub fn resolve(input: &Path) -> Result<PathBuf, String> {
    let names = [
        "Significance_datacards.txt",
        "significance_full.json",
        "SIGNIFICANCE.md",
    ];
    let nothing =
        "found no Significance_datacards.txt, significance_full.json or SIGNIFICANCE.md here";
    files::find(input, &names)?.ok_or_else(|| files::in_file(input, nothing))
}

/// Read the significance sets of a file.
pub fn load(path: &Path) -> Result<Vec<Set>, String> {
    let sets = files::read(path, |text| match files::extension(path).as_str() {
        "json" => from_json(text),
        "md" | "markdown" => from_markdown(text),
        _ => Ok(vec![from_text(text)]),
    })?;
    if sets.iter().all(|set| set.points.is_empty()) {
        return Err(files::in_file(path, "no significance values found"));
    }
    Ok(sets)
}

/// `Significance_datacards.txt`: `<signal> <Z>` per line, the first 20 good lines.
pub fn from_text(text: &str) -> Set {
    let point = |line: &str| {
        let mut words = line.split_whitespace();
        Some(Point {
            signal: words.next()?.to_string(),
            z: leading_number(words.next()?)?,
            label: None,
        })
    };
    Set {
        name: String::new(),
        points: text.lines().filter_map(point).take(MAX_SIGNALS).collect(),
    }
}

/// Parses a leading finite `f64` from `text`, matching C++ `istream >> double`.
fn leading_number(text: &str) -> Option<f64> {
    let in_number = |c: char| matches!(c, '0'..='9' | '.' | 'e' | 'E' | '+' | '-');
    let end = text.find(|c| !in_number(c)).unwrap_or(text.len());
    let number = (1..=end).rev().find_map(|end| text[..end].parse().ok());
    number.filter(|number: &f64| number.is_finite())
}

/// Extracts signal significance points from `{signal: Z}` or `{signal: {"significance": Z, ..}}`,
/// skipping entries without a numeric significance.
fn points_of(signals: &Map<String, Value>) -> Vec<Point> {
    let points = signals.iter().filter_map(|(signal, value)| {
        Some(Point {
            signal: signal.clone(),
            z: value.as_f64().or_else(|| value.f64_at("significance"))?,
            label: None,
        })
    });
    points.collect()
}

/// Single-set `{signal: {significance, q0, best_r}}` or multi-set `{combination: {run: {signal: {..}}}}` JSON.
pub fn from_json(text: &str) -> Result<Vec<Set>, String> {
    let json: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let top = json.as_object().ok_or("expected a JSON object")?;
    let is_point = |v: &Value| v.is_number() || v.get("significance").is_some();
    if top.values().all(is_point) {
        return Ok(vec![Set {
            name: String::new(),
            points: points_of(top),
        }]);
    }
    let mut sets = Vec::new();
    for (combination, runs) in top {
        let runs = runs
            .as_object()
            .ok_or_else(|| format!("\"{combination}\" is not an object of runs"))?;
        for (run, signals) in runs {
            let signals = signals.as_object().ok_or_else(|| {
                format!("\"{combination}\".\"{run}\" is not an object of signals")
            })?;
            sets.push(Set {
                name: format!("{combination} {run}"),
                points: points_of(signals),
            });
        }
    }
    if sets.is_empty() {
        return Err("expected combine-fit's {signal: {significance, ..}} or significance_full.json's {combination: {run: {signal: ..}}}".into());
    }
    Ok(sets)
}

/// Markdown table with header `| Combination | Run | <signal> ... |`.
pub fn from_markdown(text: &str) -> Result<Vec<Set>, String> {
    let cells = |line: &'_ str| -> Vec<String> {
        let line = line.trim_start_matches('|').trim_end_matches('|');
        line.split('|').map(|cell| cell.trim().into()).collect()
    };
    let mut lines = text
        .lines()
        .map(str::trim)
        .skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'));
    let header = cells(lines.next().ok_or("no table (a line starting with |)")?);
    let is_titled = |i: usize, title: &str| header[i].eq_ignore_ascii_case(title);
    if header.len() < 3 || !is_titled(0, "combination") || !is_titled(1, "run") {
        return Err("expected a table with columns | Combination | Run | <signal> ... |".into());
    }
    let is_rule = |line: &&str| line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '));
    let mut sets = Vec::new();
    for row in lines.filter(|line| !is_rule(line)).map(cells) {
        let signals = header.iter().zip(&row).skip(2);
        let points = signals.filter_map(|(signal, cell)| {
            Some(Point {
                signal: signal.clone(),
                z: cell.parse().ok()?,
                label: Some(signal.clone()),
            })
        });
        let run = row.get(1).map_or("", String::as_str);
        sets.push(Set {
            name: format!("{} {run}", row[0]),
            points: points.collect(),
        });
    }
    Ok(sets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_input() {
        let s = from_text(
            "sig_m300_m250 0.5185869755086171\n\nbad line\nX nan_or_text\nY 1.5e-2junk\n",
        );
        assert_eq!(s.points.len(), 2);
        assert_eq!(s.points[0].signal, "sig_m300_m250");
        assert!((s.points[0].z - 0.5185869755086171).abs() < 1e-15);
        assert!((s.points[1].z - 0.015).abs() < 1e-15);
        let many: String = (0..25).map(|i| format!("S{i} {i}\n")).collect();
        assert_eq!(from_text(&many).points.len(), MAX_SIGNALS);
    }

    #[test]
    fn single_and_multi_set_json() {
        let card = r#"{"sig_300_250": {"significance": 0.94, "q0": 0.886, "best_r": 1.0}, "sig_180": {"significance": 4.08, "q0": 16.6, "best_r": 1.0}}"#;
        let s = from_json(card).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].points.len(), 2);
        let full = r#"{"All regions": {"Run2": {"sig_300_250": {"significance": 0.94, "q0": 0.88, "best_r": 1.0}}, "Run3": {"sig_180": {"significance": 4.08, "q0": 16.6, "best_r": 1.0}}}, "2L0SJ": {"Run2": {}}}"#;
        let s = from_json(full).unwrap();
        let names: Vec<&str> = s.iter().map(|s| s.name.as_str()).collect();
        assert!(
            names.contains(&"All regions Run2")
                && names.contains(&"All regions Run3")
                && names.contains(&"2L0SJ Run2")
        );
        assert!(from_json("[1, 2]").is_err());
    }

    #[test]
    fn markdown_table_input() {
        let md = "# title\n\ntext\n\n| Combination | Run | Signal A (180) | Signal B (300/250) |\n|---|---|---|---|\n| All regions | Run2 | — | 0.941 |\n| All regions | Run3 | 4.080 | 2.116 |\n\nmore text\n";
        let s = from_markdown(md).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "All regions Run2");
        assert_eq!(
            s[0].points,
            vec![Point {
                signal: "Signal B (300/250)".into(),
                z: 0.941,
                label: Some("Signal B (300/250)".into())
            }]
        );
        assert_eq!(s[1].points.len(), 2);
        assert!(from_markdown("| a | b |\n").is_err());
    }
}
