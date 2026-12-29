//! Per-bin, per-process yields and 2D yield tables for each channel group.
//!
//! Input JSON layout (`flattened.json` / `yields.json`):
//! `{"<bin>": {"<process>": {"nominal": [raw events, weighted yield, stat error], "systematics": {..}}}}`.
//!
//! Tables place a group's bins left to right in name order and merge processes per bin by the group file's merge rules
//! (first matching rule wins; yields add, errors add in quadrature). A process is classified as data if its name
//! contains `data`/`Data`, signal if it matches `--signal` patterns (or the default generic signal naming rules in
//! [`crate::stack::is_signal`]), and background otherwise. Rows from bottom to top are signals, data, `"Total Bkg"`
//! and backgrounds, each in name order (`Z_bi`: `"Total Bkg"` then signals). When data is present in the input,
//! signals are omitted and no `Z_bi` table is produced.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::groups::Groups;
use crate::json::Fields as _;
use crate::stats::z_bi;

/// One process in one bin.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Yield {
    /// Unweighted events.
    pub raw: f64,
    /// Weighted yield.
    pub value: f64,
    /// Its statistical error.
    pub error: f64,
}

/// Every bin's yields by process.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Yields {
    pub bins: BTreeMap<String, BTreeMap<String, Yield>>,
    /// Some process name has `data` or `Data` in it.
    pub has_data: bool,
}

/// The table kinds, in the order the framework makes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Yield,
    SoB,
    SoverSqrtB,
    Effective,
    Zbi,
    Raw,
}

impl Mode {
    pub const ALL: [Mode; 6] = [
        Mode::Yield,
        Mode::SoB,
        Mode::SoverSqrtB,
        Mode::Effective,
        Mode::Zbi,
        Mode::Raw,
    ];

    /// The framework's name (used in file names).
    pub fn name(self) -> &'static str {
        match self {
            Mode::Yield => "yield",
            Mode::SoB => "SoB",
            Mode::SoverSqrtB => "SoverSqrtB",
            Mode::Effective => "effective",
            Mode::Zbi => "Zbi",
            Mode::Raw => "raw",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        Mode::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(s))
    }

    /// Drawn with a logarithmic colour scale.
    pub fn log(self) -> bool {
        matches!(self, Mode::Yield | Mode::Raw | Mode::Effective)
    }
}

/// What a row of the table is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Signal,
    Data,
    Total,
    /// User-defined summary row (`--sum-row` or `sum_rows` in labels JSON).
    Sum,
    Background,
}

impl Kind {
    /// Whether this row is a summary / subtotal row (drawn bold with horizontal divider rules).
    pub fn is_summary(self) -> bool {
        matches!(self, Kind::Total | Kind::Sum)
    }
}

/// A configurable summary row inserted anywhere into a 2D table.
///
/// Sums all matching processes (or, when `include` is empty, every non-summary row visually above it
/// since the preceding summary row). Yields and raw counts add using the table's [`Summation`],
/// errors add in quadrature, and the table's [`Mode`] formula is applied to the merged values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SumRow {
    /// Display name of the summary row (e.g. `"Prompt Bkg"`, `"Subtotal"`, `"Total Bkg"`).
    pub name: String,
    /// Optional wildcard patterns (`*`, `?`) selecting processes to sum. Empty = sum all non-summary
    /// rows visually above this row since the preceding summary row.
    pub include: Vec<String>,
    /// Optional placement in top-to-bottom visual order: insert immediately below the row matching
    /// this process name (or `"bottom"` for the bottom of the table). When `None`, placed below the
    /// last matched process (or below all backgrounds when `include` is empty).
    pub after: Option<String>,
}

