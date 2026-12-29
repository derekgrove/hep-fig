//! Semantic archetype 4: **`table2d`** — 2D Categorical Correlation/Covariance/Migration
//! Matrices & Yield/Cutflow Tables.
//!
//! Compiles directly into [`crate::scene::FigureSpec`] and renders exclusively via
//! [`crate::scene::draw`] with zero duplicated drawing code.

use serde_json::{json, Value};

use crate::json::Fields as _;
use crate::render::Canvas;
use crate::scene::fields::{numbers_or_gaps, SceneFields as _};
use crate::scene::{draw, FigureSpec};

use super::{
    copy_if_present, field_or, figure_fields, list, object, panel, push_layers, push_lines,
    single_figure, string_list, Object,
};

/// Strict valid JSON schema and minimal example for `hep-fig schema table2d`.
pub const SCHEMA: &str = r##"{
  "command": "hep-fig table2d <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] [--out PATH]",
  "description": "2D categorical correlation, covariance, migration matrix, or yield/cutflow table with auto-rotated dense labels, auto-contrast cell annotations, and block dividers",
  "schema": {
    "experiment": "cms | atlas | lhcb | alice | dune | none (default: cms)",
    "status": "string (default: Preliminary)",
    "cms_label": "string",
    "lumi_label": "string",
    "extra_lines": ["string"],
    "label_loc": "0..5 | above | inside | stacked | split | atlas | top-right",
    "title": "string",
    "suptitle": "string",
    "footnote": "string",
    "width": "number (optional; auto-scaled to table dimensions)",
    "height": "number (optional; auto-scaled to table dimensions)",
    "x_labels": "string[] — column labels (left to right)",
    "y_labels": "string[] (optional) — row labels (top to bottom; defaults to x_labels)",
    "x_title": "string (optional)",
    "y_title": "string (optional)",
    "values": "number[][] — 2D grid (rows top-to-bottom, each length x_labels.len(); null for masked cells)",
    "x_label_angle": "number (optional; auto -90 deg when dense, -45 deg medium, 0 deg compact)",
    "x_label_size": "number (optional)",
    "y_label_size": "number (optional)",
    "brackets": [{"caption": "string", "spans": [[1, 3, "label"]]}],
    "palette": "rdbu | viridis | ylgnbu | plasma | inferno | coolwarm | bird | ... (auto: rdbu if negative values exist, else viridis)",
    "z_title": "string (optional colorbar title)",
    "z_range": ["min", "max"],
    "log_z": "bool (default: false)",
    "n_levels": "integer (optional discrete levels)",
    "z_levels": "number[] (optional explicit BoundaryNorm edges)",
    "reversed": "bool (default: false — invert colorbar z_min at top)",
    "custom_stops": "[[t, color], ...] | [color, ...]",
    "show_colorbar": "bool (default: true)",
    "mask_zeros": "bool (default: false)",
    "annotate": "bool (default: true when nx*ny <= 400; automatic white/black contrast ink)",
    "fmt": "string (default: .2f — .1f, .2f, .2g, .0f, d, .1%)",
    "text_size": "number (optional cell text size fraction)",
    "dividers_x": ["number | {x, color, width, style} — column boundary indices from left (0..nx)"],
    "dividers_y": ["number | {y, color, width, style} — row boundary indices from top (0..ny)"],
    "annotations": [{"text": "string", "x": 0, "y": 0, "coords": "data | axes | ndc", "color": "colour"}]
  },
  "minimal_example": {
    "experiment": "cms",
    "status": "Preliminary",
    "lumi_label": "138 fb^{-1} (13 TeV)",
    "title": "Signal Region Yield Summary",
    "x_labels": ["SR1a", "SR1b", "SR2a", "SR2b", "Sum"],
    "y_labels": ["t#bar{t}", "W+jets", "Z+jets", "Total Bkg"],
    "values": [
      [42.1, 18.4, 12.0, 4.5, 77.0],
      [15.2, 7.1, 4.3, 1.8, 28.4],
      [9.8, 4.9, 2.7, 1.1, 18.5],
      [67.1, 30.4, 19.0, 7.4, 123.9]
    ],
    "palette": "ylgnbu",
    "z_title": "Expected events",
    "annotate": true,
    "fmt": ".1f",
    "dividers_x": [2, 4],
    "dividers_y": [3]
  }
}"##;

entry_points!(Table2dSpec, "table2d");

