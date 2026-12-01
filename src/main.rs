//! The `hep-fig` command line.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod cmd;

use hep_fig::groups::{Groups, Pattern};
use hep_fig::shapes::{self, fit_name};
use hep_fig::stack;
use hep_fig::styles::{self, StackFigure, StackLabels};

const HELP: &str = "\
hep-fig: publication figures for fits, without ROOT

usage:
  hep-fig stack <input> [options]          stack plots, one per channel group and fit
  hep-fig significance <input> [options]   expected significance per signal (PlotSignificances)
  hep-fig cutflow2d <input> [options]      2D yield tables, six per channel group (PlotYields)
  hep-fig impacts <input> [options]        nuisance impacts and pulls (Combine's plotImpacts.py, or CascadesCombine's
                                          own impacts macro with --style custom)
  hep-fig limits <input> [options]         expected limits over the mass plane (PlotLimitJSON.C)
  hep-fig zscore <input> [options]         post-fit z-score distributions (PlotZscore.C)
  hep-fig tables <yields.json> [options]   cascades_yields' yield tables (plot_yields.py --style derek --sum-col)
  hep-fig points <spec.json> [options]     cascades_yields' significance points of one or more fits
  hep-fig groups <groups file>             print a groups file (FDpattern .yaml or .toml) as TOML
  hep-fig licences                         the licence of hep-fig and those of the fonts, metrics and data it carries

`hep-fig <figure> --help` shows that figure's inputs and options.

