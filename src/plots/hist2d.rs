//! Continuous 2D binned density / Dalitz / phase-space heatmap (`hep-fig hist2d`).
//!
//! Draws a continuous-axis 2D histogram (`x_edges`, `y_edges`, `values[iy][ix]`) with linear or
//! logarithmic colour scale (`viridis`, `bird`, `plasma`, `rdbu`), optional zero-bin masking for
//! Dalitz/kinematic boundaries, colour bar, optional overlaid 1D contours/curves, and full
//! cross-experiment styling (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).

use std::path::Path;

use serde_json::Value;

use crate::render::pad::PadRect;
use crate::render::palette;
use crate::render::zaxis::{gradient, viridis, PaletteAxis};
use crate::render::{Canvas, Color};

use super::{
    draw_axes_and_titles, draw_legend_box, draw_meta_header, json_f64_vec, redraw_frame_ticks, LegendItem, LineStyle,
    Meta, H, W,
};

pub const SCHEMA: &str = r##"{
  "command": "hep-fig hist2d <spec.json> [--experiment cms|atlas|lhcb|alice|dune|none] [--status TEXT] --out <file>",
  "fields": {
    "x_edges": "number[] — strictly increasing x bin edges (nx + 1)",
    "y_edges": "number[] — strictly increasing y bin edges (ny + 1)",
    "values": "number[][] — 2D bin contents values[iy][ix] ordered bottom-to-top (ny rows of length nx)",
    "palette": "viridis (default) | bird | plasma | rdbu",
    "log_z": "bool (default: false) — logarithmic colour scale",
    "z_range": "[min, max] (optional)",
    "z_title": "string (default: Events)",
    "mask_zeros": "bool (default: true) — render <= 0 bins white (ideal for Dalitz / kinematic boundaries)",
    "overlays": [{
      "label": "string (optional)",
      "x": "number[]", "y": "number[]",
      "color": "#RRGGBB (optional; default #FFFFFF or #000000)",
      "style": "solid | dashed | dotted (default: dashed)"
    }],
    "experiment": "cms | atlas | lhcb | alice | dune | none",
    "status": "string (e.g. Preliminary, Simulation)",
    "label_loc": "0..5 or above | top-left | top-right | atlas",
    "extra_lines": "string[] (optional annotations)",
    "x_title": "string", "y_title": "string", "log_x": "bool", "log_y": "bool",
    "x_range": "[min, max]", "y_range": "[min, max]", "lumi_label": "string"
  }
}"##;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hist2dPalette {
    Viridis,
    Bird,
    Plasma,
    RdBu,
}

#[derive(Debug, Clone)]
pub struct Hist2dOverlay {
    pub label: String,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub color: Color,
    pub style: LineStyle,
}

#[derive(Debug, Clone)]
pub struct Hist2dSpec {
    pub meta: Meta,
    pub x_edges: Vec<f64>,
    pub y_edges: Vec<f64>,
    pub values: Vec<Vec<f64>>,
    pub palette: Hist2dPalette,
    pub log_z: bool,
    pub z_range: Option<(f64, f64)>,
    pub z_title: String,
    pub mask_zeros: bool,
    pub overlays: Vec<Hist2dOverlay>,
}

