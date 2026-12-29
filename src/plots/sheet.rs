//! What the framed plots do around their marks: the page, the frame with its axes, the clipping, the header, the
//! title, the legend, and a lower pad on the same x axis.

use crate::render::axis::{pixel as pix, Divisions, HorizontalAxis, Side, VerticalAxis};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::{
    dotted_grid, draw_annotations, draw_axes_with_grid, draw_marker_with_edge, draw_meta_header,
    draw_mirrored_ticks, draw_ref_lines, draw_vline, frame_divisions, frame_pen, outline_frame,
    place_legend_with_scorer, redraw_frame_ticks, Experiment, GridConfig, LabelLoc,
    LegendObstacles, LegendPos, Meta, RefLine, RichLegendItem, TitleAlign, PAPER_WIDTH,
};

/// The margins around the frame, as fractions of the page.
pub(crate) struct Margins {
    pub left: f64,
    pub right: f64,
    pub bottom: f64,
    pub top: f64,
}

/// How a marker looks, and whether the frame cuts it.
#[derive(Clone, Copy)]
pub(crate) struct MarkerLook {
    pub style: i32,
    pub size: f64,
    pub color: Color,
    pub edge: Option<Color>,
    pub clip: bool,
}

/// A figure in the making: its page and its main frame.
pub(crate) struct Sheet<'a> {
    pub c: Canvas,
    pub meta: &'a Meta,
    pub pad_rect: PadRect,
    pub pad: Pad,
    pub f: Frame,
    /// What an automatically placed legend should not cover.
    pub obstacles: LegendObstacles,
    /// Markers that the frame does not cut: they are drawn once its clipping has ended.
    whole_markers: Vec<(f64, f64, MarkerLook)>,
}

impl<'a> Sheet<'a> {
    /// A page of `size` pixels, unless `meta` asks for another width or height, with a white frame showing the
    /// ranges `x` and `y`.
    pub fn new(
        meta: &'a Meta,
        size: (f64, f64),
        margins: Margins,
        x: (f64, f64),
        y: (f64, f64),
    ) -> Self {
        let (w, h) = (meta.width.unwrap_or(size.0), meta.height.unwrap_or(size.1));
        let pt = PAPER_WIDTH / w;
        let mut c = Canvas::new(w, h, pt);
        c.set_page((w * pt).ceil(), (h * pt).ceil());
        let pad_rect = PadRect::canvas(w, h);
        let Margins {
            left,
            right,
            bottom,
            top,
        } = margins;
        let mut f = pad_rect.frame(left, right, bottom, top, x.0, x.1, y.0, y.1);
        f.logx = meta.log_x;
        f.logy = meta.log_y;
        fill_white(&mut c, &f);
        Self {
            c,
            meta,
            pad_rect,
            pad: pad_rect.text(),
            f,
            obstacles: LegendObstacles::default(),
            whole_markers: Vec::new(),
        }
    }

    /// The axes with their titles; without `x_labels`, the x axis belongs to a lower pad.
    pub fn axes(&mut self, x_labels: bool, grid: GridConfig) {
        draw_axes_with_grid(
            &mut self.c,
            &self.pad,
            &self.pad_rect,
            &self.f,
            &self.meta.x_title,
            &self.meta.y_title,
            x_labels,
            self.meta.theme,
            grid,
        );
    }

    /// From here on, nothing shows outside the frame.
    pub fn begin_clip(&mut self) {
        clip_to(&mut self.c, &self.f);
    }

    pub fn ref_lines(&mut self, vlines: &[RefLine], hlines: &[RefLine]) {
        let theme = self.meta.theme;
        draw_ref_lines(&mut self.c, &self.pad, &self.f, vlines, hlines, theme);
    }

    /// Whether the y axis has a place for `y`, inside or outside the frame.
    pub fn shows(&self, y: f64) -> bool {
        !(self.f.logy && y <= 0.0)
    }

    /// The low end of the y axis for marks that reach below it. On a log axis that is somewhat below the frame.
    pub fn floor(&self) -> f64 {
        axis_floor(self.f.logy, self.f.ymin)
    }

    /// Pixel x of `x`; on a log axis, not further left than somewhat outside the frame.
    pub fn x(&self, x: f64) -> f64 {
        let f = &self.f;
        f.px(f.ux(if f.logx {
            x.max(axis_floor(true, f.xmin))
        } else {
            x
        }))
    }

    /// Pixel y of `y`; on a log axis, not below the floor.
    pub fn y(&self, y: f64) -> f64 {
        if self.f.logy {
            self.y_above_floor(y)
        } else {
            self.f.py(y)
        }
    }

    /// Pixel y of `y`, or of the floor if `y` is below it.
    pub fn y_above_floor(&self, y: f64) -> f64 {
        self.f.py(self.f.uy(y.max(self.floor())))
    }

