//! What the one-frame figures share (`brazil`, `nll`, `gof`, `roc`, `eff`, `forest`, `matrix`): reading a spec,
//! the page and frame they draw in, markers that may stick out of the frame, and the rows of their legends.

use std::path::Path;

use serde_json::Value;

use crate::render::axis::{pixel as pix, Divisions, HorizontalAxis};
use crate::render::pad::{Frame, PadRect};
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::{
    dotted_grid, draw_annotations, draw_axes_with_grid, draw_marker_with_edge, draw_meta_header,
    draw_ref_lines, place_legend, redraw_frame_ticks, LegendObstacles, LegendPos, LineStyle, Meta,
    RichLegendItem, TitleAlign,
};

/// A page is 20 cm wide, however many pixels that is.
const PAGE_WIDTH_PT: f64 = 566.929_133_858_267_7;

/// The JSON value of a spec's text.
pub(super) fn parse_json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))
}

/// Read the spec file at `path` with `from_json`; every error names the file.
pub(super) fn load<T>(
    path: &Path,
    from_json: impl Fn(&str) -> Result<T, String>,
) -> Result<T, String> {
    let named = |e: String| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(|e| named(e.to_string()))?;
    from_json(&text).map_err(named)
}

/// The decimals under "precision", 2 if not given. No double has more than 1074.
pub(super) fn precision(v: &Value) -> usize {
    let given = v.get("precision").and_then(Value::as_u64);
    given.map_or(2, |n| n.min(1074) as usize)
}

/// The smallest and largest of the finite `values`, if there are any.
pub(super) fn extremes(values: impl IntoIterator<Item = f64>) -> Option<(f64, f64)> {
    values
        .into_iter()
        .filter(|v| v.is_finite())
        .fold(None, |range, v| match range {
            None => Some((v, v)),
            Some((lo, hi)) => Some((v.min(lo), v.max(hi))),
        })
}

/// The indices of `x` in rising order of x.
pub(super) fn rising_order(x: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    order
}

/// A legend row with a text and no swatch; struct update syntax adds one.
pub(super) fn row(label: impl Into<String>) -> RichLegendItem {
    RichLegendItem {
        label: label.into(),
        fill: None,
        band_lines: None,
        line: None,
        marker: None,
        marker_edge: None,
    }
}

/// The colour of an `#RRGGBB` constant.
pub(super) fn hex(code: &str) -> Color {
    Color::hex(code).expect("a colour constant")
}

/// The colour of a line, its width in line units and its style.
pub(super) type Pen = (Color, f64, LineStyle);

/// A marker of a figure: its ROOT code, size, colour and the colour of its outline.
#[derive(Debug, Clone, Copy)]
pub(super) struct Marker {
    pub style: i32,
    pub size: f64,
    pub color: Color,
    pub edge: Option<Color>,
}

/// The empty page of a figure, `width` x `height` pixels unless the spec says otherwise.
pub(super) fn page(meta: &Meta, width: f64, height: f64) -> (Canvas, PadRect) {
    let (w, h) = (meta.width.unwrap_or(width), meta.height.unwrap_or(height));
    let pt = PAGE_WIDTH_PT / w;
    let mut canvas = Canvas::new(w, h, pt);
    canvas.set_page((w * pt).ceil(), (h * pt).ceil());
    (canvas, PadRect::canvas(w, h))
}

/// A figure while it is drawn: the canvas, and the frame being filled.
pub(super) struct Figure<'a> {
    pub canvas: Canvas,
    pub meta: &'a Meta,
    pub rect: PadRect,
    /// The text metrics of `rect`.
    pub pad: Pad,
    pub frame: Frame,
    /// What an automatically placed legend should avoid.
    pub obstacles: LegendObstacles,
    /// Markers inside the frame that its edge must not cut, with their pixel positions.
    unclipped: Vec<(Marker, f64, f64)>,
}

impl<'a> Figure<'a> {
    /// A figure on an empty [`page`], with its frame painted white.
    pub fn new(canvas: Canvas, rect: PadRect, meta: &'a Meta, frame: Frame) -> Self {
        let mut figure = Figure {
            canvas,
            meta,
            rect,
            pad: rect.text(),
            frame,
            obstacles: LegendObstacles::default(),
            unclipped: Vec::new(),
        };
        figure.open_frame(frame);
        figure
    }

    /// Go on in `frame`, painted white, with its ranges made [`showable`].
    pub fn open_frame(&mut self, frame: Frame) {
        let (xmin, xmax) = showable(frame.xmin, frame.xmax, frame.logx);
        let (ymin, ymax) = showable(frame.ymin, frame.ymax, frame.logy);
        self.frame = Frame {
            xmin,
            xmax,
            ymin,
            ymax,
            ..frame
        };
        self.box_frame(Some(Color::WHITE), None);
    }

