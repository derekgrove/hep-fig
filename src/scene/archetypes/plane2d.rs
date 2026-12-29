//! Semantic archetype 2: **`plane2d`** — 2D Parameter Planes, Exclusion Contours,
//! Heatmaps, Delaunay Maps & Multi-Experiment Overlays.
//!
//! Compiles directly into [`crate::scene::FigureSpec`] and renders exclusively via
//! [`crate::scene::draw`] with zero duplicated drawing code.

use serde_json::{json, Value};

use crate::json::Fields as _;
use crate::render::Canvas;
use crate::scene::fields::{number_list, number_pair, SceneFields as _};
use crate::scene::{draw, FigureSpec};

use super::{
    as_layer, as_object, axis, copy_if_present, field_or, figure_fields, legend_value, list,
    object, panel, push_layers, push_lines, single_figure, Object,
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

entry_points!(Plane2dSpec, "plane2d");

fn compile(spec: &Object) -> Result<FigureSpec, String> {
    let plane = Plane::new(spec, None);
    let layers = plane.layers()?;
    if layers.is_empty() && !spec.contains_key("heatmap") {
        return Err(
            "plane2d requires at least one of \"heatmap\", \"contours\", \"iso_contours\", \"bands\", or \"regions\""
                .into(),
        );
    }
    let inset = spec
        .given("inset")
        .map(|inset| inset_panel(&plane, inset, &layers))
        .transpose()?;

    // A sidebar legend replaces the in-panel legend.
    let sidebar_blocks = spec.get("sidebar").and_then(|s| s.array_at("blocks"));
    let has_sidebar_legend = sidebar_blocks.into_iter().flatten().any(|block| {
        block
            .str_at("kind")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("legend"))
            && block.count_at("panel").unwrap_or(0) == 0
    });
    let legend = legend_value(spec).or_else(|| has_sidebar_legend.then(|| json!({"pos": "none"})));
    let main = panel(
        json!({
            "id": "main",
            "title": spec.get("title"),
            "x_axis": plane.x_axis(),
            "y_axis": plane.y_axis(),
            "x2_axis": spec.get("x2_axis"),
            "y2_axis": spec.get("y2_axis"),
            "grid": spec.get("grid"),
            "colorbar": spec.get("colorbar"),
            "legend": legend,
        }),
        layers,
    );
    let mut figure = figure_fields(spec);
    copy_if_present(&mut figure, spec, &["sidebar"]);
    single_figure(figure, [main].into_iter().chain(inset).collect())
}

/// Compiles a zoomed inset panel, inheriting layers from the main panel if it defines none.
fn inset_panel(main: &Plane, inset: &Value, main_layers: &[Value]) -> Result<Value, String> {
    let spec = as_object(inset, format_args!("plane2d \"inset\""))?;
    let plane = Plane::new(spec, Some(main));
    let own_content = [
        "layers",
        "heatmap",
        "contours",
        "iso_contours",
        "bands",
        "regions",
    ];
    let layers = if let Some(layers) = spec.array_at("layers") {
        layers.clone()
    } else if own_content.iter().any(|key| spec.contains_key(*key)) {
        plane.layers()?
    } else {
        let mut layers = main_layers.to_vec();
        layers.retain(|layer| !matches!(layer.str_at("kind"), Some("annotation" | "arrow")));
        for layer in layers.iter_mut().filter_map(Value::as_object_mut) {
            for text in ["label", "legend_label", "text"] {
                layer.remove(text);
            }
        }
        layers
    };
    // Share the main panel's color scale so the inset matches the main color bar.
    let main_colorbar = || {
        let mut colorbar = main.spec.get("colorbar")?.as_object()?.clone();
        colorbar.insert("show".into(), json!(false));
        Some(Value::Object(colorbar))
    };
    Ok(panel(
        json!({
            "id": "inset",
            "inset": {"parent": 0, "rect": field_or(spec, "rect", json!([0.56, 0.08, 0.40, 0.34]))},
            "title": spec.get("title"),
            "x_axis": plane.x_axis(),
            "y_axis": plane.y_axis(),
            "grid": spec.given("grid").unwrap_or(&json!({"x": true, "y": true})),
            "colorbar": spec.given("colorbar").cloned().or_else(main_colorbar),
            "legend": spec.given("legend").unwrap_or(&json!({"pos": "none"})),
        }),
        layers,
    ))
}

