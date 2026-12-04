//! Standardized, analysis-agnostic HEP publication figures built on [`crate::render`].
//!
//! Each figure type has a self-contained JSON specification (`parse` / `load`) and pure drawing
//! function returning a [`Canvas`], making every plot equally easy to invoke from the CLI, Rust
//! library code, future Python bindings, or LLM-generated JSON specs (see [`schema`]).

pub mod brazil;
pub mod eff;
pub mod forest;
pub mod gof;
pub mod hist2d;
pub mod massfit;
pub mod matrix;
pub mod nll;
pub mod overlay;
pub mod roc;
pub mod spectrum;
pub mod theme;

use serde_json::Value;

use crate::render::axis::{self, pixel as pix, HorizontalAxis, Side, VerticalAxis};
use crate::render::marker;
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

pub use theme::{Experiment, LabelLoc, Theme, TitleAlign};

/// Standard single-pad canvas size (pixels) and points-per-pixel (20 cm wide PDF page).
pub const W: f64 = 900.0;
pub const H: f64 = 700.0;
pub const PT: f64 = 566.929_133_858_267_7 / W;

/// Petroff's CMS colourblind-safe categorical palette (arXiv:2107.02270).
pub const PALETTE: [&str; 10] = [
    "#3F90DA", "#FFA90E", "#BD1F01", "#832DB6", "#A96B59", "#3D9350", "#E76300", "#94A4A2", "#6CA3A8", "#717581",
];

/// Common experiment / luminosity / axis metadata shared across standard plots.
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub theme: Theme,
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
}

impl Meta {
    pub fn from_json(v: &Value, default_x: &str, default_y: &str, default_log_y: bool) -> Meta {
        let s = |k: &str, def: &str| v.get(k).and_then(Value::as_str).unwrap_or(def).to_string();
        let b = |k: &str, def: bool| v.get(k).and_then(Value::as_bool).unwrap_or(def);
        let range = |k: &str| -> Option<(f64, f64)> {
            let a = v.get(k)?.as_array()?;
            let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
            (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
        };
        let experiment = v
            .get("experiment")
            .and_then(Value::as_str)
            .and_then(Experiment::parse)
            .unwrap_or(Experiment::Cms);
        let label_loc = LabelLoc::from_json(v.get("label_loc"));
        let grid = v.get("grid").and_then(Value::as_bool);
        let legend_frame = v.get("legend_frame").and_then(Value::as_bool);
        let title_align = v.get("title_align").and_then(Value::as_str).and_then(|t| {
            match t.trim().to_ascii_lowercase().as_str() {
                "center" | "centre" | "middle" => Some(TitleAlign::Center),
                "end" | "right" | "top" => Some(TitleAlign::End),
                _ => None,
            }
        });
        let theme = Theme::for_experiment(experiment, label_loc, grid, legend_frame, title_align);
        let status = v.get("status").and_then(Value::as_str).unwrap_or("Preliminary");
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
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        Meta {
            theme,
            cms_label,
            lumi_label: s("lumi_label", ""),
            extra_lines,
            title: s("title", ""),
            x_title: s("x_title", default_x),
            y_title: s("y_title", default_y),
            log_x: b("log_x", false),
            log_y: b("log_y", default_log_y),
            x_range: range("x_range"),
            y_range: range("y_range"),
        }
    }
}

pub fn palette_color(index: usize) -> Color {
    Color::hex(PALETTE[index % PALETTE.len()]).unwrap_or(Color::BLACK)
}

pub fn parse_color(spec: Option<&str>, fallback_idx: usize) -> Color {
    spec.and_then(Color::hex).unwrap_or_else(|| palette_color(fallback_idx))
}

/// Line dash style (`solid`, `dashed`, `dotted`, `dashdot`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStyle {
    Solid,
    Dashed,
    Dotted,
    DashDot,
}

impl LineStyle {
    pub fn parse(s: Option<&str>, default: LineStyle) -> LineStyle {
        match s.map(|v| v.to_ascii_lowercase()).as_deref() {
            Some("solid") => LineStyle::Solid,
            Some("dashed" | "dash") => LineStyle::Dashed,
            Some("dotted" | "dot") => LineStyle::Dotted,
            Some("dashdot" | "dash-dot") => LineStyle::DashDot,
            _ => default,
        }
    }

    pub fn stroke(self, c: &Canvas, color: Color, width_units: f64) -> Stroke {
        let u = c.line_unit();
        let dash = match self {
            LineStyle::Solid => None,
            LineStyle::Dashed => Some(vec![6.0 * u, 4.0 * u]),
            LineStyle::Dotted => Some(vec![1.8 * u, 3.0 * u]),
            LineStyle::DashDot => Some(vec![6.0 * u, 3.0 * u, 1.8 * u, 3.0 * u]),
        };
        Stroke { color, width: width_units * u, dash }
    }
}

pub fn dotted_grid(c: &Canvas) -> Stroke {
    let u = c.line_unit();
    Stroke { color: Color(0.75, 0.75, 0.75), width: 0.9 * u, dash: Some(vec![1.5 * u, 3.0 * u]) }
}

/// Draw experiment label, luminosity/energy text, and any extra lines using the resolved [`Theme`].
/// Returns the bottom y-coordinate (pixels) of any inside-frame label block.
pub fn draw_meta_header(c: &mut Canvas, pad: &Pad, f: &Frame, meta: &Meta, size: f64) -> f64 {
    meta.theme.draw_experiment_header(c, pad, f, &meta.cms_label, &meta.lumi_label, &meta.extra_lines, size)
}

