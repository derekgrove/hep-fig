//! Which runs may share one page: the same bins, cuts, processes, sources and eras, so that every number has a partner.

use std::collections::HashMap;

use super::contract::{list_of, Part, Run, Signal};

/// Check that `runs` can be compared bin by bin. `other_eras`: the runs may cover different eras (`--allow-mismatch eras`).
/// Returns notes for the user about the runs and harmless differences; the error lists every difference at once.
pub fn check(runs: &[Run], other_eras: bool) -> Result<Vec<String>, String> {
    // The other messages call the runs by their labels, so these must be right first.
    for (i, run) in runs.iter().enumerate() {
        if let Some(j) = runs[..i].iter().position(|other| other.label == run.label) {
            let (i, j, label) = (i + 1, j + 1, &run.label);
            return Err(format!(
                "runs {j} and {i} are both called \"{label}\"; give one another label (LABEL=RUN, in Python {{label: run}})"
            ));
        }
    }
    let mut wrong = Vec::new();
    for run in &runs[1..] {
        for column in ["bin", "process", "source"] {
            wrong.extend(compare_lists(column, &runs[0], run));
        }
    }
    wrong.extend(compare("dimensions", runs, dimensions));
    wrong.extend(compare("cuts", runs, cuts));
    wrong.extend(compare("sources", runs, fakes));
    wrong.extend(compare("columns", runs, columns));
    wrong.extend(compare("signals", runs, signals));

    let mut notes: Vec<String> = runs.iter().flat_map(|run| run.notes.clone()).collect();
    notes.extend(lacks(runs));
    let eras = compare_eras(runs).into_iter();
    if other_eras {
        notes.extend(eras);
    } else {
        let anyway = " (--allow-mismatch eras puts them on one page anyway)";
        wrong.extend(eras.map(|text| text + anyway));
    }
    let labels = compare("labels", runs, labels).into_iter();
    notes.extend(labels.map(|text| text + "; the page shows the first"));
    if wrong.is_empty() {
        return Ok(notes);
    }
    Err(format!(
        "these runs cannot share a page:\n  {}",
        wrong.join("\n  ")
    ))
}

/// Compare the keys of a long list, and say how much background the entries hold that only one run has.
fn compare_lists(column: &str, a: &Run, b: &Run) -> Option<String> {
    let (extra, share) = only_in(column, b, a);
    let (back, back_share) = only_in(column, a, b);
    let (list, first, second) = (list_of(column), &a.label, &b.label);
    if extra.is_empty() && !back.is_empty() {
        return compare_lists(column, b, a);
    }
    if extra.is_empty() {
        let text =
            format!("{list}: the same in \"{first}\" and \"{second}\", but in another order");
        return (keys(column, a).0 != keys(column, b).0).then_some(text);
    }
    let (n, what) = (extra.len(), if extra.len() == 1 { column } else { &list });
    let names = extra[..n.min(3)].join(", ") + if n > 3 { ", …" } else { "" };
    let mut text = format!("{list}: \"{second}\" has {n} {what} that \"{first}\" lacks ({share} of its background): {names}");
    if !back.is_empty() {
        text += &format!("; {} the other way round ({back_share})", back.len());
    }
    Some(text)
}

/// The entries of a list that `run` has and `other` lacks, and their part of the background of `run`.
fn only_in<'a>(column: &str, run: &'a Run, other: &Run) -> (Vec<&'a str>, String) {
    let ((keys, rows), (others, _)) = (keys(column, run), keys(column, other));
    let only: Vec<bool> = keys.iter().map(|key| !others.contains(key)).collect();
    let (mut part, mut all) = (0.0, 0.0);
    for (&entry, value) in rows.iter().zip(&run.background.value) {
        all += value;
        if only[entry as usize] {
            part += value;
        }
    }
    let percent = if all > 0.0 { 100.0 * part / all } else { 0.0 };
    let keys = keys.into_iter().zip(only).filter(|(_, only)| *only);
    (keys.map(|(key, _)| key).collect(), format!("{percent:.1}%"))
}

