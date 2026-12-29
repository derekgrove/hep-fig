//! Shared page, frame, axis, header, legend, and lower-pad scaffolding for framed plots.

use crate::render::axis::{pixel as pix, Divisions, HorizontalAxis, Side, VerticalAxis};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::{
    dotted_grid, draw_annotations, draw_axes_with_grid, draw_grid_lines, draw_marker_with_edge,
    draw_meta_header, draw_mirrored_ticks, draw_ref_lines, draw_vline, frame_divisions, frame_pen,
    outline_frame, place_legend_with_scorer, redraw_frame_ticks, Experiment, GridConfig, LabelLoc,
    LegendObstacles, LegendPos, LineStyle, Meta, RefLine, RichLegendItem, TitleAlign, PAPER_WIDTH,
};

/// Frame margins as fractions of the page dimensions.
pub(crate) struct Margins {
    pub left: f64,
    pub right: f64,
    pub bottom: f64,
    pub top: f64,
}

/// Line stroke specification: `(color, width_in_line_units, line_style)`.
pub(crate) type Pen = (Color, f64, LineStyle);

/// Marker appearance and frame-clipping behavior.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Marker {
    /// ROOT marker style code.
    pub style: i32,
    pub size: f64,
    pub color: Color,
    pub edge: Option<Color>,
    pub clip: bool,
}

/// Creates a blank canvas and pad rectangle of `size` pixels (overridden by `meta.width`/`meta.height`).
pub(crate) fn page(meta: &Meta, size: (f64, f64)) -> (Canvas, PadRect) {
    let (w, h) = (meta.width.unwrap_or(size.0), meta.height.unwrap_or(size.1));
    let pt = PAPER_WIDTH / w;
    let mut canvas = Canvas::new(w, h, pt);
    canvas.set_page((w * pt).ceil(), (h * pt).ceil());
    (canvas, PadRect::canvas(w, h))
}

/// Stateful drawing sheet holding the canvas, active frame, legend obstacles, and deferred unclipped markers.
pub(crate) struct Sheet<'a> {
    pub canvas: Canvas,
    pub meta: &'a Meta,
    pub rect: PadRect,
    /// Text layout metrics for `rect`.
    pub pad: Pad,
    pub frame: Frame,
    /// Rendered data geometry that auto-placed legends should avoid covering.
    pub obstacles: LegendObstacles,
    /// Unclipped markers deferred until after [`Self::end_clip`] so frame borders do not slice them.
    whole_markers: Vec<(Marker, f64, f64)>,
}

impl<'a> Sheet<'a> {
    /// Creates a [`page`] and opens a white plot frame spanning `x` and `y` using `meta`'s axis scales.
    pub fn new(
        meta: &'a Meta,
        size: (f64, f64),
        margins: Margins,
        x: (f64, f64),
        y: (f64, f64),
    ) -> Self {
        let (canvas, rect) = page(meta, size);
        let Margins {
            left,
            right,
            bottom,
            top,
        } = margins;
        let mut frame = rect.frame(left, right, bottom, top, x.0, x.1, y.0, y.1);
        (frame.logx, frame.logy) = (meta.log_x, meta.log_y);
        Self::with_frame(canvas, rect, meta, frame)
    }

    /// Creates a sheet from a pre-built canvas and custom [`Frame`].
    pub fn with_frame(canvas: Canvas, rect: PadRect, meta: &'a Meta, frame: Frame) -> Self {
        let mut sheet = Self {
            canvas,
            meta,
            rect,
            pad: rect.text(),
            frame,
            obstacles: LegendObstacles::default(),
            whole_markers: Vec::new(),
        };
        sheet.open_frame(frame);
        sheet
    }

    /// Activates `frame` (sanitizing degenerate/infinite ranges via [`showable`]) and fills it white.
    fn open_frame(&mut self, frame: Frame) {
        let (xmin, xmax) = showable(frame.xmin, frame.xmax, frame.logx);
        let (ymin, ymax) = showable(frame.ymin, frame.ymax, frame.logy);
        self.frame = Frame {
            xmin,
            xmax,
            ymin,
            ymax,
            ..frame
        };
        let (w, h) = (frame.x1 - frame.x0, frame.bottom - frame.top);
        self.canvas
            .rect(frame.x0, frame.top, w, h, Some(Color::WHITE), None);
    }