/// Draw experiment label above the frame (for full-bleed plots such as matrices and forest summaries).
pub fn draw_header_above(c: &mut Canvas, pad: &Pad, f: &Frame, meta: &Meta, size: f64) {
    let mut above = meta.theme;
    above.label_loc = LabelLoc::AboveLeft;
    above.draw_experiment_header(c, pad, f, &meta.cms_label, &meta.lumi_label, &[], size);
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
    let black = Stroke::solid(Color::BLACK, theme.frame_width * c.line_unit());
    let g = dotted_grid(c);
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

    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, None, Some(&black));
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
        grid_to: theme.grid.then_some(f.top),
    }
    .draw(c, pad, &black, &g);

    // Top ticks (inward, no labels)
    let top_tick = theme.x_tick_size * (f.x1 - f.x0) / pad_rect.w * pad_rect.h;
    for t in &xdiv.ticks {
        let x = f.x0 + t.at * (f.x1 - f.x0);
        c.line(x, f.top, x, f.top + top_tick * 0.5f64.powi(t.rank as i32), &black);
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
        grid_to: theme.grid.then_some(f.x1),
    }
    .draw(c, pad, &black, &g);

    // Right ticks (inward, no labels)
    let right_tick = theme.y_tick_size * (f.bottom - f.top) / pad_rect.h * pad_rect.w;
    for t in &ydiv.ticks {
        let y = f.bottom - t.at * (f.bottom - f.top);
        c.line(f.x1, y, f.x1 - right_tick * 0.5f64.powi(t.rank as i32), y, &black);
    }

    if draw_x_labels && !x_title.is_empty() {
        let (tx, align) = match theme.title_align {
            TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
            TitleAlign::End => (f.x1, 32),
        };
        Latex::new(x_title, pix(tx), pix(f.bottom + 54.0), 0.044, theme.font, align).draw(c, pad);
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
    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, None, Some(&black));
}

/// A flexible legend entry supporting dashed/dotted lines, filled bands, markers, and text-only rows.
#[derive(Debug, Clone)]
pub struct LegendItem {
    pub label: String,
    pub fill: Option<(Color, f64)>,
    pub line: Option<(Color, f64, LineStyle)>,
    pub marker: Option<(i32, f64, Color)>,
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
    if items.is_empty() {
        return;
    }
    let pad_x = if theme.legend_frame { 12.0 } else { 6.0 };
    let pad_y = if theme.legend_frame { 9.0 } else { 4.0 };
    let sym_w = 34.0;
    let gap = 10.0;
    let row_h = (text_size * pad.height * 1.48).max(24.0);
    let max_tw = items
        .iter()
        .map(|it| Latex::new(&it.label, 0.0, 0.0, text_size, theme.font, 12).size(pad).width)
        .fold(0.0f64, f64::max);
    let box_w = pad_x + sym_w + gap + max_tw + pad_x;
    let box_h = 2.0 * pad_y + items.len() as f64 * row_h;
    let bx = if right_align { x_anchor - box_w } else { x_anchor };
    if theme.legend_frame {
        let border = Stroke::solid(Color(0.78, 0.78, 0.78), c.line_unit());
        c.rect(bx, y_top, box_w, box_h, Some(Color::WHITE), Some(&border));
    }

    for (i, it) in items.iter().enumerate() {
        let cy = y_top + pad_y + (i as f64 + 0.5) * row_h;
        let sx0 = bx + pad_x;
        let sx1 = sx0 + sym_w;
        let sxm = 0.5 * (sx0 + sx1);
        if let Some((col, alpha)) = it.fill {
            let hh = 0.34 * row_h;
            c.root_box(sx0, cy - hh, sx1, cy + hh, col, alpha);
        }
        if let Some((col, w, style)) = it.line {
            let s = style.stroke(c, col, w);
            c.line(sx0, cy, sx1, cy, &s);
        }
        if let Some((m_style, m_size, col)) = it.marker {
            marker::draw(c, m_style, sxm, cy, m_size, col);
        }
        Latex::new(&it.label, pix(sx1 + gap), pix(cy), text_size, theme.font, 12).draw(c, pad);
    }
}

/// Extract a numeric array from JSON field `key`.
pub fn json_f64_vec(v: &Value, key: &str) -> Result<Vec<f64>, String> {
    let arr = v
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("missing numeric array \"{key}\""))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| x.as_f64().ok_or_else(|| format!("\"{key}\"[{i}] is not a number")))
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
    let lower = if k <= 0.0 { 0.0 } else { invert_beta(k, n - k + 1.0, alpha_half) };
    let upper = if k >= n { 1.0 } else { invert_beta(k + 1.0, n - k, 1.0 - alpha_half) };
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
    "hist2d",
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
        "hist2d" => Some(hist2d::SCHEMA),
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
  "command": "hep-fig limits <limits.json> [--xsec xsec.csv] [--x-title TEXT] [--y-title TEXT] [--dm-title TEXT] [--z-title TEXT] [--lumi-label TEXT] [--out DIR]",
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
        assert!((hi0 - (1.0 - alpha_half.powf(0.1))).abs() < 1e-6, "hi0={hi0}");

        // k = 10, n = 10: lower = (alpha/2)^(1/10)
        let (e1, lo1, hi1) = clopper_pearson(10.0, 10.0);
        assert_eq!(e1, 1.0);
        assert_eq!(hi1, 0.0);
        assert!(((1.0 - lo1) - alpha_half.powf(0.1)).abs() < 1e-6, "lo1={lo1}");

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
        assert!(schema("nonexistent").is_none());
    }
}
