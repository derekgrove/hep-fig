//! Scene parser and semantic archetype stress tests (`dist1d`, `plane2d`, `curve1d`, `table2d`, `summary1d`).

use hep_fig::scene::archetypes::{self, ARCHETYPE_NAMES};
use hep_fig::scene::{draw, FigureSpec};
use serde_json::{json, Value};

use crate::soon;

fn compile(kind: &str, spec: &Value) -> Result<FigureSpec, String> {
    match kind {
        "figure" => FigureSpec::from_value(spec),
        _ => archetypes::compile_json(kind, &spec.to_string()),
    }
}

/// Compiles and renders `spec`, asserting success.
fn drawn(kind: &'static str, spec: Value) -> String {
    let what = format!("{kind} {spec}");
    let drawing = soon(&what, move || Ok(draw(&compile(kind, &spec)?)?.svg()));
    drawing.unwrap_or_else(|e: String| panic!("{what}: {e}"))
}

/// Compiles `spec` and asserts it returns an error message.
fn refused(kind: &'static str, spec: Value) -> String {
    let what = format!("{kind} {spec}");
    let result = soon(&what, move || compile(kind, &spec).map(|_| ()));
    result.expect_err(&what)
}

/// Comprehensive sample spec for each archetype exercising most supported fields.
fn full_specs() -> Vec<(&'static str, Value)> {
    vec![
        (
            "figure",
            json!({
                "width": 900, "height": 700, "experiment": "cms", "extra_lines": ["one", "two"], "label_loc": 0,
                "layout": {"kind": "grid", "rows": 2, "cols": 2, "gap": 8, "width_ratios": [2, 1], "heights": [1, 2]},
                "sidebar": {"side": "right", "width_frac": 0.3, "blocks": [
                    {"kind": "legend", "panel": 0}, {"kind": "note", "text": "n", "border": "red"},
                    {"kind": "style_key", "entries": [{"label": "a", "line": {"color": "C1", "style": "dashed"}}]},
                ]},
                "panels": [
                    {
                        "x_axis": {"title": "x", "range": [0, 3], "categories": ["a", "b", "c"], "label_angle": -45,
                            "brackets": [{"spans": [[0, 2, "ab"], [2, 3, "c"]], "counts": [2, 1]}]},
                        "y_axis": {"title": "y", "range": [0.1, 100], "log": true},
                        "y2_axis": {"title": "y2", "range": [0, 1]},
                        "legend": {"pos": "top-right", "ncol": 2, "entries": [{"label": "e", "fill": "C2"}]},
                        "layers": [
                            {"kind": "hist_stack", "edges": [0, 1, 2, 3], "series": [{"values": [1, 2, 3], "label": "s"}],
                                "uncertainty": {"errors": [1, 1, 1], "hatch": "///"}},
                            {"kind": "hist", "edges": [0, 1, 2, 3], "values": [1, 2, 3], "errors_lo": [0, 1, 1]},
                            {"kind": "data", "values": [1, 2, 3], "error_mode": "garwood", "syst_hi": [1, 1, 1]},
                            {"kind": "bars", "values": [1, -2, 3], "baseline": 0},
                            {"kind": "error_rows", "values": [1, 2, 3], "stat": [1, 1, 1], "tot_lo": [2, 2, 2]},
                            {"kind": "curve", "x": [0, 1, 2], "y": [1, 2, 3], "axis": "y2", "marker": "circle"},
                            {"kind": "vline", "x": 1, "label": "v"}, {"kind": "hline", "y": 1},
                            {"kind": "vspan", "x0": 0, "x1": 1}, {"kind": "hspan", "y0": 1, "y1": 2},
                            {"kind": "arrow", "x1": 0, "y1": 1, "x2": 1, "y2": 2, "text": "t", "box": true},
                            {"kind": "annotation", "text": "a", "x": 0.5, "y": 0.5, "coords": "axes"},
                        ],
                    },
                    {
                        "colorbar": {"show": true, "z_range": [0, 5], "n_levels": 5, "custom_stops": [[0, "white"], [1, "red"]]},
                        "layers": [
                            {"kind": "heatmap", "x_edges": [0, 1, 2], "y_edges": [0, 1], "values": [[1, 2]], "annotate": true},
                            {"kind": "heatmap", "scatter": [[0, 0, 1], [1, 0, 2], [0, 1, 3]], "nx": 4, "ny": 4},
                            {"kind": "contours", "from_heatmap": true, "levels": [1.5]},
                            {"kind": "band", "x": [0, 1], "y_lo": [0, 0], "y_hi": [1, 1], "hatch": "x"},
                        ],
                    },
                    {"inset": {"parent": 0, "rect": [0.5, 0.5, 0.3, 0.3]}, "layers": [{"kind": "hline", "y": 1}]},
                ],
            }),
        ),
        (
            "dist1d",
            json!({
                "edges": [0, 1, 2, 3], "x_title": "x", "y_title": "y", "log_y": true, "x_range": [0, 3],
                "stack": [{"values": [1, 2, 3], "label": "a"}, {"values": [2, 2, 2], "color": "C1"}],
                "stack_uncertainty": {"errors": [1, 1, 1], "label": "unc"},
                "overlays": [{"values": [3, 3, 3], "errors": [1, 1, 1], "label": "o"}],
                "signals": [{"values": [1, 1, 5], "edges": [0, 1, 2, 3]}],
                "data": {"values": [3, 5, 4], "error_mode": "garwood", "syst_lo": [1, 1, 1], "syst_hi": [1, 1, 1]},
                "cut_arrows": [{"x": 1, "direction": "left", "label": "cut", "length_frac": 0.1, "y_frac": 0.5}],
                "vlines": [{"x": 2, "span_pads": true, "label": "v"}, 1], "hlines": [2],
                "vspans": [{"x0": 0, "x1": 1}], "annotations": [{"text": "t", "x": 1, "y": 1}],
                "legend_pos": "top-left",
                "bottom_pads": [
                    {"kind": "ratio", "model_errors": [1, 1, 1], "height": 1, "y_range": [0, 2]},
                    {"kind": "pull", "prefit": {"values": [1, 2, 3], "divide_by_model": true}, "width_frac": 0.5},
                    {"kind": "significance", "data": [1, 2, 3], "model": [2, 2, 2],
                        "overlays": [{"values": [1, 1, 1], "label": "o"}], "curves": [{"x": [0, 3], "y": [1, 1]}]},
                    {"values": [1, 1, 1], "errors_lo": [1, 1, 1], "errors_hi": [1, 1, 1], "vlines": [1]},
                ],
            }),
        ),
        (
            "plane2d",
            json!({
                "x_title": "x", "y_title": "y", "log_x": false,
                "heatmap": {"x_edges": [1, 2, 3], "y_edges": [1, 2], "values": [[1, 2]]},
                "colorbar": {"title": "z", "log_z": true},
                "iso_contours": [{"levels": [1.5], "smooth": true}],
                "bands": [{"x": [1, 2], "y_lo": [1, 1], "y_hi": [2, 2]}, {"polygons": [[[1, 1], [2, 1], [2, 2]]]}],
                "contours": [
                    {"label": "c", "obs": [[1, 1], [2, 2]], "exp": {"x": [1, 2], "y": [2, 1]}, "width": 2},
                    {"segments": [[[1, 1], [3, 2]]], "color": "C1"},
                    {"exp": {"segments": [[[1, 1], [3, 2]]]}},
                ],
                "regions": [
                    {"kind": "forbidden_wedge", "slope": 1, "intercept": 0.1, "side": "above", "label": "w"},
                    {"vspan": {"x0": 1, "x1": 1.2}}, {"y0": 1, "y1": 1.1},
                ],
                "forbidden_wedge": {"slope": -1, "intercept": 3, "side": "below", "text": "t", "text_x": 2, "text_y": 1},
                "inset": {"rect": [0.5, 0.1, 0.3, 0.3], "x_range": [1, 2], "y_range": [1, 2]},
                "sidebar": {"blocks": [{"kind": "legend", "panel": 0}]},
                "arrows": [{"x1": 1, "y1": 1, "x2": 2, "y2": 2}],
            }),
        ),
        (
            "curve1d",
            json!({
                "brazil": {"x": [1, 2, 3], "exp": [3, 2, 1], "exp_m1": [2, 1, 0.5], "exp_p1": [4, 3, 2],
                    "obs": [3, 1, 1], "theory": [2, 2, 2], "ref_line": 1, "orientation": "vertical"},
                "bands": [{"x_lo": [0, 0], "x_hi": [1, 1], "y": [1, 2], "center_x": [0.5, 0.5]}],
                "curves": [{"x": [1, 2, 3], "y": [1, 2, 3], "label": "c"}, {"x": [1, 3], "y": [2, 2]}],
                "points": [
                    {"x": [1, 2, 3], "values": [1, 2, 3], "stat": [1, 1, 1], "syst": [1, 1, 1]},
                    {"edges": [1, 2, 3], "clopper_pearson": {"passed": [1, 2], "total": [3, 4]}},
                    {"x": [1, 2], "y": [5, 6], "error_mode": "sqrt", "axis": "y2"},
                ],
                "y2_axis": {"title": "y2", "range": [0, 10]},
                "ratio_pad": {"ref_index": 0, "y_range": [0, 2], "height": 1},
                "x_range": [1, 3], "log_x": true,
            }),
        ),
        (
            "table2d",
            json!({
                "x_labels": ["a", "b"], "y_labels": ["c", "d"], "values": [[1, -2], [null, 4]], "fmt": ".1f",
                "dividers_x": [1], "dividers_y": [{"y": 1, "color": "red"}], "z_range": [-3, 3], "n_levels": 6,
                "x_label_angle": -90, "x_label_size": 0.02, "brackets": [{"spans": [[0, 2, "ab"]]}],
            }),
        ),
        (
            "summary1d",
            json!({
                "labels": ["a", "b"], "orientation": "vertical", "ref_line": {"value": 1}, "ref_band": [0.5, 1.5],
                "series": [
                    {"values": [1, 2], "stat": [1, 1], "syst": [1, 1], "connect": true, "label": "s"},
                    {"values": [2, null], "stat_lo": [1, 1], "tot": [2, 2]},
                ],
                "bars": {"values": [1, -1]}, "range": [0, 5], "log": false,
            }),
        ),
    ]
}

