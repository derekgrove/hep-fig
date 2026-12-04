//! The subcommands added after `stack`, `significance` and `cutflow2d`: each in its own file, sharing the output
//! options and the saving of multi-page figures here.

pub mod impacts;
pub mod limits;
pub mod plots;
pub mod points;
pub mod tables;
pub mod zscore;

use std::path::{Path, PathBuf};

use crate::render::canvas::save_pages;
use crate::styles::Figure;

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
}

impl Default for Output {
    fn default() -> Self {
        Output { out: None, format: "pdf".into(), dpi: 200.0, style: None }
    }
}

/// A subcommand's own options: (name, value), no value for flags.
pub type Options = Vec<(String, Option<String>)>;

/// Split the arguments into the input, the output options, and the rest for the subcommand.
/// `flags` are the subcommand's options that take no value.
pub fn split(args: &[String], flags: &[&str]) -> Result<(Option<PathBuf>, Output, Options), String> {
    let mut input = None;
    let mut o = Output::default();
    let mut rest = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value (see --help)"));
        match arg.as_str() {
            "--out" | "-o" => o.out = Some(value("--out")?.into()),
            "--format" => {
                o.format = value("--format")?.trim_start_matches('.').to_ascii_lowercase();
                if !["pdf", "png", "svg"].contains(&o.format.as_str()) {
                    return Err(format!("--format: '{}' is not pdf, png or svg", o.format));
                }
            }
            "--dpi" => o.dpi = value("--dpi")?.parse().map_err(|_| "--dpi needs a number".to_string())?,
            "--style" => o.style = Some(value("--style")?),
            s if flags.contains(&s) => rest.push((s.to_string(), None)),
            s if s.starts_with("--") => {
                let v = value(s)?;
                rest.push((s.to_string(), Some(v)));
            }
            s if s.starts_with('-') && s.len() > 1 => return Err(format!("unknown option {s} (see --help)")),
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
    out.extension().and_then(|e| e.to_str()).is_some_and(|e| ["pdf", "png", "svg"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Save figures under `out` (a directory: `<out>/<name>.<format>`), or as the one file `out` names when there is
/// exactly one figure. Multi-page figures become one PDF, or one PNG/SVG per page. Returns the files written;
/// prints each path to stdout unless `quiet` is true.
pub fn save(figures: &[Figure], out: &Path, o: &Output, what: &str, quiet: bool) -> Result<Vec<PathBuf>, String> {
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
        let path = if single { out.to_path_buf() } else { out.join(format!("{}.{}", f.name.display(), o.format)) };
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
