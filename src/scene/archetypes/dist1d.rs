//! Semantic archetype 1: **`dist1d`** — 1D Binned Distributions, Stacked Data/MC,
//! Multi-Region SR Summaries & Systematic Breakdowns.
//!
//! Compiles a clean, user-friendly JSON specification directly into [`crate::scene::FigureSpec`]
//! and renders exclusively via [`crate::scene::draw`] with zero duplicated drawing code.

use serde_json::{json, Value};

use crate::json::Fields as _;
use crate::render::Canvas;
use crate::scene::fields::{number_list, ErrorPair, SceneFields as _, UNIT};
use crate::scene::{draw, FigureSpec};
use crate::shapes::garwood;

use super::{
    as_object, axis, copy_if_present, counting_errors, cousins_highland_significance, errors_of,
    field_or, insert_pair, legend_value, list, object, pad_grid, panel, push_layers, push_lines,
    push_marks, required_values, stacked_figure, unity_line, Object, ERRORS,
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

entry_points!(Dist1dSpec, "dist1d");

fn compile(spec: &Object) -> Result<FigureSpec, String> {
    let edges = spec
        .given("edges")
        .map(|v| number_list(v, format_args!("edges")))
        .transpose()?;
    if let Some(edges) = &edges {
        if edges.len() < 2 {
            return Err("dist1d \"edges\" must contain at least 2 values".into());
        }
        if !edges.windows(2).all(|w| w[0] < w[1]) {
            return Err("dist1d \"edges\" must be finite and strictly increasing".into());
        }
    }
    let categories = list(spec, "categories").iter();
    let mut bins = Bins {
        count: match categories.filter(|c| c.is_string()).count() {
            0 => edges.as_ref().map(|e| e.len() - 1),
            n => Some(n),
        },
        edges,
    };

    let nothing = Object::new();
    let mut layers: Vec<Value> = Vec::new();
    let stack = push_stack(&mut layers, spec, &mut bins)?;
    let overlay = push_overlays(&mut layers, spec, &mut bins)?;
    let data = push_data(&mut layers, spec, &mut bins, &nothing)?;
    if layers.is_empty() {
        return Err(
            "dist1d requires at least one of \"stack\", \"overlays\", \"signals\", or \"data\""
                .into(),
        );
    }
    let x_range = spec.range_at("x_range").unwrap_or(match &bins.edges {
        Some(edges) => (edges[0], edges[edges.len() - 1]),
        None => (0.0, bins.count.unwrap_or(0).max(1) as f64),
    });
    for (i, item) in list(spec, "cut_arrows").iter().enumerate() {
        push_cut_arrow(&mut layers, spec, item, i, x_range)?;
    }
    push_marks(&mut layers, spec)?;

    let lower_specs = lower_pad_specs(spec);
    let main = panel(
        json!({
            "id": "main",
            "title": spec.get("title"),
            "x_axis": x_axis(spec, lower_specs.is_empty()),
            "y_axis": axis(
                Some(spec.str_at("y_title").unwrap_or("Events / bin")),
                spec.range_at("y_range"),
                spec.bool_at("log_y").unwrap_or(false),
            ),
            "grid": spec.get("grid"),
            "legend": legend_value(spec),
        }),
        layers,
    );
    let mut pads = vec![(main, if lower_specs.len() >= 2 { 3.2 } else { 3.0 })];
    let through_lines: Vec<Value> = list(spec, "vlines")
        .iter()
        .filter(|line| line.bool_at("span_pads").unwrap_or(false))
        .filter_map(|line| {
            let mut line = line.as_object()?.clone();
            line.remove("label");
            Some(line.into())
        })
        .collect();
    let shared = Shared {
        spec,
        edges: bins.edges,
        model: stack.as_ref().or(overlay.as_ref()).map(|m| m.0.clone()),
        model_errors: stack
            .and_then(|m| m.1)
            .or_else(|| overlay.and_then(|m| m.1)),
        data,
        through_lines: object(json!({"vlines": through_lines})),
    };
    for (i, item) in lower_specs.iter().enumerate() {
        pads.push(lower_pad(&shared, item, i, i + 1 == lower_specs.len())?);
    }
    stacked_figure(spec, pads)
}

struct Bins {
    edges: Option<Vec<f64>>,
    /// Infers bin count from categories, bin edges, or the first numeric value list.
    count: Option<usize>,
}

impl Bins {
    fn check(&mut self, values: &[f64], owner: &str) -> Result<(), String> {
        match self.count {
            Some(n) if values.len() != n => Err(format!(
                "{owner}.values length ({}) != expected {n} bins",
                values.len()
            )),
            _ => {
                self.count = Some(values.len());
                Ok(())
            }
        }
    }
}

/// Reference model prediction (`values` and asymmetric errors) for lower comparison pads.
type Model = (Vec<f64>, Option<ErrorPair>);

/// Parsed data values and their raw JSON display properties.
struct Observed<'a> {
    values: Vec<f64>,
    errors: ErrorPair,
    style: &'a Object,
}

