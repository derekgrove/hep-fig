//! `hep-fig stack`, `significance` and `cutflow2d`: the figures drawn per group of channels, or per set of signals.
//! They share one set of options.

use std::path::{Path, PathBuf};

use super::{is_wanted, say, CommandLine, Output, Stamp, Target};
use crate::cutflow::{self, Mode, SumRow, Summation};
use crate::groups::{Groups, Pattern};
use crate::render::Canvas;
use crate::shapes::{self, fit_name};
use crate::significance as significances;
use crate::stack;
use crate::styles::{Figure, StackFigure, StackLabels, Style};

pub const HELP_SIGNIFICANCE: &str = "\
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

pub const HELP_CUTFLOW: &str = "\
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

struct Args {
    command: &'static str,
    input: PathBuf,
    output: Output,
    stamp: Stamp,
    groups: Option<PathBuf>,
    labels: Option<PathBuf>,
    fits: Vec<&'static str>,
    only: Vec<String>,
    signals: Vec<String>,
    sum_rows: Vec<SumRow>,
    processes: Option<PathBuf>,
    list: bool,
    lumi: Option<i64>,
    modes: Vec<Mode>,
    sets: Vec<String>,
}

impl Args {
    fn parse(command: &'static str, args: &[String], target: &Target) -> Result<Args, String> {
        let help = format!("hep-fig {command} --help");
        let mut line = CommandLine::new(args, &help);
        let mut stamp = Stamp::default();
        let (mut groups, mut labels, mut processes, mut lumi) = (None, None, None, None);
        let (mut only, mut signals, mut sets) = (Vec::new(), Vec::new(), Vec::new());
        let mut sum_rows = Vec::new();
        let mut fits = vec!["prefit", "fit_b"];
        let mut modes = Mode::ALL.to_vec();
        let mut list = false;
        while let Some(option) = line.next_option()? {
            match option {
                "--groups" => groups = Some(line.path()?),
                "--labels" => labels = Some(line.path()?),
                "--fit" | "--fits" => fits = parse_fits(&line.value()?)?,
                "--group" => only.push(line.value()?),
                "--signal" => signals.push(line.value()?),
                "--sum-row" => sum_rows.push(SumRow::parse(&line.value()?)?),
                "--processes" => processes = Some(line.path()?),
                "--list" => list = true,
                "--lumi" => lumi = Some(line.lumi()?.trunc() as i64),
                "--mode" | "--modes" => modes = line.modes()?,
                "--set" => sets.push(line.value()?),
                _ if stamp.take(option, &mut line)? => {}
                _ => return Err(line.unknown()),
            }
        }
        let input = line.input("<input>")?;
        if list {
            target.check_list()?;
        }
        Ok(Args {
            command,
            input,
            output: line.output,
            stamp,
            groups,
            labels,
            fits,
            only,
            signals,
            sum_rows,
            processes,
            list,
            lumi,
            modes,
            sets,
        })
    }

    /// The style, with the stamp and the process table of the command line. In files, `--experiment none` keeps the
    /// default status.
    fn style(&self, default_status: &str, target: &Target) -> Result<Box<dyn Style>, String> {
        let mut style = self.stamp.style(&self.output, "ku")?;
        style.set_exp_label(match target {
            Target::Files { .. } => self.stamp.text_with_status(default_status),
            Target::Memory(_) => self.stamp.text(default_status),
        });
        if let Some(path) = &self.processes {
            style.add_processes(path)?;
        }
        Ok(style)
    }

    /// Save one figure whose path the style chose, for the case that `--out` is a directory.
    fn save(&self, canvas: Canvas, path: PathBuf, target: &mut Target) -> Result<(), String> {
        let figure = Figure {
            name: path.with_extension(""),
            pages: vec![canvas],
        };
        target.save(vec![figure], &self.output.path(), &self.output, "")
    }

    fn no_groups(&self) -> String {
        let command = self.command;
        format!(
            "no channel groups: pass --groups FILE (an FDpattern .yaml or a .toml with [[group]] and [[merge]] tables)\n  e.g. hep-fig {command} {} --groups configs/FDpattern.yaml",
            self.input.display()
        )
    }

    /// The complaint when no group of the file `groups` has a `member` (channel or bin) of `source`.
    fn no_match(&self, groups: &Path, member: &str, source: &Path) -> String {
        if self.only.is_empty() {
            let (groups, source) = (groups.display(), source.display());
            return format!("no group of {groups} matches any {member} of {source}");
        }
        format!(
            "--group {} matches no group with {member}s; `hep-fig {} {} --list` shows them",
            self.only.join(", "),
            self.command,
            self.input.display()
        )
    }
}

