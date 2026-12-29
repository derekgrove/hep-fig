//! `hep-fig yields-report`: the options, reading the runs, and writing the page or the static figure.

use std::path::{Path, PathBuf};

use crate::render::Canvas;
use crate::yields_report::contract::{read_parts, Run};
use crate::yields_report::figure::{figure, Camera};
use crate::yields_report::{page, stack};

use super::{say, Target};

pub const HELP: &str = "\
hep-fig yields-report [LABEL=]RUN [[LABEL=]RUN ...] [options]: the yields of finished runs as one offline HTML
page with a yield table, 3D and 2D views, distributions inside the bins and, if a run has limits, the
exclusion contour

RUN is a folder with yields.json, and optionally hists.json and limits.json (each may be gzipped, .json.gz);
`hep-fig schema yields-report` shows what is in them. LABEL replaces the run's own label. Up to 9 runs with
the same bins can share a page, which then switches between them.

options:
  -o, --out FILE          .html: the page (default: yields_report.html);
                          .pdf, .png or .svg: a static 3D figure of one run
  --title TEXT            heading of the page or figure
  --contour-open          show the exclusion contour from the start (key L toggles it)
  --no-limits             leave limits.json out
  --no-hists              leave hists.json out
  --allow-mismatch eras   allow runs that cover different eras
  --theme NAME            cms_light (default), paper or slate
  --view NAME             table (default), 3d or 2d
  --show DIM=VALUE        start with this part of the bins (repeatable)
  --rows DIM              dimension of the rows
  --columns DIM           dimension of the columns, or compact for a compact grid
  --signal KEY            signal shown first
  --background NAME       split the background by process (default) or source
  --log-z                 logarithmic scale
  --match-z               the same scale for signal and background
  --yaw DEG               static figure: direction of the camera (default: 38)
  --pitch DEG             static figure: height of the camera (default: 28)
  --dpi N                 static figure: PNG resolution, 20 to 1200 (default: 200)

examples:
  hep-fig yields-report runs/current
  hep-fig yields-report Current=runs/current Tight=runs/tight --show region=2ℓ -o compare.html
  hep-fig yields-report runs/tight --rows flavour --columns met --log-z -o tight.pdf
";

/// The command line in parts.
#[derive(Default)]
struct Request {
    /// Label, if one is given, and folder
    runs: Vec<(Option<String>, PathBuf)>,
    out: Option<PathBuf>,
    options: page::Options,
    no_hists: bool,
    no_limits: bool,
    other_eras: bool,
    camera: Camera,
    dpi: Option<f64>,
    /// The last given option that only a page has, and the last one that only a static figure has
    page_only: Option<String>,
    figure_only: Option<String>,
}

fn parse(args: &[String]) -> Result<Request, String> {
    let mut request = Request::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
        let options = &mut request.options;
        match arg.as_str() {
            "-o" | "--out" => request.out = Some(value()?.into()),
            "--title" => options.title = Some(value()?),
            "--theme" => options.theme = Some(value()?),
            "--view" => options.mode = Some(value()?),
            "--background" => options.background = Some(value()?),
            "--rows" => options.rows = Some(value()?),
            "--columns" => options.columns = Some(value()?),
            "--signal" => options.signal = Some(value()?),
            "--log-z" => options.log_z = true,
            "--match-z" => options.match_z = true,
            "--contour-open" => options.contour_open = true,
            "--no-hists" => request.no_hists = true,
            "--no-limits" => request.no_limits = true,
            "--show" => {
                let text = value()?;
                let Some((dimension, value)) = text.split_once('=') else {
                    return Err(format!(
                        "--show {text}: write DIM=VALUE, for example region=SR"
                    ));
                };
                options.show.push((dimension.into(), value.into()));
            }
            "--allow-mismatch" => match value()?.as_str() {
                "eras" => request.other_eras = true,
                other => return Err(format!("--allow-mismatch {other}: only eras may differ")),
            },
            "--yaw" => request.camera.yaw = number(arg, &value()?)?,
            "--pitch" => request.camera.pitch = number(arg, &value()?)?,
            "--dpi" => {
                let dpi = number(arg, &value()?)?;
                if !(20.0..=1200.0).contains(&dpi) {
                    return Err(format!("--dpi {dpi}: choose 20 to 1200"));
                }
                request.dpi = Some(dpi);
            }
            _ if arg.starts_with('-') => {
                let known = known_options().join(", ");
                return Err(format!("unknown option {arg} (known: {known})"));
            }
            _ => request.runs.push(labelled(arg)?),
        }
        match arg.as_str() {
            "--theme" | "--view" | "--contour-open" => request.page_only = Some(arg.clone()),
            "--yaw" | "--pitch" | "--dpi" => request.figure_only = Some(arg.clone()),
            _ => {}
        }
    }
    const MOST: usize = page::RUN_COLORS.len();
    match request.runs.len() {
        0 => Err(
            "which run? Give a folder with yields.json (see hep-fig yields-report --help)".into(),
        ),
        1..=MOST => Ok(request),
        n => Err(format!("a page can hold up to {MOST} runs, not {n}")),
    }
}

