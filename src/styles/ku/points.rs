//! Multi-fit expected significance comparison figures: one marker style per fit (up to four series) per signal,
//! with printed values, a legend when comparing multiple fits, and a cropped page.
//!
//! - a 1600x700 canvas, margins left 0.07, right 0.02, bottom 0.20, top 0.07, grid in y;
//! - the signals that have a value in some fit along x as bin labels (size 0.03, tilted down by 20 degrees), y from
//!   0 to 1.45 x the largest value, titled "Exp. significance";
//! - fit j at x offset (j - (k-1)/2) x 0.22 of a bin (k fits), markers size 1.5: full square in kAzure+2, triangle up
//!   in kRed+1, circle in black, triangle down in kGreen+2; each value printed as `%.2f` in the fit's colour, 5% of
//!   the y range above its point; a signal without a value in a fit has no point there;
//! - with more than one fit, a legend of the fits in one row at the top left;
//! - "#bf{CMS} Simulation" at the top left, the title at the top right;
//! - the page cut down to the drawing, 6 points around it (`pdfcrop --margins 6`).

use std::collections::HashMap;
use std::path::Path;

use crate::plots::{Experiment, Theme, TitleAlign};
use crate::render::axis::{self, Side, VerticalAxis};
use crate::render::latex::Pad;
use crate::render::legend::{Entry, Legend};
use crate::render::pad::PadRect;
use crate::render::{colors, marker};
use crate::render::{Canvas, Color, Latex, Stroke};
use crate::styles::Preset;

use super::pix;

/// The drawing area of a 1600x700 TCanvas, and points per pixel (ROOT's PDF is 20 cm wide).
const W: f64 = 1596.0;
const H: f64 = 672.0;
const PT: f64 = 566.929_133_858_267_7 / W;
const LEFT: f64 = 0.07;
const RIGHT: f64 = 0.02;
const BOTTOM: f64 = 0.20;
const TOP: f64 = 0.07;
/// TH1's default line colour (ROOT 602).
const HIST_LINE: Color = Color(0.0, 0.0, 0.6);
/// Marker style and ROOT colour of each fit, in order.
const STYLES: [(i32, i32); 4] = [
    (21, colors::K_AZURE + 2),
    (22, colors::K_RED + 1),
    (20, colors::K_BLACK),
    (23, colors::K_GREEN + 2),
];

/// One fit: its legend text and its significance per signal (`None`, or no entry: no value).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Series {
    pub legend: String,
    pub z: HashMap<String, Option<f64>>,
}

/// The figure: `title` at the top right, `series` the fits (at most four), `signals` the signals in x order,
/// `labels` their axis labels (a signal without one is labelled by its name).
pub fn points(
    title: &str,
    series: &[Series],
    signals: &[String],
    labels: &HashMap<String, String>,
) -> Result<Canvas, String> {
    points_with_label(title, series, signals, labels, "#bf{CMS} Simulation")
}

/// [`points`] with a custom top-left experiment/status label.
pub fn points_with_label(
    title: &str,
    series: &[Series],
    signals: &[String],
    labels: &HashMap<String, String>,
    exp_label: &str,
) -> Result<Canvas, String> {
    points_with_theme(title, series, signals, labels, exp_label, Preset::Ku, None)
}

