//! Axis range resolution from explicit overrides, categories, and layer data extents.

use crate::plots::{AnnotationCoords, LegendPlacement, UnifiedLegendEntry};
use crate::render::pad::Frame;
use crate::scene::layout::{header_texts, panel_label_loc, PanelLayout, SolvedLayout};
use crate::scene::spec::{FigureSpec, LayerKind, LayoutKind, PanelSpec, YAxisRef};

use super::data_error;

/// Primary (`y1`) and optional secondary (`y2`) coordinate frames for a panel.
#[derive(Clone, Copy)]
pub(super) struct Frames {
    pub y1: Frame,
    pub y2: Option<Frame>,
}

impl Frames {
    /// Selects the frame (`y1` or `y2`) targeted by `axis`.
    pub fn of(&self, kind: &LayerKind) -> Frame {
        match y_axis_of(kind) {
            YAxisRef::Y1 => self.y1,
            YAxisRef::Y2 => self.y2.unwrap_or(self.y1),
        }
    }
}

fn y_axis_of(kind: &LayerKind) -> YAxisRef {
    match kind {
        LayerKind::Hist { axis, .. }
        | LayerKind::Data { axis, .. }
        | LayerKind::Curve { axis, .. }
        | LayerKind::Band { axis, .. }
        | LayerKind::Bars { axis, .. }
        | LayerKind::HSpan { axis, .. }
        | LayerKind::HLine { axis, .. } => *axis,
        _ => YAxisRef::Y1,
    }
}

/// Tracks observed finite value bounds along one axis.
#[derive(Clone, Copy)]
pub(super) struct Extent {
    pub min: f64,
    pub max: f64,
    /// Smallest strictly positive finite value seen (for log scales).
    pub min_pos: f64,
    /// True when bounds came from bin edges (requiring no extra axis padding).
    tight: bool,
}

impl Extent {
    pub fn new() -> Self {
        Self {
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            min_pos: f64::INFINITY,
            tight: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.min > self.max
    }

    fn push(&mut self, v: f64) {
        if v.is_finite() {
            self.min = self.min.min(v);
            self.max = self.max.max(v);
            if v > 0.0 {
                self.min_pos = self.min_pos.min(v);
            }
        }
    }

    pub fn extend<'v>(&mut self, values: impl IntoIterator<Item = &'v f64>) {
        values.into_iter().for_each(|&v| self.push(v));
    }

    /// Records bin edges from `edges`, or `[0, n]` for `n` unit-width bins.
    fn push_bins(&mut self, edges: Option<&Vec<f64>>, n: usize) {
        let unit = [0.0, n as f64];
        let edges = edges.map_or(&unit[..], Vec::as_slice);
        if let (Some(first), Some(last)) = (edges.first(), edges.last()) {
            self.extend([first, last]);
            self.tight = true;
        }
    }

    /// Records x positions for `n` values from `edges`, explicit `at` points, or unit-width bins.
    fn push_places(&mut self, edges: Option<&Vec<f64>>, at: Option<&Vec<f64>>, n: usize) {
        match (edges, at) {
            (None, Some(at)) => self.extend(at),
            (None, None) if n == 0 => {}
            _ => self.push_bins(edges, n),
        }
    }

    /// Records error-bar endpoints (`value + sign * err`) for `values`.
    fn push_errors(&mut self, values: &[f64], errors: Option<&Vec<f64>>, sign: f64) {
        for (v, e) in values.iter().zip(errors.into_iter().flatten()) {
            self.push(v + sign * e.max(0.0));
        }
    }
}

/// Aggregates data extents across all layers of a panel along `x`, `y1`, and `y2`.
struct Covered {
    x: Extent,
    y1: Extent,
    y2: Extent,
}

impl Covered {
    fn by_layers_of(panel: &PanelSpec) -> Self {
        let mut seen = Self {
            x: Extent::new(),
            y1: Extent::new(),
            y2: Extent::new(),
        };
        for layer in &panel.layers {
            seen.push(&layer.kind, panel.y_axis.log);
        }
        seen
    }

