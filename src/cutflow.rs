//! Per-bin, per-process yields and the 2D yield tables CascadesCombine's `PlotYields.x` draws for each channel
//! group (PlottingTools.h `MakeAndPlotCutflow2D`, PlottingHelpers.h `BuildMergedJsonCutflow`; 60032a6).
//!
//! The input is the framework's `flattened.json` layout, which cascades_yields also writes (`yields_<Run>.json`):
//! `{"<bin>": {"<process>": {"nominal": [raw events, weighted yield, stat error], "systematics": {..}}}}`.
//!
//! The tables follow the framework: bins of a group left to right in name order; processes merged per bin by the
//! group file's merge rules (the first rule that takes a process wins; yields add, errors add in quadrature); a
//! process is data if its name has `data`/`Data`, signal if it has `SMS` or `Cascades` (or starts with `TChi`, the
//! names cascades_yields gives its SMS points), background otherwise; rows bottom to top are the signals, data,
//! "Total Bkg" and the backgrounds, each in name order (Z_bi: "Total Bkg" then the signals); with data in the
//! input the signals are left out and no Z_bi table is made.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::groups::Groups;
use crate::stats::zbi;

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
    pub const ALL: [Mode; 6] = [Mode::Yield, Mode::SoB, Mode::SoverSqrtB, Mode::Effective, Mode::Zbi, Mode::Raw];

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
        Mode::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(s))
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
    Background,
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

/// The CascadesCombine relative background uncertainty of its Z_bi tables (3%).
pub const ZBI_UNCERTAINTY: f64 = 3.0;

/// The yields file behind an input path, and (for a CascadesCombine run directory) its FDpattern and the
/// luminosity PlotYields was given.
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
        return Ok(Found { yields: input.to_path_buf(), groups: None, lumi: None });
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
            format!("{}: no flattened.json here (a CascadesCombine run directory has one)", input.display())
        } else {
            format!("{}: pass one of the yields files: {}", input.display(), mine.join(", "))
        });
    }
    let groups = std::fs::read_dir(input.join("configs")).ok().and_then(|entries| {
        let mut v: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains("FDpattern") && (n.ends_with(".yaml") || n.ends_with(".yml")))
            })
            .collect();
        v.sort();
        v.into_iter().next()
    });
    Ok(Found { yields: flat, groups, lumi: run_lumi(input) })
}

/// The `-l` value run_combine.py passed to PlotYields.x, from the run's `*.debug` log (`std::stoi` of it).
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
        for line in text.lines().filter(|l| l.contains("PlotYields.x")) {
            let mut words = line.split_whitespace();
            while let Some(w) = words.next() {
                if w == "-l" || w == "--lumi" {
                    let v = words.next()?;
                    let digits: String = v.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
                    return digits.parse().ok();
                }
            }
        }
    }
    None
}

