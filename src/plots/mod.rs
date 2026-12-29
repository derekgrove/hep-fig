//! Standardized, analysis-agnostic HEP publication figures built on [`crate::render`].
//!
//! Each figure type has a self-contained JSON specification (`parse` / `load`) and pure drawing
//! function returning a [`Canvas`], making every plot equally easy to invoke from the CLI, Rust
//! library code, future Python bindings, or LLM-generated JSON specs (see [`schema`]).

mod binning;
pub mod brazil;
pub mod cmap;
pub mod eff;
pub mod forest;
pub mod gof;
pub mod hist;
pub mod hist2d;
pub mod massfit;
pub mod matrix;
pub mod nll;
pub mod overlay;
pub mod roc;
mod sheet;
pub mod spectrum;
pub mod theme;

use serde_json::Value;

use crate::json::Fields;
use crate::render::axis::{self, pixel as pix, Divisions, HorizontalAxis, Side, VerticalAxis};
use crate::render::marker;
use crate::render::pad::{clip, Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

pub use crate::render::legend::{LegendPlacement, UnifiedLegend, UnifiedLegendEntry};
pub use cmap::{NamedPalette, RasterMode};
pub use theme::{Experiment, LabelLoc, Theme, TitleAlign};

/// Standard single-pad canvas size (pixels) and points-per-pixel (20 cm wide PDF page).
pub const W: f64 = 900.0;
pub const H: f64 = 700.0;
pub const PT: f64 = PAPER_WIDTH / W;

/// Width of a figure's PDF page in points: 20 cm.
pub(crate) const PAPER_WIDTH: f64 = 566.929_133_858_267_7;

/// Petroff's CMS colourblind-safe categorical palette (arXiv:2107.02270).
pub const PALETTE: [&str; 10] = [
    "#3F90DA", "#FFA90E", "#BD1F01", "#832DB6", "#A96B59", "#3D9350", "#E76300", "#94A4A2",
    "#6CA3A8", "#717581",
];

/// Configurable major/minor grid styling shared across plots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridConfig {
    /// Draw vertical grid lines along x ticks.
    pub x: bool,
    /// Draw horizontal grid lines along y ticks.
    pub y: bool,
    /// Draw lighter secondary grid lines at minor / sub-decade ticks.
    pub minor: bool,
    /// Whether the user explicitly configured any grid toggle (`grid`, `grid_x`, `grid_y`, `minor_grid`).
    pub explicit: bool,
    pub style: LineStyle,
    /// Explicit colour override (`None` uses default light grey on white, or contrast colour on heatmaps).
    pub color: Option<Color>,
    pub width: f64,
    pub alpha: f64,
}

impl GridConfig {
    pub fn from_theme(theme: Theme) -> Self {
        Self {
            x: theme.grid,
            y: theme.grid,
            minor: false,
            explicit: false,
            style: LineStyle::Dotted,
            color: None,
            width: 0.9,
            alpha: 1.0,
        }
    }

    pub fn from_json(v: &Value, theme: Theme) -> Self {
        let (both, x, y) = (v.bool_at("grid"), v.bool_at("grid_x"), v.bool_at("grid_y"));
        let minor = v.bool_at("minor_grid").unwrap_or(false);
        let default = both.unwrap_or(theme.grid);
        Self {
            x: x.unwrap_or(default),
            y: y.unwrap_or(default),
            minor,
            explicit: minor || both.or(x).or(y).is_some(),
            style: LineStyle::parse(v.str_at("grid_style"), LineStyle::Dotted),
            color: v.color_at("grid_color", theme),
            width: v.clamped_at("grid_width", 0.9, 0.2, 6.0),
            alpha: v.clamped_at("grid_alpha", 1.0, 0.0, 1.0),
        }
    }
}

/// Optional vertical or horizontal reference line (`vlines` / `hlines`).
#[derive(Debug, Clone, PartialEq)]
pub struct RefLine {
    pub pos: f64,
    pub label: String,
    pub color: Color,
    pub style: LineStyle,
    pub width: f64,
    /// Optional explicit side for vertical line labels (`Some(true)` = right, `Some(false)` = left).
    pub label_right: Option<bool>,
}

impl RefLine {
    /// A line from a bare number or from an object with its position at `axis_key`, `pos` or `value`.
    fn parse_one(item: &Value, axis_key: &str, theme: Theme) -> Option<Self> {
        let pos = item
            .as_f64()
            .or_else(|| item.f64_of(&[axis_key, "pos", "value"]))?;
        let default = (Color(0.25, 0.25, 0.25), 1.6, LineStyle::Dashed);
        let (color, width, style) = parse_line_look(item, default, theme);
        Some(Self {
            pos,
            label: item.string_at("label"),
            color,
            style,
            width,
            label_right: match item.word_at("label_pos").as_deref() {
                Some("right") => Some(true),
                Some("left") => Some(false),
                _ => None,
            },
        })
    }

    pub fn parse_list(
        v: &Value,
        key: &str,
        axis_key: &str,
        theme: Theme,
    ) -> Result<Vec<Self>, String> {
        let items = v.array_at(key).into_iter().flatten().enumerate();
        items
            .map(|(i, item)| {
                Self::parse_one(item, axis_key, theme)
                    .ok_or_else(|| format!("{key}[{i}] missing numeric \"{axis_key}\""))
            })
            .collect()
    }

    /// Lenient parser used by [`Meta::from_json`] so every plot supports `vlines` / `hlines`.
    pub fn parse_list_lenient(v: &Value, key: &str, axis_key: &str, theme: Theme) -> Vec<Self> {
        let items = v.array_at(key).into_iter().flatten();
        items
            .filter_map(|item| Self::parse_one(item, axis_key, theme))
            .collect()
    }
}

/// The `color`, `width` (or `line_width`) and `style` (or `line_style`) of a line, with `default` for what is
/// missing.
fn parse_line_look(
    v: &impl Fields,
    default: (Color, f64, LineStyle),
    theme: Theme,
) -> (Color, f64, LineStyle) {
    let width = v.f64_of(&["width", "line_width"]).unwrap_or(default.1);
    (
        v.color_at("color", theme).unwrap_or(default.0),
        width.clamp(0.4, 8.0),
        LineStyle::parse(v.str_of(&["style", "line_style"]), default.2),
    )
}

/// Legend placement corner, top-center, or automatic collision-avoiding selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendPos {
    Auto,
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
    TopCenter,
    None,
}

impl LegendPos {
    /// The positions that name a place.
    const PLACES: [Self; 5] = [
        Self::TopRight,
        Self::TopLeft,
        Self::BottomRight,
        Self::BottomLeft,
        Self::TopCenter,
    ];

    pub fn parse(s: Option<&str>, default: Self) -> Self {
        match s.map(dashed_word).as_deref() {
            Some("auto" | "best") => Self::Auto,
            Some("top-right" | "upper-right" | "right") => Self::TopRight,
            Some("top-left" | "upper-left" | "left") => Self::TopLeft,
            Some("bottom-right" | "lower-right") => Self::BottomRight,
            Some("bottom-left" | "lower-left") => Self::BottomLeft,
            Some("top-center" | "upper-center" | "center" | "top") => Self::TopCenter,
            Some("none" | "off" | "hide") => Self::None,
            _ => default,
        }
    }
}

/// A word in lower case with dashes between its parts: "Top_Right" and "top right" read as "top-right".
fn dashed_word(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace(['_', ' '], "-")
}

/// Coordinate system for a free-form [`Annotation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationCoords {
    /// User data coordinates `(x, y)` mapped through the plot [`Frame`] (including log scales).
    Data,
    /// Fraction of the frame rectangle `(0..1, 0..1)` where `(0, 0)` is bottom-left and `(1, 1)` is top-right.
    Axes,
    /// Fraction of the full canvas `(0..1, 0..1)` where `(0, 0)` is bottom-left and `(1, 1)` is top-right.
    Ndc,
}

/// An arbitrary text annotation with optional rotation (explicit degrees or dynamic data-slope angle).
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub coords: AnnotationCoords,
    /// Explicit counter-clockwise rotation in degrees.
    pub angle: Option<f64>,
    /// Data-space direction `(dx, dy)` transformed through the frame to compute the exact screen angle
    /// (keeps diagonal text parallel to kinematic lines across any aspect ratio or log scale).
    pub angle_data: Option<(f64, f64)>,
    pub color: Color,
    pub size: f64,
    /// ROOT TLatex alignment code (`11..33`, e.g. `12` left-center, `22` center-center, `32` right-center).
    pub align: u8,
    pub clip: bool,
    pub bg: Option<(Color, f64)>,
}

