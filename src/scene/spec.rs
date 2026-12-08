//! Declarative Scene IR (`FigureSpec`) and JSON parser for multi-panel, sidebar, and inset HEP
//! publication figures (`hep-fig figure`).

use serde_json::Value;

use crate::plots::cmap::{NamedPalette, RasterMode};
use crate::plots::{
    parse_legend_band_lines, parse_marker, resolve_color, AnnotationCoords, Experiment, LabelLoc,
    LegendPlacement, LineStyle, Theme, TitleAlign, UnifiedLegendEntry,
};
use crate::render::axis::{BracketTierSpec, TickDir};
use crate::render::Color;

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
#[derive(Debug, Clone, PartialEq)]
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

impl Default for AxisSpec {
    fn default() -> Self {
        Self {
            title: String::new(),
            range: None,
            log: false,
            categories: Vec::new(),
            label_angle: None,
            label_size: None,
            tick_dir: TickDir::In,
            show_labels: None,
            color: None,
            brackets: Vec::new(),
        }
    }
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
            .get("experiment")
            .and_then(Value::as_str)
            .and_then(Experiment::parse)
            .unwrap_or(Experiment::Cms);
        let status = v
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("Preliminary")
            .to_string();
        let label_loc = LabelLoc::from_json(v.get("label_loc"));
        let grid_override = v.get("grid").and_then(Value::as_bool);
        let legend_frame = v.get("legend_frame").and_then(Value::as_bool);
        let title_align = v.get("title_align").and_then(Value::as_str).and_then(|t| {
            match t.trim().to_ascii_lowercase().as_str() {
                "center" | "centre" | "middle" => Some(TitleAlign::Center),
                "end" | "right" | "top" => Some(TitleAlign::End),
                _ => None,
            }
        });
        let theme = Theme::for_experiment(
            experiment,
            label_loc,
            grid_override,
            legend_frame,
            title_align,
        );

        let cms_label = match v
            .get("cms_label")
            .or_else(|| v.get("exp_label"))
            .and_then(Value::as_str)
        {
            Some(explicit) => explicit.to_string(),
            None => experiment.format_stamp(&status),
        };
        let lumi_label = v
            .get("lumi_label")
            .or_else(|| v.get("lumi"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let header_left = opt_nonempty_str(v.get("header_left"));
        let header_right = opt_nonempty_str(v.get("header_right"));
        let extra_lines = parse_string_vec(v.get("extra_lines"));
        let suptitle = opt_nonempty_str(v.get("suptitle"));
        let footnote = opt_nonempty_str(v.get("footnote"));
        let width = v
            .get("width")
            .and_then(Value::as_f64)
            .filter(|&x| x.is_finite() && x >= 100.0);
        let height = v
            .get("height")
            .and_then(Value::as_f64)
            .filter(|&x| x.is_finite() && x >= 100.0);

        let panels_arr = v
            .get("panels")
            .and_then(Value::as_array)
            .ok_or_else(|| "figure spec missing \"panels\" array".to_string())?;
        if panels_arr.is_empty() {
            return Err("figure spec requires at least one panel in \"panels\"".into());
        }

        let mut panels = Vec::with_capacity(panels_arr.len());
        for (idx, pv) in panels_arr.iter().enumerate() {
            panels.push(parse_panel(pv, idx, theme)?);
        }

        let main_count = panels.iter().filter(|p| p.inset.is_none()).count();
        if main_count == 0 {
            return Err("figure spec requires at least one non-inset main panel".into());
        }
        // Validate inset parent indices.
        for (idx, p) in panels.iter().enumerate() {
            if let Some(ins) = p.inset {
                if ins.parent >= panels.len() || ins.parent == idx {
                    return Err(format!(
                        "panels[{idx}].inset.parent ({}) is invalid",
                        ins.parent
                    ));
                }
            }
        }

        let layout = parse_layout(v.get("layout"), main_count)?;
        let sidebar = match v.get("sidebar") {
            None | Some(Value::Null) => None,
            Some(sv) => Some(parse_sidebar(sv, theme)?),
        };

        Ok(Self {
            width,
            height,
            experiment,
            status,
            cms_label,
            lumi_label,
            header_left,
            header_right,
            extra_lines,
            label_loc,
            theme,
            suptitle,
            footnote,
            layout,
            sidebar,
            panels,
        })
    }
}

fn opt_nonempty_str(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

fn parse_string_vec(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
        Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn parse_f64_vec_opt(v: Option<&Value>, field: &str) -> Result<Option<Vec<f64>>, String> {
    let Some(val) = v else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let arr = val
        .as_array()
        .ok_or_else(|| format!("\"{field}\" must be an array of numbers"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        if item.is_null() {
            out.push(f64::NAN);
        } else if let Some(x) = item.as_f64() {
            out.push(x);
        } else {
            return Err(format!("\"{field}\"[{i}] is not a number"));
        }
    }
    Ok(Some(out))
}

fn parse_f64_vec_or_empty(v: Option<&Value>, field: &str) -> Result<Vec<f64>, String> {
    Ok(parse_f64_vec_opt(v, field)?.unwrap_or_default())
}

fn parse_range(v: Option<&Value>) -> Option<(f64, f64)> {
    let arr = v?.as_array()?;
    let (lo, hi) = (arr.first()?.as_f64()?, arr.get(1)?.as_f64()?);
    (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
}

fn parse_tick_dir(v: Option<&Value>, default: TickDir) -> TickDir {
    match v
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("in" | "inward") => TickDir::In,
        Some("out" | "outward") => TickDir::Out,
        Some("both" | "inout" | "straddle") => TickDir::Both,
        _ => default,
    }
}

fn parse_color_opt(v: Option<&Value>, theme: Theme) -> Option<Color> {
    let s = v?.as_str()?;
    let low = s.trim().to_ascii_lowercase();
    if low.is_empty() || low == "none" || low == "transparent" {
        return None;
    }
    resolve_color(s, Some(theme))
}

fn parse_hatch_opt(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(s.to_string())
    }
}

fn parse_y_axis_ref(v: Option<&Value>) -> YAxisRef {
    match v
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("y2" | "right" | "secondary") => YAxisRef::Y2,
        _ => YAxisRef::Y1,
    }
}

fn parse_align(v: Option<&Value>, default: u8) -> u8 {
    let Some(v) = v else {
        return default;
    };
    if let Some(n) = v.as_u64() {
        if (11..=33).contains(&n) {
            return n as u8;
        }
    }
    match v
        .as_str()
        .map(|s| s.trim().to_ascii_lowercase().replace(['_', ' '], "-"))
        .as_deref()
    {
        Some("left" | "center-left" | "middle-left") => 12,
        Some("center" | "centre" | "middle") => 22,
        Some("right" | "center-right" | "middle-right") => 32,
        Some("bottom-left" | "lower-left") => 11,
        Some("bottom-center" | "bottom") => 21,
        Some("bottom-right" | "lower-right") => 31,
        Some("top-left" | "upper-left") => 13,
        Some("top-center" | "top") => 23,
        Some("top-right" | "upper-right") => 33,
        _ => default,
    }
}

fn parse_coords(v: Option<&Value>, default: AnnotationCoords) -> AnnotationCoords {
    match v
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("data") => AnnotationCoords::Data,
        Some("axes" | "frame" | "rel" | "relative") => AnnotationCoords::Axes,
        Some("ndc" | "canvas" | "figure") => AnnotationCoords::Ndc,
        _ => default,
    }
}

fn parse_layout(v: Option<&Value>, main_count: usize) -> Result<LayoutSpec, String> {
    let default_kind = if main_count <= 1 {
        LayoutKind::Single
    } else {
        LayoutKind::StackV
    };
    let Some(obj) = v.and_then(Value::as_object) else {
        return Ok(LayoutSpec {
            kind: default_kind,
            heights: Vec::new(),
            rows: if main_count <= 1 { 1 } else { main_count },
            cols: 1,
            shared_x: default_kind == LayoutKind::StackV,
            gap: None,
            col_gap: None,
            row_gap: None,
        });
    };
    let kind = match obj
        .get("kind")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("single") => LayoutKind::Single,
        Some("stack_v" | "stack" | "vstack" | "vertical") => LayoutKind::StackV,
        Some("grid") => LayoutKind::Grid,
        Some(other) => {
            return Err(format!(
                "unknown layout.kind '{other}' (use single, stack_v, or grid)"
            ))
        }
        None => default_kind,
    };
    let heights = parse_f64_vec_or_empty(obj.get("heights"), "layout.heights")?
        .into_iter()
        .filter(|x| x.is_finite() && *x > 0.0)
        .collect();
    let rows = obj.get("rows").and_then(Value::as_u64).unwrap_or(0) as usize;
    let cols = obj.get("cols").and_then(Value::as_u64).unwrap_or(0) as usize;
    let shared_x = obj
        .get("shared_x")
        .and_then(Value::as_bool)
        .unwrap_or(kind == LayoutKind::StackV);
    let gap = obj
        .get("gap")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x >= 0.0);
    let col_gap = obj
        .get("col_gap")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x >= 0.0);
    let row_gap = obj
        .get("row_gap")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x >= 0.0);

    Ok(LayoutSpec {
        kind,
        heights,
        rows,
        cols,
        shared_x,
        gap,
        col_gap,
        row_gap,
    })
}

