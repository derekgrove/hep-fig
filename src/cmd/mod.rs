//! The subcommands, each in its own file (`stack`, `significance` and `cutflow2d` share `workflow`), and what they have
//! in common: walking the command line, the options every figure takes, and where the figures go.

pub mod impacts;
pub mod limits;
pub mod plots;
pub mod points;
pub mod tables;
pub mod workflow;
pub mod yields_report;
pub mod zscore;

use std::fmt::Display;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::cutflow::Mode;
use crate::groups::wildcard;
use crate::plots::Experiment;
use crate::render::canvas::save_pages;
use crate::render::Canvas;
use crate::styles::{self, Figure, Preset, Style};

/// Print `text`; a closed stdout (e.g. `| head`) is not an error.
pub fn print(text: impl Display) {
    let _ = write!(std::io::stdout(), "{text}");
}

/// Print a line.
pub fn say(line: impl Display) {
    print(format_args!("{line}\n"));
}

/// The output options every figure takes.
#[derive(Debug, Clone)]
pub struct Output {
    pub out: Option<PathBuf>,
    pub format: String,
    pub dpi: f64,
    pub style: Option<String>,
    pub preset: Option<Preset>,
}

impl Output {
    /// `--out`, by default the directory `plots`.
    pub fn path(&self) -> PathBuf {
        self.out.clone().unwrap_or_else(|| "plots".into())
    }
}

/// A command line, read option by option. The input and the output options are taken in passing.
pub struct CommandLine<'a> {
    args: std::slice::Iter<'a, String>,
    /// The option read last.
    option: &'a str,
    /// The command that explains the options, for error messages.
    help: &'a str,
    input: Option<PathBuf>,
    pub output: Output,
}

impl<'a> CommandLine<'a> {
    pub fn new(args: &'a [String], help: &'a str) -> Self {
        CommandLine {
            args: args.iter(),
            option: "",
            help,
            input: None,
            output: Output {
                out: None,
                format: "pdf".into(),
                dpi: 200.0,
                style: None,
                preset: None,
            },
        }
    }

    /// The next option that is the subcommand's own.
    pub fn next_option(&mut self) -> Result<Option<&'a str>, String> {
        while let Some(arg) = self.args.next() {
            self.option = arg;
            match arg.as_str() {
                "--out" | "-o" => self.output.out = Some(self.path()?),
                "--format" => {
                    let value = self.value()?;
                    let format = value.trim_start_matches('.').to_ascii_lowercase();
                    if !FORMATS.contains(&format.as_str()) {
                        return Err(format!("--format: '{format}' is not pdf, png or svg"));
                    }
                    self.output.format = format;
                }
                "--dpi" => {
                    let dpi = self.value()?.parse();
                    self.output.dpi = dpi.map_err(|_| "--dpi needs a number")?;
                }
                "--style" => self.output.style = Some(self.value()?),
                "--preset" => {
                    let name = self.value()?;
                    let preset = Preset::parse(&name);
                    self.output.preset =
                        Some(preset.ok_or_else(|| {
                            format!("unknown --preset '{name}' (use ku or generic)")
                        })?);
                }
                option if option.starts_with('-') && option.len() > 1 => return Ok(Some(option)),
                _ if self.input.is_some() => {
                    return Err(format!("one input please; got a second one: {arg}"));
                }
                input => self.input = Some(input.into()),
            }
        }
        Ok(None)
    }

    /// The value of the option read last.
    pub fn value(&mut self) -> Result<String, String> {
        let value = self.args.next().cloned();
        value.ok_or_else(|| format!("{} needs a value (see {})", self.option, self.help))
    }

    pub fn path(&mut self) -> Result<PathBuf, String> {
        self.value().map(PathBuf::from)
    }

    /// The luminosity of `--lumi`.
    pub fn lumi(&mut self) -> Result<f64, String> {
        let value = self.value()?;
        let number = value.parse();
        number.map_err(|_| format!("--lumi needs a number (fb^-1), got '{value}'"))
    }

    /// The tables of `--mode`.
    pub fn modes(&mut self) -> Result<Vec<Mode>, String> {
        let known = "yield, raw, effective, Zbi, SoverSqrtB, SoB";
        let list = self.value()?;
        list.split(',')
            .map(|name| {
                Mode::parse(name.trim())
                    .ok_or_else(|| format!("--mode: unknown table '{name}' (use {known})"))
            })
            .collect()
    }

    pub fn experiment(&mut self) -> Result<Experiment, String> {
        let name = self.value()?;
        Experiment::parse(&name).ok_or_else(|| {
            format!("unknown --experiment '{name}' (use cms, atlas, lhcb, alice, dune, none)")
        })
    }

    /// The complaint about the option read last.
    pub fn unknown(&self) -> String {
        format!("unknown option {} (see {})", self.option, self.help)
    }

    /// The input; `what` it should be is said in the complaint if there is none.
    pub fn input(&self, what: &str) -> Result<PathBuf, String> {
        let input = self.input.clone();
        input.ok_or_else(|| format!("missing {what} (see {})", self.help))
    }
}

/// The options about the experiment's stamp on a figure.
#[derive(Debug, Default)]
pub struct Stamp {
    pub experiment: Option<Experiment>,
    pub status: Option<String>,
    pub label: Option<String>,
}

