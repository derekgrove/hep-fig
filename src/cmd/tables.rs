//! `hep-fig tables`: styled 2D yield tables with a leading `"Sum"` column, custom labels, and cropped pages.

use std::path::PathBuf;

use crate::cutflow::{self, Mode, SumRow};
use crate::groups::Groups;
use crate::plots::Experiment;
use crate::render::Canvas;
use crate::styles::ku::{yield_tables_with_preset, TableLabels};
use crate::styles::{Figure, Preset};

use super::{resolve_exp_label, save, split, Output};

pub const HELP: &str = "\
hep-fig tables <yields.json> --tables FILE --lumi N [options]: styled 2D yield tables with a leading \"Sum\"
column of all bins merged, custom row/column labels, configurable sum rows with dividers, and cropped pages

inputs:
  yields.json       {bin: {process: {\"nominal\": [raw, yield, error]}}}
  --tables FILE     the tables and their bins: {\"bins\": [{\"name\": table, \"include\": [bins]}]} (YAML or TOML;
                    also --config)
  --labels FILE     JSON with process_labels, bin_labels, risr_upper, group_titles, and sum_rows (each optional)
  --lumi N          fb^-1, printed in the yield table's colour-axis title (e.g. 138, 283)

options:
  --signal PATTERN  wildcard pattern identifying signal processes (repeatable; defaults to generic sig*/signal* rules)
  --sum-row SPEC    insert a bold summary row with horizontal dividers (repeatable); syntax:
                    NAME (sums rows above since prior divider), NAME@AFTER, NAME=PAT1,PAT2, or NAME=PAT1,PAT2@AFTER
  --cms-label TEXT  the text at the top left (default: \"#bf{CMS} Simulation\")
  --experiment EXP  collaboration theme: cms, atlas, lhcb, alice, dune, none
  --status TEXT     experiment status tag (e.g. Simulation, Preliminary, Internal, \"\")
  --preset NAME     visual layout preset: ku (default) or generic (auto-contrast white/black text + theme)
  --palette NAME    colourmap override (viridis, bird, ylgnbu, plasma, ...; append _r to reverse)
  --mode LIST       yield, raw, effective, Zbi, SoverSqrtB, SoB, comma separated (default: yield,raw)
  --out PATH        a directory (default: plots), written as <table>_Cutflow2D_<mode>.<ext>; or one file when
                    exactly one table is made
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)

example:
  hep-fig tables yields.json --tables tables.toml --labels labels.json --lumi 138 --out yield_tables
";

fn collect_figures(args: &[String]) -> Result<(Vec<Figure>, Output), String> {
    let (input, output, rest) = split(args, &[])?;
    let input = input.ok_or("missing <yields.json> (see hep-fig tables --help)")?;
    let (mut tables, mut labels, mut lumi) = (None, TableLabels::default(), None);
    let mut explicit_cms: Option<String> = None;
    let mut experiment: Option<Experiment> = None;
    let mut status: Option<String> = None;
    let mut palette: Option<String> = None;
    let mut modes = vec![Mode::Yield, Mode::Raw];
    let mut signals: Vec<String> = Vec::new();
    let mut sum_rows: Vec<SumRow> = Vec::new();
    for (k, v) in rest {
        let v = v.unwrap_or_default();
        match k.as_str() {
            "--tables" | "--config" => tables = Some(PathBuf::from(v)),
            "--labels" => labels = TableLabels::load(&PathBuf::from(v))?,
            "--lumi" => {
                lumi = Some(
                    v.parse::<f64>()
                        .map_err(|_| format!("--lumi needs a number (fb^-1), got '{v}'"))?,
                )
            }
            "--cms-label" | "--exp-label" => explicit_cms = Some(v),
            "--experiment" | "--exp" => {
                experiment = Some(Experiment::parse(&v).ok_or_else(|| {
                    format!("unknown --experiment '{v}' (use cms, atlas, lhcb, alice, dune, none)")
                })?);
            }
            "--status" => status = Some(v),
            "--palette" => palette = Some(v),
            "--signal" => signals.push(v),
            "--sum-row" => sum_rows.push(SumRow::parse(&v)?),
            "--mode" | "--modes" => {
                modes = v
                    .split(',')
                    .map(|m| {
                        let known = "yield, raw, effective, Zbi, SoverSqrtB, SoB";
                        Mode::parse(m.trim())
                            .ok_or(format!("--mode: unknown table '{m}' (use {known})"))
                    })
                    .collect::<Result<_, _>>()?
            }
            _ => return Err(format!("unknown option {k} (see hep-fig tables --help)")),
        }
    }
    let preset = Preset::resolve(output.preset, experiment);
    let cms = resolve_exp_label(
        explicit_cms.as_deref(),
        experiment,
        status.as_deref(),
        "Simulation",
    )
    .unwrap_or_else(|| "#bf{CMS} Simulation".to_string());
    let tables = Groups::load(&tables.ok_or("missing --tables FILE (see hep-fig tables --help)")?)?;
    let lumi = lumi.ok_or("missing --lumi N (fb^-1; see hep-fig tables --help)")?;
    let yields = cutflow::load_exact(&input)?;
    let figures = yield_tables_with_preset(
        &yields,
        &tables,
        &labels,
        lumi,
        &cms,
        &modes,
        &signals,
        &sum_rows,
        preset,
        experiment,
        palette.as_deref(),
    )?;
    if figures.is_empty() {
        return Err(format!(
            "no table of the --tables file has bins in {}",
            input.display()
        ));
    }
    Ok((figures, output))
}

/// Render `hep-fig tables` arguments directly into in-memory [`Canvas`] pages without writing files.
#[allow(dead_code)]
pub fn collect_canvases(args: &[String]) -> Result<Vec<Canvas>, String> {
    let (figures, _) = collect_figures(args)?;
    Ok(figures.into_iter().flat_map(|f| f.pages).collect())
}

pub fn run(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let (figures, output) = collect_figures(args)?;
    let out = output.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    save(
        &figures,
        &out,
        &output,
        "pick one table and one --mode",
        quiet,
    )
}
