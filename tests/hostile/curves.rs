//! Single-pad curve and point plot specs (`brazil`, `nll`, `gof`, `roc`, `eff`, `forest`, `matrix`).

use hep_fig::plots::{brazil, eff, forest, gof, matrix, nll, roc};
use serde_json::{json, Value};

use super::soon;

/// Renders a plot spec to SVG, asserting no non-finite coordinates appear on success.
fn draw(kind: &str, spec: &Value) -> Result<String, String> {
    let (kind, text) = (kind.to_string(), spec.to_string());
    let svg = soon(&format!("{kind} {text}"), {
        let (kind, text) = (kind.clone(), text.clone());
        move || {
            let canvas = match kind.as_str() {
                "brazil" => brazil::draw(&brazil::BrazilSpec::from_json(&text)?),
                "nll" => nll::draw(&nll::NllSpec::from_json(&text)?),
                "gof" => gof::draw(&gof::GofSpec::from_json(&text)?),
                "roc" => roc::draw(&roc::RocSpec::from_json(&text)?),
                "eff" => eff::draw(&eff::EffSpec::from_json(&text)?),
                "forest" => forest::draw(&forest::ForestSpec::from_json(&text)?),
                "matrix" => matrix::draw(&matrix::MatrixSpec::from_json(&text)?),
                _ => unreachable!("{kind}"),
            };
            canvas.map(|canvas| canvas.svg())
        }
    })?;
    for line in svg.lines() {
        let tag = line.split('>').next().unwrap_or_default();
        let broken = tag.contains("NaN") || tag.contains("inf");
        assert!(!broken, "{kind} {text}\ndraws {tag}");
    }
    Ok(svg)
}

/// Minimal valid spec for each plot kind exercising most fields.
fn sample(kind: &str) -> Value {
    match kind {
        "brazil" => json!({
            "x": [100, 200, 300], "exp": [9, 3, 1], "exp_m1": [6, 2, 0.7], "exp_p1": [12, 4, 1.5],
            "exp_m2": [5, 1.5, 0.5], "exp_p2": [18, 6, 2], "obs": [8, 3.5, 0.9], "obs_marker_size": 1.0,
            "theory": [30, 5, 0.6], "theory_down": [28, 4, 0.5], "theory_up": [33, 6, 0.7], "ref_line": 1.0,
            "clip_markers": false, "log_y": true, "legend_pos": "auto", "legend_title": "Limits"
        }),
        "nll" => json!({
            "curves": [{"label": "a", "x": [0, 1, 2], "y": [4, 0, 5]}, {"x": [0, 2], "y": [1, 9], "style": "dotted"}],
            "best_fit_label": "#mu = 1", "show_cl_lines": true, "x_range": [0, 2], "legend_pos": "auto"
        }),
        "gof" => json!({
            "observed": 14.5, "toys": [8, 9.5, 11, 12, 13.5, 15, 18], "bins": 6, "ndof": 12, "p_value": 0.3,
            "log_y": false, "legend_pos": "auto"
        }),
        "roc" => json!({
            "curves": [{"label": "a", "sig_eff": [0.2, 0.5, 1], "bkg_eff": [0.001, 0.05, 1],
                "working_points": [{"label": "tight", "sig_eff": 0.5, "bkg_eff": 0.05, "marker_size": 2}]}],
            "rejection": true, "log_x": false, "log_y": true, "clip_markers": false, "legend_pos": "auto"
        }),
        "eff" => json!({
            "series": [
                {"label": "data", "edges": [20, 30, 50], "passed": [5, 90], "total": [50, 100]},
                {"label": "mc", "x": [25, 40], "x_err": [5, 10], "eff": [0.1, 0.9], "err_lo": [0.02, 0.01],
                    "err_hi": [0.03, 0.01], "marker_size": 1.5}
            ],
            "plateau": 0.95, "ratio_ref": 1, "ratio_range": [0.5, 1.5], "log_x": true, "clip_markers": false
        }),
        "forest" => json!({
            "entries": [
                {"label": "a", "value": 1.1, "stat": 0.1, "syst": 0.2},
                {"label": "b", "value": 0.9, "stat_lo": 0.1, "stat_hi": 0.2, "tot_lo": 0.2, "tot_hi": 0.3,
                    "bold": true, "divider_above": true}
            ],
            "ref_value": 1.0, "ref_err": 0.05, "precision": 2, "unit": "pb", "clip_markers": false
        }),
        "matrix" => json!({
            "x_labels": ["a", "b"], "y_labels": ["c", "d"], "values": [[1, 0.2], [0.2, 1]], "z_range": [0.1, 1],
            "x_label_angle": -30, "x_label_size": 0.03, "y_label_size": 0.03, "n_levels": 10, "precision": 2,
            "log_z": true, "z_levels": null
        }),
        _ => unreachable!("{kind}"),
    }
}

