//! Shared CLI implementation backing both the standalone `hep-fig` Rust binary and the Python
//! `hep-fig` console entry point / `hep_fig.cli(...)` API.

use std::path::{Path, PathBuf};

use crate::cmd;
use crate::groups::{Groups, Pattern};
use crate::shapes::{self, fit_name};
use crate::stack;
use crate::styles::{self, StackFigure, StackLabels};

const HELP: &str = "\
hep-fig: analysis-agnostic publication figures for HEP fits, without ROOT

usage:
  hep-fig stack <input> [options]          pre/post-fit stacked histograms with ratio panel
  hep-fig significance <input> [options]   expected significance per signal point
  hep-fig cutflow2d <input> [options]      2D yield / metric tables per channel group
  hep-fig impacts <input> [options]        nuisance impacts and pulls (Combine style, or grouped with --style custom)
  hep-fig limits <input> [options]         2D mass-plane exclusion limits with expected ±1σ contours
  hep-fig zscore <input> [options]         post-fit z-score distributions with Gaussian overlay and pulls
  hep-fig tables <yields.json> [options]   styled 2D yield tables with a Sum column, sum rows, and custom labels
  hep-fig yields-report <run>... [options] yields of finished runs as one offline page: table, 3D and 2D views, in-bin distributions, contour
  hep-fig points <spec.json> [options]     multi-fit significance comparison plot (1-4 series)
  hep-fig brazil <spec.json> [options]     1D Brazil-band 95% CL upper-limit plot (±1σ/±2σ, expected, observed, theory)
  hep-fig nll <spec.json> [options]        1D profile likelihood / NLL scan (-2 Δ ln L vs POI)
  hep-fig matrix <spec.json> [options]     2D correlation, covariance, or migration matrix heatmap
  hep-fig overlay <spec.json> [options]    1D histogram overlay & systematic shape comparison with ratio pad
  hep-fig forest <spec.json> [options]     horizontal measurement summary / forest plot (stat ⊕ syst)
  hep-fig gof <spec.json> [options]        goodness-of-fit toy distribution with observed arrow and p-value
  hep-fig eff <spec.json> [options]        efficiency / trigger turn-on curves (exact Clopper-Pearson intervals)
  hep-fig roc <spec.json> [options]        ROC / classifier performance curves with automatic AUC
  hep-fig massfit <spec.json> [options]    invariant-mass fit with component PDFs and pull panel (LHCb/CMS/ATLAS/ALICE)
  hep-fig spectrum <spec.json> [options]   data spectrum / R_AA with stat bars, syst boxes, and theory bands
  hep-fig hist <spec.json> [options]       generic 1D histogram (alias: hist1d; step/fill/hatch/bar/points/stacked, log-x/y, grids)
  hep-fig hist2d <spec.json> [options]     generic 2D histogram / Dalitz heatmap (log-x/y/z, 13 palettes, grids, contours, box)
  hep-fig figure <spec.json> [options]     declarative multi-panel / sidebar / inset scene figure (15 layer types)
  hep-fig dist1d <spec.json> [options]     1D binned distribution, Data/MC stack, SR summary (ratio/pull/significance pads)
  hep-fig plane2d <spec.json> [options]    2D parameter plane, heatmaps, Delaunay maps, contours, forbidden wedges & sidebars
  hep-fig curve1d <spec.json> [options]    1D continuous curves, vertical/horizontal Brazil limits, efficiencies, ROCs & spectra
  hep-fig table2d <spec.json> [options]    2D categorical correlation/migration matrices & yield tables with block dividers
  hep-fig summary1d <spec.json> [options]  1D categorical forest/impacts (horizontal) or significance/pulls (vertical) summaries
  hep-fig schema [figure]                  print machine-readable JSON input schema for any figure
  hep-fig groups <groups file>             convert a groups file (YAML or TOML) to TOML
  hep-fig licences                         the licence of hep-fig and those of the fonts, metrics and data it carries

`hep-fig <figure> --help` shows that figure's inputs and options.