impl SumRow {
    /// Parse a CLI `--sum-row` specification:
    /// - `NAME` (sum rows above since previous summary row)
    /// - `NAME@AFTER` (sum rows above since previous summary row, inserted below `AFTER`)
    /// - `NAME=PAT1,PAT2` (sum matching processes, inserted below the last matched row)
    /// - `NAME=PAT1,PAT2@AFTER` (sum matching processes, inserted below `AFTER`)
    pub fn parse(spec: &str) -> Result<SumRow, String> {
        let s = spec.trim();
        if s.is_empty() {
            return Err("--sum-row cannot be empty".into());
        }
        let (main, after) = match s.rsplit_once('@') {
            Some((lhs, rhs)) if !rhs.trim().is_empty() => {
                (lhs.trim(), Some(rhs.trim().to_string()))
            }
            _ => (s, None),
        };
        let (name, include) = match main.split_once('=') {
            Some((n, pats)) => {
                let name = n.trim();
                if name.is_empty() {
                    return Err(format!("--sum-row '{spec}': missing row name before '='"));
                }
                let include: Vec<String> = pats
                    .split(',')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(String::from)
                    .collect();
                (name.to_string(), include)
            }
            None => (main.to_string(), Vec::new()),
        };
        if name.is_empty() {
            return Err(format!("--sum-row '{spec}': missing row name"));
        }
        Ok(SumRow {
            name,
            include,
            after,
        })
    }
}

/// One row of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The process name ("Total Bkg" for the total).
    pub name: String,
    pub kind: Kind,
    /// One value per bin.
    pub values: Vec<f64>,
}

/// One table: a group's bins (left to right) against its processes (bottom to top).
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub group: String,
    pub mode: Mode,
    pub bins: Vec<String>,
    pub rows: Vec<Row>,
    /// The colour-scale range the framework fixes (Z_bi: 0.9 x the smallest to 1.1 x the largest signal Z_bi).
    pub z_range: Option<(f64, f64)>,
}

/// The relative background uncertainty of the Z_bi tables (3%).
pub const ZBI_UNCERTAINTY: f64 = 0.03;

/// The yields file behind an input path, and (for a run directory) its groups config and logged luminosity.
pub struct Found {
    pub yields: PathBuf,
    pub groups: Option<PathBuf>,
    pub lumi: Option<i64>,
}

pub fn resolve(input: &Path) -> Result<Found, String> {
    if !input.exists() {
        return Err(format!("{}: no such file or directory", input.display()));
    }
    if input.is_file() {
        return Ok(Found {
            yields: input.to_path_buf(),
            groups: None,
            lumi: None,
        });
    }
    let flat = input.join("flattened.json");
    if !flat.is_file() {
        let mine: Vec<String> = std::fs::read_dir(input)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| n.starts_with("yields_") && n.ends_with(".json"))
                    .collect()
            })
            .unwrap_or_default();
        return Err(if mine.is_empty() {
            format!("{}: no flattened.json found in directory", input.display())
        } else {
            format!(
                "{}: pass one of the yields files: {}",
                input.display(),
                mine.join(", ")
            )
        });
    }
    let groups = std::fs::read_dir(input.join("configs"))
        .ok()
        .and_then(|entries| {
            let mut v: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.contains("FDpattern") && (n.ends_with(".yaml") || n.ends_with(".yml"))
                    })
                })
                .collect();
            v.sort();
            v.into_iter().next()
        });
    Ok(Found {
        yields: flat,
        groups,
        lumi: run_lumi(input),
    })
}

/// Optional `-l`/`--lumi` value recorded in a run directory's `*.debug` log.
fn run_lumi(dir: &Path) -> Option<i64> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "debug"))
        .collect();
    logs.sort();
    for log in logs {
        let text = std::fs::read_to_string(&log).ok()?;
        for line in text
            .lines()
            .filter(|l| l.contains(" -l ") || l.contains(" --lumi "))
        {
            let mut words = line.split_whitespace();
            while let Some(w) = words.next() {
                if w == "-l" || w == "--lumi" {
                    let v = words.next()?;
                    let digits: String = v
                        .chars()
                        .take_while(|c| c.is_ascii_digit() || *c == '-')
                        .collect();
                    return digits.parse().ok();
                }
            }
        }
    }
    None
}