    /// Draws the frame axes, grid, and titles; set `x_labels = false` when a lower pad owns the x-axis labels.
    pub fn axes(&mut self, x_labels: bool, grid: GridConfig) {
        draw_axes_with_grid(
            &mut self.canvas,
            &self.pad,
            &self.rect,
            &self.frame,
            &self.meta.x_title,
            &self.meta.y_title,
            x_labels,
            self.meta.theme,
            grid,
        );
    }

    /// Draws the bottom x-axis alone, with optional dotted grid lines extending up to `grid_to`.
    pub fn x_axis(&mut self, divisions: &Divisions, label_offset: f64, grid_to: Option<f64>) {
        let theme = self.meta.theme;
        let (pen, grid) = (self.frame_pen(), dotted_grid(&self.canvas));
        HorizontalAxis {
            y: self.frame.bottom,
            left: self.frame.x0,
            right: self.frame.x1,
            pad_w: self.rect.w,
            pad_h: self.rect.h,
            divisions,
            tick_size: theme.x_tick_size,
            down: false,
            labels: true,
            label_size: 0.036,
            label_offset,
            font: theme.font,
            grid_to,
        }
        .draw(&mut self.canvas, &self.pad, &pen, &grid);
    }

    /// Draws `meta.x_title` with baseline at `y` for figures managing their own x-axis.
    pub fn x_title(&mut self, y: f64) {
        let f = &self.frame;
        let (x, align) = match self.meta.theme.title_align {
            TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
            TitleAlign::End => (f.x1, 32),
        };
        self.text(&self.meta.x_title, x, y, 0.042, align)
            .draw(&mut self.canvas, &self.pad);
    }

    /// Returns the themed stroke used for frame borders and ticks.
    pub fn frame_pen(&self) -> Stroke {
        frame_pen(&self.canvas, self.meta.theme)
    }

    pub fn outline_frame(&mut self) {
        let pen = self.frame_pen();
        outline_frame(&mut self.canvas, &self.frame, &pen);
    }

