//! `hep-fig impacts`: nuisance impacts and pulls from combineTool's `impacts.json` (or combine-fit's, the same layout).

use std::path::{Path, PathBuf};

use super::{folder_name, CommandLine, Stamp, Target};
use crate::impacts::{self, Sort};
use crate::styles::{ImpactsOptions, Preset};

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

pub fn run(args: &[String], target: &mut Target) -> Result<(), String> {
    let mut line = CommandLine::new(args, "hep-fig impacts --help");
    let mut options = ImpactsOptions::default();
    let mut stamp = Stamp::default();
    while let Some(option) = line.next_option()? {
        match option {
            "--sort" => {
                let value = line.value()?;
                options.sort = Sort::parse(&value).ok_or_else(|| {
                    format!("--sort: '{value}' is not impact, constraint or pull")
                })?;
            }
            "--per-page" => {
                let number = line.value()?.parse();
                options.per_page = number.map_err(|_| "--per-page needs a number")?;
            }
            "--poi" => options.poi = Some(line.value()?),
            "--cms-label" | "--status" => options.cms_label = line.value()?,
            "--experiment" | "--exp" => stamp.experiment = Some(line.experiment()?),
            "--translate" => options.translate = read_translate(&line.path()?)?,
            "--relative" => options.relative = true,
            "--blind" => options.blind = true,
            "--datacard" => options.datacard = Some(line.path()?),
            "--pulls" => options.pulls = true,
            "--group" => options.groups.push(line.value()?),
            _ => return Err(line.unknown()),
        }
    }
    let input = line.input("<input>")?;
    let output = line.output;
    options.experiment = stamp.experiment;
    options.preset = Preset::resolve(output.preset, stamp.experiment);
    let style = stamp.style(&output, "combine")?;
    let style_name = output.style.as_deref().unwrap_or_default();
    let is_custom = ["custom", "ku"].contains(&style_name.to_ascii_lowercase().as_str());

    let files = impacts::resolve(&input)?;
    let mut drawn = Vec::with_capacity(files.len());
    for file in &files {
        let data = impacts::load(file)?;
        let mut options = options.clone();
        if !is_custom {
            options.datacard = None;
        } else if options.datacard.is_none() {
            options.datacard = datacard_beside(file);
            if options.datacard.is_none() && !options.pulls {
                eprintln!(
                    "hep-fig: no datacard for {} (--datacard FILE): every point is a pull",
                    file.display()
                );
            }
        }
        drawn.push(style.impacts(&data, &options)?);
    }
    for (file, figures) in files.iter().zip(drawn) {
        let mut out = output.path();
        if files.len() > 1 {
            out.push(folder_name(file));
        }
        target.save(figures, &out, &output, "pick one with --group")?;
    }
    Ok(())
}

/// `<dir>/<dir name>.txt` next to an impacts file, if it is there.
fn datacard_beside(file: &Path) -> Option<PathBuf> {
    let folder = file.parent()?;
    let card = folder.join(format!("{}.txt", folder.file_name()?.to_str()?));
    card.is_file().then_some(card)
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
