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

use crate::files;
use crate::groups::{merge_processes, wildcard, Groups, Pattern};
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
        let text = spec.trim();
        if text.is_empty() {
            return Err("--sum-row cannot be empty".into());
        }
        let (row, after) = match text.rsplit_once('@') {
            Some((row, after)) if !after.trim().is_empty() => (row, Some(after.trim().into())),
            _ => (text, None),
        };
        let (name, patterns) = row.split_once('=').unwrap_or((row, ""));
        if name.trim().is_empty() {
            let place = if row.contains('=') { " before '='" } else { "" };
            return Err(format!("--sum-row '{spec}': missing row name{place}"));
        }
        let patterns = patterns.split(',').map(str::trim);
        Ok(SumRow {
            name: name.trim().into(),
            include: patterns
                .filter(|pattern| !pattern.is_empty())
                .map(String::from)
                .collect(),
            after,
        })
    }

    /// Returns whether any pattern in `self.include` matches `process`.
    fn includes(&self, process: &str) -> bool {
        self.include
            .iter()
            .any(|pattern| wildcard(pattern, process))
    }

    /// Returns the insertion index for this summary row within top-to-bottom `rows`.
    fn place(&self, rows: &[Row]) -> usize {
        let below = |row: Option<usize>| row.map(|i| i + 1);
        match &self.after {
            Some(after) if after.eq_ignore_ascii_case("bottom") => rows.len(),
            Some(after) if after.eq_ignore_ascii_case("top") => 0,
            Some(after) => {
                let is_it = |row: &Row| row.name == *after || wildcard(after, &row.name);
                below(rows.iter().rposition(is_it)).unwrap_or(rows.len())
            }
            None => {
                let is_included = |row: &Row| !row.kind.is_summary() && self.includes(&row.name);
                let total = || rows.iter().position(|row| row.kind == Kind::Total);
                below(rows.iter().rposition(is_included))
                    .or_else(total)
                    .unwrap_or(rows.len())
            }
        }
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
    let Some(yields) = files::find(input, &["flattened.json"])? else {
        let entries = files::entries(input).into_iter();
        let names = entries.filter_map(|path| Some(path.file_name()?.to_string_lossy().into()));
        let is_yields = |name: &String| name.starts_with("yields_") && name.ends_with(".json");
        let others: Vec<String> = names.filter(is_yields).collect();
        return Err(files::in_file(
            input,
            if others.is_empty() {
                "no flattened.json found in directory".into()
            } else {
                format!("pass one of the yields files: {}", others.join(", "))
            },
        ));
    };
    if input.is_file() {
        return Ok(Found {
            yields,
            groups: None,
            lumi: None,
        });
    }
    let is_pattern_file = |path: &PathBuf| {
        let name = path.file_name().and_then(|name| name.to_str());
        name.is_some_and(|name| {
            name.contains("FDpattern") && (name.ends_with(".yaml") || name.ends_with(".yml"))
        })
    };
    let configs = files::entries(&input.join("configs"));
    Ok(Found {
        yields,
        groups: configs.into_iter().find(is_pattern_file),
        lumi: run_lumi(input),
    })
}

/// Optional `-l`/`--lumi` value recorded in a run directory's `*.debug` log.
fn run_lumi(dir: &Path) -> Option<i64> {
    let mut logs = files::entries(dir);
    logs.retain(|path| path.extension().is_some_and(|e| e == "debug"));
    for log in logs {
        let text = std::fs::read_to_string(&log).ok()?;
        let has_option = |line: &&str| line.contains(" -l ") || line.contains(" --lumi ");
        if let Some(line) = text.lines().find(has_option) {
            let mut words = line.split_whitespace();
            words.find(|word| ["-l", "--lumi"].contains(word))?;
            let value = words.next()?;
            let is_in_number = |c: char| c.is_ascii_digit() || c == '-';
            let end = value.find(|c| !is_in_number(c)).unwrap_or(value.len());
            return value[..end].parse().ok();
        }
    }
    None
}

/// Read a `flattened.json`-layout file, rounding yields to single precision (`TH1F` compatibility).
pub fn load(path: &Path) -> Result<Yields, String> {
    files::read(path, parse)
}

