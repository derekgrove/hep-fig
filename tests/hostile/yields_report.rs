//! Stress tests for `hep-fig yields-report` (`yields.json`, `hists.json`, `limits.json`).
//!
//! Schema rejections are covered in `contract.rs`; these cases are schema-valid but extreme.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::soon;

/// Minimal valid yields-report run fixture.
fn yields() -> Value {
    json!({
        "schema": "hep-fig/bin-yields", "version": "1.0", "label": "Run", "experiment": "CMS",
        "eras": [{"key": "2018", "lumi_fb": 59.8, "energy_tev": 13}],
        "processes": [{"key": "top"}, {"key": "wjets"}],
        "sources": [{"key": "prompt"}, {"key": "fake", "fake": true}],
        "models": [{"key": "T"}],
        "signals": [{"key": "a", "model": "T", "x": 100, "y": 90}, {"key": "b", "model": "T", "x": 200, "y": 90}],
        "dimensions": [{"key": "region"}, {"key": "met", "unit": "GeV"}],
        "bins": [{"key": "0", "at": {"region": "SR", "met": [150, 200]}},
                 {"key": "1", "at": {"region": "SR", "met": [200, null]}},
                 {"key": "2", "at": {"region": "CR"}, "control": true}],
        "background": {"era": [0, 0, 0], "bin": [0, 1, 2], "process": [0, 1, 0], "source": [0, 1, 0],
                       "raw": [5, 2, 1], "value": [1.5, 0.25, 3], "error": [0.5, 0.25, 1]},
        "signal": {"era": [0, 0], "bin": [0, 1], "signal": [0, 1], "raw": [3, 1], "value": [0.3, 0.1],
                   "error": [0.2, 0.1]}
    })
}

fn hists(edges: Value, slots: [u32; 2], values: Value) -> Value {
    json!({
        "schema": "hep-fig/bin-hists", "version": "1.0", "eras": ["2018"], "bins": ["0", "1", "2"],
        "processes": ["top", "wjets"], "sources": ["prompt", "fake"], "signals": ["a", "b"],
        "variables": [{
            "key": "v", "edges": edges, "lines": [{"x": -1e300}, {"x": 1e300, "label": "</script>"}],
            "background": {"era": [0, 0], "bin": [0, 1], "process": [0, 1], "source": [0, 1], "slot": slots, "value": values},
            "signal": {"bin": [0, 1], "signal": [0, 1], "slot": slots, "value": values}
        }]
    })
}

fn limits(points: Value) -> Value {
    json!({"schema": "hep-fig/limits", "version": "1.0", "points": {"T": points}})
}

/// Returns [`yields`] with JSON pointer overrides applied (inserting new keys when needed).
fn with(changes: &[(&str, Value)]) -> Value {
    let mut file = yields();
    for (place, value) in changes {
        let (parent, key) = place.rsplit_once('/').unwrap();
        match file.pointer_mut(parent).unwrap() {
            Value::Object(object) => drop(object.insert(key.into(), value.clone())),
            list => list[key.parse::<usize>().unwrap()] = value.clone(),
        }
    }
    file
}

/// Writes fixture files to a temp directory and runs `hep-fig yields-report` for HTML (and optional static figure).
fn report(
    name: &str,
    files: [Option<Value>; 3],
    page: &str,
    figure: &str,
) -> [Result<String, String>; 2] {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("hostile_yields_report")
        .join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    for (name, file) in ["yields.json", "hists.json", "limits.json"]
        .iter()
        .zip(files)
    {
        if let Some(file) = file {
            std::fs::write(folder.join(name), file.to_string()).unwrap();
        }
    }
    [("page.html", page), ("figure.svg", figure)].map(|(out, options)| {
        let out = folder.join(out);
        let mut args = vec![
            "yields-report".to_string(),
            path(&folder),
            "--out".into(),
            path(&out),
        ];
        args.extend(options.split_whitespace().map(String::from));
        soon(&format!("{name}: {}", args.join(" ")), move || {
            hep_fig::cli::run_collect(&args, true)
        })?;
        Ok(std::fs::read_to_string(&out).unwrap())
    })
}

fn path(path: &Path) -> String {
    path.display().to_string()
}