/// The options that the help text explains.
fn known_options() -> Vec<&'static str> {
    let lines = HELP.lines().filter(|line| line.starts_with("  -"));
    lines
        .filter_map(|line| line.split(' ').find(|word| word.starts_with("--")))
        .collect()
}

fn number(option: &str, text: &str) -> Result<f64, String> {
    let number = text.parse().ok().filter(|number: &f64| number.is_finite());
    number.ok_or(format!("{option} {text}: this is not a number"))
}

/// `RUN` or `LABEL=RUN`. A folder with `=` in its name is still a folder.
fn labelled(arg: &str) -> Result<(Option<String>, PathBuf), String> {
    let is_folder = Path::new(arg).is_dir();
    match arg.split_once('=').filter(|_| !is_folder) {
        None => Ok((None, arg.into())),
        Some((label, _)) if label.trim().is_empty() => {
            Err(format!("{arg}: the label before = is empty"))
        }
        Some((label, folder)) => Ok((Some(label.into()), folder.into())),
    }
}

/// Read the runs and check that they fit together. Notes about them go to stderr.
fn read_runs(request: &Request, hists: bool, limits: bool) -> Result<Vec<Run>, String> {
    let mut runs = Vec::new();
    for (label, folder) in &request.runs {
        let mut run = read_parts(folder, hists, limits)?;
        run.label = label.clone().unwrap_or(run.label);
        runs.push(run);
    }
    for note in stack::check(&runs, request.other_eras)? {
        eprintln!("hep-fig: note: {note}");
    }
    Ok(runs)
}

fn make_page(request: &Request) -> Result<String, String> {
    if let Some(option) = &request.figure_only {
        return Err(format!(
            "{option} is only for static figures (--out FILE.pdf, .png or .svg)"
        ));
    }
    let runs = read_runs(request, !request.no_hists, !request.no_limits)?;
    if request.options.contour_open && runs.iter().all(|run| run.limits.is_none()) {
        eprintln!("hep-fig: note: there are no limits, so --contour-open has nothing to show");
    }
    page::page(&runs, &request.options)
}

fn make_figure(request: &Request) -> Result<Canvas, String> {
    if let Some(option) = &request.page_only {
        return Err(format!("{option} is only for pages (--out FILE.html)"));
    }
    if request.runs.len() > 1 {
        return Err(format!(
            "a static figure shows one run, not {}",
            request.runs.len()
        ));
    }
    let runs = read_runs(request, false, false)?;
    figure(&runs[0], &request.options, request.camera)
}

/// The page in memory (`return_html=True` in Python).
#[cfg(feature = "python")]
pub fn html(args: &[String]) -> Result<String, String> {
    make_page(&parse(args)?)
}