/// Read a `flattened.json`-layout file, rounding yields to single precision (`TH1F` compatibility).
pub fn load(path: &Path) -> Result<Yields, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Read a `flattened.json`-layout file keeping every number as written in double precision.
pub fn load_exact(path: &Path) -> Result<Yields, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_as(&text, false).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse(text: &str) -> Result<Yields, String> {
    parse_as(text, true)
}

/// `single`: round the contents to single precision.
fn parse_as(text: &str, single: bool) -> Result<Yields, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let top = v
        .as_object()
        .ok_or("expected {\"<bin>\": {\"<process>\": {\"nominal\": [raw, yield, error]}}}")?;
    let mut y = Yields::default();
    for (bin, procs) in top {
        let Some(procs) = procs.as_object() else {
            continue;
        };
        let entry = y.bins.entry(bin.clone()).or_default();
        for (proc, values) in procs {
            if proc.contains("data") || proc.contains("Data") {
                y.has_data = true;
            }
            let nominal = values.array_at("nominal");
            let Some(n) = nominal.filter(|n| n.len() >= 3) else {
                eprintln!("hep-fig: {bin} : {proc}: no [raw, yield, error] nominal; skipped");
                continue;
            };
            let num = |i: usize| n[i].as_f64().unwrap_or(0.0);
            // TH1F compatibility keeps contents in single precision and errors in double
            let content = |v: f64| if single { f32_(v) } else { v };
            entry.insert(
                proc.clone(),
                Yield {
                    raw: content(num(0)),
                    value: content(num(1)),
                    error: num(2),
                },
            );
        }
    }
    if y.bins.is_empty() {
        return Err("no bins".into());
    }
    Ok(y)
}

fn f32_(v: f64) -> f64 {
    v as f32 as f64
}

/// The kind of a (merged) process name under the default naming rules.
pub fn kind(name: &str) -> Kind {
    kind_with(name, &[])
}

/// The kind of a (merged) process name given optional `--signal` wildcard patterns.
pub fn kind_with(name: &str, signals: &[String]) -> Kind {
    if crate::stack::is_signal_with(name, signals) {
        Kind::Signal
    } else if name.contains("data") || name.contains("Data") {
        Kind::Data
    } else {
        Kind::Background
    }
}

/// One group's merged yields: bins in name order, every merged process in every bin (zero where absent).
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub bins: Vec<String>,
    /// process -> one yield per bin
    pub processes: BTreeMap<String, Vec<Yield>>,
}

/// The groups of `groups` that have bins in `y`, merged as the framework merges them (a later group with the same
/// name replaces an earlier one), in name order.
pub fn group(y: &Yields, groups: &Groups) -> Vec<Group> {
    let mut out: BTreeMap<String, Group> = BTreeMap::new();
    for g in &groups.groups {
        let bins: Vec<String> = y
            .bins
            .keys()
            .filter(|b| g.has_channel(b))
            .cloned()
            .collect();
        if bins.is_empty() {
            continue;
        }
        let merged: Vec<BTreeMap<String, Yield>> =
            bins.iter().map(|b| merge(&y.bins[b], groups)).collect();
        let names: BTreeSet<&String> = merged.iter().flat_map(|m| m.keys()).collect();
        let processes = names
            .into_iter()
            .map(|p| {
                (
                    p.clone(),
                    merged
                        .iter()
                        .map(|m| m.get(p).copied().unwrap_or_default())
                        .collect(),
                )
            })
            .collect();
        out.insert(
            g.name.clone(),
            Group {
                name: g.name.clone(),
                bins,
                processes,
            },
        );
    }
    out.into_values().collect()
}

/// `MergeProcessesInBin`: rules in order, each taking the processes no earlier rule took; a rule's result replaces
/// an earlier one of the same name, and an unmerged process replaces a merged one of its name.
fn merge(bin: &BTreeMap<String, Yield>, groups: &Groups) -> BTreeMap<String, Yield> {
    let mut out: BTreeMap<String, Yield> = BTreeMap::new();
    let mut taken: BTreeSet<&String> = BTreeSet::new();
    for rule in &groups.merges {
        let matches: Vec<&String> = bin
            .keys()
            .filter(|p| !taken.contains(p) && rule.takes_process(p))
            .collect();
        if matches.is_empty() {
            continue;
        }
        let mut m = Yield::default();
        for p in &matches {
            let y = bin[*p];
            m.raw += y.raw;
            m.value += y.value;
            m.error = m.error.hypot(y.error);
        }
        // the merged contents go back into TH1F histograms
        m.raw = f32_(m.raw);
        m.value = f32_(m.value);
        out.insert(rule.name.clone(), m);
        taken.extend(matches);
    }
    for (p, y) in bin {
        if !taken.contains(p) {
            out.insert(p.clone(), *y);
        }
    }
    out
}

