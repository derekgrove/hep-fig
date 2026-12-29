//! The frame of a panel with its axes, their titles, and the grid lines.

use crate::plots::theme::LabelLoc;
use crate::plots::{LineStyle, TitleAlign};
use crate::render::axis::{
    self, draw_bracket_tiers_styled, AxisOptions, Divisions, HorizontalAxis, Side, TickDir,
    VerticalAxis,
};
use crate::render::{Color, Stroke};
use crate::scene::layout::{build_categorical_x_axis, panel_label_loc, tick_outward_px};

use super::{x_ndiv, Painter};

/// Ticks and labels between `lo` and `hi` on an axis `length` text heights long.
pub(super) fn divisions(lo: f64, hi: f64, log: bool, ndiv: i32, length: f64) -> Divisions {
    if log {
        axis::log(lo, hi, 6, length)
    } else {
        axis::linear(lo, hi, ndiv)
    }
}

fn options(ticks: TickDir, color: Option<Color>) -> AxisOptions {
    AxisOptions::new().tick_dir(ticks).with_color(color)
}

/// Where grid lines go on an axis `size` pixels long: the distance from its start and the rank of the tick.
fn grid_marks(divisions: &Divisions, n_categories: usize, size: f64) -> Vec<(f64, u8)> {
    if n_categories > 0 {
        let width = size / n_categories as f64;
        return (1..n_categories).map(|k| (k as f64 * width, 0)).collect();
    }
    let ticks = divisions.ticks.iter();
    ticks
        .filter(|tick| tick.at > 1e-6 && tick.at < 1.0 - 1e-6)
        .map(|tick| (tick.at * size, tick.rank))
        .collect()
}

