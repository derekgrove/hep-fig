//! Semantic archetype 5: **`summary1d`** — 1D Categorical Parameter & Fit Diagnostics
//! (Forest Plots, Pulls, Impacts, Significance, Multi-Series Comparisons).
//!
//! Compiles directly into [`crate::scene::FigureSpec`] and renders exclusively via
//! [`crate::scene::draw`] with zero duplicated drawing code. Supports arbitrary numbers of
//! series (no 4-series cap) and unbounded numeric ranges (no `[0, 5]` cap).

use serde_json::{json, Map, Value};

use crate::render::Canvas;
use crate::scene::{draw, FigureSpec};

use super::{
    build_legend_value, copy_figure_meta, copy_if_present, f64_slice_to_json, parse_f64_vec,
    parse_range, parse_root_object, push_annotations, push_hlines, push_vlines,
    resolve_sym_or_asym,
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

/// Parsed `summary1d` specification holding its compiled [`FigureSpec`].
#[derive(Debug, Clone)]
pub struct Summary1dSpec {
    pub figure: FigureSpec,
}

impl Summary1dSpec {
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

/// Compile a `summary1d` JSON string into a [`FigureSpec`].
pub fn compile_json(text: &str) -> Result<FigureSpec, String> {
    let v = parse_root_object(text, "summary1d")?;
    compile_value(&v)
}

/// Render a `summary1d` JSON string via [`crate::scene::draw`].
pub fn draw_json(text: &str) -> Result<Canvas, String> {
    let spec = compile_json(text)?;
    draw(&spec)
}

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

/// Compile a `summary1d` [`serde_json::Value`] into a [`FigureSpec`].
pub fn compile_value(v: &Value) -> Result<FigureSpec, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "summary1d spec must be a JSON object".to_string())?;

    let orient = obj
        .get("orientation")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "horizontal".into());
    let horizontal = !matches!(orient.as_str(), "vertical" | "vert" | "v");

    let labels: Vec<String> = obj
        .get("labels")
        .or_else(|| obj.get("categories"))
        .and_then(Value::as_array)
        .ok_or_else(|| "summary1d missing string array \"labels\"".to_string())?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| format!("summary1d labels[{i}] must be a string"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if labels.is_empty() {
        return Err("summary1d \"labels\" cannot be empty".into());
    }
    let n = labels.len();

    let mut layers: Vec<Value> = Vec::new();

    // 1. Optional reference band (`VSpan` when horizontal, `HSpan` when vertical)
    if let Some(rb) = obj.get("ref_band").filter(|x| !x.is_null()) {
        compile_ref_band(rb, horizontal, &mut layers)?;
    }

    // 2. Optional reference line (`VLine` when horizontal, `HLine` when vertical)
    if let Some(rl) = obj.get("ref_line").filter(|x| !x.is_null()) {
        compile_ref_line(rl, horizontal, &mut layers)?;
    }

    // 3. Optional signed horizontal / vertical bars (`bars` object OR array of bar objects)
    if let Some(bv) = obj.get("bars").filter(|x| !x.is_null()) {
        let bar_items: Vec<&Value> = if let Some(arr) = bv.as_array() {
            arr.iter().collect()
        } else if bv.is_object() {
            vec![bv]
        } else {
            return Err("summary1d \"bars\" must be an object or array of objects".into());
        };
        for (bi, item) in bar_items.iter().enumerate() {
            let b_obj = item
                .as_object()
                .ok_or_else(|| format!("summary1d bars[{bi}] must be a JSON object"))?;
            let mut vals = parse_f64_vec(
                b_obj
                    .get("values")
                    .ok_or_else(|| format!("bars[{bi}] missing \"values\""))?,
                &format!("bars[{bi}].values"),
            )?;
            if vals.len() != n {
                return Err(format!(
                    "bars[{bi}].values length ({}) != labels length ({n})",
                    vals.len()
                ));
            }
            // In horizontal mode, categories are reversed so labels[0] sits at the TOP row!
            if horizontal {
                vals.reverse();
            }
            let mut bar_layer = Map::new();
            bar_layer.insert("kind".into(), json!("bars"));
            bar_layer.insert(
                "zorder".into(),
                b_obj.get("zorder").cloned().unwrap_or_else(|| json!(4.5)),
            );
            bar_layer.insert("horizontal".into(), json!(horizontal));
            bar_layer.insert("values".into(), f64_slice_to_json(&vals));
            bar_layer.insert(
                "baseline".into(),
                b_obj.get("baseline").cloned().unwrap_or_else(|| json!(0.0)),
            );
            bar_layer.insert(
                "width_frac".into(),
                b_obj
                    .get("width_frac")
                    .cloned()
                    .unwrap_or_else(|| json!(0.55)),
            );
            bar_layer.insert(
                "alpha".into(),
                b_obj.get("alpha").cloned().unwrap_or_else(|| json!(0.78)),
            );
            copy_if_present(
                &mut bar_layer,
                b_obj,
                &[
                    "label",
                    "color",
                    "pos_color",
                    "neg_color",
                    "hatch",
                    "edge_color",
                ],
            );
            layers.push(Value::Object(bar_layer));
        }
    }

    // 4. Multi-series points / error rows (NO series cap, automatic non-overlapping dodge!)
    if let Some(series_arr) = obj.get("series").and_then(Value::as_array) {
        let m = series_arr.len();
        let dodge_step = if m > 1 {
            (0.52 / (m - 1) as f64).min(0.20)
        } else {
            0.0
        };

        for (si, sv) in series_arr.iter().enumerate() {
            let s_obj = sv
                .as_object()
                .ok_or_else(|| format!("summary1d series[{si}] must be a JSON object"))?;
            let vals = parse_f64_vec(
                s_obj
                    .get("values")
                    .ok_or_else(|| format!("series[{si}] missing \"values\""))?,
                &format!("series[{si}].values"),
            )?;
            if vals.len() != n {
                return Err(format!(
                    "series[{si}].values length ({}) != labels length ({n})",
                    vals.len()
                ));
            }
            let ctx = format!("series[{si}]");
            let stat_pair = resolve_sym_or_asym(sv, n, "stat", "stat_lo", "stat_hi", &ctx)?;
            let syst_pair = resolve_sym_or_asym(sv, n, "syst", "syst_lo", "syst_hi", &ctx)?;
            let err_pair = resolve_sym_or_asym(sv, n, "errors", "errors_lo", "errors_hi", &ctx)?;
            let mut tot_pair = resolve_sym_or_asym(sv, n, "tot", "tot_lo", "tot_hi", &ctx)?;

            // Derive total error in quadrature when stat + syst are provided without explicit tot.
            if tot_pair.is_none() {
                if let (Some((ref sl, ref sh)), Some((ref yl, ref yh))) = (&stat_pair, &syst_pair) {
                    let tl: Vec<f64> = sl.iter().zip(yl).map(|(a, b)| a.hypot(*b)).collect();
                    let th: Vec<f64> = sh.iter().zip(yh).map(|(a, b)| a.hypot(*b)).collect();
                    tot_pair = Some((tl, th));
                } else if err_pair.is_some() {
                    tot_pair = err_pair.clone();
                } else if stat_pair.is_none() {
                    tot_pair = syst_pair.clone();
                }
            }

            let color = s_obj
                .get("color")
                .cloned()
                .unwrap_or_else(|| json!(format!("C{si}")));
            let marker = s_obj
                .get("marker")
                .cloned()
                .unwrap_or_else(|| json!(SUMMARY_MARKERS[si % SUMMARY_MARKERS.len()]));
            let marker_size = s_obj
                .get("marker_size")
                .cloned()
                .unwrap_or_else(|| json!(1.15));

            if horizontal {
                // Reverse row index so labels[0] sits at top row `n - 0.5`; apply clean vertical dodge.
                let dodge = ((m.saturating_sub(1)) as f64 * 0.5 - si as f64) * dodge_step;
                let y_positions: Vec<f64> =
                    (0..n).map(|k| (n - 1 - k) as f64 + 0.5 + dodge).collect();

                let mut er = Map::new();
                er.insert("kind".into(), json!("error_rows"));
                er.insert(
                    "zorder".into(),
                    s_obj
                        .get("zorder")
                        .cloned()
                        .unwrap_or_else(|| json!(9.0 + 0.01 * si as f64)),
                );
                er.insert("y_positions".into(), f64_slice_to_json(&y_positions));
                er.insert("values".into(), f64_slice_to_json(&vals));
                if let Some((ref sl, ref sh)) = stat_pair {
                    er.insert("stat_lo".into(), f64_slice_to_json(sl));
                    er.insert("stat_hi".into(), f64_slice_to_json(sh));
                }
                if let Some((ref tl, ref th)) = tot_pair {
                    er.insert("tot_lo".into(), f64_slice_to_json(tl));
                    er.insert("tot_hi".into(), f64_slice_to_json(th));
                }
                er.insert("color".into(), color);
                er.insert("marker".into(), marker);
                er.insert("marker_size".into(), marker_size);
                copy_if_present(&mut er, s_obj, &["label"]);
                layers.push(Value::Object(er));
            } else {
                // Vertical mode: categories left-to-right at `k + 0.5 + dodge`.
                let dodge = (si as f64 - (m.saturating_sub(1)) as f64 * 0.5) * dodge_step;
                let x_positions: Vec<f64> = (0..n).map(|k| k as f64 + 0.5 + dodge).collect();

                if s_obj
                    .get("connect")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    layers.push(json!({
                        "kind": "curve",
                        "zorder": 8.0,
                        "x": f64_slice_to_json(&x_positions),
                        "y": f64_slice_to_json(&vals),
                        "color": color,
                        "style": s_obj.get("style").cloned().unwrap_or_else(|| json!("solid")),
                        "width": s_obj.get("width").cloned().unwrap_or_else(|| json!(1.8))
                    }));
                }

                let mut dl = Map::new();
                dl.insert("kind".into(), json!("data"));
                dl.insert(
                    "zorder".into(),
                    s_obj
                        .get("zorder")
                        .cloned()
                        .unwrap_or_else(|| json!(10.0 + 0.01 * si as f64)),
                );
                dl.insert("x".into(), f64_slice_to_json(&x_positions));
                dl.insert("values".into(), f64_slice_to_json(&vals));

                let main_err = tot_pair
                    .as_ref()
                    .or(stat_pair.as_ref())
                    .or(err_pair.as_ref());
                if let Some((elo, ehi)) = main_err {
                    dl.insert("errors_lo".into(), f64_slice_to_json(elo));
                    dl.insert("errors_hi".into(), f64_slice_to_json(ehi));
                    dl.insert("error_mode".into(), json!("explicit"));
                } else {
                    dl.insert("error_mode".into(), json!("none"));
                }

                // Show systematic boxes if `syst` was supplied, or derived from `tot` vs `stat`.
                if let Some((ref yl, ref yh)) = syst_pair {
                    dl.insert("syst_lo".into(), f64_slice_to_json(yl));
                    dl.insert("syst_hi".into(), f64_slice_to_json(yh));
                } else if let (Some((ref sl, ref sh)), Some((ref tl, ref th))) =
                    (&stat_pair, &tot_pair)
                {
                    let yl: Vec<f64> = tl
                        .iter()
                        .zip(sl)
                        .map(|(t, s)| (t * t - s * s).max(0.0).sqrt())
                        .collect();
                    let yh: Vec<f64> = th
                        .iter()
                        .zip(sh)
                        .map(|(t, s)| (t * t - s * s).max(0.0).sqrt())
                        .collect();
                    if yl.iter().chain(&yh).any(|&v| v > 1e-12) {
                        dl.insert("syst_lo".into(), f64_slice_to_json(&yl));
                        dl.insert("syst_hi".into(), f64_slice_to_json(&yh));
                    }
                }

                dl.insert("color".into(), color);
                dl.insert("marker".into(), marker);
                dl.insert("marker_size".into(), marker_size);
                dl.insert("offscale_arrows".into(), json!(true));
                copy_if_present(&mut dl, s_obj, &["label", "marker_edge", "clip_markers"]);
                layers.push(Value::Object(dl));
            }
        }
    }

    if layers.is_empty() {
        return Err("summary1d requires at least one of \"series\" or \"bars\"".into());
    }

    // 5. Reference lines & annotations
    push_vlines(&mut layers, obj.get("vlines"), 7.0)?;
    push_hlines(&mut layers, obj.get("hlines"), 7.0)?;
    push_annotations(&mut layers, obj.get("annotations"), 14.0)?;

    // 6. Configure categorical + numeric axes according to orientation
    let val_range = parse_range(obj.get("range"));
    let val_log = obj.get("log").and_then(Value::as_bool).unwrap_or(false);

    let mut x_axis = Map::new();
    let mut y_axis = Map::new();
    if horizontal {
        let rev_labels: Vec<String> = labels.iter().rev().cloned().collect();
        y_axis.insert("categories".into(), json!(rev_labels));
        if let Some(lsz) = obj.get("label_size").filter(|x| !x.is_null()) {
            y_axis.insert("label_size".into(), lsz.clone());
        } else if n > 14 {
            y_axis.insert(
                "label_size".into(),
                json!((0.032 * (12.0 / n as f64).sqrt()).clamp(0.015, 0.032)),
            );
        }
        if let Some(yt) = obj.get("y_title").and_then(Value::as_str) {
            y_axis.insert("title".into(), json!(yt));
        }
        if let Some(xt) = obj.get("x_title").and_then(Value::as_str) {
            x_axis.insert("title".into(), json!(xt));
        }
        if let Some((lo, hi)) = parse_range(obj.get("x_range")).or(val_range) {
            x_axis.insert("range".into(), json!([lo, hi]));
        }
        if val_log || obj.get("log_x").and_then(Value::as_bool).unwrap_or(false) {
            x_axis.insert("log".into(), json!(true));
        }
    } else {
        x_axis.insert("categories".into(), json!(labels));
        if let Some(ang) = obj
            .get("label_angle")
            .or_else(|| obj.get("x_label_angle"))
            .filter(|x| !x.is_null())
        {
            x_axis.insert("label_angle".into(), ang.clone());
        }
        if let Some(lsz) = obj
            .get("label_size")
            .or_else(|| obj.get("x_label_size"))
            .filter(|x| !x.is_null())
        {
            x_axis.insert("label_size".into(), lsz.clone());
        }
        if let Some(br) = obj.get("brackets").filter(|x| !x.is_null()) {
            x_axis.insert("brackets".into(), br.clone());
        }
        if let Some(xt) = obj.get("x_title").and_then(Value::as_str) {
            x_axis.insert("title".into(), json!(xt));
        }
        if let Some(yt) = obj.get("y_title").and_then(Value::as_str) {
            y_axis.insert("title".into(), json!(yt));
        }
        if let Some((lo, hi)) = parse_range(obj.get("y_range")).or(val_range) {
            y_axis.insert("range".into(), json!([lo, hi]));
        }
        if val_log || obj.get("log_y").and_then(Value::as_bool).unwrap_or(false) {
            y_axis.insert("log".into(), json!(true));
        }
    }

    let mut panel = Map::new();
    panel.insert("id".into(), json!("summary"));
    if let Some(title) = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        panel.insert("title".into(), json!(title));
    }
    panel.insert("x_axis".into(), Value::Object(x_axis));
    panel.insert("y_axis".into(), Value::Object(y_axis));
    if let Some(g) = obj.get("grid").filter(|x| !x.is_null()) {
        panel.insert("grid".into(), g.clone());
    } else {
        panel.insert("grid".into(), json!({ "x": horizontal, "y": !horizontal }));
    }
    if let Some(leg) = build_legend_value(obj) {
        panel.insert("legend".into(), leg);
    }
    panel.insert("layers".into(), Value::Array(layers));

    let mut fig = Map::new();
    copy_figure_meta(&mut fig, obj);
    // Auto-scale height gently for tall horizontal parameter lists when height is omitted
    if horizontal && !fig.contains_key("height") && n > 10 {
        let auto_h = (220.0 + 34.0 * n as f64).clamp(600.0, 1400.0);
        fig.insert("height".into(), json!(auto_h));
    }
    fig.insert("layout".into(), json!({ "kind": "single" }));
    fig.insert("panels".into(), json!([Value::Object(panel)]));

    FigureSpec::from_value(&Value::Object(fig))
}

