//! Declarative Scene IR (`FigureSpec`) and JSON parser for multi-panel, sidebar, and inset HEP
//! publication figures (`hep-fig figure`).

use std::ops::RangeInclusive;

use serde_json::Value;

use crate::json::{rising_pair, Fields as _};
use crate::plots::cmap::{NamedPalette, RasterMode};
use crate::plots::{
    parse_legend_band_lines, parse_marker, AnnotationCoords, Experiment, LabelLoc, LegendPlacement,
    LineStyle, Theme, TitleAlign, UnifiedLegendEntry,
};
use crate::render::axis::{BracketTierSpec, TickDir};
use crate::render::Color;

use super::fields::{clamped, named_color, number_pair, SceneFields as _, UNIT};

mod layers;

/// Machine-readable JSON schema & example for `hep-fig schema figure`.
pub const SCHEMA: &str = r##"{
  "command": "hep-fig figure <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] [--out PATH]",
  "description": "Declarative multi-panel, sidebar, and inset HEP figure engine supporting 15 z-ordered layer types",
  "schema": {
    "width": "number (optional; auto: 800 single, 860 stack_v, 1100 sidebar, 1200 1x2 grid)",
    "height": "number (optional; auto: 600 single, 720 2-pad, 860 3-pad)",
    "experiment": "cms | atlas | lhcb | alice | dune | none (default: cms)",
    "status": "string (default: Preliminary)",
    "cms_label": "string (optional override of experiment+status stamp)",
    "lumi_label": "string (optional luminosity / sqrt(s) text)",
    "header_left": "string (optional figure-level top-left header)",
    "header_right": "string (optional figure-level top-right header)",
    "extra_lines": ["string"],
    "label_loc": "0..5 | above | inside | stacked | split | atlas | top-right",
    "suptitle": "string (optional figure-wide super-title)",
    "footnote": "string (optional figure-wide bottom footnote)",
    "layout": {
      "kind": "single | stack_v | grid",
      "heights": ["number (relative pad weights)"],
      "rows": "integer (grid rows)",
      "cols": "integer (grid cols)",
      "shared_x": "bool (default: true for stack_v)",
      "gap": "number (vertical pad gap in px, or canvas fraction if 0 < gap < 1)",
      "col_gap": "number",
      "row_gap": "number"
    },
    "sidebar": {
      "side": "right",
      "width_frac": "number (default: 0.34)",
      "blocks": [
        {"kind": "legend", "title": "string", "panel": 0, "ncol": 1, "frame": true, "bg": "#FFFFFF", "alpha": 1.0},
        {"kind": "style_key", "title": "string", "entries": ["UnifiedLegendEntry"], "frame": true},
        {"kind": "note", "text": "string", "bg": "#F7F8FA", "border": "#D0D5DD", "rx": 6.0, "size": 0.025}
      ]
    },
    "panels": [{
      "id": "string",
      "title": "string",
      "inset": {"parent": 0, "rect": ["fx", "fy", "fw", "fh"]},
      "x_axis": {
        "title": "string", "range": ["min", "max"], "log": false,
        "categories": ["string"], "label_angle": -45.0, "label_size": 0.032,
        "tick_dir": "in | out | both", "show_labels": true,
        "brackets": [{"caption": "string", "spans": [[1, 3, "label"]]}]
      },
      "y_axis": {"title": "string", "range": ["min", "max"], "log": false, "categories": ["string"], "tick_dir": "in", "color": "#000000"},
      "y2_axis": {"title": "string", "range": ["min", "max"], "log": false, "color": "#BD1F01", "tick_dir": "in"},
      "x2_axis": {"title": "string", "range": ["min", "max"], "log": false, "tick_dir": "in"},
      "grid": {"x": true, "y": true, "minor_x": false, "minor_y": false, "style": "dotted", "color": "#BFBFBF", "over_heatmap": false},
      "colorbar": {"show": true, "title": "string", "palette": "viridis", "z_range": ["min", "max"], "log_z": false, "n_levels": 20, "z_levels": [], "reversed": false, "custom_stops": []},
      "header": {"show": true, "cms_label": "string", "lumi_label": "string", "extra_lines": [], "label_loc": 0},
      "legend": {"pos": "auto | top-right | top-left | bottom-right | bottom-left | top-center | bottom-center | outside-right | none", "anchor": ["fx", "fy"], "ncol": 1, "title": "string", "frame": true, "bg": "#FFFFFF", "alpha": 1.0, "size": 0.030, "entries": []},
      "layers": [
        "hist_stack | hist | data | curve | band | heatmap | contours | bars | error_rows | vspan | hspan | vline | hline | arrow | annotation"
      ]
    }]
  },
  "minimal_example": {
    "experiment": "cms",
    "status": "Preliminary",
    "lumi_label": "138 fb^{-1} (13 TeV)",
    "layout": {"kind": "stack_v", "heights": [3.0, 1.0], "shared_x": true},
    "panels": [
      {
        "y_axis": {"title": "Events / bin", "log": true},
        "layers": [
          {"kind": "hist_stack", "edges": [0, 1, 2, 3], "series": [{"label": "SM Bkg", "values": [80, 32, 9], "color": "#3F90DA"}], "uncertainty": {"label": "SM unc.", "errors": [8, 4, 2], "hatch": "///"}},
          {"kind": "data", "edges": [0, 1, 2, 3], "values": [84, 29, 11], "label": "Data", "error_mode": "garwood"}
        ]
      },
      {
        "x_axis": {"title": "m_{T2} [GeV]"},
        "y_axis": {"title": "Data / Pred.", "range": [0.0, 2.0]},
        "layers": [
          {"kind": "hline", "y": 1.0, "style": "dashed", "color": "#666666"},
          {"kind": "data", "edges": [0, 1, 2, 3], "values": [1.05, 0.91, 1.22], "errors": [0.12, 0.17, 0.37]}
        ]
      }
    ]
  }
}"##;

/// Top-level figure layout kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutKind {
    #[default]
    Single,
    StackV,
    Grid,
}

/// Figure-level multi-panel layout specification.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutSpec {
    pub kind: LayoutKind,
    pub heights: Vec<f64>,
    pub rows: usize,
    pub cols: usize,
    pub shared_x: bool,
    /// Vertical gap between pads in `stack_v` (`None` = layout default; `< 1.0` treated as canvas fraction, `>= 1.0` as px).
    pub gap: Option<f64>,
    /// Horizontal gap between grid columns (`None` = auto).
    pub col_gap: Option<f64>,
    /// Vertical gap between grid rows (`None` = auto).
    pub row_gap: Option<f64>,
}

/// Which side a sidebar attaches to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarSide {
    #[default]
    Right,
}

