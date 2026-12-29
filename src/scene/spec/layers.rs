//! Reading the layers of a panel: one function per kind of layer.

use serde_json::Value;

use crate::json::Fields;
use crate::plots::cmap::RasterMode;
use crate::plots::{
    parse_legend_band_lines, parse_marker, resolve_color, AnnotationCoords, LineStyle, Theme,
};
use crate::render::Color;
use crate::scene::fields::{
    bin_centers, clamped, named_color, number_list, number_pair, numbers_or_gaps, ErrorPair,
    SceneFields as _, UNIT,
};

use super::{
    ArrowTextPos, DataErrorMode, HistDraw, HistErrorStyle, Layer, LayerKind, StackSeriesSpec,
    StackUncertaintySpec, XErrSpec,
};

/// The JSON of one layer and what it is read against.
struct LayerJson<'a> {
    v: &'a Value,
    kind: &'a str,
    /// Where the layer is, for error messages: `panels[0].layers[2]`.
    at: String,
    theme: Theme,
    /// The palette slot for the next layer or series of the panel that names no colour.
    next_color: &'a mut usize,
}

impl Fields for LayerJson<'_> {
    fn field(&self, key: &str) -> Option<&Value> {
        self.v.get(key)
    }
}

impl LayerJson<'_> {
    fn list(&self, key: &str) -> Result<Option<Vec<f64>>, String> {
        self.numbers(&self.at, key)
    }

    fn list_or_empty(&self, key: &str) -> Result<Vec<f64>, String> {
        Ok(self.list(key)?.unwrap_or_default())
    }

    /// The number at `key`, which this kind of layer must have.
    fn required(&self, key: &str) -> Result<f64, String> {
        self.f64_at(key)
            .ok_or_else(|| format!("{} ({}) missing numeric \"{key}\"", self.at, self.kind))
    }

    fn color(&self, key: &str) -> Option<Color> {
        self.color_at(key, self.theme)
    }

    fn color_or(&self, key: &str, default: Color) -> Color {
        self.color(key).unwrap_or(default)
    }

    fn color_or_next(&mut self, given: Option<Color>) -> Color {
        given.unwrap_or_else(|| {
            *self.next_color += 1;
            self.theme.color(*self.next_color - 1)
        })
    }

    /// The layer's own colour, or the next one of the palette.
    fn main_color(&mut self) -> Color {
        self.color_or_next(self.color("color"))
    }

    fn marker_edge(&self) -> Option<Color> {
        named_color(
            self.first_of(&["marker_edge", "marker_edge_color"]),
            self.theme,
        )
    }

    /// Edges, if there are any, are one more than the `n` bins, unless there are no bins.
    fn check_edges(&self, edges: &Option<Vec<f64>>, n: usize, bins: &str) -> Result<(), String> {
        match edges {
            Some(e) if n > 0 && e.len() != n + 1 => Err(format!(
                "{}: edges length ({}) != {bins} + 1 ({})",
                self.at,
                e.len(),
                n + 1
            )),
            _ => Ok(()),
        }
    }
}

/// Layer `layer` of panel `panel`. `next_color` counts the palette colours that the panel has used.
pub(super) fn parse_layer(
    v: &Value,
    panel: usize,
    layer: usize,
    theme: Theme,
    next_color: &mut usize,
) -> Result<Layer, String> {
    let at = format!("panels[{panel}].layers[{layer}]");
    let kind = v
        .word_at("kind")
        .ok_or_else(|| format!("{at} missing \"kind\""))?;
    type Parse = fn(&mut LayerJson) -> Result<LayerKind, String>;
    let (default_zorder, parse): (f64, Parse) = match kind.as_str() {
        "heatmap" => (1.0, heatmap),
        "vspan" => (2.0, vspan),
        "hspan" => (2.0, hspan),
        "band" => (3.0, band),
        "hist_stack" => (4.0, hist_stack),
        "bars" => (4.5, bars),
        "hist" => (5.0, hist),
        "contours" => (6.0, contours),
        "vline" => (7.0, vline),
        "hline" => (7.0, hline),
        "curve" => (8.0, curve),
        "error_rows" => (9.0, error_rows),
        "data" => (10.0, data),
        "arrow" => (12.0, arrow),
        "annotation" => (14.0, annotation),
        other => return Err(format!("{at}: unknown layer kind '{other}'")),
    };
    let kind = parse(&mut LayerJson {
        v,
        kind: &kind,
        at,
        theme,
        next_color,
    })?;
    Ok(Layer {
        zorder: v.f64_at("zorder").unwrap_or(default_zorder),
        kind,
    })
}