fn compile_ref_line(rl: &Value, horizontal: bool, layers: &mut Vec<Value>) -> Result<(), String> {
    let mut layer = Map::new();
    layer.insert(
        "kind".into(),
        json!(if horizontal { "vline" } else { "hline" }),
    );
    layer.insert("zorder".into(), json!(3.5));
    layer.insert("color".into(), json!("#3D9350"));
    layer.insert("style".into(), json!("dashed"));
    layer.insert("width".into(), json!(1.6));
    let coord_key = if horizontal { "x" } else { "y" };
    if let Some(val) = rl.as_f64() {
        layer.insert(coord_key.into(), json!(val));
    } else if let Some(m) = rl.as_object() {
        let val = m
            .get("value")
            .or_else(|| m.get(coord_key))
            .or_else(|| m.get("pos"))
            .and_then(Value::as_f64)
            .ok_or_else(|| "summary1d ref_line missing numeric \"value\"".to_string())?;
        layer.insert(coord_key.into(), json!(val));
        copy_if_present(
            &mut layer,
            m,
            &["color", "style", "width", "label", "zorder"],
        );
    } else {
        return Err("summary1d \"ref_line\" must be a number or object".into());
    }
    layers.push(Value::Object(layer));
    Ok(())
}

fn compile_ref_band(rb: &Value, horizontal: bool, layers: &mut Vec<Value>) -> Result<(), String> {
    let mut layer = Map::new();
    layer.insert(
        "kind".into(),
        json!(if horizontal { "vspan" } else { "hspan" }),
    );
    layer.insert("zorder".into(), json!(2.0));
    layer.insert("color".into(), json!("#3D9350"));
    layer.insert("alpha".into(), json!(0.18));
    let (k0, k1) = if horizontal {
        ("x0", "x1")
    } else {
        ("y0", "y1")
    };

    if let Some(arr) = rb.as_array() {
        let (Some(lo), Some(hi)) = (
            arr.first().and_then(Value::as_f64),
            arr.get(1).and_then(Value::as_f64),
        ) else {
            return Err("summary1d ref_band array must be [lo, hi]".into());
        };
        layer.insert(k0.into(), json!(lo));
        layer.insert(k1.into(), json!(hi));
    } else if let Some(m) = rb.as_object() {
        let (lo, hi) = if let (Some(a), Some(b)) = (
            m.get("lo").or_else(|| m.get(k0)).and_then(Value::as_f64),
            m.get("hi").or_else(|| m.get(k1)).and_then(Value::as_f64),
        ) {
            (a, b)
        } else if let (Some(val), Some(err)) = (
            m.get("value").and_then(Value::as_f64),
            m.get("err")
                .or_else(|| m.get("error"))
                .and_then(Value::as_f64),
        ) {
            (val - err.abs(), val + err.abs())
        } else {
            return Err(
                "summary1d ref_band requires either \"lo\"/\"hi\" or \"value\"/\"err\"".into(),
            );
        };
        layer.insert(k0.into(), json!(lo));
        layer.insert(k1.into(), json!(hi));
        copy_if_present(
            &mut layer,
            m,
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
    } else {
        return Err("summary1d \"ref_band\" must be [lo, hi] or an object".into());
    }
    layers.push(Value::Object(layer));
    Ok(())
}