fn parse_fits(list: &str) -> Result<Vec<&'static str>, String> {
    list.split(',')
        .map(|fit| {
            fit_name(fit)
                .ok_or_else(|| format!("--fit: unknown fit '{fit}' (use prefit, fit_b or fit_s)"))
        })
        .collect()
}

pub fn significance(args: &[String], target: &mut Target) -> Result<(), String> {
    let a = Args::parse("significance", args, target)?;
    let mut sets = significances::load(&significances::resolve(&a.input)?)?;
    sets.retain(|set| !set.points.is_empty());
    let selected: Vec<_> = sets
        .iter()
        .filter(|set| is_wanted(&a.sets, &set.name))
        .collect();
    if selected.is_empty() {
        let names: Vec<&str> = sets.iter().map(|set| set.name.as_str()).collect();
        return Err(format!(
            "--set {} matches none of: {}",
            a.sets.join(", "),
            names.join(", ")
        ));
    }
    if a.list {
        for set in selected {
            let name = match set.name.as_str() {
                "" => "(one figure)",
                name => name,
            };
            say(format_args!("{name:<40} {:>3} signals", set.points.len()));
        }
        return Ok(());
    }
    let style = a.style("Simulation Preliminary", target)?;
    let count = selected.len();
    let figures = format_args!("{count} figures");
    target.check_count(count, figures, &a.output.path(), "pick one with --set")?;
    for set in selected {
        let path = style.significance_path(&set.name, &a.output.format);
        a.save(style.significance(set)?, path, target)?;
    }
    Ok(())
}

pub fn cutflow2d(args: &[String], target: &mut Target) -> Result<(), String> {
    let a = Args::parse("cutflow2d", args, target)?;
    let found = cutflow::resolve(&a.input)?;
    let groups_path = a.groups.as_ref().or(found.groups.as_ref());
    let groups_path = groups_path.ok_or_else(|| a.no_groups())?;
    let groups = Groups::load(groups_path)?;
    let yields = cutflow::load(&found.yields)?;
    let mut selected = cutflow::group(&yields, &groups);
    selected.retain(|group| is_wanted(&a.only, &group.name));
    if selected.is_empty() {
        return Err(a.no_match(groups_path, "bin", &found.yields));
    }
    if a.list {
        for group in &selected {
            let (bins, processes) = (group.bins.len(), group.processes.len());
            say(format_args!(
                "{:<45} {bins:>3} bins {processes:>3} processes",
                group.name
            ));
        }
        return Ok(());
    }
    let lumi = a.lumi.or(found.lumi).ok_or_else(|| {
        format!(
            "the luminosity is not known: pass --lumi N (fb^-1; it is only written in the colour-axis title)\n  e.g. hep-fig cutflow2d {} --lumi <fb^-1>",
            a.input.display()
        )
    })?;
    let style = a.style("Preliminary", target)?;
    let mut tables = Vec::new();
    for group in &selected {
        tables.extend(a.modes.iter().filter_map(|&mode| {
            let summation = Summation::Plain;
            group.table_with_options(mode, yields.has_data, summation, &a.signals, &a.sum_rows)
        }));
    }
    if tables.is_empty() {
        return Err("no tables to make (Zbi is not made when the input has data)".into());
    }
    let count = tables.len();
    let figures = format_args!("{count} figures");
    target.check_count(
        count,
        figures,
        &a.output.path(),
        "pick one with --group and --mode",
    )?;
    for table in &tables {
        let path = style.cutflow2d_path(&table.group, table.mode.name(), &a.output.format);
        a.save(style.cutflow2d(table, lumi)?, path, target)?;
    }
    Ok(())
}

