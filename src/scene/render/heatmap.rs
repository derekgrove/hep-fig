//! Heatmap grid preparation, color mapping, raster/vector cell rendering, and color bars.

use crate::plots::binning::bin_centers;
use crate::plots::cmap::{
    color_index_for, luminance, quantize_colors, resolve_palette_colors, RasterMode,
};
use crate::render::axis::{self, format_g};
use crate::render::contour::{delaunay_to_grid, RegularGrid};
use crate::render::pad::Frame;
use crate::render::zaxis::{PaletteAxis, PaletteOptions};
use crate::render::Color;
use crate::scene::layout::tick_outward_px;
use crate::scene::spec::{ColorbarSpec, LayerKind, PanelSpec};

use super::ranges::{shown, Extent};
use super::text::{format_num, TextStyle};
use super::{map_x, map_y, Painter};

/// Extracts or Delaunay-interpolates the shared grid from the first heatmap layer in `panel`.
pub(super) fn cells(panel: &PanelSpec, f: &Frame) -> Result<Option<RegularGrid>, String> {
    for layer in &panel.layers {
        let LayerKind::Heatmap {
            x_edges,
            y_edges,
            values,
            scatter,
            nx,
            ny,
            delaunay_log_z,
            ..
        } = &layer.kind
        else {
            continue;
        };
        if !scatter.is_empty() {
            let log_z = delaunay_log_z
                .unwrap_or_else(|| panel.colorbar.as_ref().is_some_and(|bar| bar.log_z));
            let (x, y) = ((f.xmin, f.xmax), (f.ymin, f.ymax));
            return delaunay_to_grid(scatter, *nx, *ny, Some(x), Some(y), log_z).map(Some);
        }
        let (rows, columns) = (values.len(), values.first().map_or(0, Vec::len));
        if columns == 0 {
            continue;
        }
        let edges = |given: &Option<Vec<f64>>, n: usize| -> Vec<f64> {
            (given.clone()).unwrap_or_else(|| (0..=n).map(|i| i as f64).collect())
        };
        let (x_edges, y_edges) = (edges(x_edges, columns), edges(y_edges, rows));
        if x_edges.len() != columns + 1 || y_edges.len() != rows + 1 {
            return Err(format!(
                "heatmap grid ({rows}x{columns}) does not match x_edges ({}) / y_edges ({})",
                x_edges.len(),
                y_edges.len()
            ));
        }
        return Ok(Some(RegularGrid {
            x_centers: bin_centers(&x_edges),
            y_centers: bin_centers(&y_edges),
            x_edges,
            y_edges,
            values: values.clone(),
        }));
    }
    Ok(None)
}

/// Resolved z-axis color palette and normalization for a panel.
pub(super) struct ColorScale {
    bar: ColorbarSpec,
    colors: Vec<Color>,
    /// Number of discrete color-bar divisions.
    steps: i32,
    z: (f64, f64),
    /// Whether z values map logarithmically.
    log_z: (f64, f64),
}

impl ColorScale {
    /// Builds a color scale for the panel, or `None` if neither heatmap cells nor an explicit colorbar z-range exist.
    pub fn of(panel: &PanelSpec, cells: Option<&RegularGrid>) -> Option<Self> {
        let mut bar = panel.colorbar.clone().unwrap_or_default();
        // A single contour level defines no interval.
        bar.z_levels = bar.z_levels.filter(|levels| levels.len() >= 2);
        if cells.is_none() && !(bar.show && bar.z_range.is_some()) {
            return None;
        }
        let palette = resolve_palette_colors(bar.palette, bar.palette_reversed, &bar.custom_stops);
        let intervals = |levels: &Vec<f64>| (levels.len() - 1).max(2);
        let (colors, steps) = match bar.z_levels.as_ref().map(intervals).or(bar.n_levels) {
            Some(n) => (quantize_colors(&palette, n), n as i32),
            None => (palette, 255),
        };

        let (lo, hi) = match (&bar.z_range, &bar.z_levels) {
            (Some(range), _) => *range,
            (None, Some(levels)) => (levels[0], levels[levels.len() - 1]),
            (None, None) => {
                let mut seen = Extent::new();
                seen.extend(cells.iter().flat_map(|cells| &cells.values).flatten());
                fitted_z(&seen, &bar)
            }
        };
        let z = if bar.log_z {
            shown((lo, hi), true)
        } else {
            (lo, if hi > lo { hi } else { lo + 1.0 })
        };
        Some(Self {
            log_z: (z.0.log10(), z.1.log10()),
            bar,
            colors,
            steps,
            z,
        })
    }

