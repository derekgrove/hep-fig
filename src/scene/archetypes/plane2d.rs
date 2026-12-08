//! Semantic archetype 2: **`plane2d`** — 2D Parameter Planes, Exclusion Contours,
//! Heatmaps, Delaunay Maps & Multi-Experiment Overlays.
//!
//! Compiles directly into [`crate::scene::FigureSpec`] and renders exclusively via
//! [`crate::scene::draw`] with zero duplicated drawing code.

use serde_json::{json, Map, Value};

use crate::render::Canvas;
use crate::scene::{draw, FigureSpec};

use super::{
    build_legend_value, copy_figure_meta, copy_if_present, parse_f64_vec, parse_range,
    parse_root_object, push_annotations, push_arrows, push_hlines, push_hspans, push_vlines,
    push_vspans,
};

/// Strict valid JSON schema and minimal example for `hep-fig schema plane2d`.
pub const SCHEMA: &str = r##"{
  "command": "hep-fig plane2d <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] [--out PATH]",
  "description": "2D parameter plane, exclusion contours, heatmaps, Delaunay interpolated maps, forbidden wedges, zoomed insets, and multi-experiment sidebar overlays",
  "schema": {
    "experiment": "cms | atlas | lhcb | alice | dune | none (default: cms)",
    "status": "string (default: Preliminary)",
    "cms_label": "string",
    "lumi_label": "string",
    "header_left": "string",
    "header_right": "string",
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
    "x2_axis": {"title": "string", "range": ["min", "max"], "log": false},
    "y2_axis": {"title": "string", "range": ["min", "max"], "log": false},
    "grid": "bool | {x, y, minor_x, minor_y, style, color, width, alpha, over_heatmap}",
    "heatmap": {
      "x_edges": "number[] (regular grid x edges)",
      "y_edges": "number[] (regular grid y edges)",
      "values": "number[][] (regular grid z[iy][ix])",
      "scatter": "[[x, y, z], ...] (Delaunay scattered input)",
      "nx": 80,
      "ny": 80,
      "delaunay_log_z": "bool (optional)",
      "mask_zeros": false,
      "clip_polygon": "[[x, y], ...]",
      "rasterize": "auto | true | false"
    },
    "colorbar": {
      "show": true,
      "title": "string",
      "palette": "viridis | ylgnbu | plasma | rdbu | ...",
      "z_range": ["min", "max"],
      "log_z": false,
      "n_levels": 20,
      "z_levels": ["number"],
      "reversed": false,
      "custom_stops": "[[t, color], ...] | [color, ...]"
    },
    "iso_contours": [{"levels": ["number"], "smooth": true, "labels": true, "label_fmt": ".2g", "color": "#111111", "width": 1.8, "style": "solid", "legend_label": "string"}],
    "bands": [{"label": "string", "x": [], "y_lo": [], "y_hi": [], "y": [], "x_lo": [], "x_hi": [], "polygons": [], "even_odd": true, "color": "colour", "alpha": 0.30, "hatch": "///", "edge_color": "colour", "edge_style": "solid"}],
    "contours": [{
      "label": "string",
      "obs": "[[x,y], ...] | [[[x,y], ...]] | {x, y} | {segments}",
      "exp": "[[x,y], ...] | [[[x,y], ...]] | {x, y} | {segments}",
      "x": "number[] (standalone curve alternative)",
      "y": "number[] (standalone curve alternative)",
      "segments": "[[[x,y], ...]] (standalone curve alternative)",
      "color": "colour",
      "width": 2.2,
      "style": "solid",
      "exp_style": "dashed",
      "glow_alpha": 0.22,
      "zorder": 8.0,
      "legend_band_lines": "bool | {color, width, style}"
    }],
    "regions": [
      {"kind": "vspan", "x0": 80, "x1": 103.5, "color": "#BFC5CC", "alpha": 0.55, "text": "LEP2"},
      {"kind": "hspan", "y0": 0, "y1": 20, "color": "#E5E7EB", "alpha": 0.5},
      {"kind": "forbidden_wedge", "slope": 1.0, "intercept": 0.0, "side": "above", "hatch": "/", "color": "#EAECEE", "label": "m(#tilde{#chi}^{0}_{1}) > m(#tilde{#chi}^{0}_{2})"}
    ],
    "vlines": ["number | {x, label, color, style, width}"],
    "hlines": ["number | {y, label, color, style, width}"],
    "arrows": [{"x1": 0, "y1": 0, "x2": 1, "y2": 1, "coords": "data", "color": "#BD1F01", "text": "string", "box": true}],
    "annotations": [{"text": "string", "x": 0, "y": 0, "coords": "data | axes | ndc", "slope": 1.0, "color": "#333333"}],
    "inset": {"rect": [0.56, 0.08, 0.40, 0.34], "title": "Zoom", "x_range": ["min", "max"], "y_range": ["min", "max"]},
    "legend": {"pos": "auto | top-right | top-left | bottom-right | bottom-left | outside-right | none", "ncol": 1, "title": "string", "frame": true},
    "sidebar": {"side": "right", "width_frac": 0.34, "blocks": [{"kind": "style_key", "entries": []}, {"kind": "legend", "panel": 0}, {"kind": "note", "text": "string"}]}
  },
  "minimal_example": {
    "experiment": "atlas",
    "status": "Preliminary",
    "lumi_label": "#sqrt{s} = 13 TeV, 139 fb^{-1}",
    "x_title": "m(#tilde{#chi}^{0}_{2}) [GeV]",
    "y_title": "m(#tilde{#chi}^{0}_{1}) [GeV]",
    "x_range": [80, 320],
    "y_range": [60, 300],
    "regions": [
      {"kind": "forbidden_wedge", "slope": 1.0, "intercept": 0.0, "side": "above", "label": "m(#tilde{#chi}^{0}_{1}) > m(#tilde{#chi}^{0}_{2})"},
      {"kind": "vspan", "x0": 80, "x1": 103.5, "color": "#BFC5CC", "alpha": 0.55, "text": "LEP2"}
    ],
    "contours": [
      {
        "label": "ATLAS 2l soft",
        "color": "#0072B2",
        "obs": [[103.5, 100], [160, 150], [210, 170], [180, 120], [103.5, 65]],
        "exp": [[103.5, 100], [165, 155], [215, 168], [182, 118], [103.5, 65]]
      }
    ]
  }
}"##;