/// [`points`] with explicit [`Preset`] and [`Experiment`] theme styling.
pub fn points_with_theme(
    title: &str,
    series: &[Series],
    signals: &[String],
    labels: &HashMap<String, String>,
    exp_label: &str,
    preset: Preset,
    experiment: Option<Experiment>,
) -> Result<Canvas, String> {
    let is_generic = preset == Preset::Generic;
    let theme = Theme::for_experiment(
        experiment.unwrap_or(Experiment::Cms),
        None,
        None,
        None,
        None,
    );
    let font = if is_generic { theme.font } else { 42 };
    let draw_grid = if is_generic { theme.grid } else { true };
    let frame_width = if is_generic { theme.frame_width } else { 1.0 };
    let title_align = if is_generic {
        theme.title_align
    } else {
        TitleAlign::Center
    };

    let k = series.len();
    if k == 0 || k > STYLES.len() {
        return Err(format!(
            "{title}: {k} fits; the figure takes 1 to {}",
            STYLES.len()
        ));
    }
    let value = |s: &Series, sig: &str| s.z.get(sig).copied().flatten();
    let sigs: Vec<&String> = signals
        .iter()
        .filter(|sig| series.iter().any(|s| value(s, sig).is_some()))
        .collect();
    let n = sigs.len();
    if n == 0 {
        return Err(format!("{title}: no signal has a value"));
    }
    let raw_max = series
        .iter()
        .flat_map(|s| sigs.iter().filter_map(|sig| value(s, sig)))
        .filter(|v| v.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);
    let ymax = if raw_max > 0.0 { 1.45 * raw_max } else { 1.0 };

    let pad = Pad {
        height: H,
        ttf_height: H,
    };
    let (x0, x1, top, bottom) = (LEFT * W, (1.0 - RIGHT) * W, TOP * H, (1.0 - BOTTOM) * H);
    let (umin, umax) = (0.5, n as f64 + 0.5);
    let ux = |u: f64| x0 + (u - umin) / (umax - umin) * (x1 - x0);
    let uy = |v: f64| bottom - v / ymax * (bottom - top);
    let mut c = Canvas::new(W, H, PT);
    let black = Stroke::solid(Color::BLACK, frame_width * c.line_unit());
    let dotted = Stroke {
        color: Color::BLACK,
        width: c.line_unit(),
        dash: Some(vec![1.0 / PT, 2.0 / PT]),
    };
    c.rect(
        x0,
        top,
        x1 - x0,
        bottom - top,
        Some(Color::WHITE),
        Some(&black),
    );

    // the grid (y only), then the frame histogram (all zero: a line along the x axis) bin by bin
    let ydiv = axis::linear(0.0, ymax, 510);
    if draw_grid {
        for t in ydiv.ticks.iter().filter(|t| t.rank == 0) {
            let y = bottom - t.at * (bottom - top);
            c.line(x1, y, x0, y, &dotted);
        }
    }
    let mut hist = vec![(x0, bottom)];
    for i in 1..=n {
        let x = ux(i as f64 + 0.5);
        hist.extend([(x, bottom), (x, bottom)]);
    }
    hist.pop();
    c.polyline(&hist, &Stroke::solid(HIST_LINE, c.line_unit()));

    // x axis: the signals' labels tilted down, a tick at every bin edge
    c.line(x0, bottom, x1, bottom, &black);
    let label_size = (0.03f32 as f64) * 0.66666;
    let y_label = bottom + 3.0 * 0.005 * (bottom - top);
    for (i, sig) in sigs.iter().enumerate() {
        let l = labels.get(*sig).map_or(sig.as_str(), String::as_str);
        Latex::new(
            l,
            pix(ux(i as f64 + 1.0)),
            pix(y_label),
            label_size,
            font,
            12,
        )
        .angle(-20.0)
        .draw(&mut c, &pad);
    }
    let xtick = 0.03 * (x1 - x0) / W * H;
    for t in axis::label_ticks(n) {
        let x = x0 + t.at * (x1 - x0);
        c.line(
            x,
            bottom - xtick * 0.5f64.powi(t.rank as i32),
            x,
            bottom,
            &black,
        );
    }

    // y axis and its title
    VerticalAxis {
        x: x0,
        bottom,
        top,
        canvas: (W, H),
        side: Side::Left,
        divisions: &ydiv,
        log: false,
        tick_size: 0.03,
        label_size: 0.035,
        label_offset: 0.005,
        font,
        grid_to: None,
    }
    .draw(&mut c, &pad, &black, &dotted);
    let title_x = x0 - 1.6 * 0.045 * 0.7 * W;
    let (title_y, y_align) = match title_align {
        TitleAlign::Center => (0.5 * (top + bottom), 22),
        TitleAlign::End => (top, 32),
    };
    Latex::new(
        "Exp. significance",
        pix(title_x),
        pix(title_y),
        0.045,
        font,
        y_align,
    )
    .angle(90.0)
    .draw(&mut c, &pad);

    // each fit: its markers, then its values above them
    let mut legend = Legend::new(0.08, 0.82, 0.08 + 0.2 * k as f64, 0.91);
    legend.columns = k;
    legend.text_size = 0.035;
    for (j, s) in series.iter().enumerate() {
        let dx = if k > 1 {
            (j as f64 - (k as f64 - 1.0) / 2.0) * 0.22
        } else {
            0.0
        };
        let (style, index) = STYLES[j];
        let color = if is_generic {
            theme.color(j)
        } else {
            colors::root(index).unwrap_or(Color::BLACK)
        };
        let pts: Vec<(f64, f64)> = sigs
            .iter()
            .enumerate()
            .filter_map(|(i, sig)| value(s, sig).map(|z| (i as f64 + 1.0 + dx, z)))
            .collect();
        for &(x, y) in &pts {
            marker::draw(&mut c, style, ux(x), uy(y), 1.5, color);
        }
        for &(x, y) in &pts {
            Latex::new(
                &format!("{y:.2}"),
                pix(ux(x)),
                pix(uy(y + 0.05 * ymax)),
                0.022,
                font,
                21,
            )
            .color(color)
            .draw(&mut c, &pad);
        }
        legend.entries.push(Entry {
            option: "p".into(),
            marker: Some((style, 1.5, color)),
            ..Entry::text(&s.legend)
        });
    }
    if k > 1 {
        legend.draw(&mut c, &PadRect::canvas(W, H));
    }

    if !exp_label.is_empty() {
        Latex::new(
            exp_label,
            pix(LEFT * W),
            pix((1.0 - 0.945) * H),
            0.045,
            font,
            11,
        )
        .draw(&mut c, &pad);
    }
    Latex::new(title, pix(0.98 * W), pix((1.0 - 0.945) * H), 0.04, font, 31).draw(&mut c, &pad);
    c.crop_to_ink(6.0)?;
    Ok(c)
}

