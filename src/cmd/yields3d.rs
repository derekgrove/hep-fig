//! `hep-fig yields3d`: interactive Yield Table, 3D, and 2D breakdown of `yields.json`.

use std::path::{Path, PathBuf};

use crate::plots::Experiment;
use crate::render::Canvas;
use crate::yields3d::render_static::{render_static_lego, AxisDim, StaticOptions};
use crate::yields3d::{tlatex_to_unicode, BkgMode, LoadOptions, PayloadOptions, Yields3dDataset};

use super::{resolve_exp_label, say_line};

pub const HELP: &str = "\
hep-fig yields3d [<yields.json>] [options]: interactive Yield Table, 3D, and 2D breakdown of yields.json
(Left: Signal only, Right: stacked Background)

input:
  yields.json            single-era {bin: {proc: {\"nominal\": [r, y, e]} | [r, y, e] | [y, e] | y | {...}}}
                         or multi-era {\"eras\": {era: {...}}, \"era_lumi\": {...}, \"energy_tev\": \"13 TeV\"}
  --era NAME=FILE        load per-era yields JSON files (repeatable; alternative to a single input file)
  --compare SPEC.json    multi-ID comparison spec JSON ({\"variants\": [{\"id\", \"label\", \"yields\", \"hists\", \"limits\"}, ...]})
  --stitch [LABEL=]HTML  stitch already-rendered yields_3d.html pages into a multi-ID comparison (repeatable)

options:
  --out PATH             output file (default: yields_3d.html) or directory:
                         .html writes a self-contained interactive Yield Table / 3D / 2D viewer;
                         .pdf, .png, or .svg writes a static side-by-side 3D figure
  --format EXT           html (default), pdf, png, or svg when --out is a directory
  --dpi N                PNG resolution (default: 200)
  --signal PATTERN       wildcard pattern identifying signal processes (repeatable; defaults to generic + SUSY rules)
  --signal-select NAME   signal hypothesis selected by default (and rendered in static mode)
  --bkg-mode MODE        background stack partition: process or fake (default: auto)
  --view MODE            initial HTML view: table (default), 3d, or 2d
  --processes FILE       custom process labels and colours (TOML; see src/styles/ku/processes.toml)
  --bins FILE            optional explicit per-bin metadata JSON ({bin: {region, tier, category, ...}})
  --hists FILE           optional 1D in-bin kinematic distributions (.json or .json.gz)
  --limits FILE          optional 95% CL expected limits JSON (.json or .json.gz) for the exclusion contour minimap
  --sideband-label TEXT  sideband toggle label override (e.g. \"b-tagged sidebands\", \"control regions\")
  --region NAME          default / static-slice region filter (e.g. 2L0SJ, all, main)
  --tier NAME            default / static-slice lepton tier filter (e.g. Gold, Silver, Bronze, all)
  --x-axis DIM           static X dimension: category, bin_idx, RISR, Mperp, PTISR, region, tier, group
  --y-axis DIM           static Y dimension: category, bin_idx, RISR, Mperp, PTISR, region, tier, group
  --yaw DEG              static camera azimuth in degrees (default: 38)
  --pitch DEG            static camera elevation in degrees (default: 28)
  --log-z                use log10(1 + yield) Z scale
  --match-z              share the same Z axis maximum between Signal and Background panels
  --embed                emit an embeddable HTML fragment (no <html>/<head>/<body> wrapper)
  --theme NAME           HTML theme: cms_light (default), paper, or slate
  --lumi TEXT            luminosity label (e.g. 138 or \"138 fb^{-1} (13 TeV)\")
  --title TEXT           figure / page title override
  --subtitle TEXT        optional subtitle line
  --experiment EXP       collaboration stamp preset: cms, atlas, lhcb, alice, dune, none
  --status TEXT          experiment status tag (e.g. Simulation, Preliminary, Internal, \"\")
  --cms-label TEXT       explicit top-left stamp (alias: --exp-label)

examples:
  hep-fig yields3d yields.json --limits limits_95cl.json --out yields_3d.html --lumi \"138 fb^{-1} (13 TeV)\"
  hep-fig yields3d --compare compare_spec.json --out compare_3d.html
  hep-fig yields3d --stitch Current=ref.html --stitch WP80=wp80.html --stitch WP90=wp90.html --out compare_3d.html
  hep-fig yields3d --era 2016APV=y16apv.json --era 2018=y18.json --out run2_3d.html
  hep-fig yields3d yields.json --region 2L0SJ --tier Gold --out yields_2L0SJ.png --log-z
  hep-fig yields3d yields.json --x-axis RISR --y-axis Mperp --match-z --out yields_risr_mperp.pdf
";

#[derive(Debug, Clone)]
struct Yields3dArgs {
    input: Option<PathBuf>,
    era_files: Vec<(String, PathBuf)>,
    compare: Option<PathBuf>,
    stitch: Vec<(Option<String>, PathBuf)>,
    out: Option<PathBuf>,
    format: String,
    dpi: f64,
    signals: Vec<String>,
    signal_select: Option<String>,
    bkg_mode: Option<BkgMode>,
    view: String,
    processes: Option<PathBuf>,
    bins: Option<PathBuf>,
    hists: Option<PathBuf>,
    limits: Option<PathBuf>,
    sideband_label: Option<String>,
    region: Option<String>,
    tier: Option<String>,
    x_axis: Option<AxisDim>,
    y_axis: Option<AxisDim>,
    yaw_deg: f64,
    pitch_deg: f64,
    log_z: bool,
    match_z: bool,
    embed: bool,
    theme: String,
    lumi: Option<String>,
    title: Option<String>,
    subtitle: Option<String>,
    experiment: Option<Experiment>,
    status: Option<String>,
    cms_label: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Yields3dArgs, String> {
    let mut a = Yields3dArgs {
        input: None,
        era_files: Vec::new(),
        compare: None,
        stitch: Vec::new(),
        out: None,
        format: "html".into(),
        dpi: 200.0,
        signals: Vec::new(),
        signal_select: None,
        bkg_mode: None,
        view: "table".into(),
        processes: None,
        bins: None,
        hists: None,
        limits: None,
        sideband_label: None,
        region: None,
        tier: None,
        x_axis: None,
        y_axis: None,
        yaw_deg: 38.0,
        pitch_deg: 28.0,
        log_z: false,
        match_z: false,
        embed: false,
        theme: "cms_light".into(),
        lumi: None,
        title: None,
        subtitle: None,
        experiment: None,
        status: None,
        cms_label: None,
    };

    let mut input: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value (see hep-fig yields3d --help)"))
        };
        match arg.as_str() {
            "--out" | "-o" => a.out = Some(PathBuf::from(value("--out")?)),
            "--era" => {
                let raw = value("--era")?;
                let (name, path) = raw.split_once('=').ok_or_else(|| {
                    format!("--era expects NAME=FILE, got '{raw}' (e.g. --era 2018=y2018.json)")
                })?;
                let name = name.trim();
                let path = path.trim();
                if name.is_empty() || path.is_empty() {
                    return Err(format!("--era expects non-empty NAME=FILE, got '{raw}'"));
                }
                a.era_files.push((name.to_string(), PathBuf::from(path)));
            }
            "--format" => {
                let fmt = value("--format")?.trim_start_matches('.').to_ascii_lowercase();
                if !["html", "pdf", "png", "svg"].contains(&fmt.as_str()) {
                    return Err(format!("--format: '{fmt}' is not html, pdf, png, or svg"));
                }
                a.format = fmt;
            }
            "--dpi" => {
                a.dpi = value("--dpi")?
                    .parse()
                    .map_err(|_| "--dpi needs a number".to_string())?;
            }
            "--signal" => a.signals.push(value("--signal")?),
            "--signal-select" => a.signal_select = Some(value("--signal-select")?),
            "--bkg-mode" => {
                let v = value("--bkg-mode")?;
                a.bkg_mode = Some(BkgMode::parse(&v).ok_or_else(|| {
                    format!("unknown --bkg-mode '{v}' (use process or fake)")
                })?);
            }
            "--view" => {
                let raw = value("--view")?.trim().to_ascii_lowercase();
                if !["table", "3d", "2d"].contains(&raw.as_str()) {
                    return Err(format!("unknown --view '{raw}' (use table, 3d, or 2d)"));
                }
                a.view = raw;
            }
            "--processes" => a.processes = Some(PathBuf::from(value("--processes")?)),
            "--bins" => a.bins = Some(PathBuf::from(value("--bins")?)),
            "--hists" => a.hists = Some(PathBuf::from(value("--hists")?)),
            "--limits" => a.limits = Some(PathBuf::from(value("--limits")?)),
            "--compare" => a.compare = Some(PathBuf::from(value("--compare")?)),
            "--stitch" => {
                let raw = value("--stitch")?;
                let parsed = if let Some((lbl, path)) = raw.split_once('=') {
                    let lbl = lbl.trim();
                    let path = path.trim();
                    if !lbl.is_empty() && !path.is_empty() && !Path::new(&raw).exists() {
                        (Some(lbl.to_string()), PathBuf::from(path))
                    } else {
                        (None, PathBuf::from(raw.trim()))
                    }
                } else {
                    (None, PathBuf::from(raw.trim()))
                };
                if parsed.1.as_os_str().is_empty() {
                    return Err(format!("--stitch expects [LABEL=]PAGE.html, got '{raw}'"));
                }
                a.stitch.push(parsed);
            }
            "--sideband-label" => a.sideband_label = Some(value("--sideband-label")?),
            "--region" => a.region = Some(value("--region")?),
            "--tier" => a.tier = Some(value("--tier")?),
            "--x-axis" => {
                let v = value("--x-axis")?;
                a.x_axis = Some(AxisDim::parse(&v).ok_or_else(|| {
                    format!(
                        "unknown --x-axis '{v}' (use category, bin_idx, RISR, Mperp, PTISR, region, tier, group)"
                    )
                })?);
            }
            "--y-axis" => {
                let v = value("--y-axis")?;
                a.y_axis = Some(AxisDim::parse(&v).ok_or_else(|| {
                    format!(
                        "unknown --y-axis '{v}' (use category, bin_idx, RISR, Mperp, PTISR, region, tier, group)"
                    )
                })?);
            }
            "--yaw" => {
                a.yaw_deg = value("--yaw")?
                    .parse()
                    .map_err(|_| "--yaw needs a number in degrees".to_string())?;
            }
            "--pitch" => {
                a.pitch_deg = value("--pitch")?
                    .parse()
                    .map_err(|_| "--pitch needs a number in degrees".to_string())?;
            }
            "--log-z" => a.log_z = true,
            "--match-z" => a.match_z = true,
            "--embed" => a.embed = true,
            "--theme" => {
                let raw = value("--theme")?
                    .trim()
                    .to_ascii_lowercase()
                    .replace('-', "_");
                if !["cms_light", "paper", "slate"].contains(&raw.as_str()) {
                    return Err(format!(
                        "unknown --theme '{raw}' (use cms_light, paper, or slate)"
                    ));
                }
                a.theme = raw;
            }
            "--lumi" => a.lumi = Some(value("--lumi")?),
            "--title" => a.title = Some(value("--title")?),
            "--subtitle" => a.subtitle = Some(value("--subtitle")?),
            "--experiment" | "--exp" => {
                let v = value("--experiment")?;
                a.experiment = Some(Experiment::parse(&v).ok_or_else(|| {
                    format!("unknown --experiment '{v}' (use cms, atlas, lhcb, alice, dune, none)")
                })?);
            }
            "--status" => a.status = Some(value("--status")?),
            "--cms-label" | "--exp-label" => a.cms_label = Some(value("--cms-label")?),
            s if s.starts_with('-') => {
                return Err(format!("unknown option {s} (see hep-fig yields3d --help)"));
            }
            s => {
                if input.is_some() {
                    return Err(format!("one input please; got a second one: {s}"));
                }
                input = Some(PathBuf::from(s));
            }
        }
    }

    let n_modes = usize::from(input.is_some())
        + usize::from(!a.era_files.is_empty())
        + usize::from(a.compare.is_some())
        + usize::from(!a.stitch.is_empty());
    if n_modes == 0 {
        return Err("missing <yields.json> (or pass --era, --compare SPEC.json, or --stitch PAGE.html; see hep-fig yields3d --help)".into());
    }
    if n_modes > 1 {
        return Err("pass only one input mode: <yields.json>, --era NAME=FILE, --compare SPEC.json, or --stitch [LABEL=]PAGE.html".into());
    }
    a.input = input;
    Ok(a)
}

fn format_lumi(raw: Option<&str>) -> (String, String) {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return (String::new(), String::new());
    };
    if let Ok(n) = s.parse::<f64>() {
        if n.is_finite() {
            let num = if (n - n.round()).abs() < 1e-6 {
                format!("{}", n.round() as i64)
            } else {
                s.to_string()
            };
            return (
                format!("{num} fb^{{-1}}"),
                format!("{num} fb\u{207B}\u{00B9}"),
            );
        }
    }
    (s.to_string(), tlatex_to_unicode(s))
}

fn load_dataset(a: &Yields3dArgs) -> Result<Yields3dDataset, String> {
    let opts = LoadOptions {
        signal_patterns: a.signals.clone(),
        processes_file: a.processes.clone(),
        bins_file: a.bins.clone(),
        hists_file: a.hists.clone(),
        limits_file: a.limits.clone(),
        era_files: a.era_files.clone(),
    };
    if let Some(ref spec) = a.compare {
        Yields3dDataset::load_compare_spec(spec, &opts)
    } else if !a.stitch.is_empty() {
        Yields3dDataset::load_stitched_html(&a.stitch, &opts)
    } else {
        Yields3dDataset::load_with_options(a.input.as_deref(), &opts)
    }
}

fn build_payload_options(a: &Yields3dArgs) -> PayloadOptions {
    let cms_label = resolve_exp_label(
        a.cms_label.as_deref(),
        a.experiment,
        a.status.as_deref(),
        "Simulation",
    )
    .map(|stamp| tlatex_to_unicode(&stamp));
    let (_, lumi_html) = format_lumi(a.lumi.as_deref());
    PayloadOptions {
        title: a.title.clone().unwrap_or_default(),
        subtitle: a.subtitle.clone().unwrap_or_default(),
        cms_label,
        lumi_label: lumi_html,
        energy_label: None,
        sideband_label: a.sideband_label.clone(),
        region: a.region.clone(),
        tier: a.tier.clone(),
        signal_select: a.signal_select.clone(),
        bkg_mode: a.bkg_mode,
        default_view: a.view.clone(),
        theme: a.theme.clone(),
        log_z: a.log_z,
        match_z: a.match_z,
    }
}

fn build_static_options(a: &Yields3dArgs, ds: &Yields3dDataset) -> StaticOptions {
    let canvas_stamp = resolve_exp_label(
        a.cms_label.as_deref(),
        a.experiment,
        a.status.as_deref(),
        "Simulation",
    )
    .or_else(|| ds.file_cms_label.clone())
    .unwrap_or_else(|| "#bf{CMS} #it{Simulation}".to_string());
    let (lumi_canvas, _) = format_lumi(a.lumi.as_deref());
    StaticOptions {
        title: a.title.clone().or_else(|| ds.file_title.clone()),
        subtitle: a.subtitle.clone().or_else(|| ds.file_subtitle.clone()),
        cms_label: canvas_stamp,
        lumi_label: lumi_canvas,
        experiment: a.experiment.unwrap_or(Experiment::Cms),
        region: a.region.clone(),
        tier: a.tier.clone(),
        signal_select: a.signal_select.clone(),
        bkg_mode: a.bkg_mode,
        x_axis: a.x_axis,
        y_axis: a.y_axis,
        yaw_deg: a.yaw_deg,
        pitch_deg: a.pitch_deg,
        log_z: a.log_z,
        match_z: a.match_z,
    }
}

/// Resolve output path and target format (`"html"`, `"pdf"`, `"png"`, or `"svg"`).
fn resolve_output_path(a: &Yields3dArgs) -> (PathBuf, String) {
    match &a.out {
        None => {
            let ext = a.format.as_str();
            (PathBuf::from(format!("yields_3d.{ext}")), ext.to_string())
        }
        Some(p) => {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase());
            match ext.as_deref() {
                Some("html" | "htm") => (p.clone(), "html".to_string()),
                Some("pdf") => (p.clone(), "pdf".to_string()),
                Some("png") => (p.clone(), "png".to_string()),
                Some("svg") => (p.clone(), "svg".to_string()),
                _ => {
                    let fmt = a.format.clone();
                    (p.join(format!("yields_3d.{fmt}")), fmt)
                }
            }
        }
    }
}

fn write_text_file(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

/// Render `hep-fig yields3d` arguments into an in-memory static 3D [`Canvas`].
#[allow(dead_code)]
pub fn collect_canvases(args: &[String]) -> Result<Vec<Canvas>, String> {
    let a = parse_args(args)?;
    let ds = load_dataset(&a)?;
    let opts = build_static_options(&a, &ds);
    let canvas = render_static_lego(&ds, &opts)?;
    Ok(vec![canvas])
}

/// Render `hep-fig yields3d` arguments into an interactive HTML string (or embed fragment with `--embed`).
#[allow(dead_code)]
pub fn render_html_from_args(args: &[String]) -> Result<String, String> {
    let a = parse_args(args)?;
    let ds = load_dataset(&a)?;
    let opts = build_payload_options(&a);
    ds.render_html(&opts, a.embed)
}

pub fn run(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let a = parse_args(args)?;
    let ds = load_dataset(&a)?;
    let (out_path, fmt) = resolve_output_path(&a);
    if fmt == "html" {
        let html = ds.render_html(&build_payload_options(&a), a.embed)?;
        write_text_file(&out_path, &html)?;
    } else {
        let canvas = render_static_lego(&ds, &build_static_options(&a, &ds))?;
        canvas.save(&out_path, a.dpi)?;
    }
    if !quiet {
        say_line!("{}", out_path.display());
    }
    Ok(vec![out_path])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    fn example_yields() -> String {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("docs/examples/inputs/yields.json")
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn parses_cli_flags_and_formats_lumi() {
        let a = parse_args(&s(&[
            "yields.json",
            "--out",
            "out.png",
            "--dpi",
            "150",
            "--signal",
            "TSlep*",
            "--signal-select",
            "TSlepSlep:SMS_25000_24500",
            "--bkg-mode",
            "fake",
            "--view",
            "3d",
            "--region",
            "2L0SJ",
            "--tier",
            "Gold",
            "--x-axis",
            "RISR",
            "--y-axis",
            "Mperp",
            "--yaw",
            "45",
            "--pitch",
            "30",
            "--log-z",
            "--match-z",
            "--embed",
            "--theme",
            "slate",
            "--lumi",
            "138",
            "--experiment",
            "atlas",
            "--status",
            "Internal",
            "--sideband-label",
            "control regions",
            "--hists",
            "bin_hists.json.gz",
            "--limits",
            "limits_95cl.json",
        ]))
        .unwrap();
        assert_eq!(a.input, Some(PathBuf::from("yields.json")));
        assert_eq!(a.out, Some(PathBuf::from("out.png")));
        assert_eq!(a.dpi, 150.0);
        assert_eq!(a.signals, vec!["TSlep*"]);
        assert_eq!(a.bkg_mode, Some(BkgMode::Fake));
        assert_eq!(a.view, "3d");
        assert_eq!(a.x_axis, Some(AxisDim::Risr));
        assert_eq!(a.y_axis, Some(AxisDim::Mperp));
        assert!(a.log_z && a.match_z && a.embed);
        assert_eq!(a.theme, "slate");
        assert_eq!(a.experiment, Some(Experiment::Atlas));
        assert_eq!(a.sideband_label.as_deref(), Some("control regions"));
        assert_eq!(a.hists, Some(PathBuf::from("bin_hists.json.gz")));
        assert_eq!(a.limits, Some(PathBuf::from("limits_95cl.json")));

        let (canvas_lumi, html_lumi) = format_lumi(a.lumi.as_deref());
        assert_eq!(canvas_lumi, "138 fb^{-1}");
        assert_eq!(html_lumi, "138 fb\u{207B}\u{00B9}");

        let (c2, h2) = format_lumi(Some("138 fb^{-1} (13 TeV)"));
        assert_eq!(c2, "138 fb^{-1} (13 TeV)");
        assert_eq!(h2, "138 fb\u{207B}\u{00B9} (13 TeV)");

        assert_eq!(resolve_output_path(&a), (PathBuf::from("out.png"), "png".into()));

        let era_args = parse_args(&s(&[
            "--era",
            "2016APV=a.json",
            "--era",
            "2018=b.json",
            "--out",
            "run2.html",
        ]))
        .unwrap();
        assert_eq!(era_args.input, None);
        assert_eq!(
            era_args.era_files,
            vec![
                ("2016APV".into(), PathBuf::from("a.json")),
                ("2018".into(), PathBuf::from("b.json")),
            ]
        );
        assert!(parse_args(&s(&["single.json", "--era", "2018=b.json"])).is_err());

        let cmp_args = parse_args(&s(&["--compare", "spec.json", "--out", "cmp.html"])).unwrap();
        assert_eq!(cmp_args.compare, Some(PathBuf::from("spec.json")));
        assert!(parse_args(&s(&["single.json", "--compare", "spec.json"])).is_err());

        let stitch_args = parse_args(&s(&[
            "--stitch",
            "Current=ref.html",
            "--stitch",
            "wp90.html",
            "--out",
            "stitched.html",
        ]))
        .unwrap();
        assert_eq!(
            stitch_args.stitch,
            vec![
                (Some("Current".into()), PathBuf::from("ref.html")),
                (None, PathBuf::from("wp90.html")),
            ]
        );
        assert!(parse_args(&s(&["--compare", "spec.json", "--stitch", "a.html"])).is_err());
    }

    #[test]
    fn collect_canvases_renders_example_yields_in_memory() {
        let pages = collect_canvases(&s(&[
            &example_yields(),
            "--lumi",
            "138",
            "--signal-select",
            "sig_m300",
            "--log-z",
        ]))
        .unwrap();
        assert_eq!(pages.len(), 1);
        let svg = pages[0].svg();
        assert!(svg.contains("<polygon"));
        assert!(svg.contains("sig_m300"));
        assert!(pages[0].to_png(120.0).unwrap().starts_with(b"\x89PNG"));

        let html_doc = render_html_from_args(&s(&[
            &example_yields(),
            "--lumi",
            "138",
            "--theme",
            "paper",
            "--log-z",
        ]))
        .unwrap();
        assert!(html_doc.starts_with("<!DOCTYPE html>"));
        assert!(html_doc.contains("sig_m300"));
        assert!(html_doc.contains("data-theme=\"paper\""));
        assert!(!html_doc.contains("http://"));
        assert!(!html_doc.contains("https://"));

        let frag = render_html_from_args(&s(&[&example_yields(), "--embed"])).unwrap();
        assert!(frag.starts_with("<div class=\"hf3d-root\""));
        assert!(!frag.contains("<!DOCTYPE"));
    }
}
