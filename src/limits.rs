//! Expected and observed upper limits on the signal strength r per signal mass point, from CombineHarvester's
//! CollectLimits JSON (as CascadesCombine's launchCollectLimits.sh writes `datacards_Limits.json`) or combine-fit's
//! `combine-fit limits --json`.
//!
//! - CollectLimits: `{"<MP*10000 + MC>.0": {"exp-2": r, "exp-1": r, "exp0": r, "exp+1": r, "exp+2": r, "obs": r}}`,
//!   the key the mass encoding of CascadesCombine's `-m` (parent mass x 10000 + LSP mass, in GeV);
//! - combine-fit: the same values keyed by signal name, `SMS_TChiWZ_SMS_<MP>_<MC>` (masses x 100 when the parent's is
//!   10000 or more, as CascadesCombine's names carry them), or by the CollectLimits key.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The limits of one mass point.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// The key as written in the file.
    pub key: String,
    /// Parent and LSP masses in GeV, whole numbers as PlotLimitJSON.C keeps them.
    pub mp: i64,
    pub mc: i64,
    pub exp0: Option<f64>,
    pub exp_up: Option<f64>,
    pub exp_down: Option<f64>,
    pub obs: Option<f64>,
}

/// The limits of one input file, points in file order.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// The file's name without `.json` (`datacards_Limits`), which names the figures.
    pub name: String,
    pub points: Vec<Point>,
}

/// One mass of a signal name: digits, with `p` for the decimal point (`292p5` = 292.5).
fn mass(s: &str) -> Option<f64> {
    let (int, frac) = s.split_once('p').unwrap_or((s, "0"));
    let digits = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
    (digits(int) && digits(frac)).then(|| format!("{int}.{frac}").parse().ok())?
}

/// The parent and LSP masses (GeV) of a key: a CollectLimits key (`3000180.0` -> 300, 180) or a signal name ending
/// in `_<MP>_<MC>`, `p` for a decimal point (`TChiWZ_300_292p5`; divided by 100 when MP is 10000 or more), as
/// combine-fit's `masses()` decodes them.
pub fn masses(name: &str) -> Result<(f64, f64), String> {
    let mut parts = name.rsplitn(3, '_');
    if let (Some(b), Some(a)) = (parts.next(), parts.next()) {
        if let (Some(a), Some(b)) = (mass(a), mass(b)) {
            return Ok(if a >= 10000.0 { (a / 100.0, b / 100.0) } else { (a, b) });
        }
    }
    let k = name.trim().parse::<f64>().map_err(|_| format!("{name}: no masses in the name"))? as i64;
    Ok(((k / 10000) as f64, (k % 10000) as f64))
}

/// Parse a limits JSON document; `name` names the figures.
pub fn parse(text: &str, name: &str) -> Result<Limits, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let obj = v.as_object().ok_or("expected {\"<mass point>\": {\"exp0\": r, ...}}")?;
    let mut points = Vec::new();
    for (key, entry) in obj {
        let Some(e) = entry.as_object() else { continue };
        let (mp, mc) = masses(key)?;
        let get = |k: &str| e.get(k).and_then(|x| x.as_f64());
        points.push(Point {
            key: key.clone(),
            mp: mp.trunc() as i64,
            mc: mc.trunc() as i64,
            exp0: get("exp0"),
            exp_up: get("exp+1"),
            exp_down: get("exp-1"),
            obs: get("obs"),
        });
    }
    if points.is_empty() {
        return Err("no mass points".into());
    }
    Ok(Limits { name: name.to_string(), points })
}

/// Read a limits JSON file.
pub fn load(path: &Path) -> Result<Limits, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("limits");
    parse(&text, name).map_err(|e| format!("{}: {e}", path.display()))
}

/// The limits file behind an input path: the file itself, or a CascadesCombine run directory's
/// `datacards_Limits.json` (or `datacards/datacards_Limits.json`).
pub fn resolve(input: &Path) -> Result<PathBuf, String> {
    if input.is_file() {
        return Ok(input.to_path_buf());
    }
    if !input.exists() {
        return Err(format!("{}: no such file or directory", input.display()));
    }
    for c in [input.join("datacards_Limits.json"), input.join("datacards").join("datacards_Limits.json")] {
        if c.is_file() {
            return Ok(c);
        }
    }
    Err(format!("{}: found no datacards_Limits.json here", input.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mass_keys() {
        assert_eq!(masses("3000180.0").unwrap(), (300.0, 180.0));
        assert_eq!(masses("1000097.0").unwrap(), (100.0, 97.0));
        assert_eq!(masses("SMS_TChiWZ_SMS_10000_9700").unwrap(), (100.0, 97.0));
        assert_eq!(masses("SMS_TChiWZ_Run2_SMS_50000_45000").unwrap(), (500.0, 450.0));
        assert_eq!(masses("TChiWZ_300_290").unwrap(), (300.0, 290.0));
        assert_eq!(masses("TChiWZ_300_292p5").unwrap(), (300.0, 292.5));
        assert_eq!(masses("TChiWZ_300_299p25").unwrap(), (300.0, 299.25));
        assert_eq!(masses("TChiWZ_112p5_100").unwrap(), (112.5, 100.0));
        assert!(masses("TChiWZ_300_p5").is_err());
        assert!(masses("TChiWZ_300_29p").is_err());
        assert!(masses("TChiWZ_300_2p9p5").is_err());
        assert!(masses("nothing").is_err());
    }

    #[test]
    fn both_layouts() {
        let collect = r#"{"3000180.0": {"exp+1": 12.1, "exp+2": 16.4, "exp-1": 6.1, "exp-2": 4.5, "exp0": 8.59, "obs": 8.54},
                          "3000190.0": {"exp0": 9.9}}"#;
        let l = parse(collect, "datacards_Limits").unwrap();
        assert_eq!(l.points.len(), 2);
        assert_eq!((l.points[0].mp, l.points[0].mc), (300, 180));
        assert_eq!(l.points[0].exp_up, Some(12.1));
        assert_eq!(l.points[1].obs, None);
        let combine_fit = r#"{"SMS_TChiWZ_SMS_10000_9700": {"exp-2": 0.27, "exp-1": 0.38, "exp0": 0.55, "exp+1": 0.77,
                          "exp+2": 1.1, "obs": 0.60}}"#;
        let l = parse(combine_fit, "x").unwrap();
        assert_eq!((l.points[0].mp, l.points[0].mc), (100, 97));
        assert_eq!(l.points[0].exp0, Some(0.55));
        assert!(parse("{}", "x").is_err());
    }
}
