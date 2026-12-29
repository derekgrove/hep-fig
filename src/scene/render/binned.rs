//! Binned and point-based layers: histograms, bars, data points, and error bars.

use crate::render::pad::Frame;
use crate::render::{Color, Stroke};
use crate::scene::spec::{HistDraw, HistErrorStyle, LayerKind, XErrSpec};

use super::{
    data_error, default_hatch_color, map_x, map_y, stack_hatch_alpha, visible, Hatch, Marker,
    Painter, Points, Rect,
};

/// Single histogram bin with its index and pixel `[left, right]` edges.
type Bin = (usize, f64, f64);

/// Maps `n` bins (using `edges` or unit-width `[0..n]`) into pixel-space [`Bin`]s, skipping non-positive bins on log-x.
fn bins(edges: &Option<Vec<f64>>, n: usize, f: &Frame) -> Vec<Bin> {
    let unit: Vec<f64>;
    let edges = match edges {
        Some(edges) => edges,
        None => {
            unit = (0..=n).map(|i| i as f64).collect();
            &unit
        }
    };
    let bins = edges.windows(2).take(n).enumerate();
    bins.filter(|(_, edge)| !(f.logx && edge[1] <= 0.0))
        .map(|(i, edge)| (i, map_x(edge[0], f), map_x(edge[1], f)))
        .collect()
}

/// Builds a stepped polyline across `bins` with tops at `y_of(bin_index)`.
fn steps(bins: &[Bin], y_of: impl Fn(usize) -> f64) -> Points {
    let step = |&(i, x0, x1): &Bin| {
        let y = y_of(i);
        [(x0, y), (x1, y)]
    };
    bins.iter().flat_map(step).collect()
}

/// Drops both endpoints of a stepped polyline down to `base`.
fn close_at(base: f64, outline: &mut Points) {
    if let (Some(first), Some(last)) = (outline.first().copied(), outline.last().copied()) {
        outline.insert(0, (first.0, base));
        outline.push((last.0, base));
    }
}

/// Computes `(centers, half_widths)` for `n` bins or points from `edges`, neighbor midpoints in `at`, or unit width.
fn places(edges: &Option<Vec<f64>>, at: &Option<Vec<f64>>, n: usize) -> Vec<(f64, f64)> {
    if let Some(edges) = edges.as_ref().filter(|edges| edges.len() == n + 1) {
        let bins = edges.windows(2);
        return bins
            .map(|e| (0.5 * (e[0] + e[1]), 0.5 * (e[1] - e[0]).abs()))
            .collect();
    }
    if let Some(at) = at.as_ref().filter(|at| at.len() == n) {
        let gap = |i: usize| (at[i + 1] - at[i]).abs();
        let width = |i: usize| match (i > 0, i + 1 < n) {
            (true, true) => 0.5 * (gap(i - 1) + gap(i)),
            (true, false) => gap(i - 1),
            (false, true) => gap(i),
            (false, false) => 0.0,
        };
        return (0..n).map(|i| (at[i], 0.5 * width(i))).collect();
    }
    (0..n).map(|i| (i as f64 + 0.5, 0.5)).collect()
}

/// Returns `(low, high)` error bar endpoints for bin `i`, floored at `floor`.
fn error_ends(values: &[f64], lo: &[f64], hi: &[f64], floor: f64, i: usize) -> (f64, f64) {
    let error = |errors: &[f64]| errors.get(i).map_or(0.0, |e| e.max(0.0));
    let (v, lo, hi) = (values[i], error(lo), error(hi));
    ((v - lo).max(floor), (v + hi).max(floor))
}

/// Builds error-band boxes for bins with non-zero uncertainty.
fn error_boxes(
    bins: &[Bin],
    values: &[f64],
    lo: &[f64],
    hi: &[f64],
    floor: f64,
    f: &Frame,
) -> Vec<Rect> {
    let error_box = |&(i, x0, x1): &Bin| {
        let (low, high) = error_ends(values, lo, hi, floor, i);
        (high > low).then(|| (x0, map_y(high, f), x1, map_y(low, f)))
    };
    bins.iter().filter_map(error_box).collect()
}

/// Returns element `i` of an optional slice, or `None`.
fn value_at(list: &Option<Vec<f64>>, i: usize) -> Option<f64> {
    list.as_ref()?.get(i).copied()
}

