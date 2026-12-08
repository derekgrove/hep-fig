//! Semantic archetype 3: **`curve1d`** — 1D Continuous Curves, Vertical & Transposed
//! Horizontal Brazil Limits, Efficiencies (Clopper-Pearson), ROCs, NLLs & Spectra.
//!
//! Compiles directly into [`crate::scene::FigureSpec`] and renders exclusively via
//! [`crate::scene::draw`] with zero duplicated drawing code.

use serde_json::{json, Map, Value};

use crate::plots::clopper_pearson;
use crate::render::Canvas;
use crate::scene::{draw, FigureSpec};

use super::{
    build_legend_value, copy_figure_meta, copy_if_present, f64_slice_to_json, parse_f64_vec,
    parse_opt_f64_vec, parse_range, parse_root_object, push_annotations, push_arrows, push_hlines,
    push_hspans, push_vlines, push_vspans, resolve_sym_or_asym,
};

/// Strict valid JSON schema and minimal example for `hep-fig schema curve1d`.
pub const SCHEMA: &str = r##"{
  "command": "hep-fig curve1d <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] [--out PATH]",
  "description": "1D continuous curves, vertical and transposed horizontal Brazil limits, Clopper-Pearson efficiencies, ROCs, NLL scans, and spectra with optional dual axes and ratio pad",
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
    "height": "number (optional)",
    "x_title": "string",
    "y_title": "string",
    "x_range": ["min", "max"],
    "y_range": ["min", "max"],
    "log_x": "bool (default: false)",
    "log_y": "bool (default: false)",
    "y2_axis": {"title": "string", "range": ["min", "max"], "log": false, "color": "#BD1F01", "tick_dir": "in | out | both"},
    "x2_axis": {"title": "string", "range": ["min", "max"], "log": false, "tick_dir": "in | out | both"},
    "grid": "bool | {x, y, minor_x, minor_y, style, color, width, alpha}",
    "brazil": {
      "orientation": "vertical (default) | horizontal",
      "x": "number[] (independent coordinate; in horizontal mode, maps onto y unless 'y' is provided)",
      "y": "number[] (optional explicit vertical coordinate in horizontal mode)",
      "exp": "number[] (median expected)",
      "exp_m1": "number[] (-1 sigma)",
      "exp_p1": "number[] (+1 sigma)",
      "exp_m2": "number[] (optional -2 sigma)",
      "exp_p2": "number[] (optional +2 sigma)",
      "obs": "number[] (optional observed)",
      "theory": "number[] (optional theory)",
      "theory_down": "number[] (optional theory -1 sigma)",
      "theory_up": "number[] (optional theory +1 sigma)",
      "band_1s_color": "#58C458",
      "band_2s_color": "#F7D138",
      "theory_color": "#BD1F01",
      "ref_line": "number (optional)"
    },
    "bands": [{"label": "string", "x": [], "y_lo": [], "y_hi": [], "y": [], "x_lo": [], "x_hi": [], "color": "colour", "alpha": 0.30, "hatch": "string", "center_x": [], "center_y": [], "axis": "y1 | y2"}],
    "curves": [{"label": "string", "x": ["number"], "y": ["number"], "segments": [], "color": "colour", "width": 2.2, "style": "solid | dashed | dotted | dashdot", "glow_alpha": "number", "marker": "circle | square | none", "axis": "y1 | y2"}],
    "points": [{
      "label": "string",
      "x": "number[] (or use 'edges')",
      "edges": "number[] (optional bin edges of length N+1)",
      "values": "number[] (alias: 'y'; optional when clopper_pearson is given)",
      "errors": "number[]",
      "errors_lo": "number[]",
      "errors_hi": "number[]",
      "syst": "number[] (or syst_lo / syst_hi)",
      "clopper_pearson": {"passed": ["number"], "total": ["number"]},
      "x_err": "bool | number[]",
      "color": "colour",
      "marker": "circle | open_circle | square | triangle",
      "axis": "y1 | y2"
    }],
    "ratio_pad": "bool | {y_title, y_range, ref_index, height, curves, points, hlines, vlines, legend}",
    "vlines": ["number | {x, label, color, style, width}"],
    "hlines": ["number | {y, label, color, style, width}"],
    "vspans": [{"x0": 0, "x1": 1, "color": "colour", "alpha": 0.35, "label": "string"}],
    "hspans": [{"y0": 0, "y1": 1, "color": "colour", "alpha": 0.35, "label": "string"}],
    "arrows": [{"x1": 0, "y1": 0, "x2": 1, "y2": 1, "coords": "data", "color": "colour", "text": "string"}],
    "annotations": [{"text": "string", "x": 0, "y": 0, "coords": "data | axes | ndc", "color": "colour"}],
    "legend": {"pos": "auto | top-right | top-left | bottom-right | bottom-left | outside-right | none", "ncol": 1, "title": "string", "frame": true}
  },
  "minimal_example": {
    "experiment": "cms",
    "status": "Preliminary",
    "lumi_label": "138 fb^{-1} (13 TeV)",
    "x_title": "95% CL upper limit on #sigma / #sigma_{theory}",
    "y_title": "m(#tilde{#chi}^{0}_{1}) [GeV]",
    "log_x": true,
    "brazil": {
      "orientation": "horizontal",
      "x": [100, 150, 200, 250],
      "exp": [0.45, 0.72, 1.15, 1.85],
      "exp_m1": [0.32, 0.52, 0.82, 1.32],
      "exp_p1": [0.64, 1.02, 1.62, 2.60],
      "exp_m2": [0.24, 0.39, 0.62, 0.99],
      "exp_p2": [0.86, 1.38, 2.20, 3.55],
      "obs": [0.50, 0.68, 1.24, 1.72],
      "ref_line": 1.0
    }
  }
}"##;

