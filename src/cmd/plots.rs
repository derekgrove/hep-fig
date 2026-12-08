//! CLI runners for the standardized JSON-driven plot catalogue (`brazil`, `nll`, `matrix`,
//! `overlay`, `forest`, `gof`, `eff`, `roc`, `massfit`, `spectrum`, `hist2d`) and the
//! machine-readable `schema` subcommand.

use std::path::PathBuf;

use crate::plots::{
    self, brazil, eff, forest, gof, hist, hist2d, massfit, matrix, nll, overlay, roc, spectrum,
    theme,
};
use crate::render::Canvas;
use crate::styles::Figure;

use super::{save, say_line, split};

pub const PLOT_NAMES: &[&str] = &[
    "brazil",
    "nll",
    "matrix",
    "overlay",
    "forest",
    "gof",
    "eff",
    "roc",
    "massfit",
    "spectrum",
    "hist",
    "hist1d",
    "hist2d",
    "figure",
    "dist1d",
    "plane2d",
    "curve1d",
    "table2d",
    "summary1d",
];

pub const HELP_SCHEMA: &str = "\
hep-fig schema [figure]: print machine-readable JSON input schema and CLI syntax

usage:
  hep-fig schema            list every supported figure name
  hep-fig schema <figure>   print the JSON schema / example for <figure>
  hep-fig schema --all      print schemas for all figures

Designed for both users and LLMs assembling hep-fig inputs programmatically.
";

pub fn help_for(kind: &str) -> String {
    let summary = match kind {
        "brazil" => "1D Brazil-band 95% CL upper-limit plot (±1σ/±2σ bands, expected, observed, theory)",
        "nll" => "1D profile likelihood / NLL scan (-2 Δ ln L vs POI with 68% and 95% CL lines)",
        "matrix" => "2D correlation, covariance, or migration matrix heatmap with colour bar",
        "overlay" => "1D continuous-axis histogram overlay & systematic shape comparison with ratio pad",
        "forest" => "horizontal measurement summary / forest plot with inner stat and outer total bars",
        "gof" => "goodness-of-fit toy distribution with shaded tail, observed arrow, and p-value",
        "eff" => "efficiency / trigger turn-on curves with exact Clopper-Pearson intervals and ratio pad",
        "roc" => "ROC / classifier performance curves with automatic AUC and working-point markers",
        "massfit" => "invariant-mass / observable fit with component PDFs and lower pull panel",
        "spectrum" => "data spectrum / nuclear modification factor R_AA with stat bars, syst boxes, and theory bands",
        "hist" | "hist1d" => {
            "generic 1D histogram (pre-binned or raw samples, step/fill/hatch/bar/points/stacked, log-x/log-y, grids)"
        }
        "hist2d" => {
            "generic 2D histogram / density / Dalitz heatmap (pre-binned or raw x/y, log-x/log-y/log-z, palettes, grids, contours)"
        }
        "figure" => {
            "declarative multi-panel / sidebar / inset scene figure supporting 15 z-ordered HEP layer types"
        }
        "dist1d" => {
            "1D binned distribution, stacked Data/MC, multi-region SR summary, or systematic breakdown with 0..2 lower pads"
        }
        "plane2d" => {
            "2D parameter plane, exclusion contours, heatmaps, Delaunay maps, forbidden wedges, insets, and multi-experiment sidebars"
        }
        "curve1d" => {
            "1D continuous curves, vertical & transposed horizontal Brazil limits, Clopper-Pearson efficiencies, ROCs, NLLs, and spectra"
        }
        "table2d" => {
            "2D categorical correlation/covariance/migration matrix or yield/cutflow table with auto-contrast values and block dividers"
        }
        "summary1d" => {
            "1D categorical horizontal (forest/impacts) or vertical (significance/points/pulls) multi-series parameter summary"
        }
        _ => "standard JSON-driven publication plot",
    };
    let schema_key = if kind == "hist1d" { "hist" } else { kind };
    let schema = plots::schema(schema_key).unwrap_or("");
    format!(
        "hep-fig {kind} <spec.json> [options]: {summary}\n\n\
options:\n\
  --experiment EXP  override experiment theme: cms, atlas, lhcb, alice, dune, none\n\
  --status TEXT     override experiment status tag (e.g. Preliminary, Internal, Simulation, \"\")\n\
  --out PATH        output file (.pdf, .png, .svg) or directory (default: plots/{kind}.pdf)\n\
  --format EXT      pdf (default), png or svg inside an --out directory\n\
  --dpi N           PNG resolution (default 200)\n\
  -h, --help        this help\n\n\
JSON specification (`hep-fig schema {kind}`):\n\
{schema}\n"
    )
}