/// Shared context passed from the main panel to derived lower pads.
struct Shared<'a> {
    spec: &'a Object,
    edges: Option<Vec<f64>>,
    /// Reference model: total stacked background, or else the first overlay histogram.
    model: Option<Vec<f64>>,
    model_errors: Option<ErrorPair>,
    data: Option<Observed<'a>>,
    /// Vertical reference lines propagated across all pads.
    through_lines: Object,
}

/// Appends the stacked background layer and returns the summed background [`Model`].
fn push_stack(
    layers: &mut Vec<Value>,
    spec: &Object,
    bins: &mut Bins,
) -> Result<Option<Model>, String> {
    let entries = list(spec, "stack");
    if entries.is_empty() {
        return Ok(None);
    }
    let mut series: Vec<Value> = Vec::with_capacity(entries.len());
    let mut sum: Vec<f64> = Vec::new();
    for (i, item) in entries.iter().enumerate() {
        let owner = format!("stack[{i}]");
        let src = as_object(item, format_args!("{owner}"))?;
        let values = required_values(src, &owner)?;
        bins.check(&values, &owner)?;
        sum.resize(values.len(), 0.0);
        for (total, &value) in sum.iter_mut().zip(&values) {
            if value > 0.0 {
                *total += value;
            }
        }
        let mut item = object(json!({"values": values}));
        copy_if_present(
            &mut item,
            src,
            &[
                "label",
                "color",
                "alpha",
                "line_color",
                "line_width",
                "hatch",
            ],
        );
        series.push(item.into());
    }
    let mut layer = object(json!({"kind": "hist_stack", "zorder": 4.0, "edges": bins.edges}));
    layer.insert("series".into(), Value::Array(series));

    let mut errors = None;
    if let Some(v) = spec.given("stack_uncertainty") {
        let src = as_object(v, format_args!("stack_uncertainty"))?;
        errors = errors_of(src, "stack_uncertainty", ERRORS, sum.len())?;
        if let Some(errors) = &errors {
            let mut uncertainty = Object::new();
            insert_pair(&mut uncertainty, "errors", errors);
            copy_if_present(
                &mut uncertainty,
                src,
                &["label", "color", "hatch", "fill", "alpha"],
            );
            layer.insert("uncertainty".into(), uncertainty.into());
        }
    }
    layers.push(layer.into());
    Ok(Some((sum, errors)))
}

/// Appends unstacked overlay histograms and returns the first overlay as a fallback [`Model`].
fn push_overlays(
    layers: &mut Vec<Value>,
    spec: &Object,
    bins: &mut Bins,
) -> Result<Option<Model>, String> {
    let mut first_overlay = None;
    for (key, zorder, style, width) in [
        ("overlays", 5.2, None, 2.0),
        ("signals", 6.0, Some("dashed"), 2.4),
    ] {
        for (i, item) in list(spec, key).iter().enumerate() {
            let owner = format!("{key}[{i}]");
            let src = as_object(item, format_args!("{owner}"))?;
            let values = required_values(src, &owner)?;
            let own_edges = src.numbers(&owner, "edges")?;
            if own_edges.is_none() {
                bins.check(&values, &owner)?;
            }
            let errors = errors_of(src, &owner, ERRORS, values.len())?;
            let mut layer = object(json!({
                "kind": "hist",
                "zorder": zorder,
                "edges": own_edges.as_ref().or(bins.edges.as_ref()),
                "values": values,
                "style": style,
                "width": width,
            }));
            if let Some(errors) = &errors {
                insert_pair(&mut layer, "errors", errors);
            }
            copy_if_present(&mut layer, src, HIST_LOOK);
            layers.push(layer.into());
            if key == "overlays" && first_overlay.is_none() {
                first_overlay = Some((values, errors));
            }
        }
    }
    Ok(first_overlay)
}

