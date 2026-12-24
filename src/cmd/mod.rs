//! The subcommands added after `stack`, `significance` and `cutflow2d`: each in its own file, sharing the output
//! options and the saving of multi-page figures here.

pub mod impacts;
pub mod limits;
pub mod plots;
pub mod points;
pub mod tables;
pub mod yields_report;
pub mod zscore;

use std::path::{Path, PathBuf};

use crate::groups::{Groups, Pattern};
use crate::plots::Experiment;
use crate::render::canvas::save_pages;
use crate::render::Canvas;
use crate::shapes::{self, fit_name};
use crate::stack;
use crate::styles::{self, Figure, Preset, StackFigure, StackLabels};

/// Print a line; a closed stdout (e.g. `| head`) is not an error.
macro_rules! say_line {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}
pub(crate) use say_line;

/// The output options every figure takes.
#[derive(Debug, Clone)]
pub struct Output {
    pub out: Option<PathBuf>,
    pub format: String,
    pub dpi: f64,
    pub style: Option<String>,
    pub preset: Option<Preset>,
}

impl Default for Output {
    fn default() -> Self {
        Output {
            out: None,
            format: "pdf".into(),
            dpi: 200.0,
            style: None,
            preset: None,
        }
    }
}

/// A subcommand's own options: (name, value), no value for flags.
pub type Options = Vec<(String, Option<String>)>;

/// Split the arguments into the input, the output options, and the rest for the subcommand.
/// `flags` are the subcommand's options that take no value.
pub fn split(
    args: &[String],
    flags: &[&str],
) -> Result<(Option<PathBuf>, Output, Options), String> {
    let mut input = None;
    let mut o = Output::default();
    let mut rest = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or(format!("{name} needs a value (see --help)"))
        };
        match arg.as_str() {
            "--out" | "-o" => o.out = Some(value("--out")?.into()),
            "--format" => {
                o.format = value("--format")?
                    .trim_start_matches('.')
                    .to_ascii_lowercase();
                if !["pdf", "png", "svg"].contains(&o.format.as_str()) {
                    return Err(format!("--format: '{}' is not pdf, png or svg", o.format));
                }
            }
            "--dpi" => {
                o.dpi = value("--dpi")?
                    .parse()
                    .map_err(|_| "--dpi needs a number".to_string())?
            }
            "--style" => o.style = Some(value("--style")?),
            "--preset" => {
                let v = value("--preset")?;
                o.preset = Some(
                    Preset::parse(&v)
                        .ok_or_else(|| format!("unknown --preset '{v}' (use ku or generic)"))?,
                );
            }
            s if flags.contains(&s) => rest.push((s.to_string(), None)),
            s if s.starts_with("--") => {
                let v = value(s)?;
                rest.push((s.to_string(), Some(v)));
            }
            s if s.starts_with('-') && s.len() > 1 => {
                return Err(format!("unknown option {s} (see --help)"))
            }
            s => {
                if input.is_some() {
                    return Err(format!("one input please; got a second one: {s}"));
                }
                input = Some(PathBuf::from(s));
            }
        }
    }
    Ok((input, o, rest))
}