    /// The pixels of a curve, which goes along the floor where it is below it.
    pub fn curve(&self, x: &[f64], y: &[f64]) -> Vec<(f64, f64)> {
        x.iter()
            .zip(y)
            .map(|(&x, &y)| (self.f.px(self.f.ux(x)), self.y_above_floor(y)))
            .collect()
    }

    /// A marker at the data point `at` on a bar from `low` to `high`.
    pub fn data_point(
        &mut self,
        at: (f64, f64),
        (low, high): (f64, f64),
        pen: &Stroke,
        look: MarkerLook,
    ) {
        let f = self.f;
        let (x, y) = (f.px(f.ux(at.0)), self.y_above_floor(at.1));
        let (bottom, top) = (self.y_above_floor(low), self.y_above_floor(high));
        self.c.line(x, bottom, x, top, pen);
        self.obstacles.push_segment((x, bottom), (x, top), 0.7);
        self.obstacles.push_point(x, y, 1.0);
        self.marker(f, (x, y), at, look);
    }

    /// Draw a marker for the data point `at` of the frame `f`, now or, if the frame must not cut it, with
    /// [`Self::whole_markers`].
    pub fn marker(&mut self, f: Frame, pixel: (f64, f64), at: (f64, f64), look: MarkerLook) {
        if look.clip {
            draw_marker(&mut self.c, pixel.0, pixel.1, look);
        } else if on_frame(&f, at) {
            self.whole_markers.push((pixel.0, pixel.1, look));
        }
    }

    /// Draw the markers that were waiting for the clipping to end.
    pub fn whole_markers(&mut self) {
        for (x, y, look) in std::mem::take(&mut self.whole_markers) {
            draw_marker(&mut self.c, x, y, look);
        }
    }

    pub fn annotations(&mut self, clipped: bool) {
        draw_annotations(
            &mut self.c,
            &self.pad,
            &self.pad_rect,
            &self.f,
            &self.meta.annotations,
            self.meta.theme.font,
            clipped,
        );
    }

    /// End the clipping and draw the frame again on top of the marks.
    pub fn end_clip(&mut self) {
        self.annotations(true);
        self.c.end_clip();
        redraw_frame_ticks(&mut self.c, &self.pad_rect, &self.f, self.meta.theme);
    }

    /// What goes on top of the finished frame: whole markers, annotations, the header. Returns the bottom of the
    /// header's lines inside the frame.
    pub fn header(&mut self) -> f64 {
        self.whole_markers();
        self.annotations(false);
        draw_meta_header(&mut self.c, &self.pad, &self.f, self.meta, 0.042)
    }

    /// The title, centred above the frame, and above the header if that is there too.
    pub fn title(&mut self) {
        if self.meta.title.is_empty() {
            return;
        }
        let height = self.pad.height;
        let (size, y) = if title_tops_header(self.meta) {
            let header = (0.042 * height * 1.10).max(24.0);
            let y = self.f.top - 10.0 - header - 8.0;
            (0.038, y.max(0.038 * height + 6.0))
        } else {
            (0.040, self.f.top - 12.0)
        };
        let x = 0.5 * (self.f.x0 + self.f.x1);
        Latex::new(
            &self.meta.title,
            pix(x),
            pix(y),
            size,
            self.meta.theme.font,
            21,
        )
        .draw(&mut self.c, &self.pad);
    }

    /// Place and draw the legend. Returns where it went.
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

    /// [`Self::legend`] with `extra_score` added to the score of every rectangle tried.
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
            &mut self.c,
            &self.pad,
            &self.pad_rect,
            &self.f,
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

fn draw_marker(c: &mut Canvas, x: f64, y: f64, look: MarkerLook) {
    draw_marker_with_edge(c, look.style, x, y, look.size, look.color, look.edge);
}

fn fill_white(c: &mut Canvas, f: &Frame) {
    let (w, h) = (f.x1 - f.x0, f.bottom - f.top);
    c.rect(f.x0, f.top, w, h, Some(Color::WHITE), None);
}

fn clip_to(c: &mut Canvas, f: &Frame) {
    c.begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);
}

/// Where marks that reach below the low end `min` of an axis stop: on a log axis somewhat below the frame.
pub(crate) fn axis_floor(log: bool, min: f64) -> f64 {
    if log {
        min * 0.5
    } else {
        min
    }
}

/// The low end of a log axis for data between `lowest`, the smallest positive value, and `highest`.
pub(crate) fn log_axis_start(lowest: f64, highest: f64) -> f64 {
    if lowest.is_finite() && lowest > 0.0 {
        10f64.powf((lowest * 0.4).log10().floor())
    } else {
        1e-3 * highest
    }
}

/// Canvas pixels of a data point; `None` if a log axis cannot show it.
pub(crate) fn to_pixel(f: &Frame, x: f64, y: f64) -> Option<(f64, f64)> {
    let shown = (!f.logx || x > 0.0) && (!f.logy || y > 0.0);
    shown.then(|| (f.px(f.ux(x)), f.py(f.uy(y))))
}