/// `num / den`, or 0 unless `den` is positive.
fn ratio(num: f64, den: f64) -> f64 {
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}

/// The effective number of unweighted events, (y/σ)², or 0 without a usable error.
fn effective(y: f64, sigma: f64) -> f64 {
    let r = y / sigma;
    if sigma > 0.0 && r.is_finite() {
        r * r
    } else {
        0.0
    }
}

impl Mode {
    /// What a table of this kind shows for a row of `kind` with yield `y` (error `sigma`) in a bin whose background
    /// total is `b`.
    fn entry(self, kind: Kind, y: f64, sigma: f64, b: f64) -> f64 {
        match (self, kind) {
            (Mode::Yield | Mode::Raw, _)
            | (Mode::Zbi, Kind::Total | Kind::Sum)
            | (Mode::SoverSqrtB, Kind::Data) => y,
            (Mode::SoB, _) => ratio(y, b),
            (Mode::SoverSqrtB, Kind::Total | Kind::Sum) => y.max(0.0).sqrt(),
            (Mode::SoverSqrtB, _) => ratio(y, b.sqrt()),
            (Mode::Effective, _) => effective(y, sigma),
            (Mode::Zbi, _) => z_bi(y, b, ZBI_UNCERTAINTY),
        }
    }
}

/// How yields are added up: `Plain` in order, or `Compensated` (Neumaier compensated summation, matching Python's `sum()`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Summation {
    #[default]
    Plain,
    Compensated,
}

impl Summation {
    pub fn sum(self, values: impl IntoIterator<Item = f64>) -> f64 {
        match self {
            Summation::Plain => values.into_iter().sum(),
            Summation::Compensated => {
                let (mut sum, mut lost) = (0.0f64, 0.0f64);
                for v in values {
                    let t = sum + v;
                    lost += if sum.abs() >= v.abs() {
                        (sum - t) + v
                    } else {
                        (v - t) + sum
                    };
                    sum = t;
                }
                // the correction is left out when it is zero or not finite (an overflowed sum stays infinite)
                if lost != 0.0 && lost.is_finite() {
                    sum + lost
                } else {
                    sum
                }
            }
        }
    }
}

impl Group {
    /// The group with a first bin "Sum" holding all its bins merged: per process the yields and raw events added
    /// (by `summation`), the finite errors in quadrature. Every table of it applies its formula to the merged
    /// numbers, so the Sum column's S/B is (sum of S) / (sum of B).
    pub fn with_sum(&self, summation: Summation) -> Group {
        let mut g = self.clone();
        g.bins.insert(0, "Sum".into());
        for ys in g.processes.values_mut() {
            let variance = summation.sum(
                ys.iter()
                    .map(|y| y.error)
                    .filter(|e| e.is_finite())
                    .map(|e| e * e),
            );
            let merged = Yield {
                raw: summation.sum(ys.iter().map(|y| y.raw)),
                value: summation.sum(ys.iter().map(|y| y.value)),
                error: variance.sqrt(),
            };
            ys.insert(0, merged);
        }
        g
    }

    /// The table of one mode, or `None` when none applies (`Z_bi` with data in the input).
    pub fn table(&self, mode: Mode, has_data: bool) -> Option<Table> {
        self.table_with_signals(mode, has_data, Summation::Plain, &[])
    }

    /// [`Group::table`] with the background totals added up by `summation`.
    pub fn table_summed(&self, mode: Mode, has_data: bool, summation: Summation) -> Option<Table> {
        self.table_with_signals(mode, has_data, summation, &[])
    }

