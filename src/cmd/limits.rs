//! `hep-fig limits`: the limit planes of CascadesCombine's PlotLimitJSON.C.

use std::path::PathBuf;

use hep_fig::styles;

use super::{save, split};

pub const HELP: &str = "\
hep-fig limits <input> [options]: expected limits over the mass plane, as CascadesCombine's macro/PlotLimitJSON.C
draws them for TChiWZ (launchCollectLimits.sh): <name>_can_MC (LSP mass against parent mass, with the histogram
title) and <name>_can_dM (mass splitting against parent mass), the cross-section limit as a colour map (kViridis,
log scale) with the expected and ±1σ contours

<input> is one of
  datacards_Limits.json   CollectLimits' JSON ({\"<MP*10000+MC>.0\": {\"exp0\": r, \"exp+1\": r, ...}})
  limits.json             combine-fit's `combine-fit limits --json` (keyed by signal name, e.g. SMS_TChiWZ_SMS_30000_29000)
  RUN_DIR                 a CascadesCombine run directory (uses its datacards_Limits.json)

options:
  --out PATH        a directory (default: plots), written as <name>_can_MC.<ext> and <name>_can_dM.<ext>
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)
  --style NAME      the look (default: ku)

examples:
  hep-fig limits run_dir/datacards_Limits.json --out plots
  hep-fig limits combine_fit_out/limits.json --format png --out plots
";

pub fn run(args: &[String]) -> Result<(), String> {
    let (input, output, rest) = split(args, &[])?;
    if let Some((k, _)) = rest.first() {
        return Err(format!("unknown option {k} (see hep-fig limits --help)"));
    }
    let input = input.ok_or("missing <input> (see hep-fig limits --help)")?;
    let style = styles::by_name(output.style.as_deref().unwrap_or("ku"))?;
    let path = hep_fig::limits::resolve(&input)?;
    let limits = hep_fig::limits::load(&path)?;
    let figures = style.limits(&limits)?;
    let out = output.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    save(&figures, &out, &output, "use a directory (the macro makes two canvases)")?;
    Ok(())
}