const HIST_LOOK: &[&str] = &[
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
];

/// Appends the data layer; bare value arrays use `nothing` as an empty style object.
fn push_data<'a>(
    layers: &mut Vec<Value>,
    spec: &'a Object,
    bins: &mut Bins,
    nothing: &'a Object,
) -> Result<Option<Observed<'a>>, String> {
    let Some(data) = spec.given("data") else {
        return Ok(None);
    };
    let (values, src) = match data {
        Value::Array(_) => (number_list(data, format_args!("data"))?, nothing),
        Value::Object(src) => (required_values(src, "data")?, src),
        _ => return Err("dist1d \"data\" must be an object or array of numbers".into()),
    };
    if bins.count.is_none() || src.first_of(&["edges", "x"]).is_none() {
        bins.check(&values, "data")?;
    }
    let explicit = errors_of(src, "data", ERRORS, values.len())?;
    let mut layer = object(json!({
        "kind": "data",
        "zorder": 10.0,
        "values": values,
        "label": "Data",
        "edges": match src.given("edges") {
            Some(own) => own.clone(),
            None if src.contains_key("x") => Value::Null,
            None => json!(bins.edges),
        },
    }));
    if let Some(errors) = &explicit {
        insert_pair(&mut layer, "errors", errors);
    }
    copy_if_present(
        &mut layer,
        src,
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
            "draw_zero_bars",
            "offscale_arrows",
            "zorder",
        ],
    );
    layers.push(layer.into());

    let errors = match src.word_at("error_mode").as_deref() {
        Some("none" | "off") => None,
        Some("explicit") => explicit,
        Some(mode @ ("sqrt" | "symmetric" | "garwood" | "poisson")) => {
            counting_errors(mode, &values)
        }
        _ => explicit.or_else(|| counting_errors("garwood", &values)),
    };
    let zeros = || (vec![0.0; values.len()], vec![0.0; values.len()]);
    Ok(Some(Observed {
        errors: errors.unwrap_or_else(zeros),
        values,
        style: src,
    }))
}

/// Appends a vertical cut line and horizontal arrow pointing toward the accepted side.
fn push_cut_arrow(
    layers: &mut Vec<Value>,
    spec: &Object,
    item: &Value,
    index: usize,
    (x_min, x_max): (f64, f64),
) -> Result<(), String> {
    let cut = as_object(item, format_args!("cut_arrows[{index}]"))?;
    let x = cut
        .f64_at("x")
        .ok_or_else(|| format!("cut_arrows[{index}] missing numeric \"x\""))?;
    let color = cut.str_at("color").unwrap_or("#BD1F01");
    let width = cut.f64_at("width").unwrap_or(2.0);
    layers.push(json!({
        "kind": "vline",
        "x": x,
        "color": color,
        "style": cut.str_at("style").unwrap_or("dashed"),
        "width": width,
        "zorder": 11.0,
    }));

    // Position the cut arrow in axes-fraction coordinates.
    let log_x = spec.bool_at("log_x").unwrap_or(false);
    let from = if log_x && x_min > 0.0 && x_max > x_min && x > 0.0 {
        (x.log10() - x_min.log10()) / (x_max.log10() - x_min.log10())
    } else if (x_max - x_min).abs() > 1e-12 {
        (x - x_min) / (x_max - x_min)
    } else {
        0.5
    };
    let length = cut.number("length_frac", 0.085, 0.03..=0.25);
    let to = if cut.word_at("direction").as_deref() == Some("left") {
        from - length
    } else {
        from + length
    };
    let to = to.clamp(0.01, 0.99);
    if UNIT.contains(&from) && (to - from).abs() > 1e-4 {
        let y = cut.number("y_frac", 0.75, 0.08..=0.94);
        let label = cut.text_at("label");
        layers.push(json!({
            "kind": "arrow",
            "x1": from,
            "y1": y,
            "x2": to,
            "y2": y,
            "coords": "axes",
            "color": color,
            "width": width,
            "style": "solid",
            "zorder": 11.5,
            "text": label,
            "text_pos": label.as_ref().map(|_| "mid"),
        }));
    }
    Ok(())
}

