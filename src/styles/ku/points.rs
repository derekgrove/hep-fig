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

use crate::plots::{Experiment, PAPER_WIDTH};
use crate::render::axis;
use crate::render::legend::{Entry, Legend};
use crate::render::pad::PadRect;
use crate::render::{colors, marker};
use crate::render::{Canvas, Color};
use crate::styles::painter::{drawable, label, theme, Painter, BIN_LABEL, TILTED};
use crate::styles::Preset;

/// Drawing area and points-per-pixel scale for a 1600x700 `TCanvas`.
const W: f64 = 1596.0;
const H: f64 = 672.0;
const PT: f64 = PAPER_WIDTH / W;
const LEFT: f64 = 0.07;
const RIGHT: f64 = 0.02;
const BOTTOM: f64 = 0.20;
const TOP: f64 = 0.07;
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
    let highest = series
        .iter()
        .flat_map(|s| sigs.iter().filter_map(|sig| value(s, sig)))
        .filter(|&v| drawable(v))
        .fold(f64::NEG_INFINITY, f64::max);
    let ymax = if highest > 0.0 { 1.45 * highest } else { 1.0 };

    let theme = theme(preset, experiment);
    let canvas = PadRect::canvas(W, H);
    let f = canvas.frame(LEFT, RIGHT, BOTTOM, TOP, 0.5, n as f64 + 0.5, 0.0, ymax);
    let mut p = Painter::new(Canvas::new(W, H, PT), canvas, f, &theme);
    p.outline(Some(Color::WHITE));
    let ydiv = axis::linear(0.0, ymax, 510);
    for t in ydiv.ticks.iter().filter(|t| theme.grid && t.rank == 0) {
        let y = f.bottom - t.at * (f.bottom - f.top);
        p.canvas.line(f.x1, y, f.x0, y, &p.grid);
    }
    p.empty_histogram(n, f.bottom);

    p.bottom_line();
    let names: Vec<&String> = sigs
        .iter()
        .map(|sig| labels.get(*sig).unwrap_or(sig))
        .collect();
    p.bin_labels(&names, (0.03f32 as f64) * BIN_LABEL, TILTED);
    p.bin_ticks(n, 0.03, false);
    p.draw_left_axis(&p.left_axis(&ydiv, 0.035));
    p.y_title("Exp. significance", 0.045, 0.7);

    // each fit: its markers, then its values above them
    let mut legend = Legend::new(0.08, 0.82, 0.08 + 0.2 * k as f64, 0.91);
    legend.columns = k;
    legend.text_size = 0.035;
    for (j, s) in series.iter().enumerate() {
        let dx = (j as f64 - (k as f64 - 1.0) / 2.0) * 0.22;
        let (style, index) = STYLES[j];
        let color = match preset {
            Preset::Generic => theme.color(j),
            Preset::Ku => colors::root(index).unwrap_or(Color::BLACK),
        };
        let points: Vec<(f64, f64)> = sigs
            .iter()
            .enumerate()
            .filter_map(|(i, sig)| Some((f.px(i as f64 + 1.0 + dx), value(s, sig)?)))
            .filter(|&(_, z)| drawable(z))
            .collect();
        for &(x, z) in &points {
            marker::draw(&mut p.canvas, style, x, f.py(z), 1.5, color);
        }
        for &(x, z) in &points {
            label(
                &format!("{z:.2}"),
                x,
                f.py(z + 0.05 * ymax),
                0.022,
                p.font,
                21,
            )
            .color(color)
            .draw(&mut p.canvas, &p.text);
        }
        legend.entries.push(Entry {
            option: "p".into(),
            marker: Some((style, 1.5, color)),
            ..Entry::text(&s.legend)
        });
    }
    if k > 1 {
        legend.draw(&mut p.canvas, &p.pad);
    }

    p.write(exp_label, LEFT * W, (1.0 - 0.945) * H, 0.045, 11);
    p.write(title, 0.98 * W, (1.0 - 0.945) * H, 0.04, 31);
    p.canvas.crop_to_ink(6.0)?;
    Ok(p.canvas)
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

    #[test]
    fn a_value_that_is_no_number_leaves_its_place_empty() {
        let signals = ["a", "b"].map(String::from);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let fit = [series("", &[("a", Some(1.25)), ("b", Some(bad))])];
            let svg = points("t", &fit, &signals, &HashMap::new()).unwrap().svg();
            assert!(svg.contains(">1.25<") && svg.contains(">b<"));
            assert!(!svg.contains("NaN") && !svg.contains("inf"));
        }
    }
}