/// One stacked content block inside the right sidebar.
#[derive(Debug, Clone, PartialEq)]
pub enum SidebarBlock {
    Legend {
        title: Option<String>,
        panel: usize,
        ncol: usize,
        frame: bool,
        bg: Color,
        alpha: f64,
        border: Color,
        size: Option<f64>,
        entries: Option<Vec<UnifiedLegendEntry>>,
    },
    StyleKey {
        title: Option<String>,
        entries: Vec<UnifiedLegendEntry>,
        ncol: usize,
        frame: bool,
        bg: Color,
        alpha: f64,
        border: Color,
        size: Option<f64>,
    },
    Note {
        text: String,
        title: Option<String>,
        bg: Color,
        alpha: f64,
        border: Option<Color>,
        rx: f64,
        size: f64,
        color: Color,
    },
}

/// Optional right-hand sidebar containing stacked legends, style keys, and text notes.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarSpec {
    pub side: SidebarSide,
    pub width_frac: f64,
    pub blocks: Vec<SidebarBlock>,
}

/// Optional inset placement relative to a parent panel's frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InsetSpec {
    pub parent: usize,
    /// `[fx, fy, fw, fh]` in parent axes fractions (`(0, 0)` bottom-left, `(1, 1)` top-right).
    pub rect: [f64; 4],
}

/// Primary X or Y axis configuration on a panel.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AxisSpec {
    pub title: String,
    pub range: Option<(f64, f64)>,
    pub log: bool,
    pub categories: Vec<String>,
    pub label_angle: Option<f64>,
    pub label_size: Option<f64>,
    pub tick_dir: TickDir,
    pub show_labels: Option<bool>,
    pub color: Option<Color>,
    pub brackets: Vec<BracketTierSpec>,
}

/// Optional secondary right Y-axis (`y2_axis`) or top X-axis (`x2_axis`).
#[derive(Debug, Clone, PartialEq)]
pub struct SecondaryAxisSpec {
    pub title: String,
    pub range: Option<(f64, f64)>,
    pub log: bool,
    pub color: Option<Color>,
    pub tick_dir: TickDir,
}

/// Per-panel grid configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelGridSpec {
    pub x: bool,
    pub y: bool,
    pub minor_x: bool,
    pub minor_y: bool,
    pub style: LineStyle,
    pub color: Option<Color>,
    pub width: f64,
    pub alpha: f64,
    pub over_heatmap: bool,
    pub explicit: bool,
}

impl PanelGridSpec {
    pub fn from_theme(theme: Theme) -> Self {
        Self {
            x: theme.grid,
            y: theme.grid,
            minor_x: false,
            minor_y: false,
            style: LineStyle::Dotted,
            color: None,
            width: 0.9,
            alpha: 1.0,
            over_heatmap: false,
            explicit: false,
        }
    }
}

/// Per-panel colorbar configuration for heatmaps.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorbarSpec {
    pub show: bool,
    pub title: String,
    pub palette: NamedPalette,
    pub palette_reversed: bool,
    pub z_range: Option<(f64, f64)>,
    pub log_z: bool,
    pub n_levels: Option<usize>,
    pub z_levels: Option<Vec<f64>>,
    /// Invert colorbar direction (`z_min` at TOP, `z_max` at BOTTOM).
    pub reversed: bool,
    pub custom_stops: Vec<(f64, Color)>,
    pub tick_dir: TickDir,
}

impl Default for ColorbarSpec {
    fn default() -> Self {
        Self {
            show: true,
            title: String::new(),
            palette: NamedPalette::Viridis,
            palette_reversed: false,
            z_range: None,
            log_z: false,
            n_levels: None,
            z_levels: None,
            reversed: false,
            custom_stops: Vec::new(),
            tick_dir: TickDir::In,
        }
    }
}

/// Optional per-panel experiment stamp / header override.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelHeaderSpec {
    pub show: bool,
    pub cms_label: Option<String>,
    pub lumi_label: Option<String>,
    pub extra_lines: Option<Vec<String>>,
    pub label_loc: Option<LabelLoc>,
}

/// Per-panel legend configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelLegendSpec {
    pub placement: LegendPlacement,
    pub ncol: usize,
    pub title: Option<String>,
    pub frame: Option<bool>,
    pub bg: Option<Color>,
    pub alpha: Option<f64>,
    pub border: Option<Color>,
    pub size: Option<f64>,
    pub entries: Option<Vec<UnifiedLegendEntry>>,
}

impl Default for PanelLegendSpec {
    fn default() -> Self {
        Self {
            placement: LegendPlacement::Auto,
            ncol: 1,
            title: None,
            frame: None,
            bg: None,
            alpha: None,
            border: None,
            size: None,
            entries: None,
        }
    }
}

/// Which vertical axis a layer binds to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YAxisRef {
    #[default]
    Y1,
    Y2,
}

/// Drawing mode for a single `"hist"` layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistDraw {
    #[default]
    Step,
    StepFilled,
    Bar,
    None,
}

/// Error rendering style for a single `"hist"` layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistErrorStyle {
    #[default]
    None,
    Bars,
    Band,
    Hatch,
}

/// Error bar computation mode for `"data"` layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataErrorMode {
    Explicit,
    Sqrt,
    #[default]
    Garwood,
    None,
}

/// Optional horizontal error bar specification for `"data"` layers.
#[derive(Debug, Clone, PartialEq)]
pub enum XErrSpec {
    None,
    BinWidth,
    Values(Vec<f64>),
}

/// Text placement along an `"arrow"` layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArrowTextPos {
    #[default]
    Start,
    End,
    Mid,
}

/// One stacked component inside a `"hist_stack"` layer.
#[derive(Debug, Clone, PartialEq)]
pub struct StackSeriesSpec {
    pub label: String,
    pub values: Vec<f64>,
    pub color: Color,
    pub alpha: f64,
    pub line_color: Option<Color>,
    pub line_width: f64,
    pub hatch: Option<String>,
}

/// Total uncertainty band on top of a `"hist_stack"` layer.
#[derive(Debug, Clone, PartialEq)]
pub struct StackUncertaintySpec {
    pub label: String,
    pub errors_lo: Vec<f64>,
    pub errors_hi: Vec<f64>,
    pub color: Color,
    pub hatch: Option<String>,
    pub fill: Option<Color>,
    pub alpha: f64,
}

/// One z-ordered drawable layer inside a panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub zorder: f64,
    pub kind: LayerKind,
}

