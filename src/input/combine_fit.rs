//! combine-fit's `diagnostics.json` (`combine-fit diagnostics <card> --out DIR`).
//!
//! Layout: `{"bins": [...], "data": {bin: n}, "prefit": {"bins": BINS}, "fit_b": {..., "bins": BINS}, "fit_s": ...}`
//! with `BINS = {bin: {"processes": {proc: [value, error]}, "total_background": [v, e], ...}}`. The data errors
//! are not in the file; they are the Garwood intervals Combine writes for its data graphs.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::shapes::{garwood, Channel, Data, Fit, Shapes, Yield};

pub fn load(path: &Path, fits: &[&str]) -> Result<Shapes, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let json: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: not JSON: {e}", path.display()))?;
    let bad = |what: &str| {
        format!(
            "{}: {what}; expected combine-fit's diagnostics.json (from `combine-fit diagnostics <card> --out DIR`)",
            path.display()
        )
    };
    let channels: Vec<String> = json["bins"]
        .as_array()
        .ok_or_else(|| bad("no \"bins\" list"))?
        .iter()
        .filter_map(|b| b.as_str().map(str::to_string))
        .collect();
    let data = json["data"].as_object();
    let pair = |v: &Value| -> Option<(f64, f64)> {
        let a = v.as_array()?;
        Some((
            a.first()?.as_f64()?,
            a.get(1).and_then(Value::as_f64).unwrap_or(0.0),
        ))
    };
    let mut shapes = Shapes {
        source: path.display().to_string(),
        channels: channels.clone(),
        fits: Vec::new(),
    };
    for &fit in fits {
        let bins = json[fit]["bins"].as_object().ok_or_else(|| {
            let have: Vec<&str> = ["prefit", "fit_b", "fit_s"]
                .into_iter()
                .filter(|f| json[*f].is_object())
                .collect();
            format!(
                "{}: no \"{fit}\" in this diagnostics.json (it has: {}){}",
                path.display(),
                have.join(", "),
                if fit == "fit_s" {
                    "; combine-fit leaves it out with --skip-sb"
                } else {
                    ""
                }
            )
        })?;
        let mut out = Fit {
            channels: HashMap::new(),
        };
        for name in &channels {
            let mut ch = Channel::default();
            if let Some(b) = bins.get(name) {
                if let Some(procs) = b["processes"].as_object() {
                    for (p, v) in procs {
                        if let Some((value, error)) = pair(v) {
                            ch.processes.push(Yield {
                                name: p.clone(),
                                value,
                                error,
                            });
                        }
                    }
                }
                for total in ["total_background", "total_signal", "total"] {
                    if let Some((value, error)) = pair(&b[total]) {
                        ch.processes.push(Yield {
                            name: total.into(),
                            value,
                            error,
                        });
                    }
                }
            }
            if let Some(n) = data.and_then(|d| d.get(name)).and_then(Value::as_f64) {
                let (lo, hi) = garwood(n);
                ch.data = Some(Data {
                    value: n,
                    err_lo: lo,
                    err_hi: hi,
                });
            }
            out.channels.insert(name.clone(), ch);
        }
        shapes.fits.push((fit.to_string(), out));
    }
    Ok(shapes)
}
