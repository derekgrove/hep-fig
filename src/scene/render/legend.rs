//! Panel legend entry collection, sizing, and automatic placement.

use serde_json::Value;

use crate::plots::{
    compute_header_box_measured, place_unified_legend, LegendPlacement, LineStyle, Meta,
    UnifiedLegend, UnifiedLegendEntry,
};
use crate::render::{Canvas, Color, Pad};
use crate::scene::layout::{header_texts, panel_label_loc};
use crate::scene::spec::{DataErrorMode, HistDraw, HistErrorStyle, LayerKind, PanelSpec};

use super::{default_hatch_color, drawable, map_x, map_y, stack_hatch_alpha, visible, Painter};

/// Collects legend entries from labeled layers, placing data before stacked backgrounds when paired.
pub(super) fn layer_entries(panel: &PanelSpec) -> Vec<UnifiedLegendEntry> {
    let mut layers: Vec<&LayerKind> = panel.layers.iter().map(|layer| &layer.kind).collect();
    let is_stack = |kind: &LayerKind| matches!(kind, LayerKind::HistStack { .. });
    if layers.iter().any(|kind| is_stack(kind)) {
        layers.sort_by_key(|kind| match kind {
            LayerKind::Data { .. } => 0,
            LayerKind::HistStack { .. } => 1,
            _ => 2,
        });
    }
    layers.into_iter().flat_map(entries_of).collect()
}

fn entries_of(kind: &LayerKind) -> Vec<UnifiedLegendEntry> {
    let entry = match kind {
        LayerKind::HistStack {
            series,
            uncertainty,
            ..
        } => {
            // List stacked components top-to-bottom to match their visual order.
            let stacked = series.iter().rev().map(|s| {
                let color = s.line_color.unwrap_or(Color(0.2, 0.2, 0.2));
                UnifiedLegendEntry {
                    fill: Some((s.color, s.alpha)),
                    hatch: s.hatch.clone().map(|pattern| (pattern, color, 0.80)),
                    ..UnifiedLegendEntry::new(&s.label)
                }
            });
            let band = uncertainty.iter().map(|u| UnifiedLegendEntry {
                fill: u.fill.map(|color| (color, u.alpha)),
                hatch: (u.hatch.clone()).map(|pattern| (pattern, u.color, stack_hatch_alpha(u))),
                ..UnifiedLegendEntry::new(&u.label)
            });
            let entries = stacked.chain(band);
            return entries.filter(|e| !e.label.is_empty()).collect();
        }
        LayerKind::Hist {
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
            ..
        } => {
            let entry = UnifiedLegendEntry::new(label);
            let error_color = error_color.unwrap_or(*color);
            match (draw, error_style) {
                (HistDraw::Step, _) => UnifiedLegendEntry {
                    line: (!style.is_none()).then_some((*color, width.max(1.4), *style)),
                    ..entry
                },
                (HistDraw::StepFilled | HistDraw::Bar, _) => UnifiedLegendEntry {
                    fill: Some((*color, *alpha)),
                    hatch: hatch.clone().map(|pattern| (pattern, *color, 0.80)),
                    line: visible(*style, *width).then_some((*color, width.min(2.0), *style)),
                    ..entry
                },
                (HistDraw::None, HistErrorStyle::Hatch) => {
                    entry.with_hatch(error_hatch, error_color, 0.80)
                }
                (HistDraw::None, HistErrorStyle::Band) => entry.with_fill(error_color, 0.30),
                (HistDraw::None, _) => entry,
            }
        }
        LayerKind::Data {
            label,
            color,
            marker,
            marker_size,
            marker_edge,
            error_mode,
            ..
        } => UnifiedLegendEntry {
            marker: marker.map(|style| (style, marker_size.min(1.15), *color)),
            marker_edge: *marker_edge,
            error_bar: *error_mode != DataErrorMode::None,
            ..UnifiedLegendEntry::new(label)
        },
        LayerKind::Curve {
            label,
            color,
            width,
            style,
            marker,
            marker_size,
            marker_edge,
            legend_band_lines,
            legend_fill,
            ..
        } => UnifiedLegendEntry {
            fill: *legend_fill,
            band_lines: *legend_band_lines,
            line: visible(*style, *width).then(|| (*color, width.clamp(1.2, 3.2), *style)),
            marker: marker.map(|style| (style, marker_size.min(1.1), *color)),
            marker_edge: *marker_edge,
            ..UnifiedLegendEntry::new(label)
        },
        LayerKind::Band {
            label,
            color,
            alpha,
            hatch,
            hatch_color,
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
            ..
        } => {
            let hatch_color = hatch_color.unwrap_or_else(|| default_hatch_color(*color));
            let has_edge = visible(*edge_style, *edge_width) && legend_band_lines.is_none();
            let has_center = !center_x.is_empty()
                && !center_y.is_empty()
                && visible(*center_style, *center_width);
            let center_color = center_color.or(*edge_color).unwrap_or(*color);
            UnifiedLegendEntry {
                fill: (*alpha > 0.0).then_some((*color, *alpha)),
                hatch: (hatch.clone()).map(|pattern| (pattern, hatch_color, *hatch_alpha)),
                fill_edge: (edge_color.filter(|_| has_edge))
                    .map(|color| (color, edge_width.clamp(0.9, 2.4))),
                band_lines: *legend_band_lines,
                line: has_center
                    .then(|| (center_color, center_width.clamp(1.2, 3.0), *center_style)),
                ..UnifiedLegendEntry::new(label)
            }
        }
        LayerKind::Contours {
            legend_label,
            color,
            width,
            style,
            ..
        } => {
            let entry = |label| {
                UnifiedLegendEntry::line_entry(label, *color, width.clamp(1.2, 3.0), *style)
            };
            return legend_label.iter().map(entry).collect();
        }
        LayerKind::Bars {
            label,
            color,
            pos_color,
            alpha,
            hatch,
            edge_color,
            ..
        } => {
            let color = pos_color.unwrap_or(*color);
            UnifiedLegendEntry {
                fill: Some((color, *alpha)),
                hatch: hatch.clone().map(|pattern| (pattern, color, 0.80)),
                fill_edge: edge_color.map(|color| (color, 1.2)),
                ..UnifiedLegendEntry::new(label)
            }
        }
        LayerKind::ErrorRows {
            label,
            color,
            marker,
            marker_size,
            ..
        } => UnifiedLegendEntry {
            line: Some((*color, 1.8, LineStyle::Solid)),
            marker: marker.map(|style| (style, marker_size.min(1.1), *color)),
            ..UnifiedLegendEntry::new(label)
        },
        LayerKind::VSpan {
            label,
            color,
            alpha,
            hatch,
            edge_color,
            edge_style,
            ..
        }
        | LayerKind::HSpan {
            label,
            color,
            alpha,
            hatch,
            edge_color,
            edge_style,
            ..
        } => UnifiedLegendEntry {
            fill: Some((*color, *alpha)),
            hatch: (hatch.clone()).map(|pattern| (pattern, default_hatch_color(*color), 0.80)),
            fill_edge: (edge_color.filter(|_| !edge_style.is_none())).map(|color| (color, 1.2)),
            ..UnifiedLegendEntry::new(label)
        },
        LayerKind::Heatmap { .. }
        | LayerKind::VLine { .. }
        | LayerKind::HLine { .. }
        | LayerKind::Arrow { .. }
        | LayerKind::Annotation { .. } => return Vec::new(),
    };
    if entry.label.is_empty() {
        Vec::new()
    } else {
        vec![entry]
    }
}

