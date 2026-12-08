//! Semantic archetype 1: **`dist1d`** — 1D Binned Distributions, Stacked Data/MC,
//! Multi-Region SR Summaries & Systematic Breakdowns.
//!
//! Compiles a clean, user-friendly JSON specification directly into [`crate::scene::FigureSpec`]
//! and renders exclusively via [`crate::scene::draw`] with zero duplicated drawing code.

use serde_json::{json, Map, Value};

use crate::render::Canvas;
use crate::scene::{draw, FigureSpec};
use crate::shapes::garwood;

use super::{
    build_legend_value, copy_figure_meta, copy_if_present, cousins_highland_significance,
    f64_slice_to_json, parse_f64_vec, parse_opt_f64_vec, parse_range, parse_root_object,
    push_annotations, push_arrows, push_hlines, push_hspans, push_vlines, push_vspans,
    resolve_sym_or_asym,
};

/// Strict valid JSON schema and minimal example for `hep-fig schema dist1d`.
pub const SCHEMA: &str = r##"{
  "command": "hep-fig dist1d <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] [--out PATH]",
  "description": "1D binned distribution, stacked Data/MC, multi-region SR summary, or systematic breakdown with 0..2 lower pads (ratio, pull, Cousins-Highland significance)",
  "schema": {
    "experiment": "cms | atlas | lhcb | alice | dune | none (default: cms)",
    "status": "string (default: Preliminary)",
    "cms_label": "string (optional override of experiment+status stamp)",
    "lumi_label": "string (optional luminosity / sqrt(s) text)",
    "extra_lines": ["string"],
    "label_loc": "0..5 | above | inside | stacked | split | atlas | top-right",
    "title": "string (optional panel title)",
    "suptitle": "string (optional figure super-title)",
    "footnote": "string (optional bottom footnote)",
    "width": "number (optional)",
    "height": "number (optional)",
    "edges": "number[] (optional bin edges of length N+1; defaults to 0..=N when categories is given)",
    "categories": "string[] (optional categorical bin labels of length N)",
    "x_label_angle": "number (optional rotation in degrees for categorical x labels)",
    "x_label_size": "number (optional font size fraction)",
    "brackets": [{"caption": "string", "spans": [[1, 3, "label"]]}],
    "x_title": "string",
    "y_title": "string (default: Events / bin)",
    "x_range": ["min", "max"],
    "y_range": ["min", "max"],
    "log_x": "bool (default: false)",
    "log_y": "bool (default: false)",
    "grid": "bool | {x, y, minor_x, minor_y, style, color, width, alpha}",
    "stack": [{"label": "string", "values": ["number"], "color": "colour", "alpha": 1.0, "line_color": "colour", "line_width": 0.8, "hatch": "string"}],
    "stack_uncertainty": {"label": "string", "errors": ["number"], "errors_lo": ["number"], "errors_hi": ["number"], "color": "colour", "hatch": "///", "fill": "colour", "alpha": 0.8},
    "overlays": [{"label": "string", "values": ["number"], "edges": ["number"], "draw": "step | stepfilled | bar | none", "color": "colour", "style": "solid | dashed | dotted | dashdot", "width": 2.2, "alpha": 1.0, "hatch": "string", "errors": ["number"], "error_style": "none | bars | band | hatch"}],
    "signals": "same schema as overlays (defaults to style='dashed' for signal curves)",
    "data": {"label": "Data", "values": ["number"], "errors": ["number"], "errors_lo": ["number"], "errors_hi": ["number"], "error_mode": "garwood | sqrt | explicit | none", "marker": "circle", "color": "#000000", "draw_zero_bars": true},
    "cut_arrows": [{"x": "number", "direction": "right | left", "y_frac": 0.72, "color": "#BD1F01", "label": "string"}],
    "vlines": ["number | {x, label, color, style, width, span_pads}"],
    "hlines": ["number | {y, label, color, style, width}"],
    "annotations": [{"text": "string", "x": "number", "y": "number", "coords": "data | axes | ndc", "angle": "number", "color": "colour", "size": 0.030, "align": "center"}],
    "bottom_pads": [{
      "kind": "ratio | pull | significance",
      "y_title": "string",
      "y_range": ["min", "max"],
      "offscale_arrows": true,
      "values": "number[] (optional explicit values; auto-computed from data vs stack when omitted)",
      "data": "number[] (optional override numerator)",
      "model": "number[] (optional override denominator / background)",
      "overlays": "optional extra ratio/pre-fit curves overlaid in this pad",
      "curves": "optional extra continuous curves overlaid in this pad",
      "prefit": "optional {label, values, color, style, width, divide_by_model} pre-fit overlay",
      "pos_color": "#D62728",
      "neg_color": "#1F77B4",
      "height": 1.0
    }],
    "bottom_pad": "single bottom pad object shortcut",
    "ratio": "bool | bottom pad object shortcut for kind='ratio'",
    "significance": "bool | bottom pad object shortcut for kind='significance'",
    "pull": "bool | bottom pad object shortcut for kind='pull'",
    "legend": {"pos": "auto | top-right | top-left | bottom-right | bottom-left | top-center | outside-right | none", "ncol": 1, "title": "string", "frame": true, "alpha": 0.96, "bg": "#FFFFFF", "size": 0.029, "anchor": ["fx", "fy"], "entries": []}
  },
  "minimal_example": {
    "experiment": "cms",
    "status": "Preliminary",
    "lumi_label": "138 fb^{-1} (13 TeV)",
    "edges": [0, 50, 100, 150, 200],
    "x_title": "p_{T}^{miss} [GeV]",
    "y_title": "Events / 50 GeV",
    "log_y": true,
    "stack": [
      {"label": "W+jets", "values": [40, 22, 10, 4], "color": "#FFA90E"},
      {"label": "t#bar{t}", "values": [110, 58, 24, 9], "color": "#3F90DA"}
    ],
    "stack_uncertainty": {"label": "SM unc.", "errors": [16, 9, 4.5, 2.2], "hatch": "///"},
    "signals": [{"label": "Signal", "values": [8, 15, 19, 12], "color": "#BD1F01", "style": "dashed"}],
    "data": {"label": "Data", "values": [146, 84, 37, 11], "error_mode": "garwood"},
    "ratio": true
  }
}"##;