/// Collects JSON pointers for every value inside `v`.
fn places(v: &Value, here: String, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (key, x) in map {
                places(x, format!("{here}/{key}"), out);
            }
        }
        Value::Array(items) => {
            for (i, x) in items.iter().enumerate() {
                places(x, format!("{here}/{i}"), out);
            }
        }
        _ => {}
    }
    out.push(here);
}

/// Mutates every field in the sample spec with each hostile value (plus axis-range overrides) and asserts safe handling.
fn replace_everything(kind: &str) {
    let hostile = [
        json!(null),
        json!(0),
        json!(-1),
        json!(1e-308),
        json!(1e300),
        json!(-1e308),
        json!(4_000_000_000_000u64),
        json!("{"),
        json!([]),
        json!([0, 0]),
        json!([-5, -1]),
        json!({}),
    ];
    let mut sample = sample(kind);
    let mut all = Vec::new();
    places(&sample, String::new(), &mut all);
    for place in all {
        let kept = sample.pointer(&place).cloned().unwrap();
        for value in &hostile {
            *sample.pointer_mut(&place).unwrap() = value.clone();
            let _ = draw(kind, &sample);
        }
        *sample.pointer_mut(&place).unwrap() = kept;
    }
    for range in [
        json!([-5, -1]),
        json!([0, 1e-308]),
        json!([-1e308, 1e308]),
        json!([1, 1.0000000000000002]),
        json!([1e-300, 2e-300]),
    ] {
        for (key, log) in [("x_range", "log_x"), ("y_range", "log_y")] {
            for flag in [false, true] {
                sample[key] = range.clone();
                sample[log] = json!(flag);
                let _ = draw(kind, &sample);
            }
            sample[key] = Value::Null;
        }
    }
}

#[test]
fn brazil_survives_hostile_values_everywhere() {
    replace_everything("brazil");
}

#[test]
fn nll_survives_hostile_values_everywhere() {
    replace_everything("nll");
}

#[test]
fn gof_survives_hostile_values_everywhere() {
    replace_everything("gof");
}

#[test]
fn roc_survives_hostile_values_everywhere() {
    replace_everything("roc");
}

#[test]
fn eff_survives_hostile_values_everywhere() {
    replace_everything("eff");
}

#[test]
fn forest_survives_hostile_values_everywhere() {
    replace_everything("forest");
}

#[test]
fn matrix_survives_hostile_values_everywhere() {
    replace_everything("matrix");
}

#[test]
fn log_colours_below_the_smallest_shown_value_do_not_panic() {
    let mut spec = sample("matrix");
    spec["z_range"] = Value::Null;
    for values in [
        json!([[1e-300, 2e-300], [3e-9, 4e-8]]),
        json!([[1e-7, 1e-7], [1e-7, 1e-7]]),
        json!([[0, -1], [-2, 0]]),
    ] {
        spec["values"] = values;
        assert!(draw("matrix", &spec).is_ok());
    }
}

#[test]
fn a_hundred_thousand_decimals_are_as_many_as_a_double_has() {
    for (kind, value) in [("forest", "/entries/0/value"), ("matrix", "/values/0/0")] {
        let mut spec = sample(kind);
        *spec.pointer_mut(value).unwrap() = json!(0.5);
        spec["precision"] = json!(100_000);
        let svg = draw(kind, &spec).unwrap();
        assert!(svg.contains("0.5000"), "{kind}");
    }
}

#[test]
fn curves_without_a_width_or_a_height_get_an_axis() {
    let flat = [
        ("brazil", "/x", json!([5, 5, 5])),
        ("brazil", "/x", json!([0, 0, 0])),
        ("nll", "/curves/0/x", json!([3, 3, 3])),
        ("nll", "/curves/0/y", json!([0, 0, 0])),
        ("gof", "/toys", json!([14.5, 14.5])),
        ("roc", "/curves/0/bkg_eff", json!([1, 1, 1])),
        ("eff", "/series/1/x", json!([0, 0])),
        ("forest", "/entries/0/value", json!(1e300)),
    ];
    for (kind, place, value) in flat {
        let mut spec = sample(kind);
        spec["x_range"] = Value::Null;
        *spec.pointer_mut(place).unwrap() = value;
        assert!(draw(kind, &spec).is_ok(), "{kind} {place}");
    }
}