/// Parsed `plane2d` specification holding its compiled [`FigureSpec`].
#[derive(Debug, Clone)]
pub struct Plane2dSpec {
    pub figure: FigureSpec,
}

impl Plane2dSpec {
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

/// Compile a `plane2d` JSON string into a [`FigureSpec`].
pub fn compile_json(text: &str) -> Result<FigureSpec, String> {
    let v = parse_root_object(text, "plane2d")?;
    compile_value(&v)
}

/// Render a `plane2d` JSON string via [`crate::scene::draw`].
pub fn draw_json(text: &str) -> Result<Canvas, String> {
    let spec = compile_json(text)?;
    draw(&spec)
}

/// Compile a `plane2d` [`serde_json::Value`] into a [`FigureSpec`].
pub fn compile_value(v: &Value) -> Result<FigureSpec, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "plane2d spec must be a JSON object".to_string())?;

    let x_range = parse_range(obj.get("x_range"));
    let y_range = parse_range(obj.get("y_range"));
    let log_x = obj.get("log_x").and_then(Value::as_bool).unwrap_or(false);
    let log_y = obj.get("log_y").and_then(Value::as_bool).unwrap_or(false);

    // Estimate bounds `(xmin, xmax, ymin, ymax)` so `forbidden_wedge` works even when ranges are auto-inferred.
    let bounds = estimate_plane_bounds(obj, x_range, y_range);
    let mut main_layers = compile_plane_layers(obj, bounds, log_x, log_y)?;

    // Ensure panel isn't completely empty
    if main_layers.is_empty() && obj.get("heatmap").is_none() {
        return Err(
            "plane2d requires at least one of \"heatmap\", \"contours\", \"iso_contours\", \"bands\", or \"regions\""
                .into(),
        );
    }

    // Check whether sidebar claims panel 0's legend so we don't draw a duplicate inside-panel legend.
    let sidebar_claims_panel0 = obj
        .get("sidebar")
        .and_then(|s| s.get("blocks"))
        .and_then(Value::as_array)
        .is_some_and(|blks| {
            blks.iter().any(|b| {
                b.get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|k| k.eq_ignore_ascii_case("legend"))
                    && b.get("panel").and_then(Value::as_u64).unwrap_or(0) == 0
            })
        });

    let mut main_panel = Map::new();
    main_panel.insert("id".into(), json!("main"));
    if let Some(title) = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        main_panel.insert("title".into(), json!(title));
    }

    let mut x_axis = Map::new();
    if let Some(xt) = obj.get("x_title").and_then(Value::as_str) {
        x_axis.insert("title".into(), json!(xt));
    }
    if let Some((lo, hi)) = x_range {
        x_axis.insert("range".into(), json!([lo, hi]));
    }
    if log_x {
        x_axis.insert("log".into(), json!(true));
    }
    main_panel.insert("x_axis".into(), Value::Object(x_axis));

    let mut y_axis = Map::new();
    if let Some(yt) = obj.get("y_title").and_then(Value::as_str) {
        y_axis.insert("title".into(), json!(yt));
    }
    if let Some((lo, hi)) = y_range {
        y_axis.insert("range".into(), json!([lo, hi]));
    }
    if log_y {
        y_axis.insert("log".into(), json!(true));
    }
    main_panel.insert("y_axis".into(), Value::Object(y_axis));

    copy_if_present(
        &mut main_panel,
        obj,
        &["x2_axis", "y2_axis", "grid", "colorbar"],
    );

    if let Some(leg) = build_legend_value(obj) {
        main_panel.insert("legend".into(), leg);
    } else if sidebar_claims_panel0 {
        main_panel.insert("legend".into(), json!({ "pos": "none" }));
    }

    // Optional zoomed inset panel
    let mut panels: Vec<Value> = Vec::new();
    let inset_panel_opt = if let Some(ins_val) = obj.get("inset").filter(|x| !x.is_null()) {
        let ins_obj = ins_val
            .as_object()
            .ok_or_else(|| "plane2d \"inset\" must be a JSON object".to_string())?;
        let rect = ins_obj
            .get("rect")
            .cloned()
            .unwrap_or_else(|| json!([0.56, 0.08, 0.40, 0.34]));
        let ins_xr = parse_range(ins_obj.get("x_range")).or(x_range);
        let ins_yr = parse_range(ins_obj.get("y_range")).or(y_range);
        let ins_log_x = ins_obj
            .get("log_x")
            .and_then(Value::as_bool)
            .unwrap_or(log_x);
        let ins_log_y = ins_obj
            .get("log_y")
            .and_then(Value::as_bool)
            .unwrap_or(log_y);
        let ins_bounds = estimate_plane_bounds(ins_obj, ins_xr, ins_yr);

        let has_own_content = ins_obj.contains_key("layers")
            || ins_obj.contains_key("heatmap")
            || ins_obj.contains_key("contours")
            || ins_obj.contains_key("iso_contours")
            || ins_obj.contains_key("bands")
            || ins_obj.contains_key("regions");

        let ins_layers =
            if let Some(explicit_layers) = ins_obj.get("layers").and_then(Value::as_array) {
                explicit_layers.clone()
            } else if has_own_content {
                compile_plane_layers(ins_obj, ins_bounds, ins_log_x, ins_log_y)?
            } else {
                // Automatically mirror parent data layers into the zoomed inset (stripping legend labels & text).
                main_layers
                    .iter()
                    .filter(|l| {
                        !matches!(
                            l.get("kind").and_then(Value::as_str),
                            Some("annotation" | "arrow")
                        )
                    })
                    .map(|l| {
                        let mut c = l.clone();
                        if let Some(m) = c.as_object_mut() {
                            m.remove("label");
                            m.remove("legend_label");
                            m.remove("text");
                        }
                        c
                    })
                    .collect()
            };

        let mut ins_p = Map::new();
        ins_p.insert("id".into(), json!("inset"));
        ins_p.insert("inset".into(), json!({ "parent": 0, "rect": rect }));
        if let Some(t) = ins_obj
            .get("title")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            ins_p.insert("title".into(), json!(t));
        }
        let mut ix = Map::new();
        if let Some(xt) = ins_obj.get("x_title").and_then(Value::as_str) {
            ix.insert("title".into(), json!(xt));
        }
        if let Some((lo, hi)) = ins_xr {
            ix.insert("range".into(), json!([lo, hi]));
        }
        if ins_log_x {
            ix.insert("log".into(), json!(true));
        }
        ins_p.insert("x_axis".into(), Value::Object(ix));

        let mut iy = Map::new();
        if let Some(yt) = ins_obj.get("y_title").and_then(Value::as_str) {
            iy.insert("title".into(), json!(yt));
        }
        if let Some((lo, hi)) = ins_yr {
            iy.insert("range".into(), json!([lo, hi]));
        }
        if ins_log_y {
            iy.insert("log".into(), json!(true));
        }
        ins_p.insert("y_axis".into(), Value::Object(iy));

        if let Some(g) = ins_obj.get("grid").filter(|x| !x.is_null()) {
            ins_p.insert("grid".into(), g.clone());
        } else {
            ins_p.insert("grid".into(), json!({ "x": true, "y": true }));
        }
        if let Some(cb) = ins_obj.get("colorbar").filter(|x| !x.is_null()) {
            ins_p.insert("colorbar".into(), cb.clone());
        } else if let Some(parent_cb) = obj.get("colorbar").filter(|x| !x.is_null()) {
            // Preserve identical colour mapping in mirrored heatmap insets without drawing a second colorbar.
            if let Some(mut cm) = parent_cb.as_object().cloned() {
                cm.insert("show".into(), json!(false));
                ins_p.insert("colorbar".into(), Value::Object(cm));
            }
        }
        ins_p.insert(
            "legend".into(),
            ins_obj
                .get("legend")
                .filter(|x| !x.is_null())
                .cloned()
                .unwrap_or_else(|| json!({ "pos": "none" })),
        );
        ins_p.insert("layers".into(), Value::Array(ins_layers));
        Some(Value::Object(ins_p))
    } else {
        None
    };

    main_panel.insert(
        "layers".into(),
        Value::Array(std::mem::take(&mut main_layers)),
    );
    panels.push(Value::Object(main_panel));
    if let Some(ins) = inset_panel_opt {
        panels.push(ins);
    }

    let mut fig = Map::new();
    copy_figure_meta(&mut fig, obj);
    fig.insert("layout".into(), json!({ "kind": "single" }));
    if let Some(sb) = obj.get("sidebar").filter(|x| !x.is_null()) {
        fig.insert("sidebar".into(), sb.clone());
    }
    fig.insert("panels".into(), Value::Array(panels));

    FigureSpec::from_value(&Value::Object(fig))
}

