//! The KU stack figure, written from the behaviour specification `docs/cleanroom/stack_layout.md`.
//!
//! The figure has two pads: a log-scale stack of the backgrounds with data, the summed model and its hatched
//! uncertainty, a legend and a header on top; data over model with the relative band, the channel tick labels and
//! the bracket tiers below. The numbers below are the specification's (section 10 lists them all).

use crate::plots::{Experiment, LegendPlacement, LineStyle, Theme};
use crate::render::axis::BracketTierSpec;
use crate::render::latex::LINE_UNIT;
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::scene::spec::{
    AxisSpec, DataErrorMode, FigureSpec, HistDraw, HistErrorStyle, Layer, LayerKind, LayoutKind,
    LayoutSpec, PanelGridSpec, PanelLegendSpec, PanelSpec, StackSeriesSpec, StackUncertaintySpec,
    XErrSpec, YAxisRef,
};
use crate::stack::Series;
use crate::styles::{BracketTier, Preset, StackFigure, StackLabels};

use super::{
    bins, bracket_marks, dotted, draw_brackets, hatch, linear_ticks, number, pix, point, thin,
    tick_label_layout, tick_labels_differ, Frame, Ku, Mark, PadBox, EXPONENT_X, GAP, GRAY2, H,
    LEFT, PT, RATIO_LABEL_RIGHT, RATIO_TITLE_X, RIGHT, TICK_LABEL_DY, TOP_LABEL_RIGHT, TOP_TITLE_X,
    W,
};

/// Upper cap for automatic ratio-pad ceiling so a near-zero background bin cannot blow up the axis.
const RATIO_MAX_AUTO: f64 = 5.0;

/// High-contrast signal curve palette (used when a signal process is not overridden in `--processes`).
const SIGNAL_COLORS: [&str; 6] = [
    "#0052CC", "#832DB6", "#008080", "#D55E00", "#C2185B", "#2E7D32",
];

/// The upper pad: canvas rows 0 to 336.
const UPPER: PadBox = PadBox {
    top: 0.0,
    bottom: 336.0,
    text: Pad {
        height: 336.0,
        ttf_height: 336.0,
    },
};
/// The lower pad: canvas rows 336 to 638.4, text sized on 302 whole pixels.
const LOWER: PadBox = PadBox {
    top: 336.0,
    bottom: 638.4,
    text: Pad {
        height: 302.4,
        ttf_height: 302.0,
    },
};
/// The red summed-model line: 3 ROOT line units.
const SUM_WIDTH: f64 = 3.0 * LINE_UNIT;
/// Marker radii, pixels.
const DATA_RADIUS: f64 = 3.2;
const RATIO_RADIUS: f64 = 3.4;
/// The legend box (upper-pad fractions) and its symbol column (canvas-width fractions).
const KEY_LEFT: f64 = 0.89;
const KEY_RIGHT: f64 = 1.0;
const KEY_TOP: f64 = 0.925;
const KEY_SYMBOL: f64 = 0.0275;

/// The backgrounds made ready for stacking.
#[derive(Debug, Clone, PartialEq)]
struct Stacked {
    /// Background indices, largest total yield first (the top of the stack first).
    order: Vec<usize>,
    /// Smallest positive background, SM total, or data value (0.1 if there is none).
    floor: f64,
    /// Largest drawn upper extent (visual stack top, SM total + spread, data + upper error), at least 0.
    largest: f64,
    /// Per position in `order`, the per-bin cumulative sum of non-negative contributions of that process
    /// and every smaller one (for visual stacked bar polygons only, with no per-layer floor inflation).
    tops: Vec<Vec<f64>>,
    /// Per bin, the true unfloored SM total (from `total_background` if provided, else sum of all backgrounds
    /// including negative contributions).
    model: Vec<f64>,
    /// Per bin, the total background uncertainty (correlated `total_background` error if provided, else all
    /// background errors added in quadrature, including negative-yield components).
    spread: Vec<f64>,
}

fn stack_up(
    backgrounds: &[Series],
    data: &Series,
    data_err_hi: &[f64],
    total_background: Option<&Series>,
) -> Stacked {
    let mut order: Vec<usize> = (0..backgrounds.len()).collect();
    // + 0.0 makes a -0 yield equal to 0, so the two stay in input order like any other tie
    let yields: Vec<f64> = backgrounds.iter().map(|s| s.integral() + 0.0).collect();
    order.sort_by(|&a, &b| yields[b].total_cmp(&yields[a]));

    let n = data.values.len();
    let model: Vec<f64> = (0..n)
        .map(|b| {
            total_background
                .and_then(|tb| tb.values.get(b).copied())
                .filter(|v| v.is_finite())
                .unwrap_or_else(|| {
                    backgrounds
                        .iter()
                        .map(|s| s.values[b])
                        .filter(|v| v.is_finite())
                        .sum()
                })
        })
        .collect();
    let spread: Vec<f64> = (0..n)
        .map(|b| {
            total_background
                .and_then(|tb| tb.errors.get(b).copied())
                .filter(|e| e.is_finite())
                .map(f64::abs)
                .unwrap_or_else(|| {
                    backgrounds
                        .iter()
                        .map(|s| s.errors[b])
                        .filter(|e| e.is_finite())
                        .map(|e| e * e)
                        .sum::<f64>()
                        .sqrt()
                })
        })
        .collect();

    // Visual stacked bars: accumulate non-negative layers only so zero or negative layers never inflate
    // positive bins or SM total; log-scale clamping happens purely at draw time via `LogScale::row`.
    let mut running = vec![0.0; n];
    let mut tops = Vec::with_capacity(order.len());
    for &k in order.iter().rev() {
        for (sum, &v) in running.iter_mut().zip(&backgrounds[k].values) {
            if v.is_finite() && v > 0.0 {
                *sum += v;
            }
        }
        tops.push(running.clone());
    }
    tops.reverse();

    let every_pos = backgrounds
        .iter()
        .flat_map(|s| s.values.iter())
        .chain(&model)
        .chain(&data.values)
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0);
    let floor = every_pos.reduce(f64::min).unwrap_or(0.1);

    let mut largest = 0.0f64;
    for b in 0..n {
        if let Some(top) = tops.first() {
            if top[b].is_finite() {
                largest = largest.max(top[b]);
            }
        }
        let bkg_hi = model[b] + spread[b];
        if bkg_hi.is_finite() {
            largest = largest.max(bkg_hi);
        }
        let dv = data.values[b];
        if dv.is_finite() && dv >= 0.0 {
            let de = data_err_hi.get(b).copied().unwrap_or(data.errors[b]);
            let de_pos = if de.is_finite() { de.max(0.0) } else { 0.0 };
            if dv > 0.0 || de_pos > 0.0 {
                largest = largest.max(dv + de_pos);
            }
        }
    }

    Stacked {
        order,
        floor,
        largest,
        tops,
        model,
        spread,
    }
}