/// The errors of `n` values from `errors`, `errors_lo` and `errors_hi`.
fn errors(v: &impl Fields, n: usize, at: &str) -> Result<Option<ErrorPair>, String> {
    let pair = v.error_pair(at, ["errors", "errors_lo", "errors_hi"])?;
    if let Some((lo, hi)) = &pair {
        for (side, list) in [("lo", lo), ("hi", hi)] {
            if list.len() != n {
                return Err(format!(
                    "{at}: errors_{side} length ({}) != values length ({n})",
                    list.len()
                ));
            }
        }
    }
    Ok(pair)
}

fn point_list(v: &Value, name: &str) -> Result<Vec<(f64, f64)>, String> {
    let list = v
        .as_array()
        .ok_or_else(|| format!("\"{name}\" must be an array of [x, y] pairs"))?;
    let mut points = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let pair = item
            .as_array()
            .ok_or_else(|| format!("\"{name}\"[{i}] must be [x, y]"))?;
        let coordinate = |k: usize| {
            pair.get(k)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("\"{name}\"[{i}][{k}] is not a number"))
        };
        points.push((coordinate(0)?, coordinate(1)?));
    }
    Ok(points)
}

/// The point lists in the list at `key` that have at least `min_len` points.
fn point_lists(l: &LayerJson, key: &str, min_len: usize) -> Result<Vec<Vec<(f64, f64)>>, String> {
    let mut lists = Vec::new();
    for (i, v) in l.array_at(key).into_iter().flatten().enumerate() {
        let points = point_list(v, &format!("{}.{key}[{i}]", l.at))?;
        if points.len() >= min_len {
            lists.push(points);
        }
    }
    Ok(lists)
}

/// The rows of numbers at `values`.
fn value_grid(l: &LayerJson) -> Result<Option<Vec<Vec<f64>>>, String> {
    let Some(v) = l.given("values") else {
        return Ok(None);
    };
    let at = &l.at;
    let rows = v
        .as_array()
        .ok_or_else(|| format!("\"{at}.values\" must be a 2D array"))?;
    let mut grid = Vec::with_capacity(rows.len());
    for (iy, row) in rows.iter().enumerate() {
        let row = row
            .as_array()
            .ok_or_else(|| format!("\"{at}.values\"[{iy}] must be an array"))?;
        grid.push(numbers_or_gaps(row, |ix| {
            format!("\"{at}.values\"[{iy}][{ix}] is not a number")
        })?);
    }
    Ok(Some(grid))
}

fn hist_stack(l: &mut LayerJson) -> Result<LayerKind, String> {
    let (v, theme) = (l.v, l.theme);
    let edges = l.list("edges")?;
    let entries = v
        .array_at("series")
        .ok_or_else(|| format!("{} (hist_stack) missing \"series\" array", l.at))?;
    let mut series: Vec<StackSeriesSpec> = Vec::with_capacity(entries.len());
    for (i, s) in entries.iter().enumerate() {
        let at = format!("{}.series[{i}]", l.at);
        let values = s.numbers(&at, "values")?.unwrap_or_default();
        if let Some(n) = series.first().map(|first| first.values.len()) {
            if values.len() != n {
                return Err(format!("{at}: length {} != {n}", values.len()));
            }
        }
        let line_width = s.number("line_width", 0.8, 0.0..=8.0);
        series.push(StackSeriesSpec {
            label: s.string_at("label"),
            values,
            color: l.color_or_next(s.color_at("color", theme)),
            alpha: s.number("alpha", 1.0, UNIT),
            line_color: match s.get("line_color") {
                Some(given) => named_color(Some(given), theme),
                None => (line_width > 0.0).then_some(Color(0.18, 0.18, 0.18)),
            },
            line_width,
            hatch: s.hatch_at("hatch"),
        });
    }
    let n = series.first().map_or(0, |s| s.values.len());
    l.check_edges(&edges, n, "bins")?;
    let uncertainty = v
        .given("uncertainty")
        .map(|u| stack_uncertainty(u, n, &format!("{}.uncertainty", l.at), theme))
        .transpose()?;
    Ok(LayerKind::HistStack {
        edges,
        series,
        uncertainty,
    })
}