fn compile(spec: &Object) -> Result<FigureSpec, String> {
    let x_labels = labels(spec, "x_labels")?;
    let y_labels = match spec.given("y_labels") {
        Some(_) => labels(spec, "y_labels")?,
        None => x_labels.clone(),
    };
    let (nx, ny) = (x_labels.len(), y_labels.len());

    let rows = spec
        .array_at("values")
        .ok_or("table2d missing 2D array \"values\"")?;
    if rows.len() != ny {
        return Err(format!(
            "table2d \"values\" has {} rows, expected {ny} to match y_labels",
            rows.len()
        ));
    }
    let mut has_negative = false;
    for (r, row) in rows.iter().enumerate() {
        let row = row
            .as_array()
            .ok_or_else(|| format!("table2d values[{r}] must be an array"))?;
        if row.len() != nx {
            return Err(format!(
                "table2d values[{r}] has {} columns, expected {nx} to match x_labels",
                row.len()
            ));
        }
        let cells = numbers_or_gaps(row, |c| {
            format!("table2d values[{r}][{c}] must be a number or null")
        })?;
        has_negative |= cells.iter().any(|&cell| cell < 0.0);
    }

    // Table rows read top-to-bottom, whereas the scene's categorical y-axis orders categories bottom-to-top.
    let mut heatmap = object(json!({
        "kind": "heatmap",
        "zorder": 1.0,
        "x_edges": (0..=nx).collect::<Vec<_>>(),
        "y_edges": (0..=ny).collect::<Vec<_>>(),
        "annotate": spec
            .first_of(&["annotate", "show_values"])
            .and_then(Value::as_bool)
            .unwrap_or(nx.saturating_mul(ny) <= 400),
    }));
    let bottom_up: Vec<Value> = rows.iter().rev().cloned().collect();
    heatmap.insert("values".into(), Value::Array(bottom_up));
    copy_if_present(
        &mut heatmap,
        spec,
        &["fmt", "text_size", "mask_zeros", "rasterize"],
    );
    let mut layers = vec![heatmap.into()];
    push_dividers(&mut layers, spec, ny as f64)?;
    push_lines(&mut layers, spec, 7.5)?;
    push_layers(&mut layers, spec, "", "annotations", "annotation", 14.0)?;

    let z_range = spec.range_at("z_range");
    let diverges = has_negative || z_range.is_some_and(|(lo, hi)| lo < 0.0 && hi > 0.0);
    let mut colorbar = object(json!({
        "show": spec.bool_at("show_colorbar"),
        "palette": field_or(spec, "palette", if diverges { "rdbu" } else { "viridis" }),
        "title": spec.get("z_title"),
        "z_range": z_range,
    }));
    copy_if_present(
        &mut colorbar,
        spec,
        &[
            "log_z",
            "n_levels",
            "z_levels",
            "reversed",
            "custom_stops",
            "palette_stops",
        ],
    );

    let longest = x_labels.iter().map(|s| s.chars().count()).max();
    let longest = longest.unwrap_or(0);
    let auto_angle = if nx >= 12 || (nx >= 8 && longest >= 10) {
        -90.0
    } else if nx >= 5 || longest >= 6 {
        -45.0
    } else {
        0.0
    };
    // Shrink axis labels proportionally once row/column count exceeds `full`.
    let label_size = |key: &str, count: usize, full: usize| {
        let auto = 0.032 * (full as f64 / count.max(full) as f64).sqrt();
        spec.f64_at(key).unwrap_or(auto.clamp(0.015, 0.032))
    };
    let table = panel(
        json!({
            "id": "table",
            "title": spec.get("title"),
            "x_axis": {
                "categories": x_labels,
                "label_angle": spec.f64_at("x_label_angle").unwrap_or(auto_angle),
                "label_size": label_size("x_label_size", nx, 8),
                "title": spec.get("x_title"),
                "brackets": spec.get("brackets"),
            },
            "y_axis": {
                "categories": y_labels.iter().rev().collect::<Vec<_>>(),
                "label_size": label_size("y_label_size", ny, 10),
                "title": spec.get("y_title"),
            },
            "grid": spec.given("grid").cloned().unwrap_or(json!(false)),
            "colorbar": colorbar,
            "legend": {"pos": "none"},
        }),
        layers,
    );

    let mut fields = figure_fields(spec);
    let auto_width = (580.0 + 34.0 * nx as f64).clamp(780.0, 1400.0);
    let auto_height = (420.0 + 28.0 * ny as f64).clamp(620.0, 1150.0);
    fields.entry("width").or_insert_with(|| json!(auto_width));
    fields.entry("height").or_insert_with(|| json!(auto_height));
    single_figure(fields, vec![table])
}

