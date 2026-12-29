//! `hep-fig tables`: styled 2D yield tables with a leading `"Sum"` column, custom labels, and cropped pages.

use super::{CommandLine, Stamp, Target};
use crate::cutflow::{self, Mode, SumRow};
use crate::groups::Groups;
use crate::styles::ku::{yield_tables_with_preset, TableLabels};
use crate::styles::Preset;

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

pub fn run(args: &[String], target: &mut Target) -> Result<(), String> {
    let mut line = CommandLine::new(args, "hep-fig tables --help");
    let (mut tables, mut labels, mut lumi) = (None, TableLabels::default(), None);
    let mut stamp = Stamp::default();
    let mut palette = None;
    let mut modes = vec![Mode::Yield, Mode::Raw];
    let (mut signals, mut sum_rows) = (Vec::new(), Vec::new());
    while let Some(option) = line.next_option()? {
        match option {
            "--tables" | "--config" => tables = Some(line.path()?),
            "--labels" => labels = TableLabels::load(&line.path()?)?,
            "--lumi" => lumi = Some(line.lumi()?),
            "--palette" => palette = Some(line.value()?),
            "--signal" => signals.push(line.value()?),
            "--sum-row" => sum_rows.push(SumRow::parse(&line.value()?)?),
            "--mode" | "--modes" => modes = line.modes()?,
            _ if stamp.take(option, &mut line)? => {}
            _ => return Err(line.unknown()),
        }
    }
    let input = line.input("<yields.json>")?;
    let output = line.output;
    let tables = tables.ok_or("missing --tables FILE (see hep-fig tables --help)")?;
    let tables = Groups::load(&tables)?;
    let lumi = lumi.ok_or("missing --lumi N (fb^-1; see hep-fig tables --help)")?;
    let yields = cutflow::load_exact(&input)?;
    let default_stamp = || "#bf{CMS} Simulation".to_string();
    let figures = yield_tables_with_preset(
        &yields,
        &tables,
        &labels,
        lumi,
        &stamp.text("Simulation").unwrap_or_else(default_stamp),
        &modes,
        &signals,
        &sum_rows,
        Preset::resolve(output.preset, stamp.experiment),
        stamp.experiment,
        palette.as_deref(),
    )?;
    if figures.is_empty() {
        return Err(format!(
            "no table of the --tables file has bins in {}",
            input.display()
        ));
    }
    let hint = "pick one table and one --mode";
    target.save(figures, &output.path(), &output, hint)
}