/// All 15 declarative layer primitives supported by the Scene Engine.
#[derive(Debug, Clone, PartialEq)]
pub enum LayerKind {
    HistStack {
        edges: Option<Vec<f64>>,
        series: Vec<StackSeriesSpec>,
        uncertainty: Option<StackUncertaintySpec>,
    },
    Hist {
        edges: Option<Vec<f64>>,
        values: Vec<f64>,
        errors_lo: Option<Vec<f64>>,
        errors_hi: Option<Vec<f64>>,
        label: String,
        draw: HistDraw,
        color: Color,
        alpha: f64,
        style: LineStyle,
        width: f64,
        hatch: Option<String>,
        error_style: HistErrorStyle,
        error_color: Option<Color>,
        error_hatch: String,
        axis: YAxisRef,
    },
    Data {
        edges: Option<Vec<f64>>,
        x: Option<Vec<f64>>,
        values: Vec<f64>,
        errors_lo: Option<Vec<f64>>,
        errors_hi: Option<Vec<f64>>,
        x_err: XErrSpec,
        syst_lo: Option<Vec<f64>>,
        syst_hi: Option<Vec<f64>>,
        error_mode: DataErrorMode,
        label: String,
        color: Color,
        marker: Option<i32>,
        marker_size: f64,
        marker_edge: Option<Color>,
        clip_markers: Option<bool>,
        draw_zero_bars: bool,
        offscale_arrows: bool,
        axis: YAxisRef,
    },
    Curve {
        segments: Vec<Vec<(f64, f64)>>,
        label: String,
        color: Color,
        width: f64,
        style: LineStyle,
        alpha: f64,
        round: bool,
        glow_alpha: Option<f64>,
        glow_width: Option<f64>,
        marker: Option<i32>,
        marker_size: f64,
        marker_edge: Option<Color>,
        clip_markers: Option<bool>,
        legend_band_lines: Option<(Color, f64, LineStyle)>,
        legend_fill: Option<(Color, f64)>,
        axis: YAxisRef,
    },
    Band {
        x: Vec<f64>,
        y_lo: Vec<f64>,
        y_hi: Vec<f64>,
        y: Vec<f64>,
        x_lo: Vec<f64>,
        x_hi: Vec<f64>,
        polygons: Vec<Vec<(f64, f64)>>,
        even_odd: bool,
        label: String,
        color: Color,
        alpha: f64,
        hatch: Option<String>,
        hatch_color: Option<Color>,
        hatch_width: f64,
        hatch_spacing: f64,
        hatch_alpha: f64,
        edge_color: Option<Color>,
        edge_style: LineStyle,
        edge_width: f64,
        center_x: Vec<f64>,
        center_y: Vec<f64>,
        center_style: LineStyle,
        center_color: Option<Color>,
        center_width: f64,
        legend_band_lines: Option<(Color, f64, LineStyle)>,
        axis: YAxisRef,
    },
    Heatmap {
        x_edges: Option<Vec<f64>>,
        y_edges: Option<Vec<f64>>,
        values: Vec<Vec<f64>>,
        scatter: Vec<(f64, f64, f64)>,
        nx: usize,
        ny: usize,
        delaunay_log_z: Option<bool>,
        mask_zeros: bool,
        clip_polygon: Option<Vec<(f64, f64)>>,
        rasterize: RasterMode,
        annotate: bool,
        fmt: String,
        text_size: Option<f64>,
    },
    Contours {
        x_centers: Option<Vec<f64>>,
        y_centers: Option<Vec<f64>>,
        values: Option<Vec<Vec<f64>>>,
        from_heatmap: bool,
        levels: Vec<f64>,
        smooth: bool,
        labels: bool,
        label_fmt: String,
        color: Color,
        width: f64,
        style: LineStyle,
        legend_label: Option<String>,
    },
    Bars {
        x: Option<Vec<f64>>,
        edges: Option<Vec<f64>>,
        values: Vec<f64>,
        baseline: f64,
        width_frac: f64,
        label: String,
        color: Color,
        pos_color: Option<Color>,
        neg_color: Option<Color>,
        alpha: f64,
        hatch: Option<String>,
        edge_color: Option<Color>,
        horizontal: bool,
        axis: YAxisRef,
    },
    ErrorRows {
        y_positions: Option<Vec<f64>>,
        values: Vec<f64>,
        stat_lo: Option<Vec<f64>>,
        stat_hi: Option<Vec<f64>>,
        tot_lo: Option<Vec<f64>>,
        tot_hi: Option<Vec<f64>>,
        label: String,
        color: Color,
        marker: Option<i32>,
        marker_size: f64,
    },
    VSpan {
        x0: f64,
        x1: f64,
        color: Color,
        alpha: f64,
        hatch: Option<String>,
        edge_color: Option<Color>,
        edge_style: LineStyle,
        label: String,
        text: Option<String>,
        text_angle: f64,
        text_size: f64,
        text_color: Color,
    },
    HSpan {
        y0: f64,
        y1: f64,
        color: Color,
        alpha: f64,
        hatch: Option<String>,
        edge_color: Option<Color>,
        edge_style: LineStyle,
        label: String,
        axis: YAxisRef,
    },
    VLine {
        x: f64,
        color: Color,
        style: LineStyle,
        width: f64,
        label: String,
        label_y: Option<f64>,
        label_angle: f64,
    },
    HLine {
        y: f64,
        color: Color,
        style: LineStyle,
        width: f64,
        label: String,
        label_x: Option<f64>,
        axis: YAxisRef,
    },
    Arrow {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        coords: AnnotationCoords,
        color: Color,
        width: f64,
        style: LineStyle,
        both_ends: bool,
        head_len: Option<f64>,
        head_w: Option<f64>,
        text: Option<String>,
        text_pos: ArrowTextPos,
        draw_box: bool,
        box_bg: Color,
        box_border: Option<Color>,
        text_size: f64,
    },
    Annotation {
        text: String,
        x: f64,
        y: f64,
        coords: AnnotationCoords,
        angle: Option<f64>,
        angle_data: Option<(f64, f64)>,
        color: Color,
        size: f64,
        align: u8,
        clip: bool,
        bg: Option<Color>,
        bg_alpha: f64,
        border: Option<Color>,
        rx: f64,
    },
}

/// Complete specification of one panel (main pad or inset).
#[derive(Debug, Clone, PartialEq)]
pub struct PanelSpec {
    pub id: Option<String>,
    pub title: Option<String>,
    pub inset: Option<InsetSpec>,
    pub x_axis: AxisSpec,
    pub y_axis: AxisSpec,
    pub y2_axis: Option<SecondaryAxisSpec>,
    pub x2_axis: Option<SecondaryAxisSpec>,
    pub grid: PanelGridSpec,
    pub colorbar: Option<ColorbarSpec>,
    pub header: Option<PanelHeaderSpec>,
    pub legend: Option<PanelLegendSpec>,
    pub layers: Vec<Layer>,
}

/// Root declarative Scene IR parsed from a `figure` JSON specification.
#[derive(Debug, Clone, PartialEq)]
pub struct FigureSpec {
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub experiment: Experiment,
    pub status: String,
    pub cms_label: String,
    pub lumi_label: String,
    pub header_left: Option<String>,
    pub header_right: Option<String>,
    pub extra_lines: Vec<String>,
    pub label_loc: Option<LabelLoc>,
    pub theme: Theme,
    pub suptitle: Option<String>,
    pub footnote: Option<String>,
    pub layout: LayoutSpec,
    pub sidebar: Option<SidebarSpec>,
    pub panels: Vec<PanelSpec>,
}

