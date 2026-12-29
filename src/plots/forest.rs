//! Horizontal measurement summary / forest plot (`hep-fig forest`).
//!
//! Displays a list of independent measurements (signal strengths, cross sections, or physics
//! parameters) with inner statistical and outer total uncertainty bars, an optional vertical
//! reference prediction band, horizontal section dividers, and right-aligned numeric readouts.

use std::path::Path;

use serde_json::Value;

use crate::files;
use crate::json::{self, Fields as _};
use crate::render::axis::{self, Divisions};
use crate::render::pad::Frame;
use crate::render::{marker, Color, Stroke};

use super::binning::extent;
use super::sheet::{page, within, Marker, Sheet};
use super::{hex, parse_marker, precision, Canvas, LineStyle, Meta, Theme};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig forest <spec.json> --out <file>",
  "fields": {
    "entries": [{
      "label": "string — row label (ROOT TLatex supported)",
      "value": "number — central measured value",
      "stat": "number (optional) — symmetric statistical uncertainty",
      "stat_lo": "number (optional) — downward stat uncertainty (overrides stat)",
      "stat_hi": "number (optional) — upward stat uncertainty (overrides stat)",
      "syst": "number (optional) — symmetric systematic uncertainty (added in quadrature)",
      "syst_lo": "number (optional)", "syst_hi": "number (optional)",
      "tot": "number (optional) — symmetric total uncertainty",
      "tot_lo": "number (optional)", "tot_hi": "number (optional)",
      "color": "#RRGGBB, named colour, or C0..C9 (optional)",
      "marker": "circle (o) | square (s) | diamond (d) | ... | ROOT code (default: 20, or 21 for bold)",
      "marker_edge_color": "colour (optional contrasting outline around markers)",
      "clip_markers": "bool (optional override of top-level clip_markers)",
      "bold": "bool (default: false) — highlight summary/combined row",
      "divider_above": "bool (default: false) — draw horizontal divider above this row"
    }],
    "ref_value": "number (optional) — vertical theory/SM reference value",
    "ref_err": "number (optional) — symmetric uncertainty band around ref_value",
    "ref_label": "string (optional) — legend label for the reference line/band",
    "clip_markers": "bool (default: true)",
    "vlines": "[number | {x, label, color, style, width}]", "hlines": "[number | {y, label, color, style, width}]",
    "annotations": "[{text, x, y, coords, angle, angle_data, slope, color, size, align, clip, bg_color, bg_alpha}]",
    "show_values": "bool (default: true) — print numeric values on the right",
    "precision": "integer (default: 2) — decimal places in right-hand column",
    "unit": "string (optional) — unit suffix for right-hand values",
    "x_title": "string", "x_range": "[min, max]",
    "cms_label": "string", "lumi_label": "string"
  }
}"##;

#[derive(Debug, Clone)]
pub struct ForestEntry {
    pub label: String,
    pub value: f64,
    pub stat_lo: Option<f64>,
    pub stat_hi: Option<f64>,
    pub tot_lo: f64,
    pub tot_hi: f64,
    pub color: Color,
    pub marker: i32,
    pub marker_edge_color: Option<Color>,
    pub clip_markers: Option<bool>,
    pub bold: bool,
    pub divider_above: bool,
}

#[derive(Debug, Clone)]
pub struct ForestSpec {
    pub meta: Meta,
    pub entries: Vec<ForestEntry>,
    pub ref_value: Option<f64>,
    pub ref_err: Option<f64>,
    pub ref_label: String,
    pub show_values: bool,
    pub precision: usize,
    pub unit: String,
}

/// Row height, header key height, and frame margins in pixels.
const ROW: f64 = 46.0;
const KEY: f64 = 42.0;
const TOP: f64 = 58.0;
const BOTTOM: f64 = 86.0;

/// Stroke widths for total and statistical error bars in line units.
const TOTAL_PEN: f64 = 1.9;
const STAT_PEN: f64 = 4.4;

