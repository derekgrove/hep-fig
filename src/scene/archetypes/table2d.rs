//! Semantic archetype 4: **`table2d`** — 2D Categorical Correlation/Covariance/Migration
//! Matrices & Yield/Cutflow Tables.
//!
//! Compiles directly into [`crate::scene::FigureSpec`] and renders exclusively via
//! [`crate::scene::draw`] with zero duplicated drawing code.

use serde_json::{json, Map, Value};

use crate::render::Canvas;
use crate::scene::{draw, FigureSpec};

use super::{
    copy_figure_meta, copy_if_present, parse_range, parse_root_object, push_annotations,
    push_hlines, push_vlines,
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

/// Parsed `table2d` specification holding its compiled [`FigureSpec`].
#[derive(Debug, Clone)]
pub struct Table2dSpec {
    pub figure: FigureSpec,
}

impl Table2dSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        Ok(Self {
            figure: compile_json(text)?,
        })
    }

    pub fn from_value(v: &Value) -> Result<Self, String> {
        Ok(Self {
            figure: compile_value(v)?,
        })
    }
}

/// Compile a `table2d` JSON string into a [`FigureSpec`].
pub fn compile_json(text: &str) -> Result<FigureSpec, String> {
    let v = parse_root_object(text, "table2d")?;
    compile_value(&v)
}

/// Render a `table2d` JSON string via [`crate::scene::draw`].
pub fn draw_json(text: &str) -> Result<Canvas, String> {
    let spec = compile_json(text)?;
    draw(&spec)
}

