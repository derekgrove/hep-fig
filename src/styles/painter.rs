//! What the figures drawn in one pad share: the canvas with the pad on it, and ROOT's way of placing texts, axes,
//! axis titles and the names of bins.

use crate::plots::{Experiment, Theme, TitleAlign};
use crate::render::axis::{self, pixel, Divisions, HorizontalAxis, Side, VerticalAxis};
use crate::render::hist;
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::Preset;

/// The width of ROOT's PDF pages (20 cm) in points.
pub(super) const PAGE_WIDTH: f64 = 566.929_133_858_267_7;
/// TH1's default line colour (ROOT 602).
pub(super) const HIST_LINE: Color = Color(0.0, 0.0, 0.6);
/// ROOT draws the names of bins at this share of the axis's label size.
pub(super) const BIN_LABEL: f64 = 0.66666;

/// ROOT keeps sizes, margins and offsets in single precision.
pub(super) fn f32v(v: f64) -> f64 {
    v as f32 as f64
}

/// The smallest and the largest of some numbers.
pub(super) fn span(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let ends = values.map(|v| (v, v));
    ends.reduce(|(lo, hi), (v, _)| (lo.min(v), hi.max(v)))
}

/// Whether an axis can show a value: a number small enough to compute a range from.
pub(super) fn drawable(v: f64) -> bool {
    v.abs() < 1e307
}

/// How the names of bins are written under their axis: the angle in degrees and the alignment.
pub(super) type Turn = (f64, u8);
pub(super) const UPRIGHT: Turn = (0.0, 23);
pub(super) const TILTED: Turn = (-20.0, 12);
pub(super) const VERTICAL: Turn = (90.0, 32);

/// The look of a figure: the experiment's own in the generic layout. The classic layout has CMS's look whatever the
/// experiment, which is ROOT's: Helvetica, grid lines, thin frames and centred titles.
pub(super) fn theme(preset: Preset, experiment: Option<Experiment>) -> Theme {
    let shown = match preset {
        Preset::Generic => experiment.unwrap_or_default(),
        Preset::Ku => Experiment::Cms,
    };
    Theme::for_experiment(shown, None, None, None, None)
}

/// An empty canvas of `w` x `h` pixels, each `pt` points wide, on a page of whole points.
pub(super) fn page(w: f64, h: f64, pt: f64) -> Canvas {
    let mut canvas = Canvas::new(w, h, pt);
    canvas.set_page((w * pt).ceil(), (h * pt).ceil());
    canvas
}

/// A text anchored at the whole pixel at (x, y).
pub(super) fn label(s: &str, x: f64, y: f64, size: f64, font: u16, align: u8) -> Latex<'_> {
    Latex::new(s, pixel(x), pixel(y), size, font, align)
}

/// The width of a text in pixels.
pub(super) fn text_width(s: &str, size: f64, font: u16, pad: &Pad) -> f64 {
    Latex::new(s, 0.0, 0.0, size, font, 11).size(pad).width
}

/// `size`, or the smaller size at which the text is `room` pixels wide.
pub(super) fn fitted(s: &str, size: f64, font: u16, room: f64, pad: &Pad) -> f64 {
    let width = text_width(s, size, font, pad);
    if width > room {
        size * (room / width)
    } else {
        size
    }
}

/// ROOT's way of writing bin names of size `size`: upright while each is narrower than its bin, `room` pixels, else
/// tilted down; vertical beyond 50 bins.
pub(super) fn bin_label_turn(
    labels: &[String],
    size: f64,
    font: u16,
    room: f64,
    pad: &Pad,
) -> Turn {
    if labels.len() > 50 {
        VERTICAL
    } else if labels
        .iter()
        .any(|l| text_width(l, size, font, pad) >= room)
    {
        TILTED
    } else {
        UPRIGHT
    }
}

/// ROOT's line style 3: 1 point on, 2 points off.
pub(super) fn dotted(canvas: &Canvas) -> Stroke {
    let pt = canvas.pt_per_px();
    Stroke::dashed(Color::BLACK, canvas.line_unit(), vec![1.0 / pt, 2.0 / pt])
}