impl FigureSpec {
    /// Parse a declarative [`FigureSpec`] from a JSON string.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value =
            serde_json::from_str(text).map_err(|e| format!("invalid figure JSON: {e}"))?;
        Self::from_value(&v)
    }

    /// Parse a declarative [`FigureSpec`] from a [`serde_json::Value`].
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let experiment = v
            .str_at("experiment")
            .and_then(Experiment::parse)
            .unwrap_or(Experiment::Cms);
        let label_loc = LabelLoc::from_json(v.get("label_loc"));
        let title_align = match v.word_at("title_align").as_deref() {
            Some("center" | "centre" | "middle") => Some(TitleAlign::Center),
            Some("end" | "right" | "top") => Some(TitleAlign::End),
            _ => None,
        };
        let theme = Theme::for_experiment(
            experiment,
            label_loc,
            v.bool_at("grid"),
            v.bool_at("legend_frame"),
            title_align,
        );
        let status = v.str_at("status").unwrap_or("Preliminary").to_string();
        let first_text = |keys: &[&str]| v.first_of(keys).and_then(Value::as_str);
        let cms_label = match first_text(&["cms_label", "exp_label"]) {
            Some(explicit) => explicit.to_string(),
            None => experiment.format_stamp(&status),
        };

        let panels = v
            .array_at("panels")
            .ok_or("figure spec missing \"panels\" array")?;
        if panels.is_empty() {
            return Err("figure spec requires at least one panel in \"panels\"".into());
        }
        let panels = panels
            .iter()
            .enumerate()
            .map(|(i, panel)| parse_panel(panel, i, theme))
            .collect::<Result<Vec<_>, _>>()?;
        let main_count = panels.iter().filter(|p| p.inset.is_none()).count();
        if main_count == 0 {
            return Err("figure spec requires at least one non-inset main panel".into());
        }
        for (i, panel) in panels.iter().enumerate() {
            if let Some(InsetSpec { parent, .. }) = panel.inset {
                if parent >= panels.len() || parent == i {
                    return Err(format!("panels[{i}].inset.parent ({parent}) is invalid"));
                }
            }
        }

        let canvas_side = |key: &str| v.f64_at(key).filter(|&side| side >= 100.0);
        Ok(Self {
            width: canvas_side("width"),
            height: canvas_side("height"),
            experiment,
            status,
            cms_label,
            lumi_label: first_text(&["lumi_label", "lumi"])
                .unwrap_or_default()
                .to_string(),
            header_left: v.text_at("header_left"),
            header_right: v.text_at("header_right"),
            extra_lines: v.texts_at("extra_lines"),
            label_loc,
            theme,
            suptitle: v.text_at("suptitle"),
            footnote: v.text_at("footnote"),
            layout: parse_layout(&v["layout"], main_count)?,
            sidebar: v
                .given("sidebar")
                .map(|sidebar| parse_sidebar(sidebar, theme))
                .transpose()?,
            panels,
        })
    }
}

fn parse_layout(v: &Value, main_count: usize) -> Result<LayoutSpec, String> {
    let kind = match v.word_at("kind").as_deref() {
        Some("single") => LayoutKind::Single,
        Some("stack_v" | "stack" | "vstack" | "vertical") => LayoutKind::StackV,
        Some("grid") => LayoutKind::Grid,
        Some(other) => {
            return Err(format!(
                "unknown layout.kind '{other}' (use single, stack_v, or grid)"
            ))
        }
        None if main_count == 1 => LayoutKind::Single,
        None => LayoutKind::StackV,
    };
    let heights = v.numbers("layout", "heights")?.unwrap_or_default();
    // Zero rows or columns delegates grid dimensions to the layout solver.
    let (rows, cols) = if v.is_object() {
        (0, 0)
    } else {
        (main_count, 1)
    };
    let gap = |key: &str| v.f64_at(key).filter(|&gap| gap >= 0.0);
    Ok(LayoutSpec {
        kind,
        heights: heights.into_iter().filter(|&h| h > 0.0).collect(),
        rows: v.count_at("rows").unwrap_or(rows),
        cols: v.count_at("cols").unwrap_or(cols),
        shared_x: v.bool_at("shared_x").unwrap_or(kind == LayoutKind::StackV),
        gap: gap("gap"),
        col_gap: gap("col_gap"),
        row_gap: gap("row_gap"),
    })
}

fn parse_sidebar(v: &Value, theme: Theme) -> Result<SidebarSpec, String> {
    let side = match v.word_at("side").as_deref() {
        None | Some("right") => SidebarSide::Right,
        Some(other) => {
            return Err(format!(
                "unsupported sidebar.side '{other}' (currently only \"right\")"
            ))
        }
    };
    let blocks = v.array_at("blocks").into_iter().flatten().enumerate();
    Ok(SidebarSpec {
        side,
        width_frac: v.number("width_frac", 0.34, 0.14..=0.58),
        blocks: blocks
            .map(|(i, block)| parse_sidebar_block(block, i, theme))
            .collect::<Result<_, _>>()?,
    })
}

fn parse_sidebar_block(v: &Value, index: usize, theme: Theme) -> Result<SidebarBlock, String> {
    let kind = v
        .word_at("kind")
        .ok_or_else(|| format!("sidebar.blocks[{index}] missing \"kind\""))?;
    let title = v.text_at("title");
    let ncol = v.count_at("ncol").unwrap_or(1).max(1);
    let frame = v.bool_at("frame").unwrap_or(true);
    let bg = |default| named_color(v.first_of(&["bg", "bg_color"]), theme).unwrap_or(default);
    let border = |default| v.color_at("border", theme).unwrap_or(default);
    let alpha = v.number("alpha", 1.0, UNIT);
    let entries = parse_unified_entries_opt(v.get("entries"), theme);
    Ok(match kind.as_str() {
        "legend" => SidebarBlock::Legend {
            title,
            panel: v.count_at("panel").unwrap_or(0),
            ncol,
            frame,
            bg: bg(Color::WHITE),
            alpha,
            border: border(Color(0.78, 0.78, 0.78)),
            size: v.positive_at("size"),
            entries,
        },
        "style_key" | "key" => SidebarBlock::StyleKey {
            title,
            entries: entries.unwrap_or_default(),
            ncol,
            frame,
            bg: bg(Color(0.98, 0.985, 0.99)),
            alpha,
            border: border(Color(0.78, 0.80, 0.84)),
            size: v.positive_at("size"),
        },
        "note" | "text" => SidebarBlock::Note {
            text: v.string_at("text"),
            title,
            bg: bg(Color(0.965, 0.97, 0.98)),
            alpha,
            border: match v.get("border") {
                Some(given) => named_color(Some(given), theme),
                None => Some(Color(0.80, 0.82, 0.86)),
            },
            rx: v.number("rx", 6.0, 0.0..=24.0),
            size: v.number("size", 0.024, 0.012..=0.08),
            color: v
                .color_at("color", theme)
                .unwrap_or(Color(0.15, 0.15, 0.15)),
        },
        other => {
            return Err(format!(
                "sidebar.blocks[{index}]: unknown block kind '{other}'"
            ))
        }
    })
}