/// The keys of a list, and the column of the background that points into it.
fn keys<'a>(column: &str, run: &'a Run) -> (Vec<&'a str>, &'a [u32]) {
    let b = &run.background;
    match column {
        "bin" => (run.bins.iter().map(|b| &*b.key).collect(), &b.bin),
        "process" => (run.processes.iter().map(|p| &*p.key).collect(), &b.process),
        _ => (run.sources.iter().map(|s| &*s.key).collect(), &b.source),
    }
}

/// The eras that the runs cover, and the numbers of the eras they share.
fn compare_eras(runs: &[Run]) -> Vec<String> {
    let keys = |run: &Run| -> Vec<String> { run.eras.iter().map(|era| era.key.clone()).collect() };
    let mut found = Vec::new();
    for run in &runs[1..] {
        let (x, y) = (keys(&runs[0]), keys(run));
        if x != y {
            let (a, b, x, y) = (&runs[0].label, &run.label, x.join(", "), y.join(", "));
            found.push(format!("eras: \"{a}\" covers {x}; \"{b}\" covers {y}"));
        }
    }
    found.extend(compare("eras", runs, |run| {
        let number = |number: Option<f64>| number.map_or("?".into(), |number| number.to_string());
        let mut facts = Vec::new();
        for era in &run.eras {
            let (lumi, energy) = (number(era.lumi_fb), number(era.energy_tev));
            facts.push((era.key.clone(), format!("{lumi} fb⁻¹ at {energy} TeV")));
        }
        facts
    }));
    found
}

/// What a run says about its parts: (`bin SR_3: RISR`, `0.9–0.95`)
type Facts = Vec<(String, String)>;

/// Compare what the runs say about their parts, each part with the first run that has it. Three examples are enough to
/// see what is wrong.
fn compare(name: &str, runs: &[Run], facts: fn(&Run) -> Facts) -> Vec<String> {
    let mut first: HashMap<String, (&str, String)> = HashMap::new();
    let mut found = Vec::new();
    for run in runs {
        for (part, y) in facts(run) {
            let (label, x) = first.entry(part.clone()).or_insert((&run.label, y.clone()));
            if *x != y {
                let there = &run.label;
                found.push(format!(
                    "{name}: {part} is {x} in \"{label}\", {y} in \"{there}\""
                ));
            }
        }
    }
    if found.len() > 3 {
        let more = found.len() - 3;
        found.truncate(3);
        found.push(format!("{name}: {more} more differ"));
    }
    found
}

fn dimensions(run: &Run) -> Facts {
    let keys: Vec<&String> = run.dimensions.iter().map(|d| &d.key).collect();
    vec![("the list".into(), format!("{keys:?}"))]
}

fn cuts(run: &Run) -> Facts {
    let mut facts = Vec::new();
    for bin in &run.bins {
        let name = format!("bin {}", bin.key);
        for (dimension, value) in run.dimensions.iter().zip(&bin.at) {
            let cut = value.map_or("not cut on", |value| &dimension.values[value]);
            facts.push((format!("{name}: {}", dimension.key), cut.into()));
        }
        facts.push((format!("{name}: control"), bin.control.to_string()));
        let object = bin.object.as_deref().unwrap_or("not given");
        facts.push((format!("{name}: object"), object.into()));
    }
    facts
}

fn fakes(run: &Run) -> Facts {
    let fake = run
        .sources
        .iter()
        .map(|s| (format!("{}: fake", s.key), s.fake.to_string()));
    fake.collect()
}

fn columns(run: &Run) -> Facts {
    let given = |given| if given { "given" } else { "missing" }.into();
    let b = &run.background;
    vec![
        ("raw".into(), given(b.raw.is_some())),
        ("error".into(), given(b.error.is_some())),
    ]
}