fn parse_sidebar(v: &Value, theme: Theme) -> Result<SidebarSpec, String> {
    let side = match v
        .get("side")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("right") => SidebarSide::Right,
        Some(other) => {
            return Err(format!(
                "unsupported sidebar.side '{other}' (currently only \"right\")"
            ))
        }
    };
    let width_frac = v
        .get("width_frac")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .unwrap_or(0.34)
        .clamp(0.14, 0.58);
    let mut blocks = Vec::new();
    if let Some(arr) = v.get("blocks").and_then(Value::as_array) {
        for (i, bv) in arr.iter().enumerate() {
            let kind = bv
                .get("kind")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .ok_or_else(|| format!("sidebar.blocks[{i}] missing \"kind\""))?;
            match kind.as_str() {
                "legend" => {
                    let title = opt_nonempty_str(bv.get("title"));
                    let panel = bv.get("panel").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let ncol = bv.get("ncol").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
                    let frame = bv.get("frame").and_then(Value::as_bool).unwrap_or(true);
                    let bg = parse_color_opt(bv.get("bg").or_else(|| bv.get("bg_color")), theme)
                        .unwrap_or(Color::WHITE);
                    let alpha = bv
                        .get("alpha")
                        .and_then(Value::as_f64)
                        .unwrap_or(1.0)
                        .clamp(0.0, 1.0);
                    let border =
                        parse_color_opt(bv.get("border"), theme).unwrap_or(Color(0.78, 0.78, 0.78));
                    let size = bv
                        .get("size")
                        .and_then(Value::as_f64)
                        .filter(|x| x.is_finite() && *x > 0.0);
                    let entries = parse_unified_entries_opt(bv.get("entries"), theme);
                    blocks.push(SidebarBlock::Legend {
                        title,
                        panel,
                        ncol,
                        frame,
                        bg,
                        alpha,
                        border,
                        size,
                        entries,
                    });
                }
                "style_key" | "key" => {
                    let title = opt_nonempty_str(bv.get("title"));
                    let entries =
                        parse_unified_entries_opt(bv.get("entries"), theme).unwrap_or_default();
                    let ncol = bv.get("ncol").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
                    let frame = bv.get("frame").and_then(Value::as_bool).unwrap_or(true);
                    let bg = parse_color_opt(bv.get("bg").or_else(|| bv.get("bg_color")), theme)
                        .unwrap_or(Color(0.98, 0.985, 0.99));
                    let alpha = bv
                        .get("alpha")
                        .and_then(Value::as_f64)
                        .unwrap_or(1.0)
                        .clamp(0.0, 1.0);
                    let border =
                        parse_color_opt(bv.get("border"), theme).unwrap_or(Color(0.78, 0.80, 0.84));
                    let size = bv
                        .get("size")
                        .and_then(Value::as_f64)
                        .filter(|x| x.is_finite() && *x > 0.0);
                    blocks.push(SidebarBlock::StyleKey {
                        title,
                        entries,
                        ncol,
                        frame,
                        bg,
                        alpha,
                        border,
                        size,
                    });
                }
                "note" | "text" => {
                    let text = bv
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let title = opt_nonempty_str(bv.get("title"));
                    let bg = parse_color_opt(bv.get("bg").or_else(|| bv.get("bg_color")), theme)
                        .unwrap_or(Color(0.965, 0.97, 0.98));
                    let alpha = bv
                        .get("alpha")
                        .and_then(Value::as_f64)
                        .unwrap_or(1.0)
                        .clamp(0.0, 1.0);
                    let border = if bv.get("border").is_some() {
                        parse_color_opt(bv.get("border"), theme)
                    } else {
                        Some(Color(0.80, 0.82, 0.86))
                    };
                    let rx = bv
                        .get("rx")
                        .and_then(Value::as_f64)
                        .unwrap_or(6.0)
                        .clamp(0.0, 24.0);
                    let size = bv
                        .get("size")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.024)
                        .clamp(0.012, 0.08);
                    let color =
                        parse_color_opt(bv.get("color"), theme).unwrap_or(Color(0.15, 0.15, 0.15));
                    blocks.push(SidebarBlock::Note {
                        text,
                        title,
                        bg,
                        alpha,
                        border,
                        rx,
                        size,
                        color,
                    });
                }
                other => return Err(format!("sidebar.blocks[{i}]: unknown block kind '{other}'")),
            }
        }
    }
    Ok(SidebarSpec {
        side,
        width_frac,
        blocks,
    })
}

/// Parse a flexible JSON array of [`UnifiedLegendEntry`] objects.
pub fn parse_unified_entries_opt(
    v: Option<&Value>,
    theme: Theme,
) -> Option<Vec<UnifiedLegendEntry>> {
    let arr = v?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(e) = parse_unified_entry(item, theme) {
            out.push(e);
        }
    }
    Some(out)
}