/// The upper pad's logarithmic y axis.
#[derive(Clone, Copy)]
struct LogScale {
    low: f64,
    high: f64,
    frame: Frame,
}

impl LogScale {
    fn new(floor: f64, largest: f64, frame: Frame) -> LogScale {
        let min_floor = if largest > 0.0 {
            1e-2_f64.min(0.1 * largest)
        } else {
            1e-2
        };
        let low = (0.9 * floor).max(min_floor);
        LogScale {
            low,
            high: 1.8 * largest,
            frame,
        }
    }

    /// The row of `v`, unbounded; non-positive values or a degenerate scale return +infinity.
    fn row_free(&self, v: f64) -> f64 {
        if !v.is_finite() || v <= 0.0 || !(self.high > self.low && self.low > 0.0) {
            return f64::INFINITY;
        }
        let f = &self.frame;
        let along = (v.log10() - self.low.log10()) / (self.high.log10() - self.low.log10());
        f.bottom - along * (f.bottom - f.top)
    }

    /// The row of `v`, kept inside the frame; non-positive values sit on the bottom edge.
    fn row(&self, v: f64) -> f64 {
        if !v.is_finite() || v <= 0.0 || !(self.high > self.low && self.low > 0.0) {
            return self.frame.bottom;
        }
        self.row_free(v).clamp(self.frame.top, self.frame.bottom)
    }

    /// Ticks in increasing value: (value, whether it is a power of ten).
    fn ticks(&self) -> Vec<(f64, bool)> {
        if !(self.high > self.low && self.low > 0.0) {
            return Vec::new();
        }
        let (from, to) = (self.low * (1.0 - 1e-9), self.high * (1.0 + 1e-9));
        let mut out = Vec::new();
        for decade in self.low.log10().floor() as i32 - 1..=self.high.log10().ceil() as i32 {
            let unit = 10f64.powi(decade);
            if unit.is_infinite() {
                break; // an infinite top (1.8 x a value near f64::MAX) would never run out of decades
            }
            for m in 1..=9 {
                let v = m as f64 * unit;
                if v >= from && v <= to {
                    out.push((v, m == 1));
                }
            }
        }
        out
    }
}

/// A power-of-ten label: `1`, `10`, else `10^{d}`.
fn decade_label(v: f64) -> String {
    match v.log10().round() as i32 {
        0 => "1".into(),
        1 => "10".into(),
        d => format!("10^{{{d}}}"),
    }
}

/// Data over model in one bin, with its (possibly asymmetric) errors.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Quotient {
    r: f64,
    err_lo: f64,
    err_hi: f64,
    valid: bool,
}

fn quotients(
    data: &Series,
    data_err_lo: &[f64],
    data_err_hi: &[f64],
    model: &[f64],
    spread: &[f64],
) -> Vec<Quotient> {
    let mut out = Vec::with_capacity(model.len());
    for (b, (&m, &sm)) in model.iter().zip(spread).enumerate() {
        let d = data.values[b];
        let sd_lo = data_err_lo.get(b).copied().unwrap_or(data.errors[b]);
        let sd_hi = data_err_hi.get(b).copied().unwrap_or(data.errors[b]);
        if !(m > 0.0
            && m.is_finite()
            && d.is_finite()
            && sd_lo.is_finite()
            && sd_hi.is_finite()
            && sm.is_finite())
        {
            out.push(Quotient {
                r: 0.0,
                err_lo: 0.0,
                err_hi: 0.0,
                valid: false,
            });
            continue;
        }
        let m2 = m * m;
        let r = d / m;
        let err_lo = (sd_lo * sd_lo * m2 + sm * sm * d * d).sqrt() / m2;
        let err_hi = (sd_hi * sd_hi * m2 + sm * sm * d * d).sqrt() / m2;
        let valid = r.is_finite() && err_lo.is_finite() && err_hi.is_finite();
        out.push(if valid {
            Quotient {
                r,
                err_lo,
                err_hi,
                valid: true,
            }
        } else {
            Quotient {
                r: 0.0,
                err_lo: 0.0,
                err_hi: 0.0,
                valid: false,
            }
        });
    }
    out
}

/// The lower pad's y range: the valid points with their errors and 5% room, never inside [0.6, 1.4].
fn quotient_range(points: &[Quotient]) -> (f64, f64) {
    let counted = points.iter().filter(|q| {
        q.valid
            && q.r.is_finite()
            && q.err_lo.is_finite()
            && q.err_hi.is_finite()
            && !(q.r == 0.0 && q.err_lo == 0.0 && q.err_hi == 0.0)
    });
    let (lo, hi) = counted.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| {
        (lo.min(q.r - q.err_lo), hi.max(q.r + q.err_hi))
    });
    if lo > hi || !lo.is_finite() || !hi.is_finite() {
        return (0.6, 1.4);
    }
    // the low end never starts above 1e9 (seen on the reference program; spec section 6 leaves it out)
    let lo = lo.min(1e9);
    let room = 0.05 * (hi - lo);
    let bottom = if lo - room > 0.0 { lo - room } else { 0.01 };
    (bottom.min(0.6), (hi + room).max(1.4))
}

/// Auto ratio-pad range capped at `max_high` so a tiny background bin (e.g. 0.001) cannot blow up the axis.
fn quotient_range_capped(points: &[Quotient], max_high: f64) -> (f64, f64) {
    let (low, high) = quotient_range(points);
    (low, high.min(max_high.max(1.4)))
}