/// ROOT's text alignment code, given as such or in words; centred both ways if it is neither.
pub(crate) fn parse_align(v: Option<&Value>) -> u8 {
    const CENTERED: u8 = 22;
    let Some(v) = v else {
        return CENTERED;
    };
    if let Some(code @ 11..=33) = v.as_u64() {
        return code as u8;
    }
    match v.as_str().map(dashed_word).as_deref() {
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

impl Annotation {
    pub fn parse_list(v: &Value, theme: Theme) -> Vec<Self> {
        let items = v.array_at("annotations").into_iter().flatten();
        items
            .filter_map(|item| Self::parse_one(item, theme))
            .collect()
    }

    fn parse_one(item: &Value, theme: Theme) -> Option<Self> {
        let coords = item.str_at("coords").map(str::to_ascii_lowercase);
        let coords = match coords.as_deref() {
            Some("axes" | "frame" | "rel" | "relative") => AnnotationCoords::Axes,
            Some("ndc" | "canvas" | "figure") => AnnotationCoords::Ndc,
            _ => AnnotationCoords::Data,
        };
        let direction = |v: &Value| {
            let pair = v.as_array()?;
            let (dx, dy) = (pair.first()?.as_f64()?, pair.get(1)?.as_f64()?);
            (dx != 0.0 || dy != 0.0).then_some((dx, dy))
        };
        let slope = || item.f64_at("slope").map(|s| (1.0, s));
        Some(Self {
            text: item.str_at("text")?.to_string(),
            x: item.f64_at("x")?,
            y: item.f64_at("y")?,
            coords,
            angle: item.f64_at("angle"),
            angle_data: item.field("angle_data").and_then(direction).or_else(slope),
            color: item.color_at("color", theme).unwrap_or(Color::BLACK),
            size: item.clamped_at("size", 0.032, 0.010, 0.12),
            align: parse_align(item.get("align")),
            clip: item
                .bool_at("clip")
                .unwrap_or(coords == AnnotationCoords::Data),
            bg: item
                .color_at("bg_color", theme)
                .map(|c| (c, item.clamped_at("bg_alpha", 0.82, 0.0, 1.0))),
        })
    }

    /// Resolve anchor `(px, py)` in canvas pixels (`None` if non-positive on a log data axis).
    pub fn pixel_pos(&self, f: &Frame, pad_rect: &PadRect) -> Option<(f64, f64)> {
        match self.coords {
            AnnotationCoords::Data => sheet::to_pixel(f, self.x, self.y),
            AnnotationCoords::Axes => Some((
                f.x0 + self.x * (f.x1 - f.x0),
                f.bottom - self.y * (f.bottom - f.top),
            )),
            AnnotationCoords::Ndc => Some((pad_rect.x(self.x), pad_rect.y(self.y))),
        }
    }

    /// Resolve the screen counter-clockwise angle in degrees (honouring `angle_data` / `slope`).
    pub fn resolved_angle(&self, f: &Frame) -> f64 {
        self.angle_data
            .and_then(|direction| self.angle_along(f, direction))
            .or(self.angle)
            .unwrap_or(0.0)
    }

    /// The screen angle of a small step from the anchor (from the middle of the frame, if the anchor is not a data
    /// point) in the data-space direction `(dx, dy)`.
    fn angle_along(&self, f: &Frame, (dx, dy): (f64, f64)) -> Option<f64> {
        let (x, y) = match self.coords {
            AnnotationCoords::Data => (self.x, self.y),
            _ => (0.5 * (f.xmin + f.xmax), 0.5 * (f.ymin + f.ymax)),
        };
        let step = |at: f64, min: f64, max: f64, log: bool| {
            1e-3 * if log {
                at.abs().max(min.max(1e-9))
            } else {
                (max - min).abs().max(1e-9)
            }
        };
        let scale = (step(x, f.xmin, f.xmax, f.logx) / dx.abs().max(1e-12))
            .min(step(y, f.ymin, f.ymax, f.logy) / dy.abs().max(1e-12))
            .min(1.0);
        let from = sheet::to_pixel(f, x, y)?;
        let to = sheet::to_pixel(f, x + dx * scale, y + dy * scale)?;
        let (right, down) = (to.0 - from.0, to.1 - from.1);
        (right.hypot(down) > 1e-9).then(|| (-down).atan2(right).to_degrees())
    }

    /// Approximate axis-aligned pixel bounding box `(x0, y0, x1, y1)` for auto-legend collision scoring.
    pub fn bbox(
        &self,
        f: &Frame,
        pad_rect: &PadRect,
        pad: &Pad,
        font: u16,
    ) -> Option<(f64, f64, f64, f64)> {
        let (px, py) = self.pixel_pos(f, pad_rect)?;
        let sz = Latex::new(&self.text, 0.0, 0.0, self.size, font, self.align).size(pad);
        let rad = self.resolved_angle(f).to_radians();
        let (ca, sa) = (rad.cos().abs(), rad.sin().abs());
        let w = sz.width * ca + sz.height() * sa;
        let h = sz.width * sa + sz.height() * ca;
        let x0 = px - self.share_before() * w;
        let y0 = match self.align % 10 {
            1 => py - h,
            3 => py,
            _ => py - 0.5 * h,
        };
        Some((x0, y0, x0 + w, y0 + h))
    }

    /// The share of the text's width that lies before the anchor.
    fn share_before(&self) -> f64 {
        match self.align / 10 {
            1 => 0.0,
            3 => 1.0,
            _ => 0.5,
        }
    }
}

/// Draw either the frame-clipped (`clipped = true`) or unclipped (`clipped = false`) annotations.
pub fn draw_annotations(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    annotations: &[Annotation],
    font: u16,
    clipped: bool,
) {
    for ann in annotations {
        if ann.clip != clipped || ann.text.trim().is_empty() {
            continue;
        }
        let Some((px, py)) = ann.pixel_pos(f, pad_rect) else {
            continue;
        };
        let angle = ann.resolved_angle(f);
        if ann.bg.is_some() && angle.abs() < 1e-3 {
            if let Some((x0, y0, x1, y1)) = ann.bbox(f, pad_rect, pad, font) {
                let (w, h) = ((x1 - x0) + 10.0, (y1 - y0) + 10.0);
                c.rect_alpha(x0 - 5.0, y0 - 5.0, w, h, ann.bg, None);
            }
        }
        let mut text =
            Latex::new(&ann.text, pix(px), pix(py), ann.size, font, ann.align).color(ann.color);
        if angle.abs() > 1e-6 {
            text = text.angle(angle);
        }
        text.draw(c, pad);
    }
}

/// Common experiment / luminosity / axis metadata shared across standard plots.
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub theme: Theme,
    pub grid: GridConfig,
    pub cms_label: String,
    pub lumi_label: String,
    pub extra_lines: Vec<String>,
    pub title: String,
    pub x_title: String,
    pub y_title: String,
    pub log_x: bool,
    pub log_y: bool,
    pub x_range: Option<(f64, f64)>,
    pub y_range: Option<(f64, f64)>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub legend_alpha: Option<f64>,
    pub legend_bg: Option<Color>,
    pub legend_size: Option<f64>,
    pub legend_entries: Option<Vec<RichLegendItem>>,
    pub clip_markers: bool,
    pub vlines: Vec<RefLine>,
    pub hlines: Vec<RefLine>,
    pub annotations: Vec<Annotation>,
}

impl Meta {
    pub fn from_json(v: &Value, default_x: &str, default_y: &str, default_log_y: bool) -> Meta {
        let experiment = v
            .str_at("experiment")
            .and_then(Experiment::parse)
            .unwrap_or(Experiment::Cms);
        let title_align = match v.word_at("title_align").as_deref() {
            Some("center" | "centre" | "middle") => Some(TitleAlign::Center),
            Some("end" | "right" | "top") => Some(TitleAlign::End),
            _ => None,
        };
        let theme = Theme::for_experiment(
            experiment,
            LabelLoc::from_json(v.get("label_loc")),
            v.bool_at("grid"),
            v.bool_at("legend_frame"),
            title_align,
        );
        let label = v.str_at("exp_label").or_else(|| v.str_at("cms_label"));
        let default_status = if experiment == Experiment::None {
            ""
        } else {
            "Preliminary"
        };
        let stamp = || experiment.format_stamp(v.str_at("status").unwrap_or(default_status));
        let is_log = |bool_key: &str, scale_key: &str| {
            v.bool_at(bool_key).or_else(|| v.log_scale_at(scale_key))
        };
        let size = |key: &str, lo: f64, hi: f64| v.f64_at(key).filter(|x| (lo..=hi).contains(x));
        let extra_lines = v.array_at("extra_lines").into_iter().flatten();
        Meta {
            theme,
            grid: GridConfig::from_json(v, theme),
            cms_label: label.map_or_else(stamp, str::to_string),
            lumi_label: v.string_at("lumi_label"),
            extra_lines: extra_lines
                .filter_map(|line| line.as_str().map(String::from))
                .collect(),
            title: v.string_at("title"),
            x_title: v.str_at("x_title").unwrap_or(default_x).to_string(),
            y_title: v.str_at("y_title").unwrap_or(default_y).to_string(),
            log_x: is_log("log_x", "x_scale").unwrap_or(false),
            log_y: is_log("log_y", "y_scale").unwrap_or(default_log_y),
            x_range: v.range_at("x_range"),
            y_range: v.range_at("y_range"),
            width: size("width", 400.0, 2400.0),
            height: size("height", 320.0, 2000.0),
            legend_alpha: v.alpha_at("legend_alpha"),
            legend_bg: v.color_at("legend_bg", theme),
            legend_size: v.f64_at("legend_size").map(|s| s.clamp(0.014, 0.070)),
            legend_entries: parse_explicit_legend_entries(v, theme),
            clip_markers: v.bool_at("clip_markers").unwrap_or(true),
            vlines: RefLine::parse_list_lenient(v, "vlines", "x", theme),
            hlines: RefLine::parse_list_lenient(v, "hlines", "y", theme),
            annotations: Annotation::parse_list(v, theme),
        }
    }
}

pub fn palette_color(index: usize) -> Color {
    Color::hex(PALETTE[index % PALETTE.len()]).unwrap_or(Color::BLACK)
}

/// Resolve a `#RRGGBB`, `#RGB`, CSS/matplotlib/ROOT named colour, or `C0`..`C9` palette slot.
pub fn resolve_color(spec: &str, theme: Option<Theme>) -> Option<Color> {
    let raw = spec.trim();
    if let Some(c) = Color::hex(raw) {
        return Some(c);
    }
    // Matplotlib C0..C9 cycle shorthands resolve against the active theme palette
    if let Some(rest) = raw.strip_prefix('C').or_else(|| raw.strip_prefix('c')) {
        if !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit()) {
            if let Ok(idx) = rest.parse::<usize>() {
                return Some(match theme {
                    Some(t) => t.color(idx),
                    None => palette_color(idx),
                });
            }
        }
    }
    let key = raw.to_ascii_lowercase().replace([' ', '-', '_'], "");
    let hex = match key.as_str() {
        "black" | "k" | "kblack" => "#000000",
        "white" | "w" | "kwhite" => "#FFFFFF",
        "red" | "r" | "kred" => "#D62728",
        "blue" | "b" | "kblue" => "#1F77B4",
        "green" | "g" | "kgreen" => "#2CA02C",
        "orange" | "korange" => "#FF7F0E",
        "purple" | "violet" | "kviolet" => "#832DB6",
        "cyan" | "c" | "kcyan" => "#17BECF",
        "magenta" | "m" | "kmagenta" => "#CC79A7",
        "yellow" | "y" | "kyellow" => "#E6C200",
        "teal" | "kteal" => "#008080",
        "navy" => "#001F5B",
        "crimson" => "#BD1F01",
        "gold" | "amber" => "#FFA90E",
        "gray" | "grey" | "kgray" => "#7F7F7F",
        "lightgray" | "lightgrey" => "#C0C0C0",
        "darkgray" | "darkgrey" => "#404040",
        "brown" => "#8C564B",
        "pink" | "kpink" => "#E377C2",
        "olive" => "#808000",
        "coral" => "#E76300",
        "indigo" => "#4B0082",
        "steelblue" => "#3F90DA",
        "royalblue" | "kazure" => "#2B6CB0",
        "skyblue" => "#56B4E9",
        "dodgerblue" => "#1E90FF",
        "darkblue" => "#0B3C5D",
        "darkgreen" | "forestgreen" => "#228B22",
        "seagreen" | "kspring" => "#009E73",
        "darkred" | "firebrick" | "maroon" => "#8B1A1A",
        "darkorange" => "#D55E00",
        "salmon" => "#FA8072",
        "chocolate" => "#A96B59",
        "slategray" | "slategrey" => "#708090",
        "turquoise" => "#0AAFB6",
        "lime" => "#32CD32",
        "plum" => "#8E4585",
        _ => return None,
    };
    Color::hex(hex)
}

pub fn parse_color(spec: Option<&str>, fallback_idx: usize) -> Color {
    spec.and_then(|s| resolve_color(s, None))
        .unwrap_or_else(|| palette_color(fallback_idx))
}

/// Line dash style (`solid`, `dashed`, `dotted`, `dashdot`, `longdash`, `dashdotdot`,
/// `loosely_dashed`, `densely_dotted`, `none`, or matplotlib shorthands `-`, `--`, `:`, `-.`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStyle {
    Solid,
    Dashed,
    Dotted,
    DashDot,
    LongDash,
    DashDotDot,
    LooselyDashed,
    DenselyDotted,
    None,
}

impl LineStyle {
    pub fn parse(s: Option<&str>, default: LineStyle) -> LineStyle {
        let Some(name) = s.map(str::trim) else {
            return default;
        };
        match name {
            "-" => return LineStyle::Solid,
            "--" => return LineStyle::Dashed,
            ":" => return LineStyle::Dotted,
            "-." => return LineStyle::DashDot,
            "" => return LineStyle::None,
            _ => {}
        }
        match name
            .to_ascii_lowercase()
            .replace([' ', '_', '-'], "")
            .as_str()
        {
            "solid" => LineStyle::Solid,
            "dashed" | "dash" => LineStyle::Dashed,
            "dotted" | "dot" => LineStyle::Dotted,
            "dashdot" => LineStyle::DashDot,
            "longdash" | "longdashed" => LineStyle::LongDash,
            "dashdotdot" => LineStyle::DashDotDot,
            "looselydashed" | "loosedash" => LineStyle::LooselyDashed,
            "denselydotted" | "densedot" => LineStyle::DenselyDotted,
            "none" | "off" => LineStyle::None,
            _ => default,
        }
    }

    pub fn is_none(self) -> bool {
        self == LineStyle::None
    }

    pub fn stroke(self, c: &Canvas, color: Color, width_units: f64) -> Stroke {
        let unit = c.line_unit();
        let dash: &[f64] = match self {
            LineStyle::Solid | LineStyle::None => &[],
            LineStyle::Dashed => &[6.0, 4.0],
            LineStyle::Dotted => &[1.8, 3.0],
            LineStyle::DashDot => &[6.0, 3.0, 1.8, 3.0],
            LineStyle::LongDash => &[11.0, 4.5],
            LineStyle::DashDotDot => &[6.5, 2.5, 1.6, 2.5, 1.6, 2.5],
            LineStyle::LooselyDashed => &[5.0, 7.5],
            LineStyle::DenselyDotted => &[1.3, 1.8],
        };
        Stroke {
            color,
            width: width_units * unit,
            dash: (!dash.is_empty()).then(|| dash.iter().map(|length| length * unit).collect()),
        }
    }
}