/// Collects lower pad specs in order from `bottom_pads`, `bottom_pad`, and shorthand pad keys.
fn lower_pad_specs(spec: &Object) -> Vec<Value> {
    let mut pads = list(spec, "bottom_pads").to_vec();
    pads.extend(spec.given("bottom_pad").cloned());
    for kind in ["ratio", "pull", "significance"] {
        match spec.get(kind) {
            Some(Value::Bool(true)) => pads.push(json!({"kind": kind})),
            Some(Value::Object(pad)) => {
                let mut pad = pad.clone();
                pad.entry("kind").or_insert_with(|| json!(kind));
                pads.push(pad.into());
            }
            _ => {}
        }
    }
    pads
}

/// Builds the x-axis JSON for a pad; only the bottom pad displays titles and tick labels.
fn x_axis(spec: &Object, is_lowest: bool) -> Object {
    let mut x_axis = axis(
        spec.str_at("x_title").filter(|_| is_lowest),
        spec.range_at("x_range"),
        spec.bool_at("log_x").unwrap_or(false),
    );
    x_axis.insert("categories".into(), json!(spec.array_at("categories")));
    if is_lowest {
        for (name, key) in [
            ("label_angle", "x_label_angle"),
            ("label_size", "x_label_size"),
            ("brackets", "brackets"),
        ] {
            x_axis.insert(name.into(), json!(spec.get(key)));
        }
    }
    x_axis
}

/// Compiles lower pad `index` and returns `(panel_json, relative_height)`.
fn lower_pad(
    shared: &Shared,
    item: &Value,
    index: usize,
    is_lowest: bool,
) -> Result<(Value, f64), String> {
    let owner = format!("bottom_pads[{index}]");
    let pad = as_object(item, format_args!("{owner}"))?;
    let kind = pad.word_at("kind").unwrap_or_else(|| "ratio".into());
    let mut layers: Vec<Value> = Vec::new();
    push_lines(&mut layers, &shared.through_lines, 7.0)?;

    let given_values = pad.numbers(&owner, "values")?;
    let nothing = Object::new();
    let own_data = pad.numbers(&owner, "data")?.map(|values| Observed {
        errors: values.iter().map(|&n| garwood(n)).unzip(),
        values,
        style: &nothing,
    });
    let own_model = pad.numbers(&owner, "model")?;
    let model = own_model.as_ref().or(shared.model.as_ref());
    let model_errors = match model {
        Some(model) => errors_of(
            pad,
            &owner,
            ["model_errors", "model_errors_lo", "model_errors_hi"],
            model.len(),
        )?
        .or_else(|| shared.model_errors.clone()),
        None => None,
    };
    let compared = own_data
        .as_ref()
        .or(shared.data.as_ref())
        .zip(model)
        .filter(|(data, model)| !model.is_empty() && data.values.len() == model.len());

    let (default_title, auto_range) = match kind.as_str() {
        "ratio" => {
            layers.push(unity_line());
            if let (Some(model), Some(errors)) = (model, &model_errors) {
                layers.extend(ratio_band(shared, model, errors));
            }
            let mut points = if let Some(values) = &given_values {
                let errors = errors_of(pad, &owner, ERRORS, values.len())?;
                Some(ratio_points(shared, values, errors.as_ref()))
            } else {
                compared.map(|(data, model)| {
                    let (values, errors) = ratio_to_model(data, model);
                    let mut points = ratio_points(shared, &values, Some(&errors));
                    let look = &["draw_zero_bars", "color", "marker", "marker_size"];
                    copy_if_present(&mut points, data.style, look);
                    points
                })
            };
            if let Some(points) = &mut points {
                copy_if_present(points, pad, &["offscale_arrows"]);
            }
            layers.extend(points.map(Value::Object));
            ("Data / Pred.", (0.0, 2.0))
        }
        "pull" | "significance" => {
            for (y, color, style, zorder) in [
                (0.0, "#444444", "solid", 3.0),
                (-2.0, "#BBBBBB", "dotted", 2.8),
                (2.0, "#BBBBBB", "dotted", 2.8),
            ] {
                layers.push(json!({
                    "kind": "hline",
                    "y": y,
                    "color": color,
                    "style": style,
                    "width": 1.0,
                    "zorder": zorder,
                }));
            }
            let is_significance = kind == "significance";
            let values = match (given_values, compared) {
                (Some(values), _) => values,
                (None, Some((data, model))) => {
                    deviations(data, model, model_errors.as_ref(), is_significance)
                        .map_err(|e| format!("{owner}.{e}"))?
                }
                (None, None) => Vec::new(),
            };
            let largest = values.iter().fold(0.0f64, |max, x| max.max(x.abs()));
            let limit = if largest <= 2.7 {
                3.0
            } else {
                (largest + 0.5).ceil().min(8.0)
            };
            if !values.is_empty() {
                layers.push(deviation_bars(shared, pad, &values));
            }
            let title = if is_significance {
                "Significance"
            } else {
                "Pull"
            };
            (title, (-limit, limit))
        }
        other => {
            return Err(format!(
                "{owner}: unknown kind '{other}' (use ratio, pull, or significance)"
            ))
        }
    };

    push_pad_overlays(&mut layers, shared, pad, &owner, model)?;
    let has_label = |layer: &Value| layer.text_at("label").is_some();
    let legend = match pad.given("legend") {
        Some(legend) => legend.clone(),
        None if layers.iter().any(has_label) => {
            json!({"pos": "top-right", "ncol": 2, "size": 0.024})
        }
        None => json!({"pos": "none"}),
    };
    push_lines(&mut layers, pad, 7.0)?;
    push_layers(&mut layers, pad, "", "annotations", "annotation", 14.0)?;

    let panel = panel(
        json!({
            "id": format!("{kind}_{index}"),
            "x_axis": x_axis(shared.spec, is_lowest),
            "y_axis": axis(
                Some(pad.str_at("y_title").unwrap_or(default_title)),
                Some(pad.range_at("y_range").unwrap_or(auto_range)),
                false,
            ),
            "grid": pad_grid(pad, shared.spec),
            "legend": legend,
        }),
        layers,
    );
    Ok((panel, pad.positive_at("height").unwrap_or(1.0)))
}

