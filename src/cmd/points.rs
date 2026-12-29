//! `hep-fig points`: multi-fit expected significance comparison plots.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::json::Fields as _;
use crate::plots::Experiment;
use crate::render::Canvas;
use crate::styles::ku::{points_with_theme, Series};
use crate::styles::Preset;

use super::plots::read_spec;
use super::{CommandLine, Target};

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
#[cfg(feature = "python")]
pub fn draw_json(text: &str) -> Result<(Canvas, Option<PathBuf>), String> {
    draw_json_with_preset(text, None)
}

/// Parses a points JSON spec with an optional CLI `--preset` override, rendering its [`Canvas`] in
/// memory and returning any embedded default `path`.
pub fn draw_json_with_preset(
    text: &str,
    preset: Option<Preset>,
) -> Result<(Canvas, Option<PathBuf>), String> {
    let spec: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let signals: Vec<String> = spec
        .array_at("signals")
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(String::from))
        .collect();
    let series = spec.array_at("series").ok_or("no \"series\" list")?;
    let series = series
        .iter()
        .map(read_series)
        .collect::<Result<Vec<_>, _>>()?;
    let labels: HashMap<String, String> = spec
        .get("labels")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(signal, label)| Some((signal.clone(), label.as_str()?.to_string())))
        .collect();
    let experiment = spec.str_at("experiment").and_then(Experiment::parse);
    let preset = preset.or_else(|| spec.str_at("preset").and_then(Preset::parse));
    let label = spec.str_at("exp_label").or(spec.str_at("cms_label"));
    let stamp = match (label, experiment.unwrap_or(Experiment::Cms)) {
        (Some(label), _) => label.to_string(),
        (None, Experiment::None) => {
            Experiment::None.format_stamp(spec.str_at("status").unwrap_or_default())
        }
        (None, named) => named.format_stamp(spec.str_at("status").unwrap_or("Simulation")),
    };
    let canvas = points_with_theme(
        spec.str_at("title").unwrap_or_default(),
        &series,
        &signals,
        &labels,
        &stamp,
        Preset::resolve(preset, experiment),
        experiment,
    )?;
    Ok((canvas, spec.str_at("path").map(PathBuf::from)))
}

/// Parses one series entry: `[legend, {signal: Z or null}]`.
fn read_series(fit: &Value) -> Result<Series, String> {
    let legend = fit.get(0).and_then(Value::as_str);
    let z = fit.get(1).and_then(Value::as_object);
    let (Some(legend), Some(z)) = (legend, z) else {
        return Err("each series is [legend, {signal: Z or null}]".into());
    };
    Ok(Series {
        legend: legend.to_string(),
        z: z.iter().map(|(k, v)| (k.clone(), v.as_f64())).collect(),
    })
}

pub fn run(args: &[String], target: &mut Target) -> Result<(), String> {
    let mut line = CommandLine::new(args, "hep-fig points --help");
    let (input, text) = read_spec(&mut line)?;
    let output = line.output;
    let (canvas, path) = draw_json_with_preset(&text, output.preset)
        .map_err(|e| format!("{}: {e}", input.display()))?;
    let out = match target {
        Target::Files { .. } => output
            .out
            .or(path)
            .ok_or("no --out FILE (and no \"path\" in the spec)")?,
        Target::Memory(_) => PathBuf::new(),
    };
    target.save_as(vec![canvas], &out, output.dpi)
}