/// Read a `flattened.json`-layout file keeping every number as written in double precision.
pub fn load_exact(path: &Path) -> Result<Yields, String> {
    files::read(path, |text| parse_as(text, |content| content))
}

pub fn parse(text: &str) -> Result<Yields, String> {
    parse_as(text, single)
}

/// Rounds a bin value to `f32` precision (matching `TH1F` storage, while errors remain `f64`).
fn single(content: f64) -> f64 {
    f64::from(content as f32)
}

/// Parses per-bin yields from JSON, rounding raw counts and weighted yields through `content`.
fn parse_as(text: &str, content: impl Fn(f64) -> f64) -> Result<Yields, String> {
    let json: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let bins = json
        .as_object()
        .ok_or("expected {\"<bin>\": {\"<process>\": {\"nominal\": [raw, yield, error]}}}")?;
    let mut yields = Yields::default();
    for (bin, processes) in bins {
        let Some(processes) = processes.as_object() else {
            continue;
        };
        let entry = yields.bins.entry(bin.clone()).or_default();
        for (process, values) in processes {
            yields.has_data |= is_data(process);
            let nominal = values.array_at("nominal").map(Vec::as_slice);
            let Some([raw, value, error, ..]) = nominal else {
                eprintln!("hep-fig: {bin} : {process}: no [raw, yield, error] nominal; skipped");
                continue;
            };
            let number = |v: &Value| v.as_f64().unwrap_or(0.0);
            let process_yield = Yield {
                raw: content(number(raw)),
                value: content(number(value)),
                error: number(error),
            };
            entry.insert(process.clone(), process_yield);
        }
    }
    if yields.bins.is_empty() {
        return Err("no bins".into());
    }
    Ok(yields)
}

fn is_data(process: &str) -> bool {
    process.contains("data") || process.contains("Data")
}

/// The kind of a (merged) process name under the default naming rules.
pub fn kind(name: &str) -> Kind {
    kind_with(name, &[])
}