/// The lower pad's linear y axis.
struct LinearScale {
    low: f64,
    high: f64,
    frame: Frame,
}

impl LinearScale {
    fn row_free(&self, v: f64) -> f64 {
        let f = &self.frame;
        f.bottom - (v - self.low) / (self.high - self.low) * (f.bottom - f.top)
    }

    fn row(&self, v: f64) -> f64 {
        self.row_free(v).clamp(self.frame.top, self.frame.bottom)
    }
}

/// The power of ten shown apart from the lower pad's labels: a multiple of 3 once a label reaches 1e5, else 0.
fn label_power(majors: &[f64]) -> i32 {
    let biggest = majors.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
    if biggest >= 1e5 {
        3 * (biggest.log10() / 3.0).floor() as i32
    } else {
        0
    }
}

/// The legend's rows for `n` backgrounds (spec section 8): the box bottom drops 0.51/9 of the pad per background
/// past the first, and N + 3 equal rows fill the box.
struct KeyGrid {
    /// The box's bottom edge, an upper-pad fraction (may be negative).
    bottom: f64,
    /// One row's height, an upper-pad fraction.
    pitch: f64,
}

impl KeyGrid {
    fn new(n: usize) -> KeyGrid {
        let bottom = 0.71 - (n as f64 - 1.0) * 0.51 / 9.0;
        KeyGrid {
            bottom,
            pitch: (KEY_TOP - bottom) / (n + 3) as f64,
        }
    }

    /// The pixel row through the middle of row `j` (0 at the top).
    fn middle(&self, j: usize) -> f64 {
        UPPER.y(KEY_TOP - (j as f64 + 0.5) * self.pitch)
    }

    /// The whole-pixel text baseline of row `j`.
    fn baseline(&self, j: usize) -> f64 {
        pix(UPPER.y(KEY_TOP - (j as f64 + 0.5) * self.pitch - 0.225 * self.pitch))
    }

    /// Half the height of a box symbol, pixels.
    fn half_height(&self) -> f64 {
        0.35 * self.pitch * UPPER.height()
    }

    /// How far the data symbol's error bar reaches from its centre, pixels.
    fn bar(&self) -> f64 {
        0.30 * self.pitch * UPPER.height()
    }
}

/// Columns of a figure: the left edge of every bin and the right edge of the last.
fn bin_edges(f: &Frame, n: usize) -> Vec<f64> {
    let width = (f.x1 - f.x0) / n as f64;
    (0..=n).map(|i| f.x0 + i as f64 * width).collect()
}

/// A stack layer: the filled outline of `heights` down to the frame's bottom, then its black top line.
fn layer(
    c: &mut Canvas,
    scale: &LogScale,
    edges: &[f64],
    heights: &[f64],
    color: Option<Color>,
    line: &Stroke,
) {
    let f = &scale.frame;
    let steps: Vec<(f64, f64)> = heights
        .iter()
        .enumerate()
        .flat_map(|(b, &h)| [(edges[b], scale.row(h)), (edges[b + 1], scale.row(h))])
        .collect();
    if let Some(color) = color {
        let mut outline = Vec::with_capacity(steps.len() + 2);
        outline.push((f.x0, f.bottom));
        outline.extend(&steps);
        outline.push((f.x1, f.bottom));
        c.fill(&outline, color);
    }
    c.polyline(&steps, line);
}

/// The short black mark at a bin centre that ends at the model's row, when that row is inside the frame.
fn centre_mark(c: &mut Canvas, f: &Frame, centre: f64, row: f64) {
    if row >= f.top && row <= f.bottom {
        c.line(centre - 1.0 / PT, row, centre, row, &thin(Color::BLACK));
    }
}

/// Choose a crisp dashed/styled stroke for overlaid signal hypothesis `idx`.
fn signal_stroke(ku: &Ku, name: &str, idx: usize) -> Stroke {
    let color = ku.table.colors.get(name).copied().unwrap_or_else(|| {
        Color::hex(SIGNAL_COLORS[idx % SIGNAL_COLORS.len()]).unwrap_or(Color::BLACK)
    });
    let dash = match idx % 4 {
        0 => Some(vec![6.0 * LINE_UNIT, 4.0 * LINE_UNIT]),
        1 => Some(vec![
            7.0 * LINE_UNIT,
            3.0 * LINE_UNIT,
            1.8 * LINE_UNIT,
            3.0 * LINE_UNIT,
        ]),
        2 => Some(vec![2.0 * LINE_UNIT, 3.0 * LINE_UNIT]),
        _ => Some(vec![10.0 * LINE_UNIT, 4.0 * LINE_UNIT]),
    };
    Stroke {
        color,
        width: 2.4 * LINE_UNIT,
        dash,
    }
}

/// Draw the bracket tiers under the ratio pad, measuring left tier captions so they never clip off `x < 4.0`.
fn draw_brackets_safe(c: &mut Canvas, pad: &PadBox, tiers: &[bins::Tier], tick_labels: &[String]) {
    let marks = bracket_marks(tiers, tick_labels);
    let clips_left = marks.iter().any(|m| match m {
        Mark::Text(s, x, _, size, 32) => {
            let anchor_x = pix(x * W);
            let tw = Latex::new(s, 0.0, 0.0, *size, 42, 32).size(&pad.text).width;
            anchor_x - tw < 4.0
        }
        _ => false,
    });
    if !clips_left {
        draw_brackets(c, pad, tiers, tick_labels);
        return;
    }
    let gray = thin(GRAY2);
    for mark in marks {
        match mark {
            Mark::Line(x1, y1, x2, y2) => c.line(x1 * W, pad.y(y1), x2 * W, pad.y(y2), &gray),
            Mark::Text(s, x, y, size, align) => {
                let anchor_x = pix(x * W);
                if align == 32 {
                    let avail = (anchor_x - 4.0).max(20.0);
                    let mut draw_size = size;
                    let tw = Latex::new(&s, 0.0, 0.0, draw_size, 42, 32)
                        .size(&pad.text)
                        .width;
                    if tw > avail && tw > 0.0 {
                        draw_size = (draw_size * (avail / tw)).max(0.024);
                    }
                    let final_w = Latex::new(&s, 0.0, 0.0, draw_size, 42, 32)
                        .size(&pad.text)
                        .width;
                    let draw_x = if anchor_x - final_w < 4.0 {
                        pix(4.0 + final_w)
                    } else {
                        anchor_x
                    };
                    Latex::new(&s, draw_x, pix(pad.y(y)), draw_size, 42, 32).draw(c, &pad.text);
                } else {
                    Latex::new(&s, anchor_x, pix(pad.y(y)), size, 42, align).draw(c, &pad.text);
                }
            }
        }
    }
}