fn parse_unified_entry(item: &Value, theme: Theme) -> Option<UnifiedLegendEntry> {
    let label = item
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let is_header = item
        .get("is_header")
        .or_else(|| item.get("header"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if label.is_empty() {
        return None;
    }
    if is_header {
        return Some(UnifiedLegendEntry::header(label));
    }

    let base_col = parse_color_opt(item.get("color"), theme).unwrap_or(Color::BLACK);

    // Fill: string color, bool(true), [color, alpha], or {color, alpha}
    let fill = match item.get("fill") {
        Some(Value::Bool(true)) => {
            let a = item
                .get("fill_alpha")
                .or_else(|| item.get("alpha"))
                .and_then(Value::as_f64)
                .unwrap_or(0.35)
                .clamp(0.0, 1.0);
            Some((base_col, a))
        }
        Some(Value::String(s)) => resolve_color(s, Some(theme)).map(|c| {
            let a = item
                .get("fill_alpha")
                .or_else(|| item.get("alpha"))
                .and_then(Value::as_f64)
                .unwrap_or(0.35)
                .clamp(0.0, 1.0);
            (c, a)
        }),
        Some(Value::Array(arr)) => {
            let c = arr
                .first()
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))?;
            let a = arr
                .get(1)
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            Some((c, a))
        }
        Some(Value::Object(obj)) => {
            let c = parse_color_opt(obj.get("color"), theme).unwrap_or(base_col);
            let a = obj
                .get("alpha")
                .and_then(Value::as_f64)
                .unwrap_or(0.35)
                .clamp(0.0, 1.0);
            Some((c, a))
        }
        _ => None,
    };

    // Hatch: string pattern, [pattern, color, alpha], or {pattern, color, alpha}
    let hatch = match item.get("hatch") {
        Some(Value::String(pat)) if !pat.trim().is_empty() && !pat.eq_ignore_ascii_case("none") => {
            let hc = parse_color_opt(item.get("hatch_color"), theme).unwrap_or(base_col);
            let ha = item
                .get("hatch_alpha")
                .and_then(Value::as_f64)
                .unwrap_or(0.85)
                .clamp(0.0, 1.0);
            Some((pat.clone(), hc, ha))
        }
        Some(Value::Array(arr)) => {
            let pat = arr
                .first()
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if pat.is_empty() {
                None
            } else {
                let hc = arr
                    .get(1)
                    .and_then(Value::as_str)
                    .and_then(|s| resolve_color(s, Some(theme)))
                    .unwrap_or(base_col);
                let ha = arr
                    .get(2)
                    .and_then(Value::as_f64)
                    .unwrap_or(0.85)
                    .clamp(0.0, 1.0);
                Some((pat, hc, ha))
            }
        }
        Some(Value::Object(obj)) => {
            let pat = obj
                .get("pattern")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if pat.is_empty() {
                None
            } else {
                let hc = parse_color_opt(obj.get("color"), theme).unwrap_or(base_col);
                let ha = obj
                    .get("alpha")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.85)
                    .clamp(0.0, 1.0);
                Some((pat, hc, ha))
            }
        }
        _ => None,
    };

    // Band lines: bool, object, or [color, width, style]
    let band_lines = match item
        .get("band_lines")
        .or_else(|| item.get("legend_band_lines"))
    {
        Some(Value::Array(arr)) => {
            let c = arr
                .first()
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .unwrap_or(base_col);
            let w = arr
                .get(1)
                .and_then(Value::as_f64)
                .unwrap_or(1.5)
                .clamp(0.4, 8.0);
            let ls = LineStyle::parse(arr.get(2).and_then(Value::as_str), LineStyle::Dotted);
            (!ls.is_none()).then_some((c, w, ls))
        }
        other => parse_legend_band_lines(other, base_col, theme),
    };

    // Center line: [color, width, style], {color, width, style}, string color, bool, or top-level style/line_style
    let line = match item.get("line") {
        Some(Value::Array(arr)) => {
            let c = arr
                .first()
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .unwrap_or(base_col);
            let w = arr
                .get(1)
                .and_then(Value::as_f64)
                .unwrap_or(2.2)
                .clamp(0.4, 10.0);
            let ls = LineStyle::parse(arr.get(2).and_then(Value::as_str), LineStyle::Solid);
            (!ls.is_none()).then_some((c, w, ls))
        }
        Some(Value::Object(obj)) => {
            let c = parse_color_opt(obj.get("color"), theme).unwrap_or(base_col);
            let w = obj
                .get("width")
                .or_else(|| obj.get("line_width"))
                .and_then(Value::as_f64)
                .unwrap_or(2.2)
                .clamp(0.4, 10.0);
            let ls = LineStyle::parse(
                obj.get("style")
                    .or_else(|| obj.get("line_style"))
                    .and_then(Value::as_str),
                LineStyle::Solid,
            );
            (!ls.is_none()).then_some((c, w, ls))
        }
        Some(Value::Bool(true)) => {
            let ls = LineStyle::parse(
                item.get("style")
                    .or_else(|| item.get("line_style"))
                    .and_then(Value::as_str),
                LineStyle::Solid,
            );
            let w = item
                .get("width")
                .or_else(|| item.get("line_width"))
                .and_then(Value::as_f64)
                .unwrap_or(2.2)
                .clamp(0.4, 10.0);
            (!ls.is_none()).then_some((base_col, w, ls))
        }
        Some(Value::String(s)) => {
            let c = resolve_color(s, Some(theme)).unwrap_or(base_col);
            let ls = LineStyle::parse(
                item.get("style")
                    .or_else(|| item.get("line_style"))
                    .and_then(Value::as_str),
                LineStyle::Solid,
            );
            let w = item
                .get("width")
                .or_else(|| item.get("line_width"))
                .and_then(Value::as_f64)
                .unwrap_or(2.2)
                .clamp(0.4, 10.0);
            (!ls.is_none()).then_some((c, w, ls))
        }
        _ => {
            let top_style = item
                .get("style")
                .or_else(|| item.get("line_style"))
                .and_then(Value::as_str)
                .map(|s| LineStyle::parse(Some(s), LineStyle::Solid));
            let explicit_lcol = parse_color_opt(item.get("line_color"), theme);
            if let Some(ls) = top_style {
                let c = explicit_lcol.unwrap_or(base_col);
                let w = item
                    .get("width")
                    .or_else(|| item.get("line_width"))
                    .and_then(Value::as_f64)
                    .unwrap_or(2.2)
                    .clamp(0.4, 10.0);
                (!ls.is_none()).then_some((c, w, ls))
            } else if let Some(c) = explicit_lcol {
                let w = item
                    .get("width")
                    .or_else(|| item.get("line_width"))
                    .and_then(Value::as_f64)
                    .unwrap_or(2.2)
                    .clamp(0.4, 10.0);
                Some((c, w, LineStyle::Solid))
            } else {
                None
            }
        }
    };

    let error_bar = item
        .get("error_bar")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    // Marker: [style, size, color], {style, size, color}, string/int
    let marker = match item.get("marker") {
        Some(Value::Array(arr)) => {
            let st = parse_marker(arr.first(), None)?;
            let sz = arr
                .get(1)
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.2, 4.0);
            let mc = arr
                .get(2)
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .unwrap_or(base_col);
            Some((st, sz, mc))
        }
        Some(Value::Object(obj)) => {
            let st = parse_marker(obj.get("style"), Some(20))?;
            let sz = obj
                .get("size")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.2, 4.0);
            let mc = parse_color_opt(obj.get("color"), theme).unwrap_or(base_col);
            Some((st, sz, mc))
        }
        other => parse_marker(other, if error_bar { Some(20) } else { None }).map(|st| {
            let sz = item
                .get("marker_size")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.2, 4.0);
            let mc = parse_color_opt(item.get("marker_color"), theme).unwrap_or(base_col);
            (st, sz, mc)
        }),
    };

    let marker_edge = parse_color_opt(
        item.get("marker_edge")
            .or_else(|| item.get("marker_edge_color")),
        theme,
    );

    // Optional filled-box border outline: `"fill_edge"` / `"border"` / `"edge_color"` as
    // string color, `[color, width]`, or `{color, width}`.
    let fill_edge = match item
        .get("fill_edge")
        .or_else(|| item.get("border"))
        .or_else(|| item.get("edge_color"))
    {
        Some(Value::String(s)) => resolve_color(s, Some(theme)).map(|c| {
            let w = item
                .get("fill_edge_width")
                .or_else(|| item.get("border_width"))
                .or_else(|| item.get("edge_width"))
                .and_then(Value::as_f64)
                .unwrap_or(1.5)
                .clamp(0.3, 8.0);
            (c, w)
        }),
        Some(Value::Array(arr)) => arr
            .first()
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .map(|c| {
                (
                    c,
                    arr.get(1)
                        .and_then(Value::as_f64)
                        .unwrap_or(1.5)
                        .clamp(0.3, 8.0),
                )
            }),
        Some(Value::Object(obj)) => parse_color_opt(obj.get("color"), theme).map(|c| {
            let w = obj
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(1.5)
                .clamp(0.3, 8.0);
            (c, w)
        }),
        _ => None,
    };

    Some(UnifiedLegendEntry {
        label,
        is_header: false,
        fill,
        fill_edge,
        hatch,
        band_lines,
        line,
        marker,
        marker_edge,
        error_bar,
    })
}

fn parse_axis(v: Option<&Value>, theme: Theme) -> Result<AxisSpec, String> {
    let Some(obj) = v.and_then(Value::as_object) else {
        return Ok(AxisSpec::default());
    };
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let range = parse_range(obj.get("range"));
    let log = obj.get("log").and_then(Value::as_bool).unwrap_or_else(|| {
        matches!(
            obj.get("scale")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref(),
            Some("log" | "log10" | "logarithmic")
        )
    });
    let categories = parse_string_vec(obj.get("categories"));
    let label_angle = obj
        .get("label_angle")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite());
    let label_size = obj
        .get("label_size")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x > 0.0);
    let tick_dir = parse_tick_dir(obj.get("tick_dir"), TickDir::In);
    let show_labels = obj.get("show_labels").and_then(Value::as_bool);
    let color = parse_color_opt(obj.get("color"), theme);

    let mut brackets = Vec::new();
    if let Some(arr) = obj.get("brackets").and_then(Value::as_array) {
        for tv in arr {
            let caption = tv
                .get("caption")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let spans_arr = tv
                .get("spans")
                .or_else(|| tv.get("brackets"))
                .and_then(Value::as_array);
            let mut raw_spans: Vec<(usize, usize, String)> = Vec::new();
            if let Some(sa) = spans_arr {
                for sv in sa {
                    if let Some(tuple) = sv.as_array() {
                        if let (Some(lo), Some(hi)) = (
                            tuple.first().and_then(Value::as_u64),
                            tuple.get(1).and_then(Value::as_u64),
                        ) {
                            let lbl = tuple
                                .get(2)
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            raw_spans.push((lo as usize, hi as usize, lbl));
                        }
                    } else if let Some(so) = sv.as_object() {
                        if let (Some(lo), Some(hi)) = (
                            so.get("lo")
                                .or_else(|| so.get("start"))
                                .and_then(Value::as_u64),
                            so.get("hi")
                                .or_else(|| so.get("end"))
                                .and_then(Value::as_u64),
                        ) {
                            let lbl = so
                                .get("label")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            raw_spans.push((lo as usize, hi as usize, lbl));
                        }
                    }
                }
            }
            // If a caller gave 0-based inclusive spans (starts at 0), shift to 1-based for `BracketTierSpec`.
            if raw_spans.iter().any(|&(lo, _, _)| lo == 0) {
                for s in &mut raw_spans {
                    s.0 += 1;
                    s.1 += 1;
                }
            }
            brackets.push(BracketTierSpec::new(caption, raw_spans));
        }
    }

    Ok(AxisSpec {
        title,
        range,
        log,
        categories,
        label_angle,
        label_size,
        tick_dir,
        show_labels,
        color,
        brackets,
    })
}

fn parse_secondary_axis(v: Option<&Value>, theme: Theme) -> Option<SecondaryAxisSpec> {
    let obj = v?.as_object()?;
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let range = parse_range(obj.get("range"));
    let log = obj.get("log").and_then(Value::as_bool).unwrap_or(false);
    let color = parse_color_opt(obj.get("color"), theme);
    let tick_dir = parse_tick_dir(obj.get("tick_dir"), TickDir::In);
    Some(SecondaryAxisSpec {
        title,
        range,
        log,
        color,
        tick_dir,
    })
}