stack: <input> is one of
  fitDiagnostics.Test.root      a Combine FitDiagnostics file (--saveShapes)
  diagnostics.json              combine-fit's output (`combine-fit diagnostics <card> --out DIR`)
  DIR                           a directory containing diagnostics.json, or datacards/*/fitDiagnostics.Test.root

options:
  --groups FILE     channel groups and process merges: YAML (`bins:`/`processes.merge:`) or TOML with
                    [[group]] name/include/exclude and [[merge]] name/include/exclude (one figure per group)
  --fit LIST        which fits to draw: prefit, fit_b, fit_s, comma separated (default: prefit,fit_b)
  --labels FILE     the tick labels, brackets and heading of each figure, given outright instead of inferred from
                    channel names (JSON; see the README). Without --groups, its figures are the groups
  --group NAME      draw only this group (repeatable; * and ? wildcards)
  --signal PATTERN  wildcard pattern identifying signal processes (repeatable; defaults to generic sig*/signal* rules)
  --style NAME      the look (default: ku)
  --preset NAME     layout/naming preset: ku (classic KU/Combine) or generic (theme-aware Scene layout)
  --out PATH        a directory (default: plots), written as <group>/can_stack_shapes_<fit>_<group>.<ext>;
                    or a single file (.pdf, .png, .svg) when exactly one figure is made
  --format EXT      file type inside an --out directory: pdf (default), png or svg
  --dpi N           PNG resolution (default 200)
  --processes FILE  extra or changed legend labels and colours (TOML; see src/styles/ku/processes.toml)
  --list            list the groups that have channels and stop
  -h, --help        this help

examples:
  hep-fig stack fitDiagnostics.Test.root --groups groups.toml --out plots
  hep-fig stack diagnostics.json --labels labels.json --fit fit_b --out stack.pdf
  hep-fig stack diagnostics.json --groups groups.toml --fit fit_b --format png --out plots
  hep-fig groups groups.yaml > groups.toml
";

const HELP_SIGNIFICANCE: &str = "\
hep-fig significance <input> [options]: expected significance per signal point

<input> is one of
  RUN_DIR                       a directory containing Significance_datacards.txt, significance_full.json, or SIGNIFICANCE.md
  Significance_datacards.txt    `<signal> <Z>` lines (first 20 valid lines)
  significance.json             combine-fit's `combine-fit significance ... --json` output: {signal: {significance, ..}}
  significance_full.json        multi-set JSON: {combination: {run: {signal: {significance, ..}}}}
  SIGNIFICANCE.md               markdown table: | Combination | Run | <signal> ... |