/// Parsed `curve1d` specification holding its compiled [`FigureSpec`].
#[derive(Debug, Clone)]
pub struct Curve1dSpec {
    pub figure: FigureSpec,
}

impl Curve1dSpec {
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

/// Compile a `curve1d` JSON string into a [`FigureSpec`].
pub fn compile_json(text: &str) -> Result<FigureSpec, String> {
    let v = parse_root_object(text, "curve1d")?;
    compile_value(&v)
}

/// Render a `curve1d` JSON string via [`crate::scene::draw`].
pub fn draw_json(text: &str) -> Result<Canvas, String> {
    let spec = compile_json(text)?;
    draw(&spec)
}

#[derive(Clone)]
struct PointRecord {
    x: Vec<f64>,
    edges: Option<Vec<f64>>,
    y: Vec<f64>,
    err_lo: Vec<f64>,
    err_hi: Vec<f64>,
    x_err: Option<Value>,
    color: Option<Value>,
    marker: Option<Value>,
    marker_size: Option<Value>,
    label: String,
    is_y2: bool,
}

#[derive(Clone)]
struct CurveRecord {
    x: Vec<f64>,
    y: Vec<f64>,
    color: Option<Value>,
    style: Option<Value>,
    width: Option<Value>,
    marker: Option<Value>,
    label: String,
    is_y2: bool,
}

const DEFAULT_POINT_MARKERS: [&str; 6] = [
    "circle",
    "open_circle",
    "square",
    "triangle",
    "triangle_down",
    "diamond",
];

/// Compile a `curve1d` [`serde_json::Value`] into a [`FigureSpec`].
pub fn compile_value(v: &Value) -> Result<FigureSpec, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "curve1d spec must be a JSON object".to_string())?;

    let mut top_layers: Vec<Value> = Vec::new();
    let mut point_records: Vec<PointRecord> = Vec::new();
    let mut curve_records: Vec<CurveRecord> = Vec::new();

    // 1. Optional `brazil` shorthand (vertical OR transposed horizontal!)
    if let Some(bv) = obj.get("brazil").filter(|x| !x.is_null()) {
        compile_brazil(bv, &mut top_layers)?;
    }

    // 2. General bands (vertical `(x, y_lo, y_hi)`, horizontal `(y, x_lo, x_hi)`, or `polygons`)
    if let Some(arr) = obj.get("bands").and_then(Value::as_array) {
        for (bi, bv) in arr.iter().enumerate() {
            let b_obj = bv
                .as_object()
                .ok_or_else(|| format!("curve1d bands[{bi}] must be a JSON object"))?;
            let mut layer = b_obj.clone();
            layer.insert("kind".into(), json!("band"));
            layer.entry("zorder").or_insert_with(|| json!(3.0));
            // For horizontal bands with `center_x` given without `center_y`, default `center_y` to `y`.
            if layer.contains_key("center_x") && !layer.contains_key("center_y") {
                if let Some(yv) = b_obj.get("y") {
                    layer.insert("center_y".into(), yv.clone());
                }
            }
            top_layers.push(Value::Object(layer));
        }
    }

    // 3. Curves
    if let Some(arr) = obj.get("curves").and_then(Value::as_array) {
        for (ci, cv) in arr.iter().enumerate() {
            let c_obj = cv
                .as_object()
                .ok_or_else(|| format!("curve1d curves[{ci}] must be a JSON object"))?;
            let mut layer = c_obj.clone();
            layer.insert("kind".into(), json!("curve"));
            layer.entry("zorder").or_insert_with(|| json!(8.0));
            let is_y2 = c_obj.get("axis").and_then(Value::as_str).is_some_and(|a| {
                matches!(
                    a.trim().to_ascii_lowercase().as_str(),
                    "y2" | "right" | "secondary"
                )
            });
            if let (Some(xv), Some(yv)) = (
                parse_opt_f64_vec(c_obj.get("x"), &format!("curves[{ci}].x"))?,
                parse_opt_f64_vec(c_obj.get("y"), &format!("curves[{ci}].y"))?,
            ) {
                if xv.len() != yv.len() {
                    return Err(format!(
                        "curves[{ci}]: x length ({}) != y length ({})",
                        xv.len(),
                        yv.len()
                    ));
                }
                curve_records.push(CurveRecord {
                    x: xv,
                    y: yv,
                    color: c_obj.get("color").cloned(),
                    style: c_obj.get("style").cloned(),
                    width: c_obj.get("width").cloned(),
                    marker: c_obj.get("marker").cloned(),
                    label: c_obj
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    is_y2,
                });
            }
            top_layers.push(Value::Object(layer));
        }
    }

    // 4. Points (data / spectrum / efficiency w/ stat error bars, syst boxes, & Clopper-Pearson)
    if let Some(arr) = obj.get("points").and_then(Value::as_array) {
        for (pi, pv) in arr.iter().enumerate() {
            let p_obj = pv
                .as_object()
                .ok_or_else(|| format!("curve1d points[{pi}] must be a JSON object"))?;
            let edges = parse_opt_f64_vec(p_obj.get("edges"), &format!("points[{pi}].edges"))?;
            let x_opt = parse_opt_f64_vec(p_obj.get("x"), &format!("points[{pi}].x"))?;

            // Resolve (values, err_lo, err_hi) from either `clopper_pearson` / `passed`+`total` or `values`/`y`
            let cp_obj = p_obj.get("clopper_pearson").and_then(Value::as_object);
            let passed_v = cp_obj
                .and_then(|m| m.get("passed"))
                .or_else(|| p_obj.get("passed"));
            let total_v = cp_obj
                .and_then(|m| m.get("total"))
                .or_else(|| p_obj.get("total"));

            let (values, err_lo, err_hi, error_mode_str) = if let (Some(pv_a), Some(tv_a)) =
                (passed_v, total_v)
            {
                let passed = parse_f64_vec(pv_a, &format!("points[{pi}].passed"))?;
                let total = parse_f64_vec(tv_a, &format!("points[{pi}].total"))?;
                if passed.len() != total.len() {
                    return Err(format!(
                        "points[{pi}]: passed length ({}) != total length ({})",
                        passed.len(),
                        total.len()
                    ));
                }
                let mut effs = Vec::with_capacity(passed.len());
                let mut el = Vec::with_capacity(passed.len());
                let mut eh = Vec::with_capacity(passed.len());
                for (&k, &n) in passed.iter().zip(&total) {
                    let (e, lo, hi) = clopper_pearson(k, n);
                    effs.push(e);
                    el.push(lo);
                    eh.push(hi);
                }
                (effs, el, eh, "explicit".to_string())
            } else {
                let raw_vals = p_obj
                    .get("values")
                    .or_else(|| p_obj.get("y"))
                    .ok_or_else(|| {
                        format!("points[{pi}] missing \"values\" (or \"y\" / \"clopper_pearson\")")
                    })?;
                let vals = parse_f64_vec(raw_vals, &format!("points[{pi}].values"))?;
                let n = vals.len();
                let explicit = resolve_sym_or_asym(
                    pv,
                    n,
                    "errors",
                    "errors_lo",
                    "errors_hi",
                    &format!("points[{pi}]"),
                )?
                .or(resolve_sym_or_asym(
                    pv,
                    n,
                    "stat",
                    "stat_lo",
                    "stat_hi",
                    &format!("points[{pi}]"),
                )?)
                .or(resolve_sym_or_asym(
                    pv,
                    n,
                    "err",
                    "err_lo",
                    "err_hi",
                    &format!("points[{pi}]"),
                )?);
                let req_mode = p_obj
                    .get("error_mode")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase());
                if let Some((lo, hi)) = explicit {
                    (vals, lo, hi, req_mode.unwrap_or_else(|| "explicit".into()))
                } else {
                    let mode = req_mode.unwrap_or_else(|| "none".into());
                    let (lo, hi) = match mode.as_str() {
                        "garwood" | "poisson" => {
                            vals.iter().map(|&x| crate::shapes::garwood(x)).unzip()
                        }
                        "sqrt" | "symmetric" => {
                            let e: Vec<f64> = vals
                                .iter()
                                .map(|&x| if x > 0.0 { x.sqrt() } else { 0.0 })
                                .collect();
                            (e.clone(), e)
                        }
                        _ => (vec![0.0; n], vec![0.0; n]),
                    };
                    (vals, lo, hi, mode)
                }
            };

            let n = values.len();
            let xs: Vec<f64> = if let Some(ref e) = edges {
                if e.len() != n + 1 {
                    return Err(format!(
                        "points[{pi}]: edges length ({}) != values + 1 ({})",
                        e.len(),
                        n + 1
                    ));
                }
                e.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect()
            } else if let Some(ref xv) = x_opt {
                if xv.len() != n {
                    return Err(format!(
                        "points[{pi}]: x length ({}) != values length ({n})",
                        xv.len()
                    ));
                }
                xv.clone()
            } else {
                (0..n).map(|i| i as f64 + 0.5).collect()
            };

            let syst_pair = resolve_sym_or_asym(
                pv,
                n,
                "syst",
                "syst_lo",
                "syst_hi",
                &format!("points[{pi}]"),
            )?;

            let mut layer = Map::new();
            layer.insert("kind".into(), json!("data"));
            layer.insert(
                "zorder".into(),
                p_obj.get("zorder").cloned().unwrap_or_else(|| json!(10.0)),
            );
            if let Some(ref e) = edges {
                layer.insert("edges".into(), f64_slice_to_json(e));
            } else {
                layer.insert("x".into(), f64_slice_to_json(&xs));
            }
            layer.insert("values".into(), f64_slice_to_json(&values));
            if error_mode_str == "explicit" {
                layer.insert("errors_lo".into(), f64_slice_to_json(&err_lo));
                layer.insert("errors_hi".into(), f64_slice_to_json(&err_hi));
            }
            layer.insert("error_mode".into(), json!(error_mode_str));

            if let Some((slo, shi)) = syst_pair {
                layer.insert("syst_lo".into(), f64_slice_to_json(&slo));
                layer.insert("syst_hi".into(), f64_slice_to_json(&shi));
            }

            let x_err_val = if let Some(xe) = p_obj.get("x_err") {
                Some(xe.clone())
            } else if edges.is_some() {
                Some(json!(true))
            } else {
                None
            };
            if let Some(ref xe) = x_err_val {
                layer.insert("x_err".into(), xe.clone());
            }

            let color_val = p_obj.get("color").cloned().unwrap_or_else(|| {
                if pi == 0 && arr.len() == 1 {
                    json!("#000000")
                } else {
                    json!(format!("C{pi}"))
                }
            });
            layer.insert("color".into(), color_val.clone());

            let marker_val = p_obj
                .get("marker")
                .cloned()
                .unwrap_or_else(|| json!(DEFAULT_POINT_MARKERS[pi % DEFAULT_POINT_MARKERS.len()]));
            layer.insert("marker".into(), marker_val.clone());

            copy_if_present(
                &mut layer,
                p_obj,
                &[
                    "label",
                    "marker_size",
                    "marker_edge",
                    "clip_markers",
                    "draw_zero_bars",
                    "offscale_arrows",
                    "axis",
                ],
            );

            let is_y2 = p_obj.get("axis").and_then(Value::as_str).is_some_and(|a| {
                matches!(
                    a.trim().to_ascii_lowercase().as_str(),
                    "y2" | "right" | "secondary"
                )
            });
            point_records.push(PointRecord {
                x: xs,
                edges,
                y: values,
                err_lo,
                err_hi,
                x_err: x_err_val,
                color: Some(color_val),
                marker: Some(marker_val),
                marker_size: p_obj.get("marker_size").cloned(),
                label: p_obj
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                is_y2,
            });
            top_layers.push(Value::Object(layer));
        }
    }

    if top_layers.is_empty() {
        return Err(
            "curve1d requires at least one of \"brazil\", \"bands\", \"curves\", or \"points\""
                .into(),
        );
    }

    // 5. Reference lines, spans, arrows, annotations
    push_vlines(&mut top_layers, obj.get("vlines"), 7.0)?;
    push_hlines(&mut top_layers, obj.get("hlines"), 7.0)?;
    push_vspans(&mut top_layers, obj.get("vspans"), 2.0)?;
    push_hspans(&mut top_layers, obj.get("hspans"), 2.0)?;
    push_arrows(&mut top_layers, obj.get("arrows"), 12.0)?;
    push_annotations(&mut top_layers, obj.get("annotations"), 14.0)?;

    // 6. Optional lower ratio pad (`ratio_pad`)
    let ratio_cfg: Option<Map<String, Value>> = match obj.get("ratio_pad") {
        Some(Value::Bool(true)) => Some(Map::new()),
        Some(Value::Object(m)) => Some(m.clone()),
        _ => None,
    };

    let log_x = obj.get("log_x").and_then(Value::as_bool).unwrap_or(false);
    let log_y = obj.get("log_y").and_then(Value::as_bool).unwrap_or(false);
    let x_range = parse_range(obj.get("x_range"));
    let y_range = parse_range(obj.get("y_range"));

    let mut top_panel = Map::new();
    top_panel.insert("id".into(), json!("main"));
    if let Some(title) = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        top_panel.insert("title".into(), json!(title));
    }

    let mut top_x = Map::new();
    if ratio_cfg.is_none() {
        if let Some(xt) = obj.get("x_title").and_then(Value::as_str) {
            top_x.insert("title".into(), json!(xt));
        }
    }
    if let Some((lo, hi)) = x_range {
        top_x.insert("range".into(), json!([lo, hi]));
    }
    if log_x {
        top_x.insert("log".into(), json!(true));
    }
    top_panel.insert("x_axis".into(), Value::Object(top_x));

    let mut top_y = Map::new();
    if let Some(yt) = obj.get("y_title").and_then(Value::as_str) {
        top_y.insert("title".into(), json!(yt));
    }
    if let Some((lo, hi)) = y_range {
        top_y.insert("range".into(), json!([lo, hi]));
    }
    if log_y {
        top_y.insert("log".into(), json!(true));
    }
    top_panel.insert("y_axis".into(), Value::Object(top_y));

    copy_if_present(&mut top_panel, obj, &["y2_axis", "x2_axis", "grid"]);
    if let Some(leg) = build_legend_value(obj) {
        top_panel.insert("legend".into(), leg);
    }
    top_panel.insert("layers".into(), Value::Array(top_layers));

    let mut panels = vec![Value::Object(top_panel)];
    let mut heights = vec![3.0];

    if let Some(rc) = ratio_cfg {
        let ratio_panel =
            build_ratio_pad(&rc, obj, &point_records, &curve_records, x_range, log_x)?;
        let rh = rc
            .get("height")
            .and_then(Value::as_f64)
            .filter(|&h| h > 0.0)
            .unwrap_or(1.0);
        panels.push(ratio_panel);
        heights.push(rh);
    }

    let mut fig = Map::new();
    copy_figure_meta(&mut fig, obj);
    if panels.len() > 1 {
        fig.insert(
            "layout".into(),
            json!({
                "kind": "stack_v",
                "heights": heights,
                "shared_x": true,
                "gap": 10.0
            }),
        );
    } else {
        fig.insert("layout".into(), json!({ "kind": "single" }));
    }
    fig.insert("panels".into(), Value::Array(panels));

    FigureSpec::from_value(&Value::Object(fig))
}

