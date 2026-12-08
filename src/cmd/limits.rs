//! `hep-fig limits`: 2D mass-plane exclusion limits (`can_MC` and `can_dM`).

use std::path::PathBuf;

use crate::plots::Experiment;
use crate::render::Canvas;
use crate::styles::{self, Figure, LimitsOptions, Preset};

use super::{resolve_exp_label, save, split, Output};

pub const HELP: &str = "\
hep-fig limits <input> [options]: 95% CL upper limits over a 2D mass plane

Produces two canvases: <name>_can_MC (m2 vs m1) and <name>_can_dM (delta-m vs m1), drawing the
upper limit as a log-scale kViridis colour map with smooth observed (when present), expected, and ±1σ exclusion contours.
With --xsec FILE, signal-strength limits r are scaled to cross-section limits (r * sigma); without
--xsec, r is plotted directly.

<input> is one of
  datacards_Limits.json   CollectLimits JSON ({\"<M1*10000+M2>.0\": {\"exp0\": r, \"exp+1\": r, ...}})
  limits.json             combine-fit's `combine-fit limits --json` (keyed by signal name, e.g. sig_300_250)
  RUN_DIR                 a run directory containing datacards_Limits.json

options:
  --xsec FILE         cross-section table (CSV/TSV/JSON/TOML: mass -> xsec in fb) to scale r
  --x-title TEXT      x-axis title (default: \"m_{1} [GeV]\")
  --y-title TEXT      y-axis title on the mass-mass plane (default: \"m_{2} [GeV]\")
  --dm-title TEXT     y-axis title on the mass-splitting plane (default: \"#Delta m [GeV]\")
  --z-title TEXT      colour-axis title (default: \"95% CL upper limit on r\", or cross-section UL with --xsec)
  --cms-label TEXT    top-left experiment label (default: \"#bf{CMS} #it{Preliminary}\")
  --experiment EXP    collaboration theme: cms, atlas, lhcb, alice, dune, none
  --status TEXT       experiment status tag (e.g. Preliminary, Internal, \"\")
  --preset NAME       visual layout preset: ku (default) or generic (theme-aware)
  --lumi-label TEXT   optional top-right luminosity/energy label (e.g. \"138 fb^{-1} (13 TeV)\")
  --palette NAME      colourmap (viridis, bird, plasma, inferno, magma, cividis, turbo, ylgnbu, ...; append _r to reverse)
  --n-levels N        discrete colour levels (default: 20)
  --rasterize MODE    auto (default: rasterize when > 2500 cells) | true | false
  --out PATH          a directory (default: plots), written as <name>_can_MC.<ext> and <name>_can_dM.<ext>
  --format EXT        pdf (default), png or svg inside an --out directory
  --dpi N             PNG resolution (default 200)
  --style NAME        the look (default: ku)

examples:
  hep-fig limits limits.json --out plots
  hep-fig limits limits.json --xsec xsec.csv --lumi-label \"138 fb^{-1} (13 TeV)\" --format png --out plots
";

fn collect_figures(args: &[String]) -> Result<(Vec<Figure>, Output), String> {
    let (input, output, rest) = split(args, &[])?;
    let mut opts = LimitsOptions::default();
    let mut experiment: Option<Experiment> = None;
    let mut status: Option<String> = None;
    for (k, v) in rest {
        let v = v.unwrap_or_default();
        match k.as_str() {
            "--xsec" => opts.xsec = Some(PathBuf::from(v)),
            "--x-title" => opts.x_title = Some(v),
            "--y-title" => opts.y_title = Some(v),
            "--dm-title" => opts.dm_title = Some(v),
            "--z-title" => opts.z_title = Some(v),
            "--cms-label" | "--exp-label" => opts.cms_label = Some(v),
            "--experiment" | "--exp" => {
                experiment = Some(Experiment::parse(&v).ok_or_else(|| {
                    format!("unknown --experiment '{v}' (use cms, atlas, lhcb, alice, dune, none)")
                })?);
            }
            "--status" => status = Some(v),
            "--lumi-label" => opts.lumi_label = Some(v),
            "--palette" => opts.palette = Some(v),
            "--n-levels" => {
                let n = v
                    .parse::<usize>()
                    .map_err(|_| format!("--n-levels expects an integer, got '{v}'"))?;
                opts.n_levels = Some(n.clamp(2, 255));
            }
            "--rasterize" => {
                opts.rasterize = crate::plots::RasterMode::parse_str(&v).ok_or_else(|| {
                    format!("unknown --rasterize '{v}' (use auto, true, or false)")
                })?;
            }
            other => {
                return Err(format!(
                    "unknown option {other} (see hep-fig limits --help)"
                ))
            }
        }
    }
    let preset = Preset::resolve(output.preset, experiment);
    opts.experiment = experiment;
    opts.preset = preset;
    if opts.cms_label.is_none() {
        opts.cms_label = resolve_exp_label(None, experiment, status.as_deref(), "Preliminary");
    }
    let input = input.ok_or("missing <input> (see hep-fig limits --help)")?;
    let mut style = styles::by_name(output.style.as_deref().unwrap_or("ku"))?;
    style.set_experiment(experiment);
    style.set_preset(preset);
    let path = crate::limits::resolve(&input)?;
    let limits = crate::limits::load(&path)?;
    let figures = style.limits_with(&limits, &opts)?;
    Ok((figures, output))
}

/// Render `hep-fig limits` arguments directly into in-memory [`Canvas`] pages without writing files.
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
        "use a directory (limits produces two canvases)",
        quiet,
    )
}