options:
  --out PATH        a directory (default: plots), written as Significance.<ext> (or Significance_<set>.<ext> for
                    multi-set inputs); or a single file (.pdf, .png, .svg) when exactly one figure is made
  --set NAME        only this combination and run, e.g. \"All regions Run3\" (repeatable; * and ? wildcards)
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)
  --style NAME      the look (default: ku)
  --processes FILE  your own axis labels (TOML: [process.\"<signal>\"] label = \"...\")
  --list            list the figures the input has and stop

examples:
  hep-fig significance significance.json --out Significance.pdf
  hep-fig significance significance_full.json --set \"All regions Run3\" --out all_regions_run3.pdf
";

const HELP_CUTFLOW: &str = "\
hep-fig cutflow2d <input> [options]: 2D yield and metric tables per channel group
(yield, raw, effective, Zbi, SoverSqrtB, SoB)

<input> is one of
  yields.json            per-bin, per-process yields: {bin: {process: {\"nominal\": [raw, yield, error]}}}
  RUN_DIR                a run directory containing flattened.json (and optionally configs/*FDpattern*.yaml)

options:
  --groups FILE     channel groups and process merges (YAML or TOML; see `hep-fig --help`)
  --lumi N          the luminosity in fb^-1 named in the colour-axis title
  --mode LIST       which tables: yield, raw, effective, Zbi, SoverSqrtB, SoB, comma separated (default: all;
                    Zbi is omitted when the input includes data)
  --group NAME      only this group (repeatable; * and ? wildcards)
  --signal PATTERN  wildcard pattern identifying signal processes (repeatable; defaults to generic sig*/signal* rules)
  --sum-row SPEC    insert a bold summary row with horizontal dividers (repeatable); syntax:
                    NAME (sums rows above since prior divider), NAME@AFTER, NAME=PAT1,PAT2, or NAME=PAT1,PAT2@AFTER
  --out PATH        a directory (default: plots), written as <group>_Cutflow2D_<mode>.<ext>; or a single file
                    (.pdf, .png, .svg) when exactly one table is made
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)
  --style NAME      the look (default: ku)
  --processes FILE  your own row labels (TOML: [process.\"<name>\"] label = \"...\")
  --list            list the groups that have bins and stop

examples:
  hep-fig cutflow2d yields.json --groups groups.toml --lumi 138 --out plots
  hep-fig cutflow2d yields.json --groups groups.toml --lumi 138 --group 'SR_*' --mode yield,Zbi --format png --out tables
";

/// Print a line; a closed stdout (e.g. `| head`) is not an error.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

struct Args {
    input: PathBuf,
    groups: Option<PathBuf>,
    labels: Option<PathBuf>,
    fits: Vec<&'static str>,
    only: Vec<String>,
    signals: Vec<String>,
    sum_rows: Vec<crate::cutflow::SumRow>,
    style: String,
    preset: Option<styles::Preset>,
    out: Option<PathBuf>,
    format: String,
    dpi: f64,
    processes: Option<PathBuf>,
    list: bool,
    lumi: Option<i64>,
    modes: Vec<crate::cutflow::Mode>,
    sets: Vec<String>,
    experiment: Option<crate::plots::Experiment>,
    status: Option<String>,
    exp_label: Option<String>,
}

impl Args {
    fn resolved_exp_label(&self, default_status: &str) -> Option<String> {
        self.exp_label.clone().or_else(|| {
            (self.experiment.is_some() || self.status.is_some()).then(|| {
                self.experiment
                    .unwrap_or(crate::plots::Experiment::Cms)
                    .format_stamp(self.status.as_deref().unwrap_or(default_status))
            })
        })
    }
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        input: PathBuf::new(),
        groups: None,
        labels: None,
        fits: vec!["prefit", "fit_b"],
        only: Vec::new(),
        signals: Vec::new(),
        sum_rows: Vec::new(),
        style: "ku".into(),
        preset: None,
        out: None,
        format: "pdf".into(),
        dpi: 200.0,
        processes: None,
        list: false,
        lumi: None,
        modes: crate::cutflow::Mode::ALL.to_vec(),
        sets: Vec::new(),
        experiment: None,
        status: None,
        exp_label: None,
    };
    let mut input = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or(format!("{name} needs a value (see hep-fig --help)"))
        };
        match arg.as_str() {
            "--groups" => a.groups = Some(value("--groups")?.into()),
            "--labels" => a.labels = Some(value("--labels")?.into()),
            "--fit" | "--fits" => {
                a.fits = value("--fit")?
                    .split(',')
                    .map(|f| fit_name(f).ok_or(format!("--fit: unknown fit '{f}' (use prefit, fit_b or fit_s)")))
                    .collect::<Result<_, _>>()?
            }
            "--group" => a.only.push(value("--group")?),
            "--signal" => a.signals.push(value("--signal")?),
            "--sum-row" => a.sum_rows.push(crate::cutflow::SumRow::parse(&value("--sum-row")?)?),
            "--style" => a.style = value("--style")?,
            "--preset" => {
                let v = value("--preset")?;
                a.preset = Some(styles::Preset::parse(&v).ok_or_else(|| {
                    format!("unknown --preset '{v}' (use ku or generic)")
                })?);
            }
            "--out" | "-o" => a.out = Some(value("--out")?.into()),
            "--format" => {
                a.format = value("--format")?.trim_start_matches('.').to_ascii_lowercase();
                if !["pdf", "png", "svg"].contains(&a.format.as_str()) {
                    return Err(format!("--format: '{}' is not pdf, png or svg", a.format));
                }
            }
            "--dpi" => a.dpi = value("--dpi")?.parse().map_err(|_| "--dpi needs a number".to_string())?,
            "--processes" => a.processes = Some(value("--processes")?.into()),
            "--list" => a.list = true,
            "--lumi" => {
                let v = value("--lumi")?;
                let n: f64 = v.parse().map_err(|_| format!("--lumi needs a number (fb^-1), got '{v}'"))?;
                a.lumi = Some(n.trunc() as i64);
            }
            "--mode" | "--modes" => {
                a.modes = value("--mode")?
                    .split(',')
                    .map(|m| {
                        crate::cutflow::Mode::parse(m.trim())
                            .ok_or(format!("--mode: unknown table '{m}' (use yield, raw, effective, Zbi, SoverSqrtB, SoB)"))
                    })
                    .collect::<Result<_, _>>()?
            }
            "--set" => a.sets.push(value("--set")?),
            "--experiment" | "--exp" => {
                let v = value("--experiment")?;
                a.experiment = Some(crate::plots::Experiment::parse(&v).ok_or_else(|| {
                    format!("unknown --experiment '{v}' (use cms, atlas, lhcb, alice, dune, none)")
                })?);
            }
            "--status" => a.status = Some(value("--status")?),
            "--exp-label" | "--cms-label" => a.exp_label = Some(value("--exp-label")?),
            s if s.starts_with('-') => return Err(format!("unknown option {s} (see hep-fig --help)")),
            s => {
                if input.is_some() {
                    return Err(format!("one input please; got a second one: {s}"));
                }
                input = Some(PathBuf::from(s));
            }
        }
    }
    a.input = input.ok_or("missing <input> (see hep-fig <figure> --help)")?;
    Ok(a)
}

/// The shapes file and (if found) the groups file behind an input path.
fn resolve(input: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    if !input.exists() {
        return Err(format!("{}: no such file or directory", input.display()));
    }
    if input.is_file() {
        return Ok((input.to_path_buf(), None));
    }
    let json = input.join("diagnostics.json");
    if json.is_file() {
        let toml = input.join("groups.toml");
        return Ok((json, toml.is_file().then_some(toml)));
    }
    let mut roots = Vec::new();
    if let Ok(entries) = std::fs::read_dir(input.join("datacards")) {
        for e in entries.flatten() {
            let f = e.path().join("fitDiagnostics.Test.root");
            if f.is_file() {
                roots.push(f);
            }
        }
    }
    roots.sort();
    let pattern = std::fs::read_dir(input.join("configs"))
        .ok()
        .and_then(|entries| {
            let mut v: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.contains("FDpattern") && (n.ends_with(".yaml") || n.ends_with(".yml"))
                    })
                })
                .collect();
            v.sort();
            v.into_iter().next()
        });
    match roots.len() {
        0 => Err(format!(
            "{}: found neither diagnostics.json nor datacards/*/fitDiagnostics.Test.root here",
            input.display()
        )),
        1 => Ok((roots.remove(0), pattern)),
        _ => Err(format!(
            "{}: several fitDiagnostics files; pass one of them:\n  {}",
            input.display(),
            roots
                .iter()
                .map(|r| r.display().to_string())
                .collect::<Vec<_>>()
                .join("\n  ")
        )),
    }
}