/// Where a title goes along an axis running from `from` to `to`, and its alignment.
fn title_anchor(align: TitleAlign, from: f64, to: f64) -> (f64, u8) {
    match align {
        TitleAlign::Center => (0.5 * (from + to), 22),
        TitleAlign::End => (to, 32),
    }
}

/// A canvas and the pad being drawn on it.
pub(super) struct Painter {
    pub canvas: Canvas,
    /// The pad; ticks and the distances of labels and titles are fractions of its size.
    pub pad: PadRect,
    pub text: Pad,
    pub frame: Frame,
    pub font: u16,
    pub title_align: TitleAlign,
    /// The lines of the frame and the axes, and the dotted grid lines.
    pub line: Stroke,
    pub grid: Stroke,
    pub has_grid: bool,
}

impl Painter {
    pub fn new(canvas: Canvas, pad: PadRect, frame: Frame, theme: &Theme) -> Painter {
        Painter {
            line: Stroke::solid(Color::BLACK, theme.frame_width * canvas.line_unit()),
            grid: dotted(&canvas),
            has_grid: theme.grid,
            canvas,
            pad,
            text: pad.text(),
            frame,
            font: theme.font,
            title_align: theme.title_align,
        }
    }

    /// Write a text at the whole pixel at (x, y).
    pub fn write(&mut self, s: &str, x: f64, y: f64, size: f64, align: u8) {
        label(s, x, y, size, self.font, align).draw(&mut self.canvas, &self.text);
    }

    /// Write a text turned by an angle.
    pub fn write_turned(&mut self, s: &str, x: f64, y: f64, size: f64, (angle, align): Turn) {
        label(s, x, y, size, self.font, align)
            .angle(angle)
            .draw(&mut self.canvas, &self.text);
    }

    /// Write a text that reads upwards.
    pub fn write_up(&mut self, s: &str, x: f64, y: f64, size: f64, align: u8) {
        self.write_turned(s, x, y, size, (90.0, align));
    }

    /// Go on in another pad.
    pub fn enter(&mut self, pad: PadRect, frame: Frame) {
        (self.pad, self.text, self.frame) = (pad, pad.text(), frame);
    }

    /// The pad as ROOT clears it: a white box.
    pub fn blank_pad(&mut self) {
        let (x0, y0) = (self.pad.x, self.pad.y);
        let (x1, y1) = (x0 + self.pad.w, y0 + self.pad.h);
        self.canvas.root_box(x0, y0, x1, y1, Color::WHITE, 1.0);
    }

    /// ROOT's TFrame: a white box, then its outline.
    pub fn frame_box(&mut self) {
        let f = &self.frame;
        self.canvas
            .root_box(f.x0, f.top, f.x1, f.bottom, Color::WHITE, 1.0);
        self.outline(None);
    }

    /// The outline of the frame, filled with `fill`.
    pub fn outline(&mut self, fill: Option<Color>) {
        let f = &self.frame;
        let (w, h) = (f.x1 - f.x0, f.bottom - f.top);
        self.canvas.rect(f.x0, f.top, w, h, fill, Some(&self.line));
    }

    /// The axis lines and, in a theme with a grid, dotted lines at the labelled ticks, as ROOT paints them under a
    /// histogram.
    pub fn draw_grid(&mut self, x: &Divisions, y: &Divisions) {
        if self.has_grid {
            hist::grid_only(&mut self.canvas, &self.frame, x, y, &self.line, &self.grid);
        }
    }

    /// The frame's bottom edge.
    pub fn bottom_line(&mut self) {
        let f = &self.frame;
        self.canvas.line(f.x0, f.bottom, f.x1, f.bottom, &self.line);
    }

    /// The frame's left edge.
    pub fn left_line(&mut self) {
        let f = &self.frame;
        self.canvas.line(f.x0, f.bottom, f.x0, f.top, &self.line);
    }