/// The point of every signal, and the signal of every point: a click on a point of the contour asks for it.
fn signals(run: &Run) -> Facts {
    let mut facts = Vec::new();
    for s in &run.signals {
        let model = &run.models[s.model].key;
        let (Some(x), Some(y)) = (s.x, s.y) else {
            facts.push((s.key.clone(), format!("{model} without x and y")));
            continue;
        };
        let point = format!("{model} ({x}, {y})");
        facts.push((s.key.clone(), point.clone()));
        // Two signals at one point (of different lifetime, say) leave it without a name of its own.
        let here = |other: &&Signal| (other.model, other.x, other.y) == (s.model, s.x, s.y);
        if run.signals.iter().filter(here).count() == 1 {
            facts.push((point, s.key.clone()));
        }
    }
    facts
}

fn labels(run: &Run) -> Facts {
    let mut facts = vec![("control_label".into(), run.control_label.clone())];
    for (kind, parts) in [("process", &run.processes), ("source", &run.sources)] {
        let text = |p: &Part| {
            (
                format!("{kind} {}", p.key),
                format!("{} ({})", p.label, p.color),
            )
        };
        facts.extend(parts.iter().map(text));
    }
    for d in &run.dimensions {
        let unit = d.unit.as_deref().unwrap_or("no unit");
        let text = format!("{} ({}, {unit})", d.label, d.short);
        facts.push((format!("dimension {}", d.key), text));
    }
    for m in &run.models {
        let range =
            |range: Option<[f64; 2]>| range.map_or("all".into(), |[a, b]| format!("{a}–{b}"));
        let (x, y) = (range(m.x_range), range(m.y_range));
        let text = format!("{} ({} {x}, {} {y})", m.label, m.x_title, m.y_title);
        facts.push((format!("model {}", m.key), text));
    }
    let signal = |s: &Signal| (format!("signal {}", s.key), s.label.clone());
    facts.extend(run.signals.iter().map(signal));
    facts
}