pub fn stack(args: &[String], target: &mut Target) -> Result<(), String> {
    let a = Args::parse("stack", args, target)?;
    let (source, found_groups) = resolve_shapes(&a.input)?;
    let labels = match &a.labels {
        Some(path) => StackLabels::load(path)?,
        None => Vec::new(),
    };
    let (groups, groups_path) = match (a.groups.clone().or(found_groups), &a.labels) {
        (Some(path), _) => (Groups::load(&path)?, path),
        (None, Some(path)) => (groups_of(&labels), path.clone()),
        (None, None) => return Err(a.no_groups()),
    };
    let style = a.style("Preliminary", target)?;
    let shapes = shapes::load(&source, &a.fits)?;
    let mut selected = groups.assign(&shapes.channels);
    selected.retain(|(group, _)| is_wanted(&a.only, &group.name));
    if selected.is_empty() {
        return Err(a.no_match(&groups_path, "channel", &source));
    }
    if a.list {
        for (group, channels) in &selected {
            say(format_args!(
                "{:<45} {:>3} channels",
                group.name,
                channels.len()
            ));
        }
        return Ok(());
    }
    let (n_groups, n_fits) = (selected.len(), a.fits.len());
    let count = n_groups * n_fits;
    let figures = format_args!("{count} figures ({n_groups} groups x {n_fits} fits)");
    target.check_count(
        count,
        figures,
        &a.output.path(),
        "pick one with --group and --fit",
    )?;
    for &fit in &a.fits {
        let yields = shapes
            .fit(fit)
            .ok_or_else(|| format!("{}: no {fit}", source.display()))?;
        for (group, channels) in &selected {
            let given = labels.iter().find(|(name, _)| *name == group.name);
            let given = given.map(|(_, labels)| labels);
            let channels = match given {
                Some(labels) => listed_channels(&group.name, labels, channels)?,
                None => {
                    let mut channels = channels.clone();
                    style.order_channels(&mut channels);
                    channels
                }
            };
            let canvas = style.stack(&StackFigure {
                group,
                all_groups: &groups.groups,
                labels: given,
                fit,
                stack: stack::build_with_signals(yields, &channels, &groups.merges, &a.signals),
            })?;
            let path = style.stack_path(&group.name, fit, &a.output.format);
            a.save(canvas, path, target)?;
        }
    }
    Ok(())
}

/// One group per figure of a labels file.
fn groups_of(labels: &[(String, StackLabels)]) -> Groups {
    let group = |(name, labels): &(String, StackLabels)| Pattern {
        name: name.clone(),
        include: labels.channels.clone(),
        exclude: Vec::new(),
    };
    Groups {
        groups: labels.iter().map(group).collect(),
        merges: Vec::new(),
    }
}

/// The channels in the order of the labels file, which must list exactly those of the input.
fn listed_channels(
    figure: &str,
    labels: &StackLabels,
    found: &[String],
) -> Result<Vec<String>, String> {
    let sorted = |channels: &[String]| {
        let mut channels = channels.to_vec();
        channels.sort();
        channels
    };
    if sorted(&labels.channels) != sorted(found) {
        return Err(format!(
            "figure {figure}: the labels file lists {} channels, and the input has {} of this group; the two must be the same channels",
            labels.channels.len(),
            found.len()
        ));
    }
    Ok(labels.channels.clone())
}

/// The shapes file and (if found) the groups file behind an input path.
fn resolve_shapes(input: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    let shown = input.display();
    if !input.exists() {
        return Err(format!("{shown}: no such file or directory"));
    }
    if input.is_file() {
        return Ok((input.to_path_buf(), None));
    }
    let json = input.join("diagnostics.json");
    if json.is_file() {
        let groups = input.join("groups.toml");
        return Ok((json, groups.is_file().then_some(groups)));
    }
    let cards = paths_in(&input.join("datacards")).into_iter();
    let mut roots: Vec<PathBuf> = cards
        .map(|card| card.join("fitDiagnostics.Test.root"))
        .filter(|root| root.is_file())
        .collect();
    match roots.len() {
        0 => Err(format!(
            "{shown}: found neither diagnostics.json nor datacards/*/fitDiagnostics.Test.root here"
        )),
        1 => {
            let configs = paths_in(&input.join("configs"));
            Ok((
                roots.remove(0),
                configs.into_iter().find(|path| is_pattern_file(path)),
            ))
        }
        _ => {
            let roots: Vec<String> = roots.iter().map(|r| r.display().to_string()).collect();
            Err(format!(
                "{shown}: several fitDiagnostics files; pass one of them:\n  {}",
                roots.join("\n  ")
            ))
        }
    }
}

/// What a directory holds, sorted; nothing if it cannot be read.
fn paths_in(directory: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(directory).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

/// `*FDpattern*.yaml`: the channel groups of a run directory.
fn is_pattern_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| {
        name.contains("FDpattern") && (name.ends_with(".yaml") || name.ends_with(".yml"))
    })
}