/// The output file of one figure: `out` itself when it names a file, else `out/<relative>`.
fn output(out: &Path, single: bool, relative: PathBuf) -> PathBuf {
    if single {
        out.to_path_buf()
    } else {
        out.join(relative)
    }
}

/// `out` names one file (by its extension), checked against the number of figures to make.
fn single_file(out: &Path, n_figures: usize, what: &str) -> Result<bool, String> {
    let single = out
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["pdf", "png", "svg"].contains(&e.to_ascii_lowercase().as_str()));
    if single && n_figures > 1 {
        return Err(format!(
            "--out {} is one file but this makes {n_figures} figures; give a directory, or {what}",
            out.display()
        ));
    }
    Ok(single)
}

fn significance(a: &Args, quiet: bool) -> Result<Vec<PathBuf>, String> {
    let path = crate::significance::resolve(&a.input)?;
    let sets = crate::significance::load(&path)?;
    let selected: Vec<_> = sets
        .iter()
        .filter(|s| a.sets.is_empty() || a.sets.iter().any(|w| crate::groups::wildcard(w, &s.name)))
        .filter(|s| !s.points.is_empty())
        .collect();
    if selected.is_empty() {
        let names: Vec<&str> = sets
            .iter()
            .filter(|s| !s.points.is_empty())
            .map(|s| s.name.as_str())
            .collect();
        return Err(format!(
            "--set {} matches none of: {}",
            a.sets.join(", "),
            names.join(", ")
        ));
    }
    if a.list {
        for s in &selected {
            let name = if s.name.is_empty() {
                "(one figure)"
            } else {
                &s.name
            };
            say!("{:<40} {:>3} signals", name, s.points.len());
        }
        return Ok(Vec::new());
    }
    let mut style = styles::by_name(&a.style)?;
    style.set_experiment(a.experiment);
    style.set_preset(styles::Preset::resolve(a.preset, a.experiment));
    style.set_exp_label(a.resolved_exp_label("Simulation Preliminary"));
    if let Some(p) = &a.processes {
        style.add_processes(p)?;
    }
    let out = a.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    let single = single_file(&out, selected.len(), "pick one with --set")?;
    let mut written = Vec::new();
    for s in selected {
        let canvas = style.significance(s)?;
        let path = output(&out, single, style.significance_path(&s.name, &a.format));
        canvas.save(&path, a.dpi)?;
        if !quiet {
            say!("{}", path.display());
        }
        written.push(path);
    }
    Ok(written)
}