    /// Creates a [`Latex`] label in the theme font snapped to integer pixels.
    pub fn text<'t>(&self, text: &'t str, x: f64, y: f64, size: f64, align: u8) -> Latex<'t> {
        Latex::new(text, pix(x), pix(y), size, self.meta.theme.font, align)
    }

    /// Measures `text` width in pixels at `size`.
    pub fn text_width(&self, text: &str, size: f64) -> f64 {
        self.text(text, 0.0, 0.0, size, 12).size(&self.pad).width
    }

    /// Maps data `(x, y)` to canvas pixels (clamping overflowed coordinates via [`finite`]).
    pub fn at(&self, x: f64, y: f64) -> (f64, f64) {
        (self.px(x), self.py(y))
    }

    pub fn px(&self, x: f64) -> f64 {
        finite(self.frame.px(self.frame.ux(x)))
    }

    pub fn py(&self, y: f64) -> f64 {
        finite(self.frame.py(self.frame.uy(y)))
    }

    /// Returns `true` if `y` is representable on the active y-axis (strictly positive for log-y).
    pub fn shows(&self, y: f64) -> bool {
        !(self.frame.logy && y <= 0.0)
    }

    /// Lower y baseline for marks extending to or below the bottom of the frame (half `ymin` on log-y).
    pub fn floor(&self) -> f64 {
        axis_floor(self.frame.logy, self.frame.ymin)
    }

    /// Maps bin edge `x` to canvas pixel x, flooring below `xmin` on log-x axes.
    pub fn edge_x(&self, x: f64) -> f64 {
        self.px(if self.frame.logx {
            x.max(axis_floor(true, self.frame.xmin))
        } else {
            x
        })
    }

    /// Maps edge `y` to canvas pixel y, flooring at [`Self::floor`] on log-y axes.
    pub fn edge_y(&self, y: f64) -> f64 {
        if self.frame.logy {
            self.y_above_floor(y)
        } else {
            self.py(y)
        }
    }

    /// Maps `y` (clamped at [`Self::floor`]) to canvas pixel y.
    pub fn y_above_floor(&self, y: f64) -> f64 {
        self.py(y.max(self.floor()))
    }

    /// Maps `(x, y)` series coordinates to canvas pixels, clamping y at [`Self::floor`].
    pub fn pixels(&self, x: &[f64], y: &[f64]) -> Vec<(f64, f64)> {
        let points = x.iter().zip(y);
        points
            .map(|(&x, &y)| (self.px(x), self.y_above_floor(y)))
            .collect()
    }

    /// Begins clipping subsequent drawing calls to the active frame rectangle.
    pub fn begin_clip(&mut self) {
        let f = &self.frame;
        self.canvas
            .begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);
    }

    pub fn ref_lines(&mut self, vlines: &[RefLine], hlines: &[RefLine]) {
        let theme = self.meta.theme;
        draw_ref_lines(
            &mut self.canvas,
            &self.pad,
            &self.frame,
            vlines,
            hlines,
            theme,
        );
    }

    /// Draws a horizontal reference line across the frame at data value `y`.
    pub fn level(&mut self, y: f64, (color, width, style): Pen) {
        let (f, y) = (self.frame, self.py(y));
        let pen = style.stroke(&self.canvas, color, width);
        self.canvas.line(f.x0, y, f.x1, y, &pen);
    }

    /// Draws a polyline in canvas pixels and registers it as a legend obstacle with `weight`.
    pub fn curve(&mut self, pixels: Vec<(f64, f64)>, (color, width, style): Pen, weight: f64) {
        let pen = style.stroke(&self.canvas, color, width);
        self.canvas.polyline(&pixels, &pen);
        self.obstacles.push_polyline(pixels, weight);
    }

    /// Draws a data point at `at` with a vertical error bar spanning `[low, high]`.
    pub fn data_point(
        &mut self,
        at: (f64, f64),
        (low, high): (f64, f64),
        pen: &Stroke,
        marker: Marker,
    ) {
        let (x, y) = (self.px(at.0), self.y_above_floor(at.1));
        let (bottom, top) = (self.y_above_floor(low), self.y_above_floor(high));
        self.canvas.line(x, bottom, x, top, pen);
        self.obstacles.push_segment((x, bottom), (x, top), 0.7);
        self.obstacles.push_point(x, y, 1.0);
        self.marker_at((x, y), on_frame(&self.frame, at), marker);
    }

    /// Draws a marker at data point `at`, deferring unclipped markers inside the frame to [`Self::whole_markers`].
    pub fn marker(&mut self, at: (f64, f64), marker: Marker) {
        self.marker_at(self.at(at.0, at.1), on_frame(&self.frame, at), marker);
    }

    /// Draws or defers a marker at canvas coordinates `(x, y)` given whether it lies inside the frame.
    pub fn marker_at(&mut self, (x, y): (f64, f64), inside: bool, marker: Marker) {
        if marker.clip {
            draw_marker(&mut self.canvas, marker, x, y);
        } else if inside {
            self.whole_markers.push((marker, x, y));
        }
    }

    /// Renders all unclipped markers deferred during the clipped drawing phase.
    pub fn whole_markers(&mut self) {
        for (marker, x, y) in std::mem::take(&mut self.whole_markers) {
            draw_marker(&mut self.canvas, marker, x, y);
        }
    }

    /// Draws spec annotations belonging to either the clipped (`true`) or unclipped (`false`) pass.
    pub fn annotations(&mut self, clipped: bool) {
        draw_annotations(
            &mut self.canvas,
            &self.pad,
            &self.rect,
            &self.frame,
            &self.meta.annotations,
            self.meta.theme.font,
            clipped,
        );
    }

    /// Draws clipped annotations, closes frame clipping, and redraws frame border and ticks on top.
    pub fn end_clip(&mut self) {
        self.annotations(true);
        self.canvas.end_clip();
        redraw_frame_ticks(&mut self.canvas, &self.rect, &self.frame, self.meta.theme);
    }

    /// Calls [`Self::end_clip`], then draws deferred unclipped markers and unclipped annotations.
    pub fn finish_frame(&mut self) {
        self.end_clip();
        self.whole_markers();
        self.annotations(false);
    }

    /// Draws the experiment header and returns the bottom pixel y of any lines placed inside the frame.
    pub fn header(&mut self) -> f64 {
        draw_meta_header(&mut self.canvas, &self.pad, &self.frame, self.meta, 0.042)
    }

    /// Draws `meta.title` centered above the frame (and above the header when the header sits outside).
    pub fn title(&mut self) {
        if self.meta.title.is_empty() {
            return;
        }
        let height = self.pad.height;
        let (size, y) = if title_tops_header(self.meta) {
            let header = (0.042 * height * 1.10).max(24.0);
            let y = self.frame.top - 10.0 - header - 8.0;
            (0.038, y.max(0.038 * height + 6.0))
        } else {
            (0.040, self.frame.top - 12.0)
        };
        let x = 0.5 * (self.frame.x0 + self.frame.x1);
        self.text(&self.meta.title, x, y, size, 21)
            .draw(&mut self.canvas, &self.pad);
    }

    /// Places and draws the legend `inset` pixels from the frame, avoiding `header_bottom` and data obstacles.
    /// Returns the chosen position and bounding box if drawn.
    pub fn legend(
        &mut self,
        header_bottom: f64,
        requested: LegendPos,
        items: &[RichLegendItem],
        text_size: f64,
        inset: f64,
    ) -> Option<(LegendPos, (f64, f64, f64, f64))> {
        self.legend_scored(header_bottom, requested, items, text_size, inset, |_| 0.0)
    }

    /// Like [`Self::legend`], adding `extra_score` to each candidate legend rectangle's penalty score.
    pub fn legend_scored(
        &mut self,
        header_bottom: f64,
        requested: LegendPos,
        items: &[RichLegendItem],
        text_size: f64,
        inset: f64,
        extra_score: impl Fn((f64, f64, f64, f64)) -> f64,
    ) -> Option<(LegendPos, (f64, f64, f64, f64))> {
        place_legend_with_scorer(
            &mut self.canvas,
            &self.pad,
            &self.rect,
            &self.frame,
            self.meta,
            header_bottom,
            requested,
            items,
            text_size,
            inset,
            &self.obstacles,
            extra_score,
        )
    }
}