fn stack_uncertainty(
    v: &Value,
    n: usize,
    at: &str,
    theme: Theme,
) -> Result<StackUncertaintySpec, String> {
    let (errors_lo, errors_hi) = errors(v, n, at)?.unwrap_or_else(|| (vec![0.0; n], vec![0.0; n]));
    let fill = v.color_at("fill", theme);
    let hatch = match v.get("hatch") {
        Some(_) => v.hatch_at("hatch"),
        None => fill.is_none().then(|| "///".to_string()),
    };
    let default_alpha = if hatch.is_some() { 0.80 } else { 0.30 };
    Ok(StackUncertaintySpec {
        label: v.str_at("label").unwrap_or("Uncertainty").to_string(),
        errors_lo,
        errors_hi,
        color: v
            .color_at("color", theme)
            .unwrap_or(Color(0.25, 0.25, 0.25)),
        hatch,
        fill,
        alpha: v.number("alpha", default_alpha, UNIT),
    })
}

fn hist(l: &mut LayerJson) -> Result<LayerKind, String> {
    let edges = l.list("edges")?;
    let values = l.list_or_empty("values")?;
    l.check_edges(&edges, values.len(), "values")?;
    let (errors_lo, errors_hi) = errors(l, values.len(), &l.at)?.unzip();
    let (draw, default_alpha) = match l.word_at("draw").as_deref() {
        Some("stepfilled" | "filled" | "fill") => (HistDraw::StepFilled, 0.35),
        Some("bar" | "bars") => (HistDraw::Bar, 0.85),
        Some("none") => (HistDraw::None, 1.0),
        _ => (HistDraw::Step, 1.0),
    };
    let error_style = match l.word_at("error_style").as_deref() {
        Some("bars" | "bar") => HistErrorStyle::Bars,
        Some("band" | "shaded") => HistErrorStyle::Band,
        Some("hatch" | "hatched") => HistErrorStyle::Hatch,
        Some("none" | "off") => HistErrorStyle::None,
        _ if errors_lo.is_some() => HistErrorStyle::Band,
        _ => HistErrorStyle::None,
    };
    Ok(LayerKind::Hist {
        edges,
        values,
        errors_lo,
        errors_hi,
        label: l.string_at("label"),
        draw,
        color: l.main_color(),
        alpha: l.number("alpha", default_alpha, UNIT),
        style: l.line_style("style", LineStyle::Solid),
        width: l.number("width", 2.0, 0.0..=12.0),
        hatch: l.hatch_at("hatch"),
        error_style,
        error_color: l.color("error_color"),
        error_hatch: l.hatch_at("error_hatch").unwrap_or_else(|| "///".into()),
        axis: l.y_axis_ref(),
    })
}

