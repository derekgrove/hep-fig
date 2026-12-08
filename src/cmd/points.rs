//! `hep-fig points`: multi-fit expected significance comparison plots.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::plots::Experiment;
use crate::render::Canvas;
use crate::styles::ku::{points_with_theme, Series};
use crate::styles::Preset;

use super::{say_line, split, Output};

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
  --experiment EXP  collaboration theme: cms, atlas, lhcb, alice, dune, none
  --status TEXT     experiment status tag (e.g. Simulation, Preliminary, \"\")
  --preset NAME     visual layout preset: ku (default) or generic (theme-aware)
  --out FILE        the figure (.pdf, .png or .svg)
  --dpi N           PNG resolution (default 200)

example:
  hep-fig points spec.json --out significance_comparison.pdf
";

/// Parse a points JSON spec and render its [`Canvas`] directly in memory.
#[allow(dead_code)]
pub fn draw_json(text: &str) -> Result<(Canvas, Option<PathBuf>), String> {
    draw_json_with_preset(text, None)
}

/// Parse a points JSON spec with an optional CLI `--preset` override and render its [`Canvas`] in memory.
pub fn draw_json_with_preset(
    text: &str,
    preset_override: Option<Preset>,
) -> Result<(Canvas, Option<PathBuf>), String> {
    let spec: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let title = spec.get("title").and_then(Value::as_str).unwrap_or("");
    let strings = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    let signals = strings(spec.get("signals"));
    let mut series = Vec::new();
    for s in spec
        .get("series")
        .and_then(Value::as_array)
        .ok_or("no \"series\" list")?
    {
        let (Some(legend), Some(z)) = (
            s.get(0).and_then(Value::as_str),
            s.get(1).and_then(Value::as_object),
        ) else {
            return Err("each series is [legend, {signal: Z or null}]".into());
        };
        let z = z.iter().map(|(k, v)| (k.clone(), v.as_f64())).collect();
        series.push(Series {
            legend: legend.to_string(),
            z,
        });
    }
    let labels: HashMap<String, String> = spec
        .get("labels")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let default_path = spec.get("path").and_then(Value::as_str).map(PathBuf::from);
    let parsed_exp = spec
        .get("experiment")
        .and_then(Value::as_str)
        .and_then(Experiment::parse);
    let explicit_preset = preset_override.or_else(|| {
        spec.get("preset")
            .and_then(Value::as_str)
            .and_then(Preset::parse)
    });
    let preset = Preset::resolve(explicit_preset, parsed_exp);
    let exp_label = spec
        .get("exp_label")
        .and_then(Value::as_str)
        .or_else(|| spec.get("cms_label").and_then(Value::as_str))
        .map(String::from)
        .unwrap_or_else(|| {
            let exp = parsed_exp.unwrap_or(Experiment::Cms);
            let def_status = if exp == Experiment::None {
                ""
            } else {
                "Simulation"
            };
            let status = spec
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or(def_status);
            exp.format_stamp(status)
        });
    let canvas = points_with_theme(
        title, &series, &signals, &labels, &exp_label, preset, parsed_exp,
    )?;
    Ok((canvas, default_path))
}

fn render_from_args(args: &[String]) -> Result<(Canvas, Option<PathBuf>, Output), String> {
    let (input, output, rest) = split(args, &[])?;
    let mut experiment: Option<String> = None;
    let mut status: Option<String> = None;
    for (k, v) in rest {
        match k.as_str() {
            "--experiment" | "--exp" => experiment = v,
            "--status" => status = v,
            other => {
                return Err(format!(
                    "unknown option {other} (see hep-fig points --help)"
                ))
            }
        }
    }
    let input = input.ok_or("missing <spec.json> (see hep-fig points --help)")?;
    let raw = std::fs::read_to_string(&input).map_err(|e| format!("{}: {e}", input.display()))?;
    let text =
        crate::plots::theme::apply_json_overrides(&raw, experiment.as_deref(), status.as_deref())?;
    let (canvas, default_path) = draw_json_with_preset(&text, output.preset)
        .map_err(|e| format!("{}: {e}", input.display()))?;
    Ok((canvas, default_path, output))
}

/// Render `hep-fig points` arguments directly into an in-memory [`Canvas`] without writing files.
#[allow(dead_code)]
pub fn collect_canvases(args: &[String]) -> Result<Vec<Canvas>, String> {
    let (canvas, _, _) = render_from_args(args)?;
    Ok(vec![canvas])
}

pub fn run(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let (canvas, default_path, output) = render_from_args(args)?;
    let out = output
        .out
        .clone()
        .or(default_path)
        .ok_or("no --out FILE (and no \"path\" in the spec)")?;
    canvas.save(&out, output.dpi)?;
    if !quiet {
        say_line!("{}", out.display());
    }
    Ok(vec![out])
}
