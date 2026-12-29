//! combine-fit's `diagnostics.json` (`combine-fit diagnostics <card> --out DIR`).
//!
//! Layout: `{"bins": [...], "data": {bin: n}, "prefit": {"bins": BINS}, "fit_b": {..., "bins": BINS}, "fit_s": ...}`
//! with `BINS = {bin: {"processes": {proc: [value, error]}, "total_background": [v, e], ...}}`. The data errors
//! are not in the file; they are the Garwood intervals Combine writes for its data graphs.

use std::path::Path;

use serde_json::Value;

use crate::files;
use crate::shapes::{garwood, Channel, Data, Fit, Shapes, Yield};

/// Parses a `[value, error]` JSON array, defaulting missing errors to `0.0`.
fn read_yield(name: &str, pair: &Value) -> Option<Yield> {
    Some(Yield {
        name: name.into(),
        value: pair.get(0)?.as_f64()?,
        error: pair.get(1).and_then(Value::as_f64).unwrap_or(0.0),
    })
}

fn read_channel(bin: &Value, data: Option<f64>) -> Channel {
    let processes = bin["processes"].as_object().into_iter().flatten();
    let processes = processes.map(|(name, pair)| (name.as_str(), pair));
    let totals = ["total_background", "total_signal", "total"].map(|name| (name, &bin[name]));
    Channel {
        processes: processes
            .chain(totals)
            .filter_map(|(name, pair)| read_yield(name, pair))
            .collect(),
        data: data.map(|value| {
            let (err_lo, err_hi) = garwood(value);
            Data {
                value,
                err_lo,
                err_hi,
            }
        }),
    }
}

pub fn load(path: &Path, fits: &[&str]) -> Result<Shapes, String> {
    let shapes = files::read(path, |text| parse(text, fits))?;
    Ok(Shapes {
        source: path.display().to_string(),
        ..shapes
    })
}

fn parse(text: &str, fits: &[&str]) -> Result<Shapes, String> {
    let json: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let channels = json["bins"].as_array().ok_or("no \"bins\" list; expected combine-fit's diagnostics.json (from `combine-fit diagnostics <card> --out DIR`)")?;
    let channels = channels.iter().filter_map(Value::as_str);
    let read_fit = |&fit: &&str| {
        let bins = json[fit]["bins"].as_object().ok_or_else(|| {
            let mut there = vec!["prefit", "fit_b", "fit_s"];
            there.retain(|fit| json[*fit].is_object());
            let there = there.join(", ");
            let hint = match fit {
                "fit_s" => "; combine-fit leaves it out with --skip-sb",
                _ => "",
            };
            format!("no \"{fit}\" in this diagnostics.json (it has: {there}){hint}")
        })?;
        let read = |name: &str| {
            let bin = bins.get(name).unwrap_or(&Value::Null);
            (
                name.to_string(),
                read_channel(bin, json["data"][name].as_f64()),
            )
        };
        let channels = channels.clone().map(read).collect();
        Ok((fit.to_string(), Fit { channels }))
    };
    Ok(Shapes {
        source: String::new(),
        fits: fits.iter().map(read_fit).collect::<Result<_, String>>()?,
        channels: channels.map(String::from).collect(),
    })
}