/// Builds the hatched relative model uncertainty band centered at 1, if errors exist.
fn ratio_band(shared: &Shared, model: &[f64], (lo, hi): &ErrorPair) -> Option<Value> {
    if !lo.iter().chain(hi).any(|&e| e > 0.0) {
        return None;
    }
    let relative = |errors: &[f64]| -> Vec<f64> {
        let bins = model.iter().zip(errors);
        // `.max(0.0)` also sanitizes NaN/negative errors to 0.
        bins.map(|(&m, &e)| if m > 0.0 { (e / m).max(0.0) } else { 0.0 })
            .collect()
    };
    Some(json!({
        "kind": "hist",
        "zorder": 2.5,
        "edges": shared.edges,
        "values": vec![1.0; model.len()],
        "errors_lo": relative(lo),
        "errors_hi": relative(hi),
        "draw": "none",
        "error_style": "hatch",
        "error_color": "#444444",
        "error_hatch": "///",
    }))
}

fn ratio_points(shared: &Shared, values: &[f64], errors: Option<&ErrorPair>) -> Object {
    let mut layer = object(json!({
        "kind": "data",
        "zorder": 10.0,
        "edges": shared.edges,
        "values": values,
        "error_mode": if errors.is_some() { "explicit" } else { "none" },
    }));
    if let Some(errors) = errors {
        insert_pair(&mut layer, "errors", errors);
    }
    layer
}

/// Computes per-bin `data / model` values and scaled errors (`NaN` where model or data is missing).
fn ratio_to_model(data: &Observed, model: &[f64]) -> (Vec<f64>, ErrorPair) {
    let n = model.len();
    let mut ratios = vec![f64::NAN; n];
    let (mut lo, mut hi) = (vec![0.0; n], vec![0.0; n]);
    for (i, &m) in model.iter().enumerate() {
        if m > 0.0 && m.is_finite() && data.values[i].is_finite() {
            ratios[i] = data.values[i] / m;
            lo[i] = data.errors.0[i].max(0.0) / m;
            hi[i] = data.errors.1[i].max(0.0) / m;
        }
    }
    (ratios, (lo, hi))
}