/// Compiled layers and resolved `(x_range, y_range)` for a 2D plane panel.
struct Plane<'a> {
    spec: &'a Object,
    x_range: Option<(f64, f64)>,
    y_range: Option<(f64, f64)>,
    log_x: bool,
    log_y: bool,
    /// Resolved x and y bounds (explicit or inferred from layer coordinates).
    bounds: [(f64, f64); 2],
}

impl<'a> Plane<'a> {
    /// Compiles a 2D plane panel, inheriting missing ranges and scales from `parent`.
    fn new(spec: &'a Object, parent: Option<&Plane>) -> Self {
        let x_range = spec.range_at("x_range").or_else(|| parent?.x_range);
        let y_range = spec.range_at("y_range").or_else(|| parent?.y_range);
        let log = |key: &str, parents: Option<bool>| spec.bool_at(key).or(parents).unwrap_or(false);
        let bounds = match (x_range, y_range) {
            (Some(x), Some(y)) => [x, y],
            _ => {
                let extents = Extents::of(spec);
                [
                    x_range.unwrap_or_else(|| extents.x.range()),
                    y_range.unwrap_or_else(|| extents.y.range()),
                ]
            }
        };
        Plane {
            spec,
            x_range,
            y_range,
            log_x: log("log_x", parent.map(|p| p.log_x)),
            log_y: log("log_y", parent.map(|p| p.log_y)),
            bounds,
        }
    }

    fn x_axis(&self) -> Object {
        axis(self.spec.str_at("x_title"), self.x_range, self.log_x)
    }

    fn y_axis(&self) -> Object {
        axis(self.spec.str_at("y_title"), self.y_range, self.log_y)
    }

    fn layers(&self) -> Result<Vec<Value>, String> {
        let spec = self.spec;
        let mut layers: Vec<Value> = Vec::new();
        if let Some(heatmap) = spec.given("heatmap") {
            let heatmap = as_object(heatmap, format_args!("plane2d \"heatmap\""))?;
            layers.push(as_layer(heatmap, "heatmap", 1.0).into());
        }
        self.push_regions(&mut layers)?;
        for (i, item) in list(spec, "bands").iter().enumerate() {
            let band = as_object(item, format_args!("plane2d bands[{i}]"))?;
            layers.push(as_layer(band, "band", 3.0).into());
        }
        for (i, item) in list(spec, "iso_contours").iter().enumerate() {
            let contours = as_object(item, format_args!("plane2d iso_contours[{i}]"))?;
            let mut layer = as_layer(contours, "contours", 6.0);
            if !layer.contains_key("values") {
                layer.entry("from_heatmap").or_insert_with(|| json!(true));
            }
            layers.push(layer.into());
        }
        for (i, item) in list(spec, "contours").iter().enumerate() {
            push_contour(&mut layers, item, i)?;
        }
        push_lines(&mut layers, spec, 7.0)?;
        push_layers(&mut layers, spec, "", "arrows", "arrow", 12.0)?;
        push_layers(&mut layers, spec, "", "annotations", "annotation", 14.0)?;
        Ok(layers)
    }