/// Whether a data point lies in the frame or on its border.
pub(crate) fn on_frame(f: &Frame, (x, y): (f64, f64)) -> bool {
    let within = |v: f64, lo: f64, hi: f64| {
        let slack = (hi - lo).abs() * 1e-6 + 1e-9;
        v >= lo - slack && v <= hi + slack
    };
    within(x, f.xmin, f.xmax) && within(y, f.ymin, f.ymax)
}

/// Whether the title has to go above a header row that is above the frame itself.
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

/// The range given for an axis in `meta`, which a log axis needs to be positive.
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

/// The look of a [`LowerPad`]'s axes.
pub(crate) struct LowerAxes {
    pub y_label_size: f64,
    /// Length of the y axis' own ticks.
    pub y_tick_size: f64,
    /// Whether dotted lines go up from the major x ticks.
    pub x_grid: bool,
}

/// The pad below a main frame, for ratios or pulls on the same x axis.
pub(crate) struct LowerPad {
    pub f: Frame,
    x_ticks: Divisions,
    y_ticks: Divisions,
}

impl LowerPad {
    /// A white frame below the main one of `s`, showing the range `y`.
    pub fn new(s: &mut Sheet, y: (f64, f64)) -> Self {
        let f = Frame {
            top: s.pad_rect.y(1.0 - 0.69),
            bottom: s.pad_rect.y(0.12),
            ymin: y.0,
            ymax: y.1,
            logy: false,
            ..s.f
        };
        fill_white(&mut s.c, &f);
        let (x_ticks, y_ticks) = frame_divisions(&f, &s.pad_rect, 505);
        Self {
            f,
            x_ticks,
            y_ticks,
        }
    }

    pub fn grid(&self, s: &mut Sheet) {
        super::draw_grid_lines(
            &mut s.c,
            &self.f,
            &self.x_ticks,
            &self.y_ticks,
            s.meta.grid,
            Color(0.75, 0.75, 0.75),
            1.0,
        );
    }

    pub fn axes(&self, s: &mut Sheet, look: LowerAxes) {
        let (f, theme) = (&self.f, s.meta.theme);
        let (pen, grid) = (frame_pen(&s.c, theme), dotted_grid(&s.c));
        HorizontalAxis {
            y: f.bottom,
            left: f.x0,
            right: f.x1,
            pad_w: s.pad_rect.w,
            pad_h: s.pad_rect.h,
            divisions: &self.x_ticks,
            tick_size: theme.x_tick_size,
            down: false,
            labels: true,
            label_size: 0.036,
            label_offset: 0.008,
            font: theme.font,
            grid_to: look.x_grid.then_some(f.top),
        }
        .draw(&mut s.c, &s.pad, &pen, &grid);
        VerticalAxis {
            x: f.x0,
            bottom: f.bottom,
            top: f.top,
            canvas: (s.pad_rect.w, s.pad_rect.h),
            side: Side::Left,
            divisions: &self.y_ticks,
            log: false,
            tick_size: look.y_tick_size,
            label_size: look.y_label_size,
            label_offset: 0.008,
            font: theme.font,
            grid_to: None,
        }
        .draw(&mut s.c, &s.pad, &pen, &grid);
    }

    /// From here on, nothing shows outside the pad.
    pub fn begin_clip(&self, s: &mut Sheet) {
        clip_to(&mut s.c, &self.f);
    }

    /// The vertical reference lines of the main frame go on here, without their labels.
    pub fn vlines(&self, s: &mut Sheet) {
        for line in &s.meta.vlines {
            draw_vline(&mut s.c, &self.f, line);
        }
    }

    /// End the clipping and draw the frame again on top, with ticks of these sizes on all four sides.
    pub fn end_clip(&self, s: &mut Sheet, x_tick_size: f64, y_tick_size: f64) {
        s.c.end_clip();
        let pen = frame_pen(&s.c, s.meta.theme);
        draw_mirrored_ticks(
            &mut s.c,
            &s.pad_rect,
            &self.f,
            (&self.x_ticks, x_tick_size),
            (&self.y_ticks, y_tick_size),
            &pen,
        );
        outline_frame(&mut s.c, &self.f, &pen);
        s.whole_markers();
    }

    /// The title of the x axis with its baseline at `x_title_y`, and `title` beside the pad at `title_x`.
    pub fn titles(&self, s: &mut Sheet, x_title_y: f64, title: &str, title_x: f64) {
        let (f, theme) = (&self.f, s.meta.theme);
        if !s.meta.x_title.is_empty() {
            let (x, align) = match theme.title_align {
                TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
                TitleAlign::End => (f.x1, 32),
            };
            Latex::new(
                &s.meta.x_title,
                pix(x),
                pix(x_title_y),
                0.042,
                theme.font,
                align,
            )
            .draw(&mut s.c, &s.pad);
        }
        if !title.is_empty() {
            let y = 0.5 * (f.top + f.bottom);
            Latex::new(title, pix(title_x), pix(y), 0.036, theme.font, 22)
                .angle(90.0)
                .draw(&mut s.c, &s.pad);
        }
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
}
