//! Semantic archetype 5: **`summary1d`** — 1D Categorical Parameter & Fit Diagnostics
//! (Forest Plots, Pulls, Impacts, Significance, Multi-Series Comparisons).
//!
//! Compiles directly into [`crate::scene::FigureSpec`] and renders exclusively via
//! [`crate::scene::draw`] with zero duplicated drawing code. Supports arbitrary numbers of
//! series (no 4-series cap) and unbounded numeric ranges (no `[0, 5]` cap).

use serde_json::{json, Value};

use crate::json::Fields as _;
use crate::render::Canvas;
use crate::scene::fields::{number_pair, ErrorPair, SceneFields as _};
use crate::scene::{draw, FigureSpec};

use super::{
    as_object, axis, copy_if_present, errors_of, field_or, figure_fields, insert_pair,
    legend_value, list, object, panel, push_layers, push_lines, required_values, single_figure,
    string_list, Object, ERRORS,
};

/// Strict valid JSON schema and minimal example for `hep-fig schema summary1d`.
pub const SCHEMA: &str = r##"{
  "command": "hep-fig summary1d <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] [--out PATH]",
  "description": "1D categorical horizontal (forest/impacts) or vertical (significance/points/pulls) multi-series summary with inner stat + outer total bars, optional signed bars, and reference lines/bands",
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
    "width": "number (optional)",
    "height": "number (optional; auto-scaled for tall horizontal parameter lists)",
    "orientation": "horizontal (default — forest/impacts) | vertical (significance/points/pulls)",
    "labels": "string[] — parameter, channel, or signal names (alias: categories)",
    "x_title": "string",
    "y_title": "string",
    "range": ["min", "max (optional value-axis range; applies to x in horizontal mode or y in vertical mode)"],
    "log": "bool (default: false — log scale on value axis)",
    "label_angle": "number (optional rotation for vertical x-category labels)",
    "label_size": "number (optional category label size)",
    "brackets": [{"caption": "string", "spans": [[1, 3, "label"]]}],
    "grid": "bool | {x, y, style, color, width, alpha}",
    "series": [{
      "label": "string",
      "values": ["number"],
      "stat_lo": "number[] (optional downward/left stat error; or use symmetric 'stat')",
      "stat_hi": "number[] (optional upward/right stat error)",
      "tot_lo": "number[] (optional downward/left total error; or use symmetric 'tot')",
      "tot_hi": "number[] (optional upward/right total error)",
      "errors": "number[] (optional symmetric error; or errors_lo / errors_hi)",
      "syst": "number[] (optional syst error; combined in quadrature with stat if tot omitted)",
      "color": "colour",
      "marker": "circle | square | triangle | diamond | open_circle | ...",
      "marker_size": 1.15,
      "connect": "bool (optional connecting polyline in vertical mode)"
    }],
    "bars": "object | array of {label, values, baseline, pos_color, neg_color, color, alpha, width_frac, hatch, edge_color}",
    "ref_line": "number | {value, label, color, style, width}",
    "ref_band": "[lo, hi] | {lo, hi, value, err, color, alpha, hatch, edge_color, label}",
    "vlines": ["number | {x, label, color, style, width}"],
    "hlines": ["number | {y, label, color, style, width}"],
    "annotations": [{"text": "string", "x": 0, "y": 0, "coords": "data | axes | ndc", "color": "colour"}],
    "legend": {"pos": "auto | top-right | top-left | bottom-right | bottom-left | outside-right | none", "ncol": 1, "title": "string", "frame": true}
  },
  "minimal_example": {
    "experiment": "cms",
    "status": "Preliminary",
    "lumi_label": "138 fb^{-1} (13 TeV)",
    "orientation": "horizontal",
    "labels": ["Channel 2l", "Channel 3l", "Channel 4l", "Combined"],
    "x_title": "Signal strength #mu = #sigma / #sigma_{SM}",
    "range": [0.4, 1.6],
    "ref_line": {"value": 1.0, "color": "#3D9350", "style": "dashed", "label": "SM"},
    "ref_band": {"value": 1.0, "err": 0.06, "color": "#3D9350", "alpha": 0.16, "label": "SM theory unc."},
    "series": [
      {
        "label": "Run 2 observed",
        "values": [0.94, 1.09, 0.88, 1.02],
        "stat_lo": [0.12, 0.14, 0.19, 0.08],
        "stat_hi": [0.13, 0.15, 0.21, 0.08],
        "tot_lo": [0.18, 0.21, 0.26, 0.12],
        "tot_hi": [0.19, 0.22, 0.28, 0.12],
        "color": "#1F5A99"
      }
    ]
  }
}"##;

