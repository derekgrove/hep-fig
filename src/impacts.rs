//! Nuisance-parameter impacts: combineTool's `impacts.json` (`combineTool.py -M Impacts -o impacts.json`, and
//! cardfit's `cardfit impacts`, which writes the same layout), and the quantities an impacts figure shows: pulls,
//! constraints, impacts, the ranking, and the PDG rounding of the POI. The rows and the rounding are to be
//! rewritten from the behaviour brief `combine.md`.
//!
//! Layout: `{"POIs": [{"name": "r", "fit": [lo, best, hi]}], "params": [{"name", "fit": [lo, best, hi], "prefit":
//! [lo, nominal, hi], "type": "Gaussian" | "Unconstrained" | ..., "groups": [..], "<POI>": [r_lo, r_best, r_hi],
//! "impact_<POI>": x}], "method": "default"}`.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// One nuisance parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    /// Post-fit value: [-1 sigma, best fit, +1 sigma].
    pub fit: [f64; 3],
    /// Pre-fit: [-1 sigma, nominal, +1 sigma].
    pub prefit: [f64; 3],
    /// `Gaussian`, `Unconstrained`, `Poisson`, `AsymmetricGaussian`, ...
    pub kind: String,
    pub groups: Vec<String>,
    /// The POI values with this parameter at -1 sigma, best fit, +1 sigma, per POI name.
    pub poi: Vec<(String, [f64; 3])>,
    /// `impact_<POI>` as written in the file, per POI name.
    pub impact: Vec<(String, f64)>,
}