/// Hostile JSON values substituted across fields to probe validation.
fn odd_values() -> Vec<Value> {
    let mut deep = json!([]);
    for _ in 0..40 {
        deep = json!([deep]);
    }
    vec![
        Value::Null,
        json!(true),
        json!(0),
        json!(-1),
        json!(1e308),
        json!(-1.7e308),
        json!(5e-324),
        json!(u64::MAX),
        json!(i64::MIN),
        json!(""),
        json!("none"),
        json!("漢"),
        json!(" #{_^\\"),
        json!([]),
        json!({}),
        json!([null]),
        json!([{}]),
        json!([[]]),
        json!([-1.7e308, 1.7e308]),
        json!([0, u64::MAX]),
        json!([1, 1, 1, 1, 1, 1, 1]),
        deep,
    ]
}

/// Collects JSON pointers for every value inside `v`.
fn pointers(v: &Value, at: &str, out: &mut Vec<String>) {
    let mut visit = |key: &str, child: &Value| {
        let pointer = format!("{at}/{key}");
        out.push(pointer.clone());
        pointers(child, &pointer, out);
    };
    match v {
        Value::Object(fields) => fields.iter().for_each(|(key, child)| visit(key, child)),
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                visit(&i.to_string(), child);
            }
        }
        _ => {}
    }
}