    /// Appends shaded regions from `regions` (array or keyed object) and sibling region keys.
    fn push_regions(&self, layers: &mut Vec<Value>) -> Result<(), String> {
        let spec = self.spec;
        match spec.given("regions") {
            None => {}
            Some(Value::Array(regions)) => {
                for (i, region) in regions.iter().enumerate() {
                    self.push_listed_region(layers, region, i)?;
                }
            }
            Some(Value::Object(regions)) => {
                for (kind, several) in [("vspan", "vspans"), ("hspan", "hspans")] {
                    if let Some(span) = regions.given(kind) {
                        self.push_region(layers, kind, span, &format!("regions.{kind}"))?;
                    }
                    push_layers(layers, regions, "", several, kind, 2.2)?;
                }
                if let Some(wedge) = regions.given(WEDGE) {
                    self.push_region(layers, WEDGE, wedge, "regions.forbidden_wedge")?;
                }
                for (i, wedge) in list(regions, "forbidden_wedges").iter().enumerate() {
                    let name = format!("regions.forbidden_wedges[{i}]");
                    self.push_region(layers, WEDGE, wedge, &name)?;
                }
            }
            Some(_) => return Err("plane2d \"regions\" must be an array or object".into()),
        }
        push_layers(layers, spec, "", "vspans", "vspan", 2.2)?;
        push_layers(layers, spec, "", "hspans", "hspan", 2.2)?;
        if let Some(wedge) = spec.given(WEDGE) {
            self.push_region(layers, WEDGE, wedge, WEDGE)?;
        }
        Ok(())
    }

    /// Appends one entry from `regions` (`{"vspan": ...}` wrapper or flat object with explicit/inferred `kind`).
    fn push_listed_region(
        &self,
        layers: &mut Vec<Value>,
        item: &Value,
        index: usize,
    ) -> Result<(), String> {
        let name = format!("regions[{index}]");
        let region = as_object(item, format_args!("{name}"))?;
        for kind in ["vspan", "hspan", WEDGE] {
            if let Some(wrapped) = region.given(kind) {
                return self.push_region(layers, kind, wrapped, &format!("{name}.{kind}"));
            }
        }
        let has = |key: &str| region.contains_key(key);
        let kind = region.first_of(&["kind", "type"]).and_then(Value::as_str);
        let kind = kind.map(|kind| kind.trim().to_ascii_lowercase());
        let kind = match kind.as_deref() {
            Some("vspan") => "vspan",
            Some("hspan") => "hspan",
            Some("forbidden_wedge" | "wedge" | "forbidden") => WEDGE,
            None if has("x0") && has("x1") => "vspan",
            None if has("y0") && has("y1") => "hspan",
            None if has("slope") || has("intercept") => WEDGE,
            other => {
                return Err(format!(
                    "{name}: unknown region kind {other:?} (use vspan, hspan, or forbidden_wedge)"
                ))
            }
        };
        self.push_region(layers, kind, item, &name)
    }

    /// Appends a `vspan`, `hspan`, or kinematic forbidden wedge layer.
    fn push_region(
        &self,
        layers: &mut Vec<Value>,
        kind: &str,
        region: &Value,
        name: &str,
    ) -> Result<(), String> {
        let region = region
            .as_object()
            .ok_or_else(|| format!("{name} must be an object"))?;
        if kind == WEDGE {
            self.push_wedge(layers, region);
        } else {
            layers.push(as_layer(region, kind, 2.5).into());
        }
        Ok(())
    }