impl Painter<'_> {
    /// Draws the panel legend inside or outside the frame, clearing `header_bottom` and data obstacles.
    pub(super) fn legend(&mut self, entries: &[UnifiedLegendEntry], header_bottom: f64) {
        let spec = self.panel.legend.clone().unwrap_or_default();
        if entries.is_empty() || spec.placement == LegendPlacement::None {
            return;
        }
        let framed = spec.frame.unwrap_or(self.spec.theme.legend_frame);
        let mut legend = UnifiedLegend::new(entries.to_vec())
            .ncol(spec.ncol)
            .font_size(spec.size.unwrap_or(self.by_kind(0.028, 0.029)))
            .font(self.text.font)
            .frame(framed)
            .bg_color(spec.bg.unwrap_or(Color::WHITE))
            .bg_alpha(spec.alpha.unwrap_or(if framed { 0.96 } else { 0.0 }))
            .border_color(spec.border.unwrap_or(Color(0.78, 0.78, 0.78)))
            .swatch_w(self.by_kind(22.0, 28.0))
            .swatch_h(self.by_kind(11.0, 13.0));
        legend.title = spec.title;

        let meta = self.header_meta();
        let f = self.frames.y1;
        let pad = self.text.pad;
        let header_size = self.by_kind(0.036, 0.042);
        let header = compute_header_box_measured(&f, &pad, &meta, header_bottom, header_size);
        let on_right = meta.theme.label_loc.is_inside_right();
        let beside_header = |room: f64| Some(room).filter(|&room| room > 110.0);
        use LegendPlacement as At;
        let room = match (spec.placement, header) {
            (At::TopRight | At::Auto, Some((_, _, right, _))) if !on_right => {
                beside_header((f.x1 - 10.0) - (right + 6.0))
            }
            (At::TopLeft | At::Auto, Some((left, _, _, _))) if on_right => {
                beside_header((left - 6.0) - (f.x0 + 10.0))
            }
            (At::Anchor(..) | At::OutsideRight | At::None, _) => None,
            _ => Some((self.w - 20.0).max(120.0)),
        };
        let inset = match room {
            Some(room) if legend.measure(pad).0 > room => squeeze(&mut legend, room, pad),
            _ => 14.0,
        };

        let pad_rect = self.pl.pad_rect;
        let obstacles = &self.obstacles;
        let place = |c: &mut Canvas, at: LegendPlacement, legend: &UnifiedLegend| {
            place_unified_legend(
                c,
                &pad,
                &pad_rect,
                &f,
                &meta,
                header_bottom,
                at,
                legend,
                inset,
                obstacles,
            )
        };
        // Add a white backing behind transparent legends when a reference line crosses their bounding box.
        let see_through = !framed && spec.alpha.is_none() && self.cells.is_none();
        if see_through && spec.placement != At::OutsideRight && self.has_reference_lines() {
            let at = match spec.placement {
                At::Auto => At::TopRight,
                at => at,
            };
            // Dry-run placement on a scratch canvas to obtain the resolved bounding rectangle.
            let placed = place(&mut Canvas::new(1.0, 1.0, 1.0), at, &legend);
            if placed.is_some_and(|(_, rect)| self.reference_line_crosses(rect)) {
                legend = legend.bg_color(Color::WHITE).bg_alpha(0.92);
            }
        }
        place(self.c, spec.placement, &legend);
    }

    /// Builds lightweight [`Meta`] metadata carrying header text and theme for legend placement.
    fn header_meta(&self) -> Meta {
        let mut meta = Meta::from_json(&Value::Null, "", "", false);
        meta.theme = self.spec.theme;
        meta.theme.label_loc = panel_label_loc(self.spec, self.panel);
        if self.pl.show_header {
            let (stamp, lumi, extra_lines) = header_texts(self.spec, self.panel);
            meta.cms_label = stamp.to_string();
            meta.lumi_label = lumi.to_string();
            meta.extra_lines = extra_lines.to_vec();
        } else {
            meta.cms_label.clear();
        }
        meta
    }

    fn has_reference_lines(&self) -> bool {
        (self.panel.layers.iter())
            .any(|l| matches!(l.kind, LayerKind::VLine { .. } | LayerKind::HLine { .. }))
    }

    /// Returns `true` if any vertical or horizontal reference line intersects `rect` (with a 2 px margin).
    fn reference_line_crosses(&self, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> bool {
        self.panel.layers.iter().any(|layer| {
            let f = self.frames.of(&layer.kind);
            match layer.kind {
                LayerKind::VLine {
                    x, style, width, ..
                } => {
                    let px = map_x(x, &f);
                    visible(style, width)
                        && drawable((x, 1.0), &f)
                        && px >= x0 - 2.0
                        && px <= x1 + 2.0
                }
                LayerKind::HLine {
                    y, style, width, ..
                } => {
                    let py = map_y(y, &f);
                    visible(style, width)
                        && drawable((1.0, y), &f)
                        && py >= y0 - 2.0
                        && py <= y1 + 2.0
                }
                _ => false,
            }
        })
    }
}

/// Shrinks legend spacing and font size (down to a legible minimum) to fit within `room` pixels,
/// returning the adjusted frame inset.
fn squeeze(legend: &mut UnifiedLegend, room: f64, pad: Pad) -> f64 {
    let has_columns = legend.ncol > 1;
    if has_columns {
        legend.col_gap = 11.0;
    }
    legend.swatch_w = legend.swatch_w.min(22.0);
    legend.swatch_gap = legend.swatch_gap.min(6.0);
    let size = legend.font_size;
    let smallest = (size * 0.72).max(0.017);
    let mut width = legend.measure(pad).0;
    for step in 1..=14 {
        if width <= room {
            break;
        }
        let share = 1.0 - (step as f64 / 14.0) * (1.0 - smallest / size);
        legend.font_size = (size * share).max(smallest);
        if step >= 8 && has_columns {
            legend.col_gap = 8.0;
        }
        width = legend.measure(pad).0;
    }
    if width > room && width <= room + 3.0 {
        8.0
    } else {
        10.0
    }
}