fn draw_marker(c: &mut Canvas, m: Marker, x: f64, y: f64) {
    draw_marker_with_edge(c, m.style, x, y, m.size, m.color, m.edge);
}

/// Replaces non-finite pixel coordinates with `±1e6` far off-canvas so SVG coordinates stay finite.
fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        1e6f64.copysign(v)
    }
}

/// Ensures `[lo, hi]` has a finite, non-zero axis span (clamping infinite bounds and widening
/// zero-width ranges while preserving valid reversed ranges).
fn showable(lo: f64, hi: f64, log: bool) -> (f64, f64) {
    let at = |v: f64| if log { v.max(1e-300).log10() } else { v };
    let width = at(hi) - at(lo);
    if lo.is_finite() && hi.is_finite() && width.is_finite() && width != 0.0 {
        return (lo, hi);
    }
    // Clamp well below f64::MAX so `hi - lo` remains finite.
    let (lo, hi) = (lo.clamp(-1e307, 1e307), hi.clamp(-1e307, 1e307));
    if lo.is_nan() || hi.is_nan() {
        (0.0, 1.0)
    } else if log && hi <= 1e-300 {
        (0.1, 1.0)
    } else if hi != lo {
        (lo, hi)
    } else if log {
        (0.5 * hi, 2.0 * hi)
    } else {
        let room = (1e-3 * lo.abs()).max(0.5);
        (lo - room, lo + room)
    }
}

/// Returns the baseline value for marks clipped at the lower end of an axis (`0.5 * min` on log scales).
pub(crate) fn axis_floor(log: bool, min: f64) -> f64 {
    if log {
        min * 0.5
    } else {
        min
    }
}

/// Computes an automatic lower bound for a log axis given the smallest positive and largest data values.
pub(crate) fn log_axis_start(lowest: f64, highest: f64) -> f64 {
    if lowest.is_finite() && lowest > 0.0 {
        10f64.powf((lowest * 0.4).log10().floor())
    } else {
        1e-3 * highest
    }
}

/// Maps data `(x, y)` to canvas pixels, returning `None` if a log axis cannot represent the point.
pub(crate) fn to_pixel(f: &Frame, x: f64, y: f64) -> Option<(f64, f64)> {
    let shown = (!f.logx || x > 0.0) && (!f.logy || y > 0.0);
    shown.then(|| (f.px(f.ux(x)), f.py(f.uy(y))))
}

