//! Fit-workflow CLI and statistics stress tests (`stack`, `limits`, `impacts`, etc.).

use std::path::PathBuf;

use hep_fig::groups::{fnmatch, wildcard};
use hep_fig::shapes::garwood;

use super::soon;

#[test]
fn garwood_intervals_of_huge_counts_are_quick_and_continuous() {
    let (below, above) = soon("garwood", || (garwood(0.999e9), garwood(1.001e9)));
    // Asymptotic Garwood bounds: sqrt(n) below and 1 + sqrt(n + 1) above.
    for (n, (lo, hi)) in [(0.999e9f64, below), (1.001e9, above)] {
        assert!((lo - n.sqrt()).abs() < 1e-4, "{n}: {lo}");
        assert!((hi - 1.0 - (n + 1.0).sqrt()).abs() < 1e-4, "{n}: {hi}");
    }
    assert_eq!(soon("garwood", || garwood(1e300)).0, 1e150);
    for n in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(garwood(n), (0.0, 0.0));
    }
}

#[test]
fn patterns_full_of_stars_are_quick() {
    let text = "a".repeat(400);
    let pattern = "*a".repeat(60) + "*b";
    let (wild, posix) = soon("patterns", move || {
        (wildcard(&pattern, &text), fnmatch(&pattern, &text))
    });
    assert!(!wild && !posix);
}

#[test]
fn a_star_in_a_name_is_a_character_and_one_in_a_pattern_is_not() {
    for matches in [wildcard, fnmatch] {
        assert!(matches("*", "*ab") && matches("a*", "a*b") && matches("*b", "*ab"));
        assert!(!matches("a?", "a") && !matches("", "*") && matches("", ""));
    }
}

#[test]
fn unfinished_brackets_and_escapes_are_characters() {
    assert!(fnmatch("a[b", "a[b") && !fnmatch("a[b", "ab"));
    assert!(fnmatch("[]]", "]") && fnmatch("[!]]", "a") && fnmatch("[a-]", "-"));
    assert!(fnmatch("a\\", "a\\") && fnmatch("\\*", "*") && !fnmatch("\\*", "a"));
}

/// Temporary input files paired with a CLI command invocation.
type Case = (&'static str, &'static [(&'static str, &'static str)]);

const GROUPS: (&str, &str) = (
    "groups.toml",
    "[[group]]\nname = \"g\"\ninclude = [\"*\"]\n",
);