fn compile_plane_layers(
    obj: &Map<String, Value>,
    bounds: (f64, f64, f64, f64),
    log_x: bool,
    log_y: bool,
) -> Result<Vec<Value>, String> {
    let mut layers: Vec<Value> = Vec::new();

    // 1. Optional heatmap (regular grid OR Delaunay scatter)
    if let Some(hv) = obj.get("heatmap").filter(|x| !x.is_null()) {
        let h_obj = hv
            .as_object()
            .ok_or_else(|| "plane2d \"heatmap\" must be a JSON object".to_string())?;
        let mut hm = h_obj.clone();
        hm.insert("kind".into(), json!("heatmap"));
        hm.entry("zorder").or_insert_with(|| json!(1.0));
        layers.push(Value::Object(hm));
    }

    // 2. Regions (`vspan`, `hspan`, `forbidden_wedge`) — array or object, plus top-level shortcuts
    if let Some(rv) = obj.get("regions").filter(|x| !x.is_null()) {
        if let Some(arr) = rv.as_array() {
            for (ri, item) in arr.iter().enumerate() {
                compile_region_entry(item, ri, &mut layers, bounds, log_x, log_y)?;
            }
        } else if let Some(rmap) = rv.as_object() {
            if let Some(vs) = rmap.get("vspan").filter(|x| !x.is_null()) {
                compile_vspan_obj(vs, "regions.vspan", &mut layers)?;
            }
            push_vspans(&mut layers, rmap.get("vspans"), 2.2)?;
            if let Some(hs) = rmap.get("hspan").filter(|x| !x.is_null()) {
                compile_hspan_obj(hs, "regions.hspan", &mut layers)?;
            }
            push_hspans(&mut layers, rmap.get("hspans"), 2.2)?;
            if let Some(fw) = rmap.get("forbidden_wedge").filter(|x| !x.is_null()) {
                compile_forbidden_wedge(
                    fw,
                    "regions.forbidden_wedge",
                    &mut layers,
                    bounds,
                    log_x,
                    log_y,
                )?;
            }
            if let Some(arr) = rmap.get("forbidden_wedges").and_then(Value::as_array) {
                for (wi, wv) in arr.iter().enumerate() {
                    compile_forbidden_wedge(
                        wv,
                        &format!("regions.forbidden_wedges[{wi}]"),
                        &mut layers,
                        bounds,
                        log_x,
                        log_y,
                    )?;
                }
            }
        } else {
            return Err("plane2d \"regions\" must be an array or object".into());
        }
    }
    push_vspans(&mut layers, obj.get("vspans"), 2.2)?;
    push_hspans(&mut layers, obj.get("hspans"), 2.2)?;
    if let Some(fw) = obj.get("forbidden_wedge").filter(|x| !x.is_null()) {
        compile_forbidden_wedge(fw, "forbidden_wedge", &mut layers, bounds, log_x, log_y)?;
    }

    // 3. Bands (filled/hatched ribbons or multi-ring even-odd polygons)
    if let Some(arr) = obj.get("bands").and_then(Value::as_array) {
        for (bi, bv) in arr.iter().enumerate() {
            let b_obj = bv
                .as_object()
                .ok_or_else(|| format!("plane2d bands[{bi}] must be a JSON object"))?;
            let mut layer = b_obj.clone();
            layer.insert("kind".into(), json!("band"));
            layer.entry("zorder").or_insert_with(|| json!(3.0));
            layers.push(Value::Object(layer));
        }
    }

    // 4. Iso-contours (`iso_contours` -> `LayerKind::Contours`)
    if let Some(arr) = obj.get("iso_contours").and_then(Value::as_array) {
        for (ci, cv) in arr.iter().enumerate() {
            let c_obj = cv
                .as_object()
                .ok_or_else(|| format!("plane2d iso_contours[{ci}] must be a JSON object"))?;
            let mut layer = c_obj.clone();
            layer.insert("kind".into(), json!("contours"));
            layer.entry("zorder").or_insert_with(|| json!(6.0));
            if !layer.contains_key("values") {
                layer.entry("from_heatmap").or_insert_with(|| json!(true));
            }
            layers.push(Value::Object(layer));
        }
    }

    // 5. Explicit contour curves OR paired `{label, obs, exp, ...}` multi-experiment entries
    if let Some(arr) = obj.get("contours").and_then(Value::as_array) {
        for (ci, cv) in arr.iter().enumerate() {
            let c_obj = cv
                .as_object()
                .ok_or_else(|| format!("plane2d contours[{ci}] must be a JSON object"))?;
            let has_obs = c_obj.get("obs").is_some_and(|x| !x.is_null());
            let has_exp = c_obj.get("exp").is_some_and(|x| !x.is_null());
            let base_z = c_obj.get("zorder").and_then(Value::as_f64).unwrap_or(8.0);
            let width = c_obj.get("width").and_then(Value::as_f64).unwrap_or(2.2);

            if has_obs || has_exp {
                // Paired observed / expected contour curves
                if let Some(exp_v) = c_obj.get("exp").filter(|x| !x.is_null()) {
                    let mut exp_layer = Map::new();
                    exp_layer.insert("kind".into(), json!("curve"));
                    attach_curve_geometry(&mut exp_layer, exp_v, &format!("contours[{ci}].exp"))?;
                    exp_layer.insert("zorder".into(), json!(base_z - 0.1));
                    exp_layer.insert(
                        "style".into(),
                        c_obj
                            .get("exp_style")
                            .cloned()
                            .unwrap_or_else(|| json!("dashed")),
                    );
                    exp_layer.insert(
                        "width".into(),
                        c_obj
                            .get("exp_width")
                            .cloned()
                            .unwrap_or_else(|| json!((width * 0.85).max(1.2))),
                    );
                    copy_if_present(&mut exp_layer, c_obj, &["color", "alpha", "round"]);
                    if !has_obs {
                        copy_if_present(
                            &mut exp_layer,
                            c_obj,
                            &[
                                "label",
                                "glow_alpha",
                                "glow_width",
                                "legend_band_lines",
                                "legend_fill",
                            ],
                        );
                    } else if let Some(el) = c_obj.get("exp_label").filter(|x| !x.is_null()) {
                        exp_layer.insert("label".into(), el.clone());
                    }
                    layers.push(Value::Object(exp_layer));
                }

                if let Some(obs_v) = c_obj.get("obs").filter(|x| !x.is_null()) {
                    let mut obs_layer = Map::new();
                    obs_layer.insert("kind".into(), json!("curve"));
                    attach_curve_geometry(&mut obs_layer, obs_v, &format!("contours[{ci}].obs"))?;
                    obs_layer.insert("zorder".into(), json!(base_z));
                    obs_layer.insert(
                        "style".into(),
                        c_obj
                            .get("style")
                            .cloned()
                            .unwrap_or_else(|| json!("solid")),
                    );
                    obs_layer.insert("width".into(), json!(width));
                    copy_if_present(
                        &mut obs_layer,
                        c_obj,
                        &[
                            "label",
                            "color",
                            "alpha",
                            "round",
                            "glow_alpha",
                            "glow_width",
                            "marker",
                            "marker_size",
                            "marker_edge",
                            "clip_markers",
                            "legend_band_lines",
                            "legend_fill",
                        ],
                    );
                    if let Some(ol) = c_obj.get("obs_label").filter(|x| !x.is_null()) {
                        obs_layer.insert("label".into(), ol.clone());
                    }
                    layers.push(Value::Object(obs_layer));
                }
            } else {
                // Standalone curve contour (`x`/`y` or `segments`)
                let mut layer = c_obj.clone();
                layer.insert("kind".into(), json!("curve"));
                layer.entry("zorder").or_insert_with(|| json!(base_z));
                layers.push(Value::Object(layer));
            }
        }
    }

    // 6. Reference lines, arrows, annotations
    push_vlines(&mut layers, obj.get("vlines"), 7.0)?;
    push_hlines(&mut layers, obj.get("hlines"), 7.0)?;
    push_arrows(&mut layers, obj.get("arrows"), 12.0)?;
    push_annotations(&mut layers, obj.get("annotations"), 14.0)?;

    Ok(layers)
}

