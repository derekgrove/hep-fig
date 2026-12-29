//! Binned plot specs (`hist`, `hist2d`, `overlay`, `spectrum`, `massfit`) and shared plot validation.

use hep_fig::plots::{hist, hist2d, massfit, overlay, spectrum};
use serde_json::{json, Value};

use super::soon;

/// Renders `text` for plot `kind` and returns its SVG string or error message.
fn draw(plot: &str, text: &str) -> Result<String, String> {
    let (plot, text) = (plot.to_string(), text.to_string());
    soon(&format!("{plot} {text}"), move || {
        let canvas = match plot.as_str() {
            "hist" => hist::draw(&hist::HistSpec::from_json(&text)?),
            "hist2d" => hist2d::draw(&hist2d::Hist2dSpec::from_json(&text)?),
            "overlay" => overlay::draw(&overlay::OverlaySpec::from_json(&text)?),
            "spectrum" => spectrum::draw(&spectrum::SpectrumSpec::from_json(&text)?),
            "massfit" => massfit::draw(&massfit::MassFitSpec::from_json(&text)?),
            _ => unreachable!("no plot {plot}"),
        };
        canvas.map(|canvas| canvas.svg())
    })
}

/// Invalid `(plot_kind, spec_json, expected_error_substring)` test case.
const REFUSED: &[(&str, &str, &str)] = &[
    (
        "hist",
        r#"{"histograms":[]}"#,
        r#""histograms" cannot be empty"#,
    ),
    (
        "hist",
        r#"{"values":[]}"#,
        "histogram[0].values cannot be empty",
    ),
    (
        "hist",
        r#"{"values":[1,"2"]}"#,
        r#""values"[1] is not a number"#,
    ),
    (
        "hist",
        r#"{"edges":["a"],"values":[1]}"#,
        r#""edges"[0] is not a number"#,
    ),
    (
        "hist",
        r#"{"edges":[0,0,1],"values":[1,2]}"#,
        r#""edges" must be finite and strictly increasing with >= 2 values"#,
    ),
    (
        "hist",
        r#"{"bins":[1,0],"values":[1]}"#,
        r#""bins" must be finite and strictly increasing with >= 2 values"#,
    ),
    (
        "hist",
        r#"{"edges":[0,1,2,3],"values":[1]}"#,
        "histogram[0] has 1 values but 4 edges (expected 2 edges)",
    ),
    (
        "hist",
        r#"{"values":[1,2],"errors":[1]}"#,
        "histogram[0].errors length mismatch",
    ),
    (
        "hist",
        r#"{"values":[1,2],"errors_lo":[1],"errors_hi":[1,1]}"#,
        "histogram[0] errors_lo/errors_hi length mismatch",
    ),
    (
        "hist",
        r#"{"samples":[1,2],"weights":[1]}"#,
        "histogram[0].weights length (1) != samples length (2)",
    ),
    (
        "hist",
        r#"{"values":[1],"vlines":["x"]}"#,
        r#"vlines[0] missing numeric "x""#,
    ),
    (
        "hist",
        r#"{"values":[1,2],"bin_scale":"log"}"#,
        "logarithmic bin edges require strictly positive lower bound",
    ),
    (
        "hist",
        r#"{"edges":[-2,-1],"values":[1],"log_x":true}"#,
        "cannot determine valid x range (check positive edges for log_x)",
    ),
    (
        "hist",
        r#"{"values":[1,2],"log_x":true,"x_range":[0,5]}"#,
        "log_x requires positive x_range lower bound (got 0)",
    ),
    (
        "hist",
        r#"{"values":[1,2],"log_y":true,"y_range":[-1,5]}"#,
        "log_y requires positive y_range lower bound (got -1)",
    ),
    (
        "hist",
        r#"{"stacked":true,"histograms":[{"values":[1,2]},{"values":[1,2,3]}]}"#,
        "stacked histograms must share identical bin edges (mismatch at index 1)",
    ),
    (
        "hist2d",
        "{}",
        r#"missing 2D array "values", unbinned "x"/"y", or bands/overlays with x_range/y_range"#,
    ),
    ("hist2d", r#"{"values":[]}"#, r#""values" cannot be empty"#),
    ("hist2d", r#"{"values":[1]}"#, "values[0] is not an array"),
    ("hist2d", r#"{"values":[[]]}"#, "values[0] cannot be empty"),
    (
        "hist2d",
        r#"{"values":[[1],2]}"#,
        "values[1] is not an array",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[1]]}"#,
        "values[1] has 1 columns, expected 2 to match x_edges",
    ),
    (
        "hist2d",
        r#"{"values":[[1,"a"]]}"#,
        "values[0][1] is not a number",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"x_edges":[0,1]}"#,
        "values columns (2) do not match x_edges (1 bins)",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"y_edges":[0,1]}"#,
        "values rows (2) do not match y_edges (1 bins)",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"x_edges":[1,0]}"#,
        r#""x_edges" must be strictly increasing with >= 2 finite values"#,
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"z_levels":[1]}"#,
        r#""z_levels" must be strictly increasing with >= 2 finite values"#,
    ),
    (
        "hist2d",
        r#"{"x":[1],"y":[]}"#,
        r#""x" and "y" must be non-empty arrays of equal length"#,
    ),
    (
        "hist2d",
        r#"{"x":[1],"y":[1],"weights":[]}"#,
        r#""weights" length (0) != "x" length (1)"#,
    ),
    (
        "hist2d",
        r#"{"x":[1],"y":[1],"x_bins":[1]}"#,
        r#""x_bins" must be strictly increasing with >= 2 finite values"#,
    ),
    (
        "hist2d",
        r#"{"x":[1],"y":[1],"y_edges":[3,2]}"#,
        r#""y_edges" must be strictly increasing with >= 2 finite values"#,
    ),
    (
        "hist2d",
        r#"{"x":[-1],"y":[1],"log_x":true}"#,
        "samples for x_edges contain no finite values in range",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"log_x":true,"x_edges":[-2,-1,0]}"#,
        "log_x requires positive x_edges",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"log_y":true,"y_edges":[-2,-1,0]}"#,
        "log_y requires positive y_edges",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"log_x":true,"x_range":[0,1]}"#,
        "log_x requires positive x_range lower bound (got 0)",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"log_y":true,"y_range":[-1,1]}"#,
        "log_y requires positive y_range lower bound (got -1)",
    ),
    (
        "hist2d",
        r#"{"vlines":[-1],"log_x":true,"y_range":[1,2]}"#,
        "cannot determine x range: provide values, x_range, or bands/overlays",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"palette":["red"]}"#,
        r#"custom "palette" array requires at least 2 colours"#,
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"palette":["red",1]}"#,
        "palette[1] must be a colour string",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"palette":["red","mud"]}"#,
        "palette[1]: unknown colour 'mud'",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"palette_stops":[[0,"red"]]}"#,
        r#""palette_stops" requires at least 2 [stop, color] entries"#,
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"palette_stops":[0,1]}"#,
        "palette_stops[0] must be [stop, color]",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"palette_stops":[["a","red"],[1,"red"]]}"#,
        "palette_stops[0][0] is not a number",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"palette_stops":[[0,1],[1,"red"]]}"#,
        "palette_stops[0][1] is not a string",
    ),
    (
        "hist2d",
        r#"{"values":[[1,2],[3,4]],"palette_stops":[[0,"mud"],[1,"red"]]}"#,
        "palette_stops[0]: unknown colour 'mud'",
    ),
    (
        "hist2d",
        r#"{"bands":[{}]}"#,
        "bands[0] needs polygon/polygons, x+y, or x_lo/y_lo/x_hi/y_hi",
    ),
    (
        "hist2d",
        r#"{"bands":[{"polygon":3}]}"#,
        "bands[0].polygon must be an array of [x, y] pairs",
    ),
    (
        "hist2d",
        r#"{"bands":[{"polygons":[[1]]}]}"#,
        "bands[0].polygons[0][0] must be [x, y]",
    ),
    (
        "hist2d",
        r#"{"bands":[{"polygon":[["a",1]]}]}"#,
        "bands[0].polygon[0][0] is not a number",
    ),
    (
        "hist2d",
        r#"{"bands":[{"polygon":[[1]]}]}"#,
        "bands[0].polygon[0][1] is not a number",
    ),
    (
        "hist2d",
        r#"{"bands":[{"x":[1,2],"y":[1,2]}]}"#,
        "bands[0] x/y polygon needs >= 3 matching points",
    ),
    (
        "hist2d",
        r#"{"bands":[{"x_lo":[1],"y_lo":[1],"x_hi":[1],"y_hi":[1]}]}"#,
        "bands[0] x_lo/y_lo/x_hi/y_hi length mismatch",
    ),
    (
        "hist2d",
        r#"{"overlays":[{"x":[1],"y":[]}]}"#,
        "overlays[0] x/y length mismatch",
    ),
    (
        "overlay",
        r#"{"edges":[1],"series":[{"values":[1,2]}]}"#,
        r#""edges" must have at least 2 entries"#,
    ),
    (
        "overlay",
        r#"{"edges":[1,1],"series":[{"values":[1,2]}]}"#,
        r#""edges" must be strictly increasing"#,
    ),
    (
        "overlay",
        r#"{"edges":[0,1,2]}"#,
        r#"missing array "series""#,
    ),
    (
        "overlay",
        r#"{"edges":[0,1,2],"series":[]}"#,
        r#""series" cannot be empty"#,
    ),
    (
        "overlay",
        r#"{"edges":[0,1],"series":[{"values":[1,2]}]}"#,
        "series[0].values has length 2, expected 1",
    ),
    (
        "overlay",
        r#"{"edges":[0,1,2],"series":[{"values":[1,2],"errors":[1]}]}"#,
        "series[0].errors has length 1, expected 2",
    ),
    (
        "overlay",
        r#"{"edges":[0,1,2],"series":[{"values":[1,2]},{"values":[2,1]}],"ratio_ref":7}"#,
        "ratio_ref 7 out of range (0..2)",
    ),
    ("spectrum", "{}", r#"missing array "series""#),
    (
        "spectrum",
        r#"{"series":[]}"#,
        r#""series" cannot be empty"#,
    ),
    (
        "spectrum",
        r#"{"series":[{"x":[1],"y":[]}]}"#,
        r#"series[0] requires non-empty equal-length "x" and "y""#,
    ),
    (
        "spectrum",
        r#"{"series":[{"x":[1],"y":[1],"stat":[]}]}"#,
        "series[0] uncertainty array length mismatch",
    ),
    (
        "spectrum",
        r#"{"series":[{"x":[1,2],"y":[1,2]}],"theory":[{"x":[1],"y":[1]}]}"#,
        r#"theory[0] requires matching "x" and "y" (>= 2 points)"#,
    ),
    (
        "massfit",
        r#"{"edges":[0,0],"counts":[3,5],"fit_x":[0,2],"fit_y":[3,5]}"#,
        r#""edges" must be strictly increasing with >= 2 values"#,
    ),
    (
        "massfit",
        r#"{"x":[1],"counts":[3,5],"fit_x":[0,2],"fit_y":[3,5]}"#,
        r#""x" requires at least 2 points"#,
    ),
    (
        "massfit",
        r#"{"x":[1,2,3],"counts":[3,5],"fit_x":[0,2],"fit_y":[3,5]}"#,
        r#""counts" length 2 does not match 3 bins"#,
    ),
    (
        "massfit",
        r#"{"x":[1,2],"counts":[3,5],"fit_x":[0,2],"fit_y":[3,5],"errors":[1]}"#,
        r#""errors" length 1 does not match 2 bins"#,
    ),
    (
        "massfit",
        r#"{"x":[1,2],"counts":[3,5],"fit_x":[0,2],"fit_y":[3,5],"pulls":[1]}"#,
        r#""pulls" length 1 does not match 2 bins"#,
    ),
    (
        "massfit",
        r#"{"x":[1,2],"counts":[3,5],"fit_x":[0,2],"fit_y":[3]}"#,
        r#""fit_x" and "fit_y" must have equal length >= 2"#,
    ),
    (
        "massfit",
        r#"{"x":[1,2],"counts":[3,5],"fit_x":[0,2],"fit_y":[3,5],"components":[{"y":[1]}]}"#,
        "components[0] x/y length mismatch",
    ),
];