/// Returns `true` if `v` lies within `[lo, hi]` up to a relative tolerance of `1e-6`.
pub(crate) fn within(v: f64, lo: f64, hi: f64) -> bool {
    let slack = (hi - lo).abs() * 1e-6 + 1e-9;
    v >= lo - slack && v <= hi + slack
}

/// Returns `true` if data point `(x, y)` lies inside `f` or on its border.
pub(crate) fn on_frame(f: &Frame, (x, y): (f64, f64)) -> bool {
    within(x, f.xmin, f.xmax) && within(y, f.ymin, f.ymax)
}

/// Returns `true` when `meta.title` must sit above an external header row placed above the frame.
pub(crate) fn title_tops_header(meta: &Meta) -> bool {
    let header_above = match meta.theme.label_loc {
        LabelLoc::AboveLeft | LabelLoc::Split => {
            !meta.cms_label.is_empty() || !meta.lumi_label.is_empty()
        }
        LabelLoc::InsideTopLeft if meta.theme.experiment == Experiment::Cms => {
            !meta.lumi_label.is_empty()
        }
        _ => false,
    };
    header_above && !meta.title.is_empty()
}

/// Validates an optional user-specified axis range, rejecting non-positive lower bounds on log axes.
pub(crate) fn given_range(
    axis: &str,
    range: Option<(f64, f64)>,
    log: bool,
) -> Result<Option<(f64, f64)>, String> {
    match range {
        Some((lo, _)) if log && lo <= 0.0 => Err(format!(
            "log_{axis} requires positive {axis}_range lower bound (got {lo})"
        )),
        _ => Ok(range),
    }
}

/// Axis styling for a [`LowerPad`].
pub(crate) struct LowerAxes {
    pub y_label_size: f64,
    /// Tick length for the lower pad's y-axis.
    pub y_tick_size: f64,
    /// `(x_grid, y_grid)` flags for dotted grid lines from major ticks.
    pub grid: (bool, bool),
}

/// Lower ratio or pull pad sharing the main frame's x-axis.
pub(crate) struct LowerPad {
    x_ticks: Divisions,
    y_ticks: Divisions,
}

impl LowerPad {
    /// Opens a white lower pad beneath `s`'s main frame covering y-range `y`.
    pub fn open(s: &mut Sheet, y: (f64, f64)) -> Self {
        s.open_frame(Frame {
            top: s.rect.y(1.0 - 0.69),
            bottom: s.rect.y(0.12),
            ymin: y.0,
            ymax: y.1,
            logy: false,
            ..s.frame
        });
        let (x_ticks, y_ticks) = frame_divisions(&s.frame, &s.rect, 505);
        Self { x_ticks, y_ticks }
    }

    pub fn grid(&self, s: &mut Sheet) {
        draw_grid_lines(
            &mut s.canvas,
            &s.frame,
            &self.x_ticks,
            &self.y_ticks,
            s.meta.grid,
            Color(0.75, 0.75, 0.75),
            1.0,
        );
    }

    pub fn axes(&self, s: &mut Sheet, look: LowerAxes) {
        let f = s.frame;
        s.x_axis(&self.x_ticks, 0.008, look.grid.0.then_some(f.top));
        let (pen, grid) = (s.frame_pen(), dotted_grid(&s.canvas));
        VerticalAxis {
            x: f.x0,
            bottom: f.bottom,
            top: f.top,
            canvas: (s.rect.w, s.rect.h),
            side: Side::Left,
            divisions: &self.y_ticks,
            log: false,
            tick_size: look.y_tick_size,
            label_size: look.y_label_size,
            label_offset: 0.008,
            font: s.meta.theme.font,
            grid_to: look.grid.1.then_some(f.x1),
        }
        .draw(&mut s.canvas, &s.pad, &pen, &grid);
    }

    /// Propagates the main frame's vertical reference lines into the lower pad without labels.
    pub fn vlines(&self, s: &mut Sheet) {
        for line in &s.meta.vlines {
            draw_vline(&mut s.canvas, &s.frame, line);
        }
    }