impl Hist2dSpec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let meta = Meta::from_json(&v, "x", "y", false);
        let x_edges = json_f64_vec(&v, "x_edges")?;
        let y_edges = json_f64_vec(&v, "y_edges")?;
        if x_edges.len() < 2
            || x_edges.windows(2).any(|w| w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater))
        {
            return Err("\"x_edges\" must be strictly increasing with >= 2 values".into());
        }
        if y_edges.len() < 2
            || y_edges.windows(2).any(|w| w[1].partial_cmp(&w[0]) != Some(std::cmp::Ordering::Greater))
        {
            return Err("\"y_edges\" must be strictly increasing with >= 2 values".into());
        }
        let (nx, ny) = (x_edges.len() - 1, y_edges.len() - 1);
        let rows_v = v.get("values").and_then(Value::as_array).ok_or("missing 2D array \"values\"")?;
        if rows_v.len() != ny {
            return Err(format!("\"values\" has {} rows, expected {ny} to match y_edges", rows_v.len()));
        }
        let mut values = Vec::with_capacity(ny);
        for (iy, row) in rows_v.iter().enumerate() {
            let arr = row.as_array().ok_or_else(|| format!("values[{iy}] is not an array"))?;
            if arr.len() != nx {
                return Err(format!("values[{iy}] has {} columns, expected {nx} to match x_edges", arr.len()));
            }
            let nums: Result<Vec<f64>, String> = arr
                .iter()
                .enumerate()
                .map(|(ix, x)| x.as_f64().ok_or_else(|| format!("values[{iy}][{ix}] is not a number")))
                .collect();
            values.push(nums?);
        }
        let pal = match v.get("palette").and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref() {
            Some("bird" | "kbird") => Hist2dPalette::Bird,
            Some("plasma") => Hist2dPalette::Plasma,
            Some("rdbu") => Hist2dPalette::RdBu,
            _ => Hist2dPalette::Viridis,
        };
        let log_z = v.get("log_z").and_then(Value::as_bool).unwrap_or(false);
        let z_range = v.get("z_range").and_then(Value::as_array).and_then(|a| {
            let (lo, hi) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
            (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
        });
        let z_title = v.get("z_title").and_then(Value::as_str).unwrap_or("Events").to_string();
        let mask_zeros = v.get("mask_zeros").and_then(Value::as_bool).unwrap_or(true);

        let mut overlays = Vec::new();
        if let Some(arr) = v.get("overlays").and_then(Value::as_array) {
            for (i, item) in arr.iter().enumerate() {
                let x = json_f64_vec(item, "x")?;
                let y = json_f64_vec(item, "y")?;
                if x.len() < 2 || x.len() != y.len() {
                    return Err(format!("overlays[{i}] x/y length mismatch"));
                }
                let label = item.get("label").and_then(Value::as_str).unwrap_or("").to_string();
                let color = item
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(Color::hex)
                    .unwrap_or(Color::BLACK);
                let style = LineStyle::parse(item.get("style").and_then(Value::as_str), LineStyle::Dashed);
                overlays.push(Hist2dOverlay { label, x, y, color, style });
            }
        }

        Ok(Hist2dSpec { meta, x_edges, y_edges, values, palette: pal, log_z, z_range, z_title, mask_zeros, overlays })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn plasma_palette() -> Vec<Color> {
    let stops = [0.0, 0.25, 0.50, 0.75, 1.0];
    let r = [0.050, 0.494, 0.798, 0.973, 0.940];
    let g = [0.030, 0.012, 0.280, 0.584, 0.975];
    let b = [0.528, 0.658, 0.470, 0.251, 0.131];
    gradient(&stops, &r, &g, &b, 255)
}

fn rdbu_palette() -> Vec<Color> {
    let stops = [0.0, 0.25, 0.5, 0.75, 1.0];
    let r = [0.129, 0.404, 0.985, 0.937, 0.698];
    let g = [0.400, 0.663, 0.985, 0.541, 0.094];
    let b = [0.675, 0.812, 0.985, 0.384, 0.169];
    gradient(&stops, &r, &g, &b, 255)
}

/// Render a continuous 2D density / Dalitz histogram heatmap with colour bar.
pub fn draw(spec: &Hist2dSpec) -> Result<Canvas, String> {
    let w = W + 60.0;
    let pt = 566.929_133_858_267_7 / w;
    let mut c = Canvas::new(w, H, pt);
    c.set_page((w * pt).ceil(), (H * pt).ceil());
    let pad_rect = PadRect::canvas(w, H);
    let pad = pad_rect.text();
    let theme = spec.meta.theme;

    let (xmin, xmax) = spec.meta.x_range.unwrap_or((spec.x_edges[0], *spec.x_edges.last().unwrap()));
    let (ymin, ymax) = spec.meta.y_range.unwrap_or((spec.y_edges[0], *spec.y_edges.last().unwrap()));

    let colors = match spec.palette {
        Hist2dPalette::Viridis => viridis(),
        Hist2dPalette::Bird => (0..palette::NCOLORS).map(palette::bird).collect(),
        Hist2dPalette::Plasma => plasma_palette(),
        Hist2dPalette::RdBu => rdbu_palette(),
    };
    let (zmin, zmax) = spec.z_range.unwrap_or_else(|| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for row in &spec.values {
            for &z in row {
                if z.is_finite() && (!spec.log_z || z > 0.0) && (!spec.mask_zeros || z > 0.0) {
                    lo = lo.min(z);
                    hi = hi.max(z);
                }
            }
        }
        if !lo.is_finite() || !hi.is_finite() {
            return if spec.log_z { (1.0, 100.0) } else { (0.0, 1.0) };
        }
        if spec.log_z {
            (lo.max(1e-6), hi.max(lo * 10.0))
        } else {
            (if spec.palette == Hist2dPalette::RdBu { -lo.abs().max(hi.abs()) } else { 0.0f64.min(lo) }, hi.max(lo + 1.0))
        }
    });

    let mut f = pad_rect.frame(0.135, 0.175, 0.13, 0.08, xmin, xmax, ymin, ymax);
    f.logx = spec.meta.log_x;
    f.logy = spec.meta.log_y;

    c.rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, Some(Color::WHITE), None);
    let mut axes_theme = theme;
    axes_theme.grid = false;
    draw_axes_and_titles(&mut c, &pad, &pad_rect, &f, &spec.meta.x_title, &spec.meta.y_title, true, axes_theme);

    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);
    let log_lo = zmin.max(1e-12).log10();
    let log_hi = zmax.max(zmin * 1.01).log10();
    for (iy, row) in spec.values.iter().enumerate() {
        let y0 = f.py(f.uy(spec.y_edges[iy]));
        let y1 = f.py(f.uy(spec.y_edges[iy + 1]));
        for (ix, &z) in row.iter().enumerate() {
            if !z.is_finite() || (spec.mask_zeros && z <= 0.0) || (spec.log_z && z <= 0.0) {
                continue;
            }
            let t = if spec.log_z {
                ((z.clamp(zmin, zmax).log10() - log_lo) / (log_hi - log_lo)).clamp(0.0, 1.0)
            } else {
                ((z.clamp(zmin, zmax) - zmin) / (zmax - zmin)).clamp(0.0, 1.0)
            };
            let idx = ((t * (colors.len() - 1) as f64).round() as usize).min(colors.len() - 1);
            let x0 = f.px(f.ux(spec.x_edges[ix]));
            let x1 = f.px(f.ux(spec.x_edges[ix + 1]));
            c.root_box(x0, y1, x1, y0, colors[idx], 1.0);
        }
    }

    for ov in &spec.overlays {
        let pts: Vec<(f64, f64)> =
            ov.x.iter().zip(&ov.y).map(|(&x, &y)| (f.px(f.ux(x)), f.py(f.uy(y)))).collect();
        let pen = ov.style.stroke(&c, ov.color, 2.2);
        c.polyline(&pts, &pen);
    }
    c.end_clip();

    redraw_frame_ticks(&mut c, &pad_rect, &f, axes_theme);
    let header_bot = draw_meta_header(&mut c, &pad, &f, &spec.meta, 0.042);

    // Optional legend if any overlay has a label
    let leg_items: Vec<LegendItem> = spec
        .overlays
        .iter()
        .filter(|o| !o.label.is_empty())
        .map(|o| LegendItem { label: o.label.clone(), fill: None, line: Some((o.color, 2.2, o.style)), marker: None })
        .collect();
    if !leg_items.is_empty() {
        let ly = if theme.label_loc.is_inside_right() { header_bot + 6.0 } else { f.top + 16.0 };
        draw_legend_box(&mut c, &pad, &leg_items, f.x1 - 18.0, ly, true, 0.031, theme);
    }

    // Colour bar
    let (px1, px2) = (f.x1 + 14.0, f.x1 + 42.0);
    PaletteAxis {
        x1: px1,
        x2: px2,
        bottom: f.bottom,
        top: f.top,
        canvas: (w, H),
        colors: &colors,
        ndivz: 50,
        hmin: zmin,
        hmax: zmax,
        log: spec.log_z,
        label_size: 0.034,
        label_offset: 0.008,
        font: theme.font,
        tick_size: 0.024,
        title: &spec.z_title,
        title_size: 0.038,
        title_offset: 1.55,
    }
    .draw(&mut c, &pad);

    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_atlas_hist2d_with_masked_zeros() {
        let json = r##"{
            "experiment": "atlas",
            "status": "Simulation Preliminary",
            "lumi_label": "#sqrt{s} = 13 TeV",
            "x_title": "m^{2}(K#pi) [GeV^{2}]",
            "y_title": "m^{2}(#pi#pi) [GeV^{2}]",
            "z_title": "Candidates",
            "x_edges": [0.0, 1.0, 2.0, 3.0],
            "y_edges": [0.0, 1.0, 2.0],
            "values": [
                [0.0, 12.0, 25.0],
                [5.0, 40.0, 0.0]
            ]
        }"##;
        let spec = Hist2dSpec::from_json(json).unwrap();
        let svg = draw(&spec).unwrap().svg();
        assert!(!svg.contains("NaN") && svg.contains("ATLAS") && svg.contains("Simulation Preliminary"));
    }
}