/// [`points`] written to `path` (PDF, PNG or SVG by its extension).
pub fn write_points(
    path: &Path,
    title: &str,
    series: &[Series],
    signals: &[String],
    labels: &HashMap<String, String>,
) -> Result<(), String> {
    points(title, series, signals, labels)?.save(path, 200.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(legend: &str, z: &[(&str, Option<f64>)]) -> Series {
        Series {
            legend: legend.into(),
            z: z.iter().map(|(s, v)| (s.to_string(), *v)).collect(),
        }
    }

    #[test]
    fn signals_without_values_are_left_out() {
        let signals: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let one = [series("", &[("a", Some(1.25)), ("b", None)])];
        let svg = points("t", &one, &signals, &HashMap::new()).unwrap().svg();
        // one point, its value, no legend; only signal a on the axis
        assert!(
            svg.contains(">1.25<")
                && svg.contains(">a<")
                && !svg.contains(">b<")
                && !svg.contains(">c<")
        );
        let two = [one[0].clone(), series("fit 2", &[("c", Some(0.5))])];
        let svg = points(
            "t",
            &two,
            &signals,
            &HashMap::from([("c".to_string(), "C".to_string())]),
        )
        .unwrap()
        .svg();
        assert!(svg.contains(">fit 2<") && svg.contains(">C<") && svg.contains(">0.50<"));
        assert!(points(
            "t",
            &[series("", &[("a", None)])],
            &signals,
            &HashMap::new()
        )
        .is_err());
        assert!(points("t", &[], &signals, &HashMap::new()).is_err());
        // all-zero significance values must not divide by zero
        let zero = [series("", &[("a", Some(0.0))])];
        let svg = points("t", &zero, &signals, &HashMap::new()).unwrap().svg();
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
    }
}