/// Compile a `table2d` [`serde_json::Value`] into a [`FigureSpec`].
pub fn compile_value(v: &Value) -> Result<FigureSpec, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "table2d spec must be a JSON object".to_string())?;

    let parse_strings = |key: &str| -> Result<Vec<String>, String> {
        let arr = obj
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("table2d missing string array \"{key}\""))?;
        arr.iter()
            .enumerate()
            .map(|(i, x)| {
                x.as_str()
                    .map(String::from)
                    .ok_or_else(|| format!("table2d \"{key}\"[{i}] must be a string"))
            })
            .collect()
    };

    let x_labels = parse_strings("x_labels")?;
    if x_labels.is_empty() {
        return Err("table2d \"x_labels\" cannot be empty".into());
    }
    let y_labels = if obj.get("y_labels").is_some_and(|x| !x.is_null()) {
        parse_strings("y_labels")?
    } else {
        x_labels.clone()
    };
    if y_labels.is_empty() {
        return Err("table2d \"y_labels\" cannot be empty".into());
    }
    let nx = x_labels.len();
    let ny = y_labels.len();

    let rows_v = obj
        .get("values")
        .and_then(Value::as_array)
        .ok_or_else(|| "table2d missing 2D array \"values\"".to_string())?;
    if rows_v.len() != ny {
        return Err(format!(
            "table2d \"values\" has {} rows, expected {ny} to match y_labels",
            rows_v.len()
        ));
    }

    let mut has_negative = false;
    let mut rows_top_down: Vec<Vec<Value>> = Vec::with_capacity(ny);
    for (r, rv) in rows_v.iter().enumerate() {
        let arr = rv
            .as_array()
            .ok_or_else(|| format!("table2d values[{r}] must be an array"))?;
        if arr.len() != nx {
            return Err(format!(
                "table2d values[{r}] has {} columns, expected {nx} to match x_labels",
                arr.len()
            ));
        }
        let mut row = Vec::with_capacity(nx);
        for (c, cell) in arr.iter().enumerate() {
            if cell.is_null() {
                row.push(Value::Null);
            } else if let Some(val) = cell.as_f64() {
                if val < 0.0 {
                    has_negative = true;
                }
                row.push(if val.is_finite() {
                    json!(val)
                } else {
                    Value::Null
                });
            } else {
                return Err(format!("table2d values[{r}][{c}] must be a number or null"));
            }
        }
        rows_top_down.push(row);
    }

    // Map top-to-bottom matrix rows onto Scene bottom-to-top categorical Y axis (`iy = ny - 1` is top).
    let scene_y_cats: Vec<String> = y_labels.iter().rev().cloned().collect();
    let scene_values: Vec<Value> = rows_top_down.into_iter().rev().map(Value::Array).collect();

    // Auto x-label rotation: -90 deg when dense, -45 deg medium, 0 deg compact.
    let max_x_chars = x_labels
        .iter()
        .map(|s| s.chars().count())
        .max()
        .unwrap_or(0);
    let x_angle = obj
        .get("x_label_angle")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            if nx >= 12 || (nx >= 8 && max_x_chars >= 10) {
                -90.0
            } else if nx >= 5 || max_x_chars >= 6 {
                -45.0
            } else {
                0.0
            }
        });
    let x_label_size = obj
        .get("x_label_size")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| (0.032 * (8.0 / nx.max(8) as f64).sqrt()).clamp(0.015, 0.032));
    let y_label_size = obj
        .get("y_label_size")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| (0.032 * (10.0 / ny.max(10) as f64).sqrt()).clamp(0.015, 0.032));

    let x_edges: Vec<f64> = (0..=nx).map(|i| i as f64).collect();
    let y_edges: Vec<f64> = (0..=ny).map(|j| j as f64).collect();

    let annotate = obj
        .get("annotate")
        .or_else(|| obj.get("show_values"))
        .and_then(Value::as_bool)
        .unwrap_or(nx.saturating_mul(ny) <= 400);
    let fmt = obj.get("fmt").and_then(Value::as_str).unwrap_or(".2f");

    let mut hm = Map::new();
    hm.insert("kind".into(), json!("heatmap"));
    hm.insert("zorder".into(), json!(1.0));
    hm.insert("x_edges".into(), json!(x_edges));
    hm.insert("y_edges".into(), json!(y_edges));
    hm.insert("values".into(), Value::Array(scene_values));
    hm.insert("annotate".into(), json!(annotate));
    hm.insert("fmt".into(), json!(fmt));
    if let Some(ts) = obj.get("text_size").filter(|x| !x.is_null()) {
        hm.insert("text_size".into(), ts.clone());
    }
    if let Some(mz) = obj.get("mask_zeros").filter(|x| !x.is_null()) {
        hm.insert("mask_zeros".into(), mz.clone());
    }
    if let Some(rz) = obj.get("rasterize").filter(|x| !x.is_null()) {
        hm.insert("rasterize".into(), rz.clone());
    }

    let mut layers: Vec<Value> = vec![Value::Object(hm)];

    // Thick block dividers between SR groups or before summary `Total Bkg` / `Sum` rows/columns.
    if let Some(arr) = obj.get("dividers_x").and_then(Value::as_array) {
        for (i, dv) in arr.iter().enumerate() {
            let mut vl = Map::new();
            vl.insert("kind".into(), json!("vline"));
            vl.insert("zorder".into(), json!(8.5));
            vl.insert("color".into(), json!("#111111"));
            vl.insert("style".into(), json!("solid"));
            vl.insert("width".into(), json!(2.2));
            if let Some(x) = dv.as_f64() {
                vl.insert("x".into(), json!(x));
            } else if let Some(m) = dv.as_object() {
                let x = m
                    .get("x")
                    .or_else(|| m.get("pos"))
                    .and_then(Value::as_f64)
                    .ok_or_else(|| {
                        format!("table2d dividers_x[{i}] missing numeric \"x\"/\"pos\"")
                    })?;
                vl.insert("x".into(), json!(x));
                copy_if_present(&mut vl, m, &["color", "style", "width", "label", "zorder"]);
            } else {
                return Err(format!(
                    "table2d dividers_x[{i}] must be a number or object"
                ));
            }
            layers.push(Value::Object(vl));
        }
    }

    if let Some(arr) = obj.get("dividers_y").and_then(Value::as_array) {
        for (i, dv) in arr.iter().enumerate() {
            let mut hl = Map::new();
            hl.insert("kind".into(), json!("hline"));
            hl.insert("zorder".into(), json!(8.5));
            hl.insert("color".into(), json!("#111111"));
            hl.insert("style".into(), json!("solid"));
            hl.insert("width".into(), json!(2.2));
            if let Some(row_from_top) = dv.as_f64() {
                hl.insert("y".into(), json!(ny as f64 - row_from_top));
            } else if let Some(m) = dv.as_object() {
                let row_from_top = m
                    .get("y")
                    .or_else(|| m.get("pos"))
                    .and_then(Value::as_f64)
                    .ok_or_else(|| {
                        format!("table2d dividers_y[{i}] missing numeric \"y\"/\"pos\"")
                    })?;
                hl.insert("y".into(), json!(ny as f64 - row_from_top));
                copy_if_present(&mut hl, m, &["color", "style", "width", "label", "zorder"]);
            } else {
                return Err(format!(
                    "table2d dividers_y[{i}] must be a number or object"
                ));
            }
            layers.push(Value::Object(hl));
        }
    }

    push_vlines(&mut layers, obj.get("vlines"), 7.5)?;
    push_hlines(&mut layers, obj.get("hlines"), 7.5)?;
    push_annotations(&mut layers, obj.get("annotations"), 14.0)?;

    // Colorbar specification
    let z_range = parse_range(obj.get("z_range"));
    let range_has_neg = z_range.is_some_and(|(lo, hi)| lo < 0.0 && hi > 0.0);
    let default_palette = if has_negative || range_has_neg {
        "rdbu"
    } else {
        "viridis"
    };
    let show_colorbar = obj
        .get("show_colorbar")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let mut cb = Map::new();
    cb.insert("show".into(), json!(show_colorbar));
    cb.insert(
        "palette".into(),
        obj.get("palette")
            .cloned()
            .unwrap_or_else(|| json!(default_palette)),
    );
    if let Some(zt) = obj.get("z_title").and_then(Value::as_str) {
        cb.insert("title".into(), json!(zt));
    }
    if let Some((lo, hi)) = z_range {
        cb.insert("z_range".into(), json!([lo, hi]));
    }
    copy_if_present(
        &mut cb,
        obj,
        &[
            "log_z",
            "n_levels",
            "z_levels",
            "reversed",
            "custom_stops",
            "palette_stops",
        ],
    );

    // Panel axes
    let mut x_axis = Map::new();
    x_axis.insert("categories".into(), json!(x_labels));
    x_axis.insert("label_angle".into(), json!(x_angle));
    x_axis.insert("label_size".into(), json!(x_label_size));
    if let Some(xt) = obj.get("x_title").and_then(Value::as_str) {
        x_axis.insert("title".into(), json!(xt));
    }
    if let Some(br) = obj.get("brackets").filter(|x| !x.is_null()) {
        x_axis.insert("brackets".into(), br.clone());
    }

    let mut y_axis = Map::new();
    y_axis.insert("categories".into(), json!(scene_y_cats));
    y_axis.insert("label_size".into(), json!(y_label_size));
    if let Some(yt) = obj.get("y_title").and_then(Value::as_str) {
        y_axis.insert("title".into(), json!(yt));
    }

    let mut panel = Map::new();
    panel.insert("id".into(), json!("table"));
    if let Some(title) = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        panel.insert("title".into(), json!(title));
    }
    panel.insert("x_axis".into(), Value::Object(x_axis));
    panel.insert("y_axis".into(), Value::Object(y_axis));
    panel.insert(
        "grid".into(),
        obj.get("grid")
            .filter(|x| !x.is_null())
            .cloned()
            .unwrap_or(Value::Bool(false)),
    );
    panel.insert("colorbar".into(), Value::Object(cb));
    panel.insert("legend".into(), json!({ "pos": "none" }));
    panel.insert("layers".into(), Value::Array(layers));

    let mut fig = Map::new();
    copy_figure_meta(&mut fig, obj);
    // Clean default dimensions scaled smoothly to matrix size when omitted
    if !fig.contains_key("width") {
        let auto_w = (580.0 + 34.0 * nx as f64).clamp(780.0, 1400.0);
        fig.insert("width".into(), json!(auto_w));
    }
    if !fig.contains_key("height") {
        let auto_h = (420.0 + 28.0 * ny as f64).clamp(620.0, 1150.0);
        fig.insert("height".into(), json!(auto_h));
    }
    fig.insert("layout".into(), json!({ "kind": "single" }));
    fig.insert("panels".into(), json!([Value::Object(panel)]));

    FigureSpec::from_value(&Value::Object(fig))
}