entry_points!(Summary1dSpec, "summary1d");

const SUMMARY_MARKERS: [&str; 8] = [
    "circle",
    "square",
    "triangle",
    "diamond",
    "triangle_down",
    "open_circle",
    "open_square",
    "star",
];

fn compile(spec: &Object) -> Result<FigureSpec, String> {
    let horizontal = !matches!(
        spec.word_at("orientation").as_deref(),
        Some("vertical" | "vert" | "v")
    );
    let labels = spec
        .first_of(&["labels", "categories"])
        .and_then(Value::as_array)
        .ok_or("summary1d missing string array \"labels\"")?;
    let labels = string_list(labels, |i| {
        format!("summary1d labels[{i}] must be a string")
    })?;
    if labels.is_empty() {
        return Err("summary1d \"labels\" cannot be empty".into());
    }
    let n = labels.len();

    let mut layers: Vec<Value> = Vec::new();
    if let Some(band) = spec.given("ref_band") {
        layers.push(reference_band(band, horizontal)?);
    }
    if let Some(line) = spec.given("ref_line") {
        layers.push(reference_line(line, horizontal)?);
    }
    let bars = match spec.given("bars") {
        None => &[],
        Some(Value::Array(bars)) => bars.as_slice(),
        Some(one @ Value::Object(_)) => std::slice::from_ref(one),
        Some(_) => return Err("summary1d \"bars\" must be an object or array of objects".into()),
    };
    for (i, item) in bars.iter().enumerate() {
        let item = as_object(item, format_args!("summary1d bars[{i}]"))?;
        layers.push(bar_layer(item, &format!("bars[{i}]"), n, horizontal)?);
    }
    let series = list(spec, "series");
    for (i, item) in series.iter().enumerate() {
        let item = as_object(item, format_args!("summary1d series[{i}]"))?;
        push_series(&mut layers, item, i, series.len(), n, horizontal)?;
    }
    if layers.is_empty() {
        return Err("summary1d requires at least one of \"series\" or \"bars\"".into());
    }
    push_lines(&mut layers, spec, 7.0)?;
    push_layers(&mut layers, spec, "", "annotations", "annotation", 14.0)?;

    let (range_key, log_key) = if horizontal {
        ("x_range", "log_x")
    } else {
        ("y_range", "log_y")
    };
    let value_range = spec.range_at(range_key).or(spec.range_at("range"));
    let value_log = [log_key, "log"]
        .iter()
        .any(|key| spec.bool_at(key).unwrap_or(false));
    let (x_title, y_title) = (spec.str_at("x_title"), spec.str_at("y_title"));
    let (x_axis, y_axis) = if horizontal {
        let mut y_axis = axis(y_title, None, false);
        y_axis.insert(
            "categories".into(),
            labels.iter().rev().map(String::as_str).collect(),
        );
        // Shrink category labels progressively for long row lists.
        let auto_size = (n > 14).then(|| (0.032 * (12.0 / n as f64).sqrt()).clamp(0.015, 0.032));
        let size = spec.given("label_size").cloned();
        y_axis.insert("label_size".into(), size.unwrap_or(json!(auto_size)));
        (axis(x_title, value_range, value_log), y_axis)
    } else {
        let mut x_axis = axis(x_title, None, false);
        x_axis.extend(object(json!({
            "categories": labels,
            "label_angle": spec.first_of(&["label_angle", "x_label_angle"]),
            "label_size": spec.first_of(&["label_size", "x_label_size"]),
            "brackets": spec.get("brackets"),
        })));
        (x_axis, axis(y_title, value_range, value_log))
    };
    let summary = panel(
        json!({
            "id": "summary",
            "title": spec.get("title"),
            "x_axis": x_axis,
            "y_axis": y_axis,
            "grid": match spec.given("grid") {
                Some(grid) => grid.clone(),
                None => json!({"x": horizontal, "y": !horizontal}),
            },
            "legend": legend_value(spec),
        }),
        layers,
    );

    let mut fields = figure_fields(spec);
    if horizontal && n > 10 {
        let auto_height = (220.0 + 34.0 * n as f64).clamp(600.0, 1400.0);
        fields.entry("height").or_insert_with(|| json!(auto_height));
    }
    single_figure(fields, vec![summary])
}