    /// [`Group::table_summed`] with explicit `--signal` wildcard patterns (empty falls back to [`kind`]).
    pub fn table_with_signals(
        &self,
        mode: Mode,
        has_data: bool,
        summation: Summation,
        signal_patterns: &[String],
    ) -> Option<Table> {
        self.table_with_options(mode, has_data, summation, signal_patterns, &[])
    }

    /// Full table builder supporting explicit `--signal` patterns and custom [`SumRow`] summary rows.
    pub fn table_with_options(
        &self,
        mode: Mode,
        has_data: bool,
        summation: Summation,
        signal_patterns: &[String],
        sum_rows: &[SumRow],
    ) -> Option<Table> {
        if mode == Mode::Zbi && has_data {
            return None;
        }
        // (shown yield, error) of a process in bin i
        let cell = |p: &str, i: usize| {
            let y = self.processes[p][i];
            (if mode == Mode::Raw { y.raw } else { y.value }, y.error)
        };
        let named = |k: Kind| -> Vec<&str> {
            self.processes
                .keys()
                .map(String::as_str)
                .filter(|n| kind_with(n, signal_patterns) == k)
                .collect()
        };
        let (data, backgrounds) = (named(Kind::Data), named(Kind::Background));
        let signals = if data.is_empty() {
            named(Kind::Signal)
        } else {
            Vec::new()
        };

        // per bin: the background total and its error (finite errors in quadrature)
        let sum_procs = |procs: &[&str]| -> Vec<(f64, f64)> {
            (0..self.bins.len())
                .map(|i| {
                    let cells: Vec<(f64, f64)> = procs.iter().map(|p| cell(p, i)).collect();
                    let sum = summation.sum(cells.iter().map(|c| c.0));
                    let var = summation.sum(
                        cells
                            .iter()
                            .map(|c| c.1)
                            .filter(|e| e.is_finite())
                            .map(|e| e * e),
                    );
                    (sum, var.sqrt())
                })
                .collect()
        };
        let totals = sum_procs(&backgrounds);
        let make_row = |name: &str, k: Kind, custom_vals: Option<&[(f64, f64)]>| {
            let values = totals
                .iter()
                .enumerate()
                .map(|(i, &(b, b_err))| {
                    let (y, sigma) = match custom_vals {
                        Some(vals) => vals[i],
                        None if k == Kind::Total => (b, b_err),
                        None => cell(name, i),
                    };
                    mode.entry(k, y, sigma, b)
                })
                .collect();
            Row {
                name: name.to_string(),
                kind: k,
                values,
            }
        };

        // Build rows in visual top-to-bottom order so custom `SumRow` placements and "sum rows above"
        // semantics match how readers scan the rendered table, then reverse to bottom-to-top for `Table`.
        let mut visual: Vec<Row> = Vec::new();
        if mode == Mode::Zbi {
            for &s in signals.iter().rev() {
                visual.push(make_row(s, Kind::Signal, None));
            }
            visual.push(make_row("Total Bkg", Kind::Total, None));
        } else {
            for &b in backgrounds.iter().rev() {
                visual.push(make_row(b, Kind::Background, None));
            }
            let has_custom_total = sum_rows
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case("Total Bkg"));
            if !has_custom_total {
                visual.push(make_row("Total Bkg", Kind::Total, None));
            }
            for &d in data.iter().rev() {
                visual.push(make_row(d, Kind::Data, None));
            }
            for &s in signals.iter().rev() {
                visual.push(make_row(s, Kind::Signal, None));
            }

            // Insert each custom SumRow in order.
            for sr in sum_rows {
                let insert_at = if let Some(target) = &sr.after {
                    if target.eq_ignore_ascii_case("bottom") {
                        visual.len()
                    } else if target.eq_ignore_ascii_case("top") {
                        0
                    } else {
                        visual
                            .iter()
                            .rposition(|r| {
                                r.name == *target || crate::groups::wildcard(target, &r.name)
                            })
                            .map(|idx| idx + 1)
                            .unwrap_or(visual.len())
                    }
                } else if !sr.include.is_empty() {
                    visual
                        .iter()
                        .rposition(|r| {
                            !r.kind.is_summary()
                                && sr
                                    .include
                                    .iter()
                                    .any(|pat| crate::groups::wildcard(pat, &r.name))
                        })
                        .map(|idx| idx + 1)
                        .unwrap_or_else(|| {
                            visual
                                .iter()
                                .position(|r| r.kind == Kind::Total)
                                .unwrap_or(visual.len())
                        })
                } else {
                    // Sum all rows above since previous summary row: default right above Total Bkg (or end of backgrounds)
                    visual
                        .iter()
                        .position(|r| r.kind == Kind::Total)
                        .unwrap_or(visual.len())
                };

                let matched: Vec<&str> = if sr.include.is_empty() {
                    // Walk upward from insert_at - 1 until hitting a summary row or the top of the table
                    let mut names = Vec::new();
                    for r in visual[..insert_at].iter().rev() {
                        if r.kind.is_summary() {
                            break;
                        }
                        if self.processes.contains_key(&r.name) {
                            names.push(r.name.as_str());
                        }
                    }
                    names
                } else {
                    self.processes
                        .keys()
                        .map(String::as_str)
                        .filter(|p| sr.include.iter().any(|pat| crate::groups::wildcard(pat, p)))
                        .collect()
                };
                let vals = sum_procs(&matched);
                let row = make_row(&sr.name, Kind::Sum, Some(&vals));
                visual.insert(insert_at, row);
            }
        }