fn parse_panel_grid(v: Option<&Value>, theme: Theme) -> PanelGridSpec {
    let mut g = PanelGridSpec::from_theme(theme);
    let Some(val) = v else {
        return g;
    };
    if let Some(b) = val.as_bool() {
        g.x = b;
        g.y = b;
        g.explicit = true;
        return g;
    }
    let Some(obj) = val.as_object() else {
        return g;
    };
    let gx = obj.get("x").and_then(Value::as_bool);
    let gy = obj.get("y").and_then(Value::as_bool);
    let minor_all = obj.get("minor").and_then(Value::as_bool);
    let mx = obj.get("minor_x").and_then(Value::as_bool).or(minor_all);
    let my = obj.get("minor_y").and_then(Value::as_bool).or(minor_all);
    if gx.is_some() || gy.is_some() || mx.is_some() || my.is_some() {
        g.explicit = true;
    }
    if let Some(b) = gx {
        g.x = b;
    }
    if let Some(b) = gy {
        g.y = b;
    }
    if let Some(b) = mx {
        g.minor_x = b;
    }
    if let Some(b) = my {
        g.minor_y = b;
    }
    g.style = LineStyle::parse(obj.get("style").and_then(Value::as_str), g.style);
    g.color = parse_color_opt(obj.get("color"), theme);
    if let Some(w) = obj.get("width").and_then(Value::as_f64) {
        g.width = w.clamp(0.2, 6.0);
    }
    if let Some(a) = obj.get("alpha").and_then(Value::as_f64) {
        g.alpha = a.clamp(0.0, 1.0);
    }
    g.over_heatmap = obj
        .get("over_heatmap")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    g
}

fn parse_colorbar(v: Option<&Value>, theme: Theme) -> Result<Option<ColorbarSpec>, String> {
    let Some(val) = v else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    if let Some(b) = val.as_bool() {
        return Ok(Some(ColorbarSpec {
            show: b,
            ..ColorbarSpec::default()
        }));
    }
    let Some(obj) = val.as_object() else {
        return Ok(None);
    };
    let show = obj.get("show").and_then(Value::as_bool).unwrap_or(true);
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let (palette, palette_reversed) = NamedPalette::parse(
        obj.get("palette").and_then(Value::as_str),
        NamedPalette::Viridis,
    );
    let z_range = parse_range(obj.get("z_range").or_else(|| obj.get("range")));
    let log_z = obj
        .get("log_z")
        .or_else(|| obj.get("log"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let n_levels = obj
        .get("n_levels")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(2, 255));
    let z_levels =
        parse_f64_vec_opt(obj.get("z_levels"), "colorbar.z_levels")?.filter(|v| v.len() >= 2);
    let reversed = obj
        .get("reversed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let tick_dir = parse_tick_dir(obj.get("tick_dir"), TickDir::In);

    // Custom stops: `custom_stops` or `palette_stops` as `[[t, color], ...]` or `[color, ...]`
    let mut custom_stops = Vec::new();
    let stops_val = obj.get("custom_stops").or_else(|| obj.get("palette_stops"));
    if let Some(arr) = stops_val.and_then(Value::as_array) {
        if arr.len() >= 2 {
            let all_strings = arr.iter().all(Value::is_string);
            if all_strings {
                let n = arr.len();
                for (i, item) in arr.iter().enumerate() {
                    if let Some(col) = parse_color_opt(Some(item), theme) {
                        custom_stops.push((i as f64 / (n - 1) as f64, col));
                    }
                }
            } else {
                for item in arr {
                    if let Some(pair) = item.as_array() {
                        if let (Some(t), Some(col)) = (
                            pair.first().and_then(Value::as_f64),
                            parse_color_opt(pair.get(1), theme),
                        ) {
                            custom_stops.push((t.clamp(0.0, 1.0), col));
                        }
                    }
                }
                custom_stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
        }
    }

    Ok(Some(ColorbarSpec {
        show,
        title,
        palette,
        palette_reversed,
        z_range,
        log_z,
        n_levels,
        z_levels,
        reversed,
        custom_stops,
        tick_dir,
    }))
}

fn parse_panel_header(v: Option<&Value>) -> Option<PanelHeaderSpec> {
    let val = v?;
    if val.is_null() {
        return None;
    }
    if let Some(b) = val.as_bool() {
        return Some(PanelHeaderSpec {
            show: b,
            cms_label: None,
            lumi_label: None,
            extra_lines: None,
            label_loc: None,
        });
    }
    let obj = val.as_object()?;
    let show = obj.get("show").and_then(Value::as_bool).unwrap_or(true);
    let cms_label = obj
        .get("cms_label")
        .and_then(Value::as_str)
        .map(String::from);
    let lumi_label = obj
        .get("lumi_label")
        .and_then(Value::as_str)
        .map(String::from);
    let extra_lines = obj.get("extra_lines").map(|e| parse_string_vec(Some(e)));
    let label_loc = LabelLoc::from_json(obj.get("label_loc"));
    Some(PanelHeaderSpec {
        show,
        cms_label,
        lumi_label,
        extra_lines,
        label_loc,
    })
}

fn parse_panel_legend(v: Option<&Value>, theme: Theme) -> Option<PanelLegendSpec> {
    let val = v?;
    if val.is_null() {
        return None;
    }
    if let Some(s) = val.as_str() {
        return Some(PanelLegendSpec {
            placement: LegendPlacement::parse(Some(s), LegendPlacement::Auto),
            ..PanelLegendSpec::default()
        });
    }
    if let Some(b) = val.as_bool() {
        return Some(PanelLegendSpec {
            placement: if b {
                LegendPlacement::Auto
            } else {
                LegendPlacement::None
            },
            ..PanelLegendSpec::default()
        });
    }
    let obj = val.as_object()?;
    let anchor = obj.get("anchor").and_then(Value::as_array).and_then(|a| {
        let fx = a.first()?.as_f64()?;
        let fy = a.get(1)?.as_f64()?;
        (fx.is_finite() && fy.is_finite()).then_some((fx, fy))
    });
    let placement = if let Some((fx, fy)) = anchor {
        LegendPlacement::Anchor(fx, fy)
    } else {
        LegendPlacement::parse(
            obj.get("pos").and_then(Value::as_str),
            LegendPlacement::Auto,
        )
    };
    let ncol = obj.get("ncol").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
    let title = opt_nonempty_str(obj.get("title"));
    let frame = obj.get("frame").and_then(Value::as_bool);
    let bg = parse_color_opt(obj.get("bg").or_else(|| obj.get("bg_color")), theme);
    let alpha = obj
        .get("alpha")
        .and_then(Value::as_f64)
        .map(|a| a.clamp(0.0, 1.0));
    let border = parse_color_opt(obj.get("border"), theme);
    let size = obj
        .get("size")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x > 0.0);
    let entries = parse_unified_entries_opt(obj.get("entries"), theme);
    Some(PanelLegendSpec {
        placement,
        ncol,
        title,
        frame,
        bg,
        alpha,
        border,
        size,
        entries,
    })
}

fn parse_panel(v: &Value, idx: usize, theme: Theme) -> Result<PanelSpec, String> {
    let id = opt_nonempty_str(v.get("id"));
    let title = opt_nonempty_str(v.get("title"));
    let inset = match v.get("inset") {
        None | Some(Value::Null) => None,
        Some(iv) => {
            let parent = iv.get("parent").and_then(Value::as_u64).unwrap_or(0) as usize;
            let rect_arr = iv
                .get("rect")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("panels[{idx}].inset missing \"rect\": [fx, fy, fw, fh]"))?;
            if rect_arr.len() != 4 {
                return Err(format!(
                    "panels[{idx}].inset.rect must have 4 numbers [fx, fy, fw, fh]"
                ));
            }
            let mut rect = [0.0; 4];
            for (k, item) in rect_arr.iter().enumerate() {
                rect[k] = item.as_f64().filter(|x| x.is_finite()).ok_or_else(|| {
                    format!("panels[{idx}].inset.rect[{k}] is not a finite number")
                })?;
            }
            if rect[2] <= 0.0 || rect[3] <= 0.0 {
                return Err(format!(
                    "panels[{idx}].inset.rect width and height must be positive"
                ));
            }
            Some(InsetSpec { parent, rect })
        }
    };

    let x_axis = parse_axis(v.get("x_axis"), theme)?;
    let y_axis = parse_axis(v.get("y_axis"), theme)?;
    let y2_axis = parse_secondary_axis(v.get("y2_axis"), theme);
    let x2_axis = parse_secondary_axis(v.get("x2_axis"), theme);
    let grid = parse_panel_grid(v.get("grid"), theme);
    let colorbar = parse_colorbar(v.get("colorbar"), theme)?;
    let header = parse_panel_header(v.get("header"));
    let legend = parse_panel_legend(v.get("legend"), theme);

    let mut layers = Vec::new();
    let mut color_idx = 0usize;
    if let Some(arr) = v.get("layers").and_then(Value::as_array) {
        for (li, lv) in arr.iter().enumerate() {
            layers.push(parse_layer(lv, idx, li, theme, &mut color_idx)?);
        }
    }

    Ok(PanelSpec {
        id,
        title,
        inset,
        x_axis,
        y_axis,
        y2_axis,
        x2_axis,
        grid,
        colorbar,
        header,
        legend,
        layers,
    })
}

fn parse_point_list(v: &Value, field: &str) -> Result<Vec<(f64, f64)>, String> {
    let arr = v
        .as_array()
        .ok_or_else(|| format!("\"{field}\" must be an array of [x, y] pairs"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let pair = item
            .as_array()
            .ok_or_else(|| format!("\"{field}\"[{i}] must be [x, y]"))?;
        let x = pair
            .first()
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("\"{field}\"[{i}][0] is not a number"))?;
        let y = pair
            .get(1)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("\"{field}\"[{i}][1] is not a number"))?;
        out.push((x, y));
    }
    Ok(out)
}