#[test]
fn full_specs_draw() {
    for (kind, spec) in full_specs() {
        assert!(drawn(kind, spec).contains("<svg"), "{kind}");
    }
}

#[test]
fn an_odd_value_anywhere_compiles_or_gets_a_message() {
    for (kind, spec) in full_specs() {
        let mut places = Vec::new();
        pointers(&spec, "", &mut places);
        for place in places {
            let (spec, what) = (spec.clone(), format!("{kind} with an odd {place}"));
            soon(&what, move || {
                for odd in odd_values() {
                    let mut spec = spec.clone();
                    *spec.pointer_mut(&place).unwrap() = odd;
                    if let Err(message) = compile(kind, &spec) {
                        assert!(!message.is_empty());
                    }
                }
            });
        }
    }
}

#[test]
fn a_root_that_is_no_spec_is_refused() {
    for kind in ARCHETYPE_NAMES.iter().copied().chain(["figure"]) {
        for root in [json!(null), json!(1), json!("x"), json!([]), json!({})] {
            assert!(!refused(kind, root).is_empty());
        }
        assert!(!archetypes::compile_json(kind, "{\"edges\": [1, 2")
            .unwrap_err()
            .is_empty());
    }
}

#[test]
fn figures_without_anything_to_show_still_draw() {
    let gaps = json!([null, null]);
    for (kind, spec) in [
        ("dist1d", json!({"data": []})),
        (
            "dist1d",
            json!({"data": gaps, "log_y": true, "ratio": true, "pull": true, "significance": true}),
        ),
        (
            "dist1d",
            json!({"stack": [{"values": [0, 0]}], "data": [0, 0], "log_y": true, "ratio": true, "significance": true}),
        ),
        (
            "dist1d",
            json!({"stack": [{"values": [-1, -2]}], "data": [-3, 5], "log_y": true, "ratio": true, "pull": true}),
        ),
        (
            "dist1d",
            json!({"edges": [-2, -1, 0], "data": [1, 2], "log_x": true, "cut_arrows": [{"x": -1, "label": "c"}]}),
        ),
        (
            "plane2d",
            json!({"heatmap": {"x_edges": [0, 1], "y_edges": [0, 1], "values": [[null]]}, "colorbar": {"log_z": true}}),
        ),
        (
            "plane2d",
            json!({"heatmap": {"x_edges": [0, 1], "y_edges": [0, 1], "values": [[-1]]}, "log_x": true, "log_y": true}),
        ),
        (
            "plane2d",
            json!({"contours": [{"obs": [], "exp": [[1, 1]]}], "x_range": [0, 1], "y_range": [0, 1]}),
        ),
        (
            "curve1d",
            json!({"curves": [{"x": gaps, "y": gaps}, {"x": gaps, "y": gaps}], "ratio_pad": true, "log_x": true}),
        ),
        (
            "curve1d",
            json!({"points": [{"y": gaps}, {"y": []}, {"y": [0]}], "ratio_pad": true, "log_y": true}),
        ),
        (
            "curve1d",
            json!({"points": [{"clopper_pearson": {"passed": [0, 5, -1, 3], "total": [0, 4, 3, -1]}}]}),
        ),
        (
            "table2d",
            json!({"x_labels": [""], "values": [[null]], "palette": "rdbu", "log_z": true}),
        ),
        (
            "summary1d",
            json!({"labels": [""], "series": [{"values": [null], "stat": [null]}], "log": true}),
        ),
        (
            "summary1d",
            json!({"labels": ["a"], "bars": {"values": [-1]}, "orientation": "vertical", "log": true}),
        ),
    ] {
        let svg = drawn(kind, spec.clone());
        assert!(
            !svg.contains("NaN") && !svg.contains("inf"),
            "{kind} {spec}"
        );
    }
}