/// Parse a flexible JSON array of [`UnifiedLegendEntry`] objects.
pub fn parse_unified_entries_opt(
    v: Option<&Value>,
    theme: Theme,
) -> Option<Vec<UnifiedLegendEntry>> {
    let entries = v?.as_array()?.iter();
    Some(
        entries
            .filter_map(|entry| parse_unified_entry(entry, theme))
            .collect(),
    )
}

/// Raw line swatch attributes (`color`, `width`, `style`) parsed from JSON before validation.
type RawLine<'a> = (Option<&'a Value>, Option<&'a Value>, Option<&'a Value>);

/// Each legend swatch component (line, fill, marker) accepts shorthand arrays, nested objects,
/// or flat entry fields; normalize each form into raw fields before resolving colors and styles.
fn parse_unified_entry(item: &Value, theme: Theme) -> Option<UnifiedLegendEntry> {
    let label = item.text_at("label")?;
    let is_header = item
        .first_of(&["is_header", "header"])
        .and_then(Value::as_bool);
    if is_header == Some(true) {
        return Some(UnifiedLegendEntry::header(label));
    }
    let base = item.color_at("color", theme).unwrap_or(Color::BLACK);
    let color_or_base = |v: Option<&Value>| named_color(v, theme).unwrap_or(base);

    let own_alpha = clamped(item.first_of(&["fill_alpha", "alpha"]), 0.35, UNIT);
    let fill = match item.get("fill") {
        Some(Value::Bool(true)) => Some((base, own_alpha)),
        Some(name @ Value::String(_)) => named_color(Some(name), theme).map(|c| (c, own_alpha)),
        // An array shorthand without a color string invalidates the entry.
        Some(Value::Array(list)) => Some((
            named_color(list.first(), theme)?,
            clamped(list.get(1), 1.0, UNIT),
        )),
        Some(Value::Object(o)) => {
            Some((color_or_base(o.get("color")), o.number("alpha", 0.35, UNIT)))
        }
        _ => None,
    };

    let trimmed = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").trim().to_string();
    let hatch = match item.get("hatch") {
        Some(Value::String(pattern)) if !pattern.eq_ignore_ascii_case("none") => Some((
            pattern.clone(),
            item.get("hatch_color"),
            item.get("hatch_alpha"),
        )),
        Some(Value::Array(list)) => Some((trimmed(list.first()), list.get(1), list.get(2))),
        Some(Value::Object(o)) => Some((trimmed(o.get("pattern")), o.get("color"), o.get("alpha"))),
        _ => None,
    }
    .filter(|(pattern, ..)| !pattern.trim().is_empty())
    .map(|(pattern, color, alpha)| (pattern, color_or_base(color), clamped(alpha, 0.85, UNIT)));

    let read_line = |(color, width, style): RawLine,
                     default_width: f64,
                     widths: RangeInclusive<f64>,
                     default_style: LineStyle| {
        let style = LineStyle::parse(style.and_then(Value::as_str), default_style);
        (!style.is_none()).then(|| {
            let width = clamped(width, default_width, widths);
            (color_or_base(color), width, style)
        })
    };
    let band_lines = match item.first_of(&["band_lines", "legend_band_lines"]) {
        Some(Value::Array(list)) => read_line(
            (list.first(), list.get(1), list.get(2)),
            1.5,
            0.4..=8.0,
            LineStyle::Dotted,
        ),
        other => parse_legend_band_lines(other, base, theme),
    };
    let own_width = item.first_of(&["width", "line_width"]);
    let own_style = item.first_of(&["style", "line_style"]);
    let line = match item.get("line") {
        Some(Value::Array(list)) => Some((list.first(), list.get(1), list.get(2))),
        Some(Value::Object(o)) => Some((
            o.get("color"),
            o.first_of(&["width", "line_width"]),
            o.first_of(&["style", "line_style"]),
        )),
        Some(name @ (Value::Bool(true) | Value::String(_))) => {
            Some((Some(name), own_width, own_style))
        }
        _ => {
            let color = item.get("line_color");
            let is_line =
                own_style.is_some_and(Value::is_string) || named_color(color, theme).is_some();
            is_line.then_some((color, own_width, own_style))
        }
    }
    .and_then(|raw| read_line(raw, 2.2, 0.4..=10.0, LineStyle::Solid));

    let error_bar = item.bool_at("error_bar").unwrap_or(false);
    let marker = match item.get("marker") {
        // An array or object shorthand that omits a marker name invalidates the entry.
        Some(Value::Array(list)) => {
            Some((parse_marker(list.first(), None)?, list.get(1), list.get(2)))
        }
        Some(Value::Object(o)) => Some((
            parse_marker(o.get("style"), Some(20))?,
            o.get("size"),
            o.get("color"),
        )),
        plain => parse_marker(plain, error_bar.then_some(20))
            .map(|m| (m, item.get("marker_size"), item.get("marker_color"))),
    }
    .map(|(marker, size, color)| (marker, clamped(size, 1.0, 0.2..=4.0), color_or_base(color)));

    let (edge_color, edge_width) = match item.first_of(&["fill_edge", "border", "edge_color"]) {
        Some(Value::Array(list)) => (list.first(), list.get(1)),
        Some(Value::Object(o)) => (o.get("color"), o.get("width")),
        name => (
            name,
            item.first_of(&["fill_edge_width", "border_width", "edge_width"]),
        ),
    };
    Some(UnifiedLegendEntry {
        label,
        is_header: false,
        fill,
        fill_edge: named_color(edge_color, theme).map(|c| (c, clamped(edge_width, 1.5, 0.3..=8.0))),
        hatch,
        band_lines,
        line,
        marker,
        marker_edge: named_color(item.first_of(&["marker_edge", "marker_edge_color"]), theme),
        error_bar,
    })
}

fn parse_tick_dir(v: &Value) -> TickDir {
    match v.word_at("tick_dir").as_deref() {
        Some("out" | "outward") => TickDir::Out,
        Some("both" | "inout" | "straddle") => TickDir::Both,
        _ => TickDir::In,
    }
}

fn parse_axis(v: &Value, theme: Theme) -> AxisSpec {
    let log_scale = || {
        matches!(
            v.word_at("scale").as_deref(),
            Some("log" | "log10" | "logarithmic")
        )
    };
    let brackets = v.array_at("brackets").into_iter().flatten();
    AxisSpec {
        title: v.string_at("title"),
        range: v.range_at("range"),
        log: v.bool_at("log").unwrap_or_else(log_scale),
        categories: v.texts_at("categories"),
        label_angle: v.f64_at("label_angle"),
        label_size: v.positive_at("label_size"),
        tick_dir: parse_tick_dir(v),
        show_labels: v.bool_at("show_labels"),
        color: v.color_at("color", theme),
        brackets: brackets.map(parse_bracket_tier).collect(),
    }
}

