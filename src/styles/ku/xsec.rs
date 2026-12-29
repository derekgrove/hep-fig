//! Generic signal cross-section interpolation tables for scaling signal-strength limits `r` to cross-section
//! upper limits (`r * sigma(mass)`).
//!
//! Supported file formats (via `--xsec FILE`):
//! - CSV / TSV / whitespace-delimited text: two numeric columns `<mass> <xsec>` (or `<mass>,<xsec>`), ignoring blank
//!   lines, `#` comments, and optional header rows;
//! - JSON: `{"100": 22.6, ...}` or `[[100, 22.6], ...]`;
//! - TOML: `[xsec]` map (`"100" = 22.6`) or `[[point]]` list (`mass = 100.0`, `xsec = 22.6`).

use std::path::Path;

use serde_json::Value;

use crate::styles::read;

/// Sorted `(mass, cross_section)` table interpolated exponentially (log-linearly) in cross section.
#[derive(Debug, Clone, PartialEq)]
pub struct XsecTable {
    points: Vec<(f64, f64)>,
}

impl XsecTable {
    /// Load a cross-section table from a CSV, TSV, TXT, JSON, or TOML file.
    pub fn load(path: &Path) -> Result<Self, String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let ext = ext.to_ascii_lowercase();
        read(path, |text| Self::parse(text, &ext))
    }

    /// Parse a cross-section table given file text and extension (`json`, `toml`, or delimited text).
    pub fn parse(text: &str, ext: &str) -> Result<Self, String> {
        let mut points = match ext {
            "json" => parse_json(text)?,
            "toml" => parse_toml(text)?,
            _ => parse_delimited(text)?,
        };
        points.retain(|&(m, s)| m.is_finite() && s.is_finite() && s > 0.0);
        if points.is_empty() {
            return Err("no valid (mass, positive cross-section) entries found".into());
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points.dedup_by(|a, b| (a.0 - b.0).abs() <= 1e-12);
        Ok(XsecTable { points })
    }

    /// Interpolated cross section at `mass`: exponential (straight in log) between neighbouring points, 0 outside
    /// the table's mass range or on non-finite input.
    pub fn at(&self, mass: f64) -> f64 {
        let (Some(&(low, sigma)), Some(&(high, _))) = (self.points.first(), self.points.last())
        else {
            return 0.0;
        };
        if !(low..=high).contains(&mass) {
            return 0.0;
        }
        let k = self.points.partition_point(|&(m, _)| m < mass);
        if k == 0 {
            return sigma;
        }
        let ((m0, s0), (m1, s1)) = (self.points[k - 1], self.points[k]);
        let falloff = (s0 / s1).ln() / (m1 - m0);
        s0 * (-(falloff * (mass - m0))).exp()
    }
}

fn parse_delimited(text: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut out = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line
            .split(|c: char| c == ',' || c == '\t' || c.is_ascii_whitespace())
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() < 2 {
            if idx == 0 {
                continue;
            }
            return Err(format!("line {}: expected `<mass> <xsec>`", idx + 1));
        }
        match (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
            (Ok(m), Ok(s)) => out.push((m, s)),
            _ if out.is_empty() => continue, // skip optional header row
            _ => {
                return Err(format!(
                    "line {}: expected numbers, got `{}`, `{}`",
                    idx + 1,
                    parts[0],
                    parts[1]
                ))
            }
        }
    }
    Ok(out)
}

/// The entry of a map from mass to cross section.
fn keyed(mass: &str, xsec: Option<f64>) -> Result<(f64, f64), String> {
    let m = mass
        .parse()
        .map_err(|_| format!("mass key `{mass}` is not a number"))?;
    let s = xsec.ok_or(format!("xsec for mass `{mass}` is not a number"))?;
    Ok((m, s))
}

fn parse_json(text: &str) -> Result<Vec<(f64, f64)>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let pair = |item: &Value| match item.as_array().map(Vec::as_slice) {
        Some([m, s, ..]) => {
            let m = m.as_f64().ok_or("mass is not a number")?;
            Ok((m, s.as_f64().ok_or("xsec is not a number")?))
        }
        _ => Err("expected [mass, xsec] pairs".to_string()),
    };
    match &v {
        Value::Object(map) => map.iter().map(|(m, s)| keyed(m, s.as_f64())).collect(),
        Value::Array(list) => list.iter().map(pair).collect(),
        _ => Err("expected JSON object {\"mass\": xsec} or array [[mass, xsec], ...]".into()),
    }
}

fn parse_toml(text: &str) -> Result<Vec<(f64, f64)>, String> {
    let v: toml::Value = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    let num = |val: &toml::Value| {
        let whole = val.as_integer().map(|i| i as f64);
        val.as_float().or(whole)
    };
    let map = v.get("xsec").and_then(toml::Value::as_table);
    let map = map.into_iter().flatten();
    let list = v.get("point").and_then(toml::Value::as_array);
    let list = list.into_iter().flatten().map(|item| {
        let field = |key: &str| {
            let value = item.get(key).and_then(num);
            value.ok_or(format!("[[point]] missing numeric `{key}`"))
        };
        Ok((field("mass")?, field("xsec")?))
    });
    map.map(|(m, s)| keyed(m, num(s))).chain(list).collect()
}

#[cfg(test)]
mod tests {
    use super::XsecTable;

    #[test]
    fn parses_csv_json_and_toml_and_interpolates_exponentially() {
        let csv = "# mass [GeV], xsec [fb]\nmass,xsec_fb\n100, 1000.0\n200, 100.0\n300, 10.0\n";
        let t = XsecTable::parse(csv, "csv").unwrap();
        assert!((t.at(100.0) - 1000.0).abs() < 1e-12);
        assert!((t.at(150.0) - (1000.0_f64 * 100.0).sqrt()).abs() < 1e-9);
        assert!((t.at(300.0) - 10.0).abs() < 1e-12);
        assert_eq!(t.at(99.9), 0.0);
        assert_eq!(t.at(300.1), 0.0);
        assert_eq!(t.at(f64::NAN), 0.0);

        let json = r#"{"100": 1000.0, "200": 100.0}"#;
        let tj = XsecTable::parse(json, "json").unwrap();
        assert!((tj.at(150.0) - (1000.0_f64 * 100.0).sqrt()).abs() < 1e-9);

        let toml = "[xsec]\n\"100\" = 1000.0\n\"200\" = 100.0\n";
        let tt = XsecTable::parse(toml, "toml").unwrap();
        assert!((tt.at(150.0) - (1000.0_f64 * 100.0).sqrt()).abs() < 1e-9);
    }
}
