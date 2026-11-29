//! `hep-fig zscore`: the post-fit z-score distributions of CascadesCombine's `Analysis.root`.

use std::path::PathBuf;

use hep_fig::styles;

use super::{save, split};
use crate::say_line;

pub const HELP: &str = "\
hep-fig zscore <input> [options]: post-fit z-score distributions, as CascadesCombine's macro/PlotZscore.C draws
them: one figure per histogram of Analysis.root (Zscore.x's output), written <histogram>.pdf

Each figure: the histogram as points with error bars, the Gaussian with the histogram's mean and standard deviation
(scaled to its integral), mu and sigma with their errors in the legend, and below, (data - model)/error per bin.

<input> is one of
  Analysis.root           Zscore.x's output
  DIR                     a directory with Analysis.root (e.g. a CascadesCombine datacards/<mass point>/ directory)
  RUN_DIR                 a CascadesCombine run directory: every datacards/*/Analysis.root, each in <out>/<mass point>/

options:
  --hist NAME       only this histogram (repeatable; * and ? wildcards), e.g. histz
  --out PATH        a directory (default: plots), or one file (.pdf, .png, .svg) when one figure is made
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)
  --style NAME      the look (default: ku)
  --list            list the histograms (bins, range, entries, mean, standard deviation) and stop

examples:
  hep-fig zscore run_dir/datacards/SMS_TChiWZ_Run2_SMS_50000_45000/Analysis.root --out plots
  hep-fig zscore run_dir/datacards/SMS_TChiWZ_Run2_SMS_50000_45000 --hist histz --out histz.pdf
  hep-fig zscore Analysis.root --hist 'mhistz*' --format png --out zscores
";

pub fn run(args: &[String]) -> Result<(), String> {
    let (input, output, rest) = split(args, &["--list"])?;
    let input = input.ok_or("missing <input> (see hep-fig zscore --help)")?;
    let mut only: Vec<String> = Vec::new();
    let mut list = false;
    for (k, v) in &rest {
        match k.as_str() {
            "--hist" => only.push(v.clone().unwrap_or_default()),
            "--list" => list = true,
            other => return Err(format!("unknown option {other} (see hep-fig zscore --help)")),
        }
    }
    let style = styles::by_name(output.style.as_deref().unwrap_or("ku"))?;
    let files = hep_fig::zscore::resolve(&input)?;
    let out = output.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    for file in &files {
        let hists: Vec<_> = hep_fig::zscore::load(file)?
            .into_iter()
            .filter(|h| only.is_empty() || only.iter().any(|w| hep_fig::groups::wildcard(w, &h.name)))
            .collect();
        if hists.is_empty() {
            return Err(format!("--hist {} matches no histogram of {}; `hep-fig zscore {} --list` shows them", only.join(", "), file.display(), input.display()));
        }
        if list {
            if files.len() > 1 {
                say_line!("{}:", file.display());
            }
            for h in &hists {
                say_line!(
                    "{:<20} {:>3} bins [{}, {}] {:>6} entries  mean {:.3}  std dev {:.3}",
                    h.name,
                    h.bins(),
                    h.xaxis.min,
                    h.xaxis.max,
                    h.entries,
                    h.mean(),
                    h.std_dev()
                );
            }
            continue;
        }
        let mut figures = Vec::new();
        for h in &hists {
            figures.extend(style.zscore(h)?);
        }
        let target = if files.len() > 1 {
            out.join(file.parent().and_then(|d| d.file_name()).map(PathBuf::from).unwrap_or_default())
        } else {
            out.clone()
        };
        save(&figures, &target, &output, "pick one with --hist")?;
    }
    Ok(())
}