const CASES: &[Case] = &[
    // stack: empty channels, zero yields, extreme values, and invalid field types.
    ("stack diagnostics.json --groups groups.toml", &[GROUPS, ("diagnostics.json", r#"{"bins": [], "prefit": {"bins": {}}, "fit_b": {"bins": {}}}"#)]),
    ("stack diagnostics.json --groups groups.toml --fit prefit", &[GROUPS, ("diagnostics.json", r#"{"bins": ["a", "b"], "prefit": {"bins": {}}}"#)]),
    ("stack diagnostics.json --groups groups.toml --fit prefit", &[GROUPS, ("diagnostics.json", r#"{"bins": ["a"], "data": {"a": 0}, "prefit": {"bins": {"a": {"processes": {"x": [0, 0]}}}}}"#)]),
    ("stack diagnostics.json --groups groups.toml --fit prefit", &[GROUPS, ("diagnostics.json", r#"{"bins": ["a", "b"], "data": {"a": -5, "b": 1e300}, "prefit": {"bins": {"a": {"processes": {"x": [-3, 1e300]}}, "b": {"processes": {"x": [1e300, 1]}}}}}"#)]),
    ("stack diagnostics.json --groups groups.toml --fit prefit --preset generic --experiment atlas", &[GROUPS, ("diagnostics.json", r#"{"bins": ["a", "b"], "data": {"a": -5, "b": 1e300}, "prefit": {"bins": {"a": {"processes": {"x": [-3, 1e300]}}, "b": {"processes": {"x": [1e300, 1]}}}}}"#)]),
    ("stack diagnostics.json --groups groups.toml --fit prefit", &[GROUPS, ("diagnostics.json", r#"{"bins": ["a"], "data": {"a": 4}, "prefit": {"bins": {"a": {"processes": {"x": "many", "y": [], "z": [null, 1]}, "total": 3}}}}"#)]),
    ("stack diagnostics.json --groups groups.toml --fit prefit", &[GROUPS, ("diagnostics.json", r##"{"bins": ["{\\frac{", "#bar{#bar{", "é__b0"], "data": {"#bar{#bar{": 4}, "prefit": {"bins": {"#bar{#bar{": {"processes": {"#splitline{": [3, 1], "^{_{": [2, 1]}}}}}"##)]),
    ("stack diagnostics.json --groups groups.toml --fit prefit", &[("groups.toml", "[[group]]\nname = \"../../g\"\n[[merge]]\nname = \"\"\ninclude = [\"\"]\n"), ("diagnostics.json", r#"{"bins": ["a"], "data": {"a": 4}, "prefit": {"bins": {"a": {"processes": {"x": [3, 1]}}}}}"#)]),
    // cutflow2d and tables
    ("cutflow2d yields.json --groups groups.toml --lumi 138", &[GROUPS, ("yields.json", r#"{"a": {}, "b": {}}"#)]),
    ("cutflow2d yields.json --groups groups.toml --lumi 138", &[GROUPS, ("yields.json", r#"{"a": {"x": {"nominal": [0, 0, 0]}, "sig": {"nominal": [0, 0, 0]}}}"#)]),
    ("cutflow2d yields.json --groups groups.toml --lumi -1", &[GROUPS, ("yields.json", r#"{"a": {"x": {"nominal": [-1, -1e300, 1e300]}, "sig": {"nominal": [1e300, 1e300, -1]}}, "b": {"x": {"nominal": [1e-300, 1e-300, 0]}}}"#)]),
    ("cutflow2d yields.json --groups groups.toml --lumi 1e300 --mode yield --sum-row S=*@bottom --sum-row T@top --sum-row S", &[GROUPS, ("yields.json", r#"{"a": {"x": {"nominal": [1, 2, 3]}}}"#)]),
    ("cutflow2d yields.json --groups groups.toml --lumi 138", &[GROUPS, ("yields.json", r#"{"a": {"x": {"nominal": [1, 2]}, "y": 3}, "b": [1]}"#)]),
    ("tables yields.json --tables groups.toml --lumi 138", &[GROUPS, ("yields.json", r#"{"a": {"x": {"nominal": [1, -2, 3]}, "sig": {"nominal": [1e300, 1e300, 1]}}}"#)]),
    ("tables yields.json --tables groups.toml --lumi NaN", &[GROUPS, ("yields.json", r#"{"a": {}}"#)]),
    // impacts: empty/degenerate parameters and zero POI uncertainties.
    ("impacts impacts.json", &[("impacts.json", r#"{"POIs": [{"name": "r", "fit": [0, 1, 2]}], "params": []}"#)]),
    ("impacts impacts.json --per-page 0", &[("impacts.json", r#"{"POIs": [{"name": "r", "fit": [1, 1, 1]}], "params": [{"name": "p", "fit": [0, 0, 0], "prefit": [0, 0, 0], "r": [1, 1, 1]}]}"#)]),
    ("impacts impacts.json --style ku --pulls", &[("impacts.json", r#"{"POIs": [{"name": "r", "fit": [1, 1, 1]}], "params": [{"name": "p", "fit": [0, 0, 0], "prefit": [0, 0, 0], "r": [1, 1, 1]}]}"#)]),
    ("impacts impacts.json --relative", &[("impacts.json", r#"{"POIs": [{"name": "r", "fit": [-1e300, 0, 1e300]}], "params": [{"name": "^{_{", "fit": [-1e300, 5, 1e300], "prefit": [1, 0, -1], "r": [1e300, 0, -1e300], "impact_r": 1e300}]}"#)]),
    ("impacts impacts.json --style ku", &[("impacts.json", r#"{"POIs": [{"name": "r", "fit": [-1e300, 0, 1e300]}], "params": [{"name": "^{_{", "fit": [-1e300, 5, 1e300], "prefit": [1, 0, -1], "r": [1e300, 0, -1e300], "impact_r": 1e300}]}"#)]),
    ("impacts impacts.json", &[("impacts.json", r#"{"POIs": [{"name": "r"}], "params": 3}"#)]),
    // limits: too few points, coincident/collinear points, and extreme limit values.
    ("limits limits.json", &[("limits.json", r#"{"sig_300_200": {"exp0": 1}}"#)]),
    ("limits limits.json", &[("limits.json", r#"{"1e300": {"exp0": 1}, "-5": {"exp0": 2}, "0": {}}"#)]),
    ("limits limits.json", &[("limits.json", r#"{"a_300_200": {"exp0": 1}, "b_300_200": {"exp0": 2}, "c_300_200": {"exp0": null}}"#)]),
    ("limits limits.json", &[("limits.json", r#"{"a_100_100": {"exp0": 1}, "a_200_200": {"exp0": 2}, "a_300_300": {"exp0": 3}, "a_400_400": {"exp0": 0.5}}"#)]),
    ("limits limits.json", &[("limits.json", r#"{"a_300_100": {"exp0": 0, "obs": -1}, "a_300_200": {"exp0": 1e300, "obs": 1e-300}, "a_400_100": {"exp0": 1e-300, "obs": 1e300}, "a_400_250": {"exp0": -1, "obs": 0}}"#)]),
    ("limits limits.json --preset generic", &[("limits.json", r#"{"a_300_100": {"exp0": 0}, "a_300_200": {"exp0": 1e300}, "a_400_100": {"exp0": 1e-300}, "a_400_250": {"exp0": -1}}"#)]),
    // significance
    ("significance s.txt", &[("s.txt", "a inf\nb nan\nc -1e300\nd 1e300\ne 1e999\n")]),
    ("significance s.txt", &[("s.txt", "a 0\n")]),
    ("significance s.txt --preset generic", &[("s.txt", "a -3\nb -1e-300\n")]),
    ("significance s.json", &[("s.json", r#"{"a": {"significance": null}, "b": {"significance": 1e300}}"#)]),
    ("significance s.json", &[("s.json", r#"{"a": {"b": {"c": [1]}}}"#)]),
    ("significance s.md", &[("s.md", "| Combination | Run | #bar{ |\n|---|---|---|\n| | | inf |\n")]),
    // points
    ("points p.json", &[("p.json", r#"{"signals": [], "series": []}"#)]),
    ("points p.json", &[("p.json", r#"{"signals": ["a"], "series": [["", {"a": 1e300}], ["^{", {"a": -1e300}]]}"#)]),
    ("points p.json", &[("p.json", r#"{"signals": ["a", "a", "b"], "series": [["x", {"a": 0, "b": null}]], "labels": {"a": 3}}"#)]),
    // Invalid groups config file.
    ("groups groups.yaml", &[("groups.yaml", "bins: {a: *b}")]),
    ("groups groups.yaml", &[("groups.yaml", "- [")]),
    ("groups groups.toml", &[("groups.toml", "group = 3\nbins = [1, 2]")]),
];

/// Asserts every hostile CLI case either renders finite SVG output or returns an error.
#[test]
fn hostile_files_give_figures_or_messages() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hostile_workflows");
    let mut wrong = Vec::new();
    for (i, (command, files)) in CASES.iter().enumerate() {
        let folder = folder.join(i.to_string());
        let out = folder.join("out");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&folder).unwrap();
        for (name, text) in *files {
            std::fs::write(folder.join(name), text).unwrap();
        }
        let is_file = |word: &str| files.iter().any(|(name, _)| *name == word);
        let in_folder = |word: &str| match is_file(word) {
            true => folder.join(word).display().to_string(),
            false => word.to_string(),
        };
        let mut args: Vec<String> = command.split(' ').map(in_folder).collect();
        if !command.starts_with("groups") {
            args.extend(["--format", "svg", "--out"].map(String::from));
            let out = if command.starts_with("points") {
                out.join("p.svg")
            } else {
                out
            };
            args.push(out.display().to_string());
        }
        let what = format!("case {i}, {command}");
        match soon(&what, move || hep_fig::cli::run_collect(&args, true)) {
            Ok(figures) => {
                for figure in figures {
                    let svg = std::fs::read_to_string(&figure).unwrap();
                    if ["NaN", "inf"].iter().any(|word| svg.contains(word)) {
                        wrong.push(format!("{what}: {} is not all numbers", figure.display()));
                    }
                }
            }
            Err(message) if message.trim().is_empty() => wrong.push(format!("{what}: no message")),
            Err(_) => {}
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
