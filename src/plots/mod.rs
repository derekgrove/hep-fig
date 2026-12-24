//! Standardized, analysis-agnostic HEP publication figures built on [`crate::render`].
//!
//! Each figure type has a self-contained JSON specification (`parse` / `load`) and pure drawing
//! function returning a [`Canvas`], making every plot equally easy to invoke from the CLI, Rust
//! library code, future Python bindings, or LLM-generated JSON specs (see [`schema`]).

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
pub mod spectrum;
pub mod theme;

use serde_json::Value;

use crate::render::axis::{self, pixel as pix, Divisions, HorizontalAxis, Side, VerticalAxis};
use crate::render::marker;
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

pub use crate::render::legend::{LegendPlacement, UnifiedLegend, UnifiedLegendEntry};
pub use cmap::{NamedPalette, RasterMode};
pub use theme::{Experiment, LabelLoc, Theme, TitleAlign};

/// Standard single-pad canvas size (pixels) and points-per-pixel (20 cm wide PDF page).
pub const W: f64 = 900.0;
pub const H: f64 = 700.0;
pub const PT: f64 = 566.929_133_858_267_7 / W;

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
        let base_grid = v.get("grid").and_then(Value::as_bool);
        let gx = v.get("grid_x").and_then(Value::as_bool);
        let gy = v.get("grid_y").and_then(Value::as_bool);
        let minor = v
            .get("minor_grid")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let explicit = base_grid.is_some() || gx.is_some() || gy.is_some() || minor;
        let def = base_grid.unwrap_or(theme.grid);
        let x = gx.unwrap_or(def);
        let y = gy.unwrap_or(def);
        let style = LineStyle::parse(
            v.get("grid_style").and_then(Value::as_str),
            LineStyle::Dotted,
        );
        let color = v
            .get("grid_color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)));
        let width = v
            .get("grid_width")
            .and_then(Value::as_f64)
            .unwrap_or(0.9)
            .clamp(0.2, 6.0);
        let alpha = v
            .get("grid_alpha")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        Self {
            x,
            y,
            minor,
            explicit,
            style,
            color,
            width,
            alpha,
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
    fn parse_one(item: &Value, axis_key: &str, theme: Theme) -> Option<Self> {
        if let Some(pos) = item.as_f64().filter(|x| x.is_finite()) {
            return Some(Self {
                pos,
                label: String::new(),
                color: Color(0.25, 0.25, 0.25),
                style: LineStyle::Dashed,
                width: 1.6,
                label_right: None,
            });
        }
        let pos = item
            .get(axis_key)
            .or_else(|| item.get("pos"))
            .or_else(|| item.get("value"))
            .and_then(Value::as_f64)
            .filter(|x| x.is_finite())?;
        let label = item
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let color = item
            .get("color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .unwrap_or(Color(0.25, 0.25, 0.25));
        let style = LineStyle::parse(
            item.get("style")
                .or_else(|| item.get("line_style"))
                .and_then(Value::as_str),
            LineStyle::Dashed,
        );
        let width = item
            .get("width")
            .or_else(|| item.get("line_width"))
            .and_then(Value::as_f64)
            .unwrap_or(1.6)
            .clamp(0.4, 8.0);
        let label_right = item.get("label_pos").and_then(Value::as_str).and_then(|s| {
            match s.trim().to_ascii_lowercase().as_str() {
                "right" => Some(true),
                "left" => Some(false),
                _ => None,
            }
        });
        Some(Self {
            pos,
            label,
            color,
            style,
            width,
            label_right,
        })
    }

    pub fn parse_list(
        v: &Value,
        key: &str,
        axis_key: &str,
        theme: Theme,
    ) -> Result<Vec<Self>, String> {
        let Some(arr) = v.get(key).and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let rl = Self::parse_one(item, axis_key, theme)
                .ok_or_else(|| format!("{key}[{i}] missing numeric \"{axis_key}\""))?;
            out.push(rl);
        }
        Ok(out)
    }

    /// Lenient parser used by [`Meta::from_json`] so every plot supports `vlines` / `hlines`.
    pub fn parse_list_lenient(v: &Value, key: &str, axis_key: &str, theme: Theme) -> Vec<Self> {
        let Some(arr) = v.get(key).and_then(Value::as_array) else {
            return Vec::new();
        };
        arr.iter()
            .filter_map(|item| Self::parse_one(item, axis_key, theme))
            .collect()
    }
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
    pub fn parse(s: Option<&str>, default: Self) -> Self {
        match s
            .map(|v| v.trim().to_ascii_lowercase().replace(['_', ' '], "-"))
            .as_deref()
        {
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

impl Annotation {
    pub fn parse_list(v: &Value, theme: Theme) -> Vec<Self> {
        let Some(arr) = v.get("annotations").and_then(Value::as_array) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(text) = item.get("text").and_then(Value::as_str) else {
                continue;
            };
            let (Some(x), Some(y)) = (
                item.get("x").and_then(Value::as_f64),
                item.get("y").and_then(Value::as_f64),
            ) else {
                continue;
            };
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let coords = match item
                .get("coords")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("axes" | "frame" | "rel" | "relative") => AnnotationCoords::Axes,
                Some("ndc" | "canvas" | "figure") => AnnotationCoords::Ndc,
                _ => AnnotationCoords::Data,
            };
            let angle = item
                .get("angle")
                .and_then(Value::as_f64)
                .filter(|a| a.is_finite());
            let angle_data = item
                .get("angle_data")
                .and_then(Value::as_array)
                .and_then(|a| {
                    let (dx, dy) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
                    (dx.is_finite() && dy.is_finite() && (dx != 0.0 || dy != 0.0))
                        .then_some((dx, dy))
                })
                .or_else(|| {
                    item.get("slope")
                        .and_then(Value::as_f64)
                        .filter(|s| s.is_finite())
                        .map(|s| (1.0, s))
                });
            let color = item
                .get("color")
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .unwrap_or(Color::BLACK);
            let size = item
                .get("size")
                .and_then(Value::as_f64)
                .unwrap_or(0.032)
                .clamp(0.010, 0.12);
            let align = parse_align(item.get("align"), 22);
            let default_clip = coords == AnnotationCoords::Data;
            let clip = item
                .get("clip")
                .and_then(Value::as_bool)
                .unwrap_or(default_clip);
            let bg = item
                .get("bg_color")
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .map(|c| {
                    let a = item
                        .get("bg_alpha")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.82)
                        .clamp(0.0, 1.0);
                    (c, a)
                });
            out.push(Self {
                text: text.to_string(),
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
            });
        }
        out
    }

    /// Resolve anchor `(px, py)` in canvas pixels (`None` if non-positive on a log data axis).
    pub fn pixel_pos(&self, f: &Frame, pad_rect: &PadRect) -> Option<(f64, f64)> {
        match self.coords {
            AnnotationCoords::Data => {
                if (f.logx && self.x <= 0.0) || (f.logy && self.y <= 0.0) {
                    return None;
                }
                Some((f.px(f.ux(self.x)), f.py(f.uy(self.y))))
            }
            AnnotationCoords::Axes => Some((
                f.x0 + self.x * (f.x1 - f.x0),
                f.bottom - self.y * (f.bottom - f.top),
            )),
            AnnotationCoords::Ndc => Some((pad_rect.x(self.x), pad_rect.y(self.y))),
        }
    }

    /// Resolve the screen counter-clockwise angle in degrees (honouring `angle_data` / `slope`).
    pub fn resolved_angle(&self, f: &Frame) -> f64 {
        if let Some((dx, dy)) = self.angle_data {
            let (x0, y0) = match self.coords {
                AnnotationCoords::Data => (self.x, self.y),
                _ => (0.5 * (f.xmin + f.xmax), 0.5 * (f.ymin + f.ymax)),
            };
            // Compute local pixel tangent for `(dx, dy)` in data space (works on linear & log axes)
            let span_x = (f.xmax - f.xmin).abs().max(1e-9);
            let span_y = (f.ymax - f.ymin).abs().max(1e-9);
            let eps = 1e-3;
            let step_x = if f.logx {
                x0.abs().max(f.xmin.max(1e-9)) * eps
            } else {
                span_x * eps
            };
            let step_y = if f.logy {
                y0.abs().max(f.ymin.max(1e-9)) * eps
            } else {
                span_y * eps
            };
            let scale = (step_x / dx.abs().max(1e-12))
                .min(step_y / dy.abs().max(1e-12))
                .min(1.0);
            let (x1, y1) = (x0 + dx * scale, y0 + dy * scale);
            if (!f.logx || (x0 > 0.0 && x1 > 0.0)) && (!f.logy || (y0 > 0.0 && y1 > 0.0)) {
                let dpx = f.px(f.ux(x1)) - f.px(f.ux(x0));
                let dpy = f.py(f.uy(y1)) - f.py(f.uy(y0)); // y points down on canvas
                if dpx.hypot(dpy) > 1e-9 {
                    return (-dpy).atan2(dpx).to_degrees();
                }
            }
        }
        self.angle.unwrap_or(0.0)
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
        let h_align = self.align / 10;
        let v_align = self.align % 10;
        let x0 = match h_align {
            1 => px,
            3 => px - w,
            _ => px - 0.5 * w,
        };
        let y0 = match v_align {
            1 => py - h,
            3 => py,
            _ => py - 0.5 * h,
        };
        Some((x0, y0, x0 + w, y0 + h))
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
        let ang = ann.resolved_angle(f);
        if let Some((bg_col, bg_alpha)) = ann.bg {
            if ang.abs() < 1e-3 {
                if let Some((bx0, by0, bx1, by1)) = ann.bbox(f, pad_rect, pad, font) {
                    let pad_px = 5.0;
                    c.rect_alpha(
                        bx0 - pad_px,
                        by0 - pad_px,
                        (bx1 - bx0) + 2.0 * pad_px,
                        (by1 - by0) + 2.0 * pad_px,
                        Some((bg_col, bg_alpha)),
                        None,
                    );
                }
            }
        }
        let mut ltx =
            Latex::new(&ann.text, pix(px), pix(py), ann.size, font, ann.align).color(ann.color);
        if ang.abs() > 1e-6 {
            ltx = ltx.angle(ang);
        }
        ltx.draw(c, pad);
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
        let s = |k: &str, def: &str| v.get(k).and_then(Value::as_str).unwrap_or(def).to_string();
        let range = |k: &str| -> Option<(f64, f64)> {
            let a = v.get(k)?.as_array()?;
            let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
            (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
        };
        let scale_is_log = |k: &str| -> Option<bool> {
            match v.get(k)?.as_str()?.trim().to_ascii_lowercase().as_str() {
                "log" | "log10" | "logarithmic" => Some(true),
                "lin" | "linear" => Some(false),
                _ => None,
            }
        };
        let experiment = v
            .get("experiment")
            .and_then(Value::as_str)
            .and_then(Experiment::parse)
            .unwrap_or(Experiment::Cms);
        let label_loc = LabelLoc::from_json(v.get("label_loc"));
        let grid_bool = v.get("grid").and_then(Value::as_bool);
        let legend_frame = v.get("legend_frame").and_then(Value::as_bool);
        let title_align = v.get("title_align").and_then(Value::as_str).and_then(|t| {
            match t.trim().to_ascii_lowercase().as_str() {
                "center" | "centre" | "middle" => Some(TitleAlign::Center),
                "end" | "right" | "top" => Some(TitleAlign::End),
                _ => None,
            }
        });
        let theme =
            Theme::for_experiment(experiment, label_loc, grid_bool, legend_frame, title_align);
        let grid = GridConfig::from_json(v, theme);
        let default_status = if experiment == Experiment::None {
            ""
        } else {
            "Preliminary"
        };
        let status = v
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or(default_status);
        let explicit_label = v
            .get("exp_label")
            .and_then(Value::as_str)
            .or_else(|| v.get("cms_label").and_then(Value::as_str));
        let cms_label = match explicit_label {
            Some(lbl) => lbl.to_string(),
            None => experiment.format_stamp(status),
        };
        let extra_lines: Vec<String> = v
            .get("extra_lines")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let log_x = v
            .get("log_x")
            .and_then(Value::as_bool)
            .or_else(|| scale_is_log("x_scale"))
            .unwrap_or(false);
        let log_y = v
            .get("log_y")
            .and_then(Value::as_bool)
            .or_else(|| scale_is_log("y_scale"))
            .unwrap_or(default_log_y);
        let width = v
            .get("width")
            .and_then(Value::as_f64)
            .filter(|&x| x.is_finite() && (400.0..=2400.0).contains(&x));
        let height = v
            .get("height")
            .and_then(Value::as_f64)
            .filter(|&x| x.is_finite() && (320.0..=2000.0).contains(&x));
        let legend_alpha = v
            .get("legend_alpha")
            .and_then(Value::as_f64)
            .map(|a| a.clamp(0.0, 1.0));
        let legend_bg = v
            .get("legend_bg")
            .and_then(Value::as_str)
            .and_then(|c| resolve_color(c, Some(theme)));
        let legend_size = v
            .get("legend_size")
            .and_then(Value::as_f64)
            .map(|s| s.clamp(0.014, 0.070));
        let legend_entries = parse_explicit_legend_entries(v, theme);
        let clip_markers = v
            .get("clip_markers")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let vlines = RefLine::parse_list_lenient(v, "vlines", "x", theme);
        let hlines = RefLine::parse_list_lenient(v, "hlines", "y", theme);
        let annotations = Annotation::parse_list(v, theme);
        Meta {
            theme,
            grid,
            cms_label,
            lumi_label: s("lumi_label", ""),
            extra_lines,
            title: s("title", ""),
            x_title: s("x_title", default_x),
            y_title: s("y_title", default_y),
            log_x,
            log_y,
            x_range: range("x_range"),
            y_range: range("y_range"),
            width,
            height,
            legend_alpha,
            legend_bg,
            legend_size,
            legend_entries,
            clip_markers,
            vlines,
            hlines,
            annotations,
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
        let Some(raw) = s else {
            return default;
        };
        let norm = raw.trim().to_ascii_lowercase().replace([' ', '_', '-'], "");
        match raw.trim() {
            "-" => return LineStyle::Solid,
            "--" => return LineStyle::Dashed,
            ":" => return LineStyle::Dotted,
            "-." => return LineStyle::DashDot,
            "" => return LineStyle::None,
            _ => {}
        }
        match norm.as_str() {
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
        matches!(self, LineStyle::None)
    }

    pub fn stroke(self, c: &Canvas, color: Color, width_units: f64) -> Stroke {
        let u = c.line_unit();
        let dash = match self {
            LineStyle::Solid | LineStyle::None => None,
            LineStyle::Dashed => Some(vec![6.0 * u, 4.0 * u]),
            LineStyle::Dotted => Some(vec![1.8 * u, 3.0 * u]),
            LineStyle::DashDot => Some(vec![6.0 * u, 3.0 * u, 1.8 * u, 3.0 * u]),
            LineStyle::LongDash => Some(vec![11.0 * u, 4.5 * u]),
            LineStyle::DashDotDot => {
                Some(vec![6.5 * u, 2.5 * u, 1.6 * u, 2.5 * u, 1.6 * u, 2.5 * u])
            }
            LineStyle::LooselyDashed => Some(vec![5.0 * u, 7.5 * u]),
            LineStyle::DenselyDotted => Some(vec![1.3 * u, 1.8 * u]),
        };
        Stroke {
            color,
            width: width_units * u,
            dash,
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
        matches!(self, Self::None)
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
    if hatch.is_none() {
        return;
    }
    let (lx, rx) = (x1.min(x2), x1.max(x2));
    let (ty, by) = (y1.min(y2), y1.max(y2));
    let (w, h) = (rx - lx, by - ty);
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let step = spacing.max(4.0);
    let pen = Stroke::solid(color, 1.0 * c.line_unit());
    c.begin_clip(lx, ty, w, h);
    let diag = |c: &mut Canvas, forward: bool| {
        let span = w + h;
        let mut d = -h;
        while d <= span {
            if forward {
                c.line_alpha(lx + d, by, lx + d + h, ty, &pen, alpha);
            } else {
                c.line_alpha(lx + d, ty, lx + d + h, by, &pen, alpha);
            }
            d += step;
        }
    };
    match hatch {
        HatchStyle::None => {}
        HatchStyle::Slash => diag(c, true),
        HatchStyle::Backslash => diag(c, false),
        HatchStyle::Cross => {
            diag(c, true);
            diag(c, false);
        }
        HatchStyle::Vertical => {
            let mut x = lx + 0.5 * step;
            while x < rx {
                c.line_alpha(x, ty, x, by, &pen, alpha);
                x += step;
            }
        }
        HatchStyle::Horizontal => {
            let mut y = ty + 0.5 * step;
            while y < by {
                c.line_alpha(lx, y, rx, y, &pen, alpha);
                y += step;
            }
        }
        HatchStyle::Plus => {
            let mut x = lx + 0.5 * step;
            while x < rx {
                c.line_alpha(x, ty, x, by, &pen, alpha);
                x += step;
            }
            let mut y = ty + 0.5 * step;
            while y < by {
                c.line_alpha(lx, y, rx, y, &pen, alpha);
                y += step;
            }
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
    if !cfg.x && !cfg.y {
        return;
    }
    let col = cfg.color.unwrap_or(default_color);
    let alpha = if cfg.color.is_some() || cfg.alpha < 1.0 {
        cfg.alpha
    } else {
        default_alpha
    };
    let major_pen = cfg.style.stroke(c, col, cfg.width);
    let minor_pen = LineStyle::Dotted.stroke(c, col, (cfg.width * 0.72).max(0.45));
    let minor_alpha = (alpha * 0.55).clamp(0.08, 1.0);

    if !cfg.style.is_none() {
        if cfg.x {
            for t in &xdiv.ticks {
                if t.at <= 1e-6 || t.at >= 1.0 - 1e-6 {
                    continue;
                }
                let x = f.x0 + t.at * (f.x1 - f.x0);
                if t.rank == 0 {
                    c.line_alpha(x, f.top, x, f.bottom, &major_pen, alpha);
                } else if cfg.minor && t.rank == 1 {
                    c.line_alpha(x, f.top, x, f.bottom, &minor_pen, minor_alpha);
                }
            }
        }
        if cfg.y {
            for t in &ydiv.ticks {
                if t.at <= 1e-6 || t.at >= 1.0 - 1e-6 {
                    continue;
                }
                let y = f.bottom - t.at * (f.bottom - f.top);
                if t.rank == 0 {
                    c.line_alpha(f.x0, y, f.x1, y, &major_pen, alpha);
                } else if cfg.minor && t.rank == 1 {
                    c.line_alpha(f.x0, y, f.x1, y, &minor_pen, minor_alpha);
                }
            }
        }
    }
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
    for rl in vlines {
        if f.logx && rl.pos <= 0.0 {
            continue;
        }
        let u = f.ux(rl.pos);
        if u < f.ux_min() || u > f.ux_max() {
            continue;
        }
        let x = f.px(u);
        if !rl.style.is_none() {
            let pen = rl.style.stroke(c, rl.color, rl.width);
            c.line(x, f.top, x, f.bottom, &pen);
        }
        if !rl.label.is_empty() {
            let right_side = rl.label_right.unwrap_or(x < f.x0 + 0.45 * (f.x1 - f.x0));
            let (lx, align) = if right_side {
                (x + 8.0, 13)
            } else {
                (x - 8.0, 33)
            };
            Latex::new(
                &rl.label,
                pix(lx),
                pix(f.top + 18.0),
                0.029,
                theme.font,
                align,
            )
            .color(rl.color)
            .draw(c, pad);
        }
    }
    for rl in hlines {
        if f.logy && rl.pos <= 0.0 {
            continue;
        }
        let u = f.uy(rl.pos);
        if u < f.uy_min() || u > f.uy_max() {
            continue;
        }
        let y = f.py(u);
        if !rl.style.is_none() {
            let pen = rl.style.stroke(c, rl.color, rl.width);
            c.line(f.x0, y, f.x1, y, &pen);
        }
        if !rl.label.is_empty() {
            Latex::new(
                &rl.label,
                pix(f.x1 - 10.0),
                pix(y - 6.0),
                0.028,
                theme.font,
                31,
            )
            .color(rl.color)
            .draw(c, pad);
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
    let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
    let no_grid = dotted_grid(c);
    let xdiv = if f.logx {
        axis::log(f.xmin, f.xmax, 6, (f.x1 - f.x0) / pad_rect.w)
    } else {
        axis::linear(f.xmin, f.xmax, 510)
    };
    let ydiv = if f.logy {
        axis::log(f.ymin, f.ymax, 6, (f.bottom - f.top) / pad_rect.h)
    } else {
        axis::linear(f.ymin, f.ymax, 510)
    };

    draw_grid_lines(c, f, &xdiv, &ydiv, grid_cfg, Color(0.75, 0.75, 0.75), 1.0);

    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        None,
        Some(&black),
    );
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
        label_size: 0.038,
        label_offset: 0.008,
        font: theme.font,
        grid_to: None,
    }
    .draw(c, pad, &black, &no_grid);

    // Top ticks (inward, no labels)
    let top_tick = theme.x_tick_size * (f.x1 - f.x0) / pad_rect.w * pad_rect.h;
    for t in &xdiv.ticks {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        c.line(
            x,
            f.top,
            x,
            f.top + top_tick * 0.5f64.powi(t.rank as i32),
            &black,
        );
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
        label_size: 0.038,
        label_offset: 0.008,
        font: theme.font,
        grid_to: None,
    }
    .draw(c, pad, &black, &no_grid);

    // Right ticks (inward, no labels)
    let right_tick = theme.y_tick_size * (f.bottom - f.top) / pad_rect.h * pad_rect.w;
    for t in &ydiv.ticks {
        let y = f.bottom - t.at * (f.bottom - f.top);
        c.line(
            f.x1,
            y,
            f.x1 - right_tick * 0.5f64.powi(t.rank as i32),
            y,
            &black,
        );
    }

    // Factored-out linear axis powers of ten (×10^n)
    let exp_size = 0.034;
    if !f.logy && ydiv.exponent != 0 {
        let exp_txt = axis::exponent_text(ydiv.exponent);
        let stamp_above_left = matches!(theme.label_loc, LabelLoc::AboveLeft | LabelLoc::Split);
        if stamp_above_left {
            // Right-align above the y-tick labels so we never collide with the above-left CMS/DUNE stamp.
            let x = f.x0 - 0.008 * pad_rect.w;
            let top_tick_near_edge = ydiv.labels.last().is_some_and(|l| l.at > 0.92);
            let clear = if top_tick_near_edge {
                (0.55 * 0.038 * pad.height + 6.0).max(16.0)
            } else {
                10.0
            };
            let y = (f.top - clear).max(exp_size * pad.height + 2.0);
            Latex::new(&exp_txt, pix(x), pix(y), exp_size, theme.font, 31).draw(c, pad);
        } else {
            // Inside-frame stamp: classic top-left above the frame.
            let y = (f.top - 8.0).max(exp_size * pad.height + 2.0);
            Latex::new(&exp_txt, pix(f.x0), pix(y), exp_size, theme.font, 11).draw(c, pad);
        }
    }

    let mut x_exp_extra_y = 0.0;
    let mut x_exp_right_reserve = 0.0;
    if draw_x_labels && !f.logx && xdiv.exponent != 0 {
        let exp_txt = axis::exponent_text(xdiv.exponent);
        let tick_bot = f.bottom + (0.008 + 0.8 * 0.038) * pad_rect.h;
        let exp_sz = Latex::new(&exp_txt, 0.0, 0.0, exp_size, theme.font, 31).size(pad);
        let exp_y = tick_bot + exp_sz.over + 3.0;
        Latex::new(&exp_txt, pix(f.x1), pix(exp_y), exp_size, theme.font, 31).draw(c, pad);
        if !x_title.is_empty() {
            match theme.title_align {
                TitleAlign::End => {
                    // Keep x_title on its standard baseline, shifted cleanly left of ×10^n so
                    // tall subscripts never clip the bottom canvas edge.
                    x_exp_right_reserve = exp_sz.width + 14.0;
                }
                TitleAlign::Center => {
                    let tw = Latex::new(x_title, 0.0, 0.0, 0.044, theme.font, 22)
                        .size(pad)
                        .width;
                    if 0.5 * tw > 0.5 * (f.x1 - f.x0) - exp_sz.width - 8.0 {
                        let title_sz =
                            Latex::new(x_title, 0.0, 0.0, 0.044, theme.font, 22).size(pad);
                        let max_y = pad_rect.y + pad_rect.h - title_sz.under - 4.0;
                        let target_y = (exp_y + 6.0 + 0.5 * title_sz.over).min(max_y);
                        x_exp_extra_y = (target_y - (f.bottom + 54.0)).max(0.0);
                    }
                }
            }
        }
    }

    if draw_x_labels && !x_title.is_empty() {
        let (tx, align) = match theme.title_align {
            TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
            TitleAlign::End => ((f.x1 - x_exp_right_reserve).max(f.x0 + 20.0), 32),
        };
        let extra_y = if f.logx { 4.0 } else { x_exp_extra_y };
        Latex::new(
            x_title,
            pix(tx),
            pix(f.bottom + 54.0 + extra_y),
            0.044,
            theme.font,
            align,
        )
        .draw(c, pad);
    }
    if !y_title.is_empty() {
        let (ty, align) = match theme.title_align {
            TitleAlign::Center => (0.5 * (f.top + f.bottom), 22),
            TitleAlign::End => (f.top, 32),
        };
        Latex::new(y_title, pix(f.x0 - 82.0), pix(ty), 0.044, theme.font, align)
            .angle(90.0)
            .draw(c, pad);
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
    draw_axes_with_grid(
        c,
        pad,
        pad_rect,
        f,
        x_title,
        y_title,
        draw_x_labels,
        theme,
        GridConfig::from_theme(theme),
    );
}

/// Redraw clean black frame border + ticks on top of plotted bands/curves.
pub fn redraw_frame_ticks(c: &mut Canvas, pad_rect: &PadRect, f: &Frame, theme: Theme) {
    let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
    let xdiv = if f.logx {
        axis::log(f.xmin, f.xmax, 6, (f.x1 - f.x0) / pad_rect.w)
    } else {
        axis::linear(f.xmin, f.xmax, 510)
    };
    let ydiv = if f.logy {
        axis::log(f.ymin, f.ymax, 6, (f.bottom - f.top) / pad_rect.h)
    } else {
        axis::linear(f.ymin, f.ymax, 510)
    };
    let xt = theme.x_tick_size * (f.x1 - f.x0) / pad_rect.w * pad_rect.h;
    for t in &xdiv.ticks {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        let len = xt * 0.5f64.powi(t.rank as i32);
        c.line(x, f.bottom - len, x, f.bottom, &black);
        c.line(x, f.top, x, f.top + len, &black);
    }
    let yt = theme.y_tick_size * (f.bottom - f.top) / pad_rect.h * pad_rect.w;
    for t in &ydiv.ticks {
        let y = f.bottom - t.at * (f.bottom - f.top);
        let len = yt * 0.5f64.powi(t.rank as i32);
        c.line(f.x0, y, f.x0 + len, y, &black);
        c.line(f.x1 - len, y, f.x1, y, &black);
    }
    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        None,
        Some(&black),
    );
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
    if let Some(edge_col) = edge {
        if let Some(open) = marker::open_counterpart(style) {
            marker::draw(c, open, px, py, size, edge_col);
        }
    }
}

/// Parse `band_lines` / `legend_band_lines` (`bool` or `{color, style, width}`) for compound legend swatches.
pub fn parse_legend_band_lines(
    v: Option<&Value>,
    fallback_col: Color,
    theme: Theme,
) -> Option<(Color, f64, LineStyle)> {
    let val = v?;
    if let Some(b) = val.as_bool() {
        return b.then_some((fallback_col, 1.5, LineStyle::Dotted));
    }
    if let Some(obj) = val.as_object() {
        let col = obj
            .get("color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .unwrap_or(fallback_col);
        let style = LineStyle::parse(
            obj.get("style")
                .or_else(|| obj.get("line_style"))
                .and_then(Value::as_str),
            LineStyle::Dotted,
        );
        let width = obj
            .get("width")
            .or_else(|| obj.get("line_width"))
            .and_then(Value::as_f64)
            .unwrap_or(1.5)
            .clamp(0.4, 8.0);
        return (!style.is_none()).then_some((col, width, style));
    }
    None
}

/// Parse explicit `"legend_entries": [...]` overrides shared across all plots.
pub fn parse_explicit_legend_entries(v: &Value, theme: Theme) -> Option<Vec<RichLegendItem>> {
    let arr = v.get("legend_entries").and_then(Value::as_array)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let label = item
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if label.is_empty() {
            continue;
        }
        let base_col = item
            .get("color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .unwrap_or(Color::BLACK);
        let fill = item
            .get("fill")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
            .map(|c| {
                let a = item
                    .get("fill_alpha")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.30)
                    .clamp(0.0, 1.0);
                (c, a)
            });
        let line_style = item
            .get("style")
            .or_else(|| item.get("line_style"))
            .and_then(Value::as_str)
            .map(|s| LineStyle::parse(Some(s), LineStyle::Solid));
        let line = if let Some(ls) = line_style {
            let lcol = item
                .get("line")
                .or_else(|| item.get("line_color"))
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .unwrap_or(base_col);
            let lw = item
                .get("line_width")
                .and_then(Value::as_f64)
                .unwrap_or(2.2)
                .clamp(0.4, 10.0);
            (!ls.is_none()).then_some((lcol, lw, ls))
        } else if let Some(lcol) = item
            .get("line")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)))
        {
            let lw = item
                .get("line_width")
                .and_then(Value::as_f64)
                .unwrap_or(2.2)
                .clamp(0.4, 10.0);
            Some((lcol, lw, LineStyle::Solid))
        } else {
            None
        };
        let band_lines = parse_legend_band_lines(item.get("band_lines"), base_col, theme);
        let marker = parse_marker(item.get("marker"), None).map(|m| {
            let ms = item
                .get("marker_size")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.2, 4.0);
            let mc = item
                .get("marker_color")
                .and_then(Value::as_str)
                .and_then(|s| resolve_color(s, Some(theme)))
                .unwrap_or(base_col);
            (m, ms, mc)
        });
        let marker_edge = item
            .get("marker_edge_color")
            .and_then(Value::as_str)
            .and_then(|s| resolve_color(s, Some(theme)));
        out.push(RichLegendItem {
            label,
            fill,
            band_lines,
            line,
            marker,
            marker_edge,
        });
    }
    Some(out)
}

impl From<&LegendItem> for RichLegendItem {
    fn from(it: &LegendItem) -> Self {
        Self {
            label: it.label.clone(),
            fill: it.fill,
            band_lines: None,
            line: it.line,
            marker: it.marker,
            marker_edge: None,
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
        let frame = meta.theme.legend_frame;
        let alpha = meta.legend_alpha.unwrap_or(if frame { 1.0 } else { 0.0 });
        let bg = meta.legend_bg.unwrap_or(Color::WHITE);
        let border = frame.then_some(Color(0.78, 0.78, 0.78));
        Self {
            frame,
            bg,
            alpha,
            border,
            font: meta.theme.font,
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

/// Compute `(width, height)` in pixels of a legend box for `items`.
pub fn rich_legend_box_size(
    items: &[RichLegendItem],
    pad: &Pad,
    text_size: f64,
    style: LegendBoxStyle,
) -> (f64, f64) {
    if items.is_empty() {
        return (0.0, 0.0);
    }
    let has_box = style.frame || style.alpha > 0.0;
    let pad_x = if has_box { 12.0 } else { 6.0 };
    let pad_y = if has_box { 9.0 } else { 4.0 };
    let sym_w = 34.0;
    let gap = 10.0;
    let row_h = (text_size * pad.height * 1.48).max(24.0);
    let max_tw = items
        .iter()
        .map(|it| {
            Latex::new(&it.label, 0.0, 0.0, text_size, style.font, 12)
                .size(pad)
                .width
        })
        .fold(0.0f64, f64::max);
    (
        pad_x + sym_w + gap + max_tw + pad_x,
        2.0 * pad_y + items.len() as f64 * row_h,
    )
}

/// Compute the height (pixels) of a legend box rendered by [`draw_legend_box`].
pub fn legend_box_height(n_items: usize, pad: &Pad, text_size: f64, theme: Theme) -> f64 {
    if n_items == 0 {
        return 0.0;
    }
    let pad_y = if theme.legend_frame { 9.0 } else { 4.0 };
    let row_h = (text_size * pad.height * 1.48).max(24.0);
    2.0 * pad_y + n_items as f64 * row_h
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
    if items.is_empty() {
        return;
    }
    let has_box = style.frame || style.alpha > 0.0;
    let pad_x = if has_box { 12.0 } else { 6.0 };
    let pad_y = if has_box { 9.0 } else { 4.0 };
    let sym_w = 34.0;
    let gap = 10.0;
    let row_h = (text_size * pad.height * 1.48).max(24.0);
    let (box_w, box_h) = rich_legend_box_size(items, pad, text_size, style);
    let bx = if right_align {
        x_anchor - box_w
    } else {
        x_anchor
    };
    if has_box {
        let fill = (style.alpha > 0.0).then_some((style.bg, style.alpha));
        let border = style.border.map(|col| Stroke::solid(col, c.line_unit()));
        c.rect_alpha(bx, y_top, box_w, box_h, fill, border.as_ref());
    }

    for (i, it) in items.iter().enumerate() {
        let cy = y_top + pad_y + (i as f64 + 0.5) * row_h;
        let sx0 = bx + pad_x;
        let sx1 = sx0 + sym_w;
        let sxm = 0.5 * (sx0 + sx1);
        let hh = 0.34 * row_h;
        if let Some((col, alpha)) = it.fill {
            c.root_box(sx0, cy - hh, sx1, cy + hh, col, alpha);
        }
        if let Some((col, w, ls)) = it.band_lines {
            if !ls.is_none() {
                let s = ls.stroke(c, col, w);
                c.line(sx0, cy - hh, sx1, cy - hh, &s);
                c.line(sx0, cy + hh, sx1, cy + hh, &s);
            }
        }
        if let Some((col, w, ls)) = it.line {
            if !ls.is_none() {
                let s = ls.stroke(c, col, w);
                c.line(sx0, cy, sx1, cy, &s);
            }
        }
        if let Some((m_style, m_size, col)) = it.marker {
            marker::draw(c, m_style, sxm, cy, m_size, col);
            if let Some(edge_col) = it.marker_edge {
                if let Some(open) = marker::open_counterpart(m_style) {
                    marker::draw(c, open, sxm, cy, m_size, edge_col);
                }
            }
        }
        Latex::new(
            &it.label,
            pix(sx1 + gap),
            pix(cy),
            text_size,
            style.font,
            12,
        )
        .draw(c, pad);
    }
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
    let rich: Vec<RichLegendItem> = items.iter().map(RichLegendItem::from).collect();
    draw_rich_legend_box(
        c,
        pad,
        &rich,
        x_anchor,
        y_top,
        right_align,
        text_size,
        LegendBoxStyle::from_theme(theme),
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

impl Default for LegendObstacles {
    fn default() -> Self {
        Self {
            polylines: Vec::new(),
            rects: Vec::new(),
            points: Vec::new(),
            prefer: vec![
                LegendPos::TopRight,
                LegendPos::TopLeft,
                LegendPos::BottomRight,
                LegendPos::BottomLeft,
            ],
        }
    }
}

impl LegendObstacles {
    pub fn with_prefer(prefer: &[LegendPos]) -> Self {
        Self {
            prefer: prefer.to_vec(),
            ..Self::default()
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
            label: it.label.clone(),
            is_header: false,
            fill: it.fill,
            fill_edge: None,
            hatch: None,
            band_lines: it.band_lines,
            line: it.line,
            marker: it.marker,
            marker_edge: it.marker_edge,
            error_bar: false,
        }
    }
}

impl From<&LegendItem> for UnifiedLegendEntry {
    fn from(it: &LegendItem) -> Self {
        Self {
            label: it.label.clone(),
            is_header: false,
            fill: it.fill,
            fill_edge: None,
            hatch: None,
            band_lines: None,
            line: it.line,
            marker: it.marker,
            marker_edge: None,
            error_bar: false,
        }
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

/// Split an experiment + status stamp at the first top-level (brace-depth 0) whitespace, matching
/// [`Theme::draw_experiment_header`].
fn split_header_stamp(stamp: &str) -> (&str, Option<&str>) {
    let s = stamp.trim();
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            c if c.is_whitespace() && depth == 0 => {
                let first = s[..idx].trim_end();
                let rest = s[idx..].trim();
                if !first.is_empty() && !rest.is_empty() {
                    return (first, Some(rest));
                }
            }
            _ => {}
        }
    }
    (s, None)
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
    let stamp_size = match theme.experiment {
        Experiment::Lhcb => base_size * 1.18,
        Experiment::Atlas => base_size * 1.08,
        _ => base_size,
    };
    let sub_size = base_size * 0.84;
    let status_size = base_size * 0.90;
    let align = if theme.label_loc.is_inside_right() {
        33
    } else {
        13
    };
    let measure = |txt: &str, sz: f64| -> f64 {
        if txt.is_empty() {
            0.0
        } else {
            Latex::new(txt, 0.0, 0.0, sz, theme.font, align)
                .size(pad)
                .width
        }
    };

    let mut max_w = 0.0f64;
    let mut has_any = false;
    let mut consider = |txt: &str, sz: f64| {
        if !txt.is_empty() {
            has_any = true;
            max_w = max_w.max(measure(txt, sz));
        }
    };

    match theme.label_loc {
        LabelLoc::AboveLeft => {
            for line in &meta.extra_lines {
                consider(line, sub_size);
            }
        }
        LabelLoc::Split => {
            let (_, secondary) = split_header_stamp(&meta.cms_label);
            if let Some(sec) = secondary {
                consider(sec, status_size);
            }
            consider(&meta.lumi_label, sub_size);
            for line in &meta.extra_lines {
                consider(line, sub_size);
            }
        }
        LabelLoc::InsideTopLeftStacked => {
            let (primary, secondary) = split_header_stamp(&meta.cms_label);
            consider(primary, stamp_size);
            if let Some(sec) = secondary {
                consider(sec, status_size);
            }
            if theme.experiment != Experiment::Cms {
                consider(&meta.lumi_label, sub_size);
            }
            for line in &meta.extra_lines {
                consider(line, sub_size);
            }
        }
        LabelLoc::InsideTopLeft | LabelLoc::AtlasInside => {
            consider(&meta.cms_label, stamp_size);
            if !(theme.label_loc == LabelLoc::InsideTopLeft && theme.experiment == Experiment::Cms)
            {
                consider(&meta.lumi_label, sub_size);
            }
            for line in &meta.extra_lines {
                consider(line, sub_size);
            }
        }
        LabelLoc::InsideTopRight => {
            consider(&meta.cms_label, stamp_size);
            consider(&meta.lumi_label, sub_size);
            for line in &meta.extra_lines {
                consider(line, sub_size);
            }
        }
    }

    if !has_any || max_w <= 0.0 {
        return None;
    }

    if theme.label_loc.is_inside_right() {
        let x_left = (f.x1 - 24.0 - max_w - 10.0).max(f.x0 + 8.0);
        Some((x_left, f.top + 8.0, f.x1 - 12.0, header_bot + 4.0))
    } else {
        let x_in_offset = if theme.label_loc == LabelLoc::AboveLeft {
            22.0
        } else {
            24.0
        };
        let x_right = (f.x0 + x_in_offset + max_w + 10.0).min(f.x1 - 8.0);
        Some((f.x0 + 12.0, f.top + 8.0, x_right, header_bot + 4.0))
    }
}

/// Measure the inside-frame experiment header bounding box `(x0, y0, x1, y1)` for auto-legend avoidance.
pub fn compute_header_box(f: &Frame, meta: &Meta, header_bot: f64) -> Option<(f64, f64, f64, f64)> {
    let w = meta.width.unwrap_or_else(|| ((f.x1 - f.x0) / 0.81).max(W));
    let h = meta
        .height
        .unwrap_or_else(|| ((f.bottom - f.top) / 0.78).max(H));
    let ph = w.min(h);
    let pad = Pad {
        height: ph,
        ttf_height: ph.trunc(),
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
    if let Some(hb) = header_box {
        if rects_overlap(bx, hb) {
            score += 500.0;
        }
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
        let sz = Latex::new(&ann.text, 0.0, 0.0, ann.size, meta.theme.font, ann.align).size(pad);
        let rad = ann.resolved_angle(f).to_radians();
        let (dx, dy) = (rad.cos(), -rad.sin());
        let h_align = ann.align / 10;
        let (t0, t1) = match h_align {
            1 => (0.0, sz.width),
            3 => (-sz.width, 0.0),
            _ => (-0.5 * sz.width, 0.5 * sz.width),
        };
        let a = (px + t0 * dx, py + t0 * dy);
        let b = (px + t1 * dx, py + t1 * dy);
        if crate::render::pad::clip(a, b, pad_box).is_some() {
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
            if let Some(p) = prev {
                if let Some((c0, c1)) = crate::render::pad::clip(p, (px, py), pad_box) {
                    let seg_len = (c1.0 - c0.0).hypot(c1.1 - c0.1);
                    s += 30.0 + 0.5 * seg_len;
                }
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
    if requested == LegendPos::None {
        return None;
    }
    let items: &[RichLegendItem] = meta.legend_entries.as_deref().unwrap_or(default_items);
    if items.is_empty() {
        return None;
    }
    let text_size = meta.legend_size.unwrap_or(default_text_size);
    let style = LegendBoxStyle::from_meta(meta);
    let (lw, lh) = rich_legend_box_size(items, pad, text_size, style);
    let header_box = compute_header_box_measured(f, pad, meta, header_bot, 0.042);
    let has_inside_left = header_box.is_some() && !meta.theme.label_loc.is_inside_right();
    let has_inside_right = meta.theme.label_loc.is_inside_right() && header_box.is_some();

    let top_left_y = if has_inside_left {
        header_bot + 6.0
    } else {
        f.top + 16.0
    };
    let top_right_y = if has_inside_right {
        header_bot + 6.0
    } else {
        f.top + 16.0
    };
    let bot_y = (f.bottom - inset - lh).max(f.top + 16.0);
    let top_center_x = 0.5 * (f.x0 + f.x1) - 0.5 * lw;

    let rect_for = |pos: LegendPos| -> (f64, f64, f64, f64) {
        match pos {
            LegendPos::TopRight | LegendPos::Auto | LegendPos::None => (
                f.x1 - inset - lw,
                top_right_y,
                f.x1 - inset,
                top_right_y + lh,
            ),
            LegendPos::TopLeft => (f.x0 + inset, top_left_y, f.x0 + inset + lw, top_left_y + lh),
            LegendPos::BottomRight => (f.x1 - inset - lw, bot_y, f.x1 - inset, bot_y + lh),
            LegendPos::BottomLeft => (f.x0 + inset, bot_y, f.x0 + inset + lw, bot_y + lh),
            LegendPos::TopCenter => (
                top_center_x,
                f.top + 16.0,
                top_center_x + lw,
                f.top + 16.0 + lh,
            ),
        }
    };

    let chosen = match requested {
        LegendPos::Auto => {
            let candidates: &[LegendPos] = if obstacles.prefer.is_empty() {
                &[
                    LegendPos::TopRight,
                    LegendPos::TopLeft,
                    LegendPos::BottomRight,
                    LegendPos::BottomLeft,
                ]
            } else {
                &obstacles.prefer
            };
            let mut best = candidates[0];
            let mut best_score = f64::INFINITY;
            for &pos in candidates {
                let rect = rect_for(pos);
                let sc = score_legend_rect(rect, f, pad_rect, pad, meta, header_box, obstacles)
                    + extra_score(rect);
                if sc < best_score - 1e-6 {
                    best_score = sc;
                    best = pos;
                }
            }
            best
        }
        other => other,
    };

    let rect = rect_for(chosen);
    let (x_anchor, right_align) = match chosen {
        LegendPos::TopRight | LegendPos::BottomRight => (f.x1 - inset, true),
        LegendPos::TopLeft | LegendPos::BottomLeft => (f.x0 + inset, false),
        LegendPos::TopCenter => (top_center_x, false),
        LegendPos::Auto | LegendPos::None => return None,
    };
    draw_rich_legend_box(
        c,
        pad,
        items,
        x_anchor,
        rect.1,
        right_align,
        text_size,
        style,
    );
    Some((chosen, rect))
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
    let (lw, lh) = legend.measure(*pad);
    if lw <= 0.0 || lh <= 0.0 {
        return None;
    }
    let header_box = compute_header_box_measured(f, pad, meta, header_bot, 0.042);
    let has_inside_left = header_box.is_some() && !meta.theme.label_loc.is_inside_right();
    let has_inside_right = header_box.is_some() && meta.theme.label_loc.is_inside_right();

    let top_left_y = if has_inside_left {
        header_bot + 6.0
    } else {
        f.top + 16.0
    };
    let top_right_y = if has_inside_right {
        header_bot + 6.0
    } else {
        f.top + 16.0
    };
    let bot_y = (f.bottom - inset - lh).max(f.top + 16.0);
    let center_x = 0.5 * (f.x0 + f.x1) - 0.5 * lw;

    let rect_for = |pos: LegendPlacement| -> (f64, f64, f64, f64) {
        match pos {
            LegendPlacement::TopRight | LegendPlacement::Auto | LegendPlacement::None => (
                f.x1 - inset - lw,
                top_right_y,
                f.x1 - inset,
                top_right_y + lh,
            ),
            LegendPlacement::TopLeft => {
                (f.x0 + inset, top_left_y, f.x0 + inset + lw, top_left_y + lh)
            }
            LegendPlacement::BottomRight => (f.x1 - inset - lw, bot_y, f.x1 - inset, bot_y + lh),
            LegendPlacement::BottomLeft => (f.x0 + inset, bot_y, f.x0 + inset + lw, bot_y + lh),
            LegendPlacement::TopCenter => {
                (center_x, f.top + 16.0, center_x + lw, f.top + 16.0 + lh)
            }
            LegendPlacement::BottomCenter => (center_x, bot_y, center_x + lw, bot_y + lh),
            LegendPlacement::Anchor(fx, fy) => {
                let ax = f.x0 + fx * (f.x1 - f.x0);
                let ay = f.bottom - fy * (f.bottom - f.top);
                (ax, ay, ax + lw, ay + lh)
            }
            LegendPlacement::OutsideRight => {
                let ox = f.x1 + inset.max(14.0);
                (ox, f.top, ox + lw, f.top + lh)
            }
        }
    };

    let chosen = match requested {
        LegendPlacement::Auto => {
            let candidates: Vec<LegendPlacement> = if obstacles.prefer.is_empty() {
                vec![
                    LegendPlacement::TopRight,
                    LegendPlacement::TopLeft,
                    LegendPlacement::BottomRight,
                    LegendPlacement::BottomLeft,
                ]
            } else {
                let v: Vec<LegendPlacement> = obstacles
                    .prefer
                    .iter()
                    .copied()
                    .map(LegendPlacement::from)
                    .filter(|p| !matches!(p, LegendPlacement::Auto | LegendPlacement::None))
                    .collect();
                if v.is_empty() {
                    vec![
                        LegendPlacement::TopRight,
                        LegendPlacement::TopLeft,
                        LegendPlacement::BottomRight,
                        LegendPlacement::BottomLeft,
                    ]
                } else {
                    v
                }
            };
            let mut best = candidates[0];
            let mut best_score = f64::INFINITY;
            for pos in candidates {
                let rect = rect_for(pos);
                let sc = score_legend_rect(rect, f, pad_rect, pad, meta, header_box, obstacles)
                    + extra_score(rect);
                if sc < best_score - 1e-6 {
                    best_score = sc;
                    best = pos;
                }
            }
            best
        }
        other => other,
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
        .get(key)
        .and_then(Value::as_array)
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
}