fn cutflow2d(a: &Args, quiet: bool) -> Result<Vec<PathBuf>, String> {
    let found = crate::cutflow::resolve(&a.input)?;
    let groups_path = a.groups.clone().or(found.groups.clone()).ok_or_else(|| {
        format!(
            "no channel groups: pass --groups FILE (an FDpattern .yaml or a .toml with [[group]] and [[merge]] tables)\n  e.g. hep-fig cutflow2d {} --groups configs/FDpattern.yaml",
            a.input.display()
        )
    })?;
    let groups = Groups::load(&groups_path)?;
    let yields = crate::cutflow::load(&found.yields)?;
    let selected: Vec<_> = crate::cutflow::group(&yields, &groups)
        .into_iter()
        .filter(|g| a.only.is_empty() || a.only.iter().any(|o| crate::groups::wildcard(o, &g.name)))
        .collect();
    if selected.is_empty() {
        return Err(if a.only.is_empty() {
            format!(
                "no group of {} matches any bin of {}",
                groups_path.display(),
                found.yields.display()
            )
        } else {
            format!(
                "--group {} matches no group with bins; `hep-fig cutflow2d {} --list` shows them",
                a.only.join(", "),
                a.input.display()
            )
        });
    }
    if a.list {
        for g in &selected {
            say!(
                "{:<45} {:>3} bins {:>3} processes",
                g.name,
                g.bins.len(),
                g.processes.len()
            );
        }
        return Ok(Vec::new());
    }
    let lumi = a.lumi.or(found.lumi).ok_or_else(|| {
        format!(
            "the luminosity is not known: pass --lumi N (fb^-1; it is only written in the colour-axis title)\n  e.g. hep-fig cutflow2d {} --lumi <fb^-1>",
            a.input.display()
        )
    })?;
    let mut style = styles::by_name(&a.style)?;
    style.set_experiment(a.experiment);
    style.set_preset(styles::Preset::resolve(a.preset, a.experiment));
    style.set_exp_label(a.resolved_exp_label("Preliminary"));
    if let Some(p) = &a.processes {
        style.add_processes(p)?;
    }
    let tables: Vec<_> = selected
        .iter()
        .flat_map(|g| {
            a.modes.iter().filter_map(|&m| {
                g.table_with_options(
                    m,
                    yields.has_data,
                    crate::cutflow::Summation::Plain,
                    &a.signals,
                    &a.sum_rows,
                )
            })
        })
        .collect();
    if tables.is_empty() {
        return Err("no tables to make (Zbi is not made when the input has data)".into());
    }
    let out = a.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    let single = single_file(&out, tables.len(), "pick one with --group and --mode")?;
    let mut written = Vec::new();
    for t in &tables {
        let canvas = style.cutflow2d(t, lumi)?;
        let path = output(
            &out,
            single,
            style.cutflow2d_path(&t.group, t.mode.name(), &a.format),
        );
        canvas.save(&path, a.dpi)?;
        if !quiet {
            say!("{}", path.display());
        }
        written.push(path);
    }
    Ok(written)
}