impl Stamp {
    /// Take the option read last, if it is one about the stamp.
    pub fn take(&mut self, option: &str, line: &mut CommandLine) -> Result<bool, String> {
        match option {
            "--experiment" | "--exp" => self.experiment = Some(line.experiment()?),
            "--status" => self.status = Some(line.value()?),
            "--exp-label" | "--cms-label" => self.label = Some(line.value()?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The stamp's text, if any of the options was given. An experiment of `none` has no default status.
    pub fn text(&self, default_status: &str) -> Option<String> {
        let default_status = match self.experiment {
            Some(Experiment::None) => "",
            _ => default_status,
        };
        self.text_with_status(default_status)
    }

    /// The same, with this default status also for `none`.
    pub fn text_with_status(&self, default_status: &str) -> Option<String> {
        if self.label.is_some() {
            return self.label.clone();
        }
        if self.experiment.is_none() && self.status.is_none() {
            return None;
        }
        let experiment = self.experiment.unwrap_or(Experiment::Cms);
        Some(experiment.format_stamp(self.status.as_deref().unwrap_or(default_status)))
    }

    /// The style of `output` (by default `default_name`), set to this experiment and the preset that goes with it.
    pub fn style(&self, output: &Output, default_name: &str) -> Result<Box<dyn Style>, String> {
        let mut style = styles::by_name(output.style.as_deref().unwrap_or(default_name))?;
        style.set_experiment(self.experiment);
        style.set_preset(Preset::resolve(output.preset, self.experiment));
        Ok(style)
    }
}

/// Whether `name` is asked for: it matches one of the wildcard patterns, or there are none.
pub fn is_wanted(patterns: &[String], name: &str) -> bool {
    patterns.is_empty() || patterns.iter().any(|pattern| wildcard(pattern, name))
}

const FORMATS: [&str; 3] = ["pdf", "png", "svg"];

/// Whether `out` names one file (by its extension).
fn is_file(out: &Path) -> bool {
    let extension = out.extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| FORMATS.contains(&e.to_ascii_lowercase().as_str()))
}

/// `<parent directory>` of an input file: the subdirectory for its figures when there are several inputs.
pub fn folder_name(file: &Path) -> PathBuf {
    let folder = file.parent().and_then(Path::file_name);
    folder.map(PathBuf::from).unwrap_or_default()
}

/// Where the figures of a command go.
pub enum Target {
    /// To files, whose paths are printed unless `quiet`.
    Files { quiet: bool, written: Vec<PathBuf> },
    /// To memory: what Python asks for.
    #[cfg_attr(not(any(test, feature = "python")), allow(dead_code))]
    Memory(Vec<Canvas>),
}

impl Target {
    pub fn files(quiet: bool) -> Self {
        let written = Vec::new();
        Target::Files { quiet, written }
    }

    /// `--list` prints, so it makes no sense for figures in memory.
    pub fn check_list(&self) -> Result<(), String> {
        match self {
            Target::Files { .. } => Ok(()),
            Target::Memory(_) => {
                Err("--list is a CLI inspection flag and does not render figures".into())
            }
        }
    }

    /// Refuse an `--out` that names one file when there are more figures, described by `figures`. `hint` is the way out
    /// besides giving a directory.
    pub fn check_count(
        &self,
        count: usize,
        figures: impl Display,
        out: &Path,
        hint: &str,
    ) -> Result<(), String> {
        if count > 1 && is_file(out) && matches!(self, Target::Files { .. }) {
            return Err(format!(
                "--out {} is one file but this makes {figures}; give a directory, or {hint}",
                out.display()
            ));
        }
        Ok(())
    }

    /// Save figures under `out` (a directory: `<out>/<name>.<format>`), or as the one file `out` names when there is
    /// exactly one.
    pub fn save(
        &mut self,
        figures: Vec<Figure>,
        out: &Path,
        output: &Output,
        hint: &str,
    ) -> Result<(), String> {
        let count = figures.len();
        self.check_count(count, format_args!("{count} figures"), out, hint)?;
        for figure in figures {
            let path = if is_file(out) {
                out.to_path_buf()
            } else {
                out.join(format!("{}.{}", figure.name.display(), output.format))
            };
            self.save_as(figure.pages, &path, output.dpi)?;
        }
        Ok(())
    }

    /// Save the pages of one figure as `path`: one PDF, or one PNG or SVG per page.
    pub fn save_as(&mut self, pages: Vec<Canvas>, path: &Path, dpi: f64) -> Result<(), String> {
        match self {
            Target::Memory(all) => all.extend(pages),
            Target::Files { quiet, written } => {
                let files = save_pages(&pages, path, dpi)?;
                if !*quiet {
                    files.iter().for_each(|file| say(file.display()));
                }
                written.extend(files);
            }
        }
        Ok(())
    }
}

/// A subcommand: takes its arguments and sends its figures to the target.
type Command = fn(&[String], &mut Target) -> Result<(), String>;

/// The commands that draw the results of fits, by name.
pub fn workflow_command(name: &str) -> Option<Command> {
    Some(match name {
        "stack" => workflow::stack,
        "significance" => workflow::significance,
        "cutflow2d" => workflow::cutflow2d,
        "impacts" => impacts::run,
        "limits" => limits::run,
        "zscore" => zscore::run,
        "tables" => tables::run,
        "points" => points::run,
        "yields-report" => yields_report::run,
        _ => return None,
    })
}

/// The pages of one of these commands, without writing files.
#[cfg(any(test, feature = "python"))]
pub fn render_workflow(kind: &str, args: &[String]) -> Result<Vec<Canvas>, String> {
    let name = kind.trim().to_ascii_lowercase();
    let command = workflow_command(&name).ok_or_else(|| {
        format!("unknown workflow '{name}' (expected one of: stack, limits, impacts, tables, cutflow2d, significance, zscore, points, yields-report)")
    })?;
    let mut target = Target::Memory(Vec::new());
    command(args, &mut target)?;
    match target {
        Target::Memory(pages) if !pages.is_empty() => Ok(pages),
        _ => Err(format!("workflow '{kind}' produced no pages")),
    }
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
