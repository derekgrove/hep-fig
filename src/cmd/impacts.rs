//! `hep-fig impacts`: nuisance impacts and pulls from combineTool's `impacts.json` (or combine-fit's, the same layout).

use std::path::{Path, PathBuf};

use crate::impacts::{self, Sort};
use crate::plots::Experiment;
use crate::render::Canvas;
use crate::styles::{self, Figure, ImpactsOptions, Preset};

use super::{save, split, Output};

pub const HELP: &str = "\
hep-fig impacts <input> [options]: nuisance impacts and pulls

With the default style (`combine`), reproduces CMS Combine's plotImpacts.py (v10.3.1): pages of 30 parameters,
each with its fit (θ̂-θ_I)/σ_I and error bar, its pull as a blue ×, its ±1σ impacts on the POI, and r̂ at the top
right; one multi-page impacts.pdf.

With --style custom, draws grouped nuisance pulls or post-fit scale factors (using lnN values from a datacard),
one figure per nuisance group, written as <group>.pdf.

<input> is one of
  impacts.json            combineTool's `-M Impacts -o impacts.json`, or combine-fit's `combine-fit impacts` output
  DIR                     a directory containing impacts.json
  RUN_DIR                 a run directory containing datacards/*/impacts.json, each written in <out>/<point>/

options:
  --style NAME      combine (default: Combine's plotImpacts.py) or custom (grouped nuisance pulls/scale factors)
  --out PATH        a directory (default: plots), or one file (.pdf, .png, .svg) when one figure is made
  --format EXT      pdf (default), png or svg inside an --out directory (png and svg: one file per page,
                    <name>_page<i>)
  --dpi N           PNG resolution (default 200)

  Combine style:
  --sort KEY        impact (default), constraint or pull
  --per-page N      parameters per page (default 30)
  --poi NAME        the POI to show (default: the file's first)
  --cms-label TEXT  the text after \"CMS\" (default: Internal)
  --experiment EXP  collaboration theme: cms, atlas, lhcb, alice, dune, none
  --preset NAME     visual layout preset: ku (default) or generic (theme-aware)
  --translate FILE  JSON {\"name\": \"label\"} of parameter display names
  --relative        impacts relative to the POI's uncertainty
  --blind           do not print r̂

  custom style:
  --datacard FILE   the datacard whose lnN values turn pulls into scale factors (default: <dir name>.txt next
                    to impacts.json; without one every point is a pull)
  --pulls           every point a pull, no scale factors
  --group NAME      only this group (repeatable)

examples:
  hep-fig impacts impacts.json --out impacts.pdf
  hep-fig impacts impacts.json --style custom --datacard card.txt --out plots
  hep-fig impacts impacts.json --style custom --pulls --group all_impact --format png --out plots
";

type ImpactBatch = (PathBuf, Vec<Figure>);

fn collect_batches(args: &[String]) -> Result<(Vec<ImpactBatch>, Output), String> {
    let (input, output, rest) = split(args, &["--relative", "--blind", "--pulls"])?;
    let input = input.ok_or("missing <input> (see hep-fig impacts --help)")?;
    let style_name = output.style.clone().unwrap_or_else(|| "combine".into());
    let custom = matches!(style_name.to_ascii_lowercase().as_str(), "custom" | "ku");
    let mut o = ImpactsOptions::default();
    let mut datacard: Option<PathBuf> = None;
    for (k, v) in &rest {
        let v = v.clone().unwrap_or_default();
        match k.as_str() {
            "--sort" => {
                o.sort = Sort::parse(&v)
                    .ok_or(format!("--sort: '{v}' is not impact, constraint or pull"))?
            }
            "--per-page" => {
                o.per_page = v
                    .parse()
                    .map_err(|_| "--per-page needs a number".to_string())?
            }
            "--poi" => o.poi = Some(v),
            "--cms-label" | "--status" => o.cms_label = v,
            "--experiment" | "--exp" => {
                let e = Experiment::parse(&v).ok_or_else(|| {
                    format!("unknown --experiment '{v}' (use cms, atlas, lhcb, alice, dune, none)")
                })?;
                o.experiment = Some(e);
            }
            "--translate" => o.translate = read_translate(Path::new(&v))?,
            "--relative" => o.relative = true,
            "--blind" => o.blind = true,
            "--datacard" => datacard = Some(PathBuf::from(v)),
            "--pulls" => o.pulls = true,
            "--group" => o.groups.push(v),
            other => {
                return Err(format!(
                    "unknown option {other} (see hep-fig impacts --help)"
                ))
            }
        }
    }
    o.preset = Preset::resolve(output.preset, o.experiment);
    let mut style = styles::by_name(&style_name)?;
    style.set_experiment(o.experiment);
    style.set_preset(o.preset);
    let files = impacts::resolve(&input)?;
    let mut batches = Vec::with_capacity(files.len());
    for file in files {
        let data = impacts::load(&file)?;
        let mut opts = o.clone();
        if custom {
            // the default datacard: <dir>/<dir name>.txt next to impacts.json
            opts.datacard = datacard.clone().or_else(|| {
                let dir = file.parent()?;
                let card = dir.join(format!("{}.txt", dir.file_name()?.to_str()?));
                card.is_file().then_some(card)
            });
            if opts.datacard.is_none() && !opts.pulls {
                eprintln!(
                    "hep-fig: no datacard for {} (--datacard FILE): every point is a pull",
                    file.display()
                );
            }
        }
        let figures = style.impacts(&data, &opts)?;
        batches.push((file, figures));
    }
    Ok((batches, output))
}

/// Render `hep-fig impacts` arguments directly into in-memory multi-page [`Canvas`]es without writing files.
#[allow(dead_code)]
pub fn collect_canvases(args: &[String]) -> Result<Vec<Canvas>, String> {
    let (batches, _) = collect_batches(args)?;
    Ok(batches
        .into_iter()
        .flat_map(|(_, figs)| figs)
        .flat_map(|f| f.pages)
        .collect())
}

pub fn run(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let (batches, output) = collect_batches(args)?;
    let out = output.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    let multi = batches.len() > 1;
    let mut written = Vec::new();
    for (file, figures) in &batches {
        let target = if multi {
            let mp = file
                .parent()
                .and_then(|d| d.file_name())
                .map(PathBuf::from)
                .unwrap_or_default();
            out.join(mp)
        } else {
            out.clone()
        };
        written.extend(save(
            figures,
            &target,
            &output,
            "pick one with --group",
            quiet,
        )?);
    }
    Ok(written)
}

/// plotImpacts.py `--translate`: a JSON object of display names.
fn read_translate(path: &Path) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let obj = v.as_object().ok_or(format!(
        "{}: expected {{\"name\": \"label\"}}",
        path.display()
    ))?;
    Ok(obj
        .iter()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
        .collect())
}