fn data(l: &mut LayerJson) -> Result<LayerKind, String> {
    let edges = l.list("edges")?;
    let x = l.list("x")?;
    let values = l.list_or_empty("values")?;
    let n = values.len();
    l.check_edges(&edges, n, "values")?;
    if let Some(x) = x.as_ref().filter(|x| x.len() != n) {
        return Err(format!(
            "{}: x length ({}) != values length ({n})",
            l.at,
            x.len()
        ));
    }
    let (errors_lo, errors_hi) = errors(l, n, &l.at)?.unzip();
    let error_mode = match l.word_at("error_mode").as_deref() {
        Some("explicit") => DataErrorMode::Explicit,
        Some("sqrt" | "symmetric") => DataErrorMode::Sqrt,
        Some("garwood" | "poisson") => DataErrorMode::Garwood,
        Some("none" | "off") => DataErrorMode::None,
        _ if errors_lo.is_some() => DataErrorMode::Explicit,
        _ => DataErrorMode::Garwood,
    };
    Ok(LayerKind::Data {
        edges,
        x,
        values,
        errors_lo,
        errors_hi,
        syst_lo: l.list("syst_lo")?,
        syst_hi: l.list("syst_hi")?,
        x_err: match l.given("x_err") {
            None | Some(Value::Bool(false)) => XErrSpec::None,
            Some(Value::Bool(true)) => XErrSpec::BinWidth,
            Some(list) => XErrSpec::Values(number_list(list, format_args!("{}.x_err", l.at))?),
        },
        error_mode,
        label: l.string_at("label"),
        color: l.color_or("color", Color::BLACK),
        marker: parse_marker(l.field("marker"), Some(20)),
        marker_size: l.number("marker_size", 1.05, 0.1..=5.0),
        marker_edge: l.marker_edge(),
        clip_markers: l.bool_at("clip_markers"),
        draw_zero_bars: l.bool_at("draw_zero_bars").unwrap_or(true),
        offscale_arrows: l.bool_at("offscale_arrows").unwrap_or(true),
        axis: l.y_axis_ref(),
    })
}

fn curve(l: &mut LayerJson) -> Result<LayerKind, String> {
    let mut segments = point_lists(l, "segments", 1)?;
    if let (Some(x), Some(y)) = (l.list("x")?, l.list("y")?) {
        if x.len() != y.len() {
            return Err(format!(
                "{}: x length ({}) != y length ({})",
                l.at,
                x.len(),
                y.len()
            ));
        }
        let points: Vec<(f64, f64)> = x.into_iter().zip(y).collect();
        // The line is broken where a coordinate is missing.
        let pieces = points.split(|(x, y)| x.is_nan() || y.is_nan());
        segments.extend(pieces.filter(|p| !p.is_empty()).map(<[_]>::to_vec));
    }
    let color = l.main_color();
    let legend_fill = match l.field("legend_fill") {
        Some(Value::String(name)) => resolve_color(name, Some(l.theme)).map(|c| (c, 0.30)),
        Some(Value::Array(list)) => {
            named_color(list.first(), l.theme).map(|c| (c, clamped(list.get(1), 0.30, UNIT)))
        }
        Some(Value::Object(o)) => Some((
            o.color_at("color", l.theme).unwrap_or(color),
            o.number("alpha", 0.30, UNIT),
        )),
        Some(Value::Bool(true)) => Some((color, 0.30)),
        _ => None,
    };
    Ok(LayerKind::Curve {
        segments,
        label: l.string_at("label"),
        color,
        width: l.number("width", 2.2, 0.0..=14.0),
        style: l.line_style("style", LineStyle::Solid),
        alpha: l.number("alpha", 1.0, UNIT),
        round: l.bool_at("round").unwrap_or(true),
        glow_alpha: l.positive_at("glow_alpha"),
        glow_width: l.positive_at("glow_width"),
        marker: parse_marker(l.field("marker"), None),
        marker_size: l.number("marker_size", 1.0, 0.1..=5.0),
        marker_edge: l.marker_edge(),
        clip_markers: l.bool_at("clip_markers"),
        legend_band_lines: parse_legend_band_lines(l.field("legend_band_lines"), color, l.theme),
        legend_fill,
        axis: l.y_axis_ref(),
    })
}