impl Param {
    pub fn poi(&self, name: &str) -> Option<[f64; 3]> {
        self.poi.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    pub fn impact(&self, name: &str) -> Option<f64> {
        self.impact.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    /// Whether the parameter has a constraint (anything but `Unconstrained`).
    pub fn constrained(&self) -> bool {
        self.kind != "Unconstrained"
    }
}

/// An impacts file.
#[derive(Debug, Clone, PartialEq)]
pub struct Impacts {
    /// The POIs and their fits [lo, best, hi], in file order.
    pub pois: Vec<(String, [f64; 3])>,
    /// The parameters in file order.
    pub params: Vec<Param>,
    /// `method` (`default`, `hesse`, `robust`), if given.
    pub method: Option<String>,
}

fn triple(v: &Value, what: &str) -> Result<[f64; 3], String> {
    let a = v.as_array().ok_or(format!("{what}: expected [lo, value, hi]"))?;
    if a.len() < 3 {
        return Err(format!("{what}: expected three numbers, got {}", a.len()));
    }
    let n = |i: usize| a[i].as_f64().ok_or(format!("{what}: not a number: {}", a[i]));
    Ok([n(0)?, n(1)?, n(2)?])
}

/// Parse an impacts JSON document.
pub fn parse(text: &str) -> Result<Impacts, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let pois_v = v.get("POIs").and_then(|p| p.as_array()).ok_or("no \"POIs\" list: not a combineTool impacts.json")?;
    let mut pois = Vec::new();
    for p in pois_v {
        let name = p.get("name").and_then(|n| n.as_str()).ok_or("a POI without a name")?.to_string();
        let fit = triple(p.get("fit").unwrap_or(&Value::Null), &format!("POI {name} fit"))?;
        pois.push((name, fit));
    }
    if pois.is_empty() {
        return Err("the \"POIs\" list is empty".into());
    }
    let mut params = Vec::new();
    for p in v.get("params").and_then(|p| p.as_array()).ok_or("no \"params\" list: not a combineTool impacts.json")? {
        let name = p.get("name").and_then(|n| n.as_str()).ok_or("a parameter without a name")?.to_string();
        let fit = triple(p.get("fit").unwrap_or(&Value::Null), &format!("{name} fit"))?;
        let prefit = match p.get("prefit") {
            Some(x) if !x.is_null() => triple(x, &format!("{name} prefit"))?,
            _ => [-1.0, 0.0, 1.0],
        };
        let kind = p.get("type").and_then(|t| t.as_str()).unwrap_or("Gaussian").to_string();
        let groups = p
            .get("groups")
            .and_then(|g| g.as_array())
            .map(|g| g.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let mut poi = Vec::new();
        let mut impact = Vec::new();
        for (n, _) in &pois {
            if let Some(x) = p.get(n) {
                poi.push((n.clone(), triple(x, &format!("{name} {n}"))?));
            }
            if let Some(x) = p.get(format!("impact_{n}")).and_then(|x| x.as_f64()) {
                impact.push((n.clone(), x));
            }
        }
        params.push(Param { name, fit, prefit, kind, groups, poi, impact });
    }
    let method = v.get("method").and_then(|m| m.as_str()).map(String::from);
    Ok(Impacts { pois, params, method })
}

/// Read an impacts JSON file.
pub fn load(path: &Path) -> Result<Impacts, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The impacts files behind an input path: the file itself, `DIR/impacts.json`, or a CascadesCombine run
/// directory's `datacards/*/impacts.json` (one per mass point, in name order).
pub fn resolve(input: &Path) -> Result<Vec<PathBuf>, String> {
    if input.is_file() {
        return Ok(vec![input.to_path_buf()]);
    }
    if !input.exists() {
        return Err(format!("{}: no such file or directory", input.display()));
    }
    let direct = input.join("impacts.json");
    if direct.is_file() {
        return Ok(vec![direct]);
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(input.join("datacards"))
        .map(|d| d.flatten().map(|e| e.path().join("impacts.json")).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    found.sort();
    if found.is_empty() {
        return Err(format!("{}: found neither impacts.json nor datacards/*/impacts.json here", input.display()));
    }
    Ok(found)
}

/// How the parameters are ordered (`--sort`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// Largest |impact_POI| first (the default).
    Impact,
    /// Smallest constraint first.
    Constraint,
    /// Largest |pull| first.
    Pull,
}

impl Sort {
    pub fn parse(s: &str) -> Option<Sort> {
        match s {
            "impact" => Some(Sort::Impact),
            "constraint" => Some(Sort::Constraint),
            "pull" => Some(Sort::Pull),
            _ => None,
        }
    }
}

/// One parameter as the impacts figure draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub param: Param,
    /// Signed impacts on the POI: r(+1 sigma) - r̂ and r(-1 sigma) - r̂, and the same relative to the POI's errors.
    pub impact_hi: f64,
    pub impact_lo: f64,
    pub impact_rel_hi: f64,
    pub impact_rel_lo: f64,
    /// The pull, and whether it could be computed.
    pub pull: f64,
    pub pull_ok: bool,
    pub constraint: f64,
    /// The fitted value in units of the pre-fit error, and its upper and lower errors in the same units.
    pub scaled: f64,
    pub scaled_hi: f64,
    pub scaled_lo: f64,
}

/// The rows for `poi`, in the `sort` order. Brief: combine.md, "Rows".
pub fn rows(impacts: &Impacts, poi: &str, sort: Sort) -> Result<Vec<Row>, String> {
    let _ = (impacts, poi, sort);
    todo!("combine.md: Rows")
}

/// The PDG-rounded value and errors of `nom` +`e_hi` -`e_lo`, as strings. Brief: combine.md, "PDG rounding".
pub fn rounded(nom: f64, e_hi: f64, e_lo: f64) -> (String, String, String) {
    let _ = (nom, e_hi, e_lo);
    todo!("combine.md: PDG rounding")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"POIs": [{"name": "r", "fit": [0.0, 5.134302896065165, 21.225081113984782]}],
      "params": [
        {"name": "scale_diboson", "fit": [-0.7785378222349083, -0.36361199065667216, 0.01545738876949797],
         "prefit": [-1.0, 0.0, 1.0], "type": "Gaussian", "groups": [], "r": [8.817033044112229, 5.134302896065165,
         1.6402456623523665], "impact_r": 3.682730148047064},
        {"name": "Prefire", "fit": [-1.0005, 0.0, 1.0005], "prefit": [-1.0, 0.0, 1.0], "type": "Gaussian",
         "groups": ["exp"], "r": [5.0, 5.134302896065165, 5.2], "impact_r": 0.134}],
      "method": "default"}"#;

    #[test]
    fn parses_combinetool_layout() {
        let i = parse(SAMPLE).unwrap();
        assert_eq!(i.pois[0].0, "r");
        assert_eq!(i.params.len(), 2);
        assert_eq!(i.params[1].groups, vec!["exp".to_string()]);
        assert!((i.params[0].impact("r").unwrap() - 3.682730148047064).abs() < 1e-15);
        assert_eq!(i.method.as_deref(), Some("default"));
        assert!(parse("{\"params\": []}").is_err());
    }

    #[test]
    fn pulls_like_plotimpacts() {
        let i = parse(SAMPLE).unwrap();
        let rows = rows(&i, "r", Sort::Impact).unwrap();
        assert_eq!(rows[0].param.name, "scale_diboson");
        // the pull uses the upper errors when the fit is below the nominal
        let r = &rows[0];
        let fit_hi: f64 = 0.01545738876949797 + 0.36361199065667216;
        assert!((r.pull - (-0.36361199065667216 / (1.0 - fit_hi * fit_hi).sqrt())).abs() < 1e-12);
        assert!(r.pull_ok);
        // Prefire's post-fit error is larger than the pre-fit one: no pull
        assert!(!rows[1].pull_ok);
        assert!((r.impact_hi - (1.6402456623523665 - 5.134302896065165)).abs() < 1e-12);
    }

    #[test]
    fn pdg_rounding() {
        // r = 5.134 +16.09 -5.134: "5", "16", "5"
        // values from Combine's rounding.py (v10.3.1)
        type Case = ((f64, f64, f64), (&'static str, &'static str, &'static str));
        let cases: [Case; 9] = [
            ((5.134302896065165, 16.090778217919617, 5.134302896065165), ("5", "16", "5")),
            ((1.0, 0.123, 0.0456), ("1.00", "0.12", "0.05")),
            ((0.98, 0.25, 0.25), ("0.98", "0.25", "0.25")),
            ((12.3, 4.6, 4.6), ("12", "5", "5")),
            ((1234.5, 321.0, 95.0), ("1230", "320", "100")),
            ((0.000123, 4.56e-05, 7.89e-05), ("0.00012", "0.00005", "0.00008")),
            ((-0.5, 0.0, 0.3), ("-0.50", "0", "0.30")),
            ((1.0, 0.0, 0.0), ("1.0", "0", "0")),
            ((3.14158, 0.0099, 0.0101), ("3.142", "0.010", "0.010")),
        ];
        for ((n, h, l), (a, b, c)) in cases {
            assert_eq!(rounded(n, h, l), (a.to_string(), b.to_string(), c.to_string()), "{n} {h} {l}");
        }
    }
}
