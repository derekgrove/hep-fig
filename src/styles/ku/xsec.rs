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

/// Sorted `(mass, cross_section)` table interpolated exponentially (log-linearly) in cross section.
#[derive(Debug, Clone, PartialEq)]
pub struct XsecTable {
    points: Vec<(f64, f64)>,
}

impl XsecTable {
    /// Load a cross-section table from a CSV, TSV, TXT, JSON, or TOML file.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        Self::parse(&text, &ext).map_err(|e| format!("{}: {e}", path.display()))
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
        if !mass.is_finite() || self.points.is_empty() {
            return 0.0;
        }
        let first = self.points[0].0;
        let last = self.points[self.points.len() - 1].0;
        if !(first..=last).contains(&mass) {
            return 0.0;
        }
        if self.points.len() == 1 {
            return self.points[0].1;
        }
        let k = self.points.partition_point(|&(m, _)| m < mass).max(1);
        let ((m0, s0), (m1, s1)) = (self.points[k - 1], self.points[k]);
        if (m1 - m0).abs() <= 1e-12 {
            return s0;
        }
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

fn parse_json(text: &str) -> Result<Vec<(f64, f64)>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let mut out = Vec::new();
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            let m: f64 = k
                .parse()
                .map_err(|_| format!("mass key `{k}` is not a number"))?;
            let s = val
                .as_f64()
                .ok_or_else(|| format!("xsec for mass `{k}` is not a number"))?;
            out.push((m, s));
        }
    } else if let Some(arr) = v.as_array() {
        for item in arr {
            let pair = item
                .as_array()
                .filter(|a| a.len() >= 2)
                .ok_or("expected [mass, xsec] pairs")?;
            let m = pair[0].as_f64().ok_or("mass is not a number")?;
            let s = pair[1].as_f64().ok_or("xsec is not a number")?;
            out.push((m, s));
        }
    } else {
        return Err("expected JSON object {\"mass\": xsec} or array [[mass, xsec], ...]".into());
    }
    Ok(out)
}

fn parse_toml(text: &str) -> Result<Vec<(f64, f64)>, String> {
    let v: toml::Value = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    let mut out = Vec::new();
    let num = |val: &toml::Value| {
        val.as_float()
            .or_else(|| val.as_integer().map(|i| i as f64))
    };
    if let Some(table) = v.get("xsec").and_then(toml::Value::as_table) {
        for (k, val) in table {
            let m: f64 = k
                .parse()
                .map_err(|_| format!("mass key `{k}` is not a number"))?;
            let s = num(val).ok_or_else(|| format!("xsec for mass `{k}` is not a number"))?;
            out.push((m, s));
        }
    }
    if let Some(points) = v.get("point").and_then(toml::Value::as_array) {
        for item in points {
            let m = item
                .get("mass")
                .and_then(num)
                .ok_or("[[point]] missing numeric `mass`")?;
            let s = item
                .get("xsec")
                .and_then(num)
                .ok_or("[[point]] missing numeric `xsec`")?;
            out.push((m, s));
        }
    }
    Ok(out)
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