/// Whether `out` names one file (by its extension).
pub fn is_file(out: &Path) -> bool {
    out.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["pdf", "png", "svg"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Save figures under `out` (a directory: `<out>/<name>.<format>`), or as the one file `out` names when there is
/// exactly one figure. Multi-page figures become one PDF, or one PNG/SVG per page. Returns the files written;
/// prints each path to stdout unless `quiet` is true.
pub fn save(
    figures: &[Figure],
    out: &Path,
    o: &Output,
    what: &str,
    quiet: bool,
) -> Result<Vec<PathBuf>, String> {
    let single = is_file(out);
    if single && figures.len() > 1 {
        return Err(format!(
            "--out {} is one file but this makes {} figures; give a directory, or {what}",
            out.display(),
            figures.len()
        ));
    }
    let mut written = Vec::new();
    for f in figures {
        let path = if single {
            out.to_path_buf()
        } else {
            out.join(format!("{}.{}", f.name.display(), o.format))
        };
        let files = save_pages(&f.pages, &path, o.dpi)?;
        if !quiet {
            for p in &files {
                say_line!("{}", p.display());
            }
        }
        written.extend(files);
    }
    Ok(written)
}

/// Resolve an experiment/status stamp for workflow subcommands.
pub(crate) fn resolve_exp_label(
    exp_label: Option<&str>,
    experiment: Option<Experiment>,
    status: Option<&str>,
    default_status: &str,
) -> Option<String> {
    if let Some(explicit) = exp_label {
        return Some(explicit.to_string());
    }
    if experiment.is_some() || status.is_some() {
        let e = experiment.unwrap_or(Experiment::Cms);
        let def = if e == Experiment::None {
            ""
        } else {
            default_status
        };
        Some(e.format_stamp(status.unwrap_or(def)))
    } else {
        None
    }
}

/// Parsed options for `stack`, `significance`, and `cutflow2d` in-memory workflow collection.
#[allow(dead_code)]
struct WorkflowArgs {
    input: PathBuf,
    groups: Option<PathBuf>,
    labels: Option<PathBuf>,
    fits: Vec<&'static str>,
    only: Vec<String>,
    signals: Vec<String>,
    sum_rows: Vec<crate::cutflow::SumRow>,
    style: String,
    preset: Option<Preset>,
    processes: Option<PathBuf>,
    list: bool,
    lumi: Option<i64>,
    modes: Vec<crate::cutflow::Mode>,
    sets: Vec<String>,
    experiment: Option<Experiment>,
    status: Option<String>,
    exp_label: Option<String>,
}

#[allow(dead_code)]
fn parse_workflow_args(args: &[String]) -> Result<WorkflowArgs, String> {
    let (input, output, rest) = split(args, &["--list"])?;
    let input = input.ok_or("missing <input> (see hep-fig <figure> --help)")?;
    let mut a = WorkflowArgs {
        input,
        groups: None,
        labels: None,
        fits: vec!["prefit", "fit_b"],
        only: Vec::new(),
        signals: Vec::new(),
        sum_rows: Vec::new(),
        style: output.style.unwrap_or_else(|| "ku".into()),
        preset: output.preset,
        processes: None,
        list: false,
        lumi: None,
        modes: crate::cutflow::Mode::ALL.to_vec(),
        sets: Vec::new(),
        experiment: None,
        status: None,
        exp_label: None,
    };
    for (k, v) in rest {
        let val = v.unwrap_or_default();
        match k.as_str() {
            "--groups" => a.groups = Some(PathBuf::from(val)),
            "--labels" => a.labels = Some(PathBuf::from(val)),
            "--fit" | "--fits" => {
                a.fits = val
                    .split(',')
                    .map(|f| {
                        fit_name(f).ok_or(format!(
                            "--fit: unknown fit '{f}' (use prefit, fit_b or fit_s)"
                        ))
                    })
                    .collect::<Result<_, _>>()?;
            }
            "--group" => a.only.push(val),
            "--signal" => a.signals.push(val),
            "--sum-row" => a.sum_rows.push(crate::cutflow::SumRow::parse(&val)?),
            "--processes" => a.processes = Some(PathBuf::from(val)),
            "--list" => a.list = true,
            "--lumi" => {
                let n: f64 = val
                    .parse()
                    .map_err(|_| format!("--lumi needs a number (fb^-1), got '{val}'"))?;
                a.lumi = Some(n.trunc() as i64);
            }
            "--mode" | "--modes" => {
                a.modes = val
                    .split(',')
                    .map(|m| {
                        crate::cutflow::Mode::parse(m.trim()).ok_or(format!(
                            "--mode: unknown table '{m}' (use yield, raw, effective, Zbi, SoverSqrtB, SoB)"
                        ))
                    })
                    .collect::<Result<_, _>>()?;
            }
            "--set" => a.sets.push(val),
            "--experiment" | "--exp" => {
                a.experiment = Some(Experiment::parse(&val).ok_or_else(|| {
                    format!(
                        "unknown --experiment '{val}' (use cms, atlas, lhcb, alice, dune, none)"
                    )
                })?);
            }
            "--status" => a.status = Some(val),
            "--exp-label" | "--cms-label" => a.exp_label = Some(val),
            other => return Err(format!("unknown option {other} (see hep-fig --help)")),
        }
    }
    Ok(a)
}

/// Resolve a `stack` input path to `(shapes_file, optional_groups_file)`.
#[allow(dead_code)]
fn resolve_stack_input(input: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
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

/// Render `hep-fig stack` arguments directly into in-memory [`Canvas`] pages without writing files.
#[allow(dead_code)]
pub fn collect_stack_canvases(args: &[String]) -> Result<Vec<Canvas>, String> {
    let a = parse_workflow_args(args)?;
    if a.list {
        return Err("--list is a CLI inspection flag and does not render figures".into());
    }
    let (source, found_groups) = resolve_stack_input(&a.input)?;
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
    style.set_preset(Preset::resolve(a.preset, a.experiment));
    style.set_exp_label(resolve_exp_label(
        a.exp_label.as_deref(),
        a.experiment,
        a.status.as_deref(),
        "Preliminary",
    ));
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
    let mut pages = Vec::new();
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
            let st = stack::build_with_signals(f, &channels, &groups.merges, &a.signals);
            let figure = StackFigure {
                group: g,
                all_groups: &groups.groups,
                labels: given,
                fit,
                stack: st,
            };
            pages.push(style.stack(&figure)?);
        }
    }
    Ok(pages)
}

/// Render `hep-fig significance` arguments directly into in-memory [`Canvas`] pages without writing files.
#[allow(dead_code)]
pub fn collect_significance_canvases(args: &[String]) -> Result<Vec<Canvas>, String> {
    let a = parse_workflow_args(args)?;
    if a.list {
        return Err("--list is a CLI inspection flag and does not render figures".into());
    }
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
    let mut style = styles::by_name(&a.style)?;
    style.set_experiment(a.experiment);
    style.set_preset(Preset::resolve(a.preset, a.experiment));
    style.set_exp_label(resolve_exp_label(
        a.exp_label.as_deref(),
        a.experiment,
        a.status.as_deref(),
        "Simulation Preliminary",
    ));
    if let Some(p) = &a.processes {
        style.add_processes(p)?;
    }
    let mut pages = Vec::with_capacity(selected.len());
    for s in selected {
        pages.push(style.significance(s)?);
    }
    Ok(pages)
}

/// Render `hep-fig cutflow2d` arguments directly into in-memory [`Canvas`] pages without writing files.
#[allow(dead_code)]
pub fn collect_cutflow2d_canvases(args: &[String]) -> Result<Vec<Canvas>, String> {
    let a = parse_workflow_args(args)?;
    if a.list {
        return Err("--list is a CLI inspection flag and does not render figures".into());
    }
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
    let lumi = a.lumi.or(found.lumi).ok_or_else(|| {
        format!(
            "the luminosity is not known: pass --lumi N (fb^-1; it is only written in the colour-axis title)\n  e.g. hep-fig cutflow2d {} --lumi <fb^-1>",
            a.input.display()
        )
    })?;
    let mut style = styles::by_name(&a.style)?;
    style.set_experiment(a.experiment);
    style.set_preset(Preset::resolve(a.preset, a.experiment));
    style.set_exp_label(resolve_exp_label(
        a.exp_label.as_deref(),
        a.experiment,
        a.status.as_deref(),
        "Preliminary",
    ));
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
    let mut pages = Vec::with_capacity(tables.len());
    for t in &tables {
        pages.push(style.cutflow2d(t, lumi)?);
    }
    Ok(pages)
}

/// Render any Combine/ROOT workflow command (`stack`, `limits`, `impacts`, `tables`, `cutflow2d`,
/// `significance`, `zscore`, `points`, or `yields-report`) directly into in-memory [`Canvas`] pages without writing files.
#[allow(dead_code)]
pub fn render_workflow(kind: &str, args: &[String]) -> Result<Vec<Canvas>, String> {
    let pages = match kind.trim().to_ascii_lowercase().as_str() {
        "stack" => collect_stack_canvases(args)?,
        "limits" => limits::collect_canvases(args)?,
        "impacts" => impacts::collect_canvases(args)?,
        "tables" => tables::collect_canvases(args)?,
        "cutflow2d" => collect_cutflow2d_canvases(args)?,
        "significance" => collect_significance_canvases(args)?,
        "zscore" => zscore::collect_canvases(args)?,
        "points" => points::collect_canvases(args)?,
        "yields-report" => yields_report::collect_canvases(args)?,
        other => {
            return Err(format!(
                "unknown workflow '{other}' (expected one of: stack, limits, impacts, tables, cutflow2d, significance, zscore, points, yields-report)"
            ))
        }
    };
    if pages.is_empty() {
        return Err(format!("workflow '{kind}' produced no pages"));
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    fn input(name: &str) -> String {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("docs/examples/inputs")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn render_workflow_in_memory_for_all_eight_commands() {
        // 1. stack: both KU classic and ATLAS generic (in memory, zero temp files!)
        let stack_ku = render_workflow(
            "stack",
            &s(&[
                &input("diagnostics.json"),
                "--labels",
                &input("stack_labels.json"),
                "--processes",
                &input("processes.toml"),
                "--fit",
                "fit_b",
                "--preset",
                "ku",
            ]),
        )
        .unwrap();
        assert_eq!(stack_ku.len(), 1);
        assert!(stack_ku[0].svg().contains(">SM total<"));

        let stack_atlas = render_workflow(
            "stack",
            &s(&[
                &input("diagnostics.json"),
                "--labels",
                &input("stack_labels.json"),
                "--processes",
                &input("processes.toml"),
                "--fit",
                "fit_b",
                "--experiment",
                "atlas",
                "--preset",
                "generic",
            ]),
        )
        .unwrap();
        assert_eq!(stack_atlas.len(), 1);
        let atlas_svg = stack_atlas[0].svg();
        assert!(atlas_svg.contains(">ATLAS<") && !atlas_svg.contains(">SM total<"));
        assert!(stack_atlas[0]
            .to_png(120.0)
            .unwrap()
            .starts_with(b"\x89PNG"));

        // 2. impacts: multi-page in-memory PyFigure return!
        let imp_pages = render_workflow(
            "impacts",
            &s(&[
                &input("impacts.json"),
                "--per-page",
                "2",
                "--experiment",
                "atlas",
                "--preset",
                "generic",
            ]),
        )
        .unwrap();
        assert!(
            imp_pages.len() >= 2,
            "expected multi-page impacts, got {}",
            imp_pages.len()
        );
        assert!(imp_pages[0].svg().contains(">ATLAS<"));

        // 3. limits: 2 pages (can_MC and can_dM) in memory with ATLAS theme
        let lim_pages = render_workflow(
            "limits",
            &s(&[
                &input("limits.json"),
                "--xsec",
                &input("xsec.csv"),
                "--experiment",
                "atlas",
                "--preset",
                "generic",
            ]),
        )
        .unwrap();
        assert_eq!(lim_pages.len(), 2);
        assert!(lim_pages[0].svg().contains(">ATLAS<"));

        // 4. tables: in-memory auto-contrast generic table
        let tab_pages = render_workflow(
            "tables",
            &s(&[
                &input("yields.json"),
                "--tables",
                &input("cutflow_groups.toml"),
                "--labels",
                &input("table_labels.json"),
                "--lumi",
                "138",
                "--mode",
                "yield",
                "--experiment",
                "atlas",
                "--preset",
                "generic",
            ]),
        )
        .unwrap();
        assert_eq!(tab_pages.len(), 1);
        assert!(!tab_pages[0].svg().contains("#ff0000"));

        // 5. cutflow2d: in-memory auto-contrast generic cutflow
        let cf_pages = render_workflow(
            "cutflow2d",
            &s(&[
                &input("yields.json"),
                "--groups",
                &input("cutflow_groups.toml"),
                "--lumi",
                "138",
                "--mode",
                "yield",
                "--preset",
                "generic",
            ]),
        )
        .unwrap();
        assert_eq!(cf_pages.len(), 1);
        assert!(!cf_pages[0].svg().contains("#ff0000"));

        // 6. significance
        let sig_pages = render_workflow(
            "significance",
            &s(&[
                &input("significance.json"),
                "--experiment",
                "atlas",
                "--preset",
                "generic",
            ]),
        )
        .unwrap();
        assert_eq!(sig_pages.len(), 1);
        assert!(sig_pages[0].svg().contains(">ATLAS<"));

        // 7. zscore
        let zs_pages = render_workflow(
            "zscore",
            &s(&[
                &input("zscore.root"),
                "--hist",
                "histz",
                "--experiment",
                "atlas",
                "--preset",
                "generic",
            ]),
        )
        .unwrap();
        assert_eq!(zs_pages.len(), 1);
        assert!(zs_pages[0].svg().contains(">ATLAS<"));

        // 8. points (no --out required in memory!)
        let pt_pages = render_workflow(
            "points",
            &s(&[
                &input("points_spec.json"),
                "--experiment",
                "atlas",
                "--preset",
                "generic",
            ]),
        )
        .unwrap();
        assert_eq!(pt_pages.len(), 1);
        assert!(pt_pages[0].svg().contains(">ATLAS<"));

        // Optional visual verification dumps
        if let Ok(dir) = std::env::var("HEP_FIG_VERIFY_DIR") {
            let dir = Path::new(&dir);
            let _ = std::fs::create_dir_all(dir);
            stack_ku[0]
                .save(&dir.join("workflow_stack_ku.png"), 160.0)
                .unwrap();
            stack_atlas[0]
                .save(&dir.join("workflow_stack_atlas_generic.png"), 160.0)
                .unwrap();
            lim_pages[0]
                .save(&dir.join("workflow_limits_atlas_generic.png"), 160.0)
                .unwrap();
            tab_pages[0]
                .save(&dir.join("workflow_tables_atlas_generic.png"), 160.0)
                .unwrap();
        }
    }
}