fn attach_curve_geometry(
    dst: &mut Map<String, Value>,
    geom: &Value,
    ctx: &str,
) -> Result<(), String> {
    if let Some(gobj) = geom.as_object() {
        if let Some(segs) = gobj.get("segments") {
            dst.insert("segments".into(), segs.clone());
            return Ok(());
        }
        if let (Some(x), Some(y)) = (gobj.get("x"), gobj.get("y")) {
            dst.insert("x".into(), x.clone());
            dst.insert("y".into(), y.clone());
            return Ok(());
        }
        return Err(format!(
            "{ctx}: object must contain \"x\"/\"y\" or \"segments\""
        ));
    }
    if let Some(arr) = geom.as_array() {
        if arr.is_empty() {
            dst.insert("segments".into(), json!([]));
            return Ok(());
        }
        let first_is_point = arr[0]
            .as_array()
            .and_then(|p| p.first())
            .is_some_and(Value::is_number);
        if first_is_point {
            dst.insert(
                "segments".into(),
                Value::Array(vec![Value::Array(arr.clone())]),
            );
        } else {
            dst.insert("segments".into(), Value::Array(arr.clone()));
        }
        return Ok(());
    }
    Err(format!(
        "{ctx}: expected [[x, y], ...], [[[x, y], ...]], or {{\"x\", \"y\"}}"
    ))
}

