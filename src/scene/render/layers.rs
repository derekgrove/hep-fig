//! Per-layer [`Painter`] rendering methods and legend-obstacle registration.

use std::fmt::Write as _;

use crate::plots::cmap::luminance;
use crate::plots::{Annotation, AnnotationCoords};
use crate::render::axis::pixel;
use crate::render::contour::{contour_label_placement, extract_contours, ContourPolyline};
use crate::render::pad::{Frame, PadRect};
use crate::render::Color;
use crate::scene::spec::{ArrowTextPos, LayerKind};

use super::ranges::Extent;
use super::text::{format_num, rounded_box, TextBox, TextStyle};
use super::{
    default_hatch_color, drawable, map_x, map_y, visible, Hatch, Marker, Painter, Points, Rect,
};

fn to_pixels(points: impl Iterator<Item = (f64, f64)>, f: &Frame) -> Points {
    points.map(|(x, y)| (map_x(x, f), map_y(y, f))).collect()
}

/// Encodes closed polygon rings as a single SVG path string.
fn rings_path(rings: &[Points]) -> String {
    let mut path = String::new();
    for ring in rings {
        let mut command = 'M';
        for (x, y) in ring.iter().filter(|(x, y)| x.is_finite() && y.is_finite()) {
            let _ = write!(path, "{command}{x:.3} {y:.3}");
            command = 'L';
        }
        if command == 'L' {
            path.push('Z');
        }
    }
    path
}

