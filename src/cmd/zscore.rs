//! `hep-fig zscore`: post-fit z-score (pull) distribution figures from ROOT `TH1` histograms.

use std::path::PathBuf;

use crate::plots::Experiment;
use crate::render::Canvas;
use crate::styles::{self, Figure, Preset};

use super::{resolve_exp_label, save, say_line, split, Output};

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

struct Parsed {
    input: PathBuf,
    output: Output,
    only: Vec<String>,
    list: bool,
    style: Box<dyn styles::Style>,
}

fn parse_args(args: &[String]) -> Result<Parsed, String> {
    let (input, output, rest) = split(args, &["--list"])?;
    let input = input.ok_or("missing <input> (see hep-fig zscore --help)")?;
    let mut only: Vec<String> = Vec::new();
    let mut list = false;
    let mut exp_label: Option<String> = None;
    let mut experiment: Option<Experiment> = None;
    let mut status: Option<String> = None;
    for (k, v) in &rest {
        let val = v.clone().unwrap_or_default();
        match k.as_str() {
            "--hist" => only.push(val),
            "--list" => list = true,
            "--exp-label" | "--cms-label" => exp_label = Some(val),
            "--experiment" | "--exp" => {
                experiment = Some(Experiment::parse(&val).ok_or_else(|| {
                    format!(
                        "unknown --experiment '{val}' (use cms, atlas, lhcb, alice, dune, none)"
                    )
                })?);
            }
            "--status" => status = Some(val),
            other => {
                return Err(format!(
                    "unknown option {other} (see hep-fig zscore --help)"
                ))
            }
        }
    }
    let mut style = styles::by_name(output.style.as_deref().unwrap_or("ku"))?;
    style.set_experiment(experiment);
    style.set_preset(Preset::resolve(output.preset, experiment));
    if let Some(lbl) = resolve_exp_label(
        exp_label.as_deref(),
        experiment,
        status.as_deref(),
        "Preliminary",
    ) {
        style.set_exp_label(Some(lbl));
    }
    Ok(Parsed {
        input,
        output,
        only,
        list,
        style,
    })
}

/// Render `hep-fig zscore` arguments directly into in-memory [`Canvas`] pages without writing files.
#[allow(dead_code)]
pub fn collect_canvases(args: &[String]) -> Result<Vec<Canvas>, String> {
    let p = parse_args(args)?;
    if p.list {
        return Err("--list is a CLI inspection flag and does not render figures".into());
    }
    let files = crate::zscore::resolve(&p.input)?;
    let mut pages = Vec::new();
    for file in &files {
        let hists: Vec<_> = crate::zscore::load(file)?
            .into_iter()
            .filter(|h| {
                p.only.is_empty() || p.only.iter().any(|w| crate::groups::wildcard(w, &h.name))
            })
            .collect();
        if hists.is_empty() {
            return Err(format!(
                "--hist {} matches no histogram of {}; `hep-fig zscore {} --list` shows them",
                p.only.join(", "),
                file.display(),
                p.input.display()
            ));
        }
        for h in &hists {
            for fig in p.style.zscore(h)? {
                pages.extend(fig.pages);
            }
        }
    }
    Ok(pages)
}

pub fn run(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let p = parse_args(args)?;
    let files = crate::zscore::resolve(&p.input)?;
    let out = p
        .output
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from("plots"));
    let mut written = Vec::new();
    for file in &files {
        let hists: Vec<_> = crate::zscore::load(file)?
            .into_iter()
            .filter(|h| {
                p.only.is_empty() || p.only.iter().any(|w| crate::groups::wildcard(w, &h.name))
            })
            .collect();
        if hists.is_empty() {
            return Err(format!(
                "--hist {} matches no histogram of {}; `hep-fig zscore {} --list` shows them",
                p.only.join(", "),
                file.display(),
                p.input.display()
            ));
        }
        if p.list {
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
        let mut figures: Vec<Figure> = Vec::new();
        for h in &hists {
            figures.extend(p.style.zscore(h)?);
        }
        let target = if files.len() > 1 {
            out.join(
                file.parent()
                    .and_then(|d| d.file_name())
                    .map(PathBuf::from)
                    .unwrap_or_default(),
            )
        } else {
            out.clone()
        };
        written.extend(save(
            &figures,
            &target,
            &p.output,
            "pick one with --hist",
            quiet,
        )?);
    }
    Ok(written)
}
