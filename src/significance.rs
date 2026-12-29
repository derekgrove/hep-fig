//! Expected significances per signal: the input of the significance figure.
//!
//! Read from:
//! - plain text (`Significance_datacards.txt`: one `<signal> <Z>` line per signal, up to 20 valid lines);
//! - single-set JSON (`{"<signal>": {"significance": Z, "q0": .., "best_r": ..}}` or `{"<signal>": Z}`);
//! - multi-set JSON (`significance_full.json`: `{"<combination>": {"<run>": {"<signal>": {"significance": Z, ..}}}}`,
//!   one figure per combination and run);
//! - Markdown tables (`SIGNIFICANCE.md`: `| Combination | Run | <signal> ... |`, `—` for missing entries).

use crate::json::Fields as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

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
    if !input.exists() {
        return Err(format!("{}: no such file or directory", input.display()));
    }
    if input.is_file() {
        return Ok(input.to_path_buf());
    }
    for name in [
        "Significance_datacards.txt",
        "significance_full.json",
        "SIGNIFICANCE.md",
    ] {
        let p = input.join(name);
        if p.is_file() {
            return Ok(p);
        }
    }
    Err(format!(
        "{}: found no Significance_datacards.txt, significance_full.json or SIGNIFICANCE.md here",
        input.display()
    ))
}

/// Read the significance sets of a file.
pub fn load(path: &Path) -> Result<Vec<Set>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let sets = match ext.as_str() {
        "json" => from_json(&text),
        "md" | "markdown" => from_markdown(&text),
        _ => Ok(vec![from_text(&text)]),
    }
    .map_err(|e| format!("{}: {e}", path.display()))?;
    if sets.iter().all(|s| s.points.is_empty()) {
        return Err(format!("{}: no significance values found", path.display()));
    }
    Ok(sets)
}

/// `Significance_datacards.txt`: `<signal> <Z>` per line, the first 20 good lines.
pub fn from_text(text: &str) -> Set {
    let mut points = Vec::new();
    for line in text.lines() {
        if points.len() >= MAX_SIGNALS {
            break;
        }
        let mut it = line.split_whitespace();
        let (Some(signal), Some(z)) = (it.next(), it.next()) else {
            continue;
        };
        // C++ `iss >> double` reads the leading number of the token
        let Some(z) = leading_number(z) else { continue };
        points.push(Point {
            signal: signal.to_string(),
            z,
            label: None,
        });
    }
    Set {
        name: String::new(),
        points,
    }
}

/// The number at the start of `s`, as `istream >> double` reads it.
fn leading_number(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut end = 0;
    let mut best = None;
    while end < b.len() {
        end += 1;
        if let Ok(v) = s[..end].parse::<f64>() {
            if !s[..end].ends_with(['e', 'E', '+', '-', '.']) || best.is_none() {
                best = Some(v);
            }
        } else if !matches!(b[end - 1], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-') {
            break;
        }
    }
    best.filter(|v: &f64| v.is_finite())
}

fn z_of(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Object(o) => o.f64_at("significance"),
        _ => None,
    }
}

/// Single-set `{signal: {significance, q0, best_r}}` or multi-set `{combination: {run: {signal: {..}}}}` JSON.
pub fn from_json(text: &str) -> Result<Vec<Set>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let top = v.as_object().ok_or("expected a JSON object")?;
    let is_point = |v: &Value| {
        v.as_object()
            .is_some_and(|o| o.contains_key("significance"))
            || v.is_number()
    };
    if top.values().all(is_point) {
        let points = top
            .iter()
            .filter_map(|(k, v)| {
                z_of(v).map(|z| Point {
                    signal: k.clone(),
                    z,
                    label: None,
                })
            })
            .collect();
        return Ok(vec![Set {
            name: String::new(),
            points,
        }]);
    }
    let mut sets = Vec::new();
    for (comb, runs) in top {
        let runs = runs
            .as_object()
            .ok_or(format!("\"{comb}\" is not an object of runs"))?;
        for (run, signals) in runs {
            let signals = signals
                .as_object()
                .ok_or(format!("\"{comb}\".\"{run}\" is not an object of signals"))?;
            let points = signals
                .iter()
                .filter_map(|(k, v)| {
                    z_of(v).map(|z| Point {
                        signal: k.clone(),
                        z,
                        label: None,
                    })
                })
                .collect();
            sets.push(Set {
                name: format!("{comb} {run}"),
                points,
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
    let cells = |l: &str| -> Vec<String> {
        let l = l.trim().trim_start_matches('|').trim_end_matches('|');
        l.split('|').map(|c| c.trim().to_string()).collect()
    };
    let mut lines = text
        .lines()
        .map(str::trim)
        .skip_while(|l| !l.starts_with('|'));
    let header = cells(lines.next().ok_or("no table (a line starting with |)")?);
    if header.len() < 3
        || !header[0].eq_ignore_ascii_case("combination")
        || !header[1].eq_ignore_ascii_case("run")
    {
        return Err("expected a table with columns | Combination | Run | <signal> ... |".into());
    }
    let mut sets = Vec::new();
    for l in lines.take_while(|l| l.starts_with('|')) {
        let row = cells(l);
        if row
            .iter()
            .all(|c| c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
        {
            continue; // the |---| rule
        }
        let points = header[2..]
            .iter()
            .zip(row.iter().skip(2))
            .filter_map(|(sig, cell)| {
                cell.parse::<f64>().ok().map(|z| Point {
                    signal: sig.clone(),
                    z,
                    label: Some(sig.clone()),
                })
            })
            .collect();
        sets.push(Set {
            name: format!("{} {}", row[0], row.get(1).map_or("", |s| s.as_str())),
            points,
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