    /// Fill or outline the frame.
    pub fn box_frame(&mut self, fill: Option<Color>, outline: Option<&Stroke>) {
        let f = &self.frame;
        self.canvas
            .rect(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top, fill, outline);
    }

    /// The pen of the frame and its ticks.
    pub fn frame_pen(&self) -> Stroke {
        Stroke::solid(
            Color::BLACK,
            self.meta.theme.frame_width * self.canvas.line_unit(),
        )
    }

    /// Both axes with the titles of the spec, and the grid.
    pub fn axes(&mut self, x_labels: bool) {
        let meta = self.meta;
        draw_axes_with_grid(
            &mut self.canvas,
            &self.pad,
            &self.rect,
            &self.frame,
            &meta.x_title,
            &meta.y_title,
            x_labels,
            meta.theme,
            meta.grid,
        );
    }

    /// The bottom axis alone; the theme's grid reaches up to `grid_top`.
    pub fn x_axis(&mut self, divisions: &Divisions, label_offset: f64, grid_top: f64) {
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
            grid_to: theme.grid.then_some(grid_top),
        }
        .draw(&mut self.canvas, &self.pad, &pen, &grid);
    }

    /// Ticks on the bottom edge, and on the top edge `top_share` times as long.
    pub fn x_ticks(&mut self, divisions: &Divisions, size: f64, top_share: f64) {
        let (f, pen) = (self.frame, self.frame_pen());
        let longest = size * (f.x1 - f.x0) / self.rect.w * self.rect.h;
        for t in &divisions.ticks {
            let x = f.x0 + t.at * (f.x1 - f.x0);
            let len = longest * 0.5f64.powi(t.rank as i32);
            self.canvas.line(x, f.bottom - len, x, f.bottom, &pen);
            self.canvas.line(x, f.top, x, f.top + len * top_share, &pen);
        }
    }

    /// The title below the bottom axis, for figures that draw this axis themselves.
    pub fn x_title(&mut self) {
        let f = &self.frame;
        let (x, align) = match self.meta.theme.title_align {
            TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
            TitleAlign::End => (f.x1, 32),
        };
        self.text(&self.meta.x_title, x, f.bottom + 54.0, 0.042, align)
            .draw(&mut self.canvas, &self.pad);
    }

    /// A label in the font of the theme, on whole pixels.
    pub fn text<'t>(&self, text: &'t str, x: f64, y: f64, size: f64, align: u8) -> Latex<'t> {
        Latex::new(text, pix(x), pix(y), size, self.meta.theme.font, align)
    }

    /// How wide a label is, in pixels.
    pub fn text_width(&self, text: &str, size: f64) -> f64 {
        self.text(text, 0.0, 0.0, size, 12).size(&self.pad).width
    }

    /// The canvas pixel of a point of the plot, however far outside the frame that is.
    pub fn at(&self, x: f64, y: f64) -> (f64, f64) {
        (self.px(x), self.py(y))
    }

    pub fn px(&self, x: f64) -> f64 {
        finite(self.frame.px(self.frame.ux(x)))
    }

    pub fn py(&self, y: f64) -> f64 {
        finite(self.frame.py(self.frame.uy(y)))
    }

    /// Clip what follows to the frame.
    pub fn begin_clip(&mut self) {
        let f = &self.frame;
        self.canvas
            .begin_clip(f.x0, f.top, f.x1 - f.x0, f.bottom - f.top);
    }

    /// A line across the frame at height `y` of the plot.
    pub fn level(&mut self, y: f64, (color, width, style): Pen) {
        let (f, py) = (self.frame, self.py(y));
        let pen = style.stroke(&self.canvas, color, width);
        self.canvas.line(f.x0, py, f.x1, py, &pen);
    }

    /// A curve through canvas pixels, which the legend avoids with `weight`.
    pub fn curve(&mut self, pixels: Vec<(f64, f64)>, (color, width, style): Pen, weight: f64) {
        let pen = style.stroke(&self.canvas, color, width);
        self.canvas.polyline(&pixels, &pen);
        self.obstacles.push_polyline(pixels, weight);
    }

    /// A marker at a point of the plot. Without `clip` it is left out when the point is outside the frame, and drawn
    /// whole by [`Figure::unclipped_markers`] otherwise.
    pub fn marker(&mut self, (x, y): (f64, f64), marker: Marker, clip: bool) {
        let f = &self.frame;
        let inside = within(x, f.xmin, f.xmax) && within(y, f.ymin, f.ymax);
        let pixel = self.at(x, y);
        self.marker_at(pixel, inside, marker, clip);
    }

    /// The same for a marker at a canvas pixel that is known to be `inside` the frame or not.
    pub fn marker_at(&mut self, (px, py): (f64, f64), inside: bool, marker: Marker, clip: bool) {
        if clip {
            self.draw_marker(marker, px, py);
        } else if inside {
            self.unclipped.push((marker, px, py));
        }
    }

    fn draw_marker(&mut self, m: Marker, px: f64, py: f64) {
        draw_marker_with_edge(&mut self.canvas, m.style, px, py, m.size, m.color, m.edge);
    }

    /// The markers that were kept back from the clipped part.
    pub fn unclipped_markers(&mut self) {
        for (marker, px, py) in std::mem::take(&mut self.unclipped) {
            self.draw_marker(marker, px, py);
        }
    }

    /// The reference lines of the spec.
    pub fn ref_lines(&mut self) {
        draw_ref_lines(
            &mut self.canvas,
            &self.pad,
            &self.frame,
            &self.meta.vlines,
            &self.meta.hlines,
            self.meta.theme,
        );
    }

    /// The annotations of the spec that are clipped to the frame, or those that are not.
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

    /// End the clipped part of a plain frame, and draw what goes on top of it: ticks, markers and annotations.
    pub fn finish_frame(&mut self) {
        self.annotations(true);
        self.canvas.end_clip();
        redraw_frame_ticks(&mut self.canvas, &self.rect, &self.frame, self.meta.theme);
        self.unclipped_markers();
        self.annotations(false);
    }

    /// The experiment's header; returns the pixel below what it puts inside the frame.
    pub fn header(&mut self) -> f64 {
        draw_meta_header(&mut self.canvas, &self.pad, &self.frame, self.meta, 0.042)
    }

    /// The legend, `inset` pixels from the frame and clear of a header that ends at `header_bottom`. Returns where it
    /// went.
    pub fn legend(
        &mut self,
        pos: LegendPos,
        rows: &[RichLegendItem],
        text_size: f64,
        inset: f64,
        header_bottom: f64,
    ) -> Option<(LegendPos, (f64, f64, f64, f64))> {
        place_legend(
            &mut self.canvas,
            &self.pad,
            &self.rect,
            &self.frame,
            self.meta,
            header_bottom,
            pos,
            rows,
            text_size,
            inset,
            &self.obstacles,
        )
    }
}

