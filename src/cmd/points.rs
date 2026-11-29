//! `hep-fig points`: cascades_yields' significance points (tools/analysis.py `points_plot`).

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use hep_fig::styles::ku::{points, Series};

use super::split;

pub const HELP: &str = "\
hep-fig points <spec.json> [--out FILE]: the expected significance of each signal for one or more fits, as
cascades_yields draws it (tools/analysis.py points_plot / draw_points): one marker style per fit, the values
printed over the points, a legend when there are several fits; the page cropped to the drawing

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
  hep-fig points spec.json --out significance_plots/All_regions_Run2.pdf
";

pub fn run(args: &[String]) -> Result<(), String> {
    let (input, output, rest) = split(args, &[])?;
    if let Some((k, _)) = rest.first() {
        return Err(format!("unknown option {k} (see hep-fig points --help)"));
    }
    let input = input.ok_or("missing <spec.json> (see hep-fig points --help)")?;
    let text = std::fs::read_to_string(&input).map_err(|e| format!("{}: {e}", input.display()))?;
    let bad = |what: &str| format!("{}: {what}", input.display());
    let spec: Value = serde_json::from_str(&text).map_err(|e| bad(&format!("not JSON: {e}")))?;
    let title = spec.get("title").and_then(Value::as_str).unwrap_or("");
    let strings = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array).map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default()
    };
    let signals = strings(spec.get("signals"));
    let mut series = Vec::new();
    for s in spec.get("series").and_then(Value::as_array).ok_or_else(|| bad("no \"series\" list"))? {
        let (Some(legend), Some(z)) = (s.get(0).and_then(Value::as_str), s.get(1).and_then(Value::as_object)) else {
            return Err(bad("each series is [legend, {signal: Z or null}]"));
        };
        let z = z.iter().map(|(k, v)| (k.clone(), v.as_f64())).collect();
        series.push(Series { legend: legend.to_string(), z });
    }
    let labels: HashMap<String, String> = spec
        .get("labels")
        .and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default();
    let out = output
        .out
        .clone()
        .or_else(|| spec.get("path").and_then(Value::as_str).map(PathBuf::from))
        .ok_or("no --out FILE (and no \"path\" in the spec)")?;
    points(title, &series, &signals, &labels)?.save(&out, output.dpi)?;
    crate::say_line!("{}", out.display());
    Ok(())
}