    /// Ends clipping, redraws mirrored ticks and the frame border, and draws deferred unclipped markers.
    pub fn finish_frame(&self, s: &mut Sheet, x_tick_size: f64, y_tick_size: f64) {
        s.canvas.end_clip();
        let pen = s.frame_pen();
        draw_mirrored_ticks(
            &mut s.canvas,
            &s.rect,
            &s.frame,
            (&self.x_ticks, x_tick_size),
            (&self.y_ticks, y_tick_size),
            &pen,
        );
        s.outline_frame();
        s.whole_markers();
    }

    /// Draws the shared x-axis title at `x_title_y` and the lower pad's rotated y-axis title at `title_x`.
    pub fn titles(&self, s: &mut Sheet, x_title_y: f64, title: &str, title_x: f64) {
        s.x_title(x_title_y);
        let middle = 0.5 * (s.frame.top + s.frame.bottom);
        s.text(title, title_x, middle, 0.036, 22)
            .angle(90.0)
            .draw(&mut s.canvas, &s.pad);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Frame = Frame {
        x0: 100.0,
        x1: 300.0,
        top: 50.0,
        bottom: 250.0,
        xmin: 0.0,
        xmax: 10.0,
        ymin: 1.0,
        ymax: 100.0,
        logx: false,
        logy: true,
    };

    #[test]
    fn data_points_have_a_pixel_unless_a_log_axis_cannot_show_them() {
        assert_eq!(to_pixel(&FRAME, 5.0, 10.0), Some((200.0, 150.0)));
        assert_eq!(to_pixel(&FRAME, -5.0, 100.0), Some((0.0, 50.0)));
        assert_eq!(to_pixel(&FRAME, 5.0, 0.0), None);
    }

    #[test]
    fn the_border_belongs_to_the_frame() {
        for (at, inside) in [
            ((0.0, 1.0), true),
            ((10.0, 100.0), true),
            ((10.1, 50.0), false),
            ((5.0, 0.9), false),
            ((f64::NAN, 50.0), false),
        ] {
            assert_eq!(on_frame(&FRAME, at), inside, "{at:?}");
        }
    }

    #[test]
    fn a_log_axis_starts_at_a_decade_below_the_smallest_value() {
        assert_eq!(log_axis_start(3.0, 1e4), 1.0);
        assert_eq!(log_axis_start(2.0, 1e4), 0.1);
        // nothing positive to show: three decades below the highest value
        assert_eq!(log_axis_start(f64::INFINITY, 1000.0), 1.0);
    }

    #[test]
    fn only_a_log_axis_refuses_a_range_from_zero() {
        assert_eq!(given_range("x", None, true), Ok(None));
        assert_eq!(
            given_range("x", Some((0.0, 1.0)), false),
            Ok(Some((0.0, 1.0)))
        );
        assert_eq!(
            given_range("y", Some((0.0, 1.0)), true).unwrap_err(),
            "log_y requires positive y_range lower bound (got 0)"
        );
    }

    #[test]
    fn every_range_becomes_one_an_axis_can_show() {
        assert_eq!(showable(1.0, 2.0, false), (1.0, 2.0));
        assert_eq!(showable(1.0, 2.0, true), (1.0, 2.0));
        assert_eq!(showable(3.0, 3.0, false), (2.5, 3.5));
        assert_eq!(showable(-1e6, -1e6, false), (-1.001e6, -9.99e5));
        assert_eq!(showable(3.0, 3.0, true), (1.5, 6.0));
        assert_eq!(showable(-5.0, 0.0, true), (0.1, 1.0));
        assert_eq!(showable(5.0, -5.0, false), (5.0, -5.0));
        assert_eq!(showable(1e-3, 0.0, true), (1e-3, 0.0));
        let (inf, nan) = (f64::INFINITY, f64::NAN);
        for (lo, hi) in [
            (-inf, inf),
            (nan, nan),
            (inf, inf),
            (-inf, -inf),
            (1.0, nan),
        ] {
            for log in [false, true] {
                let (a, b) = showable(lo, hi, log);
                assert!((b - a).is_finite() && b > a, "{lo} {hi} {log}: {a} {b}");
            }
        }
    }

    #[test]
    fn within_forgives_a_millionth_of_the_range() {
        assert!(within(10.000_001, 0.0, 10.0));
        assert!(!within(10.001, 0.0, 10.0));
        assert!(!within(f64::NAN, 0.0, 10.0));
    }
}