        visual.reverse();
        let rows = visual;

        // Z_bi: the colour scale runs from 0.9 x the smallest to 1.1 x the largest positive signal value
        let z_range = (mode == Mode::Zbi)
            .then(|| {
                let positive = rows
                    .iter()
                    .filter(|r| r.kind == Kind::Signal)
                    .flat_map(|r| r.values.iter().copied());
                positive
                    .filter(|&v| v > 0.0)
                    .fold(None, |acc: Option<(f64, f64)>, v| match acc {
                        None => Some((v, v)),
                        Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
                    })
            })
            .flatten()
            .map(|(lo, hi)| (0.9 * lo, 1.1 * hi));
        Some(Table {
            group: self.name.clone(),
            mode,
            bins: self.bins.clone(),
            rows,
            z_range,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::Pattern;

    const JSON: &str = r#"{
      "Bin_B": {"Signal_300_250": {"nominal": [1.0, 0.5, 0.5]},
                "top_Run2": {"nominal": [10, 4.0, 2.0]}, "top_Run2_FAKES": {"nominal": [3, 1.0, 1.0]},
                "boson_Run2": {"nominal": [5, 2.0, 1.0], "systematics": {}}},
      "Bin_A": {"top_Run2": {"nominal": [1, 9.0, 3.0]}, "bad": {"nominal": [1, 2]}},
      "Other": {"top_Run2": {"nominal": [1, 1.0, 1.0]}}
    }"#;

    fn groups() -> Groups {
        Groups {
            groups: vec![Pattern {
                name: "G".into(),
                include: vec!["Bin_*".into()],
                exclude: vec![],
            }],
            merges: vec![Pattern {
                name: "top".into(),
                include: vec!["top*".into()],
                exclude: vec![],
            }],
        }
    }

    #[test]
    fn reads_flattened_json() {
        let y = parse(JSON).unwrap();
        assert_eq!(y.bins.len(), 3);
        assert!(!y.has_data);
        assert_eq!(
            y.bins["Bin_B"]["top_Run2"],
            Yield {
                raw: 10.0,
                value: 4.0,
                error: 2.0
            }
        );
        assert!(!y.bins["Bin_A"].contains_key("bad"));
        assert!(parse("[]").is_err());
        assert!(
            parse(r#"{"b": {"data_obs": {"nominal": [1, 1, 1]}}}"#)
                .unwrap()
                .has_data
        );
    }

    #[test]
    fn merges_and_tables_like_the_framework() {
        let y = parse(JSON).unwrap();
        let g = group(&y, &groups());
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].bins, ["Bin_A", "Bin_B"]);
        let top = g[0].processes["top"][1];
        assert_eq!((top.raw, top.value), (13.0, 5.0));
        assert!((top.error - 5f64.sqrt()).abs() < 1e-12);
        assert_eq!(g[0].processes["Signal_300_250"][0], Yield::default());

        let t = g[0].table(Mode::Yield, false).unwrap();
        let names: Vec<&str> = t.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Signal_300_250", "Total Bkg", "boson_Run2", "top"]);
        assert_eq!(t.rows[1].values, [9.0, 7.0]);
        let t = g[0].table(Mode::SoB, false).unwrap();
        assert_eq!(t.rows[1].values, [1.0, 1.0]);
        assert!((t.rows[0].values[1] - 0.5 / 7.0).abs() < 1e-15);
        let t = g[0].table(Mode::Raw, false).unwrap();
        assert_eq!(t.rows[1].values, [1.0, 18.0]);
        let t = g[0].table(Mode::Effective, false).unwrap();
        assert!((t.rows[1].values[1] - 49.0 / 6.0).abs() < 1e-12);
        let t = g[0].table(Mode::Zbi, false).unwrap();
        assert_eq!(t.rows[0].kind, Kind::Total);
        assert_eq!(t.rows[1].values[0], 0.0);
        let z = t.rows[1].values[1];
        assert!(z > 0.0);
        assert_eq!(t.z_range, Some((0.9 * z, 1.1 * z)));
        assert!(g[0].table(Mode::Zbi, true).is_none());
        assert_eq!(kind("sig_m300"), Kind::Signal);
        assert_eq!(kind("Signal_180"), Kind::Signal);
        assert_eq!(kind_with("ModelA_300", &["ModelA_*".into()]), Kind::Signal);
        assert_eq!(kind("data_obs"), Kind::Data);
    }