    /// The histogram that carries the axes: `n` empty bins, a line at the row `y` drawn bin by bin as ROOT does.
    pub fn empty_histogram(&mut self, n: usize, y: f64) {
        let mut steps = vec![(self.frame.x0, y)];
        for i in 1..n {
            steps.extend([(self.frame.px(i as f64 + 0.5), y); 2]);
        }
        steps.push((self.frame.px(n as f64 + 0.5), y));
        let line = Stroke::solid(HIST_LINE, self.canvas.line_unit());
        self.canvas.polyline(&steps, &line);
    }

    /// The names of the bins under the frame; bin i is centred on x = i.
    pub fn bin_labels<S: AsRef<str>>(&mut self, labels: &[S], size: f64, turn: Turn) {
        let f = self.frame;
        let y = f.bottom + 3.0 * 0.005 * (f.bottom - f.top);
        for (i, l) in labels.iter().enumerate() {
            self.write_turned(l.as_ref(), f.px(i as f64 + 1.0), y, size, turn);
        }
    }

    /// Ticks at the edges of `n` bins, `size` of the axis long; with `grid`, a dotted line up from every major one.
    pub fn bin_ticks(&mut self, n: usize, size: f64, grid: bool) {
        let f = &self.frame;
        let length = size * (f.x1 - f.x0).min(self.pad.w) / self.pad.w * self.pad.h;
        for t in axis::label_ticks(n) {
            let x = f.x0 + t.at * (f.x1 - f.x0);
            let top = f.bottom - length * 0.5f64.powi(t.rank as i32);
            self.canvas.line(x, top, x, f.bottom, &self.line);
            if grid && t.rank == 0 {
                self.canvas.line(x, f.top, x, f.bottom, &self.grid);
            }
        }
    }

    /// The x axis along the frame's bottom edge, with the usual ticks and label distance.
    pub fn bottom_axis<'d>(&self, divisions: &'d Divisions, label_size: f64) -> HorizontalAxis<'d> {
        HorizontalAxis {
            y: self.frame.bottom,
            left: self.frame.x0,
            right: self.frame.x1,
            pad_w: self.pad.w,
            pad_h: self.pad.h,
            divisions,
            tick_size: 0.03,
            down: false,
            labels: label_size > 0.0,
            label_size,
            label_offset: 0.005,
            font: self.font,
            grid_to: None,
        }
    }

    /// The y axis along the frame's left edge, with the usual ticks and label distance.
    pub fn left_axis<'d>(&self, divisions: &'d Divisions, label_size: f64) -> VerticalAxis<'d> {
        VerticalAxis {
            x: self.frame.x0,
            bottom: self.frame.bottom,
            top: self.frame.top,
            canvas: (self.pad.w, self.pad.h),
            side: Side::Left,
            divisions,
            log: false,
            tick_size: 0.03,
            label_size,
            label_offset: 0.005,
            font: self.font,
            grid_to: None,
        }
    }

    pub fn draw_bottom_axis(&mut self, axis: &HorizontalAxis) {
        axis.draw(&mut self.canvas, &self.text, &self.line, &self.grid);
    }

    pub fn draw_left_axis(&mut self, axis: &VerticalAxis) {
        axis.draw(&mut self.canvas, &self.text, &self.line, &self.grid);
    }

    /// The x axis title; `offset` is ROOT's title offset.
    pub fn x_title(&mut self, title: &str, size: f64, offset: f64) {
        let f = &self.frame;
        let (x, align) = title_anchor(self.title_align, f.x0, f.x1);
        let y = f.bottom + 1.6 * size * offset * self.pad.h;
        self.write(title, x, y, size, align);
    }

    /// The y axis title, turned to read upwards.
    pub fn y_title(&mut self, title: &str, size: f64, offset: f64) {
        let f = &self.frame;
        let (y, align) = title_anchor(self.title_align, f.bottom, f.top);
        let x = f.x0 - 1.6 * size * offset * self.pad.w;
        self.write_up(title, x, y, size, align);
    }
}