/// Parses one bracket tier; spans accept `[lo, hi, label]` or `{"lo", "hi", "label"}` (invalid spans skipped).
fn parse_bracket_tier(v: &Value) -> BracketTierSpec {
    let spans = v
        .first_of(&["spans", "brackets"])
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let mut spans: Vec<(usize, usize, String)> = spans
        .filter_map(|span| {
            let (lo, hi, label) = match span {
                Value::Array(span) => (span.first(), span.get(1), span.get(2)),
                _ => (
                    span.first_of(&["lo", "start"]),
                    span.first_of(&["hi", "end"]),
                    span.get("label"),
                ),
            };
            let label = label.and_then(Value::as_str).unwrap_or_default();
            Some((
                lo?.as_u64()? as usize,
                hi?.as_u64()? as usize,
                label.to_string(),
            ))
        })
        .collect();
    // `BracketTierSpec` uses 1-based category indices; convert 0-based tiers when index 0 appears.
    if spans.iter().any(|&(lo, ..)| lo == 0) {
        for (lo, hi, _) in &mut spans {
            *lo = lo.saturating_add(1);
            *hi = hi.saturating_add(1);
        }
    }
    BracketTierSpec::new(v.string_at("caption"), spans)
}

fn parse_secondary_axis(v: &Value, theme: Theme) -> Option<SecondaryAxisSpec> {
    v.is_object().then(|| SecondaryAxisSpec {
        title: v.string_at("title"),
        range: v.range_at("range"),
        log: v.bool_at("log").unwrap_or(false),
        color: v.color_at("color", theme),
        tick_dir: parse_tick_dir(v),
    })
}

/// Parses a panel `"grid"` field (`true`, `false`, or config object), falling back to `theme`.
fn parse_panel_grid(v: &Value, theme: Theme) -> PanelGridSpec {
    let default = PanelGridSpec::from_theme(theme);
    let minor = v.bool_at("minor");
    let x = v.as_bool().or(v.bool_at("x"));
    let y = v.as_bool().or(v.bool_at("y"));
    let minor_x = v.bool_at("minor_x").or(minor);
    let minor_y = v.bool_at("minor_y").or(minor);
    PanelGridSpec {
        x: x.unwrap_or(default.x),
        y: y.unwrap_or(default.y),
        minor_x: minor_x.unwrap_or(default.minor_x),
        minor_y: minor_y.unwrap_or(default.minor_y),
        style: v.line_style("style", default.style),
        color: v.color_at("color", theme),
        width: v.number("width", default.width, 0.2..=6.0),
        alpha: v.number("alpha", default.alpha, UNIT),
        over_heatmap: v.bool_at("over_heatmap").unwrap_or(false),
        explicit: [x, y, minor_x, minor_y].iter().any(Option::is_some),
    }
}

/// Parses a panel `"colorbar"` field (`true`, `false`, or config object).
fn parse_colorbar(v: &Value, theme: Theme) -> Result<Option<ColorbarSpec>, String> {
    if !v.is_boolean() && !v.is_object() {
        return Ok(None);
    }
    let (palette, palette_reversed) =
        NamedPalette::parse(v.str_at("palette"), NamedPalette::Viridis);
    let z_levels = v.numbers("colorbar", "z_levels")?;
    Ok(Some(ColorbarSpec {
        show: v.as_bool().or(v.bool_at("show")).unwrap_or(true),
        title: v.string_at("title"),
        palette,
        palette_reversed,
        z_range: v.first_of(&["z_range", "range"]).and_then(rising_pair),
        log_z: v
            .first_of(&["log_z", "log"])
            .and_then(Value::as_bool)
            .unwrap_or(false),
        n_levels: v.count_at("n_levels").map(|n| n.clamp(2, 255)),
        z_levels: z_levels.filter(|levels| levels.len() >= 2),
        reversed: v.bool_at("reversed").unwrap_or(false),
        custom_stops: parse_color_stops(v.first_of(&["custom_stops", "palette_stops"]), theme),
        tick_dir: parse_tick_dir(v),
    }))
}

/// Parses colormap stops as `[[t, color], ...]` or evenly spaced `[color, ...]`.
fn parse_color_stops(v: Option<&Value>, theme: Theme) -> Vec<(f64, Color)> {
    let Some(stops) = v.and_then(Value::as_array).filter(|s| s.len() >= 2) else {
        return Vec::new();
    };
    if stops.iter().all(Value::is_string) {
        let last = (stops.len() - 1) as f64;
        return stops
            .iter()
            .enumerate()
            .filter_map(|(i, color)| Some((i as f64 / last, named_color(Some(color), theme)?)))
            .collect();
    }
    let mut stops: Vec<(f64, Color)> = stops
        .iter()
        .filter_map(|stop| {
            let t = stop.get(0)?.as_f64()?;
            Some((t.clamp(0.0, 1.0), named_color(stop.get(1), theme)?))
        })
        .collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    stops
}

/// Parses a panel `"header"` field (`true`, `false`, or config object).
fn parse_panel_header(v: &Value) -> Option<PanelHeaderSpec> {
    if !v.is_boolean() && !v.is_object() {
        return None;
    }
    Some(PanelHeaderSpec {
        show: v.as_bool().or(v.bool_at("show")).unwrap_or(true),
        cms_label: v.str_at("cms_label").map(String::from),
        lumi_label: v.str_at("lumi_label").map(String::from),
        extra_lines: v.get("extra_lines").map(|_| v.texts_at("extra_lines")),
        label_loc: LabelLoc::from_json(v.get("label_loc")),
    })
}

/// Parses a panel `"legend"` field (`true`, `false`, position string, or config object).
fn parse_panel_legend(v: &Value, theme: Theme) -> Option<PanelLegendSpec> {
    let placement = match v {
        Value::Bool(true) => LegendPlacement::Auto,
        Value::Bool(false) => LegendPlacement::None,
        Value::String(pos) => LegendPlacement::parse(Some(pos), LegendPlacement::Auto),
        Value::Object(_) => match number_pair(v.get("anchor")) {
            Some((x, y)) => LegendPlacement::Anchor(x, y),
            None => LegendPlacement::parse(v.str_at("pos"), LegendPlacement::Auto),
        },
        _ => return None,
    };
    Some(PanelLegendSpec {
        placement,
        ncol: v.count_at("ncol").unwrap_or(1).max(1),
        title: v.text_at("title"),
        frame: v.bool_at("frame"),
        bg: named_color(v.first_of(&["bg", "bg_color"]), theme),
        alpha: v.f64_at("alpha").map(|a| a.clamp(0.0, 1.0)),
        border: v.color_at("border", theme),
        size: v.positive_at("size"),
        entries: parse_unified_entries_opt(v.get("entries"), theme),
    })
}