impl Painter<'_> {
    pub(super) fn layer(&mut self, kind: &LayerKind) -> Result<(), String> {
        let f = &self.frames.of(kind);
        match kind {
            LayerKind::HistStack { .. } => self.hist_stack(f, kind),
            LayerKind::Hist { .. } => self.hist(f, kind),
            LayerKind::Data { .. } => self.data(f, kind),
            LayerKind::Curve { .. } => self.curve(f, kind),
            LayerKind::Band { .. } => self.band(f, kind),
            LayerKind::Contours { .. } => self.contours(f, kind),
            LayerKind::Bars { .. } => self.bars(f, kind),
            LayerKind::ErrorRows { .. } => self.error_rows(f, kind),
            LayerKind::VSpan { .. } => self.vspan(f, kind),
            LayerKind::HSpan { .. } => {
                self.strip(f, kind);
            }
            LayerKind::VLine { .. } => self.vline(f, kind),
            LayerKind::HLine { .. } => self.hline(f, kind),
            LayerKind::Arrow { .. } => self.arrow(f, kind),
            LayerKind::Annotation { .. } => self.annotation(f, kind),
            LayerKind::Heatmap { .. } => {
                self.heatmap(f, kind)?;
                if self.panel.grid.over_heatmap && !self.has_grid_on_heatmap {
                    self.grid_lines(true);
                    self.has_grid_on_heatmap = true;
                }
            }
        }
        Ok(())
    }

    /// Fills a rectangle with translucent color and optional vector hatch overlay.
    pub(super) fn fill_box(
        &mut self,
        rect: Rect,
        fill: Option<(Color, f64)>,
        hatch: Option<Hatch>,
    ) {
        let (x0, y0, x1, y1) = rect;
        if let Some((color, alpha)) = fill {
            self.c.root_box(x0, y0, x1, y1, color, alpha);
        }
        if let Some(h) = hatch {
            let width = h.width * self.c.line_unit();
            (self.c).hatch_rect(
                x0,
                y0,
                x1 - x0,
                y1 - y0,
                h.pattern,
                h.color,
                width,
                h.spacing,
                h.alpha,
            );
        }
    }

    /// Registers a rectangle as an obstacle avoided by auto-placed legends.
    pub(super) fn avoid(&mut self, (x0, y0, x1, y1): Rect, weight: f64) {
        self.obstacles.push_rect(x0, y0, x1, y1, weight);
    }

    /// Draws a marker immediately if clipped, or defers unclipped markers until clipping ends.
    pub(super) fn mark(&mut self, marker: Marker, at: (f64, f64), clipped: bool) {
        if clipped {
            marker.draw(self.c, at);
        } else {
            self.unclipped_markers.push((marker, at));
        }
    }

    fn curve(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::Curve {
            segments,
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
            ..
        } = kind
        else {
            return;
        };
        let line = style.stroke(self.c, *color, *width).with_alpha(*alpha);
        let line = if *round { line.round() } else { line };
        let glow_width = glow_width.unwrap_or((width * 2.6).max(width + 3.0));
        let glow = self.pen(*color, glow_width).round();
        let marker = marker.map(|style| Marker(style, *marker_size, *color, *marker_edge));
        let clipped = clip_markers.unwrap_or(true);

        let runs = segments
            .iter()
            .flat_map(|points| points.split(|&point| !drawable(point, f)));
        for run in runs {
            let points = to_pixels(run.iter().copied(), f);
            let has_line = visible(*style, *width) && points.len() >= 2;
            if has_line {
                if let Some(alpha) = *glow_alpha {
                    let glow = glow.clone().with_alpha(alpha);
                    self.c.polyline_styled(&points, glow);
                }
                self.c.polyline_styled(&points, line.clone());
            }
            if let Some(marker) = marker {
                for (&(x, y), &at) in run.iter().zip(&points) {
                    self.obstacles.push_point(at.0, at.1, 1.0);
                    if clipped || f.contains(f.ux(x), f.uy(y)) {
                        self.mark(marker, at, clipped);
                    }
                }
            }
            if has_line {
                self.obstacles.push_polyline(points, 1.0);
            }
        }
    }

    fn band(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::Band {
            x,
            y_lo,
            y_hi,
            y,
            x_lo,
            x_hi,
            polygons,
            even_odd,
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
            ..
        } = kind
        else {
            return;
        };
        let mut rings: Vec<Points> = Vec::new();
        let mut sides: Vec<Points> = Vec::new();
        for (is_upright, at, lo, hi) in [(true, x, y_lo, y_hi), (false, y, x_lo, x_hi)] {
            if at.len() != lo.len() || at.len() != hi.len() {
                continue;
            }
            let log = if is_upright { f.logx } else { f.logy };
            let point = |at: f64, value: f64| {
                if is_upright {
                    (map_x(at, f), map_y(value, f))
                } else {
                    (map_x(value, f), map_y(at, f))
                }
            };
            let pairs: Vec<_> = (at.iter().zip(lo).zip(hi))
                .map(|((&at, &lo), &hi)| {
                    let usable = at.is_finite() && lo.is_finite() && hi.is_finite();
                    (usable && (!log || at > 0.0)).then(|| (point(at, hi), point(at, lo)))
                })
                .collect();
            for run in pairs.split(Option::is_none).filter(|run| run.len() >= 2) {
                let (upper, lower): (Points, Points) = run.iter().flatten().copied().unzip();
                rings.push(upper.iter().chain(lower.iter().rev()).copied().collect());
                sides.extend([upper, lower]);
            }
        }
        for ring in polygons {
            let points = ring.iter().copied();
            let ring = to_pixels(points.filter(|(x, y)| x.is_finite() && y.is_finite()), f);
            if ring.len() >= 3 {
                rings.push(ring);
            }
        }

        if *alpha > 0.0 {
            let path = rings_path(&rings);
            if !path.is_empty() {
                (self.c).path_alpha(&path, Some((*color, *alpha)), None, *even_odd);
            }
        }
        if let Some(pattern) = hatch {
            let color = hatch_color.unwrap_or_else(|| default_hatch_color(*color));
            let width = hatch_width * self.c.line_unit();
            (self.c).hatch_polygons(
                &rings,
                *even_odd,
                pattern,
                color,
                width,
                *hatch_spacing,
                *hatch_alpha,
            );
        }
        if let Some(color) = edge_color.filter(|_| visible(*edge_style, *edge_width)) {
            let pen = edge_style.stroke(self.c, color, *edge_width).round();
            for side in &sides {
                self.c.polyline_styled(side, pen.clone());
            }
            for ring in rings.iter().rev().take(polygons.len()) {
                self.c.polygon_styled(ring, pen.clone());
            }
        }
        for ring in &rings {
            let (mut lo, mut hi) = (ring[0], ring[0]);
            for (x, y) in ring {
                lo = (lo.0.min(*x), lo.1.min(*y));
                hi = (hi.0.max(*x), hi.1.max(*y));
            }
            self.avoid((lo.0, lo.1, hi.0, hi.1), 0.35);
        }

        if center_x.len() == center_y.len() && visible(*center_style, *center_width) {
            let color = center_color.or(*edge_color).unwrap_or(*color);
            let pen = center_style.stroke(self.c, color, *center_width).round();
            let center = center_x.iter().copied().zip(center_y.iter().copied());
            let points = to_pixels(center.filter(|&point| drawable(point, f)), f);
            self.c.polyline_styled(&points, pen);
            self.obstacles.push_polyline(points, 0.8);
        }
    }

    fn contours(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::Contours {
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
            ..
        } = kind
        else {
            return;
        };
        let (x, y, values) = match (x_centers, y_centers, values, self.cells) {
            (Some(x), Some(y), Some(values), _) => (x, y, values),
            (.., Some(cells)) if *from_heatmap => {
                (&cells.x_centers, &cells.y_centers, &cells.values)
            }
            _ => return,
        };
        let mut levels = levels.clone();
        if levels.is_empty() {
            let mut seen = Extent::new();
            seen.extend(values.iter().flatten());
            if seen.max > seen.min {
                let level = |k: i32| seen.min + (seen.max - seen.min) * k as f64 / 6.0;
                levels.extend((1..=5).map(level));
            }
        }
        let pen = style.stroke(self.c, *color, *width).round();
        for level in levels {
            for contour in extract_contours(x, y, values, level, *smooth) {
                let points = contour.points.iter().copied();
                let points = to_pixels(points.filter(|&point| drawable(point, f)), f);
                self.c.polyline_styled(&points, pen.clone());
                self.obstacles.push_polyline(points, 0.9);
                if *labels {
                    self.contour_label(f, &contour, &format_num(level, label_fmt), *color);
                }
            }
        }
    }

    /// Draws an inline contour level label on a contrasting pill background.
    fn contour_label(&mut self, f: &Frame, contour: &ContourPolyline, text: &str, color: Color) {
        let ranges = ((f.xmin, f.xmax), (f.ymin, f.ymax));
        let Some((x, y, angle)) = contour_label_placement(contour, ranges.0, ranges.1) else {
            return;
        };
        let size = 0.024;
        let extent = self.text.measure(text, size);
        let (w, h) = (extent.width + 7.0, extent.height() + 4.0);
        let (sin, cos) = (
            angle.to_radians().sin().abs(),
            angle.to_radians().cos().abs(),
        );
        // Keep labels at least 4 px inside the frame, or centered if the frame is narrower.
        let kept = |at: f64, from: f64, to: f64, size: f64| {
            let (least, most) = (from + 0.5 * size + 4.0, to - 0.5 * size - 4.0);
            if least <= most {
                at.clamp(least, most)
            } else {
                0.5 * (from + to)
            }
        };
        let px = pixel(kept(map_x(x, f), f.x0, f.x1, w * cos + h * sin));
        let py = pixel(kept(map_y(y, f), f.top, f.bottom, w * sin + h * cos));
        let ground = if luminance(color) > 0.65 {
            (Color(0.10, 0.12, 0.16), 0.78)
        } else {
            (Color::WHITE, 0.88)
        };
        let rect = PadRect {
            x: px - 0.5 * w,
            y: py - 0.5 * h,
            w,
            h,
        };
        self.c.begin_rotate(angle, px, py);
        rounded_box(self.c, rect, 3.0, Some(ground), None);
        self.c.end_group();
        let style = TextStyle::new(size, 22, color).turned(angle);
        self.write(text, (px, py), style);
    }

    /// Fills, hatches, and outlines a span strip across the frame, returning its pixel bounds if visible.
    fn strip(&mut self, f: &Frame, kind: &LayerKind) -> Option<(f64, f64)> {
        let (LayerKind::VSpan {
            x0: a,
            x1: b,
            color,
            alpha,
            hatch,
            edge_color,
            edge_style,
            ..
        }
        | LayerKind::HSpan {
            y0: a,
            y1: b,
            color,
            alpha,
            hatch,
            edge_color,
            edge_style,
            ..
        }) = kind
        else {
            return None;
        };
        let is_upright = matches!(kind, LayerKind::VSpan { .. });
        let (lo, hi) = (a.min(*b), a.max(*b));
        let (log, least, most, p, q) = if is_upright {
            (f.logx, f.x0, f.x1, map_x(lo, f), map_x(hi, f))
        } else {
            (f.logy, f.top, f.bottom, map_y(hi, f), map_y(lo, f))
        };
        let (p, q) = (p.clamp(least, most), q.clamp(least, most));
        let is_seen = q > p + 0.2 && !(log && hi <= 0.0);
        if !is_seen {
            return None;
        }
        let across = |p: f64, q: f64| {
            if is_upright {
                (p, f.top, q, f.bottom)
            } else {
                (f.x0, p, f.x1, q)
            }
        };
        let fill = (*alpha > 0.0).then_some((*color, *alpha));
        let hatch = Hatch::new(hatch, default_hatch_color(*color), 9.0);
        self.fill_box(across(p, q), fill, hatch);
        if let Some(color) = edge_color.filter(|_| !edge_style.is_none()) {
            let pen = edge_style.stroke(self.c, color, 1.3);
            for edge in [p, q] {
                if edge > least + 0.5 && edge < most - 0.5 {
                    let (x0, y0, x1, y1) = across(edge, edge);
                    self.c.line(x0, y0, x1, y1, &pen);
                }
            }
        }
        Some((p, q))
    }

    fn vspan(&mut self, f: &Frame, kind: &LayerKind) {
        let Some((x0, x1)) = self.strip(f, kind) else {
            return;
        };
        if let LayerKind::VSpan {
            text: Some(text),
            text_angle,
            text_size,
            text_color,
            ..
        } = kind
        {
            let style = TextStyle::new(*text_size, 22, *text_color).turned(*text_angle);
            self.strip_label(f, (x0, x1), text, style);
        }
        self.avoid((x0, f.top, x1, f.bottom), 0.5);
    }

    /// Draws `text` centered inside a vertical strip, or on a white pill beside strips too narrow to fit it.
    fn strip_label(&mut self, f: &Frame, (x0, x1): (f64, f64), text: &str, style: TextStyle) {
        let y = 0.5 * (f.top + f.bottom);
        let extent = self.text.measure(text, style.size);
        let (w, h) = (extent.width, extent.height().max(style.size * self.em()));
        if x1 - x0 >= h + 4.0 {
            return self.write(text, (0.5 * (x0 + x1), y), style);
        }
        let label = |style| TextBox {
            text,
            style,
            ground: Some((Color::WHITE, 0.78)),
            border: None,
            radius: 3.0,
        };
        if style.angle.abs() < 1e-6 {
            let (x, left, align) = if x1 + 4.0 + w + 10.0 <= f.x1 {
                (x1 + 4.0, x1 + 4.0, 12)
            } else {
                let right = (x0 - 4.0).max(f.x0 + w + 4.0);
                (right, right - w, 32)
            };
            let style = TextStyle::new(style.size, align, style.color);
            self.text_box(&label(style), (x, y));
            self.avoid((left, y - 0.5 * h, left + w, y + 0.5 * h), 0.8);
        } else {
            let angle = style.angle.to_radians();
            let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
            let half = (0.5 * (w * cos + h * sin), 0.5 * (w * sin + h * cos));
            let right = x1 + 4.0 + half.0 + 2.5;
            let x = if right + half.0 + 2.5 <= f.x1 - 2.0 {
                right
            } else {
                (x0 - 4.0 - half.0 - 2.5).max(f.x0 + half.0 + 2.5 + 2.0)
            };
            self.text_box(&label(style), (x, y));
            let (dx, dy) = (half.0 + 3.0, half.1 + 3.0);
            self.avoid((x - dx, y - dy, x + dx, y + dy), 0.8);
        }
    }

    fn vline(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::VLine {
            x,
            color,
            style,
            width,
            label,
            label_y,
            label_angle,
        } = kind
        else {
            return;
        };
        let u = f.ux(*x);
        if !drawable((*x, 1.0), f) || u < f.ux_min() || u > f.ux_max() {
            return;
        }
        let px = f.px(u);
        if visible(*style, *width) {
            let pen = style.stroke(self.c, *color, *width);
            self.c.line(px, f.top, px, f.bottom, &pen);
        }
        if label.is_empty() {
            return;
        }
        let py = f.bottom - label_y.unwrap_or(0.95).clamp(0.05, 0.98) * self.h;
        // Place the label on whichever side of the strip has more room.
        let is_right = px <= f.x0 + 0.5 * self.w + 1.0;
        let (at, align) = if is_right {
            (px + 7.0, 13)
        } else {
            (px - 7.0, 33)
        };
        let style = TextStyle::new(0.027, align, *color).turned(*label_angle);
        self.write(label, (at, py), style);
        let extent = self.text.measure(label, style.size);
        let left = if is_right { at } else { at - extent.width };
        self.avoid((left, py, left + extent.width, py + extent.height()), 1.5);
    }

    fn hline(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::HLine {
            y,
            color,
            style,
            width,
            label,
            label_x,
            ..
        } = kind
        else {
            return;
        };
        let u = f.uy(*y);
        if !drawable((1.0, *y), f) || u < f.uy_min() || u > f.uy_max() {
            return;
        }
        let py = f.py(u);
        if visible(*style, *width) {
            let pen = style.stroke(self.c, *color, *width);
            self.c.line(f.x0, py, f.x1, py, &pen);
        }
        if label.is_empty() {
            return;
        }
        let share = label_x.unwrap_or(0.98).clamp(0.02, 0.99);
        let align = if share > 0.65 {
            31
        } else if share < 0.35 {
            11
        } else {
            21
        };
        let at = (f.x0 + share * self.w, py - 5.0);
        self.write(label, at, TextStyle::new(0.027, align, *color));
    }

    /// Converts a coordinate pair from data, axes-fraction, or pad-fraction space to canvas pixels.
    fn locate(
        &self,
        f: &Frame,
        size: (f64, f64),
        coords: AnnotationCoords,
        (x, y): (f64, f64),
    ) -> Option<(f64, f64)> {
        match coords {
            AnnotationCoords::Data => {
                let off_scale = (f.logx && x <= 0.0) || (f.logy && y <= 0.0);
                (!off_scale).then(|| (map_x(x, f), map_y(y, f)))
            }
            AnnotationCoords::Axes => Some((f.x0 + x * size.0, f.bottom - y * size.1)),
            AnnotationCoords::Ndc => Some((self.pl.pad_rect.x(x), self.pl.pad_rect.y(y))),
        }
    }

    fn arrow(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::Arrow {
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
        } = kind
        else {
            return;
        };
        let size = (self.w, self.h);
        let start = self.locate(f, size, *coords, (*x1, *y1));
        let end = self.locate(f, size, *coords, (*x2, *y2));
        let (Some((x1, y1)), Some((x2, y2))) = (start, end) else {
            return;
        };
        let head_len = head_len.unwrap_or((width * 4.6).clamp(7.5, 16.0));
        let head_w = head_w.unwrap_or((width * 3.4).clamp(5.5, 13.0));
        let pen = style.stroke(self.c, *color, *width).round();
        (self.c).arrow(x1, y1, x2, y2, pen, head_len, head_w, *both_ends);
        self.obstacles.push_segment((x1, y1), (x2, y2), 1.0);

        let Some(text) = text else { return };
        // Place the arrow caption extending past the arrow tip.
        let (dx, dy) = (x2 - x1, y2 - y1);
        let (rightward, leftward) = (dx > 8.0, dx < -8.0);
        let (x, y, align) = match text_pos {
            ArrowTextPos::Start if rightward => (x1 - 5.0, y1, 32),
            ArrowTextPos::Start if leftward => (x1 + 5.0, y1, 12),
            ArrowTextPos::Start if dy > 0.0 => (x1, y1 - 5.0, 21),
            ArrowTextPos::Start => (x1, y1 + 5.0, 23),
            ArrowTextPos::End if rightward => (x2 + 6.0, y2, 12),
            ArrowTextPos::End if leftward => (x2 - 6.0, y2, 32),
            ArrowTextPos::End => (x2, y2, 22),
            ArrowTextPos::Mid => (0.5 * (x1 + x2), 0.5 * (y1 + y2) - 8.0, 21),
        };
        let text = TextBox {
            text,
            style: TextStyle::new(*text_size, align, *color),
            ground: draw_box.then_some((*box_bg, 0.94)),
            border: box_border.filter(|_| *draw_box),
            radius: 4.0,
        };
        let at = if *draw_box {
            self.moved_inside(&text, (x, y))
        } else {
            (x, y)
        };
        self.text_box(&text, at);
    }

    pub(super) fn annotation(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::Annotation {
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
        } = kind
        else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        let frame_size = (f.x1 - f.x0, f.bottom - f.top);
        let Some(at) = self.locate(f, frame_size, *coords, (*x, *y)) else {
            return;
        };
        let direction = Annotation {
            text: String::new(),
            x: *x,
            y: *y,
            coords: *coords,
            angle: *angle,
            angle_data: *angle_data,
            color: *color,
            size: *size,
            align: *align,
            clip: *clip,
            bg: None,
        };
        let label = TextBox {
            text,
            style: TextStyle::new(*size, *align, *color).turned(direction.resolved_angle(f)),
            ground: bg.map(|color| (color, *bg_alpha)),
            border: *border,
            radius: *rx,
        };
        self.text_box(&label, at);
        let first = text.lines().next().unwrap_or(text);
        let extent = self.text.measure(first, *size);
        let (dx, dy) = (0.5 * extent.width, 0.5 * extent.height());
        self.avoid((at.0 - dx, at.1 - dy, at.0 + dx, at.1 + dy), 1.2);
    }
}