    fn push(&mut self, kind: &LayerKind, log_y: bool) {
        let Self { x, y1, y2 } = self;
        let y = match y_axis_of(kind) {
            YAxisRef::Y1 => &mut *y1,
            YAxisRef::Y2 => y2,
        };
        match kind {
            LayerKind::HistStack {
                edges,
                series,
                uncertainty,
            } => {
                let n = series.first().map_or(0, |s| s.values.len());
                x.push_bins(edges.as_ref(), n);
                let mut totals = vec![0.0; n];
                for s in series {
                    for (total, &v) in totals.iter_mut().zip(&s.values) {
                        if v.is_finite() && v > 0.0 {
                            *total += v;
                            y.push(v);
                        }
                    }
                }
                y.push(0.0);
                y.extend(&totals);
                if let Some(unc) = uncertainty {
                    y.push_errors(&totals, Some(&unc.errors_hi), 1.0);
                    for (total, e) in totals.iter().zip(&unc.errors_lo) {
                        y.push((total - e.max(0.0)).max(0.0));
                    }
                }
            }
            LayerKind::Hist {
                edges,
                values,
                errors_lo,
                errors_hi,
                ..
            } => {
                x.push_bins(edges.as_ref(), values.len());
                y.extend(values);
                y.push_errors(values, errors_lo.as_ref(), -1.0);
                y.push_errors(values, errors_hi.as_ref(), 1.0);
            }
            LayerKind::Data {
                edges,
                x: at,
                values,
                errors_lo,
                errors_hi,
                error_mode,
                ..
            } => {
                x.push_places(edges.as_ref(), at.as_ref(), values.len());
                let least = if log_y { 0.0 } else { f64::NEG_INFINITY };
                for (i, &v) in values.iter().enumerate().filter(|(_, v)| v.is_finite()) {
                    let (lo, hi) = data_error(*error_mode, v, errors_lo, errors_hi, i);
                    y.extend(&[v, (v - lo).max(least), v + hi]);
                }
            }
            LayerKind::Curve { segments, .. } => {
                for (px, py) in segments.iter().flatten() {
                    x.push(*px);
                    y.push(*py);
                }
            }
            LayerKind::Band {
                x: at_x,
                y_lo,
                y_hi,
                y: at_y,
                x_lo,
                x_hi,
                polygons,
                center_x,
                center_y,
                ..
            } => {
                x.extend(at_x.iter().chain(x_lo).chain(x_hi).chain(center_x));
                y.extend(at_y.iter().chain(y_lo).chain(y_hi).chain(center_y));
                for (px, py) in polygons.iter().flatten() {
                    x.push(*px);
                    y.push(*py);
                }
            }
            LayerKind::Heatmap {
                x_edges,
                y_edges,
                values,
                scatter,
                ..
            } => {
                if let ([], [first, ..]) = (&scatter[..], &values[..]) {
                    x.push_bins(x_edges.as_ref(), first.len());
                    y.push_bins(y_edges.as_ref(), values.len());
                }
                for (px, py, _) in scatter {
                    x.push(*px);
                    y.push(*py);
                    (x.tight, y.tight) = (true, true);
                }
            }
            LayerKind::Contours {
                x_centers,
                y_centers,
                ..
            } => {
                x.extend(x_centers.iter().flatten());
                y.extend(y_centers.iter().flatten());
            }
            LayerKind::Bars {
                x: at,
                edges,
                values,
                baseline,
                horizontal,
                ..
            } => {
                let (places, lengths) = if *horizontal { (y1, x) } else { (x, y) };
                places.push_places(edges.as_ref(), at.as_ref(), values.len());
                lengths.push(*baseline);
                lengths.extend(values);
            }
            LayerKind::ErrorRows {
                y_positions,
                values,
                tot_lo,
                tot_hi,
                stat_lo,
                stat_hi,
                ..
            } => {
                y.push_places(None, y_positions.as_ref(), values.len());
                x.extend(values);
                x.push_errors(values, tot_lo.as_ref().or(stat_lo.as_ref()), -1.0);
                x.push_errors(values, tot_hi.as_ref().or(stat_hi.as_ref()), 1.0);
            }
            LayerKind::VSpan { x0, x1, .. } => x.extend([x0, x1]),
            LayerKind::HSpan { y0, y1, .. } => y.extend([y0, y1]),
            LayerKind::VLine { x: at, .. } => x.push(*at),
            LayerKind::HLine { y: at, .. } => y.push(*at),
            LayerKind::Arrow {
                x1,
                y1,
                x2,
                y2,
                coords: AnnotationCoords::Data,
                ..
            } => {
                x.extend([x1, x2]);
                y.extend([y1, y2]);
            }
            LayerKind::Arrow { .. } | LayerKind::Annotation { .. } => {}
        }
    }
}

/// Sanitizes an explicit `[lo, hi]` range (enforcing positive start and at least one decade on log scales).
pub(super) fn shown((lo, hi): (f64, f64), log: bool) -> (f64, f64) {
    if !log {
        return (lo, hi);
    }
    let lo = lo.max(1e-12);
    (lo, hi.max(lo * 10.0))
}

/// Resolves the shared `(x_range, log_x)` for `group` (explicit range > categories > layer extents; lowest panel wins).
fn x_range(group: &[(&PanelSpec, &Covered)]) -> ((f64, f64), bool) {
    let axes = || group.iter().rev().map(|(panel, _)| &panel.x_axis);
    let log = axes().any(|axis| axis.log);
    if let Some(range) = axes().find_map(|axis| axis.range) {
        return (shown(range, log), log);
    }
    if let Some(axis) = axes().find(|axis| !axis.categories.is_empty()) {
        return ((0.0, axis.categories.len() as f64), log);
    }
    let mut all = Extent::new();
    for (_, Covered { x, .. }) in group {
        all.extend([&x.min, &x.max, &x.min_pos]);
        all.tight |= x.tight && !x.is_empty();
    }
    (fitted_x(&all, log), log)
}

