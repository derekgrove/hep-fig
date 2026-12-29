//! `hep-fig limits`: 2D mass-plane exclusion limits (`can_MC` and `can_dM`).

use super::{CommandLine, Stamp, Target};
use crate::limits;
use crate::plots::RasterMode;
use crate::styles::{LimitsOptions, Preset};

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

pub fn run(args: &[String], target: &mut Target) -> Result<(), String> {
    let mut line = CommandLine::new(args, "hep-fig limits --help");
    let mut options = LimitsOptions::default();
    let mut stamp = Stamp::default();
    while let Some(option) = line.next_option()? {
        match option {
            "--xsec" => options.xsec = Some(line.path()?),
            "--x-title" => options.x_title = Some(line.value()?),
            "--y-title" => options.y_title = Some(line.value()?),
            "--dm-title" => options.dm_title = Some(line.value()?),
            "--z-title" => options.z_title = Some(line.value()?),
            "--lumi-label" => options.lumi_label = Some(line.value()?),
            "--palette" => options.palette = Some(line.value()?),
            "--n-levels" => {
                let value = line.value()?;
                let levels: usize = value
                    .parse()
                    .map_err(|_| format!("--n-levels expects an integer, got '{value}'"))?;
                options.n_levels = Some(levels.clamp(2, 255));
            }
            "--rasterize" => {
                let value = line.value()?;
                options.rasterize = RasterMode::parse_str(&value).ok_or_else(|| {
                    format!("unknown --rasterize '{value}' (use auto, true, or false)")
                })?;
            }
            _ if stamp.take(option, &mut line)? => {}
            _ => return Err(line.unknown()),
        }
    }
    let input = line.input("<input>")?;
    let output = line.output;
    options.experiment = stamp.experiment;
    options.preset = Preset::resolve(output.preset, stamp.experiment);
    options.cms_label = stamp.text("Preliminary");
    let style = stamp.style(&output, "ku")?;
    let limits = limits::load(&limits::resolve(&input)?)?;
    let figures = style.limits_with(&limits, &options)?;
    let hint = "use a directory (limits produces two canvases)";
    target.save(figures, &output.path(), &output, hint)
}