/// Asserts valid HTML/SVG outputs with finite coordinates and properly escaped embedded `<script>` data.
fn check(name: &str, files: [Option<Value>; 3], page: &str, figure: &str) {
    let [page, figure] =
        report(name, files, page, figure).map(|r| r.unwrap_or_else(|e| panic!("{name}: {e}")));
    for word in ["NaN", "inf"] {
        assert!(!figure.contains(word), "{name}: the figure contains {word}");
    }
    assert_eq!(page.matches("<script").count(), 2, "{name}");
    assert_eq!(page.matches("</script>").count(), 2, "{name}");
    let data = page.split(r#"id="hep-fig-page">"#).nth(1).unwrap();
    let data = data.split("</script>").next().unwrap();
    assert!(serde_json::from_str::<Value>(data).is_ok(), "{name}");
}

#[test]
fn yields_of_every_size_and_sign() {
    let sizes = [
        ("zeros", json!([0, 0, 0]), json!([0, 0])),
        ("negative", json!([-1, -2, -3]), json!([-1, -1e-9])),
        (
            "tiny",
            json!([5e-324, 1e-300, 1e-12]),
            json!([5e-324, 1e-300]),
        ),
        ("largest", json!([1e30, -1e30, 1e30]), json!([1e30, 1e30])),
        ("far apart", json!([1e30, 1e-30, 1]), json!([1e-300, 1e30])),
    ];
    for (name, background, signal) in sizes {
        let file = with(&[("/background/value", background), ("/signal/value", signal)]);
        check(name, [Some(file.clone()), None, None], "", "");
        check(
            name,
            [Some(file), None, None],
            "--log-z --match-z",
            "--log-z --match-z --background source",
        );
    }
}

#[test]
fn a_run_in_which_nothing_happened() {
    let background = json!({"era": [], "bin": [], "process": [], "source": [], "value": []});
    let signal = json!({"era": [], "bin": [], "signal": [], "value": []});
    let empty = with(&[("/background", background), ("/signal", signal)]);
    check(
        "empty",
        [Some(empty.clone()), None, None],
        "--view 3d --contour-open",
        "--log-z",
    );
    check(
        "empty",
        [Some(empty), None, None],
        "--view 2d --match-z",
        "--background source",
    );
}

#[test]
fn texts_that_look_like_markup() {
    let evil =
        "</script><script>alert(1)</script><!-- \u{2028}\0\u{7f} #splitline{^{_{ \\frac \u{202e}";
    let file = with(&[
        ("/label", json!(evil)),
        ("/experiment", json!(evil)),
        ("/eras/0/label", json!(evil)),
        ("/processes/0", json!({"key": evil, "label": evil})),
        ("/sources/0", json!({"key": evil, "label": evil})),
        ("/models/0/label", json!("שלום (100, 90)")),
        (
            "/dimensions/0",
            json!({"key": "region", "label": evil, "short": evil, "unit": evil}),
        ),
        ("/bins/0/at/region", json!(evil)),
    ]);
    check("markup", [Some(file), None, None], "", "");
}

#[test]
fn very_long_texts_and_many_marks() {
    let long = "#_^{}".repeat(4000) + &"e\u{303}²₃".repeat(4000);
    let file = with(&[
        ("/label", json!(long)),
        ("/eras/0/label", json!(long)),
        ("/processes/0/label", json!(long)),
        ("/dimensions/0/label", json!(long)),
        ("/bins/0/at/region", json!(long)),
    ]);
    check("long", [Some(file), None, None], "", "");
}

#[test]
fn cameras_from_every_side() {
    for (yaw, pitch) in [
        ("0", "0"),
        ("90", "90"),
        ("-180", "-1e300"),
        ("1e300", "1e300"),
        ("1e-300", "5"),
    ] {
        let camera = format!("--yaw {yaw} --pitch {pitch}");
        check("camera", [Some(yields()), None, None], "", &camera);
    }
    let [_, figure] = report("camera", [Some(yields()), None, None], "", "--yaw NaN");
    assert_eq!(figure.unwrap_err(), "--yaw NaN: this is not a number");
}

#[test]
fn histograms_with_odd_edges() {
    let edges = [
        json!([-1e300, 1e300]),
        json!([0, 5e-324, 1e-300, 1]),
        json!([1, 1.0000000000000002]),
    ];
    for (i, edges) in edges.into_iter().enumerate() {
        let name = format!("edges {i}");
        let last = edges.as_array().unwrap().len() as u32;
        for values in [json!([0, 0]), json!([1e13, -1e13]), json!([1e-13, -1e-13])] {
            let yields = with(&[("/signal/value", values.clone())]);
            let hists = hists(edges.clone(), [0, last], values);
            check(&name, [Some(yields), Some(hists), None], "", "");
        }
    }
    let far_off = hists(json!([0, 1]), [0, 2], json!([1e30, 1]));
    let [page, _] = report("far off", [Some(yields()), Some(far_off), None], "", "");
    let message =
        "Run: hists.json: variables[0].signal: a in 0 adds up to 1e30, but the yield is 0.3";
    assert_eq!(page.unwrap_err(), message);
}

#[test]
fn limits_without_a_plane() {
    let planes = [
        json!([[100, 90, 1]]),
        json!([[100, 90, 0.5], [200, 90, 2], [300, 90, 1e30]]),
        json!([
            [100, 90, 0.5],
            [200, 180, 2],
            [300, 270, 0.1],
            [400, 360, 3]
        ]),
        json!([
            [-1e30, -1e30, 1e-300],
            [1e30, 1e30, 1e30],
            [-1e30, 1e30, 0.5],
            [1e30, -1e30, 1]
        ]),
        json!([
            [0, 0, 0.5],
            [1e-300, 0, 2],
            [0, 1e-300, 2],
            [1e-300, 1e-300, 0.5]
        ]),
        json!([[0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]]),
    ];
    for (i, points) in planes.into_iter().enumerate() {
        let files = [Some(yields()), None, Some(limits(points))];
        check(&format!("plane {i}"), files, "--contour-open", "");
    }
}

#[test]
fn many_bins_signals_and_limits() {
    let n = 3000;
    let bins: Value = (0..n).map(|i| json!({"key": i.to_string(), "at": {"region": (i / 50).to_string(), "met": [i % 50, i % 50 + 1]}})).collect();
    let signals: Value = (0..n)
        .map(|i| json!({"key": format!("s{i}"), "model": "T", "x": i % 60, "y": i / 60}))
        .collect();
    let (all, ones): (Value, Value) = ((0..n).collect(), (0..n).map(|_| 1).collect());
    let zeros: Value = (0..n).map(|_| 0).collect();
    let background =
        json!({"era": zeros, "bin": all, "process": zeros, "source": zeros, "value": ones});
    let signal = json!({"era": zeros, "bin": all, "signal": all, "value": ones});
    let file = with(&[
        ("/bins", bins),
        ("/signals", signals),
        ("/background", background),
        ("/signal", signal),
    ]);
    let r = |i: i32| 0.5 + f64::from((i * 7919) % 100) / 100.0;
    let points = (0..n).map(|i| json!([i % 60, i / 60, r(i)])).collect();
    check("many", [Some(file), None, Some(limits(points))], "", "");
}