/// Notes on what only some of the runs have, and on what no page of several runs shows.
fn lacks(runs: &[Run]) -> Vec<String> {
    let has = |run: &Run| {
        [
            !run.signals.is_empty(),
            run.hists.is_some(),
            run.limits.is_some(),
        ]
    };
    let mut notes = Vec::new();
    for (i, part) in ["signals", "histograms", "limits"].iter().enumerate() {
        let lacking = runs.iter().filter(|run| !has(run)[i]);
        let lacking: Vec<_> = lacking.map(|run| format!("\"{}\"", run.label)).collect();
        if (1..runs.len()).contains(&lacking.len()) {
            notes.push(format!("no {part} in {}", lacking.join(", ")));
        }
    }
    let mut limits = runs.iter().filter_map(|run| run.limits.as_ref());
    if runs.len() > 1 && limits.any(|limits| !limits.references.is_empty()) {
        notes.push("reference contours are only drawn on pages with one run".into());
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::super::contract::tests::{files, read_files};
    use super::*;
    use serde_json::{json, Value};

    /// The test run under another name, after a change to its `yields.json`.
    fn run(label: &str, change: impl FnOnce(&mut Value)) -> Run {
        let [mut yields, ..] = files();
        yields["label"] = json!(label);
        yields["background"]["value"] = json!([3, 0.9, 0.1]);
        change(&mut yields);
        read_files(&[yields]).unwrap()
    }

    /// What is wrong between the test run `A` and a changed copy `B`.
    fn wrong(change: impl FnOnce(&mut Value)) -> String {
        let error = check(&[run("A", |_| ()), run("B", change)], false).unwrap_err();
        error
            .strip_prefix("these runs cannot share a page:\n  ")
            .unwrap()
            .into()
    }

    #[test]
    fn equal_runs_share_a_page() {
        let runs = ["A", "B", "C"].map(|label| run(label, |_| ()));
        assert_eq!(check(&runs, false), Ok(vec![]));
        assert_eq!(check(&runs[..1], false), Ok(vec![]));
    }

    #[test]
    fn labels_must_differ() {
        let runs = ["A", "B", "A"].map(|label| run(label, |_| ()));
        let error = check(&runs, false).unwrap_err();
        assert!(
            error.starts_with("runs 1 and 3 are both called \"A\"; "),
            "{error}"
        );
    }

    #[test]
    fn lists_must_agree() {
        assert_eq!(
            wrong(|b| b["bins"][1]["key"] = json!("SR_9")),
            "bins: \"B\" has 1 bin that \"A\" lacks (22.5% of its background): SR_9; 1 the other way round (22.5%)"
        );
        let more = |b: &mut Value| {
            let bins = b["bins"].as_array_mut().unwrap();
            bins.extend((1..5).map(|i| json!({"key": format!("X{i}"), "at": {}})));
        };
        assert_eq!(
            wrong(more),
            "bins: \"B\" has 4 bins that \"A\" lacks (0.0% of its background): X1, X2, X3, …"
        );
        // The run that has more is named first, whatever the order on the page.
        let runs = [run("A", more), run("B", |_| ())];
        let error = check(&runs, false).unwrap_err();
        assert!(error.ends_with(
            "bins: \"A\" has 4 bins that \"B\" lacks (0.0% of its background): X1, X2, X3, …"
        ));

        let swapped = |b: &mut Value| b["bins"].as_array_mut().unwrap().swap(0, 1);
        assert_eq!(
            wrong(swapped),
            "bins: the same in \"A\" and \"B\", but in another order"
        );
        assert_eq!(
            wrong(|b| b["dimensions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"key": "MET"}))),
            r#"dimensions: the list is ["tier", "RISR"] in "A", ["tier", "RISR", "MET"] in "B""#
        );
        assert_eq!(
            wrong(|b| b["processes"][0]["key"] = json!("ttbar")),
            "processes: \"B\" has 1 process that \"A\" lacks (77.5% of its background): ttbar; 1 the other way round (77.5%)"
        );
        assert_eq!(
            wrong(|b| b["sources"][1]["fake"] = json!(false)),
            "sources: fake: fake is true in \"A\", false in \"B\""
        );
    }

    #[test]
    fn bins_must_have_the_same_cuts() {
        let change = |b: &mut Value| {
            b["bins"][0]["at"]["RISR"] = json!([0.9, null]);
            b["bins"][1]["at"] = json!({"tier": "Bronze"});
            b["bins"][1]["object"] = json!("μ±");
            b["bins"][2]["control"] = json!(false);
        };
        let expected = [
            "cuts: bin SR_0: RISR is 0.95–∞ in \"A\", 0.9–∞ in \"B\"",
            "cuts: bin SR_1: tier is Silver in \"A\", Bronze in \"B\"",
            "cuts: bin SR_1: RISR is 0.7–0.95 in \"A\", not cut on in \"B\"",
            "cuts: 2 more differ",
        ];
        assert_eq!(wrong(change), expected.join("\n  "));

        let change = |b: &mut Value| b["bins"][2]["control"] = json!(false);
        assert_eq!(
            wrong(change),
            "cuts: bin CR: control is true in \"A\", false in \"B\""
        );
        // Lines that are hidden for an object would stand in the wrong bins.
        for (object, text) in [(json!("μ±"), "μ±"), (json!(null), "not given")] {
            assert_eq!(
                wrong(|b| b["bins"][1]["object"] = object),
                format!("cuts: bin SR_1: object is e± in \"A\", {text} in \"B\"")
            );
        }
    }

    #[test]
    fn eras_may_differ_on_request() {
        let anyway = "(--allow-mismatch eras puts them on one page anyway)";
        let numbers = "eras: 2017 is 41.5 fb⁻¹ at 13 TeV in \"A\", ? fb⁻¹ at 13 TeV in \"B\"";
        assert_eq!(
            wrong(|b| b["eras"][0]["lumi_fb"] = json!(null)),
            format!("{numbers} {anyway}")
        );
        let names = "eras: \"A\" covers 2017, 2018; \"B\" covers 2017, 2022";
        let change = |b: &mut Value| b["eras"][1]["key"] = json!("2022");
        assert_eq!(wrong(change), format!("{names} {anyway}"));
        assert_eq!(
            check(&[run("A", |_| ()), run("B", change)], true),
            Ok(vec![names.into()])
        );
        // The eras that both runs have are compared all the same.
        let both = |b: &mut Value| {
            change(b);
            b["eras"][0]["lumi_fb"] = json!(null);
        };
        let expected = [names, numbers].map(|text| format!("{text} {anyway}"));
        assert_eq!(wrong(both), expected.join("\n  "));
        let one = |b: &mut Value| {
            b["eras"] = json!([{"key": "2017, 2018"}]);
            b["background"]["era"] = json!([0, 0, 0]);
        };
        assert!(wrong(one).starts_with("eras: "));
    }

    #[test]
    fn tables_must_have_the_same_columns() {
        let change = |b: &mut Value| {
            for table in ["background", "signal"] {
                b[table].as_object_mut().unwrap().remove("raw");
            }
        };
        assert_eq!(
            wrong(change),
            "columns: raw is given in \"A\", missing in \"B\""
        );
    }

    #[test]
    fn a_signal_is_the_same_point_everywhere() {
        let without = run("A", |a| {
            for key in ["models", "signals", "signal", "view"] {
                a.as_object_mut().unwrap().remove(key);
            }
        });
        // The runs that disagree are the second and the third.
        let runs = [
            without,
            run("B", |_| ()),
            run("C", |c| c["signals"][0]["y"] = json!(95)),
        ];
        let message = "these runs cannot share a page:\n  signals: T_100_90 is T (100, 90) in \"B\", T (100, 95) in \"C\"";
        assert_eq!(check(&runs, false).unwrap_err(), message);
    }

    #[test]
    fn a_point_has_the_same_name_everywhere() {
        assert_eq!(
            wrong(|b| b["signals"][0]["key"] = json!("other")),
            "signals: T (100, 90) is T_100_90 in \"A\", other in \"B\""
        );
        // Two signals of a run may share a point, and the other run may have one of them.
        let two = |run: &mut Value| run["signals"][1]["x"] = json!(100);
        let one = |run: &mut Value| {
            run["signals"].as_array_mut().unwrap().truncate(1);
            for column in run["signal"].as_object_mut().unwrap().values_mut() {
                column.as_array_mut().unwrap().truncate(1);
            }
            run["view"]["signal"] = json!("T_100_90");
        };
        let runs = [run("A", two), run("B", two), run("C", one)];
        assert_eq!(check(&runs, false), Ok(vec![]));
    }

    #[test]
    fn harmless_differences_are_noted() {
        let mut all = files();
        all[0]["processes"][0]["label"] = json!("Top quarks");
        all[0]["models"][0]["x_title"] = json!("Mass");
        all[0]["signals"][0]["label"] = json!("Light");
        let mut runs = [run("A", |_| ()), read_files(&all).unwrap()];
        runs[1].notes = vec!["about the file".into()];
        let notes = [
            "about the file",
            "no histograms in \"A\"",
            "no limits in \"A\"",
            "reference contours are only drawn on pages with one run",
            "labels: process top is top (#4E79A7) in \"A\", Top quarks (#4E79A7) in \"Test run\"; the page shows the first",
            "labels: model T is T (x 0–500, y all) in \"A\", T (Mass 0–500, y all) in \"Test run\"; the page shows the first",
            "labels: signal T_100_90 is T (100, 90) in \"A\", Light in \"Test run\"; the page shows the first",
        ];
        assert_eq!(check(&runs, false).unwrap(), notes);
    }
}