/// High-contrast signal curve palette for `Preset::Generic` (distinct from Okabe-Ito/Petroff fills).
const GENERIC_SIGNAL_COLORS: [&str; 6] = [
    "#BD1F01", "#0052CC", "#832DB6", "#008080", "#C2185B", "#2E7D32",
];

/// Compile a [`StackFigure`] directly into a theme-aware declarative [`FigureSpec`] for [`Preset::Generic`].
pub(super) fn compile_generic_scene(ku: &Ku, fig: &StackFigure) -> Result<FigureSpec, String> {
    let group = &fig.group.name;
    let input = &fig.stack;
    if input.channels.is_empty() {
        return Err(format!("group {group}: no channels"));
    }
    if input.backgrounds.is_empty() {
        return Err(format!("group {group}: no background processes above 1e-7"));
    }

    let n = input.channels.len();
    let edges: Vec<f64> = (0..=n).map(|i| i as f64).collect();
    let experiment = ku.experiment.unwrap_or(Experiment::Cms);
    let theme = Theme::for_experiment(experiment, None, None, None, None);
    let cms_label = ku
        .exp_label
        .clone()
        .unwrap_or_else(|| experiment.format_stamp("Preliminary"));

    // Resolve data and exact asymmetric Garwood errors (ensuring N=0 bins always carry upper bars).
    let (data_vals, data_lo, data_hi, has_data) = match &input.data {
        Some(data) => {
            let (lo, hi): (Vec<f64>, Vec<f64>) = match &input.data_errors {
                Some((l, h)) if l.len() == n && h.len() == n => (l.clone(), h.clone()),
                _ => data
                    .values
                    .iter()
                    .zip(&data.errors)
                    .map(|(&v, &e)| {
                        if v.is_finite() && v == 0.0 && (!e.is_finite() || e <= 0.0) {
                            crate::shapes::garwood(0.0)
                        } else {
                            let err = if e.is_finite() { e.abs() } else { 0.0 };
                            (err, err)
                        }
                    })
                    .unzip(),
            };
            (Some(data.clone()), lo, hi, true)
        }
        None => (None, vec![0.0; n], vec![0.0; n], false),
    };

    let dummy_data = Series {
        name: "data".into(),
        values: vec![0.0; n],
        errors: vec![0.0; n],
    };
    let stack_data_ref = data_vals.as_ref().unwrap_or(&dummy_data);
    let stacked = stack_up(
        &input.backgrounds,
        stack_data_ref,
        &data_hi,
        input.total_background.as_ref(),
    );

    // Assign theme colours in descending yield rank (largest background gets theme.color(0)),
    // then reverse into bottom-to-top stacking order so largest sits on top and lists first in legend.
    let mut stack_series: Vec<StackSeriesSpec> = stacked
        .order
        .iter()
        .enumerate()
        .map(|(rank, &k)| {
            let s = &input.backgrounds[k];
            let values: Vec<f64> = s
                .values
                .iter()
                .map(|&v| if v.is_finite() && v > 0.0 { v } else { 0.0 })
                .collect();
            StackSeriesSpec {
                label: ku.label(&s.name),
                values,
                color: ku.generic_color(&s.name, theme, rank),
                alpha: 1.0,
                line_color: Some(Color(0.15, 0.15, 0.15)),
                line_width: 0.75,
                hatch: None,
            }
        })
        .collect();
    stack_series.reverse();

    let uncertainty = Some(StackUncertaintySpec {
        label: "SM unc.".into(),
        errors_lo: stacked.spread.clone(),
        errors_hi: stacked.spread.clone(),
        color: Color(0.24, 0.24, 0.24),
        hatch: Some("///".into()),
        fill: None,
        alpha: 0.85,
    });

    // Upper yield panel layers
    let mut top_layers = Vec::new();
    top_layers.push(Layer {
        zorder: 2.0,
        kind: LayerKind::HistStack {
            edges: Some(edges.clone()),
            series: stack_series,
            uncertainty,
        },
    });

    // Signal overlays as dashed/styled step curves
    for (idx, sig) in input.signals.iter().enumerate() {
        let col = ku.user_colors.get(&sig.name).copied().unwrap_or_else(|| {
            Color::hex(GENERIC_SIGNAL_COLORS[idx % GENERIC_SIGNAL_COLORS.len()])
                .unwrap_or(Color::RED)
        });
        let style = match idx % 4 {
            0 => LineStyle::Dashed,
            1 => LineStyle::DashDot,
            2 => LineStyle::Dotted,
            _ => LineStyle::LongDash,
        };
        let vals: Vec<f64> = sig
            .values
            .iter()
            .map(|&v| if v.is_finite() && v > 0.0 { v } else { 0.0 })
            .collect();
        top_layers.push(Layer {
            zorder: 5.0 + 0.01 * idx as f64,
            kind: LayerKind::Hist {
                edges: Some(edges.clone()),
                values: vals,
                errors_lo: None,
                errors_hi: None,
                label: ku.significance_label(&sig.name),
                draw: HistDraw::Step,
                color: col,
                alpha: 1.0,
                style,
                width: 2.3,
                hatch: None,
                error_style: HistErrorStyle::None,
                error_color: None,
                error_hatch: String::new(),
                axis: YAxisRef::Y1,
            },
        });
    }

    if let Some(ref data) = data_vals {
        top_layers.push(Layer {
            zorder: 10.0,
            kind: LayerKind::Data {
                edges: Some(edges.clone()),
                x: None,
                values: data.values.clone(),
                errors_lo: Some(data_lo.clone()),
                errors_hi: Some(data_hi.clone()),
                x_err: XErrSpec::None,
                syst_lo: None,
                syst_hi: None,
                error_mode: DataErrorMode::Explicit,
                label: "Data".into(),
                color: Color::BLACK,
                marker: Some(20),
                marker_size: 1.0,
                marker_edge: None,
                clip_markers: Some(true),
                draw_zero_bars: true,
                offscale_arrows: false,
                axis: YAxisRef::Y1,
            },
        });
    }

    // Categorical x-axis ticks, bracket tiers, and heading (no KU bins.rs heuristics in Generic preset!)
    let (ticks, brackets, heading) = match fig.labels {
        Some(given) => {
            let ticks = if given.ticks.iter().all(String::is_empty) {
                vec![String::new(); n]
            } else {
                given.ticks.clone()
            };
            let brackets: Vec<BracketTierSpec> = given
                .tiers
                .iter()
                .map(|t| BracketTierSpec::new(t.caption.clone(), t.brackets.clone()))
                .collect();
            (ticks, brackets, given.heading.clone())
        }
        None => {
            let heading = fig.group.name.replace('_', " ");
            (input.channels.clone(), Vec::new(), heading)
        }
    };

    let n_legend_entries = stacked.order.len() + input.signals.len() + 1 + usize::from(has_data);
    let legend_ncol = if n_legend_entries >= 5 { 2 } else { 1 };
    let panel_grid = PanelGridSpec {
        x: false,
        y: theme.grid,
        ..PanelGridSpec::from_theme(theme)
    };
    let x_title = if brackets.is_empty() {
        "Analysis bin".into()
    } else if brackets
        .iter()
        .any(|b| b.caption.eq_ignore_ascii_case("region"))
    {
        "Analysis region".into()
    } else {
        "Region".into()
    };
    let bottom_x_axis = AxisSpec {
        title: x_title,
        range: Some((0.0, n as f64)),
        log: false,
        categories: ticks,
        label_angle: None,
        label_size: None,
        tick_dir: crate::render::axis::TickDir::In,
        show_labels: Some(true),
        color: None,
        brackets,
    };

    let top_panel = PanelSpec {
        id: Some("yield".into()),
        title: None,
        inset: None,
        x_axis: if has_data {
            AxisSpec {
                range: Some((0.0, n as f64)),
                categories: vec![String::new(); n],
                show_labels: Some(false),
                ..AxisSpec::default()
            }
        } else {
            bottom_x_axis.clone()
        },
        y_axis: AxisSpec {
            title: "Events / bin".into(),
            log: true,
            ..AxisSpec::default()
        },
        y2_axis: None,
        x2_axis: None,
        grid: panel_grid,
        colorbar: None,
        header: None,
        legend: Some(PanelLegendSpec {
            placement: LegendPlacement::TopRight,
            ncol: legend_ncol,
            size: Some(0.027),
            ..PanelLegendSpec::default()
        }),
        layers: top_layers,
    };

    let mut panels = vec![top_panel];

    if let Some(ref data) = data_vals {
        let pts = quotients(data, &data_lo, &data_hi, &stacked.model, &stacked.spread);
        let (raw_lo, raw_hi) = quotient_range_capped(&pts, 2.4);
        let has_zero_with_bar = pts.iter().any(|q| q.valid && q.r == 0.0 && q.err_hi > 0.0);
        let r_min = if has_zero_with_bar || raw_lo < 0.2 {
            0.0
        } else {
            ((raw_lo * 5.0).floor() / 5.0).min(0.6)
        };
        let r_max = ((raw_hi * 5.0).ceil() / 5.0).clamp(1.4, 2.4);

        let rel_err: Vec<f64> = stacked
            .model
            .iter()
            .zip(&stacked.spread)
            .map(|(&m, &s)| {
                if m.is_finite() && m > 0.0 && s.is_finite() {
                    (s.abs() / m).min(RATIO_MAX_AUTO)
                } else {
                    0.0
                }
            })
            .collect();
        let mut r_vals = Vec::with_capacity(n);
        let mut r_lo = Vec::with_capacity(n);
        let mut r_hi = Vec::with_capacity(n);
        for q in &pts {
            if q.valid {
                r_vals.push(q.r);
                r_lo.push(q.err_lo);
                r_hi.push(q.err_hi);
            } else {
                r_vals.push(f64::NAN);
                r_lo.push(0.0);
                r_hi.push(0.0);
            }
        }

        let ratio_layers = vec![
            Layer {
                zorder: 2.0,
                kind: LayerKind::Hist {
                    edges: Some(edges.clone()),
                    values: vec![1.0; n],
                    errors_lo: Some(rel_err.clone()),
                    errors_hi: Some(rel_err),
                    label: String::new(),
                    draw: HistDraw::None,
                    color: Color(0.32, 0.32, 0.32),
                    alpha: 1.0,
                    style: LineStyle::None,
                    width: 0.0,
                    hatch: Some("///".into()),
                    error_style: HistErrorStyle::Hatch,
                    error_color: Some(Color(0.32, 0.32, 0.32)),
                    error_hatch: "///".into(),
                    axis: YAxisRef::Y1,
                },
            },
            Layer {
                zorder: 3.0,
                kind: LayerKind::HLine {
                    y: 1.0,
                    color: Color(0.45, 0.45, 0.45),
                    style: LineStyle::Dashed,
                    width: 1.2,
                    label: String::new(),
                    label_x: None,
                    axis: YAxisRef::Y1,
                },
            },
            Layer {
                zorder: 6.0,
                kind: LayerKind::Data {
                    edges: Some(edges),
                    x: None,
                    values: r_vals,
                    errors_lo: Some(r_lo),
                    errors_hi: Some(r_hi),
                    x_err: XErrSpec::None,
                    syst_lo: None,
                    syst_hi: None,
                    error_mode: DataErrorMode::Explicit,
                    label: String::new(),
                    color: Color::BLACK,
                    marker: Some(20),
                    marker_size: 0.95,
                    marker_edge: None,
                    clip_markers: Some(true),
                    draw_zero_bars: true,
                    offscale_arrows: true,
                    axis: YAxisRef::Y1,
                },
            },
        ];

        panels.push(PanelSpec {
            id: Some("ratio".into()),
            title: None,
            inset: None,
            x_axis: bottom_x_axis,
            y_axis: AxisSpec {
                title: "Data / Pred.".into(),
                range: Some((r_min, r_max)),
                ..AxisSpec::default()
            },
            y2_axis: None,
            x2_axis: None,
            grid: panel_grid,
            colorbar: None,
            header: None,
            legend: Some(PanelLegendSpec {
                placement: LegendPlacement::None,
                ..PanelLegendSpec::default()
            }),
            layers: ratio_layers,
        });
    }

    let width = if n > 10 {
        Some((900.0_f64).max(160.0 + n as f64 * 46.0).min(1600.0))
    } else {
        Some(900.0)
    };
    let layout = if has_data {
        LayoutSpec {
            kind: LayoutKind::StackV,
            heights: vec![3.2, 1.0],
            rows: 2,
            cols: 1,
            shared_x: true,
            gap: Some(10.0),
            col_gap: None,
            row_gap: None,
        }
    } else {
        LayoutSpec {
            kind: LayoutKind::Single,
            heights: Vec::new(),
            rows: 1,
            cols: 1,
            shared_x: false,
            gap: None,
            col_gap: None,
            row_gap: None,
        }
    };

    Ok(FigureSpec {
        width,
        height: None,
        experiment,
        status: "Preliminary".into(),
        cms_label,
        lumi_label: heading,
        header_left: None,
        header_right: None,
        extra_lines: Vec::new(),
        label_loc: None,
        theme,
        suptitle: None,
        footnote: None,
        layout,
        sidebar: None,
        panels,
    })
}