    /// Maps cell value `z` to a color, returning `None` for masked or non-finite cells.
    fn index_of(&self, z: f64, mask_zeros: bool) -> Option<usize> {
        let log = self.bar.log_z;
        if !z.is_finite() || ((mask_zeros || log) && z <= 0.0) {
            return None;
        }
        Some(color_index_for(
            z,
            self.z.0,
            self.z.1,
            log,
            self.log_z.0,
            self.log_z.1,
            self.bar.z_levels.as_deref(),
            self.colors.len(),
        ))
    }
}

/// Computes an automatic z-axis range from `seen` (symmetrized around 0 for diverging palettes).
fn fitted_z(seen: &Extent, bar: &ColorbarSpec) -> (f64, f64) {
    let (lo, hi) = (seen.min, seen.max);
    if seen.is_empty() {
        (if bar.log_z { 0.1 } else { 0.0 }, 1.0)
    } else if bar.log_z {
        let least = if seen.min_pos.is_finite() {
            seen.min_pos
        } else {
            1e-3
        };
        (least, hi)
    } else if bar.palette.is_diverging() && lo < 0.0 && hi > 0.0 {
        let reach = hi.max(-lo);
        (-reach, reach)
    } else if hi - lo < 1e-12 {
        (lo - 0.5, hi + 0.5)
    } else {
        (lo, hi)
    }
}

/// Pixel span of a single heatmap column or row.
struct Span {
    from: f64,
    to: f64,
    /// Returns `true` if a log axis cannot represent any part of this span.
    hidden: bool,
}

fn spans(edges: &[f64], log: bool, to_pixel: impl Fn(f64) -> f64) -> Vec<Span> {
    let span = |edge: &[f64]| Span {
        from: to_pixel(edge[0]),
        to: to_pixel(edge[1]),
        hidden: log && edge[1] <= 0.0,
    };
    edges.windows(2).map(span).collect()
}