fn parse_inset(v: &Value, panel: usize) -> Result<InsetSpec, String> {
    let numbers = v
        .array_at("rect")
        .ok_or_else(|| format!("panels[{panel}].inset missing \"rect\": [fx, fy, fw, fh]"))?;
    if numbers.len() != 4 {
        return Err(format!(
            "panels[{panel}].inset.rect must have 4 numbers [fx, fy, fw, fh]"
        ));
    }
    let mut rect = [0.0; 4];
    for (k, number) in numbers.iter().enumerate() {
        rect[k] = number
            .as_f64()
            .ok_or_else(|| format!("panels[{panel}].inset.rect[{k}] is not a finite number"))?;
    }
    if rect[2] <= 0.0 || rect[3] <= 0.0 {
        return Err(format!(
            "panels[{panel}].inset.rect width and height must be positive"
        ));
    }
    Ok(InsetSpec {
        parent: v.count_at("parent").unwrap_or(0),
        rect,
    })
}

fn parse_panel(v: &Value, index: usize, theme: Theme) -> Result<PanelSpec, String> {
    let inset = v
        .given("inset")
        .map(|inset| parse_inset(inset, index))
        .transpose()?;
    let colorbar = parse_colorbar(&v["colorbar"], theme)?;
    let mut next_color = 0;
    let layers = v.array_at("layers").into_iter().flatten().enumerate();
    Ok(PanelSpec {
        id: v.text_at("id"),
        title: v.text_at("title"),
        inset,
        x_axis: parse_axis(&v["x_axis"], theme),
        y_axis: parse_axis(&v["y_axis"], theme),
        y2_axis: parse_secondary_axis(&v["y2_axis"], theme),
        x2_axis: parse_secondary_axis(&v["x2_axis"], theme),
        grid: parse_panel_grid(&v["grid"], theme),
        colorbar,
        header: parse_panel_header(&v["header"]),
        legend: parse_panel_legend(&v["legend"], theme),
        layers: layers
            .map(|(i, layer)| layers::parse_layer(layer, index, i, theme, &mut next_color))
            .collect::<Result<_, _>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn theme() -> Theme {
        Theme::for_experiment(Experiment::Cms, None, None, None, None)
    }

    fn figure(mut fields: Value) -> Result<FigureSpec, String> {
        if fields.get("panels").is_none() {
            fields["panels"] = json!([{}]);
        }
        FigureSpec::from_value(&fields)
    }

    fn panel(panel: Value) -> PanelSpec {
        figure(json!({"panels": [panel]})).unwrap().panels.remove(0)
    }

    fn layer(layer: Value) -> Result<LayerKind, String> {
        let mut figure = figure(json!({"panels": [{"layers": [layer]}]}))?;
        Ok(figure.panels[0].layers.remove(0).kind)
    }

    /// The entries that `items` give; `None` stands for one that is left out.
    fn entries(items: &[Value]) -> Vec<Option<UnifiedLegendEntry>> {
        let entry = |item: &Value| {
            let mut item = item.clone();
            item["label"] = json!("a");
            parse_unified_entries_opt(Some(&json!([item])), theme())?.pop()
        };
        items.iter().map(entry).collect()
    }

    #[test]
    fn a_legend_entry_reads_the_same_in_all_its_forms() {
        let same = [
            vec![
                json!({"fill": true, "color": "red"}),
                json!({"fill": "red", "color": "red"}),
                json!({"fill": ["red", 0.35], "color": "red"}),
                json!({"fill": {}, "color": "red"}),
                json!({"fill": {"color": "red", "alpha": 0.35}, "color": "red", "alpha": 1}),
            ],
            vec![
                json!({"line": true, "line_width": 3, "line_style": "dashed"}),
                json!({"style": "dashed", "width": 3}),
                json!({"line": [null, 3, "dashed"]}),
                json!({"line": {"width": 3, "style": "dashed"}}),
                json!({"line": {"line_width": 3, "line_style": "dashed", "color": "black"}}),
            ],
            vec![
                json!({"marker": "square", "marker_size": 2, "marker_color": "red"}),
                json!({"marker": ["square", 2, "red"]}),
                json!({"marker": {"style": "square", "size": 2, "color": "red"}}),
            ],
            vec![
                json!({"hatch": "///", "hatch_alpha": 0.5, "hatch_color": "red"}),
                json!({"hatch": [" /// ", "red", 0.5]}),
                json!({"hatch": {"pattern": "///", "color": "red", "alpha": 0.5}}),
            ],
            vec![
                json!({"fill_edge": "red", "fill_edge_width": 2}),
                json!({"border": ["red", 2]}),
                json!({"edge_color": {"color": "red", "width": 2}}),
            ],
        ];
        let plain = entries(&[json!({})]);
        for forms in same {
            let entries = entries(&forms);
            assert!(entries[0].is_some() && entries[0] != plain[0]);
            for (form, entry) in forms.iter().zip(&entries) {
                assert_eq!(entry, &entries[0], "{form}");
            }
        }
    }

    #[test]
    fn legend_entries_without_a_label_or_with_a_broken_list_are_left_out() {
        let broken = entries(&[
            json!({"fill": [3]}),
            json!({"marker": ["none"]}),
            json!({"marker": {"style": "none"}}),
        ]);
        assert!(broken.iter().all(Option::is_none));
        let list = json!([{"label": ""}, 1, {"label": "h", "header": true, "fill": true}]);
        let list = parse_unified_entries_opt(Some(&list), theme()).unwrap();
        assert_eq!(list, [UnifiedLegendEntry::header("h")]);
        assert!(parse_unified_entries_opt(Some(&json!({})), theme()).is_none());
    }

    #[test]
    fn the_layout_follows_the_number_of_main_panels() {
        let two = json!([{}, {}, {"inset": {"rect": [0, 0, 1, 1]}}]);
        let layout = |layout: Value, panels: &Value| {
            figure(json!({"layout": layout, "panels": panels})).map(|f| f.layout)
        };
        let auto = layout(Value::Null, &two).unwrap();
        assert_eq!(
            (auto.kind, auto.rows, auto.cols),
            (LayoutKind::StackV, 2, 1)
        );
        assert!(auto.shared_x);
        let one = layout(Value::Null, &json!([{}])).unwrap();
        assert_eq!(
            (one.kind, one.rows, one.shared_x),
            (LayoutKind::Single, 1, false)
        );
        let grid =
            json!({"kind": "GRID", "cols": 2, "gap": -1, "row_gap": 0, "heights": [1, 0, -1, 2]});
        let grid = layout(grid, &two).unwrap();
        assert_eq!((grid.kind, grid.rows, grid.cols), (LayoutKind::Grid, 0, 2));
        assert_eq!((grid.gap, grid.row_gap), (None, Some(0.0)));
        assert_eq!(grid.heights, [1.0, 2.0]);
        assert_eq!(
            layout(json!({"kind": "ring"}), &two).unwrap_err(),
            "unknown layout.kind 'ring' (use single, stack_v, or grid)"
        );
    }

    #[test]
    fn insets_need_a_rectangle_and_another_panel() {
        let error = |inset: Value| figure(json!({"panels": [{}, {"inset": inset}]})).unwrap_err();
        assert_eq!(
            error(json!({})),
            "panels[1].inset missing \"rect\": [fx, fy, fw, fh]"
        );
        assert_eq!(
            error(json!({"rect": [0, 0, 1]})),
            "panels[1].inset.rect must have 4 numbers [fx, fy, fw, fh]"
        );
        assert_eq!(
            error(json!({"rect": [0, null, 1, 1]})),
            "panels[1].inset.rect[1] is not a finite number"
        );
        assert_eq!(
            error(json!({"rect": [0, 0, 1, 0]})),
            "panels[1].inset.rect width and height must be positive"
        );
        for parent in [1, 2] {
            assert_eq!(
                error(json!({"rect": [0, 0, 1, 1], "parent": parent})),
                format!("panels[1].inset.parent ({parent}) is invalid")
            );
        }
        let only_insets = figure(json!({"panels": [{"inset": {"rect": [0, 0, 1, 1]}}]}));
        assert_eq!(
            only_insets.unwrap_err(),
            "figure spec requires at least one non-inset main panel"
        );
    }

    #[test]
    fn colour_stops_are_even_or_sorted_and_skip_unknown_colours() {
        let red = Color::hex("#ff0000").unwrap();
        let stops = |v: Value| {
            let colorbar = panel(json!({"colorbar": {"custom_stops": v}})).colorbar;
            colorbar.unwrap().custom_stops
        };
        assert_eq!(
            stops(json!(["#ff0000", "nope", "#ff0000"])),
            [(0.0, red), (1.0, red)]
        );
        assert_eq!(
            stops(json!([
                [7, "#ff0000"],
                [0.5, "#ff0000"],
                ["x", "#ff0000"],
                [0.1]
            ])),
            [(0.5, red), (1.0, red)]
        );
        assert!(stops(json!(["#ff0000"])).is_empty());
    }

    #[test]
    fn a_plain_bool_shows_or_hides_colorbar_header_legend_and_grid() {
        for shown in [true, false] {
            let panel = panel(json!({
                "colorbar": shown, "header": shown, "legend": shown, "grid": shown,
            }));
            assert_eq!(panel.colorbar.unwrap().show, shown);
            assert_eq!(panel.header.unwrap().show, shown);
            assert_eq!(
                panel.legend.unwrap().placement == LegendPlacement::None,
                !shown
            );
            assert_eq!(
                (panel.grid.x, panel.grid.y, panel.grid.explicit),
                (shown, shown, true)
            );
        }
        let bare = panel(json!({"colorbar": "yes", "header": 1, "legend": 1}));
        assert!(bare.colorbar.is_none() && bare.header.is_none() && bare.legend.is_none());
        assert!(!bare.grid.explicit);
    }

    #[test]
    fn a_bracket_tier_with_a_zero_counts_from_zero() {
        let spans = |spans: Value| {
            let mut panel = panel(json!({"x_axis": {"brackets": [{"spans": spans}]}}));
            panel.x_axis.brackets.remove(0).brackets
        };
        let ab = |a: (usize, usize), b: (usize, usize)| {
            vec![(a.0, a.1, "a".to_string()), (b.0, b.1, "b".to_string())]
        };
        assert_eq!(spans(json!([[1, 2, "a"], [3, 4, "b"]])), ab((1, 2), (3, 4)));
        assert_eq!(
            spans(json!([{"lo": 0, "hi": 1, "label": "a"}, [2, 3, "b"], [-1, 2], 5])),
            ab((1, 2), (3, 4))
        );
    }

    #[test]
    fn layers_without_a_colour_take_the_palette_in_turn() {
        let stack = json!({"kind": "hist_stack", "series": [{"values": [1]}, {"values": [1], "color": "red"}, {"values": [1]}]});
        let curve = json!({"kind": "curve"});
        let panel = panel(json!({"layers": [curve, stack, curve]}));
        let colors: Vec<Color> = panel
            .layers
            .iter()
            .flat_map(|layer| match &layer.kind {
                LayerKind::HistStack { series, .. } => series.iter().map(|s| s.color).collect(),
                LayerKind::Curve { color, .. } => vec![*color],
                _ => Vec::new(),
            })
            .collect();
        let (theme, red) = (theme(), crate::plots::resolve_color("red", None).unwrap());
        assert_eq!(
            colors,
            [
                theme.color(0),
                theme.color(1),
                red,
                theme.color(2),
                theme.color(3)
            ]
        );
    }

    #[test]
    fn curves_break_at_gaps_and_skip_empty_segments() {
        let curve = layer(json!({
            "kind": "curve",
            "segments": [[], [[9, 9]]],
            "x": [0, 1, null, 3, 4, 5], "y": [0, 1, 2, 3, null, 5],
        }));
        let Ok(LayerKind::Curve { segments, .. }) = curve else {
            panic!("{curve:?}")
        };
        assert_eq!(
            segments,
            [
                vec![(9.0, 9.0)],
                vec![(0.0, 0.0), (1.0, 1.0)],
                vec![(3.0, 3.0)],
                vec![(5.0, 5.0)]
            ]
        );
    }

    #[test]
    fn layers_of_unequal_lists_are_refused() {
        for (json, message) in [
            (json!({}), " missing \"kind\""),
            (json!({"kind": "blob"}), ": unknown layer kind 'blob'"),
            (json!({"kind": "vline"}), " (vline) missing numeric \"x\""),
            (
                json!({"kind": "hist_stack"}),
                " (hist_stack) missing \"series\" array",
            ),
            (
                json!({"kind": "hist_stack", "series": [{"values": [1]}, {"values": []}]}),
                ".series[1]: length 0 != 1",
            ),
            (
                json!({"kind": "hist", "values": [1, 2], "edges": [0, 1]}),
                ": edges length (2) != values + 1 (3)",
            ),
            (
                json!({"kind": "data", "values": [1, 2], "x": [1]}),
                ": x length (1) != values length (2)",
            ),
            (
                json!({"kind": "data", "values": [1, 2], "errors_hi": [1]}),
                ": errors_lo length (1) != values length (2)",
            ),
            (
                json!({"kind": "curve", "x": [1], "y": []}),
                ": x length (1) != y length (0)",
            ),
        ] {
            assert_eq!(
                layer(json).unwrap_err(),
                format!("panels[0].layers[0]{message}")
            );
        }
    }
}