#[test]
fn malformed_specs_name_what_is_wrong() {
    let cases = [
        (
            "brazil",
            "/x",
            json!([]),
            "brazil plot needs at least 2 points in \"x\"",
        ),
        (
            "brazil",
            "/x",
            json!(["a", 2, 3]),
            "\"x\"[0] is not a number",
        ),
        (
            "brazil",
            "/exp",
            json!([1, 2]),
            "\"exp\" has 2 points, expected 3 to match \"x\"",
        ),
        (
            "brazil",
            "/exp",
            Value::Null,
            "missing numeric array \"exp\"",
        ),
        (
            "brazil",
            "/obs",
            json!([1]),
            "\"obs\" has 1 points, expected 3 to match \"x\"",
        ),
        (
            "nll",
            "/curves",
            json!([]),
            "\"curves\" must contain at least one curve",
        ),
        ("nll", "/curves", json!(7), "missing \"curves\" array"),
        (
            "nll",
            "/curves/0/x",
            json!([1]),
            "curve \"a\": x and y must have equal length >= 2",
        ),
        (
            "nll",
            "/curves/0/y",
            Value::Null,
            "missing numeric array \"y\"",
        ),
        ("gof", "/toys", json!([]), "\"toys\" cannot be empty"),
        (
            "gof",
            "/toys",
            json!([1, "b"]),
            "\"toys\"[1] is not a number",
        ),
        (
            "gof",
            "/observed",
            json!("x"),
            "missing numeric \"observed\"",
        ),
        ("roc", "/curves", json!([]), "\"curves\" cannot be empty"),
        (
            "roc",
            "/curves/0/sig_eff",
            json!([1]),
            "curves[0] requires matching \"sig_eff\" and \"bkg_eff\" (>= 2 points)",
        ),
        (
            "roc",
            "/curves/0/bkg_eff",
            Value::Null,
            "missing numeric array \"bkg_eff\"",
        ),
        ("eff", "/series", json!([]), "\"series\" cannot be empty"),
        (
            "eff",
            "/series/0/edges",
            json!([3, 2, 1]),
            "series[0].edges must be strictly increasing with >= 2 values",
        ),
        (
            "eff",
            "/series/0/passed",
            json!([1]),
            "series[0] passed/total length must match 2 bins",
        ),
        (
            "eff",
            "/series/1/x_err",
            json!([1]),
            "series[1].x_err length mismatch",
        ),
        (
            "eff",
            "/series/1/eff",
            json!([1]),
            "series[1].eff length must match 2 bins",
        ),
        (
            "eff",
            "/series/1/err_lo",
            json!([1]),
            "series[1] error array length mismatch",
        ),
        ("eff", "/ratio_ref", json!(9), "ratio_ref 9 out of range"),
        (
            "forest",
            "/entries",
            json!([]),
            "\"entries\" cannot be empty",
        ),
        (
            "forest",
            "/entries/1/value",
            json!("x"),
            "entries[1] missing numeric \"value\"",
        ),
        (
            "matrix",
            "/x_labels",
            json!([]),
            "\"x_labels\" cannot be empty",
        ),
        (
            "matrix",
            "/x_labels",
            json!([1]),
            "\"x_labels\" must contain strings",
        ),
        (
            "matrix",
            "/values",
            json!([[1, 2]]),
            "\"values\" has 1 rows, expected 2 to match y_labels",
        ),
        (
            "matrix",
            "/values/1",
            json!([1]),
            "values[1] has 1 columns, expected 2",
        ),
        ("matrix", "/values/1", json!(1), "values[1] is not an array"),
        (
            "matrix",
            "/values/1/0",
            json!("x"),
            "values[1][0] is not a number",
        ),
        (
            "matrix",
            "/z_levels",
            json!([2, 1]),
            "\"z_levels\" must be finite and strictly increasing with >= 2 values",
        ),
    ];
    for (kind, place, value, message) in cases {
        let mut spec = sample(kind);
        *spec.pointer_mut(place).unwrap() = value;
        assert_eq!(
            draw(kind, &spec),
            Err(message.to_string()),
            "{kind} {place}"
        );
    }
}