/// The kind of a (merged) process name given optional `--signal` wildcard patterns.
pub fn kind_with(name: &str, signals: &[String]) -> Kind {
    if crate::stack::is_signal_with(name, signals) {
        Kind::Signal
    } else if is_data(name) {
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
    for pattern in &groups.groups {
        let own = y.bins.iter().filter(|(bin, _)| pattern.has_channel(bin));
        let (bins, merged): (Vec<String>, Vec<_>) = own
            .map(|(bin, processes)| (bin.clone(), merge(processes, &groups.merges)))
            .unzip();
        if bins.is_empty() {
            continue;
        }
        let names: BTreeSet<&String> = merged.iter().flat_map(BTreeMap::keys).collect();
        let in_every_bin = |name: &String| {
            let yields = merged.iter().map(|bin| bin.get(name).copied());
            (
                name.clone(),
                yields.map(Option::unwrap_or_default).collect(),
            )
        };
        let group = Group {
            name: pattern.name.clone(),
            processes: names.into_iter().map(in_every_bin).collect(),
            bins,
        };
        out.insert(pattern.name.clone(), group);
    }
    out.into_values().collect()
}

/// Merges processes in a single bin according to `rules` (matching `MergeProcessesInBin`).
fn merge(bin: &BTreeMap<String, Yield>, rules: &[Pattern]) -> BTreeMap<String, Yield> {
    merge_processes(bin.clone(), rules, |_, parts| {
        let sum = parts.iter().fold(Yield::default(), |sum, part| Yield {
            raw: sum.raw + part.raw,
            value: sum.value + part.value,
            error: sum.error.hypot(part.error),
        });
        // the merged contents go back into TH1F histograms
        Yield {
            raw: single(sum.raw),
            value: single(sum.value),
            error: sum.error,
        }
    })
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

impl Summation {
    /// Combines finite uncertainties in quadrature.
    fn quadrature(self, errors: impl Iterator<Item = f64>) -> f64 {
        let squares = errors.filter(|error| error.is_finite()).map(|e| e * e);
        self.sum(squares).sqrt()
    }
}

impl Group {
    /// The group with a first bin "Sum" holding all its bins merged: per process the yields and raw events added
    /// (by `summation`), the finite errors in quadrature. Every table of it applies its formula to the merged
    /// numbers, so the Sum column's S/B is (sum of S) / (sum of B).
    pub fn with_sum(&self, summation: Summation) -> Group {
        let mut group = self.clone();
        group.bins.insert(0, "Sum".into());
        for yields in group.processes.values_mut() {
            let sum = Yield {
                raw: summation.sum(yields.iter().map(|y| y.raw)),
                value: summation.sum(yields.iter().map(|y| y.value)),
                error: summation.quadrature(yields.iter().map(|y| y.error)),
            };
            yields.insert(0, sum);
        }
        group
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
        // Per-bin displayed yield and uncertainty.
        let cells_of = |process: &str| -> Vec<(f64, f64)> {
            let yields = self.processes[process].iter();
            let shown = |y: &Yield| if mode == Mode::Raw { y.raw } else { y.value };
            yields.map(|y| (shown(y), y.error)).collect()
        };
        let add = |processes: &[&str]| -> Vec<(f64, f64)> {
            let cells: Vec<_> = processes.iter().map(|process| cells_of(process)).collect();
            let sum_of_bin = |i: usize| {
                let yields = cells.iter().map(|cells| cells[i].0);
                let errors = cells.iter().map(|cells| cells[i].1);
                (summation.sum(yields), summation.quadrature(errors))
            };
            (0..self.bins.len()).map(sum_of_bin).collect()
        };
        let named = |kind: Kind| -> Vec<&str> {
            let names = self.processes.keys().map(String::as_str);
            names
                .filter(|name| kind_with(name, signal_patterns) == kind)
                .collect()
        };
        let (data, backgrounds) = (named(Kind::Data), named(Kind::Background));
        let signals = if data.is_empty() {
            named(Kind::Signal)
        } else {
            Vec::new()
        };
        let totals = add(&backgrounds);
        let row = |name: &str, kind: Kind, cells: &[(f64, f64)]| Row {
            name: name.into(),
            kind,
            values: cells
                .iter()
                .zip(&totals)
                .map(|(&(y, sigma), &(b, _))| mode.entry(kind, y, sigma, b))
                .collect(),
        };
        let total = || row("Total Bkg", Kind::Total, &totals);

        // Order top-to-bottom so summary rows can sum preceding rows cleanly.
        let mut rows: Vec<Row> = Vec::new();
        let add_rows = |rows: &mut Vec<Row>, names: &[&str], kind: Kind| {
            let names = names.iter().rev();
            rows.extend(names.map(|name| row(name, kind, &cells_of(name))));
        };
        if mode == Mode::Zbi {
            add_rows(&mut rows, &signals, Kind::Signal);
            rows.push(total());
        } else {
            add_rows(&mut rows, &backgrounds, Kind::Background);
            let is_total = |sum: &SumRow| sum.name.eq_ignore_ascii_case("Total Bkg");
            if !sum_rows.iter().any(is_total) {
                rows.push(total());
            }
            add_rows(&mut rows, &data, Kind::Data);
            add_rows(&mut rows, &signals, Kind::Signal);
            for sum in sum_rows {
                let place = sum.place(&rows);
                let summed: Vec<&str> = if sum.include.is_empty() {
                    let above = rows[..place].iter().rev();
                    above
                        .take_while(|row| !row.kind.is_summary())
                        .map(|row| row.name.as_str())
                        .collect()
                } else {
                    let names = self.processes.keys().map(String::as_str);
                    names.filter(|name| sum.includes(name)).collect()
                };
                let sum = row(&sum.name, Kind::Sum, &add(&summed));
                rows.insert(place, sum);
            }
        }
        rows.reverse();

        let z_range = if mode == Mode::Zbi {
            let signals = rows.iter().filter(|row| row.kind == Kind::Signal);
            let positive = signals.flat_map(|row| &row.values).filter(|z| **z > 0.0);
            let range = positive.fold(None, |range: Option<(f64, f64)>, &z| {
                Some(range.map_or((z, z), |(low, high)| (low.min(z), high.max(z))))
            });
            range.map(|(low, high)| (0.9 * low, 1.1 * high))
        } else {
            None
        };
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