fn parse_grid_values(v: &Value, field: &str) -> Result<Vec<Vec<f64>>, String> {
    let rows = v
        .as_array()
        .ok_or_else(|| format!("\"{field}\" must be a 2D array"))?;
    let mut out = Vec::with_capacity(rows.len());
    for (iy, row_v) in rows.iter().enumerate() {
        let r = row_v
            .as_array()
            .ok_or_else(|| format!("\"{field}\"[{iy}] must be an array"))?;
        let mut row = Vec::with_capacity(r.len());
        for (ix, cell) in r.iter().enumerate() {
            if cell.is_null() {
                row.push(f64::NAN);
            } else if let Some(val) = cell.as_f64() {
                row.push(val);
            } else {
                return Err(format!("\"{field}\"[{iy}][{ix}] is not a number"));
            }
        }
        out.push(row);
    }
    Ok(out)
}

type OptErrorPair = (Option<Vec<f64>>, Option<Vec<f64>>);

fn parse_sym_or_asym_errors(v: &Value, n: usize, ctx: &str) -> Result<OptErrorPair, String> {
    let elo = parse_f64_vec_opt(v.get("errors_lo"), &format!("{ctx}.errors_lo"))?;
    let ehi = parse_f64_vec_opt(v.get("errors_hi"), &format!("{ctx}.errors_hi"))?;
    let sym = parse_f64_vec_opt(v.get("errors"), &format!("{ctx}.errors"))?;
    let (lo, hi) = match (elo, ehi, sym) {
        (Some(l), Some(h), _) => (Some(l), Some(h)),
        (Some(l), None, Some(s)) => (Some(l), Some(s)),
        (None, Some(h), Some(s)) => (Some(s), Some(h)),
        (Some(l), None, None) => (Some(l.clone()), Some(l)),
        (None, Some(h), None) => (Some(h.clone()), Some(h)),
        (None, None, Some(s)) => (Some(s.clone()), Some(s)),
        (None, None, None) => (None, None),
    };
    if let Some(ref l) = lo {
        if l.len() != n {
            return Err(format!(
                "{ctx}: errors_lo length ({}) != values length ({n})",
                l.len()
            ));
        }
    }
    if let Some(ref h) = hi {
        if h.len() != n {
            return Err(format!(
                "{ctx}: errors_hi length ({}) != values length ({n})",
                h.len()
            ));
        }
    }
    Ok((lo, hi))
}