impl Painter<'_> {
    pub(super) fn hist_stack(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::HistStack {
            edges,
            series,
            uncertainty,
        } = kind
        else {
            return;
        };
        let n = series.first().map_or(0, |s| s.values.len());
        let bins = bins(edges, n, f);
        let floor = if f.logy { f.ymin * 0.5 } else { 0.0 };
        let mut tops = vec![0.0f64; n];
        for s in series {
            let bottoms = tops.clone();
            for (top, &v) in tops.iter_mut().zip(&s.values) {
                if v.is_finite() && v > 0.0 {
                    *top += v;
                }
            }
            let fill = (s.alpha > 0.0).then_some((s.color, s.alpha));
            let hatch_color = (s.line_color).unwrap_or_else(|| default_hatch_color(s.color));
            let hatch = Hatch::new(&s.hatch, hatch_color, 8.0);
            let hatch = hatch.map(|h| Hatch { width: 0.9, ..h });
            for &(i, x0, x1) in &bins {
                let (top, bottom) = (tops[i].max(floor), bottoms[i].max(floor));
                if top > bottom {
                    let rect = (x0, map_y(top, f), x1, map_y(bottom, f));
                    self.fill_box(rect, fill, hatch);
                    self.avoid(rect, 0.9);
                }
            }
            if let Some(color) = s.line_color.filter(|_| s.line_width > 0.0) {
                let outline = steps(&bins, |i| map_y(tops[i].max(floor), f));
                self.c.polyline(&outline, &self.pen(color, s.line_width));
            }
        }
        let Some(unc) = uncertainty else { return };
        let fill = unc.fill.map(|color| (color, unc.alpha));
        let hatch = Hatch::new(&unc.hatch, unc.color, 7.5).map(|h| Hatch {
            alpha: stack_hatch_alpha(unc),
            ..h
        });
        for rect in error_boxes(&bins, &tops, &unc.errors_lo, &unc.errors_hi, floor, f) {
            self.fill_box(rect, fill, hatch);
            self.avoid(rect, 0.75);
        }
    }

    pub(super) fn hist(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::Hist {
            edges,
            values,
            errors_lo,
            errors_hi,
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
        } = kind
        else {
            return;
        };
        let bins = bins(edges, values.len(), f);
        let floor = if f.logy { f.ymin * 0.5 } else { 0.0 };
        let base = map_y(floor, f);
        let y_of = |i: usize| map_y(values[i].max(floor), f);
        let hatch = Hatch::new(hatch, *color, 8.5);
        match draw {
            HistDraw::StepFilled => {
                for &(i, x0, x1) in &bins {
                    self.avoid((x0, y_of(i), x1, base), 0.75);
                }
                let mut outline = steps(&bins, y_of);
                close_at(base, &mut outline);
                if *alpha > 0.0 {
                    self.c.fill_alpha(&outline, *color, *alpha);
                }
                if let Some(h) = hatch {
                    let width = h.width * self.c.line_unit();
                    (self.c).hatch_polygon(&outline, h.pattern, h.color, width, h.spacing, h.alpha);
                }
            }
            HistDraw::Bar => {
                let fill = (*alpha > 0.0).then_some((*color, *alpha));
                for &(i, x0, x1) in &bins {
                    let width = (x1 - x0) * 0.82;
                    let left = 0.5 * (x0 + x1) - 0.5 * width;
                    let rect = (left, y_of(i), left + width, base);
                    self.fill_box(rect, fill, hatch);
                    self.avoid(rect, 0.8);
                }
            }
            HistDraw::Step | HistDraw::None => {}
        }

        if let (Some(lo), Some(hi)) = (errors_lo, errors_hi) {
            let color = error_color.unwrap_or(*color);
            let (fill, hatch) = match error_style {
                HistErrorStyle::Band => (Some((color, 0.25)), None),
                HistErrorStyle::Hatch => (None, Some(Hatch::of(error_hatch, color, 8.0))),
                HistErrorStyle::Bars | HistErrorStyle::None => (None, None),
            };
            if fill.is_some() || hatch.is_some() {
                for rect in error_boxes(&bins, values, lo, hi, floor, f) {
                    self.fill_box(rect, fill, hatch);
                }
            }
            if *error_style == HistErrorStyle::Bars {
                let pen = self.pen(color, 1.5);
                for &(i, x0, x1) in &bins {
                    let x = 0.5 * (x0 + x1);
                    let (low, high) = error_ends(values, lo, hi, floor, i);
                    self.c.line(x, map_y(low, f), x, map_y(high, f), &pen);
                }
            }
        }

        if matches!(draw, HistDraw::Step | HistDraw::StepFilled) && visible(*style, *width) {
            let pen = style.stroke(self.c, *color, *width);
            // On log-y, drop the step outline to the frame bottom at non-positive bins.
            for run in bins.split(|bin| f.logy && values[bin.0] <= 0.0) {
                let mut outline = steps(run, y_of);
                if f.logy {
                    close_at(f.bottom, &mut outline);
                }
                self.c.polyline(&outline, &pen);
                self.obstacles.push_polyline(outline, 0.9);
            }
        }
    }

    pub(super) fn bars(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::Bars {
            x,
            edges,
            values,
            baseline,
            width_frac,
            color,
            pos_color,
            neg_color,
            alpha,
            hatch,
            edge_color,
            horizontal,
            ..
        } = kind
        else {
            return;
        };
        let corner = |place: f64, value: f64| {
            if *horizontal {
                (map_x(value, f), map_y(place, f))
            } else {
                (map_x(place, f), map_y(value, f))
            }
        };
        let edge = edge_color.map(|color| self.pen(color, 1.0));
        for ((center, half), &v) in places(edges, x, values.len()).into_iter().zip(values) {
            if !v.is_finite() {
                continue;
            }
            let own = if v >= *baseline { pos_color } else { neg_color };
            let color = own.unwrap_or(*color);
            let (xa, ya) = corner(center - half * width_frac, *baseline);
            let (xb, yb) = corner(center + half * width_frac, v);
            let rect = (xa.min(xb), ya.min(yb), xa.max(xb), ya.max(yb));
            let (x0, y0, x1, y1) = rect;
            if x1 > x0 + 0.1 && y1 > y0 + 0.1 {
                let fill = (*alpha > 0.0).then_some((color, *alpha));
                self.fill_box(rect, fill, Hatch::new(hatch, color, 8.0));
                if edge.is_some() {
                    self.c.rect(x0, y0, x1 - x0, y1 - y0, None, edge.as_ref());
                }
                self.avoid(rect, 0.85);
            }
        }
    }

    pub(super) fn data(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::Data {
            edges,
            x,
            values,
            errors_lo,
            errors_hi,
            x_err,
            syst_lo,
            syst_hi,
            error_mode,
            color,
            marker,
            marker_size,
            marker_edge,
            clip_markers,
            draw_zero_bars,
            offscale_arrows,
            ..
        } = kind
        else {
            return;
        };
        let pen = self.pen(*color, 1.6);
        let marker = marker.map(|style| Marker(style, *marker_size, *color, *marker_edge));
        // Draw off-scale arrows in red for black data series so they stand out.
        let arrow = Some(*color).filter(|&color| color != Color::BLACK);
        let arrow = arrow.or(Color::hex("#BD1F01")).unwrap_or(*color);
        let floor = if f.logy {
            f.ymin * 0.5
        } else {
            f64::NEG_INFINITY
        };

        for (i, (x, half)) in places(edges, x, values.len()).into_iter().enumerate() {
            let v = values[i];
            if !x.is_finite() || !v.is_finite() || (f.logx && x <= 0.0) {
                continue;
            }
            let u = f.ux(x);
            if u < f.ux_min() - 1e-9 || u > f.ux_max() + 1e-9 {
                continue;
            }
            let px = f.px(u);
            let up = |error: f64| map_y(v + error, f).max(f.top);
            let down = |error: f64| map_y((v - error).max(floor), f).min(f.bottom);
            let (lo, hi) = data_error(*error_mode, v, errors_lo, errors_hi, i);
            let (lo, hi) = (lo.max(0.0), hi.max(0.0));

            if f.logy && v <= 0.0 {
                if *draw_zero_bars && hi > 0.0 && v + hi > f.ymin {
                    self.error_bar(px, f.bottom, up(hi), &pen);
                }
                continue;
            }
            if v > f.ymax || v < f.ymin {
                let above = v > f.ymax;
                if above && v - lo < f.ymax {
                    self.c.line(px, f.top, px, down(lo), &pen);
                } else if !above && v + hi > f.ymin {
                    self.c.line(px, f.bottom, px, up(hi), &pen);
                }
                if *offscale_arrows {
                    self.offscale.push((px, above, arrow));
                }
                continue;
            }

            let py = map_y(v, f);
            if let (Some(lo), Some(hi)) = (value_at(syst_lo, i), value_at(syst_hi, i)) {
                if lo > 0.0 || hi > 0.0 {
                    let (x0, x1) = ((px - 6.0).max(f.x0), (px + 6.0).min(f.x1));
                    let (top, bottom) = (up(hi.max(0.0)), down(lo.max(0.0)));
                    self.c.root_box(x0, top, x1, bottom, *color, 0.20);
                }
            }
            let x_error = match x_err {
                XErrSpec::BinWidth => Some(half),
                XErrSpec::Values(errors) => {
                    (errors.get(i).copied()).filter(|e| *e > 0.0 && e.is_finite())
                }
                XErrSpec::None => None,
            };
            if let Some(dx) = x_error {
                let (x0, x1) = (map_x(x - dx, f).max(f.x0), map_x(x + dx, f).min(f.x1));
                self.c.line(x0, py, x1, py, &pen);
            }
            if lo > 0.0 || hi > 0.0 {
                self.error_bar(px, down(lo), up(hi), &pen);
            }
            let is_nothing = v == 0.0 && lo == 0.0 && hi == 0.0 && !*draw_zero_bars;
            if let Some(marker) = marker.filter(|_| !is_nothing) {
                self.obstacles.push_point(px, py, 1.0);
                self.mark(marker, (px, py), clip_markers.unwrap_or(true));
            }
        }
    }

    fn error_bar(&mut self, x: f64, bottom: f64, top: f64, pen: &Stroke) {
        self.c.line(x, bottom, x, top, pen);
        self.obstacles.push_segment((x, bottom), (x, top), 0.7);
    }

    pub(super) fn error_rows(&mut self, f: &Frame, kind: &LayerKind) {
        let LayerKind::ErrorRows {
            y_positions,
            values,
            stat_lo,
            stat_hi,
            tot_lo,
            tot_hi,
            color,
            marker,
            marker_size,
            ..
        } = kind
        else {
            return;
        };
        let outer = self.pen(*color, 1.9);
        let inner = self.pen(*color, 4.2);
        // For categorical y-axes, indices 0, 1, 2 align with category row centers.
        let axis = &self.panel.y_axis;
        let counts_rows = !axis.categories.is_empty()
            && axis.range.is_none()
            && y_positions.as_ref().is_some_and(|at| {
                let is_number = |(k, &y): (usize, &f64)| (y - k as f64).abs() < 1e-9;
                at.len() == values.len() && at.iter().enumerate().all(is_number)
            });
        for (i, &v) in values.iter().enumerate() {
            let y = match value_at(y_positions, i) {
                Some(y) if !counts_rows => y,
                Some(y) => y + 0.5,
                None => i as f64 + 0.5,
            };
            if !v.is_finite() || !y.is_finite() {
                continue;
            }
            let (px, py) = (map_x(v, f), map_y(y, f));
            if let (Some(lo), Some(hi)) = (value_at(tot_lo, i), value_at(tot_hi, i)) {
                let ends = (map_x(v - lo.max(0.0), f), map_x(v + hi.max(0.0), f));
                self.c.line(ends.0, py, ends.1, py, &outer);
                for (error, x) in [(lo, ends.0), (hi, ends.1)] {
                    if error > 0.0 {
                        self.c.line(x, py - 5.0, x, py + 5.0, &outer);
                    }
                }
                self.obstacles.push_segment((ends.0, py), (ends.1, py), 0.9);
            }
            if let (Some(lo), Some(hi)) = (value_at(stat_lo, i), value_at(stat_hi, i)) {
                if lo > 0.0 || hi > 0.0 {
                    let (x0, x1) = (map_x(v - lo.max(0.0), f), map_x(v + hi.max(0.0), f));
                    self.c.line(x0, py, x1, py, &inner);
                }
            }
            if let Some(style) = *marker {
                Marker(style, *marker_size, *color, None).draw(self.c, (px, py));
            }
            self.obstacles.push_point(px, py, 1.0);
        }
    }
}