impl Painter<'_> {
    /// Draw the grid lines, under the layers or on top of a heatmap. A heatmap gets them only if asked for.
    pub(super) fn grid_lines(&mut self, has_heatmap: bool) {
        let grid = self.panel.grid;
        if grid.style.is_none() || (has_heatmap && !grid.explicit) {
            return;
        }
        let is_light = has_heatmap && grid.over_heatmap;
        let (gray, default_alpha) = if is_light { (0.88, 0.55) } else { (0.78, 0.90) };
        let color = grid.color.unwrap_or(Color(gray, gray, gray));
        let alpha = if grid.color.is_some() || grid.alpha < 1.0 {
            grid.alpha
        } else {
            default_alpha
        };
        let major = grid.style.stroke(self.c, color, grid.width);
        let minor = LineStyle::Dotted.stroke(self.c, color, (grid.width * 0.72).max(0.45));
        let minor_alpha = (alpha * 0.55).clamp(0.08, 1.0);

        let f = self.frames.y1;
        let n = self.panel.x_axis.categories.len();
        for (offset, rank) in grid_marks(self.xdiv, n, f.x1 - f.x0) {
            let x = f.x0 + offset;
            if rank == 0 && grid.x {
                self.c.line_alpha(x, f.top, x, f.bottom, &major, alpha);
            } else if rank == 1 && grid.minor_x {
                (self.c).line_alpha(x, f.top, x, f.bottom, &minor, minor_alpha);
            }
        }
        let n = self.panel.y_axis.categories.len();
        for (offset, rank) in grid_marks(self.ydiv, n, f.bottom - f.top) {
            let y = f.bottom - offset;
            if rank == 0 && grid.y {
                self.c.line_alpha(f.x0, y, f.x1, y, &major, alpha);
            } else if rank == 1 && grid.minor_y {
                self.c.line_alpha(f.x0, y, f.x1, y, &minor, minor_alpha);
            }
        }
    }

    /// Draw the frame and its four axes.
    pub(super) fn axes(&mut self) {
        let f = self.frames.y1;
        let pen = self.pen(Color::BLACK, self.spec.theme.frame_width);
        (self.c).rect(f.x0, f.top, self.w, self.h, None, Some(&pen));

        let em = self.em();
        let font = self.text.font;
        let tick = self.by_kind(5.5, 8.5);
        let label_size = self.by_kind(0.034, 0.036);
        let x = HorizontalAxis {
            y: f.bottom,
            left: f.x0,
            right: f.x1,
            pad_w: em,
            pad_h: em,
            divisions: self.xdiv,
            tick_size: tick * em / (self.w * em).max(1.0),
            down: false,
            labels: self.pl.draw_x_labels,
            label_size: self.panel.x_axis.label_size.unwrap_or(label_size),
            label_offset: 0.010,
            font,
            grid_to: None,
        };
        let small = !self.pl.is_inset && self.h < 145.0;
        let label_size = if small { 0.032 } else { label_size };
        let y = VerticalAxis {
            x: f.x0,
            bottom: f.bottom,
            top: f.top,
            canvas: (em, em),
            side: Side::Left,
            divisions: self.ydiv,
            log: f.logy,
            tick_size: tick * em / (self.h * em).max(1.0),
            label_size: self.panel.y_axis.label_size.unwrap_or(label_size),
            label_offset: 0.010,
            font,
            grid_to: None,
        };
        self.x_axis(&x, tick, &pen);
        self.x2_axis(&x, tick, &pen);
        self.y_axis(&y, tick, &pen);
        self.y2_axis(&y, &pen);
    }

    fn title_size(&self) -> f64 {
        self.by_kind(0.038, 0.040)
    }

    fn x_axis(&mut self, numeric: &HorizontalAxis, tick: f64, pen: &Stroke) {
        let (f, pad, em) = (self.frames.y1, self.text.pad, self.em());
        let axis = &self.panel.x_axis;
        let has_labels = self.pl.draw_x_labels;
        let mut below = f.bottom;
        let n = axis.categories.len();
        if n > 0 {
            let width = self.w / n as f64;
            let edges = (0..=n).map(|k| f.x0 + k as f64 * width);
            if has_labels {
                let font = self.text.font;
                let labels = build_categorical_x_axis(self.panel, f.x0, f.x1, f.bottom, pad, font);
                labels.draw(self.c, pad);
                below = f.bottom + labels.needed_bottom_margin(pad);
                if !axis.brackets.is_empty() {
                    below = draw_bracket_tiers_styled(
                        self.c,
                        f.x0,
                        f.x1,
                        n,
                        &axis.brackets,
                        below - 2.0,
                        self.pl.bracket_font_size,
                        font,
                        Color(0.35, 0.35, 0.35),
                        Color::BLACK,
                        pad,
                    );
                }
            } else {
                for x in edges.clone() {
                    self.c.line(x, f.bottom, x, f.bottom - tick * 0.85, pen);
                }
            }
            if self.panel.x2_axis.is_none() {
                for x in edges {
                    self.c.line(x, f.top, x, f.top + tick * 0.85, pen);
                }
            }
        } else {
            let options = options(axis.tick_dir, axis.color);
            numeric.draw_with_options(self.c, &pad, pen, pen, options);
            if self.panel.x2_axis.is_none() {
                for t in &numeric.divisions.ticks {
                    let x = f.x0 + t.at * self.w;
                    let length = tick * 0.5f64.powi(t.rank as i32);
                    self.c.line(x, f.top, x, f.top + length, pen);
                }
            }
            if has_labels {
                let size = numeric.label_size;
                let has_powers = (numeric.divisions.labels.iter()).any(|l| l.text.contains('^'));
                let raised = if has_powers { 0.18 * size } else { 0.0 };
                below = f.bottom
                    + tick_outward_px(axis.tick_dir, tick)
                    + (0.010 + raised + 0.95 * size) * em
                    + 4.0;
                let exponent = numeric.divisions.exponent;
                if !f.logx && exponent != 0 {
                    let text = axis::exponent_text(exponent);
                    let extent = self.text.measure(&text, 0.032);
                    let y = below + extent.over;
                    let label = self.text.label(&text, f.x1, y, 0.032, 31);
                    label.draw(self.c, &pad);
                    // A title in the middle goes below the exponent, one at the end beside it.
                    if self.spec.theme.title_align == TitleAlign::Center {
                        below = y + extent.under + 4.0;
                    }
                }
            }
        }

        if has_labels && !axis.title.is_empty() {
            let size = self.title_size();
            let y = below + 0.5 * self.text.measure(&axis.title, size).height() + 5.0;
            let (x, align) = match self.spec.theme.title_align {
                TitleAlign::Center => (0.5 * (f.x0 + f.x1), 22),
                TitleAlign::End => (f.x1, 32),
            };
            let title = self.text.label(&axis.title, x, y, size, align);
            let title = title.color(axis.color.unwrap_or(Color::BLACK));
            title.draw(self.c, &pad);
        }
    }

    /// Draw the second x axis on the top edge.
    fn x2_axis(&mut self, below: &HorizontalAxis, tick: f64, pen: &Stroke) {
        let Some(axis) = &self.panel.x2_axis else {
            return;
        };
        let (f, em) = (self.frames.y1, self.em());
        let (lo, hi) = axis.range.unwrap_or((f.xmin, f.xmax));
        let (lo, hi) = if axis.log {
            (lo.max(1e-12), hi.max(1e-11))
        } else {
            (lo, hi)
        };
        let options = options(axis.tick_dir, axis.color);
        HorizontalAxis {
            y: f.top,
            divisions: &divisions(lo, hi, axis.log, x_ndiv(self.pl, self.w), self.w / em),
            down: true,
            labels: true,
            label_size: below.label_size * 0.92,
            label_offset: 0.008,
            ..*below
        }
        .draw_top_labels_with_options(self.c, &self.text.pad, pen, pen, options);
        if !axis.title.is_empty() {
            let ticks = tick_outward_px(axis.tick_dir, tick);
            let y = f.top - ticks - 0.008 * em - below.label_size * em - 10.0;
            let x = 0.5 * (f.x0 + f.x1);
            let title = (self.text).label(&axis.title, x, y, self.title_size() * 0.92, 21);
            let title = title.color(axis.color.unwrap_or(Color::BLACK));
            title.draw(self.c, &self.text.pad);
        }
    }

    fn y_axis(&mut self, numeric: &VerticalAxis, tick: f64, pen: &Stroke) {
        if !self.panel.y_axis.categories.is_empty() {
            return self.y_categories(numeric.label_size, tick);
        }
        let (f, pad) = (self.frames.y1, self.text.pad);
        let axis = &self.panel.y_axis;
        let options = options(axis.tick_dir, axis.color);
        // Right below another panel, a label at the top edge would run into that panel.
        let mut thinned = numeric.divisions.clone();
        (thinned.labels).retain(|label| f.bottom - label.at * self.h > f.top + 3.0);
        let is_thinned =
            self.pl.seam_above && numeric.divisions.labels.len() >= 3 && thinned.labels.len() >= 2;
        let numeric = VerticalAxis {
            divisions: if is_thinned {
                &thinned
            } else {
                numeric.divisions
            },
            ..*numeric
        };
        numeric.draw_with_options(self.c, &pad, pen, pen, options);
        if self.panel.y2_axis.is_none() {
            for t in &numeric.divisions.ticks {
                let y = f.bottom - t.at * self.h;
                let length = tick * 0.5f64.powi(t.rank as i32);
                self.c.line(f.x1, y, f.x1 - length, y, pen);
            }
        }

        let exponent = numeric.divisions.exponent;
        if !f.logy && exponent != 0 {
            let text = axis::exponent_text(exponent);
            // Left of the frame if a header starts right above its corner.
            let header_loc = panel_label_loc(self.spec, self.panel);
            let below_stamp =
                self.pl.show_header && matches!(header_loc, LabelLoc::AboveLeft | LabelLoc::Split);
            let below_figure_header = self.spec.header_left.is_some()
                && !self.pl.is_inset
                && self.panel.title.is_none()
                && self.panel.x2_axis.is_none();
            let (x, y, align) = if below_stamp || below_figure_header {
                (f.x0 - 8.0, f.top - 12.0, 31)
            } else {
                (f.x0, f.top - 7.0, 11)
            };
            let y = y.max(0.032 * self.em() + 2.0);
            let label = self.text.label(&text, x, y, 0.032, align);
            label.draw(self.c, &pad);
        }
        if !axis.title.is_empty() {
            let small = if self.h < 150.0 { 0.86 } else { 1.0 };
            let size = self.title_size() * small;
            numeric.draw_title_with_options(self.c, &pad, &axis.title, size, 0.0, options);
        }
    }

    /// Draw the y axis of a panel with named rows.
    fn y_categories(&mut self, label_size: f64, tick: f64) {
        let (f, pad) = (self.frames.y1, self.text.pad);
        let axis = &self.panel.y_axis;
        let row_h = self.h / axis.categories.len() as f64;
        let color = axis.color.unwrap_or(Color::BLACK);
        let pen = self.pen(color, self.spec.theme.frame_width);
        let room = (f.x0 - self.pl.pad_rect.x - 18.0).max(40.0);
        let widest = self.text.widest(&axis.categories, label_size);
        let size = if widest > room {
            (label_size * (room / widest)).max(0.015)
        } else {
            label_size
        };
        for (k, name) in axis.categories.iter().enumerate() {
            let y = f.bottom - (k as f64 + 0.5) * row_h;
            self.c.line(f.x0, y, f.x0 + tick * 0.75, y, &pen);
            if self.panel.y2_axis.is_none() {
                self.c.line(f.x1, y, f.x1 - tick * 0.75, y, &pen);
            }
            let label = self.text.label(name, f.x0 - 8.0, y, size, 32);
            label.color(color).draw(self.c, &pad);
        }
        let x = (self.pl.pad_rect.x + 16.0).min(f.x0 - widest.min(room) - 22.0);
        let y = 0.5 * (f.top + f.bottom);
        let title = (self.text).label(&axis.title, x, y, self.title_size(), 22);
        title.angle(90.0).color(color).draw(self.c, &pad);
    }

    /// Draw the second y axis on the right edge.
    fn y2_axis(&mut self, left: &VerticalAxis, pen: &Stroke) {
        let (Some(axis), Some(f)) = (&self.panel.y2_axis, self.frames.y2) else {
            return;
        };
        let ndiv = if self.pl.is_inset || self.h < 190.0 {
            505
        } else {
            510
        };
        let options = options(axis.tick_dir, axis.color);
        let right = VerticalAxis {
            x: f.x1,
            side: Side::Right,
            divisions: &divisions(f.ymin, f.ymax, f.logy, ndiv, self.h / self.em()),
            log: f.logy,
            label_size: left.label_size * 0.94,
            ..*left
        };
        let pad = self.text.pad;
        right.draw_with_options(self.c, &pad, pen, pen, options);
        if !axis.title.is_empty() {
            let size = self.title_size() * 0.94;
            right.draw_title_with_options(self.c, &pad, &axis.title, size, 0.0, options);
        }
    }
}