fn parse_layer(
    v: &Value,
    panel_idx: usize,
    layer_idx: usize,
    theme: Theme,
    color_idx: &mut usize,
) -> Result<Layer, String> {
    let ctx = format!("panels[{panel_idx}].layers[{layer_idx}]");
    let kind_str = v
        .get("kind")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .ok_or_else(|| format!("{ctx} missing \"kind\""))?;
    let explicit_z = v
        .get("zorder")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite());
    let mut next_color = |spec: Option<&Value>| -> Color {
        if let Some(c) = parse_color_opt(spec, theme) {
            c
        } else {
            let c = theme.color(*color_idx);
            *color_idx += 1;
            c
        }
    };

    let (default_z, kind) = match kind_str.as_str() {
        "hist_stack" => {
            let edges = parse_f64_vec_opt(v.get("edges"), &format!("{ctx}.edges"))?;
            let series_arr = v
                .get("series")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{ctx} (hist_stack) missing \"series\" array"))?;
            let mut series = Vec::with_capacity(series_arr.len());
            let mut n_bins: Option<usize> = None;
            for (si, sv) in series_arr.iter().enumerate() {
                let values = parse_f64_vec_or_empty(
                    sv.get("values"),
                    &format!("{ctx}.series[{si}].values"),
                )?;
                if let Some(nb) = n_bins {
                    if values.len() != nb {
                        return Err(format!(
                            "{ctx}.series[{si}]: length {} != {nb}",
                            values.len()
                        ));
                    }
                } else {
                    n_bins = Some(values.len());
                }
                let label = sv
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let color = next_color(sv.get("color"));
                let alpha = sv
                    .get("alpha")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0);
                let line_width = sv
                    .get("line_width")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.8)
                    .clamp(0.0, 8.0);
                let line_color = if sv.get("line_color").is_some() {
                    parse_color_opt(sv.get("line_color"), theme)
                } else if line_width > 0.0 {
                    Some(Color(0.18, 0.18, 0.18))
                } else {
                    None
                };
                let hatch = parse_hatch_opt(sv.get("hatch"));
                series.push(StackSeriesSpec {
                    label,
                    values,
                    color,
                    alpha,
                    line_color,
                    line_width,
                    hatch,
                });
            }
            let nb = n_bins.unwrap_or(0);
            if let Some(ref e) = edges {
                if nb > 0 && e.len() != nb + 1 {
                    return Err(format!(
                        "{ctx}: edges length ({}) != bins + 1 ({})",
                        e.len(),
                        nb + 1
                    ));
                }
            }
            let uncertainty = match v.get("uncertainty") {
                None | Some(Value::Null) => None,
                Some(uv) => {
                    let (elo, ehi) =
                        parse_sym_or_asym_errors(uv, nb, &format!("{ctx}.uncertainty"))?;
                    let errors_lo = elo.unwrap_or_else(|| vec![0.0; nb]);
                    let errors_hi = ehi.unwrap_or_else(|| vec![0.0; nb]);
                    let label = uv
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or("Uncertainty")
                        .to_string();
                    let color =
                        parse_color_opt(uv.get("color"), theme).unwrap_or(Color(0.25, 0.25, 0.25));
                    let fill = parse_color_opt(uv.get("fill"), theme);
                    let hatch = if uv.get("hatch").is_some() {
                        parse_hatch_opt(uv.get("hatch"))
                    } else if fill.is_none() {
                        Some("///".to_string())
                    } else {
                        None
                    };
                    let default_alpha = if hatch.is_some() { 0.80 } else { 0.30 };
                    let alpha = uv
                        .get("alpha")
                        .and_then(Value::as_f64)
                        .unwrap_or(default_alpha)
                        .clamp(0.0, 1.0);
                    Some(StackUncertaintySpec {
                        label,
                        errors_lo,
                        errors_hi,
                        color,
                        hatch,
                        fill,
                        alpha,
                    })
                }
            };
            (
                4.0,
                LayerKind::HistStack {
                    edges,
                    series,
                    uncertainty,
                },
            )
        }
        "hist" => {
            let edges = parse_f64_vec_opt(v.get("edges"), &format!("{ctx}.edges"))?;
            let values = parse_f64_vec_or_empty(v.get("values"), &format!("{ctx}.values"))?;
            let n = values.len();
            if let Some(ref e) = edges {
                if n > 0 && e.len() != n + 1 {
                    return Err(format!(
                        "{ctx}: edges length ({}) != values + 1 ({})",
                        e.len(),
                        n + 1
                    ));
                }
            }
            let (errors_lo, errors_hi) = parse_sym_or_asym_errors(v, n, &ctx)?;
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let draw = match v
                .get("draw")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("stepfilled" | "filled" | "fill") => HistDraw::StepFilled,
                Some("bar" | "bars") => HistDraw::Bar,
                Some("none") => HistDraw::None,
                _ => HistDraw::Step,
            };
            let color = next_color(v.get("color"));
            let default_alpha = match draw {
                HistDraw::StepFilled => 0.35,
                HistDraw::Bar => 0.85,
                HistDraw::Step | HistDraw::None => 1.0,
            };
            let alpha = v
                .get("alpha")
                .and_then(Value::as_f64)
                .unwrap_or(default_alpha)
                .clamp(0.0, 1.0);
            let style = LineStyle::parse(v.get("style").and_then(Value::as_str), LineStyle::Solid);
            let width = v
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(2.0)
                .clamp(0.0, 12.0);
            let hatch = parse_hatch_opt(v.get("hatch"));
            let has_errs = errors_lo.is_some() || errors_hi.is_some();
            let error_style = match v
                .get("error_style")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("bars" | "bar") => HistErrorStyle::Bars,
                Some("band" | "shaded") => HistErrorStyle::Band,
                Some("hatch" | "hatched") => HistErrorStyle::Hatch,
                Some("none" | "off") => HistErrorStyle::None,
                _ => {
                    if has_errs {
                        HistErrorStyle::Band
                    } else {
                        HistErrorStyle::None
                    }
                }
            };
            let error_color = parse_color_opt(v.get("error_color"), theme);
            let error_hatch =
                parse_hatch_opt(v.get("error_hatch")).unwrap_or_else(|| "///".to_string());
            let axis = parse_y_axis_ref(v.get("axis"));
            (
                5.0,
                LayerKind::Hist {
                    edges,
                    values,
                    errors_lo,
                    errors_hi,
                    label,
                    draw,
                    color,
                    alpha,
                    style,
                    width,
                    hatch,
                    error_style,
                    error_color,
                    error_hatch,
                    axis,
                },
            )
        }
        "data" => {
            let edges = parse_f64_vec_opt(v.get("edges"), &format!("{ctx}.edges"))?;
            let x = parse_f64_vec_opt(v.get("x"), &format!("{ctx}.x"))?;
            let values = parse_f64_vec_or_empty(v.get("values"), &format!("{ctx}.values"))?;
            let n = values.len();
            if let Some(ref e) = edges {
                if n > 0 && e.len() != n + 1 {
                    return Err(format!(
                        "{ctx}: edges length ({}) != values + 1 ({})",
                        e.len(),
                        n + 1
                    ));
                }
            }
            if let Some(ref xv) = x {
                if xv.len() != n {
                    return Err(format!(
                        "{ctx}: x length ({}) != values length ({n})",
                        xv.len()
                    ));
                }
            }
            let (errors_lo, errors_hi) = parse_sym_or_asym_errors(v, n, &ctx)?;
            let syst_lo = parse_f64_vec_opt(v.get("syst_lo"), &format!("{ctx}.syst_lo"))?;
            let syst_hi = parse_f64_vec_opt(v.get("syst_hi"), &format!("{ctx}.syst_hi"))?;
            let x_err = match v.get("x_err") {
                Some(Value::Bool(true)) => XErrSpec::BinWidth,
                Some(Value::Bool(false)) | None | Some(Value::Null) => XErrSpec::None,
                Some(arr_v) => XErrSpec::Values(parse_f64_vec_or_empty(
                    Some(arr_v),
                    &format!("{ctx}.x_err"),
                )?),
            };
            let has_explicit = errors_lo.is_some() || errors_hi.is_some();
            let error_mode = match v
                .get("error_mode")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("explicit") => DataErrorMode::Explicit,
                Some("sqrt" | "symmetric") => DataErrorMode::Sqrt,
                Some("garwood" | "poisson") => DataErrorMode::Garwood,
                Some("none" | "off") => DataErrorMode::None,
                _ => {
                    if has_explicit {
                        DataErrorMode::Explicit
                    } else {
                        DataErrorMode::Garwood
                    }
                }
            };
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let color = parse_color_opt(v.get("color"), theme).unwrap_or(Color::BLACK);
            let marker = parse_marker(v.get("marker"), Some(20));
            let marker_size = v
                .get("marker_size")
                .and_then(Value::as_f64)
                .unwrap_or(1.05)
                .clamp(0.1, 5.0);
            let marker_edge = parse_color_opt(
                v.get("marker_edge").or_else(|| v.get("marker_edge_color")),
                theme,
            );
            let clip_markers = v.get("clip_markers").and_then(Value::as_bool);
            let draw_zero_bars = v
                .get("draw_zero_bars")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let offscale_arrows = v
                .get("offscale_arrows")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let axis = parse_y_axis_ref(v.get("axis"));
            (
                10.0,
                LayerKind::Data {
                    edges,
                    x,
                    values,
                    errors_lo,
                    errors_hi,
                    x_err,
                    syst_lo,
                    syst_hi,
                    error_mode,
                    label,
                    color,
                    marker,
                    marker_size,
                    marker_edge,
                    clip_markers,
                    draw_zero_bars,
                    offscale_arrows,
                    axis,
                },
            )
        }
        "curve" => {
            let mut segments: Vec<Vec<(f64, f64)>> = Vec::new();
            if let Some(segs) = v.get("segments").and_then(Value::as_array) {
                for (si, sv) in segs.iter().enumerate() {
                    let pts = parse_point_list(sv, &format!("{ctx}.segments[{si}]"))?;
                    if !pts.is_empty() {
                        segments.push(pts);
                    }
                }
            }
            if let (Some(xs), Some(ys)) = (
                parse_f64_vec_opt(v.get("x"), &format!("{ctx}.x"))?,
                parse_f64_vec_opt(v.get("y"), &format!("{ctx}.y"))?,
            ) {
                if xs.len() != ys.len() {
                    return Err(format!(
                        "{ctx}: x length ({}) != y length ({})",
                        xs.len(),
                        ys.len()
                    ));
                }
                let mut cur = Vec::new();
                for (x, y) in xs.into_iter().zip(ys) {
                    if x.is_finite() && y.is_finite() {
                        cur.push((x, y));
                    } else if !cur.is_empty() {
                        segments.push(std::mem::take(&mut cur));
                    }
                }
                if !cur.is_empty() {
                    segments.push(cur);
                }
            }
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let color = next_color(v.get("color"));
            let width = v
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(2.2)
                .clamp(0.0, 14.0);
            let style = LineStyle::parse(v.get("style").and_then(Value::as_str), LineStyle::Solid);
            let alpha = v
                .get("alpha")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            let round = v.get("round").and_then(Value::as_bool).unwrap_or(true);
            let glow_alpha = v
                .get("glow_alpha")
                .and_then(Value::as_f64)
                .filter(|&a| a.is_finite() && a > 0.0);
            let glow_width = v
                .get("glow_width")
                .and_then(Value::as_f64)
                .filter(|&w| w.is_finite() && w > 0.0);
            let marker = parse_marker(v.get("marker"), None);
            let marker_size = v
                .get("marker_size")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.1, 5.0);
            let marker_edge = parse_color_opt(
                v.get("marker_edge").or_else(|| v.get("marker_edge_color")),
                theme,
            );
            let clip_markers = v.get("clip_markers").and_then(Value::as_bool);
            let legend_band_lines =
                parse_legend_band_lines(v.get("legend_band_lines"), color, theme);
            let legend_fill = match v.get("legend_fill") {
                Some(Value::String(s)) => resolve_color(s, Some(theme)).map(|c| (c, 0.30)),
                Some(Value::Array(a)) => a
                    .first()
                    .and_then(Value::as_str)
                    .and_then(|s| resolve_color(s, Some(theme)))
                    .map(|c| {
                        (
                            c,
                            a.get(1)
                                .and_then(Value::as_f64)
                                .unwrap_or(0.30)
                                .clamp(0.0, 1.0),
                        )
                    }),
                Some(Value::Object(o)) => Some((
                    parse_color_opt(o.get("color"), theme).unwrap_or(color),
                    o.get("alpha")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.30)
                        .clamp(0.0, 1.0),
                )),
                Some(Value::Bool(true)) => Some((color, 0.30)),
                _ => None,
            };
            let axis = parse_y_axis_ref(v.get("axis"));
            (
                8.0,
                LayerKind::Curve {
                    segments,
                    label,
                    color,
                    width,
                    style,
                    alpha,
                    round,
                    glow_alpha,
                    glow_width,
                    marker,
                    marker_size,
                    marker_edge,
                    clip_markers,
                    legend_band_lines,
                    legend_fill,
                    axis,
                },
            )
        }
        "band" => {
            let x = parse_f64_vec_or_empty(v.get("x"), &format!("{ctx}.x"))?;
            let y_lo = parse_f64_vec_or_empty(v.get("y_lo"), &format!("{ctx}.y_lo"))?;
            let y_hi = parse_f64_vec_or_empty(v.get("y_hi"), &format!("{ctx}.y_hi"))?;
            let y = parse_f64_vec_or_empty(v.get("y"), &format!("{ctx}.y"))?;
            let x_lo = parse_f64_vec_or_empty(v.get("x_lo"), &format!("{ctx}.x_lo"))?;
            let x_hi = parse_f64_vec_or_empty(v.get("x_hi"), &format!("{ctx}.x_hi"))?;
            let mut polygons = Vec::new();
            if let Some(arr) = v.get("polygons").and_then(Value::as_array) {
                for (pi, pv) in arr.iter().enumerate() {
                    let ring = parse_point_list(pv, &format!("{ctx}.polygons[{pi}]"))?;
                    if ring.len() >= 3 {
                        polygons.push(ring);
                    }
                }
            }
            let even_odd = v.get("even_odd").and_then(Value::as_bool).unwrap_or(true);
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let color = next_color(v.get("color"));
            let hatch = parse_hatch_opt(v.get("hatch"));
            let default_alpha = if hatch.is_some() { 0.22 } else { 0.30 };
            let alpha = v
                .get("alpha")
                .and_then(Value::as_f64)
                .unwrap_or(default_alpha)
                .clamp(0.0, 1.0);
            let hatch_color = parse_color_opt(v.get("hatch_color"), theme);
            let hatch_width = v
                .get("hatch_width")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.3, 6.0);
            let hatch_spacing = v
                .get("hatch_spacing")
                .and_then(Value::as_f64)
                .unwrap_or(10.0)
                .clamp(2.5, 40.0);
            let hatch_alpha = v
                .get("hatch_alpha")
                .and_then(Value::as_f64)
                .unwrap_or(0.82)
                .clamp(0.0, 1.0);
            let edge_color = parse_color_opt(v.get("edge_color"), theme);
            let edge_style = LineStyle::parse(
                v.get("edge_style").and_then(Value::as_str),
                LineStyle::Solid,
            );
            let edge_width = v
                .get("edge_width")
                .and_then(Value::as_f64)
                .unwrap_or(1.2)
                .clamp(0.0, 10.0);
            let center_y = parse_f64_vec_or_empty(v.get("center_y"), &format!("{ctx}.center_y"))?;
            let center_x = match parse_f64_vec_opt(v.get("center_x"), &format!("{ctx}.center_x"))? {
                Some(cx) => cx,
                None if !center_y.is_empty() && center_y.len() == x.len() => x.clone(),
                None => Vec::new(),
            };
            let center_style = LineStyle::parse(
                v.get("center_style").and_then(Value::as_str),
                LineStyle::Dashed,
            );
            let center_color = parse_color_opt(v.get("center_color"), theme);
            let center_width = v
                .get("center_width")
                .and_then(Value::as_f64)
                .unwrap_or(1.8)
                .clamp(0.0, 10.0);
            let legend_band_lines = parse_legend_band_lines(
                v.get("legend_band_lines"),
                edge_color.unwrap_or(color),
                theme,
            );
            let axis = parse_y_axis_ref(v.get("axis"));
            (
                3.0,
                LayerKind::Band {
                    x,
                    y_lo,
                    y_hi,
                    y,
                    x_lo,
                    x_hi,
                    polygons,
                    even_odd,
                    label,
                    color,
                    alpha,
                    hatch,
                    hatch_color,
                    hatch_width,
                    hatch_spacing,
                    hatch_alpha,
                    edge_color,
                    edge_style,
                    edge_width,
                    center_x,
                    center_y,
                    center_style,
                    center_color,
                    center_width,
                    legend_band_lines,
                    axis,
                },
            )
        }
        "heatmap" => {
            let x_edges = parse_f64_vec_opt(v.get("x_edges"), &format!("{ctx}.x_edges"))?;
            let y_edges = parse_f64_vec_opt(v.get("y_edges"), &format!("{ctx}.y_edges"))?;
            let values = match v.get("values") {
                Some(val) if !val.is_null() => parse_grid_values(val, &format!("{ctx}.values"))?,
                _ => Vec::new(),
            };
            let mut scatter = Vec::new();
            if let Some(arr) = v.get("scatter").and_then(Value::as_array) {
                for (i, item) in arr.iter().enumerate() {
                    let t = item
                        .as_array()
                        .ok_or_else(|| format!("{ctx}.scatter[{i}] must be [x, y, z]"))?;
                    let x = t
                        .first()
                        .and_then(Value::as_f64)
                        .ok_or_else(|| format!("{ctx}.scatter[{i}][0] invalid"))?;
                    let y = t
                        .get(1)
                        .and_then(Value::as_f64)
                        .ok_or_else(|| format!("{ctx}.scatter[{i}][1] invalid"))?;
                    let z = t
                        .get(2)
                        .and_then(Value::as_f64)
                        .ok_or_else(|| format!("{ctx}.scatter[{i}][2] invalid"))?;
                    scatter.push((x, y, z));
                }
            }
            let nx = v
                .get("nx")
                .and_then(Value::as_u64)
                .unwrap_or(80)
                .clamp(2, 600) as usize;
            let ny = v
                .get("ny")
                .and_then(Value::as_u64)
                .unwrap_or(80)
                .clamp(2, 600) as usize;
            let delaunay_log_z = v.get("delaunay_log_z").and_then(Value::as_bool);
            let mask_zeros = v
                .get("mask_zeros")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let clip_polygon = match v.get("clip_polygon") {
                Some(val) if !val.is_null() => {
                    Some(parse_point_list(val, &format!("{ctx}.clip_polygon"))?)
                }
                _ => None,
            };
            let rasterize = RasterMode::from_json(v.get("rasterize"));
            let annotate = v.get("annotate").and_then(Value::as_bool).unwrap_or(false);
            let fmt = v
                .get("fmt")
                .and_then(Value::as_str)
                .unwrap_or(".2f")
                .to_string();
            let text_size = v
                .get("text_size")
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite() && *x > 0.0);
            (
                1.0,
                LayerKind::Heatmap {
                    x_edges,
                    y_edges,
                    values,
                    scatter,
                    nx,
                    ny,
                    delaunay_log_z,
                    mask_zeros,
                    clip_polygon,
                    rasterize,
                    annotate,
                    fmt,
                    text_size,
                },
            )
        }
        "contours" => {
            let x_centers =
                match parse_f64_vec_opt(v.get("x_centers"), &format!("{ctx}.x_centers"))? {
                    Some(xc) => Some(xc),
                    None => parse_f64_vec_opt(v.get("x_edges"), &format!("{ctx}.x_edges"))?
                        .map(|e| e.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect()),
                };
            let y_centers =
                match parse_f64_vec_opt(v.get("y_centers"), &format!("{ctx}.y_centers"))? {
                    Some(yc) => Some(yc),
                    None => parse_f64_vec_opt(v.get("y_edges"), &format!("{ctx}.y_edges"))?
                        .map(|e| e.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect()),
                };
            let values = match v.get("values") {
                Some(val) if !val.is_null() => {
                    Some(parse_grid_values(val, &format!("{ctx}.values"))?)
                }
                _ => None,
            };
            let from_heatmap = v
                .get("from_heatmap")
                .and_then(Value::as_bool)
                .unwrap_or(values.is_none());
            let levels = parse_f64_vec_or_empty(v.get("levels"), &format!("{ctx}.levels"))?;
            let smooth = v.get("smooth").and_then(Value::as_bool).unwrap_or(true);
            let labels = v.get("labels").and_then(Value::as_bool).unwrap_or(false);
            let label_fmt = v
                .get("label_fmt")
                .and_then(Value::as_str)
                .unwrap_or(".2g")
                .to_string();
            let color = parse_color_opt(v.get("color"), theme).unwrap_or(Color::BLACK);
            let width = v
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(1.8)
                .clamp(0.2, 10.0);
            let style = LineStyle::parse(v.get("style").and_then(Value::as_str), LineStyle::Solid);
            let legend_label = opt_nonempty_str(v.get("legend_label").or_else(|| v.get("label")));
            (
                6.0,
                LayerKind::Contours {
                    x_centers,
                    y_centers,
                    values,
                    from_heatmap,
                    levels,
                    smooth,
                    labels,
                    label_fmt,
                    color,
                    width,
                    style,
                    legend_label,
                },
            )
        }
        "bars" => {
            let horizontal = v
                .get("horizontal")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let x = parse_f64_vec_opt(
                v.get("x")
                    .or_else(|| horizontal.then(|| v.get("y")).flatten()),
                &format!("{ctx}.x"),
            )?;
            let edges = parse_f64_vec_opt(v.get("edges"), &format!("{ctx}.edges"))?;
            let values = parse_f64_vec_or_empty(v.get("values"), &format!("{ctx}.values"))?;
            let baseline = v.get("baseline").and_then(Value::as_f64).unwrap_or(0.0);
            let width_frac = v
                .get("width_frac")
                .and_then(Value::as_f64)
                .unwrap_or(0.8)
                .clamp(0.05, 1.0);
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let color = next_color(v.get("color"));
            let pos_color = parse_color_opt(v.get("pos_color"), theme);
            let neg_color = parse_color_opt(v.get("neg_color"), theme);
            let alpha = v
                .get("alpha")
                .and_then(Value::as_f64)
                .unwrap_or(0.88)
                .clamp(0.0, 1.0);
            let hatch = parse_hatch_opt(v.get("hatch"));
            let edge_color = parse_color_opt(v.get("edge_color"), theme);
            let axis = parse_y_axis_ref(v.get("axis"));
            (
                4.5,
                LayerKind::Bars {
                    x,
                    edges,
                    values,
                    baseline,
                    width_frac,
                    label,
                    color,
                    pos_color,
                    neg_color,
                    alpha,
                    hatch,
                    edge_color,
                    horizontal,
                    axis,
                },
            )
        }
        "error_rows" => {
            let y_positions =
                parse_f64_vec_opt(v.get("y_positions"), &format!("{ctx}.y_positions"))?;
            let values = parse_f64_vec_or_empty(v.get("values"), &format!("{ctx}.values"))?;
            let stat_lo = parse_f64_vec_opt(v.get("stat_lo"), &format!("{ctx}.stat_lo"))?;
            let stat_hi = parse_f64_vec_opt(v.get("stat_hi"), &format!("{ctx}.stat_hi"))?;
            let tot_lo = parse_f64_vec_opt(v.get("tot_lo"), &format!("{ctx}.tot_lo"))?;
            let tot_hi = parse_f64_vec_opt(v.get("tot_hi"), &format!("{ctx}.tot_hi"))?;
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let color = next_color(v.get("color"));
            let marker = parse_marker(v.get("marker"), Some(20));
            let marker_size = v
                .get("marker_size")
                .and_then(Value::as_f64)
                .unwrap_or(1.25)
                .clamp(0.1, 5.0);
            (
                9.0,
                LayerKind::ErrorRows {
                    y_positions,
                    values,
                    stat_lo,
                    stat_hi,
                    tot_lo,
                    tot_hi,
                    label,
                    color,
                    marker,
                    marker_size,
                },
            )
        }
        "vspan" => {
            let x0 = v
                .get("x0")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (vspan) missing numeric \"x0\""))?;
            let x1 = v
                .get("x1")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (vspan) missing numeric \"x1\""))?;
            let color = parse_color_opt(v.get("color"), theme).unwrap_or(Color(0.84, 0.85, 0.87));
            let alpha = v
                .get("alpha")
                .and_then(Value::as_f64)
                .unwrap_or(0.45)
                .clamp(0.0, 1.0);
            let hatch = parse_hatch_opt(v.get("hatch"));
            let edge_color = parse_color_opt(v.get("edge_color"), theme);
            let edge_style = LineStyle::parse(
                v.get("edge_style").and_then(Value::as_str),
                LineStyle::Solid,
            );
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let text = opt_nonempty_str(v.get("text"));
            let text_angle = v.get("text_angle").and_then(Value::as_f64).unwrap_or(90.0);
            let text_size = v
                .get("text_size")
                .and_then(Value::as_f64)
                .unwrap_or(0.028)
                .clamp(0.012, 0.10);
            let text_color =
                parse_color_opt(v.get("text_color"), theme).unwrap_or(Color(0.22, 0.22, 0.22));
            (
                2.0,
                LayerKind::VSpan {
                    x0,
                    x1,
                    color,
                    alpha,
                    hatch,
                    edge_color,
                    edge_style,
                    label,
                    text,
                    text_angle,
                    text_size,
                    text_color,
                },
            )
        }
        "hspan" => {
            let y0 = v
                .get("y0")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (hspan) missing numeric \"y0\""))?;
            let y1 = v
                .get("y1")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (hspan) missing numeric \"y1\""))?;
            let color = parse_color_opt(v.get("color"), theme).unwrap_or(Color(0.84, 0.85, 0.87));
            let alpha = v
                .get("alpha")
                .and_then(Value::as_f64)
                .unwrap_or(0.35)
                .clamp(0.0, 1.0);
            let hatch = parse_hatch_opt(v.get("hatch"));
            let edge_color = parse_color_opt(v.get("edge_color"), theme);
            let edge_style = LineStyle::parse(
                v.get("edge_style").and_then(Value::as_str),
                LineStyle::Solid,
            );
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let axis = parse_y_axis_ref(v.get("axis"));
            (
                2.0,
                LayerKind::HSpan {
                    y0,
                    y1,
                    color,
                    alpha,
                    hatch,
                    edge_color,
                    edge_style,
                    label,
                    axis,
                },
            )
        }
        "vline" => {
            let x = v
                .get("x")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (vline) missing numeric \"x\""))?;
            let color = parse_color_opt(v.get("color"), theme).unwrap_or(Color(0.35, 0.35, 0.35));
            let style = LineStyle::parse(v.get("style").and_then(Value::as_str), LineStyle::Dashed);
            let width = v
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(1.5)
                .clamp(0.2, 10.0);
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let label_y = v
                .get("label_y")
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite());
            let label_angle = v.get("label_angle").and_then(Value::as_f64).unwrap_or(0.0);
            (
                7.0,
                LayerKind::VLine {
                    x,
                    color,
                    style,
                    width,
                    label,
                    label_y,
                    label_angle,
                },
            )
        }
        "hline" => {
            let y = v
                .get("y")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (hline) missing numeric \"y\""))?;
            let color = parse_color_opt(v.get("color"), theme).unwrap_or(Color(0.35, 0.35, 0.35));
            let style = LineStyle::parse(v.get("style").and_then(Value::as_str), LineStyle::Dashed);
            let width = v
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(1.5)
                .clamp(0.2, 10.0);
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let label_x = v
                .get("label_x")
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite());
            let axis = parse_y_axis_ref(v.get("axis"));
            (
                7.0,
                LayerKind::HLine {
                    y,
                    color,
                    style,
                    width,
                    label,
                    label_x,
                    axis,
                },
            )
        }
        "arrow" => {
            let x1 = v
                .get("x1")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (arrow) missing numeric \"x1\""))?;
            let y1 = v
                .get("y1")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (arrow) missing numeric \"y1\""))?;
            let x2 = v
                .get("x2")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (arrow) missing numeric \"x2\""))?;
            let y2 = v
                .get("y2")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (arrow) missing numeric \"y2\""))?;
            let coords = parse_coords(v.get("coords"), AnnotationCoords::Data);
            let color = parse_color_opt(v.get("color"), theme).unwrap_or(Color::BLACK);
            let width = v
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(2.0)
                .clamp(0.4, 10.0);
            let style = LineStyle::parse(v.get("style").and_then(Value::as_str), LineStyle::Solid);
            let both_ends = v.get("both_ends").and_then(Value::as_bool).unwrap_or(false);
            let head_len = v
                .get("head_len")
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite() && *x > 0.0);
            let head_w = v
                .get("head_w")
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite() && *x > 0.0);
            let text = opt_nonempty_str(v.get("text"));
            let text_pos = match v
                .get("text_pos")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("end" | "tip") => ArrowTextPos::End,
                Some("mid" | "middle" | "center") => ArrowTextPos::Mid,
                _ => ArrowTextPos::Start,
            };
            let draw_box = v.get("box").and_then(Value::as_bool).unwrap_or(false);
            let box_bg = parse_color_opt(v.get("box_bg"), theme).unwrap_or(Color::WHITE);
            let box_border = if v.get("box_border").is_some() {
                parse_color_opt(v.get("box_border"), theme)
            } else {
                Some(color)
            };
            let text_size = v
                .get("text_size")
                .and_then(Value::as_f64)
                .unwrap_or(0.028)
                .clamp(0.012, 0.10);
            (
                12.0,
                LayerKind::Arrow {
                    x1,
                    y1,
                    x2,
                    y2,
                    coords,
                    color,
                    width,
                    style,
                    both_ends,
                    head_len,
                    head_w,
                    text,
                    text_pos,
                    draw_box,
                    box_bg,
                    box_border,
                    text_size,
                },
            )
        }
        "annotation" => {
            let text = v
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let x = v
                .get("x")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (annotation) missing numeric \"x\""))?;
            let y = v
                .get("y")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{ctx} (annotation) missing numeric \"y\""))?;
            let coords = parse_coords(v.get("coords"), AnnotationCoords::Data);
            let angle = v
                .get("angle")
                .and_then(Value::as_f64)
                .filter(|a| a.is_finite());
            let angle_data = v
                .get("angle_data")
                .and_then(Value::as_array)
                .and_then(|a| {
                    let (dx, dy) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
                    (dx.is_finite() && dy.is_finite() && (dx != 0.0 || dy != 0.0))
                        .then_some((dx, dy))
                })
                .or_else(|| {
                    v.get("slope")
                        .and_then(Value::as_f64)
                        .filter(|s| s.is_finite())
                        .map(|s| (1.0, s))
                });
            let color = parse_color_opt(v.get("color"), theme).unwrap_or(Color::BLACK);
            let size = v
                .get("size")
                .and_then(Value::as_f64)
                .unwrap_or(0.032)
                .clamp(0.010, 0.12);
            let align = parse_align(v.get("align"), 22);
            let clip = v
                .get("clip")
                .and_then(Value::as_bool)
                .unwrap_or(coords == AnnotationCoords::Data);
            let bg = parse_color_opt(v.get("bg").or_else(|| v.get("bg_color")), theme);
            let bg_alpha = v
                .get("bg_alpha")
                .and_then(Value::as_f64)
                .unwrap_or(0.85)
                .clamp(0.0, 1.0);
            let border = parse_color_opt(v.get("border"), theme);
            let rx = v
                .get("rx")
                .and_then(Value::as_f64)
                .unwrap_or(4.0)
                .clamp(0.0, 20.0);
            (
                14.0,
                LayerKind::Annotation {
                    text,
                    x,
                    y,
                    coords,
                    angle,
                    angle_data,
                    color,
                    size,
                    align,
                    clip,
                    bg,
                    bg_alpha,
                    border,
                    rx,
                },
            )
        }
        other => return Err(format!("{ctx}: unknown layer kind '{other}'")),
    };

    Ok(Layer {
        zorder: explicit_z.unwrap_or(default_z),
        kind,
    })
}