const BLUE: &str = "#1F5A99";
const REFERENCE: &str = "#3D9350";

impl ForestSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v = json::parse(text)?;
        let meta = Meta::from_json(&v, "Measured value", "", false);
        let items = v.array_at("entries").ok_or("missing array \"entries\"")?;
        if items.is_empty() {
            return Err("\"entries\" cannot be empty".into());
        }
        let entries = items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                ForestEntry::from_json(item, meta.theme)
                    .ok_or_else(|| format!("entries[{i}] missing numeric \"value\""))
            })
            .collect::<Result<_, _>>()?;
        Ok(ForestSpec {
            meta,
            entries,
            ref_value: v.f64_at("ref_value"),
            ref_err: v.f64_at("ref_err").map(f64::abs),
            ref_label: v.str_at("ref_label").unwrap_or("SM prediction").to_string(),
            show_values: v.bool_at("show_values").unwrap_or(true),
            precision: precision(&v),
            unit: v.string_at("unit"),
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        files::read(path, Self::from_json)
    }

    /// Computes the x-axis range covering all error bars and any reference band, with horizontal padding.
    fn x_range(&self) -> (f64, f64) {
        let err = self.ref_err.unwrap_or(0.0);
        let entries = self.entries.iter();
        let ends = entries
            .flat_map(|e| [e.value - e.tot_lo, e.value + e.tot_hi])
            .chain(self.ref_value.into_iter().flat_map(|v| [v - err, v + err]));
        let (lo, hi) = extent(ends, false).unwrap_or((0.0, 0.0));
        let span = (hi - lo).max(0.2);
        (lo - 0.16 * span, hi + 0.16 * span)
    }
}

impl ForestEntry {
    /// Parses one forest entry, returning `None` if it lacks a numeric value.
    fn from_json(v: &Value, theme: Theme) -> Option<Self> {
        // Prefer the directional error key, falling back to the symmetric error.
        let error = |side: &str, both: &str| {
            let given = v.f64_at(side).or_else(|| v.f64_at(both));
            given.map(f64::abs)
        };
        let total = |side: &str, stat: Option<f64>, syst: Option<f64>| {
            error(side, "tot").unwrap_or(stat.unwrap_or(0.0).hypot(syst.unwrap_or(0.0)))
        };
        let stat_lo = error("stat_lo", "stat");
        let stat_hi = error("stat_hi", "stat");
        let bold = v.bool_at("bold").unwrap_or(false);
        let (color, marker) = if bold {
            (Color::BLACK, 21)
        } else {
            (hex(BLUE), 20)
        };
        Some(ForestEntry {
            label: v.str_at("label").unwrap_or("Entry").to_string(),
            value: v.f64_at("value")?,
            stat_lo,
            stat_hi,
            tot_lo: total("tot_lo", stat_lo, error("syst_lo", "syst")),
            tot_hi: total("tot_hi", stat_hi, error("syst_hi", "syst")),
            color: v.color_at("color", theme).unwrap_or(color),
            marker: parse_marker(v.get("marker"), Some(marker)).unwrap_or(marker),
            marker_edge_color: v.color_at("marker_edge_color", theme),
            clip_markers: v.bool_at("clip_markers"),
            bold,
            divider_above: v.bool_at("divider_above").unwrap_or(false),
        })
    }

    /// Wraps `text` in `#bf{...}` when this entry is marked bold.
    fn styled(&self, text: String) -> String {
        if self.bold {
            format!("#bf{{{text}}}")
        } else {
            text
        }
    }

    /// Formats the central value with symmetric `±` or asymmetric `^{+hi}_{-lo}` errors depending on displayed digits.
    fn readout(&self, precision: usize, unit: &str) -> String {
        let (value, lo, hi) = (self.value, self.tot_lo, self.tot_hi);
        let half_digit = 0.5 * 10f64.powi(-(precision as i32));
        let mut text = if (lo - hi).abs() <= half_digit {
            format!("{value:.precision$} #pm {hi:.precision$}")
        } else {
            format!("{value:.precision$} ^{{+{hi:.precision$}}}_{{-{lo:.precision$}}}")
        };
        if !unit.is_empty() {
            text = format!("{text} {unit}");
        }
        self.styled(text)
    }
}