/// Render any of the 12 standard JSON-driven plots directly from a JSON string.
pub fn draw_json(kind: &str, text: &str) -> Result<Canvas, String> {
    match kind {
        "brazil" => brazil::draw(&brazil::BrazilSpec::from_json(text)?),
        "nll" => nll::draw(&nll::NllSpec::from_json(text)?),
        "matrix" => matrix::draw(&matrix::MatrixSpec::from_json(text)?),
        "overlay" => overlay::draw(&overlay::OverlaySpec::from_json(text)?),
        "forest" => forest::draw(&forest::ForestSpec::from_json(text)?),
        "gof" => gof::draw(&gof::GofSpec::from_json(text)?),
        "eff" => eff::draw(&eff::EffSpec::from_json(text)?),
        "roc" => roc::draw(&roc::RocSpec::from_json(text)?),
        "massfit" => massfit::draw(&massfit::MassFitSpec::from_json(text)?),
        "spectrum" => spectrum::draw(&spectrum::SpectrumSpec::from_json(text)?),
        "hist" | "hist1d" => hist::draw(&hist::HistSpec::from_json(text)?),
        "hist2d" => hist2d::draw(&hist2d::Hist2dSpec::from_json(text)?),
        "figure" => crate::scene::draw_json(text),
        "dist1d" | "plane2d" | "curve1d" | "table2d" | "summary1d" => {
            crate::scene::archetypes::draw_json(kind, text)
        }
        _ => Err(format!("unknown plot '{kind}'")),
    }
}

pub fn run(kind: &str, args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let (input, o, rest) = split(args, &[])?;
    let mut experiment: Option<String> = None;
    let mut status: Option<String> = None;
    for (k, v) in rest {
        match k.as_str() {
            "--experiment" | "--exp" => experiment = v,
            "--status" => status = v,
            other => {
                return Err(format!(
                    "unknown option {other} (see `hep-fig {kind} --help`)"
                ))
            }
        }
    }
    let path = input.ok_or_else(|| format!("missing <spec.json> (see `hep-fig {kind} --help`)"))?;
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = theme::apply_json_overrides(&raw, experiment.as_deref(), status.as_deref())?;
    let canvas = draw_json(kind, &text).map_err(|e| format!("{}: {e}", path.display()))?;
    let out = o.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    let fig = Figure {
        name: PathBuf::from(kind),
        pages: vec![canvas],
    };
    save(&[fig], &out, &o, "give a directory", quiet)
}

pub fn run_schema(args: &[String]) -> Result<(), String> {
    match args {
        [] => {
            for &name in plots::SCHEMA_NAMES {
                say_line!("{name}");
            }
            Ok(())
        }
        [flag] if flag == "--all" || flag == "all" => {
            for (i, &name) in plots::SCHEMA_NAMES.iter().enumerate() {
                if i > 0 {
                    say_line!("");
                }
                say_line!("# {name}");
                if let Some(s) = plots::schema(name) {
                    say_line!("{s}");
                }
            }
            Ok(())
        }
        [name] => {
            let s = plots::schema(name).ok_or_else(|| {
                format!(
                    "unknown figure '{name}'; available figures: {}",
                    plots::SCHEMA_NAMES.join(", ")
                )
            })?;
            say_line!("{s}");
            Ok(())
        }
        _ => Err("usage: hep-fig schema [figure | --all]".into()),
    }
}