/// Clipped vector hatch pattern for filled histograms & uncertainty bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HatchStyle {
    None,
    Slash,
    Backslash,
    Cross,
    Vertical,
    Horizontal,
    Plus,
}

impl HatchStyle {
    pub fn parse(s: Option<&str>) -> Self {
        match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("/" | "//" | "slash" | "diag" | "diagonal") => Self::Slash,
            Some("\\" | "\\\\" | "backslash" | "rdiag") => Self::Backslash,
            Some("x" | "xx" | "cross" | "crosshatch") => Self::Cross,
            Some("|" | "||" | "vert" | "vertical") => Self::Vertical,
            Some("-" | "--" | "horiz" | "horizontal") => Self::Horizontal,
            Some("+" | "++" | "plus" | "grid") => Self::Plus,
            _ => Self::None,
        }
    }

    pub fn is_none(self) -> bool {
        self == Self::None
    }
}

/// Fill a rectangle `[x1, x2] x [y1, y2]` (canvas pixels) with a crisp clipped hatch pattern.
#[allow(clippy::too_many_arguments)]
pub fn draw_hatch_rect(
    c: &mut Canvas,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    color: Color,
    hatch: HatchStyle,
    spacing: f64,
    alpha: f64,
) {
    const MOST_LINES: f64 = 20_000.0;
    let (mut left, mut right) = (x1.min(x2), x1.max(x2));
    let (mut top, mut bottom) = (y1.min(y2), y1.max(y2));
    let step = spacing.max(4.0);
    if (right - left) + (bottom - top) > MOST_LINES * step {
        // an error far beyond the axis makes a very long box, of which only the part on the page shows
        (left, right) = (left.max(0.0), right.min(c.width()));
        (top, bottom) = (top.max(0.0), bottom.min(c.height()));
    }
    let (w, h) = (right - left, bottom - top);
    if hatch.is_none() || w <= 0.5 || h <= 0.5 {
        return;
    }
    let step = step.max((w + h) / MOST_LINES);
    let pen = Stroke::solid(color, 1.0 * c.line_unit());
    c.begin_clip(left, top, w, h);
    let rises = matches!(hatch, HatchStyle::Slash | HatchStyle::Cross);
    let falls = matches!(hatch, HatchStyle::Backslash | HatchStyle::Cross);
    for (wanted, from, to) in [(rises, bottom, top), (falls, top, bottom)] {
        let mut x = -h;
        while wanted && x <= w + h {
            c.line_alpha(left + x, from, left + x + h, to, &pen, alpha);
            x += step;
        }
    }
    if matches!(hatch, HatchStyle::Vertical | HatchStyle::Plus) {
        let mut x = left + 0.5 * step;
        while x < right {
            c.line_alpha(x, top, x, bottom, &pen, alpha);
            x += step;
        }
    }
    if matches!(hatch, HatchStyle::Horizontal | HatchStyle::Plus) {
        let mut y = top + 0.5 * step;
        while y < bottom {
            c.line_alpha(left, y, right, y, &pen, alpha);
            y += step;
        }
    }
    c.end_clip();
}

/// Parse a marker specification from JSON: human name (`"circle"`, `"square"`, `"triangle"`, ...),
/// matplotlib single-character code (`"o"`, `"s"`, `"^"`, `"v"`, `"d"`, `"*"`, `"x"`, `"+"`),
/// `"none"`, or raw ROOT marker code (`1..34`).
pub fn parse_marker(v: Option<&Value>, default: Option<i32>) -> Option<i32> {
    let Some(v) = v else {
        return default;
    };
    if let Some(code) = v.as_i64() {
        return if code <= 0 { None } else { Some(code as i32) };
    }
    let Some(s) = v.as_str() else {
        return default;
    };
    match s.trim() {
        "o" => return Some(20),
        "s" => return Some(21),
        "^" => return Some(22),
        "v" => return Some(23),
        "d" | "D" => return Some(33),
        "*" => return Some(29),
        "x" | "X" => return Some(5),
        "+" => return Some(34),
        "." => return Some(7),
        "" => return None,
        _ => {}
    }
    match s
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '-'], "_")
        .as_str()
    {
        "none" | "off" => None,
        "circle" | "filled_circle" => Some(20),
        "open_circle" | "hollow_circle" => Some(24),
        "square" | "filled_square" => Some(21),
        "open_square" | "hollow_square" => Some(25),
        "triangle" | "triangle_up" | "up" => Some(22),
        "open_triangle" | "open_triangle_up" => Some(26),
        "triangle_down" | "down" => Some(23),
        "open_triangle_down" => Some(32),
        "diamond" | "filled_diamond" => Some(33),
        "open_diamond" | "hollow_diamond" => Some(27),
        "star" | "filled_star" => Some(29),
        "open_star" | "hollow_star" => Some(30),
        "plus" | "thick_plus" => Some(34),
        "open_plus" => Some(28),
        "cross" => Some(5),
        "dot" => Some(7),
        _ => default,
    }
}

pub fn dotted_grid(c: &Canvas) -> Stroke {
    let u = c.line_unit();
    Stroke {
        color: Color(0.75, 0.75, 0.75),
        width: 0.9 * u,
        dash: Some(vec![1.5 * u, 3.0 * u]),
    }
}

/// Draw configurable major (and optional minor) x/y grid lines inside `f`.
pub fn draw_grid_lines(
    c: &mut Canvas,
    f: &Frame,
    xdiv: &Divisions,
    ydiv: &Divisions,
    cfg: GridConfig,
    default_color: Color,
    default_alpha: f64,
) {
    if cfg.style.is_none() || !(cfg.x || cfg.y) {
        return;
    }
    let color = cfg.color.unwrap_or(default_color);
    let alpha = if cfg.color.is_some() || cfg.alpha < 1.0 {
        cfg.alpha
    } else {
        default_alpha
    };
    let major = (cfg.style.stroke(c, color, cfg.width), alpha);
    let minor = (
        LineStyle::Dotted.stroke(c, color, (cfg.width * 0.72).max(0.45)),
        (alpha * 0.55).clamp(0.08, 1.0),
    );
    let mut lines = |divisions: &Divisions, line: &dyn Fn(f64) -> (f64, f64, f64, f64)| {
        for tick in &divisions.ticks {
            // the frame itself is at both ends
            if tick.at <= 1e-6 || tick.at >= 1.0 - 1e-6 {
                continue;
            }
            let (pen, alpha) = match tick.rank {
                0 => &major,
                1 if cfg.minor => &minor,
                _ => continue,
            };
            let (x1, y1, x2, y2) = line(tick.at);
            c.line_alpha(x1, y1, x2, y2, pen, *alpha);
        }
    };
    if cfg.x {
        lines(xdiv, &|at| {
            let x = f.x0 + at * (f.x1 - f.x0);
            (x, f.top, x, f.bottom)
        });
    }
    if cfg.y {
        lines(ydiv, &|at| {
            let y = f.bottom - at * (f.bottom - f.top);
            (f.x0, y, f.x1, y)
        });
    }
}

/// Draw a vertical reference line without its label, if it lies in the frame. Returns its pixel x then.
pub(crate) fn draw_vline(c: &mut Canvas, f: &Frame, line: &RefLine) -> Option<f64> {
    let u = f.ux(line.pos);
    if (f.logx && line.pos <= 0.0) || u < f.ux_min() || u > f.ux_max() {
        return None;
    }
    let x = f.px(u);
    if !line.style.is_none() {
        let pen = line.style.stroke(c, line.color, line.width);
        c.line(x, f.top, x, f.bottom, &pen);
    }
    Some(x)
}

/// [`draw_vline`] for a horizontal line.
fn draw_hline(c: &mut Canvas, f: &Frame, line: &RefLine) -> Option<f64> {
    let u = f.uy(line.pos);
    if (f.logy && line.pos <= 0.0) || u < f.uy_min() || u > f.uy_max() {
        return None;
    }
    let y = f.py(u);
    if !line.style.is_none() {
        let pen = line.style.stroke(c, line.color, line.width);
        c.line(f.x0, y, f.x1, y, &pen);
    }
    Some(y)
}

/// Draw vertical and horizontal reference lines (`vlines` / `hlines`) inside a clipped frame.
pub fn draw_ref_lines(
    c: &mut Canvas,
    pad: &Pad,
    f: &Frame,
    vlines: &[RefLine],
    hlines: &[RefLine],
    theme: Theme,
) {
    let label = |c: &mut Canvas, line: &RefLine, x: f64, y: f64, size: f64, align: u8| {
        if !line.label.is_empty() {
            Latex::new(&line.label, pix(x), pix(y), size, theme.font, align)
                .color(line.color)
                .draw(c, pad);
        }
    };
    for line in vlines {
        let Some(x) = draw_vline(c, f, line) else {
            continue;
        };
        let on_left_half = x < f.x0 + 0.45 * (f.x1 - f.x0);
        if line.label_right.unwrap_or(on_left_half) {
            label(c, line, x + 8.0, f.top + 18.0, 0.029, 13);
        } else {
            label(c, line, x - 8.0, f.top + 18.0, 0.029, 33);
        }
    }
    for line in hlines {
        if let Some(y) = draw_hline(c, f, line) {
            label(c, line, f.x1 - 10.0, y - 6.0, 0.028, 31);
        }
    }
}

/// Draw experiment label, luminosity/energy text, and any extra lines using the resolved [`Theme`].
/// Returns the bottom y-coordinate (pixels) of any inside-frame label block.
pub fn draw_meta_header(c: &mut Canvas, pad: &Pad, f: &Frame, meta: &Meta, size: f64) -> f64 {
    meta.theme.draw_experiment_header(
        c,
        pad,
        f,
        &meta.cms_label,
        &meta.lumi_label,
        &meta.extra_lines,
        size,
    )
}

/// Draw experiment label above the frame (for full-bleed plots such as matrices and forest summaries).
pub fn draw_header_above(c: &mut Canvas, pad: &Pad, f: &Frame, meta: &Meta, size: f64) {
    let mut above = meta.theme;
    above.label_loc = LabelLoc::AboveLeft;
    above.draw_experiment_header(c, pad, f, &meta.cms_label, &meta.lumi_label, &[], size);
}

/// The divisions of the x and y axis of a frame; `y_ndiv` counts them on a linear y axis (510: about ten labels,
/// each interval split in five).
pub(crate) fn frame_divisions(
    f: &Frame,
    pad_rect: &PadRect,
    y_ndiv: i32,
) -> (Divisions, Divisions) {
    let x = if f.logx {
        axis::log(f.xmin, f.xmax, 6, (f.x1 - f.x0) / pad_rect.w)
    } else {
        axis::linear(f.xmin, f.xmax, 510)
    };
    let y = if f.logy {
        axis::log(f.ymin, f.ymax, 6, (f.bottom - f.top) / pad_rect.h)
    } else {
        axis::linear(f.ymin, f.ymax, y_ndiv)
    };
    (x, y)
}

pub(crate) fn frame_pen(c: &Canvas, theme: Theme) -> Stroke {
    Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit())
}

pub(crate) fn outline_frame(c: &mut Canvas, f: &Frame, pen: &Stroke) {
    let (w, h) = (f.x1 - f.x0, f.bottom - f.top);
    c.rect(f.x0, f.top, w, h, None, Some(pen));
}