/// Pixel y coordinate at the vertical center of row `i`.
fn row_middle(rows: &Frame, i: usize) -> f64 {
    rows.top + (i as f64 + 0.5) * ROW
}

/// Draws major ticks along the bottom frame edge and shorter mirrored ticks along the top edge.
fn draw_x_ticks(fig: &mut Sheet, divisions: &Divisions) {
    let (f, pen) = (fig.frame, fig.frame_pen());
    let longest = fig.meta.theme.x_tick_size * (f.x1 - f.x0) / fig.rect.w * fig.rect.h;
    for t in &divisions.ticks {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        let length = longest * 0.5f64.powi(t.rank as i32);
        fig.canvas.line(x, f.bottom - length, x, f.bottom, &pen);
        fig.canvas.line(x, f.top, x, f.top + length * 0.65, &pen);
    }
}

/// Draws the shaded reference band and vertical reference line.
fn draw_reference(fig: &mut Sheet, spec: &ForestSpec) {
    let Some(value) = spec.ref_value else {
        return;
    };
    let f = fig.frame;
    if let Some(err) = spec.ref_err.filter(|&err| err > 0.0) {
        let (left, right) = (fig.px(value - err), fig.px(value + err));
        fig.canvas
            .root_box(left, f.top, right, f.bottom, hex(REFERENCE), 0.20);
    }
    let pen = LineStyle::Dashed.stroke(&fig.canvas, hex(REFERENCE), 1.8);
    let x = fig.px(value);
    fig.canvas.line(x, f.top, x, f.bottom, &pen);
}

/// Draws one measurement row: background tint, divider line, error bars, and marker.
fn draw_entry(fig: &mut Sheet, e: &ForestEntry, y: f64) {
    let (f, unit) = (fig.frame, fig.canvas.line_unit());
    let (top, bottom) = (y - 0.5 * ROW, y + 0.5 * ROW);
    if e.bold {
        let tint = Color(0.94, 0.96, 0.99);
        fig.canvas.root_box(f.x0, top, f.x1, bottom, tint, 1.0);
    }
    if e.divider_above {
        let pen = Stroke::solid(Color(0.55, 0.55, 0.55), 1.3 * unit);
        fig.canvas.line(f.x0, top, f.x1, top, &pen);
    }

    let (left, right) = (fig.px(e.value - e.tot_lo), fig.px(e.value + e.tot_hi));
    let total = Stroke::solid(e.color, TOTAL_PEN * unit);
    fig.canvas.line(left, y, right, y, &total);
    let cap = 5.5;
    for (x, error) in [(left, e.tot_lo), (right, e.tot_hi)] {
        if error > 0.0 {
            fig.canvas.line(x, y - cap, x, y + cap, &total);
        }
    }
    if let (Some(lo), Some(hi)) = (e.stat_lo, e.stat_hi) {
        if lo > 0.0 || hi > 0.0 {
            let (left, right) = (fig.px(e.value - lo), fig.px(e.value + hi));
            let stat = Stroke::solid(e.color, STAT_PEN * unit);
            fig.canvas.line(left, y, right, y, &stat);
        }
    }

    let marker = Marker {
        style: e.marker,
        size: if e.bold { 1.45 } else { 1.3 },
        color: e.color,
        edge: e.marker_edge_color,
        clip: e.clip_markers.unwrap_or(fig.meta.clip_markers),
    };
    let inside = within(e.value, f.xmin, f.xmax);
    fig.marker_at((fig.px(e.value), y), inside, marker);
}