fn draw_generic(ku: &Ku, fig: &StackFigure) -> Result<Canvas, String> {
    let spec = compile_generic_scene(ku, fig)?;
    crate::scene::draw(&spec)
}

pub(super) fn draw(ku: &Ku, fig: &StackFigure) -> Result<Canvas, String> {
    if ku.preset == Preset::Generic {
        return draw_generic(ku, fig);
    }
    let group = &fig.group.name;
    let input = &fig.stack;
    if input.channels.is_empty() {
        return Err(format!("group {group}: no channels"));
    }
    let Some(data) = &input.data else {
        return Err(format!(
            "group {group}: the input has no data for these channels; the KU stack layout is the one with data and a \
             ratio pad"
        ));
    };
    if input.backgrounds.is_empty() {
        return Err(format!("group {group}: no background processes above 1e-7"));
    }

    let n = input.channels.len();
    let (data_err_lo, data_err_hi): (&[f64], &[f64]) = match &input.data_errors {
        Some((lo, hi)) if lo.len() == n && hi.len() == n => (lo.as_slice(), hi.as_slice()),
        _ => (data.errors.as_slice(), data.errors.as_slice()),
    };
    let stacked = stack_up(
        &input.backgrounds,
        data,
        data_err_hi,
        input.total_background.as_ref(),
    );
    // fallback colours go out in stacking order, before anything else asks for one
    let colors: Vec<Color> = stacked
        .order
        .iter()
        .map(|&k| ku.color(&input.backgrounds[k].name))
        .collect();
    let signal_strokes: Vec<Stroke> = input
        .signals
        .iter()
        .enumerate()
        .map(|(i, sig)| signal_stroke(ku, &sig.name, i))
        .collect();
    let mut largest = stacked.largest;
    for sig in &input.signals {
        for &v in &sig.values {
            if v.is_finite() && v > 0.0 {
                largest = largest.max(v);
            }
        }
    }
    let model = &stacked.model;
    let black = thin(Color::BLACK);

    let mut c = Canvas::new(W, H, PT);
    c.set_page((W * PT).ceil(), (H * PT).ceil());

    // ---- upper pad
    let f = UPPER.frame(0.10, 0.01);
    let scale = LogScale::new(stacked.floor, largest, f);
    let edges = bin_edges(&f, n);
    let ticks = scale.ticks();

    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        Some(Color::WHITE),
        Some(&black),
    );
    c.line(f.x0, f.bottom, f.x1, f.bottom, &black);
    c.line(f.x0, f.bottom, f.x0, f.top, &black);
    for &(v, _) in &ticks {
        let y = scale.row(v);
        c.line(f.x1, y, f.x0, y, &dotted());
    }
    layer(
        &mut c,
        &scale,
        &edges,
        &stacked.tops[0],
        Some(colors[0]),
        &black,
    );

    c.line(f.x0, f.bottom, f.x1, f.bottom, &black);
    let x_tick = 0.03 * (f.x1 - f.x0) / W * UPPER.height();
    for &x in &edges {
        c.line(x, f.bottom - x_tick, x, f.bottom, &black);
    }
    c.line(f.x0, f.bottom, f.x0, f.top, &black);
    let y_tick = 0.03 * (f.bottom - f.top) / UPPER.height() * W;
    for &(v, power) in &ticks {
        let y = scale.row(v);
        c.line(
            f.x0 + if power { y_tick } else { 0.5 * y_tick },
            y,
            f.x0,
            y,
            &black,
        );
        if power {
            Latex::new(&decade_label(v), pix(TOP_LABEL_RIGHT), pix(y), 0.05, 42, 32)
                .draw(&mut c, &UPPER.text);
        }
    }
    let middle = 0.5 * (f.top + f.bottom);
    Latex::new("N_{events}", pix(TOP_TITLE_X), pix(middle), 0.072, 42, 22)
        .angle(90.0)
        .draw(&mut c, &UPPER.text);

    for (heights, &color) in stacked.tops.iter().zip(&colors) {
        layer(&mut c, &scale, &edges, heights, Some(color), &black);
    }
    layer(
        &mut c,
        &scale,
        &edges,
        model,
        None,
        &Stroke::solid(Color::RED, SUM_WIDTH),
    );

    for (sig, s_pen) in input.signals.iter().zip(&signal_strokes) {
        layer(&mut c, &scale, &edges, &sig.values, None, s_pen);
    }

    for b in 0..n {
        let v = data.values[b];
        if v.is_finite() && v > 0.0 {
            let e_lo = data_err_lo[b].max(0.0);
            let e_hi = data_err_hi[b].max(0.0);
            let (lo, hi) = (scale.row_free(v - e_lo), scale.row_free(v + e_hi));
            point(
                &mut c,
                &f,
                edges[b],
                edges[b + 1],
                scale.row_free(v),
                lo,
                hi,
                DATA_RADIUS,
            );
        } else if v.is_finite() && v == 0.0 {
            // Draw upward Garwood/Poisson error bar from axis floor up to `err_hi` so N = 0 bins stay visible
            let e_hi = data_err_hi[b];
            if e_hi.is_finite() && e_hi > 0.0 && e_hi > scale.low {
                let xm = 0.5 * (edges[b] + edges[b + 1]);
                let y_up = scale.row(e_hi);
                if y_up < f.bottom {
                    c.line(xm, f.bottom, xm, y_up, &black);
                }
            }
        }
    }
    for b in 0..n {
        let (m, s) = (model[b], stacked.spread[b]);
        if m.is_finite() && s.is_finite() && m + s > 0.0 {
            hatch(
                &mut c,
                &UPPER,
                edges[b],
                scale.row(m + s),
                edges[b + 1],
                scale.row(m - s),
            );
        }
        centre_mark(
            &mut c,
            &f,
            0.5 * (edges[b] + edges[b + 1]),
            scale.row_free(m),
        );
    }

    draw_key(&mut c, ku, input, &stacked, &colors, &signal_strokes);

    // the brackets and the heading: as the caller gives them, else read from the channel names
    let (tiers, heading) = match fig.labels {
        Some(given) => (given_tiers(given), given.heading.clone()),
        None => {
            let neighbours = bins::risr_neighbours(fig.all_groups);
            let tiers = bins::tiers(&input.channels, fig.group, &neighbours);
            let heading = bins::title(fig.group, fig.all_groups, &tiers, &input.channels);
            (tiers, heading)
        }
    };
    let header_y = pix(UPPER.y(0.94));
    let cms_x = pix(LEFT * W);
    let cms_label = ku.exp_label.as_deref().unwrap_or("#bf{CMS} Preliminary");
    Latex::new(cms_label, cms_x, header_y, 0.06, 42, 11).draw(&mut c, &UPPER.text);
    let right_x = pix((1.0 - RIGHT) * W);
    let cms_end = cms_x
        + Latex::new(cms_label, 0.0, 0.0, 0.06, 42, 11)
            .size(&UPPER.text)
            .width;
    let avail = (right_x - cms_end - 12.0).max(40.0);
    let mut heading_size = 0.06;
    let hw = Latex::new(&heading, 0.0, 0.0, heading_size, 42, 31)
        .size(&UPPER.text)
        .width;
    if hw > avail {
        heading_size *= avail / hw;
    }
    Latex::new(&heading, right_x, header_y, heading_size, 42, 31).draw(&mut c, &UPPER.text);

    // ---- lower pad
    let f = LOWER.frame(0.01, 0.35);
    let points = quotients(data, data_err_lo, data_err_hi, model, &stacked.spread);
    let (low, high) = quotient_range_capped(&points, RATIO_MAX_AUTO);
    let scale = LinearScale {
        low,
        high,
        frame: f,
    };
    let (majors, minors) = linear_ticks(low, high, 5, 5);
    let power = label_power(&majors);

    c.rect(
        f.x0,
        f.top,
        f.x1 - f.x0,
        f.bottom - f.top,
        Some(Color::WHITE),
        Some(&black),
    );
    c.line(f.x0, f.bottom, f.x1, f.bottom, &black);
    c.line(f.x0, f.bottom, f.x0, f.top, &black);
    for &v in &majors {
        let y = scale.row(v);
        c.line(f.x1, y, f.x0, y, &dotted());
    }
    for (b, q) in points.iter().enumerate() {
        if !q.valid {
            continue;
        }
        if q.r > scale.high {
            let xm = 0.5 * (edges[b] + edges[b + 1]);
            if q.r - q.err_lo < scale.high {
                let y_lo = scale.row(q.r - q.err_lo);
                if y_lo > f.top {
                    c.line(xm, y_lo, xm, f.top, &black);
                }
            }
            // Out-of-range upward arrow marker at top edge of ratio pad
            c.fill(
                &[
                    (xm, f.top + 1.0),
                    (xm - 3.5, f.top + 8.0),
                    (xm + 3.5, f.top + 8.0),
                ],
                Color::BLACK,
            );
        } else if q.r != 0.0 {
            let (lo, hi) = (
                scale.row_free(q.r - q.err_lo),
                scale.row_free(q.r + q.err_hi),
            );
            point(
                &mut c,
                &f,
                edges[b],
                edges[b + 1],
                scale.row_free(q.r),
                lo,
                hi,
                RATIO_RADIUS,
            );
        } else if q.err_hi > 0.0 && q.err_hi > scale.low {
            // Upward Garwood error bar for N = 0 data bin in ratio pad
            let xm = 0.5 * (edges[b] + edges[b + 1]);
            let y_bot = scale.row(0.0);
            let y_top = scale.row(q.err_hi);
            if y_top < y_bot {
                c.line(xm, y_bot, xm, y_top, &black);
            }
        }
    }
    for b in 0..n {
        let (m, s) = (model[b], stacked.spread[b]);
        if m.is_finite() && m > 0.0 && s.is_finite() {
            let t = s.abs() / m;
            if t.is_finite() {
                hatch(
                    &mut c,
                    &LOWER,
                    edges[b],
                    scale.row(1.0 + t),
                    edges[b + 1],
                    scale.row(1.0 - t),
                );
            }
            centre_mark(
                &mut c,
                &f,
                0.5 * (edges[b] + edges[b + 1]),
                scale.row_free(1.0),
            );
        }
    }

    c.line(f.x0, f.bottom, f.x1, f.bottom, &black);
    let labels: Vec<String> = match fig.labels {
        Some(given) => given.ticks.clone(),
        None => input
            .channels
            .iter()
            .map(|ch| bins::short_label(ch))
            .collect(),
    };
    if tick_labels_differ(&labels) {
        let (vertical, size) = tick_label_layout(n);
        let (align, angle) = if vertical { (32, 90.0) } else { (23, 0.0) };
        let y = pix(f.bottom + 0.005 * LOWER.height() + TICK_LABEL_DY);
        for (b, label) in labels.iter().enumerate() {
            let x = pix(0.5 * (edges[b] + edges[b + 1]));
            Latex::new(label, x, y, size * 2.0 / 3.0, 42, align)
                .angle(angle)
                .draw(&mut c, &LOWER.text);
        }
    }
    let x_tick = 0.03 * (f.x1 - f.x0) / W * LOWER.height();
    for &x in &edges {
        c.line(x, f.bottom - x_tick, x, f.bottom, &black);
    }
    c.line(f.x0, f.bottom, f.x0, f.top, &black);
    let y_tick = 0.03 * (f.bottom - f.top) / LOWER.height() * W;
    for &v in &minors {
        let on_major = majors
            .iter()
            .any(|m| (m - v).abs() <= 1e-9 * (1.0 + v.abs()));
        let y = scale.row(v);
        c.line(
            f.x0 + if on_major { y_tick } else { 0.5 * y_tick },
            y,
            f.x0,
            y,
            &black,
        );
    }
    let unit = 10f64.powi(power);
    for &v in &majors {
        let text = number(v / unit);
        Latex::new(
            &text,
            pix(RATIO_LABEL_RIGHT),
            pix(scale.row(v)),
            0.055,
            42,
            32,
        )
        .draw(&mut c, &LOWER.text);
    }
    if power != 0 {
        c.begin_clip(0.0, LOWER.top, W, LOWER.height());
        let text = format!("#times10^{{{power}}}");
        Latex::new(&text, pix(EXPONENT_X), pix(LOWER.top + 1.0), 0.055, 42, 11)
            .draw(&mut c, &LOWER.text);
        c.end_clip();
    }
    let middle = 0.5 * (f.top + f.bottom);
    Latex::new(
        "#frac{data}{bkg model}",
        pix(RATIO_TITLE_X),
        pix(middle),
        0.07,
        42,
        22,
    )
    .angle(90.0)
    .draw(&mut c, &LOWER.text);
    draw_brackets_safe(&mut c, &LOWER, &tiers, &labels);
    Ok(c)
}