stack: <input> is one of
  fitDiagnostics.Test.root      a Combine FitDiagnostics file (--saveShapes)
  diagnostics.json              combine-fit's output (`combine-fit diagnostics <card> --out DIR`)
  DIR                           a combine-fit --out directory (uses DIR/diagnostics.json), or a
                                CascadesCombine run directory (uses datacards/*/fitDiagnostics.Test.root
                                and configs/*FDpattern*.yaml)

options:
  --groups FILE     channel groups and process merges: CascadesCombine's FDpattern .yaml, or .toml with
                    [[group]] name/include/exclude and [[merge]] name/include/exclude (one figure per group)
  --fit LIST        which fits to draw: prefit, fit_b, fit_s, comma separated (default: prefit,fit_b)
  --labels FILE     the tick labels, brackets and heading of each figure, given outright instead of read from the
                    channel names (JSON; see the README). Without --groups, its figures are the groups
  --group NAME      draw only this group (repeatable; * and ? wildcards)
  --style NAME      the look (default: ku, CascadesCombine's FitDiagnostics stack plots)
  --out PATH        a directory (default: plots), written as <group>/can_stack_shapes_<fit>_<group>.<ext>
                    like the framework; or a single file (.pdf, .png, .svg) when exactly one figure is made
  --format EXT      file type inside an --out directory: pdf (default), png or svg
  --dpi N           PNG resolution (default 200)
  --processes FILE  extra or changed legend labels and colours (TOML, the layout of the style's own table;
                    see src/styles/ku/processes.toml)
  --list            list the groups that have channels and stop
  -h, --help        this help

examples:
  hep-fig stack run_dir/datacards/SIG/fitDiagnostics.Test.root --groups run_dir/configs/FDpattern.yaml --out plots
  hep-fig stack combine_fit_out/diagnostics.json --groups groups.toml --fit fit_b --format png --out plots
  hep-fig stack run_dir --group Run2_4L_Silver --fit prefit --out 4L_prefit.pdf
  hep-fig groups run_dir/configs/FDpattern.yaml > groups.toml
";

const HELP_SIGNIFICANCE: &str = "\
hep-fig significance <input> [options]: the expected significance of each signal, as CascadesCombine's
PlotSignificances.x draws it

<input> is one of
  RUN_DIR                       a CascadesCombine run directory (uses its Significance_datacards.txt)
  Significance_datacards.txt    `<signal> <Z>` lines (the first 20 are read, like the framework)
  significance.json             combine-fit's `combine-fit significance ... --json` output: {signal: {significance, ..}}
  significance_full.json        cascades_yields' file: one figure per combination and run
  SIGNIFICANCE.md               cascades_yields' table: one figure per combination and run
  RESULTS_DIR                   a cascades_yields rvr_results directory (uses significance_full.json)

options:
  --out PATH        a directory (default: plots), written as Significance.<ext> (Significance_<combination>_<run>
                    for cascades_yields' files); or a single file (.pdf, .png, .svg) when exactly one figure is made
  --set NAME        only this combination and run, e.g. \"All regions Run3\" (repeatable; * and ? wildcards)
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)
  --style NAME      the look (default: ku)
  --processes FILE  your own axis labels (TOML: [process.\"<signal>\"] label = \"...\"), e.g. to name signals
  --list            list the figures the input has and stop

examples:
  hep-fig significance run_dir --out plots
  hep-fig significance combine_fit_significance.json --out Significance.pdf
  hep-fig significance regionsets/zach_original/rvr_results --set \"All regions Run3\" --out allregions_run3.pdf
";

const HELP_CUTFLOW: &str = "\
hep-fig cutflow2d <input> [options]: per channel group, the 2D yield tables CascadesCombine's PlotYields.x draws
(yield, raw, effective, Zbi, SoverSqrtB, SoB)

<input> is one of
  RUN_DIR                a CascadesCombine run directory (uses flattened.json, configs/*FDpattern*.yaml and the
                         luminosity run_combine.py gave PlotYields, from the run's *.debug log)
  flattened.json         per-bin, per-process yields: {bin: {process: {\"nominal\": [raw, yield, error]}}}
  yields_<Run>.json      cascades_yields' yields (the same layout)

options:
  --groups FILE     channel groups and process merges: an FDpattern .yaml or a groups .toml (see `hep-fig --help`)
  --lumi N          the luminosity in fb^-1 named in the colour-axis title (needed unless a run directory's log
                    has it)
  --mode LIST       which tables: yield, raw, effective, Zbi, SoverSqrtB, SoB, comma separated (default: all;
                    Zbi only without data, like the framework)
  --group NAME      only this group (repeatable; * and ? wildcards)
  --out PATH        a directory (default: plots), written as <group>_Cutflow2D_<mode>.<ext>; or a single file
                    (.pdf, .png, .svg) when exactly one table is made
  --format EXT      pdf (default), png or svg inside an --out directory
  --dpi N           PNG resolution (default 200)
  --style NAME      the look (default: ku)
  --processes FILE  your own row labels (TOML: [process.\"<name>\"] label = \"...\")
  --list            list the groups that have bins and stop

examples:
  hep-fig cutflow2d run_dir --out plots
  hep-fig cutflow2d rvr_results/yields_Run3.json --groups framework_files/Run3/FDpattern_x_run3.yaml --lumi 62 --out plots
  hep-fig cutflow2d run_dir --group 'A1_P200*' --mode yield,Zbi --format png --out tables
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
    style: String,
    out: Option<PathBuf>,
    format: String,
    dpi: f64,
    processes: Option<PathBuf>,
    list: bool,
    lumi: Option<i64>,
    modes: Vec<hep_fig::cutflow::Mode>,
    sets: Vec<String>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        input: PathBuf::new(),
        groups: None,
        labels: None,
        fits: vec!["prefit", "fit_b"],
        only: Vec::new(),
        style: "ku".into(),
        out: None,
        format: "pdf".into(),
        dpi: 200.0,
        processes: None,
        list: false,
        lumi: None,
        modes: hep_fig::cutflow::Mode::ALL.to_vec(),
        sets: Vec::new(),
    };
    let mut input = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value (see hep-fig --help)"));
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
            "--style" => a.style = value("--style")?,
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
                        hep_fig::cutflow::Mode::parse(m.trim())
                            .ok_or(format!("--mode: unknown table '{m}' (use yield, raw, effective, Zbi, SoverSqrtB, SoB)"))
                    })
                    .collect::<Result<_, _>>()?
            }
            "--set" => a.sets.push(value("--set")?),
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
    let pattern = std::fs::read_dir(input.join("configs")).ok().and_then(|entries| {
        let mut v: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains("FDpattern") && (n.ends_with(".yaml") || n.ends_with(".yml"))))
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
            roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>().join("\n  ")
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
        return Err(format!("--out {} is one file but this makes {n_figures} figures; give a directory, or {what}", out.display()));
    }
    Ok(single)
}

fn significance(a: &Args) -> Result<(), String> {
    let path = hep_fig::significance::resolve(&a.input)?;
    let sets = hep_fig::significance::load(&path)?;
    let selected: Vec<_> = sets
        .iter()
        .filter(|s| a.sets.is_empty() || a.sets.iter().any(|w| hep_fig::groups::wildcard(w, &s.name)))
        .filter(|s| !s.points.is_empty())
        .collect();
    if selected.is_empty() {
        let names: Vec<&str> = sets.iter().filter(|s| !s.points.is_empty()).map(|s| s.name.as_str()).collect();
        return Err(format!("--set {} matches none of: {}", a.sets.join(", "), names.join(", ")));
    }
    if a.list {
        for s in &selected {
            let name = if s.name.is_empty() { "(one figure)" } else { &s.name };
            say!("{:<40} {:>3} signals", name, s.points.len());
        }
        return Ok(());
    }
    let mut style = styles::by_name(&a.style)?;
    if let Some(p) = &a.processes {
        style.add_processes(p)?;
    }
    let out = a.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    let single = single_file(&out, selected.len(), "pick one with --set")?;
    for s in selected {
        let canvas = style.significance(s)?;
        let path = output(&out, single, style.significance_path(&s.name, &a.format));
        canvas.save(&path, a.dpi)?;
        say!("{}", path.display());
    }
    Ok(())
}

fn cutflow2d(a: &Args) -> Result<(), String> {
    let found = hep_fig::cutflow::resolve(&a.input)?;
    let groups_path = a.groups.clone().or(found.groups.clone()).ok_or_else(|| {
        format!(
            "no channel groups: pass --groups FILE (an FDpattern .yaml or a .toml with [[group]] and [[merge]] tables)\n  e.g. hep-fig cutflow2d {} --groups configs/FDpattern.yaml",
            a.input.display()
        )
    })?;
    let groups = Groups::load(&groups_path)?;
    let yields = hep_fig::cutflow::load(&found.yields)?;
    let selected: Vec<_> = hep_fig::cutflow::group(&yields, &groups)
        .into_iter()
        .filter(|g| a.only.is_empty() || a.only.iter().any(|o| hep_fig::groups::wildcard(o, &g.name)))
        .collect();
    if selected.is_empty() {
        return Err(if a.only.is_empty() {
            format!("no group of {} matches any bin of {}", groups_path.display(), found.yields.display())
        } else {
            format!("--group {} matches no group with bins; `hep-fig cutflow2d {} --list` shows them", a.only.join(", "), a.input.display())
        });
    }
    if a.list {
        for g in &selected {
            say!("{:<45} {:>3} bins {:>3} processes", g.name, g.bins.len(), g.processes.len());
        }
        return Ok(());
    }
    let lumi = a.lumi.or(found.lumi).ok_or_else(|| {
        format!(
            "the luminosity is not known: pass --lumi N (fb^-1; it is only written in the colour-axis title)\n  e.g. hep-fig cutflow2d {} --lumi <fb^-1>",
            a.input.display()
        )
    })?;
    let mut style = styles::by_name(&a.style)?;
    if let Some(p) = &a.processes {
        style.add_processes(p)?;
    }
    let tables: Vec<_> = selected
        .iter()
        .flat_map(|g| a.modes.iter().filter_map(|&m| g.table(m, yields.has_data)))
        .collect();
    if tables.is_empty() {
        return Err("no tables to make (Zbi is not made when the input has data)".into());
    }
    let out = a.out.clone().unwrap_or_else(|| PathBuf::from("plots"));
    let single = single_file(&out, tables.len(), "pick one with --group and --mode")?;
    for t in &tables {
        let canvas = style.cutflow2d(t, lumi)?;
        let path = output(&out, single, style.cutflow2d_path(&t.group, t.mode.name(), &a.format));
        canvas.save(&path, a.dpi)?;
        say!("{}", path.display());
    }
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    let help = args.iter().any(|a| a == "-h" || a == "--help");
    let (figure, rest) = match args.split_first() {
        Some(x) => x,
        None => {
            print!("{HELP}");
            return Ok(());
        }
    };
    match (figure.as_str(), help) {
        ("significance", true) => {
            print!("{HELP_SIGNIFICANCE}");
            return Ok(());
        }
        ("cutflow2d", true) => {
            print!("{HELP_CUTFLOW}");
            return Ok(());
        }
        ("impacts", true) => {
            print!("{}", cmd::impacts::HELP);
            return Ok(());
        }
        ("limits", true) => {
            print!("{}", cmd::limits::HELP);
            return Ok(());
        }
        ("zscore", true) => {
            print!("{}", cmd::zscore::HELP);
            return Ok(());
        }
        ("tables", true) => {
            print!("{}", cmd::tables::HELP);
            return Ok(());
        }
        ("points", true) => {
            print!("{}", cmd::points::HELP);
            return Ok(());
        }
        (_, true) => {
            print!("{HELP}");
            return Ok(());
        }
        _ => {}
    }
    if figure == "-V" || figure == "--version" {
        say!("hep-fig {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if figure == "licences" || figure == "licenses" {
        // what a copy of the binary must carry: hep-fig's licence, NOTICE, and the licences of the embedded fonts and
        // font metrics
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
        return Ok(());
    }
    if figure == "groups" {
        let [file] = rest else { return Err("usage: hep-fig groups <FDpattern.yaml or groups.toml>".into()) };
        print!("{}", Groups::load(Path::new(file))?.to_toml());
        return Ok(());
    }
    match figure.as_str() {
        "significance" => return significance(&parse(rest)?),
        "cutflow2d" => return cutflow2d(&parse(rest)?),
        "impacts" => return cmd::impacts::run(rest),
        "limits" => return cmd::limits::run(rest),
        "zscore" => return cmd::zscore::run(rest),
        "tables" => return cmd::tables::run(rest),
        "points" => return cmd::points::run(rest),
        "stack" => {}
        _ => {
            return Err(format!(
                "unknown figure '{figure}': hep-fig makes `stack`, `significance`, `cutflow2d`, `impacts`, `limits`, `zscore`, `tables` and `points` figures (see hep-fig --help)"
            ))
        }
    }
    let a = parse(rest)?;
    let (source, found_groups) = resolve(&a.input)?;
    // the figures: the groups of a groups file, or, without one, the figures of the labels file
    let labels = match &a.labels {
        Some(path) => StackLabels::load(path)?,
        None => Vec::new(),
    };
    let (groups, groups_path) = match (a.groups.clone().or(found_groups), &a.labels) {
        (Some(path), _) => (Groups::load(&path)?, path),
        (None, Some(path)) => {
            let figure = |(name, l): &(String, StackLabels)| Pattern { name: name.clone(), include: l.channels.clone(), exclude: Vec::new() };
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
    if let Some(p) = &a.processes {
        style.add_processes(p)?;
    }
    let shapes = shapes::load(&source, &a.fits)?;
    let selected: Vec<_> = groups
        .assign(&shapes.channels)
        .into_iter()
        .filter(|(g, _)| a.only.is_empty() || a.only.iter().any(|o| hep_fig::groups::wildcard(o, &g.name)))
        .collect();
    if selected.is_empty() {
        return Err(if a.only.is_empty() {
            format!("no group of {} matches any channel of {}", groups_path.display(), source.display())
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
        return Ok(());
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
    for &fit in &a.fits {
        let f = shapes.fit(fit).ok_or(format!("{}: no {fit}", source.display()))?;
        for (g, channels) in &selected {
            // the channels left to right: as the labels file lists them, else in the style's order
            let given = labels.iter().find(|(name, _)| *name == g.name).map(|(_, l)| l);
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
            let stack = stack::build(f, &channels, &groups.merges);
            let figure = StackFigure { group: g, all_groups: &groups.groups, labels: given, fit, stack };
            let canvas = style.stack(&figure)?;
            let path = match &single_ext {
                Some(_) => out.clone(),
                None => out.join(style.stack_path(&g.name, fit, &a.format)),
            };
            canvas.save(&path, a.dpi)?;
            say!("{}", path.display());
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hep-fig: {e}");
            ExitCode::FAILURE
        }
    }
}