/// Read a `flattened.json`-layout file.
pub fn load(path: &Path) -> Result<Yields, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse(text: &str) -> Result<Yields, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let top = v.as_object().ok_or("expected {\"<bin>\": {\"<process>\": {\"nominal\": [raw, yield, error]}}}")?;
    let mut y = Yields::default();
    for (bin, procs) in top {
        let Some(procs) = procs.as_object() else { continue };
        let entry = y.bins.entry(bin.clone()).or_default();
        for (proc, values) in procs {
            if proc.contains("data") || proc.contains("Data") {
                y.has_data = true;
            }
            let nominal = values.get("nominal").and_then(Value::as_array);
            let Some(n) = nominal.filter(|n| n.len() >= 3) else {
                eprintln!("hepfig: {bin} : {proc}: no [raw, yield, error] nominal; skipped");
                continue;
            };
            let num = |i: usize| n[i].as_f64().unwrap_or(0.0);
            // PlotYields keeps the contents in TH1F histograms (single precision), the errors in double
            entry.insert(proc.clone(), Yield { raw: f32_(num(0)), value: f32_(num(1)), error: num(2) });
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

/// The kind of a (merged) process name.
pub fn kind(name: &str) -> Kind {
    if name.contains("SMS") || name.contains("Cascades") || name.starts_with("TChi") {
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
        let bins: Vec<String> = y.bins.keys().filter(|b| g.has_channel(b)).cloned().collect();
        if bins.is_empty() {
            continue;
        }
        let merged: Vec<BTreeMap<String, Yield>> = bins.iter().map(|b| merge(&y.bins[b], groups)).collect();
        let names: BTreeSet<&String> = merged.iter().flat_map(|m| m.keys()).collect();
        let processes = names
            .into_iter()
            .map(|p| (p.clone(), merged.iter().map(|m| m.get(p).copied().unwrap_or_default()).collect()))
            .collect();
        out.insert(g.name.clone(), Group { name: g.name.clone(), bins, processes });
    }
    out.into_values().collect()
}

/// `MergeProcessesInBin`: rules in order, each taking the processes no earlier rule took; a rule's result replaces
/// an earlier one of the same name, and an unmerged process replaces a merged one of its name.
fn merge(bin: &BTreeMap<String, Yield>, groups: &Groups) -> BTreeMap<String, Yield> {
    let mut out: BTreeMap<String, Yield> = BTreeMap::new();
    let mut taken: BTreeSet<&String> = BTreeSet::new();
    for rule in &groups.merges {
        let matches: Vec<&String> = bin.keys().filter(|p| !taken.contains(p) && rule.takes_process(p)).collect();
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

impl Group {
    /// The table of one mode, or `None` when the framework makes none (Z_bi with data in the input).
    pub fn table(&self, mode: Mode, has_data: bool) -> Option<Table> {
        if mode == Mode::Zbi && has_data {
            return None;
        }
        let nx = self.bins.len();
        let (mut sigs, mut data, mut bkgs) = (Vec::new(), Vec::new(), Vec::new());
        for name in self.processes.keys() {
            match kind(name) {
                Kind::Signal => sigs.push(name),
                Kind::Data => data.push(name),
                _ => bkgs.push(name),
            }
        }
        if !data.is_empty() {
            sigs.clear();
        }
        let get = |p: &str, i: usize| -> Yield {
            let y = self.processes[p][i];
            if mode == Mode::Raw {
                Yield { value: y.raw, ..y }
            } else {
                y
            }
        };
        let total: Vec<f64> = (0..nx).map(|i| bkgs.iter().map(|b| get(b, i).value).sum()).collect();
        let total_err: Vec<f64> = (0..nx)
            .map(|i| {
                let s: f64 = bkgs.iter().map(|b| get(b, i).error).filter(|e| e.is_finite()).map(|e| e * e).sum();
                if s > 0.0 {
                    s.sqrt()
                } else {
                    0.0
                }
            })
            .collect();
        let effective = |v: f64, e: f64| if e > 0.0 && e.is_finite() { v * v / (e * e) } else { 0.0 };
        let row = |p: &str, k: Kind| -> Row {
            let values = (0..nx)
                .map(|i| {
                    let (b, sb, y) = (total[i], total[i].max(0.0).sqrt(), get(p, i));
                    let sqrt_b = if total[i] > 0.0 { sb } else { 0.0 };
                    match (mode, k) {
                        (Mode::SoB, _) => {
                            if b > 0.0 {
                                y.value / b
                            } else {
                                0.0
                            }
                        }
                        (Mode::SoverSqrtB, Kind::Data) => y.value,
                        (Mode::SoverSqrtB, _) => {
                            if sqrt_b > 0.0 {
                                y.value / sqrt_b
                            } else {
                                0.0
                            }
                        }
                        (Mode::Effective, _) => effective(y.value, y.error),
                        (Mode::Zbi, _) => {
                            if y.value > 0.0 && b >= 0.0 {
                                zbi(y.value, b, ZBI_UNCERTAINTY)
                            } else {
                                0.0
                            }
                        }
                        _ => y.value,
                    }
                })
                .collect();
            Row { name: p.to_string(), kind: k, values }
        };
        let total_row = Row {
            name: "Total Bkg".into(),
            kind: Kind::Total,
            values: (0..nx)
                .map(|i| {
                    let b = total[i];
                    match mode {
                        Mode::SoB => {
                            if b > 0.0 {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        Mode::SoverSqrtB => {
                            if b > 0.0 {
                                b.sqrt()
                            } else {
                                0.0
                            }
                        }
                        Mode::Effective => effective(b, total_err[i]),
                        _ => b,
                    }
                })
                .collect(),
        };
        let mut rows = Vec::new();
        if mode == Mode::Zbi {
            rows.push(total_row);
            rows.extend(sigs.iter().map(|s| row(s, Kind::Signal)));
        } else {
            rows.extend(sigs.iter().map(|s| row(s, Kind::Signal)));
            rows.extend(data.iter().map(|d| row(d, Kind::Data)));
            rows.push(total_row);
            rows.extend(bkgs.iter().map(|b| row(b, Kind::Background)));
        }
        let z_range = if mode == Mode::Zbi {
            let zs: Vec<f64> =
                rows.iter().filter(|r| r.kind == Kind::Signal).flat_map(|r| r.values.iter().copied()).filter(|v| *v > 0.0).collect();
            let (lo, hi) = zs.iter().fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
            (!zs.is_empty()).then(|| {
                let lo = (0.9 * lo).max(0.0);
                let hi = if 1.1 * hi <= lo { lo + 1e-6 } else { 1.1 * hi };
                (lo, hi)
            })
        } else {
            None
        };
        Some(Table { group: self.name.clone(), mode, bins: self.bins.clone(), rows, z_range })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::Pattern;

    const JSON: &str = r#"{
      "Bin_B": {"SMS_TChiWZ_SMS_30000_25000": {"nominal": [1.0, 0.5, 0.5]},
                "top_Run2": {"nominal": [10, 4.0, 2.0]}, "top_Run2_FAKES": {"nominal": [3, 1.0, 1.0]},
                "boson_Run2": {"nominal": [5, 2.0, 1.0], "systematics": {}}},
      "Bin_A": {"top_Run2": {"nominal": [1, 9.0, 3.0]}, "bad": {"nominal": [1, 2]}},
      "Other": {"top_Run2": {"nominal": [1, 1.0, 1.0]}}
    }"#;

    fn groups() -> Groups {
        Groups {
            groups: vec![Pattern { name: "G".into(), include: vec!["Bin_*".into()], exclude: vec![] }],
            merges: vec![Pattern { name: "top".into(), include: vec!["top*".into()], exclude: vec![] }],
        }
    }

    #[test]
    fn reads_flattened_json() {
        let y = parse(JSON).unwrap();
        assert_eq!(y.bins.len(), 3);
        assert!(!y.has_data);
        assert_eq!(y.bins["Bin_B"]["top_Run2"], Yield { raw: 10.0, value: 4.0, error: 2.0 });
        assert!(!y.bins["Bin_A"].contains_key("bad"));
        assert!(parse("[]").is_err());
        assert!(parse(r#"{"b": {"data_obs": {"nominal": [1, 1, 1]}}}"#).unwrap().has_data);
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
        assert_eq!(g[0].processes["SMS_TChiWZ_SMS_30000_25000"][0], Yield::default());

        let t = g[0].table(Mode::Yield, false).unwrap();
        let names: Vec<&str> = t.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["SMS_TChiWZ_SMS_30000_25000", "Total Bkg", "boson_Run2", "top"]);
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
        assert_eq!(kind("TChiWZ_300_250"), Kind::Signal);
        assert_eq!(kind("Cascades_180"), Kind::Signal);
        assert_eq!(kind("data_obs"), Kind::Data);
    }
}