/// Draws the inline legend strip at `y` above the rows explaining error bars and reference band.
fn draw_key(fig: &mut Sheet, spec: &ForestSpec, y: f64) {
    let unit = fig.canvas.line_unit();
    let size = 0.032;
    let mut x = fig.frame.x0 + 16.0;
    let has_stat = |e: &ForestEntry| e.stat_lo.is_some() || e.stat_hi.is_some();
    let has_stat = spec.entries.iter().any(has_stat);
    let (label, len) = if has_stat {
        ("Stat. (thick) / Total (thin)", 32.0)
    } else {
        ("Measurement #pm Total", 28.0)
    };
    let total = Stroke::solid(hex(BLUE), TOTAL_PEN * unit);
    fig.canvas.line(x, y, x + len, y, &total);
    if has_stat {
        let stat = Stroke::solid(hex(BLUE), STAT_PEN * unit);
        fig.canvas.line(x + 8.0, y, x + 24.0, y, &stat);
    }
    marker::draw(&mut fig.canvas, 20, x + 0.5 * len, y, 1.2, hex(BLUE));
    fig.text(label, x + (len + 8.0), y, size, 12)
        .draw(&mut fig.canvas, &fig.pad);

    if spec.ref_value.is_some() {
        x += len + 24.0 + fig.text_width(label, size);
        if spec.ref_err.unwrap_or(0.0) > 0.0 {
            fig.canvas
                .root_box(x, y - 8.0, x + 24.0, y + 8.0, hex(REFERENCE), 0.22);
        }
        let pen = LineStyle::Dashed.stroke(&fig.canvas, hex(REFERENCE), 1.8);
        fig.canvas.line(x + 12.0, y - 9.0, x + 12.0, y + 9.0, &pen);
        fig.text(&spec.ref_label, x + 32.0, y, size, 12)
            .draw(&mut fig.canvas, &fig.pad);
    }
}

/// Scales `size` down if the widest string in `texts` exceeds `room` pixels.
fn fitted_size(fig: &Sheet, texts: &[String], size: f64, room: f64) -> f64 {
    let widths = texts.iter().map(|text| fig.text_width(text, size));
    let widest = widths.fold(0.0f64, f64::max);
    if widest > room {
        size * (room / widest)
    } else {
        size
    }
}

/// Draws row labels to the left of the frame along with extended section dividers.
fn draw_names(fig: &mut Sheet, spec: &ForestSpec) {
    let rows = fig.frame;
    let names: Vec<String> = spec
        .entries
        .iter()
        .map(|e| e.styled(e.label.clone()))
        .collect();
    let size = fitted_size(fig, &names, 0.036, (rows.x0 - 24.0).max(80.0));
    let divider = Stroke::solid(Color(0.75, 0.75, 0.75), fig.canvas.line_unit());
    for (i, (name, e)) in names.iter().zip(&spec.entries).enumerate() {
        let y = row_middle(&rows, i);
        fig.text(name, rows.x0 - 12.0, y, size, 32)
            .draw(&mut fig.canvas, &fig.pad);
        if e.divider_above {
            let y = y - 0.5 * ROW;
            fig.canvas.line(18.0, y, rows.x0 - 6.0, y, &divider);
            if spec.show_values {
                let right = fig.rect.w - 16.0;
                fig.canvas.line(rows.x1 + 6.0, y, right, y, &divider);
            }
        }
    }
}

/// Draws formatted numeric value readouts to the right of the frame.
fn draw_readouts(fig: &mut Sheet, spec: &ForestSpec) {
    let rows = fig.frame;
    let readouts: Vec<String> = spec
        .entries
        .iter()
        .map(|e| e.readout(spec.precision, &spec.unit))
        .collect();
    let room = (fig.rect.w - rows.x1 - 24.0).max(80.0);
    let size = fitted_size(fig, &readouts, 0.034, room);
    for (i, readout) in readouts.iter().enumerate() {
        fig.text(readout, rows.x1 + 14.0, row_middle(&rows, i), size, 12)
            .draw(&mut fig.canvas, &fig.pad);
    }
}