/// Compile the `brazil` shorthand into Scene `Band` + `Curve` (+ optional ref line) layers
/// supporting BOTH `"vertical"` and transposed `"horizontal"` orientations.
fn compile_brazil(bv: &Value, layers: &mut Vec<Value>) -> Result<(), String> {
    let b = bv
        .as_object()
        .ok_or_else(|| "curve1d \"brazil\" must be a JSON object".to_string())?;
    let orient = b
        .get("orientation")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "vertical".into());
    let horizontal = matches!(orient.as_str(), "horizontal" | "horiz" | "transposed" | "h");

    // In horizontal mode, accept `y` OR fallback to `x` as the independent vertical coordinate.
    let coord_v = if horizontal {
        b.get("y").or_else(|| b.get("x")).ok_or_else(|| {
            "brazil (horizontal) missing \"y\" (or \"x\") coordinate array".to_string()
        })?
    } else {
        b.get("x")
            .ok_or_else(|| "brazil missing \"x\" coordinate array".to_string())?
    };
    let coord = parse_f64_vec(coord_v, "brazil.x")?;
    let n = coord.len();
    if n < 2 {
        return Err("brazil requires at least 2 points".into());
    }

    let check_len = |name: &str, v: Option<Vec<f64>>| -> Result<Option<Vec<f64>>, String> {
        if let Some(ref arr) = v {
            if arr.len() != n {
                return Err(format!(
                    "brazil.{name} length ({}) != coordinate length ({n})",
                    arr.len()
                ));
            }
        }
        Ok(v)
    };

    let exp = check_len("exp", parse_opt_f64_vec(b.get("exp"), "brazil.exp")?)?;
    let exp_m1 = check_len(
        "exp_m1",
        parse_opt_f64_vec(b.get("exp_m1"), "brazil.exp_m1")?,
    )?;
    let exp_p1 = check_len(
        "exp_p1",
        parse_opt_f64_vec(b.get("exp_p1"), "brazil.exp_p1")?,
    )?;
    let exp_m2 = check_len(
        "exp_m2",
        parse_opt_f64_vec(b.get("exp_m2"), "brazil.exp_m2")?,
    )?;
    let exp_p2 = check_len(
        "exp_p2",
        parse_opt_f64_vec(b.get("exp_p2"), "brazil.exp_p2")?,
    )?;
    let obs = check_len("obs", parse_opt_f64_vec(b.get("obs"), "brazil.obs")?)?;
    let theory = check_len(
        "theory",
        parse_opt_f64_vec(b.get("theory"), "brazil.theory")?,
    )?;
    let theory_down = check_len(
        "theory_down",
        parse_opt_f64_vec(b.get("theory_down"), "brazil.theory_down")?,
    )?;
    let theory_up = check_len(
        "theory_up",
        parse_opt_f64_vec(b.get("theory_up"), "brazil.theory_up")?,
    )?;

    let c_1s = b
        .get("band_1s_color")
        .cloned()
        .unwrap_or_else(|| json!("#58C458"));
    let c_2s = b
        .get("band_2s_color")
        .cloned()
        .unwrap_or_else(|| json!("#F7D138"));
    let c_exp = b
        .get("exp_color")
        .cloned()
        .unwrap_or_else(|| json!("#000000"));
    let c_obs = b
        .get("obs_color")
        .cloned()
        .unwrap_or_else(|| json!("#000000"));
    let c_th = b
        .get("theory_color")
        .cloned()
        .unwrap_or_else(|| json!("#BD1F01"));
    let c_th_band = b
        .get("theory_band_color")
        .cloned()
        .unwrap_or_else(|| json!("#F49C93"));

    let lbl_1s = b
        .get("band_1s_label")
        .and_then(Value::as_str)
        .unwrap_or("68% expected");
    let lbl_2s = b
        .get("band_2s_label")
        .and_then(Value::as_str)
        .unwrap_or("95% expected");
    let lbl_exp = b
        .get("exp_label")
        .and_then(Value::as_str)
        .unwrap_or("Median expected");
    let lbl_obs = b
        .get("obs_label")
        .and_then(Value::as_str)
        .unwrap_or("Observed");
    let lbl_th = b
        .get("theory_label")
        .and_then(Value::as_str)
        .unwrap_or("Theory");

    let make_band =
        |lo: &[f64], hi: &[f64], col: Value, alpha: f64, label: &str, z: f64| -> Value {
            if horizontal {
                json!({
                    "kind": "band",
                    "zorder": z,
                    "y": f64_slice_to_json(&coord),
                    "x_lo": f64_slice_to_json(lo),
                    "x_hi": f64_slice_to_json(hi),
                    "color": col,
                    "alpha": alpha,
                    "label": label
                })
            } else {
                json!({
                    "kind": "band",
                    "zorder": z,
                    "x": f64_slice_to_json(&coord),
                    "y_lo": f64_slice_to_json(lo),
                    "y_hi": f64_slice_to_json(hi),
                    "color": col,
                    "alpha": alpha,
                    "label": label
                })
            }
        };

    let make_curve = |vals: &[f64],
                      col: Value,
                      style: Value,
                      width: f64,
                      label: &str,
                      marker: Option<Value>,
                      z: f64|
     -> Value {
        let mut m = Map::new();
        m.insert("kind".into(), json!("curve"));
        m.insert("zorder".into(), json!(z));
        if horizontal {
            m.insert("x".into(), f64_slice_to_json(vals));
            m.insert("y".into(), f64_slice_to_json(&coord));
        } else {
            m.insert("x".into(), f64_slice_to_json(&coord));
            m.insert("y".into(), f64_slice_to_json(vals));
        }
        m.insert("color".into(), col);
        m.insert("style".into(), style);
        m.insert("width".into(), json!(width));
        m.insert("label".into(), json!(label));
        if let Some(mk) = marker {
            m.insert("marker".into(), mk);
            if let Some(ms) = b.get("obs_marker_size") {
                m.insert("marker_size".into(), ms.clone());
            } else {
                m.insert("marker_size".into(), json!(0.85));
            }
        }
        Value::Object(m)
    };

    if let (Some(ref m2), Some(ref p2)) = (exp_m2, exp_p2) {
        layers.push(make_band(m2, p2, c_2s, 0.92, lbl_2s, 2.5));
    }
    if let (Some(ref m1), Some(ref p1)) = (exp_m1, exp_p1) {
        layers.push(make_band(m1, p1, c_1s, 0.94, lbl_1s, 3.0));
    }
    if let (Some(ref td), Some(ref tu)) = (theory_down, theory_up) {
        layers.push(make_band(td, tu, c_th_band, 0.40, "", 3.5));
    }
    if let Some(ref e) = exp {
        layers.push(make_curve(
            e,
            c_exp,
            json!("dashed"),
            2.2,
            lbl_exp,
            None,
            7.0,
        ));
    }
    if let Some(ref th) = theory {
        let ts = b
            .get("theory_style")
            .cloned()
            .unwrap_or_else(|| json!("solid"));
        layers.push(make_curve(th, c_th, ts, 2.2, lbl_th, None, 8.0));
    }
    if let Some(ref o) = obs {
        let mk = b
            .get("obs_marker")
            .cloned()
            .or_else(|| Some(json!("circle")));
        layers.push(make_curve(o, c_obs, json!("solid"), 2.4, lbl_obs, mk, 9.0));
    }
    if let Some(rl) = b
        .get("ref_line")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
    {
        if horizontal {
            layers.push(json!({
                "kind": "vline",
                "x": rl,
                "color": "#555555",
                "style": "dotted",
                "width": 1.5,
                "zorder": 6.5
            }));
        } else {
            layers.push(json!({
                "kind": "hline",
                "y": rl,
                "color": "#555555",
                "style": "dotted",
                "width": 1.5,
                "zorder": 6.5
            }));
        }
    }

    Ok(())
}