    /// Appends the half-plane polygon bounded by `y = slope * x + intercept` and its rotated label.
    fn push_wedge(&self, layers: &mut Vec<Value>, src: &Object) {
        let slope = src.f64_at("slope").unwrap_or(1.0);
        let intercept = src.f64_at("intercept").unwrap_or(0.0);
        let is_above = !matches!(
            src.word_at("side").as_deref(),
            Some("below" | "lower" | "bottom" | "right")
        );
        let (polygon, line) = clip_to_half_plane(self.bounds, slope, intercept, is_above);
        if polygon.len() < 3 {
            return;
        }
        layers.push(json!({
            "kind": "band",
            "zorder": field_or(src, "zorder", 1.5),
            "polygons": [polygon],
            "color": field_or(src, "color", "#EAECEE"),
            "alpha": field_or(src, "alpha", 0.55),
            "hatch": field_or(src, "hatch", "/"),
            "hatch_color": field_or(src, "hatch_color", "#B5BCC4"),
            "edge_color": field_or(src, "edge_color", "#666666"),
            "edge_style": field_or(src, "edge_style", "dashed"),
            "edge_width": field_or(src, "edge_width", 1.3),
            "label": src.text_at("legend_label"),
        }));
        let text = src.first_of(&["text", "label"]).and_then(Value::as_str);
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            let (x, y) = match (src.f64_at("text_x"), src.f64_at("text_y")) {
                (Some(x), Some(y)) => (x, y),
                _ => self.wedge_text_position(&line, |x| slope * x + intercept, is_above),
            };
            layers.push(json!({
                "kind": "annotation",
                "zorder": 2.0,
                "text": text,
                "x": x,
                "y": y,
                "coords": "data",
                "slope": slope,
                "color": field_or(src, "text_color", "#333333"),
                "size": field_or(src, "text_size", 0.027),
                "align": if is_above { "bottom-center" } else { "top-center" },
                "bg": field_or(src, "bg", "#FFFFFF"),
                "bg_alpha": field_or(src, "bg_alpha", 0.80),
                "clip": true,
            }));
        }
    }

    /// Computes a label anchor inset slightly from the midpoint of the clipped wedge boundary `ends`.
    fn wedge_text_position(
        &self,
        ends: &[(f64, f64)],
        edge: impl Fn(f64) -> f64,
        is_above: bool,
    ) -> (f64, f64) {
        let [(x_min, x_max), (y_min, y_max)] = self.bounds;
        let &[mut a, mut b, ..] = ends else {
            return (0.5 * (x_min + x_max), 0.5 * (y_min + y_max));
        };
        if a.0 > b.0 {
            std::mem::swap(&mut a, &mut b);
        }
        let x = if self.log_x && a.0 > 0.0 && b.0 > 0.0 {
            (a.0 * b.0).sqrt()
        } else {
            0.5 * (a.0 + b.0)
        };
        let y = edge(x);
        let side = if is_above { 1.0 } else { -1.0 };
        let has_size = |length: f64| length > 1e-9 && length < f64::INFINITY;
        let (width, height) = ((x_max - x_min).abs(), (y_max - y_min).abs());
        if self.log_y && y_min > 0.0 && y_max > y_min && y > 0.0 {
            let factor = (y_max / y_min).powf(0.032);
            (x, if is_above { y * factor } else { y / factor })
        } else if !self.log_x && has_size(width) && has_size(height) {
            // Offset perpendicular in normalized axis space so steep boundaries keep uniform visual clearance.
            let (du, dv) = ((b.0 - a.0) / width, (b.1 - a.1) / height);
            let length = du.hypot(dv).max(1e-9);
            let distance = side * 0.024;
            (
                (x - distance * (dv / length) * width)
                    .clamp(x_min + 0.02 * width, x_max - 0.02 * width),
                (y + distance * (du / length) * height)
                    .clamp(y_min + 0.02 * height, y_max - 0.02 * height),
            )
        } else {
            (x, y + side * (0.028 * height))
        }
    }
}

const WEDGE: &str = "forbidden_wedge";