/// Execute `hep-fig` with CLI arguments (excluding `argv[0]`), printing written paths to stdout.
pub fn run(args: &[String]) -> Result<(), String> {
    run_collect(args, false).map(|_| ())
}

/// Execute `hep-fig` with CLI arguments, returning all written file paths (suppressing stdout path
/// printing when `quiet` is true).
pub fn run_collect(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let help = args.iter().any(|a| a == "-h" || a == "--help");
    let (figure, rest) = match args.split_first() {
        Some(x) => x,
        None => {
            print!("{HELP}");
            return Ok(Vec::new());
        }
    };
    match (figure.as_str(), help) {
        ("yields3d", _) => {
            return Err("yields3d is replaced by hep-fig yields-report, which reads run folders; see hep-fig yields-report --help".into());
        }
        ("significance", true) => {
            print!("{HELP_SIGNIFICANCE}");
            return Ok(Vec::new());
        }
        ("cutflow2d", true) => {
            print!("{HELP_CUTFLOW}");
            return Ok(Vec::new());
        }
        ("impacts", true) => {
            print!("{}", cmd::impacts::HELP);
            return Ok(Vec::new());
        }
        ("limits", true) => {
            print!("{}", cmd::limits::HELP);
            return Ok(Vec::new());
        }
        ("zscore", true) => {
            print!("{}", cmd::zscore::HELP);
            return Ok(Vec::new());
        }
        ("tables", true) => {
            print!("{}", cmd::tables::HELP);
            return Ok(Vec::new());
        }
        ("yields-report", true) => {
            print!("{}", cmd::yields_report::HELP);
            return Ok(Vec::new());
        }
        ("points", true) => {
            print!("{}", cmd::points::HELP);
            return Ok(Vec::new());
        }
        ("schema", true) => {
            print!("{}", cmd::plots::HELP_SCHEMA);
            return Ok(Vec::new());
        }
        (k, true) if cmd::plots::PLOT_NAMES.contains(&k) => {
            print!("{}", cmd::plots::help_for(k));
            return Ok(Vec::new());
        }
        (_, true) => {
            print!("{HELP}");
            return Ok(Vec::new());
        }
        _ => {}
    }
    if figure == "-V" || figure == "--version" {
        say!("hep-fig {}", env!("CARGO_PKG_VERSION"));
        return Ok(Vec::new());
    }
    if figure == "licences" || figure == "licenses" {
        for text in [
            include_str!("../LICENSE"),
            include_str!("../NOTICE"),
            include_str!("../assets/fonts/GUST-FONT-LICENSE.txt"),
            include_str!("../assets/fonts/LPPL-1.3c.txt"),
            include_str!("../assets/fonts/LICENSE_LIBERATION"),
            include_str!("../assets/metrics/readme.txt"),
        ] {
            print!("{}\n\n", text.trim_end());
        }
        return Ok(Vec::new());
    }
    if figure == "groups" {
        let [file] = rest else {
            return Err("usage: hep-fig groups <FDpattern.yaml or groups.toml>".into());
        };
        print!("{}", Groups::load(Path::new(file))?.to_toml());
        return Ok(Vec::new());
    }
    match figure.as_str() {
        "significance" => return significance(&parse(rest)?, quiet),
        "cutflow2d" => return cutflow2d(&parse(rest)?, quiet),
        "impacts" => return cmd::impacts::run(rest, quiet),
        "limits" => return cmd::limits::run(rest, quiet),
        "zscore" => return cmd::zscore::run(rest, quiet),
        "tables" => return cmd::tables::run(rest, quiet),
        "yields-report" => return cmd::yields_report::run(rest, quiet),
        "points" => return cmd::points::run(rest, quiet),
        "schema" => {
            cmd::plots::run_schema(rest)?;
            return Ok(Vec::new());
        }
        k if cmd::plots::PLOT_NAMES.contains(&k) => return cmd::plots::run(k, rest, quiet),
        "stack" => {}
        _ => {
            return Err(format!(
                "unknown figure '{figure}': run `hep-fig --help` or `hep-fig schema` to list supported figures"
            ))
        }
    }
    let a = parse(rest)?;
    let (source, found_groups) = resolve(&a.input)?;
    let labels = match &a.labels {
        Some(path) => StackLabels::load(path)?,
        None => Vec::new(),
    };
    let (groups, groups_path) = match (a.groups.clone().or(found_groups), &a.labels) {
        (Some(path), _) => (Groups::load(&path)?, path),
        (None, Some(path)) => {
            let figure = |(name, l): &(String, StackLabels)| Pattern {
                name: name.clone(),
                include: l.channels.clone(),
                exclude: Vec::new(),
            };
            (Groups { groups: labels.iter().map(figure).collect(), merges: Vec::new() }, path.clone())
        }
        (None, None) => {
            return Err(format!(
                "no channel groups: pass --groups FILE (an FDpattern .yaml or a .toml with [[group]] and [[merge]] tables)\n  e.g. hep-fig stack {} --groups configs/FDpattern.yaml",
                a.input.display()
            ))
        }
    };
    let mut style = styles::by_name(&a.style)?;
    style.set_experiment(a.experiment);
    style.set_preset(styles::Preset::resolve(a.preset, a.experiment));
    style.set_exp_label(a.resolved_exp_label("Preliminary"));
    if let Some(p) = &a.processes {
        style.add_processes(p)?;
    }
    let shapes = shapes::load(&source, &a.fits)?;
    let selected: Vec<_> = groups
        .assign(&shapes.channels)
        .into_iter()
        .filter(|(g, _)| {
            a.only.is_empty() || a.only.iter().any(|o| crate::groups::wildcard(o, &g.name))
        })
        .collect();
    if selected.is_empty() {
        return Err(if a.only.is_empty() {
            format!(
                "no group of {} matches any channel of {}",
                groups_path.display(),
                source.display()
            )
        } else {
            format!(
                "--group {} matches no group with channels; `hep-fig stack {} --list` shows them",
                a.only.join(", "),
                a.input.display()
            )
        });
    }
    if a.list {
        for (g, ch) in &selected {
            say!("{:<45} {:>3} channels", g.name, ch.len());
        }
        return Ok(Vec::new());
    }
    let n_figures = selected.len() * a.fits.len();
    let out = a.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    let single_ext = out
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| ["pdf", "png", "svg"].contains(&e.as_str()));
    if single_ext.is_some() && n_figures > 1 {
        return Err(format!(
            "--out {} is one file but this makes {n_figures} figures ({} groups x {} fits); give a directory, or pick one with --group and --fit",
            out.display(),
            selected.len(),
            a.fits.len()
        ));
    }
    let mut written = Vec::new();
    for &fit in &a.fits {
        let f = shapes
            .fit(fit)
            .ok_or(format!("{}: no {fit}", source.display()))?;
        for (g, channels) in &selected {
            let given = labels
                .iter()
                .find(|(name, _)| *name == g.name)
                .map(|(_, l)| l);
            let mut channels = channels.clone();
            match given {
                Some(l) => {
                    let (mut listed, mut found) = (l.channels.clone(), channels.clone());
                    listed.sort();
                    found.sort();
                    if listed != found {
                        return Err(format!(
                            "figure {}: the labels file lists {} channels, and the input has {} of this group; the two must be the same channels",
                            g.name,
                            listed.len(),
                            found.len()
                        ));
                    }
                    channels = l.channels.clone();
                }
                None => style.order_channels(&mut channels),
            }
            let stack = stack::build_with_signals(f, &channels, &groups.merges, &a.signals);
            let figure = StackFigure {
                group: g,
                all_groups: &groups.groups,
                labels: given,
                fit,
                stack,
            };
            let canvas = style.stack(&figure)?;
            let path = match &single_ext {
                Some(_) => out.clone(),
                None => out.join(style.stack_path(&g.name, fit, &a.format)),
            };
            canvas.save(&path, a.dpi)?;
            if !quiet {
                say!("{}", path.display());
            }
            written.push(path);
        }
    }
    Ok(written)
}
