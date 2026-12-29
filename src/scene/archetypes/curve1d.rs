//! Semantic archetype 3: **`curve1d`** — 1D Continuous Curves, Vertical & Transposed
//! Horizontal Brazil Limits, Efficiencies (Clopper-Pearson), ROCs, NLLs & Spectra.
//!
//! Compiles directly into [`crate::scene::FigureSpec`] and renders exclusively via
//! [`crate::scene::draw`] with zero duplicated drawing code.

use std::ops::Range;

use serde_json::{json, Value};

use crate::json::Fields as _;
use crate::plots::binning::bin_centers;
use crate::plots::clopper_pearson;
use crate::render::Canvas;
use crate::scene::fields::{number_list, ErrorPair, SceneFields as _};
use crate::scene::spec::YAxisRef;
use crate::scene::{draw, FigureSpec};

use super::{
    as_layer, as_object, axis, copy_if_present, counting_errors, errors_of, field_or, insert_pair,
    legend_value, list, object, pad_grid, panel, push_layers, push_lines, push_marks,
    stacked_figure, unity_line, Object, ERRORS,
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

entry_points!(Curve1dSpec, "curve1d");

const POINT_MARKERS: [&str; 6] = [
    "circle",
    "open_circle",
    "square",
    "triangle",
    "triangle_down",
    "diamond",
];

fn compile(spec: &Object) -> Result<FigureSpec, String> {
    let mut layers: Vec<Value> = Vec::new();
    if let Some(brazil) = spec.given("brazil") {
        push_brazil(&mut layers, brazil)?;
    }
    for (i, item) in list(spec, "bands").iter().enumerate() {
        let band = as_object(item, format_args!("curve1d bands[{i}]"))?;
        let mut layer = as_layer(band, "band", 3.0);
        // The centre line of a horizontal band runs along the band's own `y`.
        if let (Some(_), Some(y)) = (band.get("center_x"), band.get("y")) {
            layer.entry("center_y").or_insert_with(|| y.clone());
        }
        layers.push(layer.into());
    }
    let mut curves: Vec<Graph> = Vec::new();
    for (i, item) in list(spec, "curves").iter().enumerate() {
        let curve = as_object(item, format_args!("curve1d curves[{i}]"))?;
        curves.extend(curve_graph(curve, i)?);
        layers.push(as_layer(curve, "curve", 8.0).into());
    }
    let points = list(spec, "points");
    let mut point_graphs: Vec<Graph> = Vec::with_capacity(points.len());
    for (i, item) in points.iter().enumerate() {
        let src = as_object(item, format_args!("curve1d points[{i}]"))?;
        let (graph, layer) = points_graph(src, i, points.len())?;
        point_graphs.push(graph);
        layers.push(layer);
    }
    if layers.is_empty() {
        return Err(
            "curve1d requires at least one of \"brazil\", \"bands\", \"curves\", or \"points\""
                .into(),
        );
    }
    push_marks(&mut layers, spec)?;

    let ratio = match spec.get("ratio_pad") {
        Some(Value::Bool(true)) => Some(&Object::new()),
        Some(Value::Object(ratio)) => Some(ratio),
        _ => None,
    };
    let x_axis = |is_lowest: bool| {
        axis(
            spec.str_at("x_title").filter(|_| is_lowest),
            spec.range_at("x_range"),
            spec.bool_at("log_x").unwrap_or(false),
        )
    };
    let main = panel(
        json!({
            "id": "main",
            "title": spec.get("title"),
            "x_axis": x_axis(ratio.is_none()),
            "y_axis": axis(
                spec.str_at("y_title"),
                spec.range_at("y_range"),
                spec.bool_at("log_y").unwrap_or(false),
            ),
            "y2_axis": spec.get("y2_axis"),
            "x2_axis": spec.get("x2_axis"),
            "grid": spec.get("grid"),
            "legend": legend_value(spec),
        }),
        layers,
    );
    let mut pads = vec![(main, 3.0)];
    if let Some(ratio) = ratio {
        let mut layers = ratio_layers(ratio, &point_graphs, &curves)?;
        push_lines(&mut layers, ratio, 7.0)?;
        push_layers(&mut layers, ratio, "", "annotations", "annotation", 14.0)?;
        let y_range = ratio.range_at("y_range").unwrap_or((0.5, 1.5));
        let y_title = ratio.str_at("y_title").unwrap_or("Ratio");
        let pad = panel(
            json!({
                "id": "ratio",
                "x_axis": x_axis(true),
                "y_axis": axis(Some(y_title), Some(y_range), false),
                "grid": pad_grid(ratio, spec),
                "legend": match ratio.given("legend") {
                    Some(legend) => legend.clone(),
                    None => json!({"pos": "none"}),
                },
            }),
            layers,
        );
        pads.push((pad, ratio.positive_at("height").unwrap_or(1.0)));
    }
    stacked_figure(spec, pads)
}

/// The numbers of a curve or of a set of points, kept for the ratio pad.
struct Graph {
    x: Vec<f64>,
    /// Whether `x` never goes back.
    is_sorted: bool,
    y: Vec<f64>,
    errors: ErrorPair,
    /// The layer fields that say where it is drawn and how it looks, which its ratio shares.
    look: Object,
    right_axis: bool,
}

/// The curve at `curves[index]` if it is given by `x` and `y`.
fn curve_graph(src: &Object, index: usize) -> Result<Option<Graph>, String> {
    let owner = format!("curves[{index}]");
    let (Some(x), Some(y)) = (src.numbers(&owner, "x")?, src.numbers(&owner, "y")?) else {
        return Ok(None);
    };
    if x.len() != y.len() {
        return Err(format!(
            "{owner}: x length ({}) != y length ({})",
            x.len(),
            y.len()
        ));
    }
    let mut look = Object::new();
    copy_if_present(
        &mut look,
        src,
        &["color", "style", "width", "marker", "label"],
    );
    Ok(Some(Graph {
        is_sorted: x.is_sorted(),
        x,
        y,
        errors: Default::default(),
        look,
        right_axis: src.y_axis_ref() == YAxisRef::Y2,
    }))
}

/// Points number `index` out of `count`, and their scene layer.
fn points_graph(src: &Object, index: usize, count: usize) -> Result<(Graph, Value), String> {
    let owner = format!("points[{index}]");
    let edges = src.numbers(&owner, "edges")?;
    let x = src.numbers(&owner, "x")?;
    let (y, errors, error_mode) = values_with_errors(src, &owner)?;
    let n = y.len();
    let x = match (&edges, x) {
        (Some(edges), _) if edges.len() != n + 1 => {
            return Err(format!(
                "{owner}: edges length ({}) != values + 1 ({})",
                edges.len(),
                n + 1
            ))
        }
        (Some(edges), _) => bin_centers(edges),
        (None, Some(x)) if x.len() != n => {
            return Err(format!(
                "{owner}: x length ({}) != values length ({n})",
                x.len()
            ))
        }
        (None, Some(x)) => x,
        (None, None) => (0..n).map(|i| i as f64 + 0.5).collect(),
    };
    let syst = errors_of(src, &owner, ["syst", "syst_lo", "syst_hi"], n)?;

    let own_color = if count == 1 {
        "#000000".to_string()
    } else {
        format!("C{index}")
    };
    let mut look = object(json!({
        "color": field_or(src, "color", own_color),
        "marker": field_or(src, "marker", POINT_MARKERS[index % POINT_MARKERS.len()]),
    }));
    match &edges {
        Some(edges) => {
            look.insert("edges".into(), json!(edges));
            look.insert("x_err".into(), field_or(src, "x_err", true));
        }
        None => {
            look.insert("x".into(), json!(x));
            copy_if_present(&mut look, src, &["x_err"]);
        }
    }
    copy_if_present(&mut look, src, &["label", "marker_size"]);

    let mut layer = look.clone();
    layer.extend(object(json!({
        "kind": "data",
        "zorder": field_or(src, "zorder", 10.0),
        "values": y,
        "error_mode": error_mode,
    })));
    if error_mode == "explicit" {
        insert_pair(&mut layer, "errors", &errors);
    }
    if let Some(syst) = syst {
        insert_pair(&mut layer, "syst", &syst);
    }
    copy_if_present(
        &mut layer,
        src,
        &[
            "marker_edge",
            "clip_markers",
            "draw_zero_bars",
            "offscale_arrows",
            "axis",
        ],
    );
    let graph = Graph {
        is_sorted: x.is_sorted(),
        x,
        y,
        errors,
        look,
        right_axis: src.y_axis_ref() == YAxisRef::Y2,
    };
    Ok((graph, layer.into()))
}

/// The values of a set of points, their errors and the scene's error mode for them: efficiencies with Clopper-Pearson
/// intervals from `passed` and `total` counts, or else the given values.
fn values_with_errors(src: &Object, owner: &str) -> Result<(Vec<f64>, ErrorPair, String), String> {
    let counts = |key: &str| {
        let nested = src.get("clopper_pearson").and_then(|cp| cp.get(key));
        nested.or_else(|| src.get(key))
    };
    if let (Some(passed), Some(total)) = (counts("passed"), counts("total")) {
        let passed = number_list(passed, format_args!("{owner}.passed"))?;
        let total = number_list(total, format_args!("{owner}.total"))?;
        if passed.len() != total.len() {
            return Err(format!(
                "{owner}: passed length ({}) != total length ({})",
                passed.len(),
                total.len()
            ));
        }
        let intervals = passed.iter().zip(&total);
        let (values, errors): (Vec<f64>, Vec<(f64, f64)>) = intervals
            .map(|(&k, &n)| clopper_pearson(k, n))
            .map(|(efficiency, lo, hi)| (efficiency, (lo, hi)))
            .unzip();
        return Ok((values, errors.into_iter().unzip(), "explicit".into()));
    }
    let values = src
        .first_of(&["values", "y"])
        .ok_or_else(|| format!("{owner} missing \"values\" (or \"y\" / \"clopper_pearson\")"))?;
    let values = number_list(values, format_args!("{owner}.values"))?;
    let n = values.len();
    let mut given = None;
    for keys in [
        ERRORS,
        ["stat", "stat_lo", "stat_hi"],
        ["err", "err_lo", "err_hi"],
    ] {
        let errors = errors_of(src, owner, keys, n)?;
        given = given.or(errors);
    }
    let mode = src.word_at("error_mode");
    if let Some(errors) = given {
        return Ok((values, errors, mode.unwrap_or_else(|| "explicit".into())));
    }
    let mode = mode.unwrap_or_else(|| "none".into());
    let errors = counting_errors(&mode, &values).unwrap_or_else(|| (vec![0.0; n], vec![0.0; n]));
    Ok((values, errors, mode))
}

/// Compile the `brazil` shorthand into Scene `Band` + `Curve` (+ optional ref line) layers
/// supporting BOTH `"vertical"` and transposed `"horizontal"` orientations.
fn push_brazil(layers: &mut Vec<Value>, v: &Value) -> Result<(), String> {
    let b = as_object(v, format_args!("curve1d \"brazil\""))?;
    let horizontal = matches!(
        b.word_at("orientation").as_deref(),
        Some("horizontal" | "horiz" | "transposed" | "h")
    );
    // The mass or other scan variable runs along one axis and the limits along the other.
    let (along, across, lower, upper, ref_kind) = if horizontal {
        ("y", "x", "x_lo", "x_hi", "vline")
    } else {
        ("x", "y", "y_lo", "y_hi", "hline")
    };
    let scan = if horizontal {
        b.first_of(&["y", "x"])
            .ok_or("brazil (horizontal) missing \"y\" (or \"x\") coordinate array")?
    } else {
        b.get("x").ok_or("brazil missing \"x\" coordinate array")?
    };
    let scan = number_list(scan, format_args!("brazil.x"))?;
    let n = scan.len();
    if n < 2 {
        return Err("brazil requires at least 2 points".into());
    }
    let limits = |key: &str| match b.numbers("brazil", key)? {
        Some(limits) if limits.len() != n => Err(format!(
            "brazil.{key} length ({}) != coordinate length ({n})",
            limits.len()
        )),
        limits => Ok(limits),
    };
    let expected = limits("exp")?;
    let exp_m1 = limits("exp_m1")?;
    let exp_p1 = limits("exp_p1")?;
    let exp_m2 = limits("exp_m2")?;
    let exp_p2 = limits("exp_p2")?;
    let observed = limits("obs")?;
    let theory = limits("theory")?;
    let theory_down = limits("theory_down")?;
    let theory_up = limits("theory_up")?;

    let mut push_band = |lo, hi, color: Value, alpha: f64, label: &str, zorder: f64| {
        let (Some(lo), Some(hi)): (Option<Vec<f64>>, Option<Vec<f64>>) = (lo, hi) else {
            return;
        };
        layers.push(json!({
            "kind": "band",
            "zorder": zorder,
            along: scan,
            lower: lo,
            upper: hi,
            "color": color,
            "alpha": alpha,
            "label": label,
        }));
    };
    let color = field_or(b, "band_2s_color", "#F7D138");
    let label = b.str_at("band_2s_label").unwrap_or("95% expected");
    push_band(exp_m2, exp_p2, color, 0.92, label, 2.5);
    let color = field_or(b, "band_1s_color", "#58C458");
    let label = b.str_at("band_1s_label").unwrap_or("68% expected");
    push_band(exp_m1, exp_p1, color, 0.94, label, 3.0);
    let color = field_or(b, "theory_band_color", "#F49C93");
    push_band(theory_down, theory_up, color, 0.40, "", 3.5);

    let curve = |limits: Vec<f64>, name: &str, color: &str, label: &str, zorder: f64| {
        object(json!({
            "kind": "curve",
            "zorder": zorder,
            along: scan,
            across: limits,
            "color": field_or(b, &format!("{name}_color"), color),
            "width": 2.2,
            "label": b.str_at(&format!("{name}_label")).unwrap_or(label),
        }))
    };
    if let Some(limits) = expected {
        let mut layer = curve(limits, "exp", "#000000", "Median expected", 7.0);
        layer.insert("style".into(), json!("dashed"));
        layers.push(layer.into());
    }
    if let Some(limits) = theory {
        let mut layer = curve(limits, "theory", "#BD1F01", "Theory", 8.0);
        layer.insert("style".into(), field_or(b, "theory_style", "solid"));
        layers.push(layer.into());
    }
    if let Some(limits) = observed {
        let mut layer = curve(limits, "obs", "#000000", "Observed", 9.0);
        layer.extend(object(json!({
            "width": 2.4,
            "marker": field_or(b, "obs_marker", "circle"),
            "marker_size": field_or(b, "obs_marker_size", 0.85),
        })));
        layers.push(layer.into());
    }
    if let Some(position) = b.f64_at("ref_line") {
        layers.push(json!({
            "kind": ref_kind,
            across: position,
            "color": "#555555",
            "style": "dotted",
            "width": 1.5,
            "zorder": 6.5,
        }));
    }
    Ok(())
}

/// Linearly evaluate `(xs, ys)` at query `xq` (returns `None` outside `[xs.min, xs.max]`).
fn interp_linear(xs: &[f64], ys: &[f64], xq: f64) -> Option<f64> {
    let is_at = |x: &f64| (x - xq).abs() <= 1e-12 * xq.abs().max(1.0);
    if let Some(i) = xs.iter().position(is_at) {
        return ys[i].is_finite().then_some(ys[i]);
    }
    for (x, y) in xs.windows(2).zip(ys.windows(2)) {
        let around = (x[0] <= xq && xq <= x[1]) || (x[1] <= xq && xq <= x[0]);
        let dx = x[1] - x[0];
        if around && dx.abs() > 1e-15 && y[0].is_finite() && y[1].is_finite() {
            let t = (xq - x[0]) / dx;
            return Some(y[0] + t * (y[1] - y[0]));
        }
    }
    None
}

/// The part of the sorted list `xs` that [`interp_linear`] needs for the value at `x`.
fn around(xs: &[f64], x: f64) -> Range<usize> {
    let margin = 1e-11 * x.abs().max(1.0);
    let from = xs.partition_point(|&p| p < x - margin).saturating_sub(1);
    let to = xs.partition_point(|&p| p <= x + margin) + 1;
    from..to.min(xs.len())
}

impl Graph {
    /// The value that point `i` of `other` is divided by: that of the same point if both have the same x there, or
    /// else the interpolated one. `None` where there is nothing to divide by.
    fn reference_for(&self, other: &Graph, i: usize) -> Option<f64> {
        let x = other.x[i];
        let y = if other.x.len() == self.x.len() && (x - self.x[i]).abs() < 1e-9 {
            self.y[i]
        } else {
            let near = if self.is_sorted {
                around(&self.x, x)
            } else {
                0..self.x.len()
            };
            interp_linear(&self.x[near.clone()], &self.y[near], x)?
        };
        (y.is_finite() && y.abs() > 1e-12).then_some(y)
    }
}

/// The ratio pad's own layers, or else the ratios of all points (or curves) on the left axis to the one at `ref_index`.
fn ratio_layers(ratio: &Object, points: &[Graph], curves: &[Graph]) -> Result<Vec<Value>, String> {
    let mut layers = vec![unity_line()];
    layers.extend(list(ratio, "layers").iter().cloned());
    push_layers(&mut layers, ratio, "ratio_pad.", "curves", "curve", 8.0)?;
    push_layers(&mut layers, ratio, "ratio_pad.", "points", "data", 10.0)?;
    if ["layers", "curves", "points"]
        .iter()
        .any(|&key| ratio.contains_key(key))
    {
        return Ok(layers);
    }

    let ref_index = ratio.count_at("ref_index").unwrap_or(0);
    if let Some((reference, others)) = reference_and_others(points, ref_index) {
        layers.extend(reference_band(reference));
        layers.extend(others.iter().map(|p| points_ratio(p, reference)));
    } else if let Some((reference, others)) = reference_and_others(curves, ref_index) {
        layers.extend(others.iter().filter_map(|c| curve_ratio(c, reference)));
    }
    Ok(layers)
}

/// Of the graphs on the left axis, the one at `ref_index` (or the last) and the others, if there are two or more.
fn reference_and_others(graphs: &[Graph], ref_index: usize) -> Option<(&Graph, Vec<&Graph>)> {
    let mut left: Vec<&Graph> = graphs.iter().filter(|g| !g.right_axis).collect();
    if left.len() < 2 {
        return None;
    }
    let reference = left.remove(ref_index.min(left.len() - 1));
    Some((reference, left))
}

/// The relative errors of the reference points around 1, if they have any.
fn reference_band(reference: &Graph) -> Option<Value> {
    let (lo, hi) = &reference.errors;
    if reference.x.len() < 2 || !lo.iter().chain(hi).any(|&e| e > 0.0) {
        return None;
    }
    let relative = |errors: &[f64], sign: f64| -> Vec<f64> {
        let values = reference.y.iter().map(|y| y.abs());
        values
            .zip(errors)
            .map(|(y, e)| if y > 1e-12 { 1.0 + sign * (e / y) } else { 1.0 })
            .collect()
    };
    Some(json!({
        "kind": "band",
        "zorder": 2.5,
        "x": reference.x,
        "y_lo": relative(lo, -1.0),
        "y_hi": relative(hi, 1.0),
        "color": reference.look["color"],
        "alpha": 0.22,
    }))
}

fn points_ratio(points: &Graph, reference: &Graph) -> Value {
    let n = points.x.len();
    let mut values = vec![f64::NAN; n];
    let (mut lo, mut hi) = (vec![0.0; n], vec![0.0; n]);
    for i in 0..n {
        if let Some(y) = reference.reference_for(points, i) {
            values[i] = points.y[i] / y;
            lo[i] = points.errors.0[i].max(0.0) / y.abs();
            hi[i] = points.errors.1[i].max(0.0) / y.abs();
        }
    }
    let mut layer = points.look.clone();
    layer.extend(object(json!({
        "kind": "data",
        "zorder": 10.0,
        "values": values,
        "error_mode": "explicit",
    })));
    insert_pair(&mut layer, "errors", &(lo, hi));
    layer.into()
}

fn curve_ratio(curve: &Graph, reference: &Graph) -> Option<Value> {
    let (x, y): (Vec<f64>, Vec<f64>) = (0..curve.x.len())
        .filter_map(|i| Some((curve.x[i], curve.y[i] / reference.reference_for(curve, i)?)))
        .unzip();
    if x.is_empty() {
        return None;
    }
    let mut layer = curve.look.clone();
    layer.extend(object(
        json!({"kind": "curve", "zorder": 8.0, "x": x, "y": y}),
    ));
    Some(layer.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(x: Vec<f64>, y: Vec<f64>) -> Graph {
        Graph {
            is_sorted: x.is_sorted(),
            x,
            y,
            errors: Default::default(),
            look: Object::new(),
            right_axis: false,
        }
    }

    #[test]
    fn interpolation_stays_inside_the_points_and_out_of_gaps() {
        let (xs, ys) = ([0.0, 1.0, 1.0, 3.0, 4.0], [0.0, 2.0, 9.0, 5.0, f64::NAN]);
        assert_eq!(interp_linear(&xs, &ys, 0.5), Some(1.0));
        assert_eq!(interp_linear(&xs, &ys, 1.0), Some(2.0));
        assert_eq!(interp_linear(&xs, &ys, 2.0), Some(7.0));
        for x in [-0.1, 3.5, 4.0, 5.0, f64::NAN] {
            assert_eq!(interp_linear(&xs, &ys, x), None, "{x}");
        }
        assert_eq!(interp_linear(&[3.0, 1.0], &[0.0, 2.0], 2.0), Some(1.0));
    }

    /// The short cut for sorted points must not change what the whole list gives.
    #[test]
    fn the_points_around_x_are_enough() {
        let xs: [f64; 10] = [
            -1e300,
            -5.0,
            0.0,
            1e-13,
            1.0,
            1.0,
            1.0 + 1e-12,
            2.0,
            1e9,
            1e300,
        ];
        let ys = [1.0, 2.0, 3.0, 4.0, f64::NAN, 5.0, 6.0, 7.0, 8.0, 9.0];
        let between = xs.windows(2).map(|w| 0.5 * w[0] + 0.5 * w[1]);
        let next_to = xs
            .iter()
            .flat_map(|x: &f64| [x - 1e-12, x.next_down(), x.next_up(), x + 1e-12]);
        for x in xs
            .into_iter()
            .chain(between)
            .chain(next_to)
            .chain([-f64::MAX, f64::MAX, f64::NAN])
        {
            let near = around(&xs, x);
            assert_eq!(
                interp_linear(&xs[near.clone()], &ys[near], x),
                interp_linear(&xs, &ys, x),
                "{x}"
            );
        }
    }

    #[test]
    fn the_same_point_is_compared_first_and_zero_is_no_reference() {
        let reference = graph(vec![0.0, 1.0, 2.0], vec![4.0, 0.0, 2.0]);
        let other = graph(vec![0.0, 1.0, 1.5], vec![1.0; 3]);
        assert_eq!(reference.reference_for(&other, 0), Some(4.0));
        assert_eq!(reference.reference_for(&other, 1), None);
        assert_eq!(reference.reference_for(&other, 2), Some(1.0));
    }

    #[test]
    fn values_come_with_the_first_errors_that_are_given() {
        let read = |src: Value| values_with_errors(&object(src), "p");
        let (values, errors, mode) =
            read(json!({"y": [4, 9], "stat": [1, 2], "err": [3, 4]})).unwrap();
        assert_eq!(values, [4.0, 9.0]);
        assert_eq!((errors.0, mode.as_str()), (vec![1.0, 2.0], "explicit"));
        let (_, errors, mode) = read(json!({"y": [4, 9], "error_mode": "Sqrt"})).unwrap();
        assert_eq!((errors.0, mode.as_str()), (vec![2.0, 3.0], "sqrt"));
        let (_, errors, mode) = read(json!({"values": [4]})).unwrap();
        assert_eq!((errors.0, mode.as_str()), (vec![0.0], "none"));

        let counts = json!({"passed": [5], "total": [10]});
        let nested = read(json!({"clopper_pearson": counts})).unwrap();
        assert_eq!(nested, read(counts).unwrap());
        assert_eq!(nested.0, [0.5]);
        assert_eq!(
            read(json!({"passed": [5], "total": []})).unwrap_err(),
            "p: passed length (1) != total length (0)"
        );
        assert_eq!(
            read(json!({})).unwrap_err(),
            "p missing \"values\" (or \"y\" / \"clopper_pearson\")"
        );
        assert_eq!(
            read(json!({"y": [1], "stat": [1, 2]})).unwrap_err(),
            "p.stat_lo length (2) != 1"
        );
    }

    #[test]
    fn brazil_bands_need_equal_lists() {
        let error = |brazil: Value| compile_value(&json!({"brazil": brazil})).unwrap_err();
        assert_eq!(
            error(json!({"x": [1]})),
            "brazil requires at least 2 points"
        );
        assert_eq!(
            error(json!({"y": [1, 2]})),
            "brazil missing \"x\" coordinate array"
        );
        assert_eq!(
            error(json!({"x": [1, 2], "exp_p2": [1]})),
            "brazil.exp_p2 length (1) != coordinate length (2)"
        );
    }
}