/// A pixel position that overflowed is put a million pixels off the page.
fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        1e6f64.copysign(v)
    }
}

/// A range an axis can show: finite, rising and, on a log axis, with an end above zero.
fn showable(lo: f64, hi: f64, log: bool) -> (f64, f64) {
    // far enough from the largest double that the width of the range is still a number
    let (lo, hi) = (lo.clamp(-1e307, 1e307), hi.clamp(-1e307, 1e307));
    if lo.is_nan() || hi.is_nan() {
        (0.0, 1.0)
    } else if log && hi <= 1e-300 {
        (0.1, 1.0)
    } else if hi > lo {
        (lo, hi)
    } else if log {
        (0.5 * hi, 2.0 * hi)
    } else {
        let room = (1e-3 * lo.abs()).max(0.5);
        (lo - room, lo + room)
    }
}

/// Whether `v` is between `lo` and `hi`, give or take a millionth of the range.
pub(super) fn within(v: f64, lo: f64, hi: f64) -> bool {
    let slack = (hi - lo).abs() * 1e-6 + 1e-9;
    v >= lo - slack && v <= hi + slack
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_range_becomes_one_an_axis_can_show() {
        assert_eq!(showable(1.0, 2.0, false), (1.0, 2.0));
        assert_eq!(showable(1.0, 2.0, true), (1.0, 2.0));
        assert_eq!(showable(3.0, 3.0, false), (2.5, 3.5));
        assert_eq!(showable(-1e6, -1e6, false), (-1.001e6, -9.99e5));
        assert_eq!(showable(3.0, 3.0, true), (1.5, 6.0));
        assert_eq!(showable(-5.0, 0.0, true), (0.1, 1.0));
        assert_eq!(showable(5.0, -5.0, false), (4.5, 5.5));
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
    fn extremes_skip_what_is_not_finite() {
        let values = [f64::NAN, 2.0, f64::INFINITY, -1.0, f64::NEG_INFINITY];
        assert_eq!(extremes(values), Some((-1.0, 2.0)));
        assert_eq!(extremes([f64::NAN]), None);
        assert_eq!(extremes([]), None);
    }

    #[test]
    fn within_forgives_a_millionth_of_the_range() {
        assert!(within(10.000_001, 0.0, 10.0));
        assert!(!within(10.001, 0.0, 10.0));
        assert!(!within(f64::NAN, 0.0, 10.0));
    }

    #[test]
    fn decimals_stop_where_a_double_does() {
        let precision_of = |v: Value| precision(&serde_json::json!({ "precision": v }));
        assert_eq!(precision_of(3.into()), 3);
        assert_eq!(precision_of(u64::MAX.into()), 1074);
        assert_eq!(precision_of((-1).into()), 2);
        assert_eq!(precision_of("3".into()), 2);
    }
}