/// Ticks into the frame from all four sides: each axis' divisions with the length of its major ticks (a fraction
/// of the pad).
pub(crate) fn draw_mirrored_ticks(
    c: &mut Canvas,
    pad_rect: &PadRect,
    f: &Frame,
    (xdiv, x_size): (&Divisions, f64),
    (ydiv, y_size): (&Divisions, f64),
    pen: &Stroke,
) {
    let longest = x_size * (f.x1 - f.x0) / pad_rect.w * pad_rect.h;
    for t in &xdiv.ticks {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        let length = longest * 0.5f64.powi(t.rank as i32);
        c.line(x, f.bottom - length, x, f.bottom, pen);
        c.line(x, f.top, x, f.top + length, pen);
    }
    let longest = y_size * (f.bottom - f.top) / pad_rect.h * pad_rect.w;
    for t in &ydiv.ticks {
        let y = f.bottom - t.at * (f.bottom - f.top);
        let length = longest * 0.5f64.powi(t.rank as i32);
        c.line(f.x0, y, f.x0 + length, y, pen);
        c.line(f.x1 - length, y, f.x1, y, pen);
    }
}

/// Text sizes of the main frame's axes: the numbers, the power of ten taken out of them, the titles.
const NUMBER_SIZE: f64 = 0.038;
const EXPONENT_SIZE: f64 = 0.034;
const TITLE_SIZE: f64 = 0.044;

/// Draw standard white frame, configurable grid, numeric x & y axes, and axis titles.
#[allow(clippy::too_many_arguments)]
pub fn draw_axes_with_grid(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    x_title: &str,
    y_title: &str,
    draw_x_labels: bool,
    theme: Theme,
    grid_cfg: GridConfig,
) {
    let black = frame_pen(c, theme);
    let (xdiv, ydiv) = frame_divisions(f, pad_rect, 510);
    draw_grid_lines(c, f, &xdiv, &ydiv, grid_cfg, Color(0.75, 0.75, 0.75), 1.0);
    outline_frame(c, f, &black);

    HorizontalAxis {
        y: f.bottom,
        left: f.x0,
        right: f.x1,
        pad_w: pad_rect.w,
        pad_h: pad_rect.h,
        divisions: &xdiv,
        tick_size: theme.x_tick_size,
        down: false,
        labels: draw_x_labels,
        label_size: NUMBER_SIZE,
        label_offset: 0.008,
        font: theme.font,
        grid_to: None,
    }
    .draw(c, pad, &black, &black);
    let top_tick = theme.x_tick_size * (f.x1 - f.x0) / pad_rect.w * pad_rect.h;
    for t in &xdiv.ticks {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        let end = f.top + top_tick * 0.5f64.powi(t.rank as i32);
        c.line(x, f.top, x, end, &black);
    }

    VerticalAxis {
        x: f.x0,
        bottom: f.bottom,
        top: f.top,
        canvas: (pad_rect.w, pad_rect.h),
        side: Side::Left,
        divisions: &ydiv,
        log: f.logy,
        tick_size: theme.y_tick_size,
        label_size: NUMBER_SIZE,
        label_offset: 0.008,
        font: theme.font,
        grid_to: None,
    }
    .draw(c, pad, &black, &black);
    let right_tick = theme.y_tick_size * (f.bottom - f.top) / pad_rect.h * pad_rect.w;
    for t in &ydiv.ticks {
        let y = f.bottom - t.at * (f.bottom - f.top);
        let end = f.x1 - right_tick * 0.5f64.powi(t.rank as i32);
        c.line(f.x1, y, end, y, &black);
    }

    if !f.logy && ydiv.exponent != 0 {
        draw_y_exponent(c, pad, pad_rect, f, &ydiv, theme);
    }
    if draw_x_labels {
        let exponent = if f.logx { 0 } else { xdiv.exponent };
        draw_x_title(c, pad, pad_rect, f, x_title, exponent, theme);
    }
    if !y_title.is_empty() {
        let (y, align) = match theme.title_align {
            TitleAlign::Center => (0.5 * (f.top + f.bottom), 22),
            TitleAlign::End => (f.top, 32),
        };
        let x = pix(f.x0 - 82.0);
        Latex::new(y_title, x, pix(y), TITLE_SIZE, theme.font, align)
            .angle(90.0)
            .draw(c, pad);
    }
}

/// The power of ten of a linear y axis: above the frame's corner, or left of it above the numbers if the
/// experiment's name is there.
fn draw_y_exponent(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    ydiv: &Divisions,
    theme: Theme,
) {
    let (x, gap, align) = match theme.label_loc {
        LabelLoc::AboveLeft | LabelLoc::Split => {
            let number_at_top = ydiv.labels.last().is_some_and(|l| l.at > 0.92);
            let gap = if number_at_top {
                (0.55 * NUMBER_SIZE * pad.height + 6.0).max(16.0)
            } else {
                10.0
            };
            (f.x0 - 0.008 * pad_rect.w, gap, 31)
        }
        _ => (f.x0, 8.0, 11),
    };
    let y = (f.top - gap).max(EXPONENT_SIZE * pad.height + 2.0);
    let text = axis::exponent_text(ydiv.exponent);
    Latex::new(&text, pix(x), pix(y), EXPONENT_SIZE, theme.font, align).draw(c, pad);
}

/// The title of the x axis, and its power of ten (`exponent`, 0 for none) at the right end, which the title avoids.
fn draw_x_title(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    title: &str,
    exponent: i32,
    theme: Theme,
) {
    let (mut x, align) = match theme.title_align {
        TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
        TitleAlign::End => (f.x1, 32),
    };
    let mut y = f.bottom + 54.0 + if f.logx { 4.0 } else { 0.0 };
    if exponent != 0 {
        let text = axis::exponent_text(exponent);
        let latex = |x: f64, y: f64| Latex::new(&text, x, y, EXPONENT_SIZE, theme.font, 31);
        let size = latex(0.0, 0.0).size(pad);
        let numbers_end = f.bottom + (0.008 + 0.8 * NUMBER_SIZE) * pad_rect.h;
        let exponent_y = numbers_end + size.over + 3.0;
        latex(pix(f.x1), pix(exponent_y)).draw(c, pad);
        match theme.title_align {
            // left of the power of ten, on the usual baseline
            TitleAlign::End => x = (f.x1 - (size.width + 14.0)).max(f.x0 + 20.0),
            // a title so wide that they would meet goes below it, as far as the page allows
            TitleAlign::Center => {
                let title = Latex::new(title, 0.0, 0.0, TITLE_SIZE, theme.font, 22).size(pad);
                if 0.5 * title.width > 0.5 * (f.x1 - f.x0) - size.width - 8.0 {
                    let lowest = pad_rect.y + pad_rect.h - title.under - 4.0;
                    let below = (exponent_y + 6.0 + 0.5 * title.over).min(lowest);
                    y += (below - (f.bottom + 54.0)).max(0.0);
                }
            }
        }
    }
    if !title.is_empty() {
        Latex::new(title, pix(x), pix(y), TITLE_SIZE, theme.font, align).draw(c, pad);
    }
}

/// Draw standard white frame, optional grid, numeric x & y axes, and axis titles following `theme`.
#[allow(clippy::too_many_arguments)]
pub fn draw_axes_and_titles(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    x_title: &str,
    y_title: &str,
    draw_x_labels: bool,
    theme: Theme,
) {
    let grid = GridConfig::from_theme(theme);
    draw_axes_with_grid(
        c,
        pad,
        pad_rect,
        f,
        x_title,
        y_title,
        draw_x_labels,
        theme,
        grid,
    );
}

/// Redraw clean black frame border + ticks on top of plotted bands/curves.
pub fn redraw_frame_ticks(c: &mut Canvas, pad_rect: &PadRect, f: &Frame, theme: Theme) {
    let pen = frame_pen(c, theme);
    let (xdiv, ydiv) = frame_divisions(f, pad_rect, 510);
    let (x, y) = ((&xdiv, theme.x_tick_size), (&ydiv, theme.y_tick_size));
    draw_mirrored_ticks(c, pad_rect, f, x, y, &pen);
    outline_frame(c, f, &pen);
}

/// A flexible legend entry supporting dashed/dotted lines, filled bands, markers, and text-only rows.
#[derive(Debug, Clone)]
pub struct LegendItem {
    pub label: String,
    pub fill: Option<(Color, f64)>,
    pub line: Option<(Color, f64, LineStyle)>,
    pub marker: Option<(i32, f64, Color)>,
}

/// Extended legend entry supporting compound 3-line expected ±1σ swatches (`band_lines` + center `line`
/// + optional `fill`) and contrasting marker outlines (`marker_edge`).
#[derive(Debug, Clone, PartialEq)]
pub struct RichLegendItem {
    pub label: String,
    pub fill: Option<(Color, f64)>,
    /// Flanking top & bottom horizontal lines (for 3-line expected ±1σ or outlined band swatches).
    pub band_lines: Option<(Color, f64, LineStyle)>,
    pub line: Option<(Color, f64, LineStyle)>,
    pub marker: Option<(i32, f64, Color)>,
    pub marker_edge: Option<Color>,
}

/// Draw a marker with an optional contrasting outline (`marker_edge_color`) via [`marker::open_counterpart`].
pub fn draw_marker_with_edge(
    c: &mut Canvas,
    style: i32,
    px: f64,
    py: f64,
    size: f64,
    color: Color,
    edge: Option<Color>,
) {
    marker::draw(c, style, px, py, size, color);
    if let (Some(edge), Some(outline)) = (edge, marker::open_counterpart(style)) {
        marker::draw(c, outline, px, py, size, edge);
    }
}

/// Parse `band_lines` / `legend_band_lines` (`bool` or `{color, style, width}`) for compound legend swatches.
pub fn parse_legend_band_lines(
    v: Option<&Value>,
    fallback_col: Color,
    theme: Theme,
) -> Option<(Color, f64, LineStyle)> {
    let default = (fallback_col, 1.5, LineStyle::Dotted);
    match v? {
        Value::Bool(true) => Some(default),
        Value::Object(look) => {
            Some(parse_line_look(look, default, theme)).filter(|(_, _, style)| !style.is_none())
        }
        _ => None,
    }
}

/// Parse explicit `"legend_entries": [...]` overrides shared across all plots.
pub fn parse_explicit_legend_entries(v: &Value, theme: Theme) -> Option<Vec<RichLegendItem>> {
    let items = v.array_at("legend_entries")?.iter();
    Some(
        items
            .filter(|item| item.str_at("label").is_some_and(|label| !label.is_empty()))
            .map(|item| parse_legend_entry(item, theme))
            .collect(),
    )
}

fn parse_legend_entry(item: &Value, theme: Theme) -> RichLegendItem {
    let color = item.color_at("color", theme).unwrap_or(Color::BLACK);
    let width = item.clamped_at("line_width", 2.2, 0.4, 10.0);
    // a style or a line colour is enough to ask for a line
    let line = match item.str_of(&["style", "line_style"]) {
        Some(style) => {
            let color = item
                .color_of(&["line", "line_color"], theme)
                .unwrap_or(color);
            let style = LineStyle::parse(Some(style), LineStyle::Solid);
            (!style.is_none()).then_some((color, width, style))
        }
        None => item
            .color_at("line", theme)
            .map(|color| (color, width, LineStyle::Solid)),
    };
    RichLegendItem {
        label: item.string_at("label"),
        fill: item
            .color_at("fill", theme)
            .map(|c| (c, item.clamped_at("fill_alpha", 0.30, 0.0, 1.0))),
        band_lines: parse_legend_band_lines(item.get("band_lines"), color, theme),
        line,
        marker: parse_marker(item.get("marker"), None).map(|style| {
            let size = item.clamped_at("marker_size", 1.0, 0.2, 4.0);
            let color = item.color_at("marker_color", theme).unwrap_or(color);
            (style, size, color)
        }),
        marker_edge: item.color_at("marker_edge_color", theme),
    }
}

impl RichLegendItem {
    /// A row with nothing but its label.
    pub(crate) fn text(label: &str) -> Self {
        Self {
            label: label.to_string(),
            fill: None,
            band_lines: None,
            line: None,
            marker: None,
            marker_edge: None,
        }
    }
}

impl From<&LegendItem> for RichLegendItem {
    fn from(it: &LegendItem) -> Self {
        Self {
            fill: it.fill,
            line: it.line,
            marker: it.marker,
            ..Self::text(&it.label)
        }
    }
}

