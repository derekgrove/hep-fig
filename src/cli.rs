//! Shared CLI implementation backing both the standalone `hep-fig` Rust binary and the Python
//! `hep-fig` console entry point / `hep_fig.cli(...)` API.

use std::path::{Path, PathBuf};

use crate::cmd::{self, print, say, Target};
use crate::groups::Groups;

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

/// Execute `hep-fig` with CLI arguments (excluding `argv[0]`), printing written paths to stdout.
pub fn run(args: &[String]) -> Result<(), String> {
    run_collect(args, false).map(|_| ())
}

/// Execute `hep-fig` with CLI arguments, returning all written file paths (suppressing stdout path
/// printing when `quiet` is true).
pub fn run_collect(args: &[String], quiet: bool) -> Result<Vec<PathBuf>, String> {
    let (figure, rest) = match args.split_first() {
        Some((figure, rest)) => (figure.as_str(), rest),
        None => ("--help", args),
    };
    if figure == "yields3d" {
        return Err("yields3d is replaced by hep-fig yields-report, which reads run folders; see hep-fig yields-report --help".into());
    }
    if figure == "--help" || args.iter().any(|arg| arg == "-h" || arg == "--help") {
        print(help(figure));
        return Ok(Vec::new());
    }
    let mut target = Target::files(quiet);
    match figure {
        "-V" | "--version" => say(concat!("hep-fig ", env!("CARGO_PKG_VERSION"))),
        "licences" | "licenses" => print_licences(),
        "groups" => {
            let [file] = rest else {
                return Err("usage: hep-fig groups <FDpattern.yaml or groups.toml>".into());
            };
            print(Groups::load(Path::new(file))?.to_toml());
        }
        "schema" => cmd::plots::run_schema(rest)?,
        kind if cmd::plots::PLOT_NAMES.contains(&kind) => cmd::plots::run(kind, rest, &mut target)?,
        _ => match cmd::workflow_command(figure) {
            Some(command) => command(rest, &mut target)?,
            None => {
                return Err(format!(
                    "unknown figure '{figure}': run `hep-fig --help` or `hep-fig schema` to list supported figures"
                ))
            }
        },
    }
    match target {
        Target::Files { written, .. } => Ok(written),
        Target::Memory(_) => Ok(Vec::new()),
    }
}

/// Returns help text for `figure`, falling back to the top-level CLI help (which also documents `stack`).
fn help(figure: &str) -> String {
    let text = match figure {
        "significance" => cmd::workflow::HELP_SIGNIFICANCE,
        "cutflow2d" => cmd::workflow::HELP_CUTFLOW,
        "impacts" => cmd::impacts::HELP,
        "limits" => cmd::limits::HELP,
        "zscore" => cmd::zscore::HELP,
        "tables" => cmd::tables::HELP,
        "yields-report" => cmd::yields_report::HELP,
        "points" => cmd::points::HELP,
        "schema" => cmd::plots::HELP_SCHEMA,
        kind if cmd::plots::PLOT_NAMES.contains(&kind) => return cmd::plots::help_for(kind),
        _ => HELP,
    };
    text.into()
}

fn print_licences() {
    for text in [
        include_str!("../LICENSE"),
        include_str!("../NOTICE"),
        include_str!("../assets/fonts/GUST-FONT-LICENSE.txt"),
        include_str!("../assets/fonts/LPPL-1.3c.txt"),
        include_str!("../assets/fonts/LICENSE_LIBERATION"),
        include_str!("../assets/metrics/readme.txt"),
    ] {
        print(format_args!("{}\n\n", text.trim_end()));
    }
}