    #[test]
    fn custom_sum_rows_parse_and_sum_groups() {
        let sr = SumRow::parse("Prompt Bkg=ttbar,DY@DY").unwrap();
        assert_eq!(sr.name, "Prompt Bkg");
        assert_eq!(sr.include, ["ttbar", "DY"]);
        assert_eq!(sr.after.as_deref(), Some("DY"));

        let sr2 = SumRow::parse("Subtotal@boson_Run2").unwrap();
        assert_eq!(sr2.name, "Subtotal");
        assert!(sr2.include.is_empty());
        assert_eq!(sr2.after.as_deref(), Some("boson_Run2"));

        let y = parse(JSON).unwrap();
        let g = group(&y, &groups());
        // Visual order of backgrounds is top (top), boson_Run2 (below top), then Total Bkg, then Signal_300_250.
        // Insert a "Top+Boson" sum row explicitly, plus an implicit "Sig Sum" at bottom summing signals above it.
        let sums = vec![
            SumRow::parse("Top Only=top").unwrap(),
            SumRow::parse("All Signals@bottom").unwrap(),
        ];
        let t = g[0]
            .table_with_options(Mode::Yield, false, Summation::Plain, &[], &sums)
            .unwrap();
        let visual_names: Vec<&str> = t.rows.iter().rev().map(|r| r.name.as_str()).collect();
        assert_eq!(
            visual_names,
            [
                "top",
                "Top Only",
                "boson_Run2",
                "Total Bkg",
                "Signal_300_250",
                "All Signals"
            ]
        );
        // Top Only matches `top` ([9.0, 5.0])
        let top_only = t.rows.iter().find(|r| r.name == "Top Only").unwrap();
        assert_eq!(top_only.kind, Kind::Sum);
        assert_eq!(top_only.values, [9.0, 5.0]);
        // All Signals sums every non-summary row above it since Total Bkg (just Signal_300_250: [0.0, 0.5])
        let all_sigs = t.rows.iter().find(|r| r.name == "All Signals").unwrap();
        assert_eq!(all_sigs.kind, Kind::Sum);
        assert_eq!(all_sigs.values, [0.0, 0.5]);
    }
}