fn check_count(values: &[f64], owner: &str, n: usize) -> Result<(), String> {
    if values.len() == n {
        return Ok(());
    }
    Err(format!(
        "{owner}.values length ({}) != labels length ({n})",
        values.len()
    ))
}

/// Builds signed bar layers (one per category; in horizontal mode, index 0 sits at the top).
fn bar_layer(src: &Object, owner: &str, n: usize, horizontal: bool) -> Result<Value, String> {
    let mut values = required_values(src, owner)?;
    check_count(&values, owner, n)?;
    if horizontal {
        values.reverse();
    }
    let mut layer = object(json!({
        "kind": "bars",
        "zorder": field_or(src, "zorder", 4.5),
        "horizontal": horizontal,
        "values": values,
        "baseline": field_or(src, "baseline", 0.0),
        "width_frac": field_or(src, "width_frac", 0.55),
        "alpha": field_or(src, "alpha", 0.78),
    }));
    copy_if_present(
        &mut layer,
        src,
        &[
            "label",
            "color",
            "pos_color",
            "neg_color",
            "hatch",
            "edge_color",
        ],
    );
    Ok(layer.into())
}

/// Builds point and error-bar layers for series `index` of `count`, staggered transversely to prevent overlap.
fn push_series(
    layers: &mut Vec<Value>,
    src: &Object,
    index: usize,
    count: usize,
    n: usize,
    horizontal: bool,
) -> Result<(), String> {
    let owner = format!("series[{index}]");
    let values = required_values(src, &owner)?;
    check_count(&values, &owner, n)?;
    let errors = |keys| errors_of(src, &owner, keys, n);
    let stat = errors(["stat", "stat_lo", "stat_hi"])?;
    let syst = errors(["syst", "syst_lo", "syst_hi"])?;
    let plain = errors(ERRORS)?;
    let total = errors(["tot", "tot_lo", "tot_hi"])?.or_else(|| match (&stat, &syst) {
        (Some(stat), Some(syst)) => Some(combined(stat, syst, f64::hypot)),
        _ => plain
            .clone()
            .or_else(|| syst.clone().filter(|_| stat.is_none())),
    });

    let step = if count > 1 {
        (0.52 / (count - 1) as f64).min(0.20)
    } else {
        0.0
    };
    let middle = (count - 1) as f64 * 0.5;
    let mut layer = object(json!({
        "values": values,
        "color": field_or(src, "color", format!("C{index}")),
        "marker": field_or(src, "marker", SUMMARY_MARKERS[index % SUMMARY_MARKERS.len()]),
        "marker_size": field_or(src, "marker_size", 1.15),
    }));
    copy_if_present(&mut layer, src, &["label"]);
    let own_zorder = 0.01 * index as f64;
    if horizontal {
        let offset = (middle - index as f64) * step;
        let rows: Vec<f64> = (0..n).map(|k| (n - 1 - k) as f64 + 0.5 + offset).collect();
        layer.extend(object(json!({
            "kind": "error_rows",
            "zorder": field_or(src, "zorder", 9.0 + own_zorder),
            "y_positions": rows,
        })));
        for (name, pair) in [("stat", &stat), ("tot", &total)] {
            if let Some(pair) = pair {
                insert_pair(&mut layer, name, pair);
            }
        }
    } else {
        let offset = (index as f64 - middle) * step;
        let columns: Vec<f64> = (0..n).map(|k| k as f64 + 0.5 + offset).collect();
        if src.bool_at("connect").unwrap_or(false) {
            layers.push(json!({
                "kind": "curve",
                "zorder": 8.0,
                "x": columns,
                "y": values,
                "color": layer["color"],
                "style": field_or(src, "style", "solid"),
                "width": field_or(src, "width", 1.8),
            }));
        }
        // Draw systematic uncertainty boxes directly, or infer them by subtracting stat from total in quadrature.
        let boxes = syst.or_else(|| {
            let rest = |total: f64, stat: f64| (total * total - stat * stat).max(0.0).sqrt();
            let boxes = combined(total.as_ref()?, stat.as_ref()?, rest);
            let any = boxes.0.iter().chain(&boxes.1).any(|&e| e > 1e-12);
            any.then_some(boxes)
        });
        let bars = total.or(stat);
        layer.extend(object(json!({
            "kind": "data",
            "zorder": field_or(src, "zorder", 10.0 + own_zorder),
            "x": columns,
            "error_mode": if bars.is_some() { "explicit" } else { "none" },
        })));
        for (name, pair) in [("errors", &bars), ("syst", &boxes)] {
            if let Some(pair) = pair {
                insert_pair(&mut layer, name, pair);
            }
        }
        copy_if_present(&mut layer, src, &["marker_edge", "clip_markers"]);
    }
    layers.push(layer.into());
    Ok(())
}

