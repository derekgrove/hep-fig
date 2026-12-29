//! Scene IR layout and rendering stress tests (`hep-fig figure`).

use hep_fig::scene::{render, FigureSpec, LayerKind};
use serde_json::{json, Value};

use super::soon;

fn draw(spec: Value) -> Result<String, String> {
    let text = spec.to_string();
    soon(&text.clone(), move || {
        render::draw(&FigureSpec::from_json(&text)?).map(|canvas| canvas.svg())
    })
}

/// Builds a minimal single-panel scene containing one histogram.
fn hist_panel() -> Value {
    json!({"layers": [{"kind": "hist", "values": [1, 3, 2], "label": "Signal"}]})
}

#[test]
fn several_panels_in_a_single_layout_go_below_each_other() {
    let panels = [hist_panel(), hist_panel(), hist_panel()];
    let single = draw(json!({"layout": "single", "panels": panels})).unwrap();
    let stacked = draw(json!({"layout": "stack_v", "panels": panels})).unwrap();
    assert_eq!(single, stacked);
}

#[test]
fn a_canvas_with_no_room_for_its_sidebar_still_gives_a_figure() {
    for (width, height) in [(100, 60), (200, 200), (321, 100), (400, 50)] {
        for layout in ["single", "stack_v", "grid"] {
            let blocks = json!([
                {"kind": "text", "title": "Selection", "lines": ["p_{T} > 20 GeV", "N_{jet} #geq 2"]},
                {"kind": "legend", "panel": 0}
            ]);
            let figure = draw(json!({
                "width": width, "height": height, "layout": layout,
                "sidebar": {"blocks": blocks}, "suptitle": "A title wider than the canvas",
                "panels": [hist_panel()]
            }));
            figure.unwrap_or_else(|e| panic!("{width} x {height} {layout}: {e}"));
        }
    }
}

#[test]
fn a_grid_of_countless_rows_or_columns_is_cut_to_a_size_that_fits_in_memory() {
    for (rows, cols) in [
        (4_000_000_000u64, 1u64),
        (0, 4_000_000_000),
        (4_000_000_000, 4_000_000_000),
    ] {
        let layout = json!({"kind": "grid", "rows": rows, "cols": cols});
        let svg = draw(json!({"layout": layout, "panels": [hist_panel(), hist_panel()]})).unwrap();
        assert!(svg.len() < 1_000_000, "{} bytes", svg.len());
    }
}

#[test]
fn a_figure_of_insets_only_is_refused_when_it_was_built_in_code() {
    let text = json!({"panels": [hist_panel()]}).to_string();
    let mut spec = FigureSpec::from_json(&text).unwrap();
    let inset = json!({"rect": [0.1, 0.1, 0.4, 0.4]});
    let with_inset =
        json!({"panels": [hist_panel(), {"inset": inset, "layers": hist_panel()["layers"]}]});
    spec.panels = FigureSpec::from_json(&with_inset.to_string())
        .unwrap()
        .panels
        .split_off(1);
    let error = soon("insets only", move || render::draw(&spec).map(|c| c.svg())).unwrap_err();
    assert_eq!(
        error,
        "figure spec requires at least one non-inset main panel"
    );
    let mut spec = FigureSpec::from_json(&text).unwrap();
    spec.panels.clear();
    assert!(soon("no panel", move || render::draw(&spec).map(|c| c.svg())).is_err());
}

fn heatmap(layer: Value) -> Result<String, String> {
    let mut heatmap = json!({"kind": "heatmap", "x_edges": [0, 1, 2, 3], "y_edges": [0, 1, 2]});
    let fields = layer.as_object().unwrap().clone();
    heatmap.as_object_mut().unwrap().extend(fields);
    draw(json!({"panels": [{"layers": [heatmap]}]}))
}

#[test]
fn heatmap_rows_of_the_wrong_length_leave_cells_empty_or_values_unused() {
    for rasterize in ["always", "never"] {
        let map = |values: Value| {
            let style = json!({"values": values, "rasterize": rasterize, "annotate": true});
            heatmap(style).unwrap()
        };
        assert_eq!(
            map(json!([[1, 2, 3], [4]])),
            map(json!([[1, 2, 3], [4, null, null]]))
        );
        assert_eq!(
            map(json!([[1, 2, 3], []])),
            map(json!([[1, 2, 3], [null, null, null]]))
        );
        assert_eq!(
            map(json!([[1, 2, 3], [4, 6, 5, 5]])),
            map(json!([[1, 2, 3], [4, 6, 5]]))
        );
    }
}

#[test]
fn heatmap_edges_of_the_wrong_length_are_refused() {
    let error = heatmap(json!({"values": [[1, 2], [3, 4]]})).unwrap_err();
    assert!(
        error.contains("does not match x_edges (4) / y_edges (3)"),
        "{error}"
    );
}

#[test]
fn number_formats_ask_for_no_more_digits_than_there_can_be() {
    for fmt in [
        ".99999999999f",
        ".99999999999e",
        ".99999999999g",
        ".99999999999%",
        ".99999999999999999999f",
    ] {
        let svg = heatmap(
            json!({"values": [[0.1, 1e-300, null]], "y_edges": [0, 1], "annotate": true, "fmt": fmt}),
        );
        assert!(svg.unwrap().len() < 1_000_000, "{fmt}");
    }
}