fn compile_region_entry(
    item: &Value,
    idx: usize,
    layers: &mut Vec<Value>,
    bounds: (f64, f64, f64, f64),
    log_x: bool,
    log_y: bool,
) -> Result<(), String> {
    let r_obj = item
        .as_object()
        .ok_or_else(|| format!("regions[{idx}] must be a JSON object"))?;
    // Support wrapper keys `{"vspan": {...}}`, `{"hspan": {...}}`, `{"forbidden_wedge": {...}}`
    if let Some(vs) = r_obj.get("vspan").filter(|x| !x.is_null()) {
        return compile_vspan_obj(vs, &format!("regions[{idx}].vspan"), layers);
    }
    if let Some(hs) = r_obj.get("hspan").filter(|x| !x.is_null()) {
        return compile_hspan_obj(hs, &format!("regions[{idx}].hspan"), layers);
    }
    if let Some(fw) = r_obj.get("forbidden_wedge").filter(|x| !x.is_null()) {
        return compile_forbidden_wedge(
            fw,
            &format!("regions[{idx}].forbidden_wedge"),
            layers,
            bounds,
            log_x,
            log_y,
        );
    }
    let kind = r_obj
        .get("kind")
        .or_else(|| r_obj.get("type"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase());
    match kind.as_deref() {
        Some("vspan") => compile_vspan_obj(item, &format!("regions[{idx}]"), layers),
        Some("hspan") => compile_hspan_obj(item, &format!("regions[{idx}]"), layers),
        Some("forbidden_wedge" | "wedge" | "forbidden") => compile_forbidden_wedge(
            item,
            &format!("regions[{idx}]"),
            layers,
            bounds,
            log_x,
            log_y,
        ),
        None if r_obj.contains_key("x0") && r_obj.contains_key("x1") => {
            compile_vspan_obj(item, &format!("regions[{idx}]"), layers)
        }
        None if r_obj.contains_key("y0") && r_obj.contains_key("y1") => {
            compile_hspan_obj(item, &format!("regions[{idx}]"), layers)
        }
        None if r_obj.contains_key("slope") || r_obj.contains_key("intercept") => {
            compile_forbidden_wedge(
                item,
                &format!("regions[{idx}]"),
                layers,
                bounds,
                log_x,
                log_y,
            )
        }
        other => Err(format!(
            "regions[{idx}]: unknown region kind {:?} (use vspan, hspan, or forbidden_wedge)",
            other
        )),
    }
}

fn compile_vspan_obj(v: &Value, ctx: &str, layers: &mut Vec<Value>) -> Result<(), String> {
    let src = v
        .as_object()
        .ok_or_else(|| format!("{ctx} must be an object"))?;
    let mut obj = src.clone();
    obj.insert("kind".into(), json!("vspan"));
    obj.entry("zorder").or_insert_with(|| json!(2.5));
    layers.push(Value::Object(obj));
    Ok(())
}

fn compile_hspan_obj(v: &Value, ctx: &str, layers: &mut Vec<Value>) -> Result<(), String> {
    let src = v
        .as_object()
        .ok_or_else(|| format!("{ctx} must be an object"))?;
    let mut obj = src.clone();
    obj.insert("kind".into(), json!("hspan"));
    obj.entry("zorder").or_insert_with(|| json!(2.5));
    layers.push(Value::Object(obj));
    Ok(())
}

type PointList = Vec<(f64, f64)>;

/// Clip rectangle `[xmin, xmax] x [ymin, ymax]` against the linear half-plane
/// `y >= slope * x + intercept` (when `above == true`) or `y <= slope * x + intercept` (`above == false`)
/// using exact Sutherland–Hodgman polygon clipping.
fn clip_rect_half_plane(
    xmin: f64,
    xmax: f64,
    ymin: f64,
    ymax: f64,
    slope: f64,
    intercept: f64,
    above: bool,
) -> (PointList, PointList) {
    let rect = [(xmin, ymin), (xmax, ymin), (xmax, ymax), (xmin, ymax)];
    let eval = |p: (f64, f64)| -> f64 {
        let d = p.1 - (slope * p.0 + intercept);
        if above {
            d
        } else {
            -d
        }
    };
    let mut out = Vec::new();
    let mut boundary_pts = Vec::new();
    let n = rect.len();
    for i in 0..n {
        let a = rect[i];
        let b = rect[(i + 1) % n];
        let fa = eval(a);
        let fb = eval(b);
        let a_in = fa >= -1e-12;
        let b_in = fb >= -1e-12;
        if fa.abs() <= 1e-12 {
            boundary_pts.push(a);
        }
        if a_in && b_in {
            out.push(b);
        } else if a_in && !b_in {
            let t = fa / (fa - fb);
            let inter = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
            out.push(inter);
            boundary_pts.push(inter);
        } else if !a_in && b_in {
            let t = fa / (fa - fb);
            let inter = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
            out.push(inter);
            boundary_pts.push(inter);
            out.push(b);
        }
    }
    // Deduplicate near-identical boundary points
    let mut uniq_bnd: Vec<(f64, f64)> = Vec::new();
    for p in boundary_pts {
        if !uniq_bnd.iter().any(|q| (p.0 - q.0).hypot(p.1 - q.1) < 1e-9) {
            uniq_bnd.push(p);
        }
    }
    (out, uniq_bnd)
}

fn compile_forbidden_wedge(
    v: &Value,
    ctx: &str,
    layers: &mut Vec<Value>,
    bounds: (f64, f64, f64, f64),
    log_x: bool,
    log_y: bool,
) -> Result<(), String> {
    let src = v
        .as_object()
        .ok_or_else(|| format!("{ctx} must be an object"))?;
    let slope = src.get("slope").and_then(Value::as_f64).unwrap_or(1.0);
    let intercept = src.get("intercept").and_then(Value::as_f64).unwrap_or(0.0);
    let side = src
        .get("side")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "above".into());
    let above = !matches!(side.as_str(), "below" | "lower" | "bottom" | "right");
    let (xmin, xmax, ymin, ymax) = bounds;

    let (poly, bnd) = clip_rect_half_plane(xmin, xmax, ymin, ymax, slope, intercept, above);
    if poly.len() < 3 {
        return Ok(());
    }

    let poly_json: Vec<Value> = poly.iter().map(|&(x, y)| json!([x, y])).collect();
    let mut band = Map::new();
    band.insert("kind".into(), json!("band"));
    band.insert(
        "zorder".into(),
        src.get("zorder").cloned().unwrap_or_else(|| json!(1.5)),
    );
    band.insert(
        "polygons".into(),
        Value::Array(vec![Value::Array(poly_json)]),
    );
    band.insert(
        "color".into(),
        src.get("color")
            .cloned()
            .unwrap_or_else(|| json!("#EAECEE")),
    );
    band.insert(
        "alpha".into(),
        src.get("alpha").cloned().unwrap_or_else(|| json!(0.55)),
    );
    band.insert(
        "hatch".into(),
        src.get("hatch").cloned().unwrap_or_else(|| json!("/")),
    );
    band.insert(
        "hatch_color".into(),
        src.get("hatch_color")
            .cloned()
            .unwrap_or_else(|| json!("#B5BCC4")),
    );
    band.insert(
        "edge_color".into(),
        src.get("edge_color")
            .cloned()
            .unwrap_or_else(|| json!("#666666")),
    );
    band.insert(
        "edge_style".into(),
        src.get("edge_style")
            .cloned()
            .unwrap_or_else(|| json!("dashed")),
    );
    band.insert(
        "edge_width".into(),
        src.get("edge_width").cloned().unwrap_or_else(|| json!(1.3)),
    );
    if let Some(leg_lbl) = src
        .get("legend_label")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        band.insert("label".into(), json!(leg_lbl));
    }
    layers.push(Value::Object(band));

    // Place slanted text label cleanly along the diagonal boundary line when `text` or `label` is set.
    let diag_text = src
        .get("text")
        .or_else(|| src.get("label"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    if let Some(txt) = diag_text {
        let (ax, ay) = if let (Some(tx), Some(ty)) = (
            src.get("text_x").and_then(Value::as_f64),
            src.get("text_y").and_then(Value::as_f64),
        ) {
            (tx, ty)
        } else if bnd.len() >= 2 {
            let (p0, p1) = if bnd[0].0 <= bnd[1].0 {
                (bnd[0], bnd[1])
            } else {
                (bnd[1], bnd[0])
            };
            let mx = if log_x && p0.0 > 0.0 && p1.0 > 0.0 {
                (p0.0 * p1.0).sqrt()
            } else {
                0.5 * (p0.0 + p1.0)
            };
            let my_line = slope * mx + intercept;
            if log_y && ymin > 0.0 && ymax > ymin && my_line > 0.0 {
                let factor = (ymax / ymin).powf(0.032);
                let my = if above {
                    my_line * factor
                } else {
                    my_line / factor
                };
                (mx, my)
            } else if !log_x && (xmax - xmin).abs() > 1e-9 && (ymax - ymin).abs() > 1e-9 {
                // Offset perpendicularly into the wedge in normalized plot space so steep diagonals
                // keep uniform visual clearance from the dashed boundary line.
                let span_x = (xmax - xmin).abs();
                let span_y = (ymax - ymin).abs();
                let du = (p1.0 - p0.0) / span_x;
                let dv = (p1.1 - p0.1) / span_y;
                let len = du.hypot(dv).max(1e-9);
                let sign = if above { 1.0 } else { -1.0 };
                let perp = 0.024;
                let nx = (mx - sign * perp * (dv / len) * span_x)
                    .clamp(xmin + 0.02 * span_x, xmax - 0.02 * span_x);
                let ny = (my_line + sign * perp * (du / len) * span_y)
                    .clamp(ymin + 0.02 * span_y, ymax - 0.02 * span_y);
                (nx, ny)
            } else {
                let dy = 0.028 * (ymax - ymin).abs();
                let my = if above { my_line + dy } else { my_line - dy };
                (mx, my)
            }
        } else {
            (0.5 * (xmin + xmax), 0.5 * (ymin + ymax))
        };
        let mut ann = Map::new();
        ann.insert("kind".into(), json!("annotation"));
        ann.insert("zorder".into(), json!(2.0));
        ann.insert("text".into(), json!(txt));
        ann.insert("x".into(), json!(ax));
        ann.insert("y".into(), json!(ay));
        ann.insert("coords".into(), json!("data"));
        ann.insert("slope".into(), json!(slope));
        ann.insert(
            "color".into(),
            src.get("text_color")
                .cloned()
                .unwrap_or_else(|| json!("#333333")),
        );
        ann.insert(
            "size".into(),
            src.get("text_size")
                .cloned()
                .unwrap_or_else(|| json!(0.027)),
        );
        ann.insert(
            "align".into(),
            json!(if above { "bottom-center" } else { "top-center" }),
        );
        ann.insert(
            "bg".into(),
            src.get("bg").cloned().unwrap_or_else(|| json!("#FFFFFF")),
        );
        ann.insert(
            "bg_alpha".into(),
            src.get("bg_alpha").cloned().unwrap_or_else(|| json!(0.80)),
        );
        ann.insert("clip".into(), json!(true));
        layers.push(Value::Object(ann));
    }

    Ok(())
}

/// Infer approximate `(xmin, xmax, ymin, ymax)` from explicit ranges or plane data for half-plane clipping.
fn estimate_plane_bounds(
    obj: &Map<String, Value>,
    x_range: Option<(f64, f64)>,
    y_range: Option<(f64, f64)>,
) -> (f64, f64, f64, f64) {
    if let (Some(xr), Some(yr)) = (x_range, y_range) {
        return (xr.0, xr.1, yr.0, yr.1);
    }
    struct Bounds {
        xmin: f64,
        xmax: f64,
        ymin: f64,
        ymax: f64,
    }
    impl Bounds {
        fn push_x(&mut self, v: f64) {
            if v.is_finite() {
                self.xmin = self.xmin.min(v);
                self.xmax = self.xmax.max(v);
            }
        }
        fn push_y(&mut self, v: f64) {
            if v.is_finite() {
                self.ymin = self.ymin.min(v);
                self.ymax = self.ymax.max(v);
            }
        }
        fn scan_pts(&mut self, v: &Value) {
            if let Some(a) = v.as_array() {
                for el in a {
                    if let Some(pair) = el.as_array() {
                        if pair.len() >= 2 && pair[0].is_number() && pair[1].is_number() {
                            self.push_x(pair[0].as_f64().unwrap());
                            self.push_y(pair[1].as_f64().unwrap());
                        } else {
                            for sub in pair {
                                if let Some(p) = sub.as_array() {
                                    if let (Some(x), Some(y)) = (
                                        p.first().and_then(Value::as_f64),
                                        p.get(1).and_then(Value::as_f64),
                                    ) {
                                        self.push_x(x);
                                        self.push_y(y);
                                    }
                                }
                            }
                        }
                    }
                }
            } else if let Some(m) = v.as_object() {
                if let Some(xs) = m.get("x").and_then(|x| parse_f64_vec(x, "x").ok()) {
                    for x in xs {
                        self.push_x(x);
                    }
                }
                if let Some(ys) = m.get("y").and_then(|y| parse_f64_vec(y, "y").ok()) {
                    for y in ys {
                        self.push_y(y);
                    }
                }
                if let Some(segs) = m.get("segments").and_then(Value::as_array) {
                    for s in segs {
                        if let Some(pts) = s.as_array() {
                            for p in pts {
                                if let Some(pair) = p.as_array() {
                                    if let (Some(x), Some(y)) = (
                                        pair.first().and_then(Value::as_f64),
                                        pair.get(1).and_then(Value::as_f64),
                                    ) {
                                        self.push_x(x);
                                        self.push_y(y);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut b = Bounds {
        xmin: f64::INFINITY,
        xmax: f64::NEG_INFINITY,
        ymin: f64::INFINITY,
        ymax: f64::NEG_INFINITY,
    };

    if let Some(hm) = obj.get("heatmap").and_then(Value::as_object) {
        if let Some(xe) = hm
            .get("x_edges")
            .and_then(|v| parse_f64_vec(v, "x_edges").ok())
        {
            for v in xe {
                b.push_x(v);
            }
        }
        if let Some(ye) = hm
            .get("y_edges")
            .and_then(|v| parse_f64_vec(v, "y_edges").ok())
        {
            for v in ye {
                b.push_y(v);
            }
        }
        if let Some(sc) = hm.get("scatter").and_then(Value::as_array) {
            for item in sc {
                if let Some(a) = item.as_array() {
                    if let Some(x) = a.first().and_then(Value::as_f64) {
                        b.push_x(x);
                    }
                    if let Some(y) = a.get(1).and_then(Value::as_f64) {
                        b.push_y(y);
                    }
                }
            }
        }
    }

    if let Some(arr) = obj.get("contours").and_then(Value::as_array) {
        for c in arr {
            b.scan_pts(c);
            if let Some(o) = c.get("obs") {
                b.scan_pts(o);
            }
            if let Some(e) = c.get("exp") {
                b.scan_pts(e);
            }
        }
    }
    if let Some(arr) = obj.get("bands").and_then(Value::as_array) {
        for band in arr {
            if let Some(m) = band.as_object() {
                for k in ["x", "x_lo", "x_hi"] {
                    if let Some(vs) = m.get(k).and_then(|v| parse_f64_vec(v, k).ok()) {
                        for v in vs {
                            b.push_x(v);
                        }
                    }
                }
                for k in ["y", "y_lo", "y_hi"] {
                    if let Some(vs) = m.get(k).and_then(|v| parse_f64_vec(v, k).ok()) {
                        for v in vs {
                            b.push_y(v);
                        }
                    }
                }
                if let Some(polys) = m.get("polygons") {
                    b.scan_pts(polys);
                }
            }
        }
    }

    let (x0, x1) = x_range.unwrap_or_else(|| {
        if b.xmin.is_finite() && b.xmax.is_finite() && b.xmax > b.xmin {
            (b.xmin, b.xmax)
        } else {
            (0.0, 1.0)
        }
    });
    let (y0, y1) = y_range.unwrap_or_else(|| {
        if b.ymin.is_finite() && b.ymax.is_finite() && b.ymax > b.ymin {
            (b.ymin, b.ymax)
        } else {
            (0.0, 1.0)
        }
    });
    (x0, x1, y0, y1)
}