/// Applies binary function `f` element-wise to both lower and upper sides of two error pairs.
fn combined(a: &ErrorPair, b: &ErrorPair, f: impl Fn(f64, f64) -> f64) -> ErrorPair {
    let side = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(&a, &b)| f(a, b)).collect();
    (side(&a.0, &b.0), side(&a.1, &b.1))
}

/// Builds a reference line at a value (vertical for horizontal summaries, horizontal for vertical ones).
fn reference_line(v: &Value, horizontal: bool) -> Result<Value, String> {
    let (kind, axis) = if horizontal {
        ("vline", "x")
    } else {
        ("hline", "y")
    };
    let mut line = object(json!({
        "kind": kind,
        "zorder": 3.5,
        "color": "#3D9350",
        "style": "dashed",
        "width": 1.6,
    }));
    let position = if let Some(fields) = v.as_object() {
        copy_if_present(
            &mut line,
            fields,
            &["color", "style", "width", "label", "zorder"],
        );
        fields
            .first_of(&["value", axis, "pos"])
            .and_then(Value::as_f64)
            .ok_or("summary1d ref_line missing numeric \"value\"")?
    } else {
        v.as_f64()
            .ok_or("summary1d \"ref_line\" must be a number or object")?
    };
    line.insert(axis.into(), json!(position));
    Ok(line.into())
}