fn band(l: &mut LayerJson) -> Result<LayerKind, String> {
    let x = l.list_or_empty("x")?;
    let y_lo = l.list_or_empty("y_lo")?;
    let y_hi = l.list_or_empty("y_hi")?;
    let y = l.list_or_empty("y")?;
    let x_lo = l.list_or_empty("x_lo")?;
    let x_hi = l.list_or_empty("x_hi")?;
    let polygons = point_lists(l, "polygons", 3)?;
    let center_y = l.list_or_empty("center_y")?;
    // The centre line runs over the band's own x if it fits.
    let center_x = match l.list("center_x")? {
        Some(given) => given,
        None if center_y.len() == x.len() => x.clone(),
        None => Vec::new(),
    };
    let color = l.main_color();
    let edge_color = l.color("edge_color");
    let hatch = l.hatch_at("hatch");
    let default_alpha = if hatch.is_some() { 0.22 } else { 0.30 };
    Ok(LayerKind::Band {
        x,
        y_lo,
        y_hi,
        y,
        x_lo,
        x_hi,
        polygons,
        even_odd: l.bool_at("even_odd").unwrap_or(true),
        label: l.string_at("label"),
        color,
        alpha: l.number("alpha", default_alpha, UNIT),
        hatch,
        hatch_color: l.color("hatch_color"),
        hatch_width: l.number("hatch_width", 1.0, 0.3..=6.0),
        hatch_spacing: l.number("hatch_spacing", 10.0, 2.5..=40.0),
        hatch_alpha: l.number("hatch_alpha", 0.82, UNIT),
        edge_color,
        edge_style: l.line_style("edge_style", LineStyle::Solid),
        edge_width: l.number("edge_width", 1.2, 0.0..=10.0),
        center_x,
        center_y,
        center_style: l.line_style("center_style", LineStyle::Dashed),
        center_color: l.color("center_color"),
        center_width: l.number("center_width", 1.8, 0.0..=10.0),
        legend_band_lines: parse_legend_band_lines(
            l.field("legend_band_lines"),
            edge_color.unwrap_or(color),
            l.theme,
        ),
        axis: l.y_axis_ref(),
    })
}

fn heatmap(l: &mut LayerJson) -> Result<LayerKind, String> {
    let x_edges = l.list("x_edges")?;
    let y_edges = l.list("y_edges")?;
    let values = value_grid(l)?.unwrap_or_default();
    let mut scatter = Vec::new();
    for (i, point) in l.array_at("scatter").into_iter().flatten().enumerate() {
        let point = point
            .as_array()
            .ok_or_else(|| format!("{}.scatter[{i}] must be [x, y, z]", l.at))?;
        let coordinate = |k: usize| {
            point
                .get(k)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{}.scatter[{i}][{k}] invalid", l.at))
        };
        scatter.push((coordinate(0)?, coordinate(1)?, coordinate(2)?));
    }
    Ok(LayerKind::Heatmap {
        x_edges,
        y_edges,
        values,
        scatter,
        nx: l.count_at("nx").unwrap_or(80).clamp(2, 600),
        ny: l.count_at("ny").unwrap_or(80).clamp(2, 600),
        delaunay_log_z: l.bool_at("delaunay_log_z"),
        mask_zeros: l.bool_at("mask_zeros").unwrap_or(false),
        clip_polygon: l
            .given("clip_polygon")
            .map(|v| point_list(v, &format!("{}.clip_polygon", l.at)))
            .transpose()?,
        rasterize: RasterMode::from_json(l.field("rasterize")),
        annotate: l.bool_at("annotate").unwrap_or(false),
        fmt: l.str_at("fmt").unwrap_or(".2f").to_string(),
        text_size: l.positive_at("text_size"),
    })
}

fn contours(l: &mut LayerJson) -> Result<LayerKind, String> {
    let centers = |centers: &str, edges: &str| match l.list(centers)? {
        Some(given) => Ok(Some(given)),
        None => l.list(edges).map(|e| e.map(|e| bin_centers(&e))),
    };
    let x_centers = centers("x_centers", "x_edges")?;
    let y_centers = centers("y_centers", "y_edges")?;
    let values = value_grid(l)?;
    Ok(LayerKind::Contours {
        x_centers,
        y_centers,
        from_heatmap: l.bool_at("from_heatmap").unwrap_or(values.is_none()),
        values,
        levels: l.list_or_empty("levels")?,
        smooth: l.bool_at("smooth").unwrap_or(true),
        labels: l.bool_at("labels").unwrap_or(false),
        label_fmt: l.str_at("label_fmt").unwrap_or(".2g").to_string(),
        color: l.color_or("color", Color::BLACK),
        width: l.number("width", 1.8, 0.2..=10.0),
        style: l.line_style("style", LineStyle::Solid),
        legend_label: l
            .first_of(&["legend_label", "label"])
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from),
    })
}

