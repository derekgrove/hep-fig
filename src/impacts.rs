//! Nuisance-parameter impacts: combineTool's `impacts.json` (`combineTool.py -M Impacts -o impacts.json`, and
//! combine-fit's `combine-fit impacts`, which writes the same layout), and the quantities an impacts figure shows: pulls,
//! constraints, impacts, the ranking, and the PDG rounding of the POI.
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
    let a = v
        .as_array()
        .ok_or(format!("{what}: expected [lo, value, hi]"))?;
    if a.len() < 3 {
        return Err(format!("{what}: expected three numbers, got {}", a.len()));
    }
    let n = |i: usize| {
        a[i].as_f64()
            .ok_or(format!("{what}: not a number: {}", a[i]))
    };
    Ok([n(0)?, n(1)?, n(2)?])
}

/// Parse an impacts JSON document.
pub fn parse(text: &str) -> Result<Impacts, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let pois_v = v
        .get("POIs")
        .and_then(|p| p.as_array())
        .ok_or("no \"POIs\" list: not a combineTool impacts.json")?;
    let mut pois = Vec::new();
    for p in pois_v {
        let name = p
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or("a POI without a name")?
            .to_string();
        let fit = triple(
            p.get("fit").unwrap_or(&Value::Null),
            &format!("POI {name} fit"),
        )?;
        pois.push((name, fit));
    }
    if pois.is_empty() {
        return Err("the \"POIs\" list is empty".into());
    }
    let mut params = Vec::new();
    for p in v
        .get("params")
        .and_then(|p| p.as_array())
        .ok_or("no \"params\" list: not a combineTool impacts.json")?
    {
        let name = p
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or("a parameter without a name")?
            .to_string();
        let fit = triple(p.get("fit").unwrap_or(&Value::Null), &format!("{name} fit"))?;
        let prefit = match p.get("prefit") {
            Some(x) if !x.is_null() => triple(x, &format!("{name} prefit"))?,
            _ => [-1.0, 0.0, 1.0],
        };
        let kind = p
            .get("type")
            .and_then(|t| t.as_str())
            .unwrap_or("Gaussian")
            .to_string();
        let groups = p
            .get("groups")
            .and_then(|g| g.as_array())
            .map(|g| {
                g.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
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
        params.push(Param {
            name,
            fit,
            prefit,
            kind,
            groups,
            poi,
            impact,
        });
    }
    let method = v.get("method").and_then(|m| m.as_str()).map(String::from);
    Ok(Impacts {
        pois,
        params,
        method,
    })
}

/// Read an impacts JSON file.
pub fn load(path: &Path) -> Result<Impacts, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The impacts files behind an input path: the file itself, `DIR/impacts.json`, or a run directory's
/// `datacards/*/impacts.json` (one per signal point, in name order).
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
        .map(|d| {
            d.flatten()
                .map(|e| e.path().join("impacts.json"))
                .filter(|p| p.is_file())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    if found.is_empty() {
        return Err(format!(
            "{}: found neither impacts.json nor datacards/*/impacts.json here",
            input.display()
        ));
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

/// The rows for `poi`, in the `sort` order (stable: ties keep the file's order).
pub fn rows(impacts: &Impacts, poi: &str, sort: Sort) -> Result<Vec<Row>, String> {
    let Some(&(_, [poi_lo, best, poi_hi])) = impacts.pois.iter().find(|(n, _)| n == poi) else {
        let names: Vec<&str> = impacts.pois.iter().map(|(n, _)| n.as_str()).collect();
        return Err(format!(
            "no POI '{poi}' in the file (it has {})",
            names.join(", ")
        ));
    };
    let (err_hi, err_lo) = (poi_hi - best, best - poi_lo);
    let relative = |i: f64| match (err_hi > 0.0 && err_lo > 0.0, i >= 0.0) {
        (false, _) => 0.0,
        (true, true) => i / err_hi,
        (true, false) => i / err_lo,
    };
    let mut rows = Vec::with_capacity(impacts.params.len());
    for p in &impacts.params {
        let r = p
            .poi(poi)
            .ok_or(format!("parameter {} has no \"{poi}\" values", p.name))?;
        let (impact_hi, impact_lo) = (r[2] - best, r[0] - best);
        let mut row = Row {
            param: p.clone(),
            impact_hi,
            impact_lo,
            impact_rel_hi: relative(impact_hi),
            impact_rel_lo: relative(impact_lo),
            pull: 0.0,
            pull_ok: false,
            constraint: 9999.0,
            scaled: 0.0,
            scaled_hi: 0.0,
            scaled_lo: 0.0,
        };
        if p.constrained() {
            let [pre_lo, nominal, pre_hi] = p.prefit;
            let [fit_lo, fit, fit_hi] = p.fit;
            // a shift from the nominal in units of the pre-fit error on its side
            let in_sigmas = |d: f64| {
                if d >= 0.0 {
                    d / (pre_hi - nominal)
                } else {
                    d / (nominal - pre_lo)
                }
            };
            row.scaled = in_sigmas(fit - nominal);
            row.scaled_hi = in_sigmas(fit_hi - nominal) - row.scaled;
            row.scaled_lo = row.scaled - in_sigmas(fit_lo - nominal);
            row.constraint = (fit_hi - fit_lo) / (pre_hi - pre_lo);
            // the shift over the width the fit took away, on the side facing the nominal
            let (pre, post) = if fit > nominal {
                (nominal - pre_lo, fit - fit_lo)
            } else {
                (pre_hi - nominal, fit_hi - fit)
            };
            let removed = pre * pre - post * post;
            if post <= pre && removed.abs() >= 0.001 * pre * pre {
                row.pull = (fit - nominal) / removed.sqrt();
                row.pull_ok = true;
            }
        }
        rows.push(row);
    }
    let descending = |a: f64, b: f64| b.total_cmp(&a);
    match sort {
        Sort::Impact => {
            let size = |r: &Row| {
                r.param
                    .impact(poi)
                    .map_or(r.impact_hi.abs().max(r.impact_lo.abs()), f64::abs)
            };
            rows.sort_by(|a, b| descending(size(a), size(b)));
        }
        Sort::Constraint => rows.sort_by(|a, b| a.constraint.total_cmp(&b.constraint)),
        Sort::Pull => rows.sort_by(|a, b| descending(a.pull.abs(), b.pull.abs())),
    }
    Ok(rows)
}

/// The decimal place (power of ten of the last digit kept) the Particle Data Group's rule gives an error `e` > 0:
/// its three leading digits 100-354 keep two significant digits, 355-949 one, and 950-999 round up to 1000 with two.
fn pdg_place(e: f64) -> i32 {
    let mut k = e.log10().floor() as i32;
    let leading = |k: i32| e / 10f64.powi(k - 2);
    // log10 can land a hair off a power of ten
    while leading(k) < 100.0 {
        k -= 1;
    }
    while leading(k) >= 1000.0 {
        k += 1;
    }
    let three = leading(k).round();
    if three <= 354.0 {
        k - 1
    } else {
        k
    }
}

/// `v` rounded to the decimal place `place` (halves to even), as a plain decimal keeping the zeros down to it.
fn at_place(v: f64, place: i32) -> String {
    let digits = if place < 0 {
        v * 10f64.powi(-place)
    } else {
        v / 10f64.powi(place)
    };
    let q = digits.round_ties_even() + 0.0; // + 0.0 turns -0 into 0
    if place < 0 {
        let decimals = (-place) as usize;
        format!("{:.decimals$}", q / 10f64.powi(-place))
    } else {
        format!("{:.0}", q * 10f64.powi(place))
    }
}

/// The PDG-rounded value and errors of `nom` +`e_hi` -`e_lo`, as strings: the smaller error sets the precision (an
/// error of 0 counts as 1 there and is printed "0"), and all three are rounded to it.
pub fn rounded(nom: f64, e_hi: f64, e_lo: f64) -> (String, String, String) {
    let (e_hi, e_lo) = (e_hi.max(0.0), e_lo.max(0.0));
    let deciding = |e: f64| if e > 0.0 { e } else { 1.0 };
    let place = pdg_place(deciding(e_hi).min(deciding(e_lo)));
    let error = |e: f64| {
        if e > 0.0 {
            at_place(e, place)
        } else {
            "0".to_string()
        }
    };
    (at_place(nom, place), error(e_hi), error(e_lo))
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
        let cases: [Case; 15] = [
            (
                (5.134302896065165, 16.090778217919617, 5.134302896065165),
                ("5", "16", "5"),
            ),
            ((1.0, 0.123, 0.0456), ("1.00", "0.12", "0.05")),
            ((0.98, 0.25, 0.25), ("0.98", "0.25", "0.25")),
            ((12.3, 4.6, 4.6), ("12", "5", "5")),
            ((1234.5, 321.0, 95.0), ("1230", "320", "100")),
            (
                (0.000123, 4.56e-05, 7.89e-05),
                ("0.00012", "0.00005", "0.00008"),
            ),
            ((-0.5, 0.0, 0.3), ("-0.50", "0", "0.30")),
            ((1.0, 0.0, 0.0), ("1.0", "0", "0")),
            ((3.14158, 0.0099, 0.0101), ("3.142", "0.010", "0.010")),
            ((0.364, 0.354, 0.355), ("0.36", "0.35", "0.36")),
            ((2.5, 0.0251, 0.0251), ("2.500", "0.025", "0.025")),
            ((0.125, 0.0125, 0.0125), ("0.125", "0.012", "0.012")),
            ((1e6, 3.5e4, 3.5e4), ("1000000", "35000", "35000")),
            ((7.0, 0.0949, 0.2), ("7.00", "0.09", "0.20")),
            ((-3.2, 1.2, -0.4), ("-3.2", "1.2", "0")),
        ];
        for ((n, h, l), (a, b, c)) in cases {
            assert_eq!(
                rounded(n, h, l),
                (a.to_string(), b.to_string(), c.to_string()),
                "{n} {h} {l}"
            );
        }
    }
}