/// Styling for a legend box (frameless transparent, frosted translucent, or classic bordered white).
#[derive(Debug, Clone, Copy)]
pub struct LegendBoxStyle {
    pub frame: bool,
    pub bg: Color,
    pub alpha: f64,
    pub border: Option<Color>,
    pub font: u16,
}

impl LegendBoxStyle {
    pub fn from_meta(meta: &Meta) -> Self {
        let plain = Self::from_theme(meta.theme);
        Self {
            bg: meta.legend_bg.unwrap_or(plain.bg),
            alpha: meta.legend_alpha.unwrap_or(plain.alpha),
            ..plain
        }
    }

    pub fn from_theme(theme: Theme) -> Self {
        Self {
            frame: theme.legend_frame,
            bg: Color::WHITE,
            alpha: if theme.legend_frame { 1.0 } else { 0.0 },
            border: theme.legend_frame.then_some(Color(0.78, 0.78, 0.78)),
            font: theme.font,
        }
    }
}

/// The height in pixels of a row of the plots' legends.
fn legend_row_height(pad: &Pad, text_size: f64) -> f64 {
    (text_size * pad.height * 1.48).max(24.0)
}

/// The plots' own legend look: one column of `items` with swatches 34 pixels wide and 0.68 rows tall.
fn plot_legend(
    items: &[RichLegendItem],
    pad: &Pad,
    text_size: f64,
    style: LegendBoxStyle,
) -> UnifiedLegend {
    let row_height = legend_row_height(pad, text_size);
    UnifiedLegend {
        font_size: text_size,
        font: style.font,
        row_height: Some(row_height),
        swatch_w: 34.0,
        swatch_h: 0.68 * row_height,
        swatch_gap: 10.0,
        frame: style.frame || (style.border.is_some() && style.alpha > 0.0),
        bg_color: style.bg,
        bg_alpha: style.alpha,
        border_color: style.border.unwrap_or(Color::BLACK),
        border_width: if style.border.is_some() { 1.0 } else { 0.0 },
        ..UnifiedLegend::new(items.iter().map(UnifiedLegendEntry::from).collect())
    }
}

/// Compute `(width, height)` in pixels of a legend box for `items`.
pub fn rich_legend_box_size(
    items: &[RichLegendItem],
    pad: &Pad,
    text_size: f64,
    style: LegendBoxStyle,
) -> (f64, f64) {
    plot_legend(items, pad, text_size, style).measure(*pad)
}

/// Compute the height (pixels) of a legend box rendered by [`draw_legend_box`].
pub fn legend_box_height(n_items: usize, pad: &Pad, text_size: f64, theme: Theme) -> f64 {
    if n_items == 0 {
        return 0.0;
    }
    let pad_y = if theme.legend_frame { 9.0 } else { 4.0 };
    2.0 * pad_y + n_items as f64 * legend_row_height(pad, text_size)
}

/// Draw a styled legend supporting compound swatches (`fill` + flanking `band_lines` + center `line`
/// + `marker`/`marker_edge`), transparent frameless layout, or translucent frosted backgrounds.
#[allow(clippy::too_many_arguments)]
pub fn draw_rich_legend_box(
    c: &mut Canvas,
    pad: &Pad,
    items: &[RichLegendItem],
    x_anchor: f64,
    y_top: f64,
    right_align: bool,
    text_size: f64,
    style: LegendBoxStyle,
) {
    let legend = plot_legend(items, pad, text_size, style);
    let x = if right_align {
        x_anchor - legend.measure(*pad).0
    } else {
        x_anchor
    };
    legend.draw_at(c, *pad, x, y_top);
}

/// Draw an auto-sized legend anchored at `(x_anchor, y_top)` in pixels, styled according to `theme`
/// (bordered white box for CMS/generic; clean frameless legend for ATLAS/LHCb/ALICE/DUNE).
#[allow(clippy::too_many_arguments)]
pub fn draw_legend_box(
    c: &mut Canvas,
    pad: &Pad,
    items: &[LegendItem],
    x_anchor: f64,
    y_top: f64,
    right_align: bool,
    text_size: f64,
    theme: Theme,
) {
    let items: Vec<RichLegendItem> = items.iter().map(RichLegendItem::from).collect();
    let style = LegendBoxStyle::from_theme(theme);
    draw_rich_legend_box(
        c,
        pad,
        &items,
        x_anchor,
        y_top,
        right_align,
        text_size,
        style,
    );
}

/// Geometric obstacles (in canvas pixel coordinates) used by [`place_legend`] to pick the cleanest
/// corner when `legend_pos: "auto"`.
#[derive(Debug, Clone)]
pub struct LegendObstacles {
    /// Polylines in pixel coordinates `(points, weight)` (curves, step outlines, error bars, band edges).
    pub polylines: Vec<(Vec<(f64, f64)>, f64)>,
    /// Occupied rectangles in pixel coordinates `(x0, y0, x1, y1, weight)` (bars, filled bins, bands, boxes).
    pub rects: Vec<(f64, f64, f64, f64, f64)>,
    /// Standalone points in pixel coordinates `(px, py, weight)` (markers, working points).
    pub points: Vec<(f64, f64, f64)>,
    /// Candidate placement order evaluated on ties when `legend_pos == LegendPos::Auto`.
    pub prefer: Vec<LegendPos>,
}

/// The corners in the order in which an automatic legend prefers them.
const CORNERS: [LegendPos; 4] = [
    LegendPos::TopRight,
    LegendPos::TopLeft,
    LegendPos::BottomRight,
    LegendPos::BottomLeft,
];

impl Default for LegendObstacles {
    fn default() -> Self {
        Self::with_prefer(&CORNERS)
    }
}

impl LegendObstacles {
    pub fn with_prefer(prefer: &[LegendPos]) -> Self {
        Self {
            prefer: prefer.to_vec(),
            polylines: Vec::new(),
            rects: Vec::new(),
            points: Vec::new(),
        }
    }

    pub fn push_polyline(&mut self, pts: Vec<(f64, f64)>, weight: f64) {
        if pts.len() >= 2 && weight > 0.0 {
            self.polylines.push((pts, weight));
        }
    }

    pub fn push_segment(&mut self, a: (f64, f64), b: (f64, f64), weight: f64) {
        if weight > 0.0 {
            self.polylines.push((vec![a, b], weight));
        }
    }

    pub fn push_rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, weight: f64) {
        let (lx, rx) = (x0.min(x1), x0.max(x1));
        let (ty, by) = (y0.min(y1), y0.max(y1));
        if rx > lx && by > ty && weight > 0.0 {
            self.rects.push((lx, ty, rx, by, weight));
        }
    }

    pub fn push_point(&mut self, px: f64, py: f64, weight: f64) {
        if px.is_finite() && py.is_finite() && weight > 0.0 {
            self.points.push((px, py, weight));
        }
    }
}

fn rects_overlap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
}

