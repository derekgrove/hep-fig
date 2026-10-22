//! `hepfig impacts`: nuisance impacts and pulls from combineTool's `impacts.json` (or cardfit's, the same layout).

use std::path::{Path, PathBuf};

use hepfig::impacts::{self, Sort};
use hepfig::styles::{self, ImpactsOptions};

use super::{save, split};

pub const HELP: &str = "\
hepfig impacts <input> [options]: nuisance impacts and pulls

With the default style, Combine's plotImpacts.py (v10.3.1) as CascadesCombine's launchImpacts.sh runs it
(`--sort impact -o impacts`): pages of 30 parameters, each with its fit (θ̂-θ_I)/σ_I and error bar, its pull as a
blue ×, its ±1σ impacts on the POI, and r̂ at the top right; one multi-page impacts.pdf.

With --style custom, CascadesCombine's own macro/plotImpacts.py as macro/run_plotImpacts.py runs it: one figure per
nuisance group (Btag, PTISR, LepCat, LepID, tnp, scale_rateParams, all_name, all_impact), the post-fit values as
scale factors (lnN values from the datacard), written as <group>.pdf.

<input> is one of
  impacts.json            combineTool's `-M Impacts -o impacts.json`, or cardfit's `cardfit impacts` output
  DIR                     a directory with impacts.json (e.g. a CascadesCombine datacards/<mass point>/ directory)
  RUN_DIR                 a CascadesCombine run directory: every datacards/*/impacts.json, each in <out>/<mass point>/

options:
  --style NAME      combine (default: Combine's plotImpacts.py) or custom (CascadesCombine's macro)
  --out PATH        a directory (default: plots), or one file (.pdf, .png, .svg) when one figure is made
  --format EXT      pdf (default), png or svg inside an --out directory (png and svg: one file per page,
                    <name>_page<i>)
  --dpi N           PNG resolution (default 200)

  Combine style:
  --sort KEY        impact (default), constraint or pull
  --per-page N      parameters per page (default 30)
  --poi NAME        the POI to show (default: the file's first)
  --cms-label TEXT  the text after \"CMS\" (default: Internal)
  --translate FILE  JSON {\"name\": \"label\"} of parameter display names
  --relative        impacts relative to the POI's uncertainty
  --blind           do not print r̂

  custom style:
  --datacard FILE   the datacard whose lnN values turn pulls into scale factors (default: <mass point>.txt next
                    to impacts.json, as run_plotImpacts.py finds it; without one every point is a pull)
  --pulls           every point a pull (the macro's --no-absolute)
  --group NAME      only this group (repeatable)

examples:
  hepfig impacts run_dir/datacards/SMS_TChiWZ_Run2_SMS_50000_45000/impacts.json --out impacts.pdf
  hepfig impacts cardfit_out/impacts.json --style custom --datacard card.txt --out plots
  hepfig impacts run_dir --style custom --group all_impact --format png --out plots
";

pub fn run(args: &[String]) -> Result<(), String> {
    let (input, output, rest) = split(args, &["--relative", "--blind", "--pulls"])?;
    let input = input.ok_or("missing <input> (see hepfig impacts --help)")?;
    let style_name = output.style.clone().unwrap_or_else(|| "combine".into());
    let custom = matches!(style_name.to_ascii_lowercase().as_str(), "custom" | "ku" | "cascadescombine");
    let mut o = ImpactsOptions::default();
    let mut datacard: Option<PathBuf> = None;
    for (k, v) in &rest {
        let v = v.clone().unwrap_or_default();
        match k.as_str() {
            "--sort" => o.sort = Sort::parse(&v).ok_or(format!("--sort: '{v}' is not impact, constraint or pull"))?,
            "--per-page" => o.per_page = v.parse().map_err(|_| "--per-page needs a number".to_string())?,
            "--poi" => o.poi = Some(v),
            "--cms-label" => o.cms_label = v,
            "--translate" => o.translate = read_translate(Path::new(&v))?,
            "--relative" => o.relative = true,
            "--blind" => o.blind = true,
            "--datacard" => datacard = Some(PathBuf::from(v)),
            "--pulls" => o.pulls = true,
            "--group" => o.groups.push(v),
            other => return Err(format!("unknown option {other} (see hepfig impacts --help)")),
        }
    }
    let style = styles::by_name(&style_name)?;
    let files = impacts::resolve(&input)?;
    let out = output.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    for file in &files {
        let data = impacts::load(file)?;
        let mut opts = o.clone();
        if custom {
            // run_plotImpacts.py: <dir>/<dir name>.txt next to impacts.json
            opts.datacard = datacard.clone().or_else(|| {
                let dir = file.parent()?;
                let card = dir.join(format!("{}.txt", dir.file_name()?.to_str()?));
                card.is_file().then_some(card)
            });
            if opts.datacard.is_none() && !opts.pulls {
                eprintln!("hepfig: no datacard for {} (--datacard FILE): every point is a pull, as run_plotImpacts.py falls back to --no-absolute", file.display());
            }
        }
        let figures = style.impacts(&data, &opts)?;
        let target = if files.len() > 1 {
            let mp = file.parent().and_then(|d| d.file_name()).map(PathBuf::from).unwrap_or_default();
            out.join(mp)
        } else {
            out.clone()
        };
        save(&figures, &target, &output, "pick one with --group")?;
    }
    Ok(())
}

/// plotImpacts.py `--translate`: a JSON object of display names.
fn read_translate(path: &Path) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let obj = v.as_object().ok_or(format!("{}: expected {{\"name\": \"label\"}}", path.display()))?;
    Ok(obj.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
}
