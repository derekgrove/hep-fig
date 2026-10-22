//! The `hepfig` command line.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hepfig::groups::Groups;
use hepfig::shapes::{self, fit_name};
use hepfig::stack;
use hepfig::styles::{self, StackFigure};

const HELP: &str = "\
hepfig: publication figures for fits, without ROOT

usage:
  hepfig stack <input> [options]     stack plots, one per channel group and fit
  hepfig groups <groups file>        print a groups file (FDpattern .yaml or .toml) as TOML

<input> is one of
  fitDiagnostics.Test.root      a Combine FitDiagnostics file (--saveShapes)
  diagnostics.json              cardfit's output (`cardfit diagnostics <card> --out DIR`)
  DIR                           a cardfit --out directory (uses DIR/diagnostics.json), or a
                                CascadesCombine run directory (uses datacards/*/fitDiagnostics.Test.root
                                and configs/*FDpattern*.yaml)

options:
  --groups FILE     channel groups and process merges: CascadesCombine's FDpattern .yaml, or .toml with
                    [[group]] name/include/exclude and [[merge]] name/include/exclude (one figure per group)
  --fit LIST        which fits to draw: prefit, fit_b, fit_s, comma separated (default: prefit,fit_b)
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
  hepfig stack run_dir/datacards/SIG/fitDiagnostics.Test.root --groups run_dir/configs/FDpattern.yaml --out plots
  hepfig stack cardfit_out/diagnostics.json --groups groups.toml --fit fit_b --format png --out plots
  hepfig stack run_dir --group Run2_4L_Silver --fit prefit --out 4L_prefit.pdf
  hepfig groups run_dir/configs/FDpattern.yaml > groups.toml
";

struct Args {
    input: PathBuf,
    groups: Option<PathBuf>,
    fits: Vec<&'static str>,
    only: Vec<String>,
    style: String,
    out: Option<PathBuf>,
    format: String,
    dpi: f64,
    processes: Option<PathBuf>,
    list: bool,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        input: PathBuf::new(),
        groups: None,
        fits: vec!["prefit", "fit_b"],
        only: Vec::new(),
        style: "ku".into(),
        out: None,
        format: "pdf".into(),
        dpi: 200.0,
        processes: None,
        list: false,
    };
    let mut input = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value (see hepfig --help)"));
        match arg.as_str() {
            "--groups" => a.groups = Some(value("--groups")?.into()),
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
            s if s.starts_with('-') => return Err(format!("unknown option {s} (see hepfig --help)")),
            s => {
                if input.is_some() {
                    return Err(format!("one input please; got a second one: {s}"));
                }
                input = Some(PathBuf::from(s));
            }
        }
    }
    a.input = input.ok_or("missing <input>: a fitDiagnostics .root, a diagnostics.json or a directory")?;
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

fn run(args: &[String]) -> Result<(), String> {
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return Ok(());
    }
    let (figure, rest) = args.split_first().ok_or("missing figure")?;
    if figure == "groups" {
        let [file] = rest else { return Err("usage: hepfig groups <FDpattern.yaml or groups.toml>".into()) };
        print!("{}", Groups::load(Path::new(file))?.to_toml());
        return Ok(());
    }
    if figure != "stack" {
        return Err(format!("unknown figure '{figure}': hepfig makes `stack` figures (see hepfig --help)"));
    }
    let a = parse(rest)?;
    let (source, found_groups) = resolve(&a.input)?;
    let groups_path = a.groups.clone().or(found_groups).ok_or_else(|| {
        format!(
            "no channel groups: pass --groups FILE (an FDpattern .yaml or a .toml with [[group]] and [[merge]] tables)\n  e.g. hepfig stack {} --groups configs/FDpattern.yaml",
            a.input.display()
        )
    })?;
    let groups = Groups::load(&groups_path)?;
    let mut style = styles::by_name(&a.style)?;
    if let Some(p) = &a.processes {
        style.add_processes(p)?;
    }
    let shapes = shapes::load(&source, &a.fits)?;
    let assigned = groups.assign(&shapes.channels);
    let selected: Vec<_> = assigned
        .into_iter()
        .filter(|(g, _)| a.only.is_empty() || a.only.iter().any(|o| hepfig::groups::wildcard(o, &g.name)))
        .collect();
    if selected.is_empty() {
        let names: Vec<&str> = groups.groups.iter().map(|g| g.name.as_str()).collect();
        return Err(format!(
            "no group matches any channel of {}{}\n  groups in {}: {}",
            source.display(),
            if a.only.is_empty() { String::new() } else { format!(" (with --group {})", a.only.join(", ")) },
            groups_path.display(),
            names.join(", ")
        ));
    }
    if a.list {
        for (g, ch) in &selected {
            println!("{:<45} {:>3} channels", g.name, ch.len());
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
            let mut channels = channels.clone();
            style.order_channels(&mut channels);
            let figure = StackFigure { group: g, all_groups: &groups.groups, fit, stack: stack::build(f, &channels, &groups.merges) };
            let canvas = style.stack(&figure)?;
            let path = match &single_ext {
                Some(_) => out.clone(),
                None => out.join(style.stack_path(&g.name, fit, &a.format)),
            };
            canvas.save(&path, a.dpi)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hepfig: {e}");
            ExitCode::FAILURE
        }
    }
}