fn rect_overlap_area(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> f64 {
    let w = (a.2.min(b.2) - a.0.max(b.0)).max(0.0);
    let h = (a.3.min(b.3) - a.1.max(b.1)).max(0.0);
    w * h
}

impl From<LegendPos> for LegendPlacement {
    fn from(pos: LegendPos) -> Self {
        match pos {
            LegendPos::Auto => Self::Auto,
            LegendPos::TopRight => Self::TopRight,
            LegendPos::TopLeft => Self::TopLeft,
            LegendPos::BottomRight => Self::BottomRight,
            LegendPos::BottomLeft => Self::BottomLeft,
            LegendPos::TopCenter => Self::TopCenter,
            LegendPos::None => Self::None,
        }
    }
}

impl From<&RichLegendItem> for UnifiedLegendEntry {
    fn from(it: &RichLegendItem) -> Self {
        Self {
            fill: it.fill,
            band_lines: it.band_lines,
            line: it.line,
            marker: it.marker,
            marker_edge: it.marker_edge,
            ..Self::new(it.label.as_str())
        }
    }
}

impl From<&LegendItem> for UnifiedLegendEntry {
    fn from(it: &LegendItem) -> Self {
        Self::from(&RichLegendItem::from(it))
    }
}

/// Construct a [`UnifiedLegend`] styled from [`Meta`] (`theme.legend_frame`, `legend_alpha`,
/// `legend_bg`, `legend_size`, and `theme.font`).
pub fn unified_legend_from_meta(
    meta: &Meta,
    entries: Vec<UnifiedLegendEntry>,
    default_text_size: f64,
) -> UnifiedLegend {
    let style = LegendBoxStyle::from_meta(meta);
    let mut leg = UnifiedLegend::new(entries)
        .font_size(meta.legend_size.unwrap_or(default_text_size))
        .font(style.font)
        .frame(style.frame)
        .bg_color(style.bg)
        .bg_alpha(style.alpha);
    if let Some(border) = style.border {
        leg = leg.border_color(border);
    }
    leg
}

/// Measure the exact inside-frame experiment header bounding box `(x0, y0, x1, y1)` using
/// [`Latex::size`] on `cms_label`, `lumi_label`, and `extra_lines` (replacing hardcoded widths).
pub fn compute_header_box_measured(
    f: &Frame,
    pad: &Pad,
    meta: &Meta,
    header_bot: f64,
    base_size: f64,
) -> Option<(f64, f64, f64, f64)> {
    let theme = meta.theme;
    let (anchor, align) = theme.header_anchor(f);
    let lines = theme.header_lines(
        &meta.cms_label,
        &meta.lumi_label,
        &meta.extra_lines,
        base_size,
    );
    let width = lines
        .iter()
        .filter(|line| line.place == theme::HeaderPlace::Inside)
        .map(|line| {
            Latex::new(line.text, 0.0, 0.0, line.size, theme.font, align)
                .size(pad)
                .width
        })
        .fold(0.0, f64::max);
    if width <= 0.0 {
        return None;
    }
    let (left, right) = if theme.label_loc.is_inside_right() {
        ((anchor - width - 10.0).max(f.x0 + 8.0), f.x1 - 12.0)
    } else {
        (f.x0 + 12.0, (anchor + width + 10.0).min(f.x1 - 8.0))
    };
    Some((left, f.top + 8.0, right, header_bot + 4.0))
}

/// Measure the inside-frame experiment header bounding box `(x0, y0, x1, y1)` for auto-legend avoidance.
pub fn compute_header_box(f: &Frame, meta: &Meta, header_bot: f64) -> Option<(f64, f64, f64, f64)> {
    let w = meta.width.unwrap_or_else(|| ((f.x1 - f.x0) / 0.81).max(W));
    let h = meta
        .height
        .unwrap_or_else(|| ((f.bottom - f.top) / 0.78).max(H));
    let height = w.min(h);
    let pad = Pad {
        height,
        ttf_height: height.trunc(),
    };
    compute_header_box_measured(f, &pad, meta, header_bot, 0.042)
}

/// Score a candidate legend rectangle `(bx0, by0, bx1, by1)` against inside-frame headers,
/// rotated annotations, curves/polylines, filled regions/bars, and markers (lower = cleaner).
#[allow(clippy::too_many_arguments)]
pub fn score_legend_rect(
    bx: (f64, f64, f64, f64),
    f: &Frame,
    pad_rect: &PadRect,
    pad: &Pad,
    meta: &Meta,
    header_box: Option<(f64, f64, f64, f64)>,
    obstacles: &LegendObstacles,
) -> f64 {
    let mut score = 0.0;
    // 0. Frame overflow guard (e.g. shifted below a tall header into the bottom axis)
    if bx.0 < f.x0 + 2.0 || bx.2 > f.x1 - 2.0 || bx.1 < f.top + 2.0 || bx.3 > f.bottom - 4.0 {
        score += 400.0;
    }
    // 1. Inside-frame experiment header / extra_lines collision
    if header_box.is_some_and(|header| rects_overlap(bx, header)) {
        score += 500.0;
    }
    let pad_box = (bx.0 - 6.0, bx.1 - 6.0, bx.2 + 6.0, bx.3 + 6.0);
    let box_area = ((pad_box.2 - pad_box.0) * (pad_box.3 - pad_box.1)).max(1.0);
    let in_box =
        |px: f64, py: f64| px >= pad_box.0 && px <= pad_box.2 && py >= pad_box.1 && py <= pad_box.3;

    // 2. Rotated annotations (exact centerline segment clipping)
    for ann in &meta.annotations {
        let Some((px, py)) = ann.pixel_pos(f, pad_rect) else {
            continue;
        };
        let latex = Latex::new(&ann.text, 0.0, 0.0, ann.size, meta.theme.font, ann.align);
        let width = latex.size(pad).width;
        let angle = ann.resolved_angle(f).to_radians();
        let along = |t: f64| (px + t * angle.cos(), py - t * angle.sin());
        let start = -ann.share_before() * width;
        if clip(along(start), along(start + width), pad_box).is_some() {
            score += 120.0;
        }
    }

    // 3. Polylines (exact Liang-Barsky segment-box intersection)
    for (pts, weight) in &obstacles.polylines {
        let mut s = 0.0;
        let mut prev: Option<(f64, f64)> = None;
        for &(px, py) in pts {
            if !px.is_finite() || !py.is_finite() {
                prev = None;
                continue;
            }
            if in_box(px, py) {
                s += 22.0;
            }
            if let Some((c0, c1)) = prev.and_then(|p| clip(p, (px, py), pad_box)) {
                s += 30.0 + 0.5 * (c1.0 - c0.0).hypot(c1.1 - c0.1);
            }
            prev = Some((px, py));
        }
        score += s * weight;
    }

    // 4. Standalone points (markers, working points)
    for &(px, py, weight) in &obstacles.points {
        if in_box(px, py) {
            score += 28.0 * weight;
        }
    }

    // 5. Occupied rectangles (bars, filled bins, bands, systematic boxes)
    for &(x0, y0, x1, y1, weight) in &obstacles.rects {
        let ov = rect_overlap_area(pad_box, (x0, y0, x1, y1));
        if ov > 0.0 {
            score += (6.0 + 140.0 * (ov / box_area)) * weight;
        }
    }

    score
}

/// Place and draw a legend box according to `requested` (`Auto`, corner, `TopCenter`, or `None`),
/// honouring `meta.legend_entries`, `meta.legend_size`, `meta.legend_alpha`, `meta.legend_bg`,
/// and `meta.theme.legend_frame`. Returns `Some((chosen_pos, placed_rect))` when drawn.
#[allow(clippy::too_many_arguments)]
pub fn place_legend_with_scorer<F>(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    meta: &Meta,
    header_bot: f64,
    requested: LegendPos,
    default_items: &[RichLegendItem],
    default_text_size: f64,
    inset: f64,
    obstacles: &LegendObstacles,
    extra_score: F,
) -> Option<(LegendPos, (f64, f64, f64, f64))>
where
    F: Fn((f64, f64, f64, f64)) -> f64,
{
    let items = meta.legend_entries.as_deref().unwrap_or(default_items);
    let text_size = meta.legend_size.unwrap_or(default_text_size);
    let legend = plot_legend(items, pad, text_size, LegendBoxStyle::from_meta(meta));
    let (placed, rect) = place_unified_legend_with_scorer(
        c,
        pad,
        pad_rect,
        f,
        meta,
        header_bot,
        requested.into(),
        &legend,
        inset,
        obstacles,
        extra_score,
    )?;
    let pos = LegendPos::PLACES
        .into_iter()
        .find(|&pos| LegendPlacement::from(pos) == placed)?;
    Some((pos, rect))
}

/// Convenience wrapper around [`place_legend_with_scorer`] without an extra 2D cell scorer.
#[allow(clippy::too_many_arguments)]
pub fn place_legend(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    meta: &Meta,
    header_bot: f64,
    requested: LegendPos,
    default_items: &[RichLegendItem],
    default_text_size: f64,
    inset: f64,
    obstacles: &LegendObstacles,
) -> Option<(LegendPos, (f64, f64, f64, f64))> {
    place_legend_with_scorer(
        c,
        pad,
        pad_rect,
        f,
        meta,
        header_bot,
        requested,
        default_items,
        default_text_size,
        inset,
        obstacles,
        |_| 0.0,
    )
}

/// Place and draw a [`UnifiedLegend`] according to `requested` (`Auto`, corner, `TopCenter`,
/// `BottomCenter`, `Anchor(fx, fy)`, `OutsideRight`, or `None`), scoring `Auto` candidates against
/// measured inside-frame headers, rotated annotations, [`LegendObstacles`], and `extra_score`.
///
/// Returns `Some((chosen_placement, placed_rect))` when drawn.
#[allow(clippy::too_many_arguments)]
pub fn place_unified_legend_with_scorer<F>(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    meta: &Meta,
    header_bot: f64,
    requested: LegendPlacement,
    legend: &UnifiedLegend,
    inset: f64,
    obstacles: &LegendObstacles,
    extra_score: F,
) -> Option<(LegendPlacement, (f64, f64, f64, f64))>
where
    F: Fn((f64, f64, f64, f64)) -> f64,
{
    if requested == LegendPlacement::None {
        return None;
    }
    let (w, h) = legend.measure(*pad);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let header_box = compute_header_box_measured(f, pad, meta, header_bot, 0.042);
    let top = f.top + 16.0;
    let below_header = if header_box.is_some() {
        header_bot + 6.0
    } else {
        top
    };
    let (top_left, top_right) = if meta.theme.label_loc.is_inside_right() {
        (top, below_header)
    } else {
        (below_header, top)
    };
    let (left, right) = (f.x0 + inset, f.x1 - inset - w);
    let center = 0.5 * (f.x0 + f.x1) - 0.5 * w;
    let bottom = (f.bottom - inset - h).max(top);
    let rect_for = |placement: LegendPlacement| {
        let (x, y) = match placement {
            LegendPlacement::TopRight | LegendPlacement::Auto | LegendPlacement::None => {
                (right, top_right)
            }
            LegendPlacement::TopLeft => (left, top_left),
            LegendPlacement::BottomRight => (right, bottom),
            LegendPlacement::BottomLeft => (left, bottom),
            LegendPlacement::TopCenter => (center, top),
            LegendPlacement::BottomCenter => (center, bottom),
            LegendPlacement::Anchor(fx, fy) => (
                f.x0 + fx * (f.x1 - f.x0),
                f.bottom - fy * (f.bottom - f.top),
            ),
            LegendPlacement::OutsideRight => (f.x1 + inset.max(14.0), f.top),
        };
        (x, y, x + w, y + h)
    };

    let chosen = if requested == LegendPlacement::Auto {
        let mut candidates = obstacles.prefer.clone();
        candidates.retain(|pos| !matches!(pos, LegendPos::Auto | LegendPos::None));
        if candidates.is_empty() {
            candidates.extend(CORNERS);
        }
        // a later candidate has to be better, not just as good
        let mut best = (LegendPlacement::from(candidates[0]), f64::INFINITY);
        for placement in candidates.into_iter().map(LegendPlacement::from) {
            let rect = rect_for(placement);
            let score = score_legend_rect(rect, f, pad_rect, pad, meta, header_box, obstacles)
                + extra_score(rect);
            if score < best.1 - 1e-6 {
                best = (placement, score);
            }
        }
        best.0
    } else {
        requested
    };

    let rect = rect_for(chosen);
    legend.draw_at(c, *pad, rect.0, rect.1);
    Some((chosen, rect))
}

/// Convenience wrapper around [`place_unified_legend_with_scorer`] without an extra custom scorer.
#[allow(clippy::too_many_arguments)]
pub fn place_unified_legend(
    c: &mut Canvas,
    pad: &Pad,
    pad_rect: &PadRect,
    f: &Frame,
    meta: &Meta,
    header_bot: f64,
    requested: LegendPlacement,
    legend: &UnifiedLegend,
    inset: f64,
    obstacles: &LegendObstacles,
) -> Option<(LegendPlacement, (f64, f64, f64, f64))> {
    place_unified_legend_with_scorer(
        c,
        pad,
        pad_rect,
        f,
        meta,
        header_bot,
        requested,
        legend,
        inset,
        obstacles,
        |_| 0.0,
    )
}

/// Extract a numeric array from JSON field `key`.
pub fn json_f64_vec(v: &Value, key: &str) -> Result<Vec<f64>, String> {
    let arr = v
        .array_at(key)
        .ok_or_else(|| format!("missing numeric array \"{key}\""))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_f64()
                .ok_or_else(|| format!("\"{key}\"[{i}] is not a number"))
        })
        .collect()
}

/// Extract an optional numeric array from JSON field `key`.
pub fn json_opt_f64_vec(v: &Value, key: &str) -> Result<Option<Vec<f64>>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => json_f64_vec(v, key).map(Some),
    }
}

/// The decimals under "precision", 2 if not given. No double has more than 1074.
pub(crate) fn precision(v: &Value) -> usize {
    let given = v.get("precision").and_then(Value::as_u64);
    given.map_or(2, |n| n.min(1074) as usize)
}

/// The smallest and largest of the finite `values`, if there are any.
pub(crate) fn extremes(values: impl IntoIterator<Item = f64>) -> Option<(f64, f64)> {
    values
        .into_iter()
        .filter(|v| v.is_finite())
        .fold(None, |range, v| match range {
            None => Some((v, v)),
            Some((lo, hi)) => Some((v.min(lo), v.max(hi))),
        })
}

/// The indices of `x` in rising order of x.
pub(crate) fn rising_order(x: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    order
}

/// The colour of an `#RRGGBB` constant.
pub(crate) fn hex(code: &str) -> Color {
    Color::hex(code).expect("a colour constant")
}

