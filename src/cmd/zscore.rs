//! `hep-fig zscore`: post-fit z-score (pull) distribution figures from ROOT `TH1` histograms.

use super::{folder_name, is_wanted, say, CommandLine, Stamp, Target};
use crate::zscore::{self, Histogram};

pub const HELP: &str = "\
hep-fig zscore <input> [options]: post-fit z-score (pull) distributions, one figure per TH1 histogram
in a ROOT file, written <histogram>.pdf

Each figure draws the histogram as points with error bars, overlays a Gaussian with the histogram's mean
and standard deviation (scaled to its integral), prints mu and sigma with their errors in the legend, and
shows (data - model)/error per bin in the lower panel.

<input> is one of
  Analysis.root           ROOT file containing top-level TH1F/TH1D/TH1I histograms
  DIR                     a directory containing Analysis.root
  RUN_DIR                 a run directory containing datacards/*/Analysis.root, each written in <out>/<point>/

options:
  --hist NAME       only this histogram (repeatable; * and ? wildcards), e.g. histz
  --experiment EXP  collaboration theme: cms, atlas, lhcb, alice, dune, none
  --status TEXT     experiment status tag (e.g. Preliminary, Internal, \"\")
  --preset NAME     visual layout preset: ku (default) or generic (theme-aware)
  --out PATH        a directory (default: plots), or one file (.pdf, .png, .svg) when one figure is made
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)
  --style NAME      the look (default: ku)
  --list            list the histograms (bins, range, entries, mean, standard deviation) and stop

examples:
  hep-fig zscore Analysis.root --out plots
  hep-fig zscore Analysis.root --hist histz --out histz.pdf
  hep-fig zscore Analysis.root --hist 'histz*' --format png --out zscores
";

pub fn run(args: &[String], target: &mut Target) -> Result<(), String> {
    let mut line = CommandLine::new(args, "hep-fig zscore --help");
    let mut stamp = Stamp::default();
    let (mut only, mut list) = (Vec::new(), false);
    while let Some(option) = line.next_option()? {
        match option {
            "--hist" => only.push(line.value()?),
            "--list" => list = true,
            _ if stamp.take(option, &mut line)? => {}
            _ => return Err(line.unknown()),
        }
    }
    let input = line.input("<input>")?;
    let output = line.output;
    let mut style = stamp.style(&output, "ku")?;
    style.set_exp_label(stamp.text("Preliminary"));
    if list {
        target.check_list()?;
    }
    let files = zscore::resolve(&input)?;
    for file in &files {
        let mut histograms = zscore::load(file)?;
        histograms.retain(|histogram| is_wanted(&only, &histogram.name));
        if histograms.is_empty() {
            return Err(format!(
                "--hist {} matches no histogram of {}; `hep-fig zscore {} --list` shows them",
                only.join(", "),
                file.display(),
                input.display()
            ));
        }
        if list {
            if files.len() > 1 {
                say(format_args!("{}:", file.display()));
            }
            histograms.iter().for_each(describe);
            continue;
        }
        let mut figures = Vec::new();
        for histogram in &histograms {
            figures.extend(style.zscore(histogram)?);
        }
        let mut out = output.path();
        if files.len() > 1 {
            out.push(folder_name(file));
        }
        target.save(figures, &out, &output, "pick one with --hist")?;
    }
    Ok(())
}

fn describe(histogram: &Histogram) {
    say(format_args!(
        "{:<20} {:>3} bins [{}, {}] {:>6} entries  mean {:.3}  std dev {:.3}",
        histogram.name,
        histogram.bins(),
        histogram.xaxis.min,
        histogram.xaxis.max,
        histogram.entries,
        histogram.mean(),
        histogram.std_dev()
    ));
}