/// Builds a shaded value band from `[lo, hi]` endpoints or `(center, half_width)`.
fn reference_band(v: &Value, horizontal: bool) -> Result<Value, String> {
    let (kind, from, to) = if horizontal {
        ("vspan", "x0", "x1")
    } else {
        ("hspan", "y0", "y1")
    };
    let mut band = object(json!({
        "kind": kind,
        "zorder": 2.0,
        "color": "#3D9350",
        "alpha": 0.18,
    }));
    let number = |keys: &[&str]| v.first_of(keys).and_then(Value::as_f64);
    let (lo, hi) = match v {
        Value::Array(_) => {
            number_pair(Some(v)).ok_or("summary1d ref_band array must be [lo, hi]")?
        }
        Value::Object(fields) => {
            copy_if_present(
                &mut band,
                fields,
                &[
                    "color",
                    "alpha",
                    "hatch",
                    "edge_color",
                    "edge_style",
                    "label",
                    "zorder",
                ],
            );
            let ends = number(&["lo", from]).zip(number(&["hi", to]));
            let around = number(&["value"])
                .zip(number(&["err", "error"]))
                .map(|(value, err)| (value - err.abs(), value + err.abs()));
            ends.or(around)
                .ok_or("summary1d ref_band requires either \"lo\"/\"hi\" or \"value\"/\"err\"")?
        }
        _ => return Err("summary1d \"ref_band\" must be [lo, hi] or an object".into()),
    };
    band.insert(from.into(), json!(lo));
    band.insert(to.into(), json!(hi));
    Ok(band.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::LayerKind;

    fn layers(mut spec: Value) -> Vec<LayerKind> {
        spec["labels"] = json!(["a", "b"]);
        let mut figure = compile_value(&spec).unwrap();
        let layers = figure.panels.remove(0).layers;
        layers.into_iter().map(|layer| layer.kind).collect()
    }

    #[test]
    fn the_total_error_is_given_or_combined() {
        let total = |mut series: Value| {
            series["values"] = json!([1, 2]);
            match layers(json!({"series": [series]})).remove(0) {
                LayerKind::ErrorRows { tot_lo, .. } => tot_lo,
                other => panic!("{other:?}"),
            }
        };
        let (stat, syst) = (json!([3, 0]), json!([4, 1]));
        assert_eq!(
            total(json!({"stat": stat, "syst": syst})),
            Some(vec![5.0, 1.0])
        );
        assert_eq!(
            total(json!({"stat": stat, "syst": syst, "tot": [9, 9]})),
            Some(vec![9.0, 9.0])
        );
        assert_eq!(total(json!({"syst": syst})), Some(vec![4.0, 1.0]));
        assert_eq!(
            total(json!({"stat": stat, "errors": [7, 7]})),
            Some(vec![7.0, 7.0])
        );
        assert_eq!(total(json!({"stat": stat})), None);
    }

    #[test]
    fn series_stand_side_by_side_around_the_middle_of_their_row() {
        let series = vec![json!({"values": [1, 2]}); 3];
        let rows: Vec<f64> = layers(json!({"series": series}))
            .into_iter()
            .map(|layer| match layer {
                LayerKind::ErrorRows { y_positions, .. } => y_positions.unwrap()[1],
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(rows, [0.7, 0.5, 0.3]);
    }

    #[test]
    fn a_reference_band_reads_the_same_in_all_its_forms() {
        let band = |band: Value| {
            let spec = json!({"ref_band": band, "bars": {"values": [1, 2]}});
            layers(spec).remove(0)
        };
        let forms = [
            json!([1, 3]),
            json!({"lo": 1, "hi": 3}),
            json!({"x0": 1, "x1": 3}),
            json!({"value": 2, "err": -1}),
            json!({"value": 2, "error": 1}),
        ];
        for form in forms {
            assert_eq!(band(form.clone()), band(json!([1, 3])), "{form}");
        }
        let error =
            |band: Value| compile_value(&json!({"labels": ["a"], "ref_band": band})).unwrap_err();
        assert_eq!(
            error(json!([1])),
            "summary1d ref_band array must be [lo, hi]"
        );
        assert_eq!(
            error(json!({"lo": 1})),
            "summary1d ref_band requires either \"lo\"/\"hi\" or \"value\"/\"err\""
        );
        assert_eq!(
            error(json!(1)),
            "summary1d \"ref_band\" must be [lo, hi] or an object"
        );
    }

    #[test]
    fn horizontal_bars_run_from_the_top_row_down() {
        let first_bar = |orientation: &str| {
            let spec = json!({"orientation": orientation, "bars": [{"values": [1, 2]}]});
            match layers(spec).remove(0) {
                LayerKind::Bars {
                    values, horizontal, ..
                } => (values[0], horizontal),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(first_bar("horizontal"), (2.0, true));
        assert_eq!(first_bar("V"), (1.0, false));
    }
}
