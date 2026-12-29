//! Laying out and drawing scenes (`hep-fig figure`).

use hep_fig::scene::{render, FigureSpec};
use serde_json::{json, Value};

use super::soon;

fn draw(spec: Value) -> Result<String, String> {
    let text = spec.to_string();
    soon(&text.clone(), move || {
        render::draw(&FigureSpec::from_json(&text)?).map(|canvas| canvas.svg())
    })
}

/// A panel with one histogram.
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