/// Exact Clopper-Pearson binomial confidence interval (68.27% CL, one-sigma) for `k` passed out of `n`.
/// Uses [`crate::stats::beta_incomplete`] via bisection.
pub fn clopper_pearson(k: f64, n: f64) -> (f64, f64, f64) {
    if n <= 0.0 || !n.is_finite() || k < 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let k = k.clamp(0.0, n);
    let eff = k / n;
    // 1-sigma two-sided alpha = 1 - erf(1/sqrt(2)) ≈ 0.31731050786291415 -> alpha/2 ≈ 0.15865525393145707
    let alpha_half = 0.158_655_253_931_457_07;
    let invert_beta = |a: f64, b: f64, target: f64| -> f64 {
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        for _ in 0..64 {
            let mid = 0.5 * (lo + hi);
            if crate::stats::beta_incomplete(mid, a, b) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };
    let lower = if k <= 0.0 {
        0.0
    } else {
        invert_beta(k, n - k + 1.0, alpha_half)
    };
    let upper = if k >= n {
        1.0
    } else {
        invert_beta(k + 1.0, n - k, 1.0 - alpha_half)
    };
    (eff, (eff - lower).max(0.0), (upper - eff).max(0.0))
}

/// All standard plot names supported by `hep-fig schema`.
pub const SCHEMA_NAMES: &[&str] = &[
    "stack",
    "significance",
    "points",
    "cutflow2d",
    "tables",
    "impacts",
    "limits",
    "zscore",
    "yields-report",
    "brazil",
    "nll",
    "matrix",
    "overlay",
    "forest",
    "gof",
    "eff",
    "roc",
    "massfit",
    "spectrum",
    "hist",
    "hist2d",
    "figure",
    "dist1d",
    "plane2d",
    "curve1d",
    "table2d",
    "summary1d",
];

/// Machine-readable JSON schema & minimal example for `hep-fig schema <plot>`, designed for scripts and LLMs.
pub fn schema(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "brazil" => Some(brazil::SCHEMA),
        "nll" => Some(nll::SCHEMA),
        "matrix" => Some(matrix::SCHEMA),
        "overlay" => Some(overlay::SCHEMA),
        "forest" => Some(forest::SCHEMA),
        "gof" => Some(gof::SCHEMA),
        "eff" => Some(eff::SCHEMA),
        "roc" => Some(roc::SCHEMA),
        "massfit" => Some(massfit::SCHEMA),
        "spectrum" => Some(spectrum::SCHEMA),
        "hist" | "hist1d" => Some(hist::SCHEMA),
        "hist2d" => Some(hist2d::SCHEMA),
        "figure" => Some(crate::scene::SCHEMA),
        "dist1d" | "plane2d" | "curve1d" | "table2d" | "summary1d" => {
            crate::scene::archetypes::schema(name)
        }
        "stack" => Some(
            r##"{
  "command": "hep-fig stack <diagnostics.json|fitDiagnostics.Test.root> [--groups FILE] [--labels FILE] [--processes FILE] [--fit prefit,fit_b] [--signal PAT] [--out PATH]",
  "labels_json_example": {
    "figures": [{
      "name": "dilepton_regions",
      "heading": "2#it{l} Analysis, 138 fb^{-1} (13 TeV)",
      "channels": ["bin_a", "bin_b"],
      "ticks": ["e^{+}e^{-}", "#mu^{+}#mu^{-}"],
      "tiers": [{"caption": "p_{T}", "brackets": [[1, 2, "[50, 100]"]]}]
    }]
  }
}"##,
        ),
        "significance" => Some(
            r#"{
  "command": "hep-fig significance <significance.json|Significance_datacards.txt|SIGNIFICANCE.md> [--processes FILE] [--out PATH]",
  "input_json_example": {
    "sig_m200": {"significance": 4.28, "q0": 18.32, "best_r": 1.0},
    "sig_m300": {"significance": 3.45, "q0": 11.90, "best_r": 1.0}
  }
}"#,
        ),
        "points" => Some(
            r#"{
  "command": "hep-fig points <spec.json> --out <file>",
  "input_json_example": {
    "title": "Expected significance, 138 fb^{-1} (13 TeV)",
    "series": [
      ["Channel A", {"sig_m200": 2.85, "sig_m300": 2.30}],
      ["Combined",  {"sig_m200": 4.28, "sig_m300": 3.45}]
    ],
    "signals": ["sig_m200", "sig_m300"],
    "labels": {"sig_m200": "m_{X} = 200 GeV"}
  }
}"#,
        ),
        "cutflow2d" => Some(
            r#"{
  "command": "hep-fig cutflow2d <yields.json> --groups <groups.toml> --lumi 138 [--mode yield,raw,effective,SoB,SoverSqrtB,Zbi] [--signal PAT] [--sum-row SPEC] [--out PATH]",
  "yields_json_example": {
    "SR_bin1": {
      "ttbar": {"nominal": [4820, 185.0, 9.4]},
      "sig_m300": {"nominal": [980, 24.5, 1.4]}
    }
  }
}"#,
        ),
        "tables" => Some(
            r#"{
  "command": "hep-fig tables <yields.json> --tables <groups.toml> --lumi 138 [--labels labels.json] [--sum-row SPEC] [--mode yield,raw] [--out PATH]",
  "labels_json_example": {
    "process_labels": {"ttbar": "t#bar{t}"},
    "bin_labels": {"SR_bin1": "p_{T} [50, 100]"},
    "group_titles": {"SignalRegion": "Signal Region Yield Summary"},
    "sum_rows": [{"name": "Prompt Bkg", "include": ["ttbar", "DY"], "after": "DY"}]
  }
}"#,
        ),
        "impacts" => Some(
            r#"{
  "command": "hep-fig impacts <impacts.json> [--style combine|custom] [--translate FILE] [--datacard FILE] [--pulls] [--out PATH]",
  "input_json_example": {
    "POIs": [{"name": "r", "fit": [0.88, 1.04, 1.22]}],
    "method": "default",
    "params": [{"name": "JES", "type": "Gaussian", "prefit": [-1, 0, 1], "fit": [-0.52, 0.24, 0.96], "r": [0.95, 1.04, 1.14], "impact_r": 0.10}]
  }
}"#,
        ),
        "limits" => Some(
            r#"{
  "command": "hep-fig limits <limits.json> [--xsec xsec.csv] [--palette viridis|ylgnbu_r|...] [--n-levels 20] [--rasterize auto|true|false] [--x-title TEXT] [--y-title TEXT] [--dm-title TEXT] [--z-title TEXT] [--lumi-label TEXT] [--out DIR]",
  "input_json_example": {
    "sig_200_180": {"exp-1": 0.42, "exp0": 0.58, "exp+1": 0.81, "obs": 0.55},
    "sig_400_260": {"exp-1": 0.56, "exp0": 0.78, "exp+1": 1.09, "obs": 0.73}
  }
}"#,
        ),
        "zscore" => Some(
            r#"{
  "command": "hep-fig zscore <Analysis.root> [--hist histz] [--list] [--out PATH]",
  "input": "Any ROOT file containing top-level TH1F, TH1D, or TH1I histograms"
}"#,
        ),
        "yields-report" => Some(crate::yields_report::contract::SCHEMA),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clopper_pearson_exact_values() {
        // k = 0, n = 10: upper = 1 - (alpha/2)^(1/10) ≈ 0.168124
        let (e0, lo0, hi0) = clopper_pearson(0.0, 10.0);
        assert_eq!(e0, 0.0);
        assert_eq!(lo0, 0.0);
        let alpha_half = 0.158_655_253_931_457_07f64;
        assert!(
            (hi0 - (1.0 - alpha_half.powf(0.1))).abs() < 1e-6,
            "hi0={hi0}"
        );

        // k = 10, n = 10: lower = (alpha/2)^(1/10)
        let (e1, lo1, hi1) = clopper_pearson(10.0, 10.0);
        assert_eq!(e1, 1.0);
        assert_eq!(hi1, 0.0);
        assert!(
            ((1.0 - lo1) - alpha_half.powf(0.1)).abs() < 1e-6,
            "lo1={lo1}"
        );

        // k = 5, n = 10: symmetric around 0.5
        let (e5, lo5, hi5) = clopper_pearson(5.0, 10.0);
        assert!((e5 - 0.5).abs() < 1e-12);
        assert!((lo5 - hi5).abs() < 1e-6);
        assert!(lo5 > 0.15 && lo5 < 0.20, "lo5={lo5}");
    }

    #[test]
    fn every_schema_name_resolves() {
        for &name in SCHEMA_NAMES {
            let s = schema(name).unwrap_or_else(|| panic!("missing schema for {name}"));
            assert!(!s.trim().is_empty(), "empty schema for {name}");
        }
        assert_eq!(schema("hist1d"), schema("hist"));
        assert!(schema("nonexistent").is_none());
    }

    #[test]
    fn colors_line_styles_and_markers_parse_cleanly() {
        assert_eq!(resolve_color("#f0a", None), Color::hex("#ff00aa"));
        assert_eq!(resolve_color("crimson", None), Color::hex("#BD1F01"));
        assert_eq!(resolve_color("kBlue", None), Color::hex("#1F77B4"));
        let atlas = Theme::for_experiment(Experiment::Atlas, None, None, None, None);
        assert_eq!(resolve_color("C0", Some(atlas)), Some(atlas.color(0)));

        assert_eq!(
            LineStyle::parse(Some("--"), LineStyle::Solid),
            LineStyle::Dashed
        );
        assert_eq!(
            LineStyle::parse(Some("-."), LineStyle::Solid),
            LineStyle::DashDot
        );
        assert_eq!(
            LineStyle::parse(Some("longdash"), LineStyle::Solid),
            LineStyle::LongDash
        );
        assert_eq!(
            LineStyle::parse(Some("none"), LineStyle::Solid),
            LineStyle::None
        );

        assert_eq!(parse_marker(Some(&serde_json::json!("o")), None), Some(20));
        assert_eq!(
            parse_marker(Some(&serde_json::json!("open_square")), None),
            Some(25)
        );
        assert_eq!(
            parse_marker(Some(&serde_json::json!("none")), Some(20)),
            None
        );
        assert_eq!(parse_marker(Some(&serde_json::json!(29)), None), Some(29));
    }

    #[test]
    fn draw_axes_renders_linear_x_and_y_exponents() {
        for exp in [Experiment::Cms, Experiment::Atlas] {
            let mut c = Canvas::new(W, H, PT);
            let pad_rect = PadRect::canvas(W, H);
            let pad = pad_rect.text();
            let f = pad_rect.frame(0.14, 0.045, 0.135, 0.085, 0.0, 3.0e5, 0.0, 2.5e5);
            let theme = Theme::for_experiment(exp, None, None, None, None);
            draw_axes_with_grid(
                &mut c,
                &pad,
                &pad_rect,
                &f,
                "x [GeV]",
                "Events",
                true,
                theme,
                GridConfig::from_theme(theme),
            );
            let svg = c.svg();
            // Both X and Y axes have exponent = 3 (×10^3)
            assert_eq!(
                svg.matches(">×<").count(),
                2,
                "{exp:?}: expected both x & y exponents in {svg}"
            );
            assert_eq!(
                svg.matches(">10<").count(),
                2,
                "{exp:?}: expected two '10' bases in {svg}"
            );
            assert!(
                svg.matches(">3<").count() >= 2,
                "{exp:?}: expected exponent '3' in {svg}"
            );
        }
    }

    #[test]
    fn compute_header_box_measures_actual_text_width() {
        let pad_rect = PadRect::canvas(W, H);
        let pad = pad_rect.text();
        let f = pad_rect.frame(0.14, 0.045, 0.135, 0.085, 0.0, 100.0, 0.0, 100.0);

        // Short ATLAS stamp should be much narrower than legacy hardcoded 280 px
        let meta_short = Meta::from_json(
            &serde_json::json!({"experiment": "atlas", "status": ""}),
            "x",
            "y",
            false,
        );
        let hb_short =
            compute_header_box_measured(&f, &pad, &meta_short, f.top + 55.0, 0.042).unwrap();
        let w_short = hb_short.2 - hb_short.0;
        assert!(
            w_short < 180.0,
            "short ATLAS stamp should measure compactly, got {w_short}px"
        );

        // Long SUSY extra_line should expand past legacy hardcoded 280 px
        let meta_long = Meta::from_json(
            &serde_json::json!({
                "experiment": "atlas",
                "status": "Preliminary",
                "lumi_label": "#sqrt{s} = 13 TeV, 139 fb^{-1}",
                "extra_lines": ["pp #rightarrow #tilde{#chi}^{#pm}_{1}#tilde{#chi}^{0}_{2}, #tilde{#chi}^{#pm}_{1} #rightarrow W*#tilde{#chi}^{0}_{1} (compressed)"]
            }),
            "x",
            "y",
            false,
        );
        let hb_long =
            compute_header_box_measured(&f, &pad, &meta_long, f.top + 115.0, 0.042).unwrap();
        let w_long = hb_long.2 - hb_long.0;
        assert!(
            w_long > 310.0,
            "long SUSY subtitle should measure >310px, got {w_long}px"
        );

        // AboveLeft with no extra_lines has no inside-frame header box
        let meta_above = Meta::from_json(
            &serde_json::json!({"experiment": "cms", "status": "Preliminary", "lumi_label": "138 fb^{-1}"}),
            "x",
            "y",
            false,
        );
        assert!(compute_header_box(&f, &meta_above, f.top + 24.0).is_none());
    }

    #[test]
    fn place_unified_legend_auto_anchor_and_outside_right() {
        let pad_rect = PadRect::canvas(W, H);
        let pad = pad_rect.text();
        let f = pad_rect.frame(0.14, 0.25, 0.135, 0.085, 0.0, 100.0, 0.0, 100.0);
        let meta = Meta::from_json(&serde_json::json!({"experiment": "cms"}), "x", "y", false);
        let leg = UnifiedLegend::new(vec![
            UnifiedLegendEntry::data("Data"),
            UnifiedLegendEntry::line_entry("Model", Color::RED, 2.0, LineStyle::Solid),
        ]);

        // Auto avoids heavy obstacle in top-right corner
        let mut obs = LegendObstacles::default();
        obs.push_rect(f.x1 - 220.0, f.top, f.x1, f.top + 160.0, 10.0);
        let mut c = Canvas::new(W, H, PT);
        let (chosen, rect) = place_unified_legend(
            &mut c,
            &pad,
            &pad_rect,
            &f,
            &meta,
            f.top + 24.0,
            LegendPlacement::Auto,
            &leg,
            16.0,
            &obs,
        )
        .unwrap();
        assert_ne!(
            chosen,
            LegendPlacement::TopRight,
            "Auto should dodge obstacle in TopRight"
        );
        assert!(rect.2 > rect.0 && rect.3 > rect.1);

        // Anchor(0.5, 0.75) places top-left at exact axes fraction
        let mut c_anc = Canvas::new(W, H, PT);
        let (p_anc, r_anc) = place_unified_legend(
            &mut c_anc,
            &pad,
            &pad_rect,
            &f,
            &meta,
            f.top + 24.0,
            LegendPlacement::Anchor(0.5, 0.75),
            &leg,
            16.0,
            &LegendObstacles::default(),
        )
        .unwrap();
        assert_eq!(p_anc, LegendPlacement::Anchor(0.5, 0.75));
        assert!((r_anc.0 - (f.x0 + 0.5 * (f.x1 - f.x0))).abs() < 1e-6);
        assert!((r_anc.1 - (f.bottom - 0.75 * (f.bottom - f.top))).abs() < 1e-6);

        // OutsideRight places legend cleanly outside f.x1
        let mut c_out = Canvas::new(W, H, PT);
        let (p_out, r_out) = place_unified_legend(
            &mut c_out,
            &pad,
            &pad_rect,
            &f,
            &meta,
            f.top + 24.0,
            LegendPlacement::OutsideRight,
            &leg,
            16.0,
            &LegendObstacles::default(),
        )
        .unwrap();
        assert_eq!(p_out, LegendPlacement::OutsideRight);
        assert!(r_out.0 >= f.x1 + 14.0 && (r_out.1 - f.top).abs() < 1e-6);

        // None draws nothing
        let mut c_none = Canvas::new(W, H, PT);
        assert!(place_unified_legend(
            &mut c_none,
            &pad,
            &pad_rect,
            &f,
            &meta,
            f.top + 24.0,
            LegendPlacement::None,
            &leg,
            16.0,
            &LegendObstacles::default(),
        )
        .is_none());
    }

    #[test]
    fn phase1_axes_legend_showcase_renders_png() {
        use crate::render::axis::{
            bracket_tiers_height, draw_bracket_tiers, AxisOptions, BracketTierSpec,
            CategoricalAxis, TickDir,
        };
        use crate::render::zaxis::{self, PaletteAxis};

        let (cw, ch) = (1180.0, 740.0);
        let pt = 566.929_133_858_267_7 / cw;
        let mut c = Canvas::new(cw, ch, pt);
        let pad_rect = PadRect::canvas(cw, ch);
        let pad = pad_rect.text();

        // Main panel frame
        let (x0, x1, top, bottom) = (155.0, 795.0, 105.0, 485.0);
        let f = Frame {
            x0,
            x1,
            top,
            bottom,
            xmin: 0.0,
            xmax: 8.0,
            ymin: 0.0,
            ymax: 500.0,
            logx: false,
            logy: false,
        };
        let black = Stroke::solid(Color::BLACK, 1.15 * c.line_unit());
        let grid = dotted_grid(&c);

        // Background bars for the 8 categorical bins
        let heights = [410.0, 290.0, 230.0, 165.0, 320.0, 240.0, 185.0, 130.0];
        let bin_w = (x1 - x0) / heights.len() as f64;
        let bar_col = Color::hex("#3F90DA").unwrap();
        for (i, &val) in heights.iter().enumerate() {
            let bx0 = x0 + i as f64 * bin_w + 4.0;
            let bx1 = x0 + (i + 1) as f64 * bin_w - 4.0;
            let by = f.py(val);
            c.root_box(bx0, by, bx1, bottom, bar_col, 0.35);
            c.rect(
                bx0,
                by,
                bx1 - bx0,
                bottom - by,
                None,
                Some(&Stroke::solid(bar_col, 1.2 * c.line_unit())),
            );
        }

        // Left Y-axis (standard inward ticks)
        let ydiv = axis::linear(0.0, 500.0, 505);
        let left_y = VerticalAxis {
            x: x0,
            bottom,
            top,
            canvas: (cw, ch),
            side: Side::Left,
            divisions: &ydiv,
            log: false,
            tick_size: 0.024,
            label_size: 0.032,
            label_offset: 0.008,
            font: 42,
            grid_to: None,
        };
        left_y.draw(&mut c, &pad, &black, &grid);
        left_y.draw_title(&mut c, &pad, "Events / bin", 0.036, 1.45, None);

        // Secondary Top X-axis with outward ticks and top labels
        let top_xdiv = axis::linear(0.0, 1000.0, 505);
        HorizontalAxis {
            y: top,
            left: x0,
            right: x1,
            pad_w: cw,
            pad_h: ch,
            divisions: &top_xdiv,
            tick_size: 0.022,
            down: true,
            labels: true,
            label_size: 0.030,
            label_offset: 0.008,
            font: 42,
            grid_to: None,
        }
        .draw_top_labels_with_options(
            &mut c,
            &pad,
            &black,
            &grid,
            AxisOptions::new().tick_dir(TickDir::Out),
        );
        Latex::new(
            "H_{T} [GeV] (secondary top axis)",
            pix(0.5 * (x0 + x1)),
            pix(top - 48.0),
            0.032,
            42,
            22,
        )
        .draw(&mut c, &pad);

        // Secondary colored Right Y-axis (straddling ticks + crimson spine/labels/title)
        let crimson = Color::hex("#BD1F01").unwrap();
        let right_ydiv = axis::linear(0.0, 100.0, 505);
        let right_y = VerticalAxis {
            x: x1,
            bottom,
            top,
            canvas: (cw, ch),
            side: Side::Right,
            divisions: &right_ydiv,
            log: false,
            tick_size: 0.022,
            label_size: 0.030,
            label_offset: 0.008,
            font: 42,
            grid_to: None,
        };
        let right_opts = AxisOptions::new().tick_dir(TickDir::Both).color(crimson);
        right_y.draw_with_options(&mut c, &pad, &black, &grid, right_opts);
        right_y.draw_title_with_options(
            &mut c,
            &pad,
            "Acceptance #times Eff. [%]",
            0.034,
            1.35,
            right_opts,
        );

        // Rotated categorical X-axis (-45 deg) + 2 bracket tiers underneath
        let cat_labels: Vec<String> = vec![
            "SR_{0b}^{low}".into(),
            "SR_{0b}^{high}".into(),
            "SR_{1b}^{low}".into(),
            "SR_{1b}^{high}".into(),
            "CR_{t#bar{t}}".into(),
            "CR_{W+jets}".into(),
            "VR_{Z+jets}".into(),
            "VR_{QCD}".into(),
        ];
        let cat = CategoricalAxis::new(x0, x1, bottom, cat_labels)
            .angle(-45.0)
            .label_size(0.030)
            .tick_len(9.0)
            .show_bin_edges(true)
            .show_bin_centers(true);
        cat.draw(&mut c, pad);
        let bracket_y = bottom + cat.needed_bottom_margin(pad);
        let tiers = vec![
            BracketTierSpec::new(
                "p_{T}^{miss} [GeV]",
                vec![
                    (1, 2, "[250, 400]".into()),
                    (3, 4, "[400, 600]".into()),
                    (5, 6, "Control".into()),
                    (7, 8, "Validation".into()),
                ],
            ),
            BracketTierSpec::new(
                "Region Category",
                vec![
                    (1, 4, "Signal Regions (SR)".into()),
                    (5, 8, "Background CR / VR".into()),
                ],
            ),
        ];
        let end_y = draw_bracket_tiers(&mut c, x0, x1, 8, &tiers, bracket_y, 0.028, pad);
        assert!(
            end_y < ch - 8.0,
            "brackets should stay cleanly inside canvas height (end_y={end_y}, ch={ch})"
        );
        assert!((end_y - (bracket_y + bracket_tiers_height(&tiers, 0.028, pad))).abs() < 1e-9);

        // 2-column UnifiedLegend with title, section header, Data error-bar, composite ±1σ, hatch, and marker+edge
        let leg = UnifiedLegend::new(vec![
            UnifiedLegendEntry::header("Line & Band Conventions"),
            UnifiedLegendEntry::data("Data (139 fb^{-1})"),
            UnifiedLegendEntry::new("Expected #pm 1#sigma")
                .with_fill(Color::hex("#85D1FB").unwrap(), 0.45)
                .with_band_lines(Color::hex("#0072B2").unwrap(), 1.5, LineStyle::Dotted)
                .with_line(Color::hex("#0072B2").unwrap(), 2.2, LineStyle::Dashed),
            UnifiedLegendEntry::new("Total bkg. unc.")
                .with_fill(Color(0.86, 0.86, 0.86), 0.40)
                .with_hatch("///", Color(0.25, 0.25, 0.25), 0.90),
            UnifiedLegendEntry::new("LEP excluded")
                .with_fill(Color::hex("#FDE0DD").unwrap(), 0.45)
                .with_hatch("xx", crimson, 0.85),
            UnifiedLegendEntry::new("Signal m(#tilde{#chi}) = 250 GeV")
                .with_line(crimson, 2.2, LineStyle::LongDash)
                .with_marker(21, 0.95, Color::hex("#FFA90E").unwrap())
                .with_marker_edge(Color::BLACK),
            UnifiedLegendEntry::fill_entry("SM t#bar{t} + V", bar_col, 0.35),
        ])
        .title("Phase 1 Unified Legend (2-col)")
        .ncol(2)
        .font_size(0.026)
        .bg_alpha(0.94);

        let meta = Meta::from_json(&serde_json::json!({"experiment": "cms"}), "x", "y", false);
        let placed = place_unified_legend(
            &mut c,
            &pad,
            &pad_rect,
            &f,
            &meta,
            top + 20.0,
            LegendPlacement::TopRight,
            &leg,
            14.0,
            &LegendObstacles::default(),
        );
        assert!(placed.is_some());

        // Reversed discrete log colorbar on the far right (0.5 bright yellow at TOP -> 10 dark purple at BOTTOM)
        let viridis_r: Vec<Color> = zaxis::viridis().into_iter().rev().collect();
        PaletteAxis {
            x1: 995.0,
            x2: 1030.0,
            bottom,
            top,
            canvas: (cw, ch),
            colors: &viridis_r,
            ndivz: 10,
            hmin: 0.5,
            hmax: 10.0,
            log: true,
            label_size: 0.030,
            label_offset: 0.008,
            font: 42,
            tick_size: 0.022,
            title: "#sigma_{obs} / #sigma_{SUSY} (reversed)",
            title_size: 0.034,
            title_offset: 1.45,
        }
        .draw_reversed(&mut c, &pad);

        let png = c.to_png(150.0).expect("render showcase PNG");
        assert!(
            png.len() > 2000,
            "unexpectedly small PNG ({} bytes)",
            png.len()
        );
        if let Ok(out_path) = std::env::var("HEP_FIG_VERIFY_PNG") {
            let p = std::path::Path::new(&out_path);
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir).unwrap();
            }
            std::fs::write(p, &png).unwrap();
        }
    }

    #[test]
    fn extremes_skip_what_is_not_finite() {
        let values = [f64::NAN, 2.0, f64::INFINITY, -1.0, f64::NEG_INFINITY];
        assert_eq!(extremes(values), Some((-1.0, 2.0)));
        assert_eq!(extremes([f64::NAN]), None);
        assert_eq!(extremes([]), None);
    }

    #[test]
    fn decimals_stop_where_a_double_does() {
        let precision_of = |v: Value| precision(&serde_json::json!({ "precision": v }));
        assert_eq!(precision_of(3.into()), 3);
        assert_eq!(precision_of(u64::MAX.into()), 1074);
        assert_eq!(precision_of((-1).into()), 2);
        assert_eq!(precision_of("3".into()), 2);
    }
}