impl Painter<'_> {
    pub(super) fn heatmap(&mut self, f: &Frame, kind: &LayerKind) -> Result<(), String> {
        let LayerKind::Heatmap {
            mask_zeros,
            clip_polygon,
            rasterize,
            annotate,
            fmt,
            text_size,
            ..
        } = kind
        else {
            return Ok(());
        };
        let (Some(cells), Some(scale)) = (self.cells, self.scale) else {
            return Ok(());
        };
        let columns = spans(&cells.x_edges, f.logx, |x| map_x(x, f));
        let rows = spans(&cells.y_edges, f.logy, |y| map_y(y, f));
        let color_of = |z: f64| scale.index_of(z, *mask_zeros);

        let clip = clip_polygon.as_ref().filter(|ring| ring.len() >= 3);
        if let Some(ring) = clip {
            let ring: Vec<_> = (ring.iter())
                .map(|&(x, y)| (map_x(x, f), map_y(y, f)))
                .collect();
            self.c.begin_clip_polygon(&ring);
        }
        let n_cells = columns.len().saturating_mul(rows.len());
        let raster = match rasterize {
            RasterMode::Always => true,
            RasterMode::Never => false,
            RasterMode::Auto => n_cells > 2500,
        };
        // Resolve per-row cell colors; short rows leave trailing cells empty.
        let painted = cells.values.iter().zip(&rows).filter(|(_, y)| !y.hidden);
        let painted = painted.map(|(row, y)| {
            let color = |(&z, x): (&f64, &Span)| color_of(z).filter(|_| !x.hidden);
            let colors: Vec<_> = row.iter().zip(&columns).map(color).collect();
            (y, colors)
        });
        if raster {
            self.raster_cells(f, &columns, rows.len(), painted)?;
        } else {
            for (y, colors) in painted {
                // Merge adjacent same-colored cells into single rectangles.
                let mut start = 0;
                for run in colors.chunk_by(|a, b| a == b) {
                    let end = start + run.len();
                    if let Some(color) = run[0] {
                        let (x0, x1) = (columns[start].from, columns[end - 1].to);
                        (self.c).root_box(x0, y.to, x1, y.from, scale.colors[color], 1.0);
                    }
                    start = end;
                }
            }
        }

        if *annotate && n_cells <= 400 {
            let cell_w = (f.x1 - f.x0) / columns.len() as f64;
            let cell_h = (f.bottom - f.top) / rows.len() as f64;
            let size = text_size.unwrap_or_else(|| {
                ((cell_h.min(cell_w * 0.48) * 0.42) / self.em()).clamp(0.015, 0.032)
            });
            for (row, y) in cells.values.iter().zip(&rows) {
                for (&z, x) in row.iter().zip(&columns) {
                    let Some(color) = color_of(z) else { continue };
                    let is_dark = luminance(scale.colors[color]) < 0.48;
                    let color = if is_dark { Color::WHITE } else { Color::BLACK };
                    let center = (0.5 * (x.from + x.to), 0.5 * (y.from + y.to));
                    self.write(&format_num(z, fmt), center, TextStyle::new(size, 22, color));
                }
            }
        }
        if clip.is_some() {
            self.c.end_clip();
        }
        Ok(())
    }

    /// Rasterizes heatmap cells into a single embedded PNG layer to keep dense plots compact.
    fn raster_cells<'s>(
        &mut self,
        f: &Frame,
        columns: &[Span],
        n_rows: usize,
        painted: impl Iterator<Item = (&'s Span, Vec<Option<usize>>)>,
    ) -> Result<(), String> {
        let Some(scale) = self.scale else {
            return Ok(());
        };
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let rgba = |c: &Color| [byte(c.0), byte(c.1), byte(c.2), 255];
        let colors: Vec<[u8; 4]> = scale.colors.iter().map(rgba).collect();

        let pixels = |size: f64, cells: usize, most: usize| {
            ((size * 1.5).round() as usize).clamp(cells.min(most), most)
        };
        let width = pixels(self.w, columns.len(), 1200);
        let height = pixels(self.h, n_rows, 1000);
        // Map pixel span [from, to] over `size` to image pixel index range in `0..n`.
        let touched = |from: f64, to: f64, size: f64, n: usize| {
            let at = |v: f64| (v / size * n as f64).clamp(0.0, n as f64);
            at(from).floor() as usize..at(to).ceil() as usize
        };
        let columns: Vec<_> = (columns.iter())
            .map(|x| touched(x.from - f.x0, x.to - f.x0, self.w, width))
            .collect();
        let mut image = vec![0u8; width * height * 4];
        for (y, row) in painted {
            for r in touched(y.to - f.top, y.from - f.top, self.h, height) {
                for (color, columns) in row.iter().zip(&columns) {
                    let Some(color) = color else { continue };
                    for col in columns.clone() {
                        let at = (r * width + col) * 4;
                        image[at..at + 4].copy_from_slice(&colors[*color]);
                    }
                }
            }
        }
        let (w, h) = (width as u32, height as u32);
        (self.c).raster_rgba(f.x0, f.top, self.w, self.h, w, h, &image)
    }

    /// Draws the color bar to the right of the panel frame.
    pub(super) fn colorbar(&mut self) {
        let (Some(scale), Some((x1, x2))) = (self.scale, self.pl.colorbar_x) else {
            return;
        };
        let f = self.frames.y1;
        let (bar, (zmin, zmax)) = (&scale.bar, scale.z);
        let canvas = (self.c.width(), self.c.height());
        let label_size = self.by_kind(0.032, 0.034);
        let title_size = self.by_kind(0.036, 0.038);
        let levels = bar.z_levels.as_deref();

        // Position the color-bar title clear of the widest tick label at any canvas width.
        let labels: Vec<String> = match levels {
            Some(levels) => levels.iter().map(|&z| format_g(z, 5)).collect(),
            None => {
                let divisions = if bar.log_z {
                    axis::log(zmin, zmax, 10, (f.bottom - f.top) / canvas.1.max(1.0))
                } else {
                    axis::linear(zmin, zmax, 510)
                };
                divisions.labels.into_iter().map(|l| l.text).collect()
            }
        };
        let widest = self.text.widest(&labels, label_size);
        let distance = (widest + 26.0).max(54.0) + tick_outward_px(bar.tick_dir, 9.0);
        let distance = distance.min((canvas.0 - x2 - 14.0).max(54.0));
        let axis = PaletteAxis {
            x1,
            x2,
            bottom: f.bottom,
            top: f.top,
            canvas,
            colors: &scale.colors,
            ndivz: scale.steps,
            hmin: zmin,
            hmax: zmax,
            log: bar.log_z,
            label_size,
            label_offset: 0.006,
            font: self.text.font,
            tick_size: 0.022,
            title: &bar.title,
            title_size,
            title_offset: distance / (1.6 * title_size * canvas.0.max(1.0)),
        };
        let options = PaletteOptions::new()
            .reversed(bar.reversed)
            .tick_dir(bar.tick_dir);
        match levels {
            Some(levels) => axis.draw_discrete_levels(self.c, &self.text.pad, levels, options),
            None => axis.draw_with_options(self.c, &self.text.pad, options),
        }
    }
}