pub fn run(args: &[String], target: &mut Target) -> Result<(), String> {
    let request = parse(args)?;
    let (quiet, written) = match target {
        Target::Memory(pages) => {
            pages.push(make_figure(&request)?);
            return Ok(());
        }
        Target::Files { quiet, written } => (*quiet, written),
    };
    let out = request.out.clone().unwrap_or("yields_report.html".into());
    let name = out.display();
    let ending = out.extension().unwrap_or_default().to_ascii_lowercase();
    match ending.to_str() {
        Some("html") => {
            let page = make_page(&request)?;
            let folder = out.parent().unwrap_or(Path::new(""));
            let saved = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&out, page));
            saved.map_err(|e| format!("{name}: {e}"))?;
        }
        Some("pdf" | "png" | "svg") => {
            make_figure(&request)?.save(&out, request.dpi.unwrap_or(200.0))?
        }
        _ => {
            return Err(format!(
                "{name}: the name must end in .html (page), .pdf, .png or .svg (static figure)"
            ))
        }
    }
    if !quiet {
        say(&name);
    }
    written.push(out);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yields_report::contract::tests::{files, in_folder};

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn options_are_understood() {
        let text = "A=runs/a runs/b --show tier=Gold --show cut=x=1 --view 3d --log-z --allow-mismatch eras --yaw -30";
        let request = parse(&args(text)).unwrap();
        assert_eq!(
            request.runs,
            [(Some("A".into()), "runs/a".into()), (None, "runs/b".into())]
        );
        let show = [("tier", "Gold"), ("cut", "x=1")].map(|(d, v)| (d.into(), v.into()));
        assert_eq!(request.options.show, show);
        assert_eq!(request.options.mode.as_deref(), Some("3d"));
        assert!(request.options.log_z && request.other_eras && !request.no_hists);
        assert_eq!((request.camera.yaw, request.camera.pitch), (-30.0, 28.0));
    }

    /// The help text lists the options for error messages, so it must not name others than the parser.
    #[test]
    fn the_help_text_names_real_options() {
        assert_eq!(known_options().len(), 18);
        for option in known_options() {
            let error = parse(&args(&format!("run {option}")))
                .err()
                .unwrap_or_default();
            assert!(!error.contains("unknown"), "{error}");
        }
    }

    const MISTAKES: &str = "
                             | which run? Give a folder with yields.json (see hep-fig yields-report --help)
a b c d e f g h i j          | a page can hold up to 9 runs, not 10
=a                           | =a: the label before = is empty
A=no/such                    | no/such: no such folder
a --yaw                      | --yaw needs a value
a --yaw north                | --yaw north: this is not a number
a --yaw 30                   | --yaw is only for static figures (--out FILE.pdf, .png or .svg)
a --dpi 100000               | --dpi 100000: choose 20 to 1200
a --show tier                | --show tier: write DIM=VALUE, for example region=SR
a --allow-mismatch bins      | --allow-mismatch bins: only eras may differ
a --out page.docx            | page.docx: the name must end in .html (page), .pdf, .png or .svg (static figure)
a --out a.pdf --theme paper  | --theme is only for pages (--out FILE.html)
a b --out a.PDF              | a static figure shows one run, not 2
";

    #[test]
    fn mistakes_are_explained() {
        for line in MISTAKES.lines().skip(1) {
            let (text, message) = line.split_once("| ").unwrap();
            assert_eq!(
                run(&args(text), &mut Target::files(true)).unwrap_err(),
                message
            );
        }
        let error = run(&args("a --colour red"), &mut Target::files(true)).unwrap_err();
        assert!(
            error.starts_with("unknown option --colour (known: --out, --title, "),
            "{error}"
        );
        let error = crate::cli::run_collect(&args("yields3d yields.json"), true).unwrap_err();
        assert!(error.contains("hep-fig yields-report"), "{error}");
    }

    #[test]
    fn runs_get_their_labels() {
        in_folder(|folder| {
            let run = folder.join("met=high");
            std::fs::create_dir(&run).unwrap();
            std::fs::write(run.join("yields.json"), files()[0].to_string()).unwrap();
            let run = run.display();
            let read = |runs: &str| read_runs(&parse(&args(runs))?, true, true);
            let runs = read(&format!("{run} B={run}")).unwrap();
            assert_eq!([&*runs[0].label, &*runs[1].label], ["Test run", "B"]);
            let error = read(&format!("{run} {run}")).unwrap_err();
            assert!(error.contains("both called \"Test run\""), "{error}");
        });
    }
}