#[test]
fn refused_specs_get_a_message_that_names_the_field() {
    for (plot, spec, message) in REFUSED {
        assert_eq!(
            draw(plot, spec).map(|_| "a figure").unwrap_err(),
            *message,
            "{plot} {spec}"
        );
    }
}

/// Minimal valid spec for each binned plot kind.
fn small_specs() -> [(&'static str, Value); 6] {
    [
        (
            "hist",
            json!({"edges": [1, 2, 3, 4], "histograms": [
                {"values": [1, 5, 2], "errors": [1, 2, 1]},
                {"values": [2, 1, 3], "draw": "points"},
            ]}),
        ),
        ("hist", json!({"samples": [1.0, 2.0, 2.5, 9.0], "nbins": 3})),
        (
            "hist2d",
            json!({"values": [[1, 2, 3], [4, 5, 6]], "colorbar": true, "contours": [2.5]}),
        ),
        (
            "overlay",
            json!({"edges": [1, 2, 3], "series": [
                {"values": [1, 4], "errors": [1, 1]},
                {"values": [2, 3], "errors": [1, 2]},
            ]}),
        ),
        (
            "spectrum",
            json!({
                "series": [{"x": [1, 2, 4], "y": [3, 2, 1], "stat": [0.5, 0.2, 0.1], "syst": [0.1, 0.2, 0.3]}],
                "theory": [{"x": [1, 4], "y": [3, 1], "err_lo": [1, 1], "err_hi": [1, 1]}],
                "ref_line": 1, "norm_err": 0.1,
            }),
        ),
        (
            "massfit",
            json!({"edges": [1, 2, 3], "counts": [4, 9], "fit_x": [1, 2, 3], "fit_y": [3, 7, 9]}),
        ),
    ]
}

/// Invokes `visit` with a copy of `spec` for each numeric leaf replaced by `value`.
fn with_each_number_replaced(spec: &Value, value: f64, visit: &mut dyn FnMut(&Value)) {
    fn numbers(v: &Value, at: String, found: &mut Vec<String>) {
        match v {
            Value::Number(_) => found.push(at),
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    numbers(item, format!("{at}/{i}"), found);
                }
            }
            Value::Object(fields) => {
                for (key, field) in fields {
                    numbers(field, format!("{at}/{key}"), found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    numbers(spec, String::new(), &mut found);
    for at in found {
        let mut changed = spec.clone();
        *changed.pointer_mut(&at).unwrap() = json!(value);
        visit(&changed);
    }
}

#[test]
fn any_single_extreme_number_gives_a_figure_or_a_message() {
    for (plot, spec) in small_specs() {
        assert!(draw(plot, &spec.to_string()).is_ok(), "{plot} {spec}");
        for (log_x, log_y) in [(false, false), (true, true)] {
            let mut spec = spec.clone();
            spec["log_x"] = json!(log_x);
            spec["log_y"] = json!(log_y);
            for extreme in [0.0, -1.0, 5e-324, 1e-30, 1e30, -1e308, 1.7e308] {
                with_each_number_replaced(&spec, extreme, &mut |changed| {
                    if let Ok(svg) = draw(plot, &changed.to_string()) {
                        assert!(svg.len() < 5_000_000, "{plot} {changed}");
                    }
                });
            }
        }
    }
}

#[test]
fn an_error_far_beyond_the_axis_is_hatched_with_a_bounded_number_of_lines() {
    let hatched = |error: f64| {
        let spec = json!({
            "edges": [0, 1, 2],
            "y_range": [0.0, 100.0],
            "histograms": [{"values": [50, 70], "errors": [10, error], "error_style": "hatch"}]
        });
        draw("hist", &spec.to_string()).unwrap()
    };
    let far = hatched(1e9);
    assert!(far.len() < 200_000, "{} bytes", far.len());
    // Clipped hatching on the page stays identical regardless of how large the off-scale error is.
    assert_eq!(hatched(1e12), far);
    assert_eq!(hatched(1e300), far);
    let lines = |svg: &str| svg.matches("<line").count();
    assert!(lines(&far) <= lines(&hatched(100.0)) + 200);
    assert!(lines(&far) > lines(&hatched(0.0)) + 50);
}

#[test]
fn a_theory_band_needs_an_error_for_every_point() {
    let spec = |low: Value, high: Value| {
        let theory = json!([{"x": [1, 2, 3], "y": [1, 2, 3], "err_lo": low, "err_hi": high}]);
        json!({"series": [{"x": [1], "y": [1]}], "theory": theory}).to_string()
    };
    let refused = Err("theory[0] requires \"err_lo\" and \"err_hi\" for every point".to_string());
    assert_eq!(
        draw("spectrum", &spec(json!([1]), json!([1, 1, 1]))),
        refused
    );
    assert_eq!(
        draw("spectrum", &spec(json!([1, 1, 1]), json!([]))),
        refused
    );
    // Only one error side draws no band; trailing extra errors are ignored safely.
    assert!(draw("spectrum", &spec(json!([1]), Value::Null)).is_ok());
    assert!(draw("spectrum", &spec(json!([1, 1, 1, 1]), json!([1, 1, 1, 1]))).is_ok());
}

#[test]
fn very_small_contents_have_a_log_colour_scale_of_their_own() {
    let svg = |values: Value, z_range: Value| {
        let spec = json!({
            "log_z": true, "values": values, "z_range": z_range, "show_colorbar": false,
        });
        draw("hist2d", &spec.to_string()).unwrap()
    };
    svg(json!([[0, 0], [0, 1e-300]]), Value::Null);
    // Identical relative positions across scaled log ranges map to identical colors.
    let expected = svg(json!([[1.0, 1e10, 1e20]]), json!([1.0, 1e20]));
    for (cells, range) in [
        (json!([[1e-20, 1e-10, 1.0]]), json!([1e-20, 1.0])),
        (json!([[1e-300, 1e-290, 1e-280]]), json!([1e-300, 1e-280])),
        (json!([[1e-300, 1e-290, 1e-280]]), Value::Null),
    ] {
        assert_eq!(svg(cells.clone(), range), expected, "{cells}");
    }
}

#[test]
fn samples_draw_the_same_figure_as_their_counts() {
    // A sample on an internal edge belongs to the upper bin; the final edge belongs to the last bin.
    let edges = json!([0, 1, 2, 4]);
    let samples = json!([-1.0, 0.0, 0.5, 1.0, 3.9, 4.0, 4.5]);
    for (flow, counts) in [("ignore", [2, 1, 2]), ("clamp", [3, 1, 3])] {
        let filled = json!({"edges": edges, "samples": samples, "flow": flow});
        let given = json!({"edges": edges, "values": counts});
        assert_eq!(
            draw("hist", &filled.to_string()).unwrap(),
            draw("hist", &given.to_string()).unwrap(),
            "{flow}"
        );
        let filled = json!({
            "x_edges": edges, "x": samples, "y_edges": [0, 1], "y": [0, 0, 0, 0, 1, 1, 1],
            "weights": [2, 2, 2, 2, 2, 2, 2], "flow": flow,
        });
        let given = json!({
            "x_edges": edges, "y_edges": [0, 1], "values": [counts.map(|n| 2 * n)],
        });
        assert_eq!(
            draw("hist2d", &filled.to_string()).unwrap(),
            draw("hist2d", &given.to_string()).unwrap(),
            "{flow}"
        );
    }
}

#[test]
fn normalized_contents_do_not_depend_on_their_scale() {
    for normalize in ["unit", "density", "row", "col"] {
        let svg = |scale: i32| {
            let row = |cells: [i32; 3]| cells.map(|z| z * scale);
            let values = json!([row([1, 2, 4]), row([8, 16, 32])]);
            let spec = json!({"values": values, "x_edges": [0, 1, 3, 4], "normalize": normalize});
            draw("hist2d", &spec.to_string()).unwrap()
        };
        assert_eq!(svg(1), svg(1024), "{normalize}");
    }
}

#[test]
fn absurd_bin_counts_give_a_figure_or_a_message() {
    for bins in [json!(0), json!(-3), json!(2.5), json!(u64::MAX), json!([])] {
        let hist = json!({"samples": [1, 2, 3], "bins": bins});
        let hist2d = json!({"x": [1, 2, 3], "y": [1, 2, 3], "bins": bins});
        let pair = json!({"x": [1, 2, 3], "y": [1, 2, 3], "bins": [bins, bins]});
        for (plot, spec) in [("hist", hist), ("hist2d", hist2d), ("hist2d", pair)] {
            if let Ok(svg) = draw(plot, &spec.to_string()) {
                assert!(svg.len() < 20_000_000, "{plot} {spec}");
            }
        }
    }
}
