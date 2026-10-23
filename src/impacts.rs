// Derived from Combine (HiggsAnalysis-CombinedLimit) v10.3.1 scripts/plotImpacts.py, python/calculate_pulls.py and
// python/tool_base/rounding.py (rounding.py written by andre.david@cern.ch), Apache-2.0 (see LICENSE-APACHE);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! Nuisance-parameter impacts: combineTool's `impacts.json` (`combineTool.py -M Impacts -o impacts.json`, and
//! cardfit's `cardfit impacts`, which writes the same layout), and the quantities Combine's `plotImpacts.py`
//! (v10.3.1) derives from it: pulls, constraints, impacts, the ranking, and the PDG rounding of the POI.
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

/// How plotImpacts.py orders the parameters (`--sort`).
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

/// One parameter as plotImpacts.py draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub param: Param,
    /// Signed impacts on the POI: r(+1 sigma) - r̂ and r(-1 sigma) - r̂ (or relative to the POI's errors).
    pub impact_hi: f64,
    pub impact_lo: f64,
    pub impact_rel_hi: f64,
    pub impact_rel_lo: f64,
    /// `diffPullAsym` pull, and whether it could be computed.
    pub pull: f64,
    pub pull_ok: bool,
    pub constraint: f64,
    /// The fitted value in units of the pre-fit error and its errors (`sc_fit`, `sc_fit_hi`, `sc_fit_lo`).
    pub sc_fit: f64,
    pub sc_fit_hi: f64,
    pub sc_fit_lo: f64,
}

/// `calculate_pulls.diffPull`: (pull, ok).
fn diff_pull(x: f64, x0: f64, sx: f64, sx0: f64) -> (f64, bool) {
    if ((sx * sx - sx0 * sx0) / (sx0 * sx0)).abs() < 0.001 || sx > sx0 {
        (0.0, false)
    } else {
        ((x - x0) / (sx0 * sx0 - sx * sx).sqrt(), true)
    }
}

/// The rows of plotImpacts.py for `poi`, in its `--sort` order (Python's stable sort).
pub fn rows(impacts: &Impacts, poi: &str, sort: Sort) -> Result<Vec<Row>, String> {
    let poi_fit = impacts.pois.iter().find(|(n, _)| n == poi).map(|(_, f)| *f).ok_or(format!(
        "no POI '{poi}' in the file (it has {})",
        impacts.pois.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")
    ))?;
    let (up, down) = (poi_fit[2] - poi_fit[1], poi_fit[1] - poi_fit[0]);
    let mut rows = Vec::new();
    for p in &impacts.params {
        let r = p.poi(poi).ok_or(format!("parameter {} has no \"{poi}\" values", p.name))?;
        let impact_hi = r[2] - r[1];
        let impact_lo = r[0] - r[1];
        let (impact_rel_hi, impact_rel_lo) = if up > 0.0 && down > 0.0 {
            (impact_hi / if impact_hi >= 0.0 { up } else { down }, impact_lo / if impact_lo >= 0.0 { up } else { down })
        } else {
            (0.0, 0.0)
        };
        let mut row = Row {
            param: p.clone(),
            impact_hi,
            impact_lo,
            impact_rel_hi,
            impact_rel_lo,
            pull: 0.0,
            pull_ok: false,
            constraint: 9999.0,
            sc_fit: 0.0,
            sc_fit_hi: 0.0,
            sc_fit_lo: 0.0,
        };
        if p.constrained() {
            let (pre, fit) = (p.prefit, p.fit);
            let (pre_hi, pre_lo) = (pre[2] - pre[1], pre[1] - pre[0]);
            let (fit_hi, fit_lo) = (fit[2] - fit[1], fit[1] - fit[0]);
            // diffPullAsym: the lower errors when above the nominal, the upper ones otherwise
            let (pull, ok) = if fit[1] > pre[1] { diff_pull(fit[1], pre[1], fit_lo, pre_lo) } else { diff_pull(fit[1], pre[1], fit_hi, pre_hi) };
            row.pull = pull;
            row.pull_ok = ok;
            row.constraint = (fit[2] - fit[0]) / (pre[2] - pre[0]);
            let scale = |d: f64| if d >= 0.0 { d / pre_hi } else { d / pre_lo };
            row.sc_fit = scale(fit[1] - pre[1]);
            row.sc_fit_hi = scale(fit[2] - pre[1]) - row.sc_fit;
            row.sc_fit_lo = row.sc_fit - scale(fit[0] - pre[1]);
        }
        rows.push(row);
    }
    // plotImpacts.py sorts by abs(impact_<POI>) as written in the file
    let key = |r: &Row| -> f64 {
        match sort {
            Sort::Impact => r.param.impact(poi).unwrap_or_else(|| r.impact_hi.abs().max(r.impact_lo.abs())).abs(),
            Sort::Constraint => r.constraint.abs(),
            Sort::Pull => r.pull.abs(),
        }
    };
    match sort {
        Sort::Constraint => rows.sort_by(|a, b| key(a).total_cmp(&key(b))),
        _ => rows.sort_by(|a, b| key(b).total_cmp(&key(a))),
    }
    Ok(rows)
}