/// Computes per-bin signed significance or pull (`0` where data or model is missing), using the
/// asymmetric error bar facing the other value on each side.
fn deviations(
    data: &Observed,
    model: &[f64],
    model_errors: Option<&ErrorPair>,
    is_significance: bool,
) -> Result<Vec<f64>, String> {
    let deviation = |(i, &m): (usize, &f64)| {
        let n = data.values[i];
        if !(n.is_finite() && m.is_finite() && m > 0.0) {
            return Ok(0.0);
        }
        let (data_errors, model_errors) = if n >= m {
            (&data.errors.0, model_errors.map(|e| &e.1))
        } else {
            (&data.errors.1, model_errors.map(|e| &e.0))
        };
        let model_error = match model_errors {
            None => 0.0,
            // Validate length in case inherited model errors came from a stack/overlay with different binning.
            Some(errors) => errors.get(i).map(|e| e.max(0.0)).ok_or_else(|| {
                let (given, needed) = (errors.len(), model.len());
                format!("model_errors length ({given}) != {needed}")
            })?,
        };
        if is_significance {
            return Ok(cousins_highland_significance(n, m, model_error));
        }
        let error = data_errors[i].max(0.0).hypot(model_error);
        Ok(if error > 0.0 { (n - m) / error } else { 0.0 })
    };
    model.iter().enumerate().map(deviation).collect()
}

fn deviation_bars(shared: &Shared, pad: &Object, values: &[f64]) -> Value {
    let mut bars = object(json!({
        "kind": "bars",
        "zorder": 5.0,
        "edges": shared.edges,
        "values": values,
        "width_frac": field_or(pad, "width_frac", 0.74),
        "pos_color": field_or(pad, "pos_color", "#D62728"),
        "neg_color": field_or(pad, "neg_color", "#1F77B4"),
        "alpha": field_or(pad, "alpha", 0.85),
    }));
    copy_if_present(&mut bars, pad, &["color", "edge_color", "hatch"]);
    bars.into()
}

