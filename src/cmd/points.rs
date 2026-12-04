//! `hep-fig points`: multi-fit expected significance comparison plots.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::plots::Experiment;
use crate::render::Canvas;
use crate::styles::ku::{points_with_label, Series};

use super::{say_line, split};

pub const HELP: &str = "\
hep-fig points <spec.json> [--out FILE]: expected significance per signal across one to four fits

Draws one marker style per fit, prints values above the points, adds a legend when comparing multiple
fits, and crops the page to the drawing.

<spec.json> holds
  title     the text at the top right
  series    [[legend, {signal: Z or null}], ...], one to four fits
  signals   the signals in x order (those with no value in any fit are left out)
  labels    {signal: axis label} (optional; a signal without one is labelled by its name)
  path      where to write the figure, when --out is not given (optional)

options:
  --out FILE        the figure (.pdf, .png or .svg)
  --dpi N           PNG resolution (default 200)

example:
  hep-fig points spec.json --out significance_comparison.pdf
";

/// Parse a points JSON spec and render its [`Canvas`] directly in memory.
pub fn draw_json(text: &str) -> Result<(Canvas, Option<PathBuf>), String> {
    let spec: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let title = spec.get("title").and_then(Value::as_str).unwrap_or("");
    let strings = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
            .unwrap_or_default()
    };
    let signals = strings(spec.get("signals"));
    let mut series = Vec::new();
    for s in spec.get("series").and_then(Value::as_array).ok_or("no \"series\" list")? {
        let (Some(legend), Some(z)) = (s.get(0).and_then(Value::as_str), s.get(1).and_then(Value::as_object)) else {
            return Err("each series is [legend, {signal: Z or null}]".into());
        };
        let z = z.iter().map(|(k, v)| (k.clone(), v.as_f64())).collect();
        series.push(Series { legend: legend.to_string(), z });
    }
    let labels: HashMap<String, String> = spec
        .get("labels")
        .and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default();
    let default_path = spec.get("path").and_then(Value::as_str).map(PathBuf::from);
    let exp_label = spec
        .get("exp_label")
        .and_then(Value::as_str)
        .or_else(|| spec.get("cms_label").and_then(Value::as_str))
        .map(String::from)
        .unwrap_or_else(|| {
            let exp = spec
                .get("experiment")
                .and_then(Value::as_str)
                .and_then(Experiment::parse)
                .unwrap_or(Experiment::Cms);
            let status = spec.get("status").and_then(Value::as_str).unwrap_or("Simulation");
            exp.format_stamp(status)
        });
    let canvas = points_with_label(title, &series, &signals, &labels, &exp_label)?;
    Ok((canvas, default_path))
}

pub fn run(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let (input, output, rest) = split(args, &[])?;
    let mut experiment: Option<String> = None;
    let mut status: Option<String> = None;
    for (k, v) in rest {
        match k.as_str() {
            "--experiment" | "--exp" => experiment = v,
            "--status" => status = v,
            other => return Err(format!("unknown option {other} (see hep-fig points --help)")),
        }
    }
    let input = input.ok_or("missing <spec.json> (see hep-fig points --help)")?;
    let raw = std::fs::read_to_string(&input).map_err(|e| format!("{}: {e}", input.display()))?;
    let text = crate::plots::theme::apply_json_overrides(&raw, experiment.as_deref(), status.as_deref())?;
    let (canvas, default_path) = draw_json(&text).map_err(|e| format!("{}: {e}", input.display()))?;
    let out = output.out.clone().or(default_path).ok_or("no --out FILE (and no \"path\" in the spec)")?;
    canvas.save(&out, output.dpi)?;
    if !quiet {
        say_line!("{}", out.display());
    }
    Ok(vec![out])
}