fn bars(l: &mut LayerJson) -> Result<LayerKind, String> {
    let horizontal = l.bool_at("horizontal").unwrap_or(false);
    let positions: &[&str] = if horizontal { &["x", "y"] } else { &["x"] };
    let x = l
        .first_of(positions)
        .filter(|v| !v.is_null())
        .map(|v| number_list(v, format_args!("{}.x", l.at)))
        .transpose()?;
    Ok(LayerKind::Bars {
        x,
        edges: l.list("edges")?,
        values: l.list_or_empty("values")?,
        baseline: l.f64_at("baseline").unwrap_or(0.0),
        width_frac: l.number("width_frac", 0.8, 0.05..=1.0),
        label: l.string_at("label"),
        color: l.main_color(),
        pos_color: l.color("pos_color"),
        neg_color: l.color("neg_color"),
        alpha: l.number("alpha", 0.88, UNIT),
        hatch: l.hatch_at("hatch"),
        edge_color: l.color("edge_color"),
        horizontal,
        axis: l.y_axis_ref(),
    })
}

fn error_rows(l: &mut LayerJson) -> Result<LayerKind, String> {
    Ok(LayerKind::ErrorRows {
        y_positions: l.list("y_positions")?,
        values: l.list_or_empty("values")?,
        stat_lo: l.list("stat_lo")?,
        stat_hi: l.list("stat_hi")?,
        tot_lo: l.list("tot_lo")?,
        tot_hi: l.list("tot_hi")?,
        label: l.string_at("label"),
        color: l.main_color(),
        marker: parse_marker(l.field("marker"), Some(20)),
        marker_size: l.number("marker_size", 1.25, 0.1..=5.0),
    })
}

const SPAN_GRAY: Color = Color(0.84, 0.85, 0.87);

fn vspan(l: &mut LayerJson) -> Result<LayerKind, String> {
    Ok(LayerKind::VSpan {
        x0: l.required("x0")?,
        x1: l.required("x1")?,
        color: l.color_or("color", SPAN_GRAY),
        alpha: l.number("alpha", 0.45, UNIT),
        hatch: l.hatch_at("hatch"),
        edge_color: l.color("edge_color"),
        edge_style: l.line_style("edge_style", LineStyle::Solid),
        label: l.string_at("label"),
        text: l.text_at("text"),
        text_angle: l.f64_at("text_angle").unwrap_or(90.0),
        text_size: l.number("text_size", 0.028, 0.012..=0.10),
        text_color: l.color_or("text_color", Color(0.22, 0.22, 0.22)),
    })
}

fn hspan(l: &mut LayerJson) -> Result<LayerKind, String> {
    Ok(LayerKind::HSpan {
        y0: l.required("y0")?,
        y1: l.required("y1")?,
        color: l.color_or("color", SPAN_GRAY),
        alpha: l.number("alpha", 0.35, UNIT),
        hatch: l.hatch_at("hatch"),
        edge_color: l.color("edge_color"),
        edge_style: l.line_style("edge_style", LineStyle::Solid),
        label: l.string_at("label"),
        axis: l.y_axis_ref(),
    })
}

const LINE_GRAY: Color = Color(0.35, 0.35, 0.35);

fn vline(l: &mut LayerJson) -> Result<LayerKind, String> {
    Ok(LayerKind::VLine {
        x: l.required("x")?,
        color: l.color_or("color", LINE_GRAY),
        style: l.line_style("style", LineStyle::Dashed),
        width: l.number("width", 1.5, 0.2..=10.0),
        label: l.string_at("label"),
        label_y: l.f64_at("label_y"),
        label_angle: l.f64_at("label_angle").unwrap_or(0.0),
    })
}