/// Python's `Decimal(str(v)).quantize(Decimal(reference))` with ROUND_HALF_EVEN, `reference` like "0.01" or "1E+1".
fn quantize(v: f64, exponent: i32) -> String {
    // str(v): the shortest repr; Decimal keeps those digits exactly
    let repr = format!("{v:e}");
    let (mantissa, exp) = repr.split_once('e').unwrap_or((&repr, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    let frac_len = mantissa.split_once('.').map_or(0, |(_, f)| f.len()) as i32;
    // value = digits x 10^(exp - frac_len)
    let mut coeff: Vec<u8> = digits.bytes().map(|b| b - b'0').collect();
    let mut e = exp - frac_len;
    if e < exponent {
        // drop (exponent - e) digits with half-even rounding
        let drop = (exponent - e) as usize;
        let (keep, gone): (Vec<u8>, Vec<u8>) = if drop >= coeff.len() {
            (vec![0], {
                let mut g = vec![0u8; drop - coeff.len()];
                g.extend(&coeff);
                g
            })
        } else {
            (coeff[..coeff.len() - drop].to_vec(), coeff[coeff.len() - drop..].to_vec())
        };
        let mut keep = keep;
        let first = gone[0];
        let rest_nonzero = gone[1..].iter().any(|&d| d != 0);
        let last_odd = keep.last().copied().unwrap_or(0) % 2 == 1;
        if first > 5 || (first == 5 && (rest_nonzero || last_odd)) {
            let mut i = keep.len();
            loop {
                if i == 0 {
                    keep.insert(0, 1);
                    break;
                }
                i -= 1;
                if keep[i] == 9 {
                    keep[i] = 0;
                } else {
                    keep[i] += 1;
                    break;
                }
            }
        }
        coeff = keep;
        e = exponent;
    } else {
        // pad with zeros down to the exponent
        coeff.extend(std::iter::repeat_n(0, (e - exponent) as usize));
        e = exponent;
    }
    while coeff.len() > 1 && coeff[0] == 0 {
        coeff.remove(0);
    }
    let s: String = coeff.iter().map(|d| char::from(b'0' + d)).collect();
    let neg = negative && s.chars().any(|c| c != '0');
    let body = if e >= 0 {
        // Decimal prints e.g. 1.2E+3 for positive exponents
        if e == 0 {
            s
        } else {
            let mut m = s.clone();
            let adjusted = s.len() as i32 - 1 + e;
            if s.len() > 1 {
                m.insert(1, '.');
            }
            format!("{m}E+{adjusted}")
        }
    } else {
        let point = (-e) as usize;
        if s.len() > point {
            format!("{}.{}", &s[..s.len() - point], &s[s.len() - point..])
        } else {
            format!("0.{}{}", "0".repeat(point - s.len()), s)
        }
    };
    if neg {
        format!("-{body}")
    } else {
        body
    }
}

/// The exponent of a quantize reference string (`"0.01"` -> -2, `"1"` -> 0, `"10"` -> 0, `"1E+1"` -> 1).
fn exponent_of(reference: &str) -> i32 {
    if let Some((_, e)) = reference.split_once(['E', 'e']) {
        return e.parse().unwrap_or(0);
    }
    reference.split_once('.').map_or(0, |(_, f)| -(f.len() as i32))
}

/// Python `str(10 ** n)` for an int power: "1", "10", "100"; for n < 0, `str(10 ** n)` is a float: "0.1", "0.01",
/// "0.001", "0.0001", then "1e-05" ...
fn pow10_str(n: i32) -> String {
    if n >= 0 {
        format!("1{}", "0".repeat(n as usize))
    } else if n >= -4 {
        format!("0.{}1", "0".repeat((-n - 1) as usize))
    } else {
        format!("1e-{:02}", -n)
    }
}

/// `rounding.roundUnc(unc, "PDG")`: (uncertainty digits, magnitude).
fn pdg_round_unc(unc: f64) -> (String, i32) {
    let mag = unc.log10().floor() as i32;
    let digs = unc / 10f64.powi(mag);
    let mut prec = 1;
    let three = (100.0 * digs).round() as i64;
    if (100..=354).contains(&three) {
        prec += 1;
    }
    let unc_str = quantize(digs, exponent_of(&pow10_str(1 - prec)));
    // str((Decimal(uncStr) * 10**(prec-1)).quantize(Decimal("1")))
    let scaled = unc_str.parse::<f64>().unwrap_or(0.0) * 10f64.powi(prec - 1);
    let s = quantize(scaled, 0);
    (s, mag - (prec - 1))
}

/// `matchPrec(val, refStr)`.
fn match_prec(v: f64, reference: &str) -> String {
    quantize(v, exponent_of(reference))
}

/// plotImpacts.py `GetRounded(nom, e_hi, e_lo)`: the PDG-rounded value and errors as strings.
pub fn rounded(nom: f64, e_hi: f64, e_lo: f64) -> (String, String, String) {
    let e_hi = e_hi.max(0.0);
    let e_lo = e_lo.max(0.0);
    let up = if e_hi != 0.0 { e_hi } else { 1.0 };
    let down = if e_lo != 0.0 { e_lo } else { 1.0 };
    // PDGRoundAsym
    let reference = up.min(down);
    let (ref_str, mag) = pdg_round_unc(reference);
    let scale = 10f64.powi(mag);
    let up_s = match_prec(up / scale, &ref_str);
    let down_s = match_prec(down / scale, &ref_str);
    let val_s = match_prec(nom / scale, &ref_str);
    // downgradePrec(valStr, mag): matchPrec(float(valStr) * 10**mag, str(10**mag))
    let mag_str = pow10_str(mag);
    let downgrade = |s: &str| match_prec(s.parse::<f64>().unwrap_or(0.0) * py_pow10(mag), &mag_str);
    let s_nom = downgrade(&val_s);
    let s_hi = if e_hi != 0.0 { downgrade(&up_s) } else { "0".into() };
    let s_lo = if e_lo != 0.0 { downgrade(&down_s) } else { "0".into() };
    (s_nom, s_hi, s_lo)
}

/// Python's `10 ** n` as a float (an exact int for n >= 0).
fn py_pow10(n: i32) -> f64 {
    10f64.powi(n)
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
        assert_eq!(quantize(2.5, 0), "2");
        assert_eq!(quantize(3.5, 0), "4");
        assert_eq!(quantize(0.0456, -3), "0.046");
    }
}