/// Reads a required non-empty string array at `key`.
fn labels(spec: &Object, key: &str) -> Result<Vec<String>, String> {
    let labels = spec
        .array_at(key)
        .ok_or_else(|| format!("table2d missing string array \"{key}\""))?;
    if labels.is_empty() {
        return Err(format!("table2d \"{key}\" cannot be empty"));
    }
    string_list(labels, |i| {
        format!("table2d \"{key}\"[{i}] must be a string")
    })
}

/// Builds thick divider lines between column/row blocks (e.g. before a `Sum` column or `Total Bkg` row);
/// columns are indexed from the left and rows from the top.
fn push_dividers(layers: &mut Vec<Value>, spec: &Object, ny: f64) -> Result<(), String> {
    for (key, kind, axis) in [("dividers_x", "vline", "x"), ("dividers_y", "hline", "y")] {
        for (i, item) in list(spec, key).iter().enumerate() {
            let mut line = object(json!({
                "kind": kind,
                "zorder": 8.5,
                "color": "#111111",
                "style": "solid",
                "width": 2.2,
            }));
            let position = if let Some(fields) = item.as_object() {
                copy_if_present(
                    &mut line,
                    fields,
                    &["color", "style", "width", "label", "zorder"],
                );
                fields
                    .first_of(&[axis, "pos"])
                    .and_then(Value::as_f64)
                    .ok_or_else(|| {
                        format!("table2d {key}[{i}] missing numeric \"{axis}\"/\"pos\"")
                    })?
            } else {
                item.as_f64()
                    .ok_or_else(|| format!("table2d {key}[{i}] must be a number or object"))?
            };
            let position = if axis == "y" { ny - position } else { position };
            line.insert(axis.into(), json!(position));
            layers.push(line.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::LayerKind;

    fn table(nx: usize, label: &str) -> FigureSpec {
        let labels = vec![label; nx];
        compile_value(&json!({"x_labels": labels, "y_labels": ["r"], "values": [vec![1; nx]]}))
            .unwrap()
    }

    #[test]
    fn labels_turn_and_shrink_with_their_number() {
        for (nx, label, angle) in [
            (4, "short", 0.0),
            (4, "longer", -45.0),
            (5, "a", -45.0),
            (8, "ten letter", -90.0),
            (12, "a", -90.0),
        ] {
            let figure = table(nx, label);
            assert_eq!(
                figure.panels[0].x_axis.label_angle,
                Some(angle),
                "{nx} {label}"
            );
        }
        assert_eq!(table(8, "a").panels[0].x_axis.label_size, Some(0.032));
        assert_eq!(table(32, "a").panels[0].x_axis.label_size, Some(0.016));
        assert_eq!(table(100, "a").panels[0].x_axis.label_size, Some(0.015));
    }

    #[test]
    fn rows_and_row_dividers_count_from_the_top() {
        let figure = compile_value(&json!({
            "x_labels": ["x"], "y_labels": ["top", "mid", "low"], "values": [[1], [2], [-3]],
            "dividers_y": [1, {"pos": 3, "color": "red"}],
        }))
        .unwrap();
        let panel = &figure.panels[0];
        assert_eq!(panel.y_axis.categories, ["low", "mid", "top"]);
        let positions: Vec<f64> = panel
            .layers
            .iter()
            .filter_map(|layer| match &layer.kind {
                LayerKind::HLine { y, .. } => Some(*y),
                LayerKind::Heatmap { values, .. } => Some(values[0][0]),
                _ => None,
            })
            .collect();
        assert_eq!(positions, [-3.0, 2.0, 0.0]);
    }

    #[test]
    fn a_grid_of_another_shape_than_its_labels_is_refused() {
        for (values, message) in [
            (json!(null), "table2d missing 2D array \"values\""),
            (
                json!([]),
                "table2d \"values\" has 0 rows, expected 2 to match y_labels",
            ),
            (json!([[1, 2], 3]), "table2d values[1] must be an array"),
            (
                json!([[1, 2], [3]]),
                "table2d values[1] has 1 columns, expected 2 to match x_labels",
            ),
            (
                json!([[1, 2], [3, "4"]]),
                "table2d values[1][1] must be a number or null",
            ),
        ] {
            let spec = json!({"x_labels": ["a", "b"], "values": values});
            assert_eq!(compile_value(&spec).unwrap_err(), message);
        }
        assert_eq!(
            compile_value(&json!({"x_labels": ["a", 2]})).unwrap_err(),
            "table2d \"x_labels\"[1] must be a string"
        );
    }
}