#[test]
fn a_colour_bar_with_a_single_level_shows_the_whole_range() {
    let layers = json!([{"kind": "heatmap", "values": [[1, 2], [3, 9]]}]);
    let text = json!({"panels": [{"layers": layers, "colorbar": {"show": true}}]}).to_string();
    let plain = draw(serde_json::from_str(&text).unwrap()).unwrap();
    let mut spec = FigureSpec::from_json(&text).unwrap();
    for levels in [vec![], vec![2.0]] {
        spec.panels[0].colorbar.as_mut().unwrap().z_levels = Some(levels);
        let spec = spec.clone();
        assert_eq!(
            soon("one level", move || render::draw(&spec).unwrap().svg()),
            plain
        );
    }
}

#[test]
fn errors_missing_from_a_spec_built_in_code_count_as_zero() {
    let layers = json!([
        {"kind": "hist", "values": [1, 2, 3], "errors": [1, 1, 1], "error_style": "band"},
        {"kind": "hist", "values": [1, 2, 3], "errors": [1, 1, 1], "error_style": "bars"},
        {"kind": "data", "values": [1, 2, 3], "errors": [1, 1, 1]},
        {"kind": "hist_stack", "series": [{"label": "a", "values": [1, 2, 3]}],
         "uncertainty": {"errors": [1, 1, 1]}}
    ]);
    let text = json!({"panels": [{"layers": layers}]}).to_string();
    let mut spec = FigureSpec::from_json(&text).unwrap();
    let mut cut = 0;
    for layer in &mut spec.panels[0].layers {
        match &mut layer.kind {
            LayerKind::Hist {
                errors_lo,
                errors_hi,
                ..
            }
            | LayerKind::Data {
                errors_lo,
                errors_hi,
                ..
            } => {
                for errors in [errors_lo, errors_hi] {
                    errors.as_mut().unwrap().truncate(1);
                    cut += 1;
                }
            }
            LayerKind::HistStack {
                uncertainty: Some(unc),
                ..
            } => {
                unc.errors_lo.clear();
                unc.errors_hi.clear();
                cut += 2;
            }
            _ => {}
        }
    }
    assert_eq!(cut, 8);
    soon("short errors", move || render::draw(&spec).map(|c| c.svg())).unwrap();
}

/// Builds one layer of each supported kind populated with `a` and `b`.
fn layers_of(a: &Value, b: &Value) -> Vec<Value> {
    vec![
        json!({"kind": "hist", "values": [a, b, 1], "errors": [b, a, 1], "error_style": "hatch", "hatch": "/"}),
        json!({"kind": "hist", "edges": [a, b, 1], "values": [a, b], "draw": "stepfilled", "hatch": "x"}),
        json!({"kind": "hist_stack", "series": [{"label": "s", "values": [a, b]}, {"label": "t", "values": [b, 1]}],
               "uncertainty": {"errors": [a, b]}}),
        json!({"kind": "data", "x": [a, b, 1], "values": [b, 1, a], "x_err": "bin_width", "offscale_arrows": true}),
        json!({"kind": "data", "values": [a, b], "errors": [b, a], "x_err": [a, b], "label": "d"}),
        json!({"kind": "curve", "x": [a, b, 1], "y": [b, 1, a], "marker": 20, "label": "c"}),
        json!({"kind": "band", "x": [a, 1, b], "y_lo": [a, b, 1], "y_hi": [b, 1, a], "hatch": "/", "edge_color": "red"}),
        json!({"kind": "heatmap", "values": [[a, b], [1, a]], "annotate": true}),
        json!({"kind": "heatmap", "values": [[a, b], [1, a]], "rasterize": "always"}),
        json!({"kind": "contours", "x_centers": [0, 1], "y_centers": [0, 1], "values": [[a, b], [1, a]], "labels": true}),
        json!({"kind": "bars", "x": [a, b], "values": [b, a], "hatch": "/", "baseline": a}),
        json!({"kind": "bars", "values": [b, a], "horizontal": true, "edge_color": "black"}),
        json!({"kind": "error_rows", "values": [a, b], "tot_lo": [a, b], "tot_hi": [b, a], "stat_lo": [a, b], "stat_hi": [b, a]}),
        json!({"kind": "vspan", "x0": a, "x1": b, "text": "region", "hatch": "/", "edge_color": "red"}),
        json!({"kind": "hspan", "y0": a, "y1": b, "hatch": "/", "edge_color": "red"}),
        json!({"kind": "vline", "x": a, "label": "line", "label_y": b}),
        json!({"kind": "hline", "y": a, "label": "line", "label_x": b}),
        json!({"kind": "arrow", "x1": a, "y1": b, "x2": 1, "y2": a, "text": "arrow", "box": true}),
        json!({"kind": "annotation", "x": a, "y": b, "text": "note\nbelow", "bg": "white", "angle_data": [a, b]}),
    ]
}

#[test]
fn layers_of_extreme_numbers_end_in_a_figure_or_an_error() {
    let numbers = [
        json!(null),
        json!(0),
        json!(-1),
        json!(5e-324),
        json!(1e300),
        json!(-1.7e308),
    ];
    let mut drawn = 0;
    for a in &numbers {
        for b in &numbers {
            for log in [false, true] {
                let axis = json!({"log": log});
                let panel =
                    |layers: Vec<Value>| json!({"x_axis": axis, "y_axis": axis, "layers": layers});
                for layer in layers_of(a, b) {
                    drawn += usize::from(draw(json!({"panels": [panel(vec![layer])]})).is_ok());
                }
            }
        }
    }
    assert!(drawn > 900, "only {drawn} figures");
}