/// Parsed `dist1d` specification holding its compiled [`FigureSpec`].
#[derive(Debug, Clone)]
pub struct Dist1dSpec {
    pub figure: FigureSpec,
}

impl Dist1dSpec {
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

/// Compile a `dist1d` JSON string into a [`FigureSpec`].
pub fn compile_json(text: &str) -> Result<FigureSpec, String> {
    let v = parse_root_object(text, "dist1d")?;
    compile_value(&v)
}

/// Render a `dist1d` JSON string via [`crate::scene::draw`].
pub fn draw_json(text: &str) -> Result<Canvas, String> {
    let spec = compile_json(text)?;
    draw(&spec)
}

#[derive(Clone)]
struct ExtractedData {
    values: Vec<f64>,
    err_lo: Vec<f64>,
    err_hi: Vec<f64>,
    draw_zero_bars: bool,
    color: Option<Value>,
    marker: Option<Value>,
    marker_size: Option<Value>,
}

/// Compile a `dist1d` [`serde_json::Value`] into a [`FigureSpec`].
pub fn compile_value(v: &Value) -> Result<FigureSpec, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "dist1d spec must be a JSON object".to_string())?;

    let categories: Vec<String> = obj
        .get("categories")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let explicit_edges = parse_opt_f64_vec(obj.get("edges"), "edges")?;
    if let Some(ref e) = explicit_edges {
        if e.len() < 2 {
            return Err("dist1d \"edges\" must contain at least 2 values".into());
        }
        if e.windows(2)
            .any(|w| !w[0].is_finite() || !w[1].is_finite() || w[1] <= w[0])
        {
            return Err("dist1d \"edges\" must be finite and strictly increasing".into());
        }
    }

    // 1. Inspect stack, overlays, signals, and data to infer bin count N and total MC background.
    let mut inferred_n: Option<usize> = None;
    if !categories.is_empty() {
        inferred_n = Some(categories.len());
    } else if let Some(ref e) = explicit_edges {
        inferred_n = Some(e.len() - 1);
    }

    let mut stack_totals: Option<Vec<f64>> = None;
    let mut stack_unc_lo: Option<Vec<f64>> = None;
    let mut stack_unc_hi: Option<Vec<f64>> = None;
    let mut top_layers: Vec<Value> = Vec::new();

    // Stack layer (`hist_stack`)
    if let Some(stack_arr) = obj.get("stack").and_then(Value::as_array) {
        if !stack_arr.is_empty() {
            let mut series_out = Vec::with_capacity(stack_arr.len());
            let mut totals: Option<Vec<f64>> = None;
            for (si, sv) in stack_arr.iter().enumerate() {
                let s_obj = sv
                    .as_object()
                    .ok_or_else(|| format!("stack[{si}] must be a JSON object"))?;
                let vals = parse_f64_vec(
                    s_obj
                        .get("values")
                        .ok_or_else(|| format!("stack[{si}] missing \"values\""))?,
                    &format!("stack[{si}].values"),
                )?;
                if let Some(n) = inferred_n {
                    if vals.len() != n {
                        return Err(format!(
                            "stack[{si}].values length ({}) != expected {n} bins",
                            vals.len()
                        ));
                    }
                } else {
                    inferred_n = Some(vals.len());
                }
                let tot = totals.get_or_insert_with(|| vec![0.0; vals.len()]);
                for (dst, &val) in tot.iter_mut().zip(&vals) {
                    if val.is_finite() && val > 0.0 {
                        *dst += val;
                    }
                }
                let mut item = Map::new();
                item.insert("values".into(), f64_slice_to_json(&vals));
                copy_if_present(
                    &mut item,
                    s_obj,
                    &[
                        "label",
                        "color",
                        "alpha",
                        "line_color",
                        "line_width",
                        "hatch",
                    ],
                );
                series_out.push(Value::Object(item));
            }
            let nb = totals.as_ref().map_or(0, Vec::len);
            let mut stack_layer = Map::new();
            stack_layer.insert("kind".into(), json!("hist_stack"));
            stack_layer.insert("zorder".into(), json!(4.0));
            if let Some(ref e) = explicit_edges {
                stack_layer.insert("edges".into(), f64_slice_to_json(e));
            }
            stack_layer.insert("series".into(), Value::Array(series_out));

            if let Some(uv) = obj.get("stack_uncertainty").filter(|u| !u.is_null()) {
                let u_obj = uv
                    .as_object()
                    .ok_or_else(|| "stack_uncertainty must be a JSON object".to_string())?;
                if let Some((elo, ehi)) = resolve_sym_or_asym(
                    uv,
                    nb,
                    "errors",
                    "errors_lo",
                    "errors_hi",
                    "stack_uncertainty",
                )? {
                    stack_unc_lo = Some(elo.clone());
                    stack_unc_hi = Some(ehi.clone());
                    let mut unc = Map::new();
                    unc.insert("errors_lo".into(), f64_slice_to_json(&elo));
                    unc.insert("errors_hi".into(), f64_slice_to_json(&ehi));
                    copy_if_present(
                        &mut unc,
                        u_obj,
                        &["label", "color", "hatch", "fill", "alpha"],
                    );
                    stack_layer.insert("uncertainty".into(), Value::Object(unc));
                }
            }
            stack_totals = totals;
            top_layers.push(Value::Object(stack_layer));
        }
    }

    // Overlays & Signals (unstacked `hist` layers)
    let mut first_overlay_model: Option<(Vec<f64>, Option<super::ErrorPair>)> = None;
    for (key, is_signal) in [("overlays", false), ("signals", true)] {
        if let Some(arr) = obj.get(key).and_then(Value::as_array) {
            for (oi, ov) in arr.iter().enumerate() {
                let o_obj = ov
                    .as_object()
                    .ok_or_else(|| format!("{key}[{oi}] must be a JSON object"))?;
                let vals = parse_f64_vec(
                    o_obj
                        .get("values")
                        .ok_or_else(|| format!("{key}[{oi}] missing \"values\""))?,
                    &format!("{key}[{oi}].values"),
                )?;
                let item_edges =
                    parse_opt_f64_vec(o_obj.get("edges"), &format!("{key}[{oi}].edges"))?;
                if item_edges.is_none() {
                    if let Some(n) = inferred_n {
                        if vals.len() != n {
                            return Err(format!(
                                "{key}[{oi}].values length ({}) != expected {n} bins",
                                vals.len()
                            ));
                        }
                    } else {
                        inferred_n = Some(vals.len());
                    }
                }
                let errs = resolve_sym_or_asym(
                    ov,
                    vals.len(),
                    "errors",
                    "errors_lo",
                    "errors_hi",
                    &format!("{key}[{oi}]"),
                )?;
                if !is_signal && first_overlay_model.is_none() {
                    first_overlay_model = Some((vals.clone(), errs.clone()));
                }

                let mut layer = Map::new();
                layer.insert("kind".into(), json!("hist"));
                layer.insert("zorder".into(), json!(if is_signal { 6.0 } else { 5.2 }));
                if let Some(ref ie) = item_edges {
                    layer.insert("edges".into(), f64_slice_to_json(ie));
                } else if let Some(ref e) = explicit_edges {
                    layer.insert("edges".into(), f64_slice_to_json(e));
                }
                layer.insert("values".into(), f64_slice_to_json(&vals));
                if let Some((ref elo, ref ehi)) = errs {
                    layer.insert("errors_lo".into(), f64_slice_to_json(elo));
                    layer.insert("errors_hi".into(), f64_slice_to_json(ehi));
                }
                copy_if_present(
                    &mut layer,
                    o_obj,
                    &[
                        "label",
                        "draw",
                        "color",
                        "style",
                        "width",
                        "alpha",
                        "hatch",
                        "error_style",
                        "error_color",
                        "error_hatch",
                        "zorder",
                    ],
                );
                if is_signal {
                    layer.entry("style").or_insert_with(|| json!("dashed"));
                    layer.entry("width").or_insert_with(|| json!(2.4));
                } else {
                    layer.entry("width").or_insert_with(|| json!(2.0));
                }
                top_layers.push(Value::Object(layer));
            }
        }
    }

    // Data layer (`data`)
    let mut extracted_data: Option<ExtractedData> = None;
    if let Some(dv) = obj.get("data").filter(|d| !d.is_null()) {
        let (vals, d_obj_opt) = if dv.is_array() {
            (parse_f64_vec(dv, "data")?, None)
        } else if let Some(d_obj) = dv.as_object() {
            let vals = parse_f64_vec(
                d_obj
                    .get("values")
                    .ok_or_else(|| "data missing \"values\"".to_string())?,
                "data.values",
            )?;
            (vals, Some(d_obj))
        } else {
            return Err("dist1d \"data\" must be an object or array of numbers".into());
        };
        let n = vals.len();
        if let Some(exp_n) = inferred_n {
            if n != exp_n
                && d_obj_opt
                    .and_then(|o| o.get("edges").or_else(|| o.get("x")))
                    .is_none()
            {
                return Err(format!("data.values length ({n}) != expected {exp_n} bins"));
            }
        } else {
            inferred_n = Some(n);
        }

        let explicit_errs = if d_obj_opt.is_some() {
            resolve_sym_or_asym(dv, n, "errors", "errors_lo", "errors_hi", "data")?
        } else {
            None
        };
        let mode_str = d_obj_opt
            .and_then(|o| o.get("error_mode"))
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase());
        let (err_lo, err_hi) = match mode_str.as_deref() {
            Some("none" | "off") => (vec![0.0; n], vec![0.0; n]),
            Some("sqrt" | "symmetric") => {
                let e: Vec<f64> = vals
                    .iter()
                    .map(|&v| {
                        if v.is_finite() && v > 0.0 {
                            v.sqrt()
                        } else {
                            0.0
                        }
                    })
                    .collect();
                (e.clone(), e)
            }
            Some("explicit") => explicit_errs
                .clone()
                .unwrap_or_else(|| (vec![0.0; n], vec![0.0; n])),
            Some("garwood" | "poisson") => vals.iter().map(|&v| garwood(v)).unzip(),
            _ => {
                if let Some(pair) = explicit_errs.clone() {
                    pair
                } else {
                    vals.iter().map(|&v| garwood(v)).unzip()
                }
            }
        };

        let draw_zero_bars = d_obj_opt
            .and_then(|o| o.get("draw_zero_bars"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut layer = Map::new();
        layer.insert("kind".into(), json!("data"));
        layer.insert("zorder".into(), json!(10.0));
        layer.insert("values".into(), f64_slice_to_json(&vals));
        layer.insert("label".into(), json!("Data"));
        layer.insert("draw_zero_bars".into(), json!(draw_zero_bars));
        if let Some(d_obj) = d_obj_opt {
            if let Some(de) = d_obj.get("edges").filter(|x| !x.is_null()) {
                layer.insert("edges".into(), de.clone());
            } else if d_obj.get("x").is_none() {
                if let Some(ref e) = explicit_edges {
                    layer.insert("edges".into(), f64_slice_to_json(e));
                }
            }
            if let Some((ref elo, ref ehi)) = explicit_errs {
                layer.insert("errors_lo".into(), f64_slice_to_json(elo));
                layer.insert("errors_hi".into(), f64_slice_to_json(ehi));
            }
            copy_if_present(
                &mut layer,
                d_obj,
                &[
                    "x",
                    "x_err",
                    "syst_lo",
                    "syst_hi",
                    "error_mode",
                    "label",
                    "color",
                    "marker",
                    "marker_size",
                    "marker_edge",
                    "clip_markers",
                    "offscale_arrows",
                    "zorder",
                ],
            );
        } else if let Some(ref e) = explicit_edges {
            layer.insert("edges".into(), f64_slice_to_json(e));
        }

        extracted_data = Some(ExtractedData {
            values: vals,
            err_lo,
            err_hi,
            draw_zero_bars,
            color: d_obj_opt.and_then(|o| o.get("color").cloned()),
            marker: d_obj_opt.and_then(|o| o.get("marker").cloned()),
            marker_size: d_obj_opt.and_then(|o| o.get("marker_size").cloned()),
        });
        top_layers.push(Value::Object(layer));
    }

    let n_bins = inferred_n.unwrap_or(0);
    if top_layers.is_empty() {
        return Err(
            "dist1d requires at least one of \"stack\", \"overlays\", \"signals\", or \"data\""
                .into(),
        );
    }

    // Resolve effective X domain `(xmin, xmax, log_x)` for cut arrows and shared axes.
    let log_x = obj.get("log_x").and_then(Value::as_bool).unwrap_or(false);
    let log_y = obj.get("log_y").and_then(Value::as_bool).unwrap_or(false);
    let x_range = parse_range(obj.get("x_range"));
    let (eff_xmin, eff_xmax) = if let Some(r) = x_range {
        r
    } else if let Some(ref e) = explicit_edges {
        (e[0], *e.last().unwrap())
    } else if !categories.is_empty() {
        (0.0, categories.len() as f64)
    } else {
        (0.0, n_bins.max(1) as f64)
    };

    // Cut arrows: vertical cut line at `x` + crisp horizontal arrow at `y_frac` (axes coords).
    if let Some(ca_arr) = obj.get("cut_arrows").and_then(Value::as_array) {
        for (ci, cv) in ca_arr.iter().enumerate() {
            let ca = cv
                .as_object()
                .ok_or_else(|| format!("cut_arrows[{ci}] must be a JSON object"))?;
            let x = ca
                .get("x")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("cut_arrows[{ci}] missing numeric \"x\""))?;
            let dir = ca
                .get("direction")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_else(|| "right".into());
            let y_frac = ca
                .get("y_frac")
                .and_then(Value::as_f64)
                .unwrap_or(0.75)
                .clamp(0.08, 0.94);
            let len_frac = ca
                .get("length_frac")
                .and_then(Value::as_f64)
                .unwrap_or(0.085)
                .clamp(0.03, 0.25);
            let color = ca.get("color").and_then(Value::as_str).unwrap_or("#BD1F01");
            let width = ca.get("width").and_then(Value::as_f64).unwrap_or(2.0);
            let style = ca.get("style").and_then(Value::as_str).unwrap_or("dashed");
            let label = ca.get("label").and_then(Value::as_str).unwrap_or("");

            // Vertical line at the cut location
            top_layers.push(json!({
                "kind": "vline",
                "x": x,
                "color": color,
                "style": style,
                "width": width,
                "zorder": 11.0
            }));

            // Horizontal directional arrow in axes coordinates
            let fx = if log_x && eff_xmin > 0.0 && eff_xmax > eff_xmin && x > 0.0 {
                (x.log10() - eff_xmin.log10()) / (eff_xmax.log10() - eff_xmin.log10())
            } else if (eff_xmax - eff_xmin).abs() > 1e-12 {
                (x - eff_xmin) / (eff_xmax - eff_xmin)
            } else {
                0.5
            };
            if (0.0..=1.0).contains(&fx) {
                let fx2 = if dir == "left" {
                    (fx - len_frac).clamp(0.01, 0.99)
                } else {
                    (fx + len_frac).clamp(0.01, 0.99)
                };
                if (fx2 - fx).abs() > 1e-4 {
                    let mut arrow = json!({
                        "kind": "arrow",
                        "x1": fx,
                        "y1": y_frac,
                        "x2": fx2,
                        "y2": y_frac,
                        "coords": "axes",
                        "color": color,
                        "width": width,
                        "style": "solid",
                        "zorder": 11.5
                    });
                    if !label.is_empty() {
                        let m = arrow.as_object_mut().unwrap();
                        m.insert("text".into(), json!(label));
                        m.insert("text_pos".into(), json!("mid"));
                    }
                    top_layers.push(arrow);
                }
            }
        }
    }

    // Reference lines, spans, arrows, annotations (collecting any `span_pads: true` vlines)
    let mut spanned_vlines: Vec<Value> = Vec::new();
    if let Some(arr) = obj.get("vlines").and_then(Value::as_array) {
        for item in arr {
            if item
                .get("span_pads")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                let mut cloned = item.clone();
                if let Some(m) = cloned.as_object_mut() {
                    m.remove("label");
                }
                spanned_vlines.push(cloned);
            }
        }
    }
    push_vlines(&mut top_layers, obj.get("vlines"), 7.0)?;
    push_hlines(&mut top_layers, obj.get("hlines"), 7.0)?;
    push_vspans(&mut top_layers, obj.get("vspans"), 2.0)?;
    push_hspans(&mut top_layers, obj.get("hspans"), 2.0)?;
    push_arrows(&mut top_layers, obj.get("arrows"), 12.0)?;
    push_annotations(&mut top_layers, obj.get("annotations"), 14.0)?;

    // 2. Collect bottom pad specs (`bottom_pads`, `bottom_pad`, `ratio`, `pull`, `significance`).
    let mut bottom_specs: Vec<Value> = Vec::new();
    if let Some(arr) = obj.get("bottom_pads").and_then(Value::as_array) {
        bottom_specs.extend(arr.iter().cloned());
    }
    if let Some(bp) = obj.get("bottom_pad").filter(|x| !x.is_null()) {
        bottom_specs.push(bp.clone());
    }
    for (shortcut_key, default_kind) in [
        ("ratio", "ratio"),
        ("pull", "pull"),
        ("significance", "significance"),
    ] {
        if let Some(sv) = obj.get(shortcut_key) {
            match sv {
                Value::Bool(true) => bottom_specs.push(json!({ "kind": default_kind })),
                Value::Object(m) => {
                    let mut c = m.clone();
                    c.entry("kind").or_insert_with(|| json!(default_kind));
                    bottom_specs.push(Value::Object(c));
                }
                _ => {}
            }
        }
    }

    // Default model & uncertainty for auto-computed bottom pads: total stack (or first overlay).
    let default_model: Option<Vec<f64>> = stack_totals
        .clone()
        .or_else(|| first_overlay_model.as_ref().map(|(v, _)| v.clone()));
    let default_model_unc: Option<(Vec<f64>, Vec<f64>)> = match (&stack_unc_lo, &stack_unc_hi) {
        (Some(lo), Some(hi)) => Some((lo.clone(), hi.clone())),
        _ => first_overlay_model.as_ref().and_then(|(_, e)| e.clone()),
    };

    // 3. Build Scene panels: top panel + 0..N lower pads.
    let mut panels: Vec<Value> = Vec::new();
    let mut heights: Vec<f64> = Vec::new();

    // Top panel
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
    if let Some(r) = x_range {
        top_x.insert("range".into(), json!([r.0, r.1]));
    }
    if log_x {
        top_x.insert("log".into(), json!(true));
    }
    if !categories.is_empty() {
        top_x.insert("categories".into(), json!(categories));
    }
    if bottom_specs.is_empty() {
        attach_x_axis_labels(&mut top_x, obj);
    }
    top_panel.insert("x_axis".into(), Value::Object(top_x));

    let mut top_y = Map::new();
    top_y.insert(
        "title".into(),
        json!(obj
            .get("y_title")
            .and_then(Value::as_str)
            .unwrap_or("Events / bin")),
    );
    if let Some(r) = parse_range(obj.get("y_range")) {
        top_y.insert("range".into(), json!([r.0, r.1]));
    }
    if log_y {
        top_y.insert("log".into(), json!(true));
    }
    top_panel.insert("y_axis".into(), Value::Object(top_y));

    if let Some(grid) = obj.get("grid").filter(|g| !g.is_null()) {
        top_panel.insert("grid".into(), grid.clone());
    }
    if let Some(leg) = build_legend_value(obj) {
        top_panel.insert("legend".into(), leg);
    }
    top_panel.insert("layers".into(), Value::Array(top_layers));
    panels.push(Value::Object(top_panel));
    heights.push(if bottom_specs.len() >= 2 { 3.2 } else { 3.0 });

    // Lower pads (ratio / pull / significance)
    let n_bot = bottom_specs.len();
    for (bi, bv) in bottom_specs.iter().enumerate() {
        let bp = bv
            .as_object()
            .ok_or_else(|| format!("bottom_pads[{bi}] must be a JSON object"))?;
        let kind = bp
            .get("kind")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "ratio".into());
        let is_last = bi + 1 == n_bot;

        let mut pad_layers: Vec<Value> = Vec::new();
        let mut has_labeled_overlay = false;

        // Propagate any `span_pads: true` vlines
        if !spanned_vlines.is_empty() {
            push_vlines(
                &mut pad_layers,
                Some(&Value::Array(spanned_vlines.clone())),
                7.0,
            )?;
        }

        // Resolve numerator (`data`) and denominator (`model`) for auto-computation
        let bp_explicit_vals =
            parse_opt_f64_vec(bp.get("values"), &format!("bottom_pads[{bi}].values"))?;
        let bp_data_vals = parse_opt_f64_vec(bp.get("data"), &format!("bottom_pads[{bi}].data"))?;
        let bp_model_vals =
            parse_opt_f64_vec(bp.get("model"), &format!("bottom_pads[{bi}].model"))?;

        let eff_model = bp_model_vals.as_deref().or(default_model.as_deref());
        let bp_model_unc = if let Some(m) = eff_model {
            resolve_sym_or_asym(
                bv,
                m.len(),
                "model_errors",
                "model_errors_lo",
                "model_errors_hi",
                &format!("bottom_pads[{bi}]"),
            )?
            .or_else(|| default_model_unc.clone())
        } else {
            default_model_unc.clone()
        };

        let auto_y_range: Option<(f64, f64)>;
        let default_y_title: &str;

        match kind.as_str() {
            "ratio" => {
                default_y_title = "Data / Pred.";
                // Reference line at y = 1.0
                pad_layers.push(json!({
                    "kind": "hline",
                    "y": 1.0,
                    "color": "#555555",
                    "style": "dashed",
                    "width": 1.2,
                    "zorder": 3.0
                }));

                // Model relative uncertainty band around 1.0
                if let (Some(model), Some((ref ulo, ref uhi))) = (eff_model, &bp_model_unc) {
                    let has_any = ulo
                        .iter()
                        .chain(uhi.iter())
                        .any(|&x| x.is_finite() && x > 0.0);
                    if has_any {
                        let rel_lo: Vec<f64> = model
                            .iter()
                            .zip(ulo)
                            .map(|(&m, &e)| {
                                if m > 0.0 && e.is_finite() {
                                    (e / m).max(0.0)
                                } else {
                                    0.0
                                }
                            })
                            .collect();
                        let rel_hi: Vec<f64> = model
                            .iter()
                            .zip(uhi)
                            .map(|(&m, &e)| {
                                if m > 0.0 && e.is_finite() {
                                    (e / m).max(0.0)
                                } else {
                                    0.0
                                }
                            })
                            .collect();
                        let mut unc_layer = Map::new();
                        unc_layer.insert("kind".into(), json!("hist"));
                        unc_layer.insert("zorder".into(), json!(2.5));
                        if let Some(ref e) = explicit_edges {
                            unc_layer.insert("edges".into(), f64_slice_to_json(e));
                        }
                        unc_layer
                            .insert("values".into(), f64_slice_to_json(&vec![1.0; model.len()]));
                        unc_layer.insert("errors_lo".into(), f64_slice_to_json(&rel_lo));
                        unc_layer.insert("errors_hi".into(), f64_slice_to_json(&rel_hi));
                        unc_layer.insert("draw".into(), json!("none"));
                        unc_layer.insert("error_style".into(), json!("hatch"));
                        unc_layer.insert("error_color".into(), json!("#444444"));
                        unc_layer.insert("error_hatch".into(), json!("///"));
                        pad_layers.push(Value::Object(unc_layer));
                    }
                }

                // Data / Model points
                let offscale = bp
                    .get("offscale_arrows")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if let Some(ref vals) = bp_explicit_vals {
                    let errs = resolve_sym_or_asym(
                        bv,
                        vals.len(),
                        "errors",
                        "errors_lo",
                        "errors_hi",
                        &format!("bottom_pads[{bi}]"),
                    )?;
                    let mut dl = Map::new();
                    dl.insert("kind".into(), json!("data"));
                    dl.insert("zorder".into(), json!(10.0));
                    if let Some(ref e) = explicit_edges {
                        dl.insert("edges".into(), f64_slice_to_json(e));
                    }
                    dl.insert("values".into(), f64_slice_to_json(vals));
                    if let Some((elo, ehi)) = errs {
                        dl.insert("errors_lo".into(), f64_slice_to_json(&elo));
                        dl.insert("errors_hi".into(), f64_slice_to_json(&ehi));
                        dl.insert("error_mode".into(), json!("explicit"));
                    } else {
                        dl.insert("error_mode".into(), json!("none"));
                    }
                    dl.insert("offscale_arrows".into(), json!(offscale));
                    pad_layers.push(Value::Object(dl));
                } else if let Some(model) = eff_model {
                    let (dvals, dlo, dhi, dzero, dcol, dmrk, dmsz) = if let Some(ref dv) =
                        bp_data_vals
                    {
                        let (lo, hi): (Vec<f64>, Vec<f64>) = dv.iter().map(|&x| garwood(x)).unzip();
                        (dv.as_slice(), lo, hi, true, None, None, None)
                    } else if let Some(ref ed) = extracted_data {
                        (
                            ed.values.as_slice(),
                            ed.err_lo.clone(),
                            ed.err_hi.clone(),
                            ed.draw_zero_bars,
                            ed.color.clone(),
                            ed.marker.clone(),
                            ed.marker_size.clone(),
                        )
                    } else {
                        (&[][..], Vec::new(), Vec::new(), true, None, None, None)
                    };
                    if !dvals.is_empty() && dvals.len() == model.len() {
                        let mut r_vals = Vec::with_capacity(model.len());
                        let mut r_lo = Vec::with_capacity(model.len());
                        let mut r_hi = Vec::with_capacity(model.len());
                        for i in 0..model.len() {
                            let m = model[i];
                            let d = dvals[i];
                            if m > 0.0 && m.is_finite() && d.is_finite() {
                                r_vals.push(d / m);
                                r_lo.push(dlo[i].max(0.0) / m);
                                r_hi.push(dhi[i].max(0.0) / m);
                            } else {
                                r_vals.push(f64::NAN);
                                r_lo.push(0.0);
                                r_hi.push(0.0);
                            }
                        }
                        let mut dl = Map::new();
                        dl.insert("kind".into(), json!("data"));
                        dl.insert("zorder".into(), json!(10.0));
                        if let Some(ref e) = explicit_edges {
                            dl.insert("edges".into(), f64_slice_to_json(e));
                        }
                        dl.insert("values".into(), f64_slice_to_json(&r_vals));
                        dl.insert("errors_lo".into(), f64_slice_to_json(&r_lo));
                        dl.insert("errors_hi".into(), f64_slice_to_json(&r_hi));
                        dl.insert("error_mode".into(), json!("explicit"));
                        dl.insert("draw_zero_bars".into(), json!(dzero));
                        dl.insert("offscale_arrows".into(), json!(offscale));
                        if let Some(c) = dcol {
                            dl.insert("color".into(), c);
                        }
                        if let Some(m) = dmrk {
                            dl.insert("marker".into(), m);
                        }
                        if let Some(ms) = dmsz {
                            dl.insert("marker_size".into(), ms);
                        }
                        pad_layers.push(Value::Object(dl));
                    }
                }
                auto_y_range = Some((0.0, 2.0));
            }
            "pull" | "significance" => {
                let is_sig = kind == "significance";
                default_y_title = if is_sig { "Significance" } else { "Pull" };

                // Zero baseline + +/-2 sigma guides
                pad_layers.push(json!({
                    "kind": "hline",
                    "y": 0.0,
                    "color": "#444444",
                    "style": "solid",
                    "width": 1.0,
                    "zorder": 3.0
                }));
                for &guide in &[-2.0, 2.0] {
                    pad_layers.push(json!({
                        "kind": "hline",
                        "y": guide,
                        "color": "#BBBBBB",
                        "style": "dotted",
                        "width": 1.0,
                        "zorder": 2.8
                    }));
                }

                let vals: Vec<f64> = if let Some(v) = bp_explicit_vals {
                    v
                } else if let Some(model) = eff_model {
                    let (dvals, dlo, dhi) = if let Some(ref dv) = bp_data_vals {
                        let (lo, hi): (Vec<f64>, Vec<f64>) = dv.iter().map(|&x| garwood(x)).unzip();
                        (dv.as_slice(), lo, hi)
                    } else if let Some(ref ed) = extracted_data {
                        (ed.values.as_slice(), ed.err_lo.clone(), ed.err_hi.clone())
                    } else {
                        (&[][..], Vec::new(), Vec::new())
                    };
                    if dvals.len() == model.len() {
                        (0..model.len())
                            .map(|i| {
                                let n_obs = dvals[i];
                                let b = model[i];
                                if !(n_obs.is_finite() && b.is_finite() && b > 0.0) {
                                    return 0.0;
                                }
                                let (sb_lo, sb_hi) =
                                    bp_model_unc.as_ref().map_or((0.0, 0.0), |(lo, hi)| {
                                        (lo[i].max(0.0), hi[i].max(0.0))
                                    });
                                let sb = if n_obs >= b { sb_hi } else { sb_lo };
                                if is_sig {
                                    cousins_highland_significance(n_obs, b, sb)
                                } else {
                                    let sd = if n_obs >= b {
                                        dlo[i].max(0.0)
                                    } else {
                                        dhi[i].max(0.0)
                                    };
                                    let denom = sd.hypot(sb);
                                    if denom > 0.0 {
                                        (n_obs - b) / denom
                                    } else {
                                        0.0
                                    }
                                }
                            })
                            .collect()
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };

                if !vals.is_empty() {
                    let max_abs = vals
                        .iter()
                        .copied()
                        .filter(|x| x.is_finite())
                        .map(f64::abs)
                        .fold(0.0f64, f64::max);
                    let lim = if max_abs <= 2.7 {
                        3.0
                    } else {
                        (max_abs + 0.5).ceil().min(8.0)
                    };
                    auto_y_range = Some((-lim, lim));

                    let mut bars = Map::new();
                    bars.insert("kind".into(), json!("bars"));
                    bars.insert("zorder".into(), json!(5.0));
                    if let Some(ref e) = explicit_edges {
                        bars.insert("edges".into(), f64_slice_to_json(e));
                    }
                    bars.insert("values".into(), f64_slice_to_json(&vals));
                    bars.insert("baseline".into(), json!(0.0));
                    bars.insert(
                        "width_frac".into(),
                        bp.get("width_frac").cloned().unwrap_or_else(|| json!(0.74)),
                    );
                    bars.insert(
                        "pos_color".into(),
                        bp.get("pos_color")
                            .cloned()
                            .unwrap_or_else(|| json!("#D62728")),
                    );
                    bars.insert(
                        "neg_color".into(),
                        bp.get("neg_color")
                            .cloned()
                            .unwrap_or_else(|| json!("#1F77B4")),
                    );
                    bars.insert(
                        "alpha".into(),
                        bp.get("alpha").cloned().unwrap_or_else(|| json!(0.85)),
                    );
                    copy_if_present(&mut bars, bp, &["color", "edge_color", "hatch"]);
                    pad_layers.push(Value::Object(bars));
                } else {
                    auto_y_range = Some((-3.0, 3.0));
                }
            }
            other => {
                return Err(format!(
                    "bottom_pads[{bi}]: unknown kind '{other}' (use ratio, pull, or significance)"
                ));
            }
        }

        // Optional extra overlays / pre-fit curves in the lower pad
        if let Some(pf) = bp.get("prefit").and_then(Value::as_object) {
            let mut vals = parse_f64_vec(
                pf.get("values")
                    .ok_or_else(|| format!("bottom_pads[{bi}].prefit missing \"values\""))?,
                &format!("bottom_pads[{bi}].prefit.values"),
            )?;
            if pf
                .get("divide_by_model")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                if let Some(model) = eff_model {
                    for (v, &m) in vals.iter_mut().zip(model) {
                        *v = if m > 0.0 && m.is_finite() {
                            *v / m
                        } else {
                            f64::NAN
                        };
                    }
                }
            }
            let mut layer = Map::new();
            layer.insert("kind".into(), json!("hist"));
            layer.insert("zorder".into(), json!(8.5));
            if let Some(ref e) = explicit_edges {
                layer.insert("edges".into(), f64_slice_to_json(e));
            }
            layer.insert("values".into(), f64_slice_to_json(&vals));
            layer.insert(
                "label".into(),
                pf.get("label").cloned().unwrap_or_else(|| json!("Pre-fit")),
            );
            layer.insert(
                "color".into(),
                pf.get("color").cloned().unwrap_or_else(|| json!("#3F90DA")),
            );
            layer.insert(
                "style".into(),
                pf.get("style").cloned().unwrap_or_else(|| json!("dashed")),
            );
            layer.insert(
                "width".into(),
                pf.get("width").cloned().unwrap_or_else(|| json!(1.9)),
            );
            copy_if_present(&mut layer, pf, &["draw", "alpha"]);
            if layer
                .get("label")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                has_labeled_overlay = true;
            }
            pad_layers.push(Value::Object(layer));
        }

        for list_key in ["overlays", "hists"] {
            if let Some(arr) = bp.get(list_key).and_then(Value::as_array) {
                for (oi, ov) in arr.iter().enumerate() {
                    let o_obj = ov.as_object().ok_or_else(|| {
                        format!("bottom_pads[{bi}].{list_key}[{oi}] must be an object")
                    })?;
                    let mut vals = parse_f64_vec(
                        o_obj.get("values").ok_or_else(|| {
                            format!("bottom_pads[{bi}].{list_key}[{oi}] missing \"values\"")
                        })?,
                        &format!("bottom_pads[{bi}].{list_key}[{oi}].values"),
                    )?;
                    if o_obj
                        .get("divide_by_model")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        if let Some(model) = eff_model {
                            for (v, &m) in vals.iter_mut().zip(model) {
                                *v = if m > 0.0 && m.is_finite() {
                                    *v / m
                                } else {
                                    f64::NAN
                                };
                            }
                        }
                    }
                    let mut layer = Map::new();
                    layer.insert("kind".into(), json!("hist"));
                    layer.insert("zorder".into(), json!(8.5));
                    if let Some(ie) = o_obj.get("edges").filter(|x| !x.is_null()) {
                        layer.insert("edges".into(), ie.clone());
                    } else if let Some(ref e) = explicit_edges {
                        layer.insert("edges".into(), f64_slice_to_json(e));
                    }
                    layer.insert("values".into(), f64_slice_to_json(&vals));
                    copy_if_present(
                        &mut layer,
                        o_obj,
                        &[
                            "label",
                            "draw",
                            "color",
                            "style",
                            "width",
                            "alpha",
                            "hatch",
                            "errors",
                            "errors_lo",
                            "errors_hi",
                            "error_style",
                            "error_color",
                            "error_hatch",
                            "zorder",
                        ],
                    );
                    layer.entry("style").or_insert_with(|| json!("dashed"));
                    layer.entry("width").or_insert_with(|| json!(1.8));
                    if layer
                        .get("label")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.is_empty())
                    {
                        has_labeled_overlay = true;
                    }
                    pad_layers.push(Value::Object(layer));
                }
            }
        }

        if let Some(arr) = bp.get("curves").and_then(Value::as_array) {
            for (ci, cv) in arr.iter().enumerate() {
                let c_obj = cv
                    .as_object()
                    .ok_or_else(|| format!("bottom_pads[{bi}].curves[{ci}] must be an object"))?;
                let mut layer = c_obj.clone();
                layer.insert("kind".into(), json!("curve"));
                layer.entry("zorder").or_insert_with(|| json!(8.8));
                if layer
                    .get("label")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
                {
                    has_labeled_overlay = true;
                }
                pad_layers.push(Value::Object(layer));
            }
        }

        push_vlines(&mut pad_layers, bp.get("vlines"), 7.0)?;
        push_hlines(&mut pad_layers, bp.get("hlines"), 7.0)?;
        push_annotations(&mut pad_layers, bp.get("annotations"), 14.0)?;

        let mut pad_panel = Map::new();
        pad_panel.insert("id".into(), json!(format!("{kind}_{bi}")));
        let mut pad_x = Map::new();
        if let Some(r) = x_range {
            pad_x.insert("range".into(), json!([r.0, r.1]));
        }
        if log_x {
            pad_x.insert("log".into(), json!(true));
        }
        if !categories.is_empty() {
            pad_x.insert("categories".into(), json!(categories));
        }
        if is_last {
            attach_x_axis_labels(&mut pad_x, obj);
        }
        pad_panel.insert("x_axis".into(), Value::Object(pad_x));

        let mut pad_y = Map::new();
        pad_y.insert(
            "title".into(),
            json!(bp
                .get("y_title")
                .and_then(Value::as_str)
                .unwrap_or(default_y_title)),
        );
        if let Some(r) = parse_range(bp.get("y_range")).or(auto_y_range) {
            pad_y.insert("range".into(), json!([r.0, r.1]));
        }
        pad_panel.insert("y_axis".into(), Value::Object(pad_y));

        if let Some(grid) = bp
            .get("grid")
            .or_else(|| obj.get("grid"))
            .filter(|g| !g.is_null())
        {
            pad_panel.insert("grid".into(), grid.clone());
        } else {
            pad_panel.insert("grid".into(), json!({ "x": false, "y": true }));
        }

        if let Some(leg) = bp.get("legend").filter(|l| !l.is_null()) {
            pad_panel.insert("legend".into(), leg.clone());
        } else if has_labeled_overlay {
            pad_panel.insert(
                "legend".into(),
                json!({ "pos": "top-right", "ncol": 2, "size": 0.024 }),
            );
        } else {
            pad_panel.insert("legend".into(), json!({ "pos": "none" }));
        }
        pad_panel.insert("layers".into(), Value::Array(pad_layers));

        panels.push(Value::Object(pad_panel));
        heights.push(
            bp.get("height")
                .and_then(Value::as_f64)
                .filter(|&h| h > 0.0)
                .unwrap_or(1.0),
        );
    }

    // 4. Assemble root FigureSpec JSON and parse strictly via `FigureSpec::from_value`.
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

fn attach_x_axis_labels(x_axis: &mut Map<String, Value>, src: &Map<String, Value>) {
    if let Some(xt) = src.get("x_title").and_then(Value::as_str) {
        x_axis.insert("title".into(), json!(xt));
    }
    if let Some(ang) = src.get("x_label_angle") {
        x_axis.insert("label_angle".into(), ang.clone());
    }
    if let Some(sz) = src.get("x_label_size") {
        x_axis.insert("label_size".into(), sz.clone());
    }
    if let Some(br) = src.get("brackets").filter(|b| !b.is_null()) {
        x_axis.insert("brackets".into(), br.clone());
    }
}