/// Appends extra overlays (`prefit`, `overlays`, `hists`, `curves`) onto a lower pad.
fn push_pad_overlays(
    layers: &mut Vec<Value>,
    shared: &Shared,
    pad: &Object,
    owner: &str,
    model: Option<&Vec<f64>>,
) -> Result<(), String> {
    let values_of = |src: &Object, owner: &str| {
        let mut values = required_values(src, owner)?;
        if src.bool_at("divide_by_model").unwrap_or(false) {
            for (value, &m) in values.iter_mut().zip(model.into_iter().flatten()) {
                *value = if m > 0.0 && m.is_finite() {
                    *value / m
                } else {
                    f64::NAN
                };
            }
        }
        Ok::<_, String>(values)
    };
    if let Some(prefit) = pad.get("prefit").and_then(Value::as_object) {
        let mut layer = object(json!({
            "kind": "hist",
            "zorder": 8.5,
            "edges": shared.edges,
            "values": values_of(prefit, &format!("{owner}.prefit"))?,
            "label": field_or(prefit, "label", "Pre-fit"),
            "color": field_or(prefit, "color", "#3F90DA"),
            "style": field_or(prefit, "style", "dashed"),
            "width": field_or(prefit, "width", 1.9),
        }));
        copy_if_present(&mut layer, prefit, &["draw", "alpha"]);
        layers.push(layer.into());
    }
    for key in ["overlays", "hists"] {
        for (i, item) in list(pad, key).iter().enumerate() {
            let owner = format!("{owner}.{key}[{i}]");
            let src = item
                .as_object()
                .ok_or_else(|| format!("{owner} must be an object"))?;
            let mut layer = object(json!({
                "kind": "hist",
                "zorder": 8.5,
                "edges": shared.edges,
                "values": values_of(src, &owner)?,
                "style": "dashed",
                "width": 1.8,
            }));
            copy_if_present(
                &mut layer,
                src,
                &["edges", "errors", "errors_lo", "errors_hi"],
            );
            copy_if_present(&mut layer, src, HIST_LOOK);
            layers.push(layer.into());
        }
    }
    push_layers(layers, pad, &format!("{owner}."), "curves", "curve", 8.8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::LayerKind;

    fn error(spec: Value) -> String {
        compile_value(&spec).unwrap_err()
    }

    /// The bars of the first pull or significance pad.
    fn bars(spec: Value) -> Vec<f64> {
        let figure = compile_value(&spec).unwrap();
        let mut layers = figure.panels[1].layers.iter();
        layers
            .find_map(|layer| match &layer.kind {
                LayerKind::Bars { values, .. } => Some(values.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn lists_that_do_not_fit_the_bins_are_refused() {
        assert_eq!(
            error(json!({"edges": [1]})),
            "dist1d \"edges\" must contain at least 2 values"
        );
        for edges in [json!([0, 2, 1]), json!([0, 0]), json!([0, null, 2])] {
            assert_eq!(
                error(json!({"edges": edges})),
                "dist1d \"edges\" must be finite and strictly increasing"
            );
        }
        assert_eq!(
            error(json!({"stack": [{"values": [1, 2]}, {"values": [1]}]})),
            "stack[1].values length (1) != expected 2 bins"
        );
        assert_eq!(
            error(json!({"categories": ["a"], "edges": [0, 1, 2], "data": [1, 2]})),
            "data.values length (2) != expected 1 bins"
        );
        assert_eq!(
            error(
                json!({"data": [1], "stack": [{"values": [1]}], "stack_uncertainty": {"errors": []}})
            ),
            "stack_uncertainty.errors_lo length (0) != 1"
        );
        // An overlay with edges of its own has bins of its own.
        assert!(compile_value(&json!({
            "data": [1, 2], "edges": [0, 1, 2], "overlays": [{"edges": [0, 2], "values": [3]}],
        }))
        .is_ok());
    }

    #[test]
    fn lower_pads_come_from_lists_and_shortcuts() {
        let figure = compile_value(&json!({
            "data": [1, 2],
            "stack": [{"values": [1, 1]}],
            "significance": {"height": 2},
            "ratio": true,
            "bottom_pad": {"kind": " Pull "},
            "bottom_pads": [{"values": [1, 1]}],
        }))
        .unwrap();
        let ids: Vec<_> = figure
            .panels
            .iter()
            .map(|p| p.id.as_deref().unwrap())
            .collect();
        assert_eq!(
            ids,
            ["main", "ratio_0", "pull_1", "ratio_2", "significance_3"]
        );
        assert_eq!(figure.layout.heights, [3.2, 1.0, 1.0, 1.0, 2.0]);
        assert_eq!(
            error(json!({"data": [1], "bottom_pad": {"kind": "diff"}})),
            "bottom_pads[0]: unknown kind 'diff' (use ratio, pull, or significance)"
        );
    }

    #[test]
    fn a_pull_uses_the_errors_towards_the_other_value() {
        let spec = |data: f64| {
            json!({
                "data": {"values": [data, null, 5], "errors_lo": [3, 1, 1], "errors_hi": [6, 1, 1]},
                "stack": [{"values": [10, 10, 0]}],
                "stack_uncertainty": {"errors_lo": [8, 1, 1], "errors_hi": [4, 1, 1]},
                "pull": true,
            })
        };
        // sqrt(3² + 4²) above the model and sqrt(6² + 8²) below it; nothing without data or without a model.
        assert_eq!(bars(spec(20.0)), [2.0, 0.0, 0.0]);
        assert_eq!(bars(spec(5.0)), [-0.5, 0.0, 0.0]);
    }

    #[test]
    fn a_ratio_has_gaps_where_there_is_no_model() {
        let observed = Observed {
            values: vec![4.0, 1.0, f64::NAN],
            errors: (vec![2.0; 3], vec![-1.0; 3]),
            style: &Object::new(),
        };
        let (ratios, (lo, hi)) = ratio_to_model(&observed, &[2.0, 0.0, 1.0]);
        assert_eq!(ratios[0], 2.0);
        assert!(ratios[1].is_nan() && ratios[2].is_nan());
        assert_eq!((lo, hi), (vec![1.0, 0.0, 0.0], vec![0.0; 3]));
    }

    #[test]
    fn a_cut_arrow_points_to_the_kept_side_and_stays_in_the_frame() {
        let arrow = |x: f64, direction: &str, log: bool| {
            let mut layers = Vec::new();
            let cut = json!({"x": x, "direction": direction, "length_frac": 0.1});
            let spec = object(json!({"log_x": log}));
            push_cut_arrow(&mut layers, &spec, &cut, 0, (1.0, 101.0)).unwrap();
            let end = |arrow: &Value| (arrow.f64_at("x1").unwrap(), arrow.f64_at("x2").unwrap());
            layers.get(1).map(end)
        };
        assert_eq!(arrow(51.0, "right", false), Some((0.5, 0.6)));
        assert_eq!(arrow(51.0, "left", false), Some((0.5, 0.4)));
        assert_eq!(arrow(1.0, "left", false), Some((0.0, 0.01)));
        assert_eq!(arrow(1.0, "right", true), Some((0.0, 0.1)));
        assert_eq!(arrow(200.0, "right", false), None);
    }
}