#[test]
fn a_pad_whose_model_has_other_bins_than_the_errors_gets_a_message() {
    let spec = |kind: &str, extra: Value| {
        let mut pad = json!({"kind": kind, "model": [4, 5, 6]});
        pad.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({
            "edges": [0, 1, 2, 3],
            "data": [5, 6, 7],
            "overlays": [{"edges": [0, 1, 3], "values": [9, 9], "errors": [1, 1]}],
            "bottom_pads": [pad],
        })
    };
    for kind in ["pull", "significance"] {
        assert_eq!(
            refused("dist1d", spec(kind, json!({}))),
            "bottom_pads[0].model_errors length (2) != 3"
        );
        assert_eq!(
            refused("dist1d", spec(kind, json!({"model_errors": [1, 1]}))),
            "bottom_pads[0].model_errors_lo length (2) != 3"
        );
        drawn("dist1d", spec(kind, json!({"model_errors": [1, 1, 1]})));
        // Explicit pad values or mismatched data lengths bypass error propagation.
        drawn("dist1d", spec(kind, json!({"values": [1, 2, 3]})));
        drawn("dist1d", spec(kind, json!({"data": [1, 2]})));
    }
}

#[test]
fn a_wedge_across_the_whole_range_of_numbers_compiles() {
    for range in [[-1.7e308, 1.7e308], [0.0, 1.7e308], [1e-308, 1e300]] {
        for log in [false, true] {
            let spec = json!({
                "x_range": range, "y_range": range, "log_x": log, "log_y": log,
                "regions": [
                    {"slope": 1, "label": "above"},
                    {"slope": -1e300, "intercept": 1e308, "side": "below", "label": "below"},
                ],
            });
            let what = spec.to_string();
            let _ = soon(&what, move || compile("plane2d", &spec).map(|_| ()));
        }
    }
}

#[test]
fn spans_up_to_the_greatest_integer_are_read() {
    let brackets = json!([{"spans": [[0, u64::MAX, "all"], [u64::MAX, 0, "none"], [1, 2]]}]);
    let figure = json!({"panels": [{"x_axis": {"categories": ["a", "b"], "brackets": brackets}}]});
    assert!(soon("bracket spans", move || compile("figure", &figure)).is_ok());
}

/// Verifies ratio-pad curve interpolation scales near-linearly on 60,000-point sorted curves.
#[test]
fn ratios_of_long_curves_are_quick() {
    let curve = |n: usize| {
        let x: Vec<f64> = (0..n).map(|i| i as f64 / n as f64).collect();
        json!({"x": x, "y": vec![2.0; n]})
    };
    let spec = json!({"curves": [curve(60_000), curve(60_001)], "ratio_pad": true});
    let figure = soon("ratio of long curves", move || compile("curve1d", &spec)).unwrap();
    assert_eq!(figure.panels.len(), 2);
}