fn fitted_x(seen: &Extent, log: bool) -> (f64, f64) {
    if seen.is_empty() {
        return if log { (1.0, 10.0) } else { (0.0, 1.0) };
    }
    if log {
        let lo = if seen.min_pos.is_finite() {
            seen.min_pos
        } else {
            1.0
        };
        let hi = seen.max.max(lo * 10.0);
        if seen.tight {
            return (lo, hi);
        }
        let margin = 0.04 * (hi.log10() - lo.log10()).max(0.5);
        (
            10f64.powf(lo.log10() - margin),
            10f64.powf(hi.log10() + margin),
        )
    } else if seen.tight && seen.max > seen.min {
        (seen.min, seen.max)
    } else {
        let span = seen.max - seen.min;
        let margin = if span > 1e-12 { 0.05 * span } else { 0.5 };
        (seen.min - margin, seen.max + margin)
    }
}

/// Resolves an automatic y-axis range from `seen`, adding top headroom for headers/legends when `headroom` is true.
fn fitted_y(seen: &Extent, log: bool, headroom: bool) -> (f64, f64) {
    if seen.is_empty() {
        return if log { (0.1, 10.0) } else { (0.0, 1.0) };
    }
    if log {
        let least = if seen.min_pos.is_finite() {
            seen.min_pos
        } else {
            0.1
        };
        let most = seen.max.max(least * 10.0);
        let below = (least * 0.35).max(1e-12);
        let decade = 10f64.powf(below.log10().floor().min((least * 0.5).log10()));
        let lo = if least >= 0.5 && decade < 0.05 {
            0.1
        } else {
            decade.max(1e-12)
        };
        let decades = (most.log10() - lo.log10()).max(1.0);
        let above = if headroom {
            0.38 * decades + 0.55
        } else {
            0.16 * decades + 0.25
        };
        (lo, 10f64.powf(most.log10() + above.clamp(0.4, 2.2)))
    } else if seen.tight && seen.max > seen.min {
        (seen.min, seen.max)
    } else {
        let lo = if seen.min >= 0.0 {
            0.0
        } else {
            seen.min - 0.12 * (seen.max - seen.min).max(1e-6)
        };
        let share = if headroom { 0.36 } else { 0.12 };
        (lo, seen.max + share * (seen.max - lo).max(1e-6))
    }
}

/// Returns `true` if an in-frame header or legend requires top headroom above data points.
fn wants_headroom(
    spec: &FigureSpec,
    pl: &PanelLayout,
    entries: &[UnifiedLegendEntry],
    in_sidebar: bool,
) -> bool {
    let panel = &spec.panels[pl.panel_idx];
    let has_heatmap =
        (panel.layers.iter()).any(|layer| matches!(layer.kind, LayerKind::Heatmap { .. }));
    let header = pl.show_header
        && (panel_label_loc(spec, panel).is_inside() || !header_texts(spec, panel).2.is_empty());
    let placement = (panel.legend.as_ref()).map_or(LegendPlacement::Auto, |l| l.placement);
    let legend = !in_sidebar
        && !entries.is_empty()
        && !matches!(
            placement,
            LegendPlacement::None | LegendPlacement::OutsideRight
        );
    !has_heatmap && (header || legend)
}

/// Resolves primary and secondary [`PanelFrames`] for every panel, accounting for shared x-axis groups.
pub(super) fn panel_frames(
    spec: &FigureSpec,
    layout: &SolvedLayout,
    legends: &[&[UnifiedLegendEntry]],
    in_sidebar: &[usize],
) -> Vec<Frames> {
    let covered: Vec<Covered> = spec.panels.iter().map(Covered::by_layers_of).collect();
    let mut stack = Vec::new();
    if spec.layout.kind != LayoutKind::Grid && spec.layout.shared_x {
        stack.extend(spec.panels.iter().zip(&covered));
        stack.retain(|(panel, _)| panel.inset.is_none());
    }
    let shared_x = (!stack.is_empty()).then(|| x_range(&stack));

    let panels = spec.panels.iter().zip(&covered).zip(&layout.panels);
    panels
        .map(|((panel, seen), pl)| {
            let shared_x = shared_x.filter(|_| panel.inset.is_none());
            let ((xmin, xmax), logx) = shared_x.unwrap_or_else(|| x_range(&[(panel, seen)]));
            let (axis, idx) = (&panel.y_axis, pl.panel_idx);
            let (ymin, ymax) = match axis.range {
                Some(range) => shown(range, axis.log),
                None if !axis.categories.is_empty() => (0.0, axis.categories.len() as f64),
                None => {
                    let headroom =
                        wants_headroom(spec, pl, legends[idx], in_sidebar.contains(&idx));
                    fitted_y(&seen.y1, axis.log, headroom)
                }
            };
            let y1 = Frame {
                xmin,
                xmax,
                ymin,
                ymax,
                logx,
                logy: axis.log,
                ..pl.frame
            };
            let y2 = panel.y2_axis.as_ref().map(|axis| {
                let (ymin, ymax) = match axis.range {
                    Some(range) => shown(range, axis.log),
                    None => fitted_y(&seen.y2, axis.log, false),
                };
                Frame {
                    ymin,
                    ymax,
                    logy: axis.log,
                    ..y1
                }
            });
            Frames { y1, y2 }
        })
        .collect()
}