/// Linearly evaluate `(xs, ys)` at query `xq` (returns `None` outside `[xs.min, xs.max]`).
fn interp_linear(xs: &[f64], ys: &[f64], xq: f64) -> Option<f64> {
    if xs.is_empty() || xs.len() != ys.len() {
        return None;
    }
    for i in 0..xs.len() {
        if (xs[i] - xq).abs() <= 1e-12 * xq.abs().max(1.0) {
            return ys[i].is_finite().then_some(ys[i]);
        }
    }
    for i in 0..xs.len().saturating_sub(1) {
        let (x0, x1) = (xs[i], xs[i + 1]);
        if (x0 <= xq && xq <= x1) || (x1 <= xq && xq <= x0) {
            let dx = x1 - x0;
            if dx.abs() > 1e-15 && ys[i].is_finite() && ys[i + 1].is_finite() {
                let t = (xq - x0) / dx;
                return Some(ys[i] + t * (ys[i + 1] - ys[i]));
            }
        }
    }
    None
}

fn build_ratio_pad(
    rc: &Map<String, Value>,
    root: &Map<String, Value>,
    points: &[PointRecord],
    curves: &[CurveRecord],
    x_range: Option<(f64, f64)>,
    log_x: bool,
) -> Result<Value, String> {
    let mut pad_layers: Vec<Value> = vec![json!({
        "kind": "hline",
        "y": 1.0,
        "color": "#555555",
        "style": "dashed",
        "width": 1.2,
        "zorder": 3.0
    })];

    let has_explicit =
        rc.contains_key("curves") || rc.contains_key("points") || rc.contains_key("layers");
    if let Some(arr) = rc.get("layers").and_then(Value::as_array) {
        pad_layers.extend(arr.iter().cloned());
    }
    if let Some(arr) = rc.get("curves").and_then(Value::as_array) {
        for (i, cv) in arr.iter().enumerate() {
            let mut m = cv
                .as_object()
                .ok_or_else(|| format!("ratio_pad.curves[{i}] must be an object"))?
                .clone();
            m.insert("kind".into(), json!("curve"));
            m.entry("zorder").or_insert_with(|| json!(8.0));
            pad_layers.push(Value::Object(m));
        }
    }
    if let Some(arr) = rc.get("points").and_then(Value::as_array) {
        for (i, pv) in arr.iter().enumerate() {
            let mut m = pv
                .as_object()
                .ok_or_else(|| format!("ratio_pad.points[{i}] must be an object"))?
                .clone();
            m.insert("kind".into(), json!("data"));
            m.entry("zorder").or_insert_with(|| json!(10.0));
            pad_layers.push(Value::Object(m));
        }
    }

    if !has_explicit {
        let ref_idx = rc.get("ref_index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let y1_points: Vec<&PointRecord> = points.iter().filter(|p| !p.is_y2).collect();
        let y1_curves: Vec<&CurveRecord> = curves.iter().filter(|c| !c.is_y2).collect();

        if y1_points.len() >= 2 {
            let r_i = ref_idx.min(y1_points.len() - 1);
            let denom = y1_points[r_i];
            // Relative reference uncertainty band around 1.0 if denominator carries errors
            let has_denom_err = denom.err_lo.iter().chain(&denom.err_hi).any(|&e| e > 0.0);
            if has_denom_err && denom.x.len() >= 2 {
                let y_lo: Vec<f64> = denom
                    .y
                    .iter()
                    .zip(&denom.err_lo)
                    .map(|(&yv, &el)| {
                        if yv.abs() > 1e-12 {
                            1.0 - el / yv.abs()
                        } else {
                            1.0
                        }
                    })
                    .collect();
                let y_hi: Vec<f64> = denom
                    .y
                    .iter()
                    .zip(&denom.err_hi)
                    .map(|(&yv, &eh)| {
                        if yv.abs() > 1e-12 {
                            1.0 + eh / yv.abs()
                        } else {
                            1.0
                        }
                    })
                    .collect();
                pad_layers.push(json!({
                    "kind": "band",
                    "zorder": 2.5,
                    "x": f64_slice_to_json(&denom.x),
                    "y_lo": f64_slice_to_json(&y_lo),
                    "y_hi": f64_slice_to_json(&y_hi),
                    "color": denom.color.clone().unwrap_or_else(|| json!("#888888")),
                    "alpha": 0.22
                }));
            }
            for (idx, num) in y1_points.iter().enumerate() {
                if idx == r_i {
                    continue;
                }
                let mut rv = Vec::with_capacity(num.x.len());
                let mut rlo = Vec::with_capacity(num.x.len());
                let mut rhi = Vec::with_capacity(num.x.len());
                for i in 0..num.x.len() {
                    let y_den =
                        if num.x.len() == denom.x.len() && (num.x[i] - denom.x[i]).abs() < 1e-9 {
                            Some(denom.y[i])
                        } else {
                            interp_linear(&denom.x, &denom.y, num.x[i])
                        };
                    if let Some(d) = y_den.filter(|&v| v.is_finite() && v.abs() > 1e-12) {
                        let ratio = num.y[i] / d;
                        rv.push(ratio);
                        rlo.push(num.err_lo[i].max(0.0) / d.abs());
                        rhi.push(num.err_hi[i].max(0.0) / d.abs());
                    } else {
                        rv.push(f64::NAN);
                        rlo.push(0.0);
                        rhi.push(0.0);
                    }
                }
                let mut dl = Map::new();
                dl.insert("kind".into(), json!("data"));
                dl.insert("zorder".into(), json!(10.0));
                if let Some(ref e) = num.edges {
                    dl.insert("edges".into(), f64_slice_to_json(e));
                } else {
                    dl.insert("x".into(), f64_slice_to_json(&num.x));
                }
                dl.insert("values".into(), f64_slice_to_json(&rv));
                dl.insert("errors_lo".into(), f64_slice_to_json(&rlo));
                dl.insert("errors_hi".into(), f64_slice_to_json(&rhi));
                dl.insert("error_mode".into(), json!("explicit"));
                if let Some(ref xe) = num.x_err {
                    dl.insert("x_err".into(), xe.clone());
                }
                if let Some(ref c) = num.color {
                    dl.insert("color".into(), c.clone());
                }
                if let Some(ref mk) = num.marker {
                    dl.insert("marker".into(), mk.clone());
                }
                if let Some(ref ms) = num.marker_size {
                    dl.insert("marker_size".into(), ms.clone());
                }
                if !num.label.is_empty() {
                    dl.insert("label".into(), json!(num.label));
                }
                pad_layers.push(Value::Object(dl));
            }
        } else if y1_curves.len() >= 2 {
            let r_i = ref_idx.min(y1_curves.len() - 1);
            let denom = y1_curves[r_i];
            for (idx, num) in y1_curves.iter().enumerate() {
                if idx == r_i {
                    continue;
                }
                let mut rx = Vec::with_capacity(num.x.len());
                let mut ry = Vec::with_capacity(num.x.len());
                for i in 0..num.x.len() {
                    let y_den =
                        if num.x.len() == denom.x.len() && (num.x[i] - denom.x[i]).abs() < 1e-9 {
                            Some(denom.y[i])
                        } else {
                            interp_linear(&denom.x, &denom.y, num.x[i])
                        };
                    if let Some(d) = y_den.filter(|&v| v.is_finite() && v.abs() > 1e-12) {
                        rx.push(num.x[i]);
                        ry.push(num.y[i] / d);
                    }
                }
                if !rx.is_empty() {
                    let mut cl = Map::new();
                    cl.insert("kind".into(), json!("curve"));
                    cl.insert("zorder".into(), json!(8.0));
                    cl.insert("x".into(), f64_slice_to_json(&rx));
                    cl.insert("y".into(), f64_slice_to_json(&ry));
                    if let Some(ref c) = num.color {
                        cl.insert("color".into(), c.clone());
                    }
                    if let Some(ref st) = num.style {
                        cl.insert("style".into(), st.clone());
                    }
                    if let Some(ref w) = num.width {
                        cl.insert("width".into(), w.clone());
                    }
                    if let Some(ref mk) = num.marker {
                        cl.insert("marker".into(), mk.clone());
                    }
                    if !num.label.is_empty() {
                        cl.insert("label".into(), json!(num.label));
                    }
                    pad_layers.push(Value::Object(cl));
                }
            }
        }
    }

    push_vlines(&mut pad_layers, rc.get("vlines"), 7.0)?;
    push_hlines(&mut pad_layers, rc.get("hlines"), 7.0)?;
    push_annotations(&mut pad_layers, rc.get("annotations"), 14.0)?;

    let mut pad_panel = Map::new();
    pad_panel.insert("id".into(), json!("ratio"));

    let mut rx_axis = Map::new();
    if let Some(xt) = root.get("x_title").and_then(Value::as_str) {
        rx_axis.insert("title".into(), json!(xt));
    }
    if let Some((lo, hi)) = x_range {
        rx_axis.insert("range".into(), json!([lo, hi]));
    }
    if log_x {
        rx_axis.insert("log".into(), json!(true));
    }
    pad_panel.insert("x_axis".into(), Value::Object(rx_axis));

    let mut ry_axis = Map::new();
    ry_axis.insert(
        "title".into(),
        json!(rc.get("y_title").and_then(Value::as_str).unwrap_or("Ratio")),
    );
    if let Some((lo, hi)) = parse_range(rc.get("y_range")) {
        ry_axis.insert("range".into(), json!([lo, hi]));
    } else {
        ry_axis.insert("range".into(), json!([0.5, 1.5]));
    }
    pad_panel.insert("y_axis".into(), Value::Object(ry_axis));

    if let Some(g) = rc
        .get("grid")
        .or_else(|| root.get("grid"))
        .filter(|x| !x.is_null())
    {
        pad_panel.insert("grid".into(), g.clone());
    } else {
        pad_panel.insert("grid".into(), json!({ "x": false, "y": true }));
    }
    pad_panel.insert(
        "legend".into(),
        rc.get("legend")
            .filter(|x| !x.is_null())
            .cloned()
            .unwrap_or_else(|| json!({ "pos": "none" })),
    );
    pad_panel.insert("layers".into(), Value::Array(pad_layers));

    Ok(Value::Object(pad_panel))
}