/// Appends observed and expected contour curves (or a single curve layer when not paired).
fn push_contour(layers: &mut Vec<Value>, item: &Value, index: usize) -> Result<(), String> {
    let src = as_object(item, format_args!("plane2d contours[{index}]"))?;
    let zorder = src.f64_at("zorder").unwrap_or(8.0);
    let width = src.f64_at("width").unwrap_or(2.2);
    let (observed, expected) = (src.given("obs"), src.given("exp"));
    if observed.is_none() && expected.is_none() {
        layers.push(as_layer(src, "curve", zorder).into());
        return Ok(());
    }
    if let Some(points) = expected {
        let mut curve = curve_along(points, &format!("contours[{index}].exp"))?;
        curve.extend(object(json!({
            "kind": "curve",
            "zorder": zorder - 0.1,
            "style": field_or(src, "exp_style", "dashed"),
            "width": field_or(src, "exp_width", (width * 0.85).max(1.2)),
            "label": observed.and(src.get("exp_label")),
        })));
        copy_if_present(&mut curve, src, &["color", "alpha", "round"]);
        if observed.is_none() {
            let of_the_pair = &[
                "label",
                "glow_alpha",
                "glow_width",
                "legend_band_lines",
                "legend_fill",
            ];
            copy_if_present(&mut curve, src, of_the_pair);
        }
        layers.push(curve.into());
    }
    if let Some(points) = observed {
        let mut curve = curve_along(points, &format!("contours[{index}].obs"))?;
        curve.extend(object(json!({
            "kind": "curve",
            "zorder": zorder,
            "style": field_or(src, "style", "solid"),
            "width": width,
            "label": src.given("obs_label").or_else(|| src.get("label")),
        })));
        copy_if_present(
            &mut curve,
            src,
            &[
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
        layers.push(curve.into());
    }
    Ok(())
}

/// Normalizes polyline input (point list, segment list, or `{x, y}` / `{segments}` object) into layer fields.
fn curve_along(points: &Value, name: &str) -> Result<Object, String> {
    let fields = match points {
        Value::Array(list) => {
            let is_point = |item: &Value| item.get(0).is_some_and(Value::is_number);
            if list.first().is_some_and(is_point) {
                json!({"segments": [list]})
            } else {
                json!({"segments": list})
            }
        }
        Value::Object(src) => match (src.get("segments"), src.get("x"), src.get("y")) {
            (Some(segments), ..) => json!({"segments": segments}),
            (_, Some(x), Some(y)) => json!({"x": x, "y": y}),
            _ => {
                return Err(format!(
                    "{name}: object must contain \"x\"/\"y\" or \"segments\""
                ))
            }
        },
        _ => {
            return Err(format!(
                "{name}: expected [[x, y], ...], [[[x, y], ...]], or {{\"x\", \"y\"}}"
            ))
        }
    };
    Ok(object(fields))
}

type Points = Vec<(f64, f64)>;

/// Clips rectangle `[x0, x1] × [y0, y1]` to the half-plane above (or below) `y = slope * x + intercept`,
/// returning the clipped polygon vertices and the boundary intersection points.
fn clip_to_half_plane(
    [(x_min, x_max), (y_min, y_max)]: [(f64, f64); 2],
    slope: f64,
    intercept: f64,
    is_above: bool,
) -> (Points, Points) {
    let corners = [
        (x_min, y_min),
        (x_max, y_min),
        (x_max, y_max),
        (x_min, y_max),
    ];
    let height_inside = |(x, y): (f64, f64)| {
        let height = y - (slope * x + intercept);
        if is_above {
            height
        } else {
            -height
        }
    };
    let mut polygon = Points::new();
    let mut on_line = Points::new();
    let mut meet = |p: (f64, f64)| {
        let is_near = |q: &(f64, f64)| (p.0 - q.0).hypot(p.1 - q.1) < 1e-9;
        if !on_line.iter().any(is_near) {
            on_line.push(p);
        }
    };
    for (i, &a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % 4];
        let (a_height, b_height) = (height_inside(a), height_inside(b));
        let (a_inside, b_inside) = (a_height >= -1e-12, b_height >= -1e-12);
        if a_height.abs() <= 1e-12 {
            meet(a);
        }
        if a_inside != b_inside {
            let t = a_height / (a_height - b_height);
            let crossing = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
            polygon.push(crossing);
            meet(crossing);
        }
        if b_inside {
            polygon.push(b);
        }
    }
    (polygon, on_line)
}

/// Running `(min, max)` accumulator over finite coordinates.
struct Extent(f64, f64);

impl Extent {
    fn add(&mut self, x: f64) {
        *self = Extent(self.0.min(x), self.1.max(x));
    }

    /// Extends bounds with all numeric elements of a JSON array.
    fn add_list(&mut self, v: Option<&Value>) {
        let numbers = v.and_then(|v| number_list(v, format_args!("")).ok());
        for x in numbers.into_iter().flatten() {
            self.add(x);
        }
    }

    fn range(&self) -> (f64, f64) {
        if self.1 > self.0 {
            (self.0, self.1)
        } else {
            (0.0, 1.0)
        }
    }
}

/// Accumulates `(x, y)` data extents across all layers of a 2D plane spec.
struct Extents {
    x: Extent,
    y: Extent,
}

impl Extents {
    fn of(spec: &Object) -> Self {
        let nothing = || Extent(f64::INFINITY, f64::NEG_INFINITY);
        let mut extents = Extents {
            x: nothing(),
            y: nothing(),
        };
        if let Some(heatmap) = spec.get("heatmap") {
            extents.x.add_list(heatmap.field("x_edges"));
            extents.y.add_list(heatmap.field("y_edges"));
            for point in heatmap.array_at("scatter").into_iter().flatten() {
                let coordinate = |i: usize| point.get(i).and_then(Value::as_f64);
                coordinate(0).inspect(|&x| extents.x.add(x));
                coordinate(1).inspect(|&y| extents.y.add(y));
            }
        }
        for contour in list(spec, "contours") {
            extents.add_curves(contour);
            for curve in ["obs", "exp"] {
                contour
                    .field(curve)
                    .inspect(|points| extents.add_curves(points));
            }
        }
        for band in list(spec, "bands") {
            for key in ["x", "x_lo", "x_hi"] {
                extents.x.add_list(band.field(key));
            }
            for key in ["y", "y_lo", "y_hi"] {
                extents.y.add_list(band.field(key));
            }
            band.field("polygons")
                .inspect(|rings| extents.add_curves(rings));
        }
        extents
    }

    /// Extends bounds with `[x, y]` if `v` is a 2-number point array, returning `true` when matched.
    fn add_point(&mut self, v: &Value) -> bool {
        let Some((x, y)) = number_pair(Some(v)) else {
            return false;
        };
        self.x.add(x);
        self.y.add(y);
        true
    }

    fn add_points(&mut self, v: &Value) {
        for point in v.as_array().into_iter().flatten() {
            self.add_point(point);
        }
    }

    /// Extends bounds with all coordinates in a curve/contour value accepted by [`curve_along`].
    fn add_curves(&mut self, v: &Value) {
        for item in v.as_array().into_iter().flatten() {
            if !self.add_point(item) {
                self.add_points(item);
            }
        }
        self.x.add_list(v.field("x"));
        self.y.add_list(v.field("y"));
        for segment in v.array_at("segments").into_iter().flatten() {
            self.add_points(segment);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::LayerKind;

    fn compiled(spec: Value) -> FigureSpec {
        compile_value(&spec).unwrap()
    }

    #[test]
    fn a_half_plane_cuts_the_rectangle_along_the_line() {
        let square = [(0.0, 2.0), (0.0, 2.0)];
        let (polygon, line) = clip_to_half_plane(square, 1.0, 1.0, true);
        assert_eq!(polygon, [(1.0, 2.0), (0.0, 2.0), (0.0, 1.0)]);
        assert_eq!(line, [(1.0, 2.0), (0.0, 1.0)]);
        let (polygon, line) = clip_to_half_plane(square, 1.0, 1.0, false);
        assert_eq!(polygon.len(), 5);
        assert_eq!(line.len(), 2);
        // The diagonal meets two corners, each of them once.
        let (_, line) = clip_to_half_plane(square, 1.0, 0.0, true);
        assert_eq!(line, [(0.0, 0.0), (2.0, 2.0)]);
        assert_eq!(clip_to_half_plane(square, 0.0, 5.0, true), (vec![], vec![]));
        assert_eq!(clip_to_half_plane(square, 0.0, -5.0, true).0.len(), 4);
    }

    #[test]
    fn a_region_reads_the_same_in_all_its_forms() {
        for (kind, fields) in [
            ("vspan", json!({"x0": 1, "x1": 2, "color": "red"})),
            ("hspan", json!({"y0": 1, "y1": 2, "color": "red"})),
            ("forbidden_wedge", json!({"slope": 2, "text": "t"})),
        ] {
            let mut with_kind = fields.clone();
            with_kind["kind"] = json!(kind);
            let wrapped = json!({kind: fields});
            let figures = [
                json!([with_kind]),
                json!([wrapped]),
                json!([fields]),
                wrapped,
            ]
            .map(|regions| compiled(json!({"regions": regions})));
            for figure in &figures {
                assert_eq!(figure, &figures[0], "{kind}");
            }
        }
        assert_eq!(
            compile_value(&json!({"regions": [{"kind": "disc"}]})).unwrap_err(),
            "regions[0]: unknown region kind Some(\"disc\") (use vspan, hspan, or forbidden_wedge)"
        );
    }

    #[test]
    fn the_bounds_come_from_the_data_where_no_range_is_given() {
        let spec = object(json!({
            "y_range": [0, 1],
            "heatmap": {"scatter": [[-1, 7, 0], [2]]},
            "contours": [{"obs": [[[3, 1], ["x", 100]]], "exp": {"segments": [[[4, 1]]]}}, {"x": [5, null]}],
            "bands": [{"x_lo": [0, 6], "x_hi": [0, "7"]}, {"polygons": [[[-3, 0], [0, 0]]]}, 5],
        }));
        assert_eq!(Plane::new(&spec, None).bounds, [(-3.0, 6.0), (0.0, 1.0)]);
        assert_eq!(Plane::new(&Object::new(), None).bounds, [(0.0, 1.0); 2]);
    }

    #[test]
    fn an_observed_and_an_expected_curve_share_their_look_but_one_label() {
        let figure = compiled(json!({"contours": [
            {"label": "both", "color": "red", "width": 2, "obs": [[0, 0], [1, 1]], "exp": [[[0, 0], [2, 2]]]},
            {"label": "expected", "exp": {"x": [0, 1], "y": [0, 1]}, "zorder": 3},
        ]}));
        let curves: Vec<_> = figure.panels[0]
            .layers
            .iter()
            .map(|layer| match &layer.kind {
                LayerKind::Curve {
                    label,
                    width,
                    segments,
                    ..
                } => (label.as_str(), *width, layer.zorder, segments.len()),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            curves,
            [
                ("", 1.7, 7.9, 1),
                ("both", 2.0, 8.0, 1),
                ("expected", 2.2 * 0.85, 2.9, 1)
            ]
        );
    }

    #[test]
    fn an_inset_repeats_the_main_layers_without_their_text() {
        let spec = json!({
            "x_range": [0, 4], "y_range": [0, 4], "log_x": false,
            "contours": [{"label": "c", "x": [0, 1], "y": [0, 1]}],
            "annotations": [{"text": "a", "x": 1, "y": 1}],
            "colorbar": {"show": true, "title": "z"},
            "inset": {"x_range": [0, 1]},
        });
        let figure = compiled(spec.clone());
        let [main, inset] = &figure.panels[..] else {
            panic!("{} panels", figure.panels.len())
        };
        assert_eq!((main.layers.len(), inset.layers.len()), (2, 1));
        assert!(
            matches!(&inset.layers[0].kind, LayerKind::Curve { label, .. } if label.is_empty())
        );
        assert_eq!(inset.x_axis.range, Some((0.0, 1.0)));
        assert_eq!(inset.y_axis.range, Some((0.0, 4.0)));
        assert!(!inset.colorbar.as_ref().unwrap().show);

        let mut own = spec;
        own["inset"]["regions"] = json!([{"x0": 0, "x1": 1}]);
        let figure = compiled(own);
        assert!(matches!(
            figure.panels[1].layers[0].kind,
            LayerKind::VSpan { .. }
        ));
    }
}
