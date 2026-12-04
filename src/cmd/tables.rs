//! `hep-fig tables`: styled 2D yield tables with a leading `"Sum"` column, custom labels, and cropped pages.

use std::path::PathBuf;

use crate::cutflow::{self, Mode, SumRow};
use crate::groups::Groups;
use crate::styles::ku::{yield_tables_with_options, TableLabels};

use super::{save, split};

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
  --mode LIST       yield, raw, effective, Zbi, SoverSqrtB, SoB, comma separated (default: yield,raw)
  --out PATH        a directory (default: plots), written as <table>_Cutflow2D_<mode>.<ext>; or one file when
                    exactly one table is made
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)

example:
  hep-fig tables yields.json --tables tables.toml --labels labels.json --lumi 138 --out yield_tables
";

pub fn run(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let (input, output, rest) = split(args, &[])?;
    let input = input.ok_or("missing <yields.json> (see hep-fig tables --help)")?;
    let (mut tables, mut labels, mut lumi) = (None, TableLabels::default(), None);
    let mut cms = "#bf{CMS} Simulation".to_string();
    let mut explicit_cms = false;
    let mut experiment: Option<crate::plots::Experiment> = None;
    let mut status: Option<String> = None;
    let mut modes = vec![Mode::Yield, Mode::Raw];
    let mut signals: Vec<String> = Vec::new();
    let mut sum_rows: Vec<SumRow> = Vec::new();
    for (k, v) in rest {
        let v = v.unwrap_or_default();
        match k.as_str() {
            "--tables" | "--config" => tables = Some(PathBuf::from(v)),
            "--labels" => labels = TableLabels::load(&PathBuf::from(v))?,
            "--lumi" => lumi = Some(v.parse::<f64>().map_err(|_| format!("--lumi needs a number (fb^-1), got '{v}'"))?),
            "--cms-label" | "--exp-label" => {
                cms = v;
                explicit_cms = true;
            }
            "--experiment" | "--exp" => {
                experiment = Some(crate::plots::Experiment::parse(&v).ok_or_else(|| {
                    format!("unknown --experiment '{v}' (use cms, atlas, lhcb, alice, dune, none)")
                })?);
            }
            "--status" => status = Some(v),
            "--signal" => signals.push(v),
            "--sum-row" => sum_rows.push(SumRow::parse(&v)?),
            "--mode" | "--modes" => {
                modes = v
                    .split(',')
                    .map(|m| {
                        let known = "yield, raw, effective, Zbi, SoverSqrtB, SoB";
                        Mode::parse(m.trim()).ok_or(format!("--mode: unknown table '{m}' (use {known})"))
                    })
                    .collect::<Result<_, _>>()?
            }
            _ => return Err(format!("unknown option {k} (see hep-fig tables --help)")),
        }
    }
    if !explicit_cms && (experiment.is_some() || status.is_some()) {
        let e = experiment.unwrap_or(crate::plots::Experiment::Cms);
        cms = e.format_stamp(status.as_deref().unwrap_or("Simulation"));
    }
    let tables = Groups::load(&tables.ok_or("missing --tables FILE (see hep-fig tables --help)")?)?;
    let lumi = lumi.ok_or("missing --lumi N (fb^-1; see hep-fig tables --help)")?;
    let yields = cutflow::load_exact(&input)?;
    let figures = yield_tables_with_options(&yields, &tables, &labels, lumi, &cms, &modes, &signals, &sum_rows)?;
    if figures.is_empty() {
        return Err(format!("no table of the --tables file has bins in {}", input.display()));
    }
    let out = output.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    save(&figures, &out, &output, "pick one table and one --mode", quiet)
}