/// Render a horizontal measurement summary / forest plot.
pub fn draw(spec: &ForestSpec) -> Result<Canvas, String> {
    let meta = &spec.meta;
    let n = spec.entries.len();
    let height = (TOP + (KEY + n as f64 * ROW) + BOTTOM).max(400.0);
    let (canvas, rect) = page(meta, (960.0, height));
    let (xmin, xmax) = meta.x_range.unwrap_or_else(|| spec.x_range());
    let right_margin = if spec.show_values { 0.23 } else { 0.04 };
    let (bottom, top) = (BOTTOM / rect.h, TOP / rect.h);
    let frame = rect.frame(0.23, right_margin, bottom, top, xmin, xmax, 0.0, n as f64);
    let mut fig = Sheet::with_frame(canvas, rect, meta, frame);
    let whole = fig.frame;
    let rows = Frame {
        top: whole.top + KEY,
        ..whole
    };
    let xdiv = axis::linear(whole.xmin, whole.xmax, 508);
    let grid_to = meta.theme.grid.then_some(rows.top);
    fig.x_axis(&xdiv, 0.010, grid_to);

    fig.frame = rows;
    fig.begin_clip();
    fig.ref_lines(&meta.vlines, &meta.hlines);
    draw_reference(&mut fig, spec);
    for (i, e) in spec.entries.iter().enumerate() {
        draw_entry(&mut fig, e, row_middle(&rows, i));
    }
    fig.annotations(true);
    fig.canvas.end_clip();

    let strip_edge = Stroke::solid(Color(0.82, 0.82, 0.82), fig.canvas.line_unit());
    fig.canvas
        .line(rows.x0, rows.top, rows.x1, rows.top, &strip_edge);
    draw_key(&mut fig, spec, whole.top + 0.5 * KEY);

    fig.frame = whole;
    draw_x_ticks(&mut fig, &xdiv);
    fig.outline_frame();
    fig.whole_markers();
    fig.frame = rows;
    fig.annotations(false);

    draw_names(&mut fig, spec);
    // Align the experiment header across both the plot frame and the right-hand readout column.
    let mut right = whole.x1;
    if spec.show_values {
        draw_readouts(&mut fig, spec);
        right = rect.w - 18.0;
    }
    for (text, x, size, align) in [
        (&meta.cms_label, whole.x0, 0.042, 11),
        (&meta.lumi_label, right, 0.040, 31),
    ] {
        fig.text(text, x, whole.top - 10.0, size, align)
            .draw(&mut fig.canvas, &fig.pad);
    }
    fig.x_title(rows.bottom + 54.0);
    Ok(fig.canvas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_forest_summary_with_ref_band() {
        let json = r#"{
            "x_title": "Signal strength #mu",
            "ref_value": 1.0,
            "ref_err": 0.05,
            "entries": [
                {"label": "Channel A", "value": 1.08, "stat": 0.14, "syst": 0.10},
                {"label": "Channel B", "value": 0.94, "stat": 0.16, "syst": 0.09},
                {"label": "Combined", "value": 1.02, "stat": 0.10, "syst": 0.07, "bold": true, "divider_above": true}
            ]
        }"#;
        let spec = ForestSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Combined") && svg.contains("SM prediction"));
    }

    #[test]
    fn supports_named_markers_outlines_vlines_and_annotations() {
        let json = r#"{
            "x_title": "Signal strength #mu",
            "clip_markers": false,
            "vlines": [{"x": 1.0, "label": "SM", "color": "seagreen"}],
            "annotations": [{"text": "Run 2 + Run 3", "x": 0.85, "y": 0.88, "coords": "axes"}],
            "entries": [
                {"label": "Channel A", "value": 1.08, "stat": 0.14, "syst": 0.10, "marker": "diamond", "marker_edge_color": "white"},
                {"label": "Combined", "value": 1.02, "stat": 0.10, "syst": 0.07, "bold": true, "marker": "square"}
            ]
        }"#;
        let spec = ForestSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("Run 2 + Run 3"));
    }
}