fn hline(l: &mut LayerJson) -> Result<LayerKind, String> {
    Ok(LayerKind::HLine {
        y: l.required("y")?,
        color: l.color_or("color", LINE_GRAY),
        style: l.line_style("style", LineStyle::Dashed),
        width: l.number("width", 1.5, 0.2..=10.0),
        label: l.string_at("label"),
        label_x: l.f64_at("label_x"),
        axis: l.y_axis_ref(),
    })
}

fn arrow(l: &mut LayerJson) -> Result<LayerKind, String> {
    let color = l.color_or("color", Color::BLACK);
    Ok(LayerKind::Arrow {
        x1: l.required("x1")?,
        y1: l.required("y1")?,
        x2: l.required("x2")?,
        y2: l.required("y2")?,
        coords: coords(l),
        color,
        width: l.number("width", 2.0, 0.4..=10.0),
        style: l.line_style("style", LineStyle::Solid),
        both_ends: l.bool_at("both_ends").unwrap_or(false),
        head_len: l.positive_at("head_len"),
        head_w: l.positive_at("head_w"),
        text: l.text_at("text"),
        text_pos: match l.word_at("text_pos").as_deref() {
            Some("end" | "tip") => ArrowTextPos::End,
            Some("mid" | "middle" | "center") => ArrowTextPos::Mid,
            _ => ArrowTextPos::Start,
        },
        draw_box: l.bool_at("box").unwrap_or(false),
        box_bg: l.color_or("box_bg", Color::WHITE),
        box_border: match l.field("box_border") {
            Some(given) => named_color(Some(given), l.theme),
            None => Some(color),
        },
        text_size: l.number("text_size", 0.028, 0.012..=0.10),
    })
}

fn annotation(l: &mut LayerJson) -> Result<LayerKind, String> {
    let coords = coords(l);
    Ok(LayerKind::Annotation {
        text: l.string_at("text"),
        x: l.required("x")?,
        y: l.required("y")?,
        coords,
        angle: l.f64_at("angle"),
        angle_data: number_pair(l.field("angle_data"))
            .filter(|&direction| direction != (0.0, 0.0))
            .or_else(|| l.f64_at("slope").map(|slope| (1.0, slope))),
        color: l.color_or("color", Color::BLACK),
        size: l.number("size", 0.032, 0.010..=0.12),
        align: text_align(l.field("align")),
        clip: l
            .bool_at("clip")
            .unwrap_or(coords == AnnotationCoords::Data),
        bg: named_color(l.first_of(&["bg", "bg_color"]), l.theme),
        bg_alpha: l.number("bg_alpha", 0.85, UNIT),
        border: l.color("border"),
        rx: l.number("rx", 4.0, 0.0..=20.0),
    })
}

fn coords(l: &LayerJson) -> AnnotationCoords {
    match l.word_at("coords").as_deref() {
        Some("axes" | "frame" | "rel" | "relative") => AnnotationCoords::Axes,
        Some("ndc" | "canvas" | "figure") => AnnotationCoords::Ndc,
        _ => AnnotationCoords::Data,
    }
}

/// ROOT's text alignment code, given as such or in words; centred both ways if it is neither.
fn text_align(v: Option<&Value>) -> u8 {
    const CENTERED: u8 = 22;
    let Some(v) = v else {
        return CENTERED;
    };
    if let Some(code @ 11..=33) = v.as_u64() {
        return code as u8;
    }
    let words = v
        .as_str()
        .map(|s| s.trim().to_ascii_lowercase().replace(['_', ' '], "-"));
    match words.as_deref() {
        Some("left" | "center-left" | "middle-left") => 12,
        Some("right" | "center-right" | "middle-right") => 32,
        Some("bottom-left" | "lower-left") => 11,
        Some("bottom-center" | "bottom") => 21,
        Some("bottom-right" | "lower-right") => 31,
        Some("top-left" | "upper-left") => 13,
        Some("top-center" | "top") => 23,
        Some("top-right" | "upper-right") => 33,
        _ => CENTERED,
    }
}