/// The bracket tiers a caller gave (`--labels`), as the drawing takes them: a tier's caption goes on its first
/// bracket.
fn given_tiers(given: &StackLabels) -> Vec<bins::Tier> {
    let tier = |t: &BracketTier| bins::Tier {
        variable: "",
        brackets: t
            .brackets
            .iter()
            .enumerate()
            .map(|(i, (first, last, text))| bins::Bracket {
                bins: *first..=*last,
                text: text.clone(),
                caption: if i == 0 {
                    t.caption.clone()
                } else {
                    String::new()
                },
            })
            .collect(),
    };
    given.tiers.iter().map(tier).collect()
}

/// One legend row's symbol.
enum Symbol {
    Line,
    Filled(Color),
    Marker,
    Hatched,
    Signal(Stroke),
}

/// The legend (spec section 8): a white box, then each row's symbol and text, top to bottom.
fn draw_key(
    c: &mut Canvas,
    ku: &Ku,
    input: &crate::stack::StackData,
    stacked: &Stacked,
    colors: &[Color],
    signal_strokes: &[Stroke],
) {
    let mut rows: Vec<(Symbol, String)> = vec![(Symbol::Line, "SM total".into())];
    for (&k, &color) in stacked.order.iter().zip(colors) {
        rows.push((Symbol::Filled(color), ku.label(&input.backgrounds[k].name)));
    }
    rows.push((Symbol::Marker, "Data".into()));
    rows.push((Symbol::Hatched, "Bkg unc.".into()));
    for (sig, s_pen) in input.signals.iter().zip(signal_strokes) {
        rows.push((
            Symbol::Signal(s_pen.clone()),
            ku.significance_label(&sig.name),
        ));
    }

    let grid = KeyGrid::new(stacked.order.len() + input.signals.len());
    let (top_row, bottom_row) = (UPPER.y(KEY_TOP), UPPER.y(grid.bottom));
    c.rect(
        KEY_LEFT * W,
        top_row,
        (KEY_RIGHT - KEY_LEFT) * W,
        bottom_row - top_row,
        Some(Color::WHITE),
        None,
    );

    let xm = (KEY_LEFT + KEY_SYMBOL / 2.0) * W;
    let half = KEY_SYMBOL * 0.35 * W;
    let (xl, xr) = (xm - half, xm + half);
    let (dy, bar) = (grid.half_height(), grid.bar());
    let text_x = pix((KEY_LEFT + KEY_SYMBOL) * W);
    let black = thin(Color::BLACK);
    for (j, (symbol, text)) in rows.iter().enumerate() {
        let y = grid.middle(j);
        match symbol {
            Symbol::Line => c.line(xl, y, xr, y, &Stroke::solid(Color::RED, SUM_WIDTH)),
            Symbol::Filled(color) => {
                c.fill(
                    &[(xl, y + dy), (xr, y + dy), (xr, y - dy), (xl, y - dy)],
                    *color,
                );
                c.line(xl, y - dy, xr, y - dy, &black);
                c.line(xl, y + dy, xr, y + dy, &black);
                c.line(xr, y + dy, xr, y - dy, &black);
                c.line(xl, y + dy, xl, y - dy, &black);
            }
            Symbol::Marker => {
                c.line(xm, y - GAP, xm, y - bar, &black);
                c.line(xm, y + GAP, xm, y + bar, &black);
                c.circle(xm, y, DATA_RADIUS, Color::BLACK);
            }
            Symbol::Hatched => hatch(c, &UPPER, xl, y - dy, xr, y + dy),
            Symbol::Signal(pen) => c.line(xl, y, xr, y, pen),
        }
        if !text.is_empty() {
            let mut size = 0.05;
            let avail = (W - text_x - 2.0).max(20.0);
            let tw = Latex::new(text, 0.0, 0.0, size, 132, 11)
                .size(&UPPER.text)
                .width;
            if tw > avail {
                size *= avail / tw;
            }
            Latex::new(text, text_x, grid.baseline(j), size, 132, 11).draw(c, &UPPER.text);
        }
    }
}

#[cfg(test)]
mod tests;
