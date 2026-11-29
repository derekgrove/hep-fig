//! `hep-fig tables`: cascades_yields' yield tables (plot_yields.py `--style derek --sum-col`).

use std::path::PathBuf;

use hep_fig::cutflow::{self, Mode};
use hep_fig::groups::Groups;
use hep_fig::styles::ku::{yield_tables, TableLabels};

use super::{save, split};

pub const HELP: &str = "\
hep-fig tables <yields.json> --tables FILE --lumi N [options]: the yield tables cascades_yields draws for every
region (tools/analysis.py yield_tables), as `plot_yields.py --style derek --sum-col --no-root` draws them: per
table a first column \"Sum\" of all its bins, column labels, R_ISR brackets and a title from the labels file

inputs:
  yields.json       {bin: {process: {\"nominal\": [raw, yield, error]}}}; signals have SMS or Cascades in their names
  --tables FILE     the tables and their bins: {\"bins\": [{\"name\": table, \"include\": [bins]}]} (JSON or YAML, an
                    FDpattern file; also --config)
  --labels FILE     JSON with process_labels, bin_labels, risr_upper and group_titles (each optional)
  --lumi N          fb^-1, printed in the yield table's colour-axis title (e.g. 137.93, 283.10)

options:
  --cms-label TEXT  the text at the top left (default: \"#bf{CMS} Simulation\")
  --mode LIST       yield, raw, effective, Zbi, SoverSqrtB, SoB, comma separated (default: yield,raw)
  --out PATH        a directory (default: plots), written as <table>_Cutflow2D_<mode>.<ext>; or one file when
                    exactly one table is made
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)

example:
  hep-fig tables yields.json --tables tables.yaml --labels labels.json --lumi 137.93 --out yield_tables
";

pub fn run(args: &[String]) -> Result<(), String> {
    let (input, output, rest) = split(args, &[])?;
    let input = input.ok_or("missing <yields.json> (see hep-fig tables --help)")?;
    let (mut tables, mut labels, mut lumi) = (None, TableLabels::default(), None);
    let mut cms = "#bf{CMS} Simulation".to_string();
    let mut modes = vec![Mode::Yield, Mode::Raw];
    for (k, v) in rest {
        let v = v.unwrap_or_default();
        match k.as_str() {
            "--tables" | "--config" => tables = Some(PathBuf::from(v)),
            "--labels" => labels = TableLabels::load(&PathBuf::from(v))?,
            "--lumi" => lumi = Some(v.parse::<f64>().map_err(|_| format!("--lumi needs a number (fb^-1), got '{v}'"))?),
            "--cms-label" => cms = v,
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
    let tables = Groups::load(&tables.ok_or("missing --tables FILE (see hep-fig tables --help)")?)?;
    let lumi = lumi.ok_or("missing --lumi N (fb^-1; see hep-fig tables --help)")?;
    let yields = cutflow::load_exact(&input)?;
    let figures = yield_tables(&yields, &tables, &labels, lumi, &cms, &modes)?;
    if figures.is_empty() {
        return Err(format!("no table of the --tables file has bins in {}", input.display()));
    }
    let out = output.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    save(&figures, &out, &output, "pick one table and one --mode")?;
    Ok(())
}
