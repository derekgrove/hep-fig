//! The KU style: publication-ready HEP fit figures drawn without ROOT. This file holds the shared pieces
//! (process titles, colours, canvas size); `stack_figure.rs` draws pre/post-fit stack plots, `significance.rs`
//! expected significances, `cutflow2d.rs` 2D yield tables, [`yield_tables`] styled yield tables with a leading
//! `Sum` column, and [`points`] multi-fit significance comparison plots.
//!
//! The stack plots follow the KU layout with clean statistical semantics:
//! - a 1200x700 TCanvas (1196x672 pixels drawn, a 20 cm wide PDF page); top pad 0.5-1, ratio pad 0.05-0.5;
//! - backgrounds sorted by total yield, largest on top; visual stacked bars accumulate non-negative layers only,
//!   while the red "SM total" is the true unfloored sum of all backgrounds (or the input's `total_background`);
//! - "Bkg unc." uses the input's correlated `total_background` uncertainty when present, else all background errors
//!   (including negative-yield components) added in quadrature, hatched (ROOT style 3354);
//! - log y from max(0.9 hmin, min(0.5, 0.1 hmax)) to 1.8 hmax, where hmax covers the visual stack top,
//!   SM total + Bkg unc., and data + upper data error;
//! - data points carry exact asymmetric 68% Garwood errors when provided; ratio = data / SM total (omitted where
//!   SM total <= 0), its range from valid finite points and errors, never inside [0.6, 1.4];
//! - tick labels, bracketed tiers and the header from the channel names (`bins.rs`);
//! - text sizes in whole pixels, Helvetica (TeX Gyre Heros) except the legend in Times (TeX Gyre Termes), anchored
//!   on the whole pixel ROOT truncates to.

mod bins;
mod cutflow2d;
mod impacts;
mod limits;
mod points;
mod significance;
mod stack_figure;
mod xsec;
mod yield_tables;
mod zscore;

pub use points::{points, points_with_label, points_with_theme, write_points, Series};
pub use yield_tables::{
    write_yield_tables, yield_tables, yield_tables_with_options, yield_tables_with_preset,
    yield_tables_with_signals, TableLabels,
};

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::render::axis::linear;
use crate::render::latex::LINE_UNIT;
use crate::render::{Canvas, Color, Latex, Pad, Stroke};

use super::{Figure, ImpactsOptions, LimitsOptions, Preset, StackFigure, Style};

/// Canvas size in pixels (ROOT's drawing area of a 1200x700 TCanvas).
const W: f64 = 1196.0;
const H: f64 = 672.0;
/// Points per pixel: ROOT's PDF is 20 cm wide.
const PT: f64 = 566.929_133_858_267_7 / W;
/// Left and right pad margins, as fractions of the canvas width: 0.07 and 0.12.
const LEFT: f64 = 0.07;
const RIGHT: f64 = 0.12;
/// Error bars stop this far from the marker centre (3 pixels).
const GAP: f64 = 3.0;
/// ROOT hatch 3354 (`TPad::PaintHatches`): 45-degree lines 0.003 x 3 apart in "true NDC" (units of the
/// pad's width here), i.e. this far apart horizontally, anchored at the pad's lower-left corner.
const HATCH_PITCH: f64 = 0.009 * std::f64::consts::SQRT_2 * W;
const GRAY2: Color = Color(0.4, 0.4, 0.4);
/// Where the y-axis labels end (right edge, pixels) and where the y titles sit, measured on ROOT's output.
const TOP_LABEL_RIGHT: f64 = 72.0;
const RATIO_LABEL_RIGHT: f64 = 77.0;
const TOP_TITLE_X: f64 = 21.0;
const EXPONENT_X: f64 = 83.0;
const RATIO_TITLE_X: f64 = 23.0;
/// Whole-pixel correction measured over the 44 reference figures: x-axis tick labels sit one pixel lower than the
/// plain rules give.
const TICK_LABEL_DY: f64 = 1.0;

/// The process labels and colours.
struct Table {
    labels: HashMap<String, String>,
    colors: HashMap<String, Color>,
    fallback: Vec<Color>,
}

impl Table {
    fn parse(text: &str, into: &mut Table) -> Result<(), String> {
        let v: toml::Value = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
        if let Some(f) = v.get("fallback").and_then(|f| f.as_array()) {
            into.fallback = f
                .iter()
                .filter_map(|c| c.as_str().and_then(Color::hex))
                .collect();
        }
        if let Some(p) = v.get("process").and_then(|p| p.as_table()) {
            for (name, e) in p {
                if let Some(l) = e.get("label").and_then(|l| l.as_str()) {
                    into.labels.insert(name.clone(), l.to_string());
                }
                if let Some(c) = e.get("color").and_then(|c| c.as_str()) {
                    let c = Color::hex(c)
                        .ok_or(format!("process {name}: color '{c}' is not #rrggbb"))?;
                    into.colors.insert(name.clone(), c);
                }
            }
        }
        Ok(())
    }
}

/// The KU style (with opt-in [`Preset::Generic`] theme-aware rendering isolation).
pub struct Ku {
    table: Table,
    /// Colours handed out to processes the table does not know, in order of appearance (the framework keeps
    /// these for the rest of the run).
    assigned: RefCell<(usize, HashMap<String, Color>)>,
    /// Labels from `--processes` files: these win over every built-in rule.
    user_labels: HashMap<String, String>,
    /// Colours explicitly provided via `--processes` files (preserved in both `Ku` and `Generic` presets).
    user_colors: HashMap<String, Color>,
    /// Optional experiment/status label override (`--experiment` / `--exp-label`).
    pub(super) exp_label: Option<String>,
    /// Optional active collaboration theme (`--experiment`).
    pub(super) experiment: Option<crate::plots::Experiment>,
    /// Active visual layout preset (`Ku` default for 100% backward compatibility, or `Generic`).
    pub(super) preset: Preset,
    /// Whether `set_preset` was explicitly called (so `set_experiment` does not override `--preset ku`).
    explicit_preset: bool,
}

impl Ku {
    pub fn new() -> Ku {
        let mut table = Table {
            labels: HashMap::new(),
            colors: HashMap::new(),
            fallback: Vec::new(),
        };
        Table::parse(include_str!("processes.toml"), &mut table)
            .expect("the built-in process table");
        Ku {
            table,
            assigned: RefCell::new((0, HashMap::new())),
            user_labels: HashMap::new(),
            user_colors: HashMap::new(),
            exp_label: None,
            experiment: None,
            preset: Preset::Ku,
            explicit_preset: false,
        }
    }

    /// Construct a style explicitly configured for [`Preset::Ku`] or [`Preset::Generic`].
    pub fn with_preset(preset: Preset) -> Ku {
        let mut ku = Ku::new();
        ku.preset = preset;
        ku.explicit_preset = true;
        ku
    }

    /// Active collaboration theme resolved from `self.experiment` (defaulting to CMS).
    pub(super) fn theme(&self) -> crate::plots::Theme {
        let exp = self.experiment.unwrap_or(crate::plots::Experiment::Cms);
        crate::plots::Theme::for_experiment(exp, None, None, None, None)
    }

    /// Colour for a process in [`Preset::Generic`] mode: explicit `--processes` colour wins, else the active theme palette.
    pub(super) fn generic_color(
        &self,
        process: &str,
        theme: crate::plots::Theme,
        idx: usize,
    ) -> Color {
        if let Some(&c) = self.user_colors.get(process) {
            return c;
        }
        theme.color(idx)
    }

    fn color(&self, process: &str) -> Color {
        if let Some(c) = self.table.colors.get(process) {
            return *c;
        }
        let mut a = self.assigned.borrow_mut();
        if let Some(c) = a.1.get(process) {
            return *c;
        }
        let c = self
            .table
            .fallback
            .get(a.0 % self.table.fallback.len().max(1))
            .copied()
            .unwrap_or(Color::BLACK);
        a.0 += 1;
        a.1.insert(process.to_string(), c);
        c
    }

    fn label(&self, process: &str) -> String {
        self.table
            .labels
            .get(process)
            .cloned()
            .unwrap_or_else(|| process.to_string())
    }

    /// The framework's title of a process (`m_Title`), if it has a non-empty one.
    fn title(&self, process: &str) -> Option<String> {
        self.table
            .labels
            .get(process)
            .filter(|l| !l.is_empty())
            .cloned()
    }

    /// A signal's axis label in significance plots: a `--processes` label, else the built-in title, else the name.
    fn significance_label(&self, signal: &str) -> String {
        if let Some(l) = self.user_labels.get(signal) {
            return l.clone();
        }
        self.table
            .labels
            .get(signal)
            .cloned()
            .unwrap_or_else(|| signal.to_string())
    }

    /// A row label in 2D yield tables: a `--processes` label, else the built-in title, else the name.
    fn cutflow_label(&self, process: &str) -> String {
        if let Some(l) = self.user_labels.get(process) {
            return l.clone();
        }
        self.title(process).unwrap_or_else(|| process.to_string())
    }
}

impl Default for Ku {
    fn default() -> Self {
        Ku::new()
    }
}

/// The plot frame of a pad, in pixels.
#[derive(Clone, Copy)]
struct Frame {
    x0: f64,
    x1: f64,
    top: f64,
    bottom: f64,
}

/// A pad: its vertical extent in pixels and its text metrics.
#[derive(Clone, Copy)]
struct PadBox {
    top: f64,
    bottom: f64,
    text: Pad,
}

impl PadBox {
    fn height(&self) -> f64 {
        self.bottom - self.top
    }
    /// Pixel row of a pad NDC y.
    fn y(&self, ndc: f64) -> f64 {
        self.bottom - ndc * self.height()
    }
    fn frame(&self, top_margin: f64, bottom_margin: f64) -> Frame {
        Frame {
            x0: LEFT * W,
            x1: (1.0 - RIGHT) * W,
            top: self.y(1.0 - top_margin),
            bottom: self.y(bottom_margin),
        }
    }
}

use crate::render::axis::pixel as pix;

fn thin(color: Color) -> Stroke {
    Stroke::solid(color, LINE_UNIT)
}

fn dotted() -> Stroke {
    Stroke {
        color: Color::BLACK,
        width: LINE_UNIT,
        dash: Some(vec![1.0 / PT, 2.0 / PT]),
    }
}

/// Hatch the rectangle [x0, x1] x [y0, y1] with ROOT's style 3354, as `TPad::PaintHatches` does:
/// lines anchored at the pad's lower-left corner, with the pad height ROOT uses for "true NDC" being
/// its integer pixel height, so in a pad whose edges are not whole pixels the lines are a hair off 45 degrees.
fn hatch(c: &mut Canvas, pad: &PadBox, x0: f64, y0: f64, x1: f64, y1: f64) {
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let s = thin(GRAY2);
    // lines: x + sy * y = cst, cst = sy * pad.bottom + k * pitch
    let sy = ((H - pad.top).floor() - (H - pad.bottom).floor()) / pad.height();
    let base = sy * pad.bottom;
    let k0 = ((x0 + sy * y0 - base) / HATCH_PITCH).ceil() as i64;
    let k1 = ((x1 + sy * y1 - base) / HATCH_PITCH).floor() as i64;
    for k in k0..=k1 {
        let cst = base + k as f64 * HATCH_PITCH;
        let lo = x0.max(cst - sy * y1);
        let hi = x1.min(cst - sy * y0);
        if hi > lo {
            c.line(hi, (cst - hi) / sy, lo, (cst - lo) / sy, &s);
        }
    }
}

/// A data point: marker, then error bars that stop `GAP` short of its centre (ROOT's "E" drawing).
#[allow(clippy::too_many_arguments)]
fn point(c: &mut Canvas, f: &Frame, xl: f64, xh: f64, y: f64, ylo: f64, yhi: f64, radius: f64) {
    let s = thin(Color::BLACK);
    let x = 0.5 * (xl + xh);
    let clamp = |v: f64| v.clamp(f.top, f.bottom);
    let inside = y >= f.top && y <= f.bottom;
    let (ylo, yhi) = (clamp(ylo), clamp(yhi));
    if ylo > y + GAP && inside {
        c.line(x, ylo, x, y + GAP, &s);
    }
    if yhi < y - GAP && inside {
        c.line(x, y - GAP, x, yhi, &s);
    }
    if inside {
        if x - GAP > xl {
            c.line(xl, y, x - GAP, y, &s);
        }
        if x + GAP < xh {
            c.line(x + GAP, y, xh, y, &s);
        }
        c.circle(x, y, radius, Color::BLACK);
    }
}

/// A set name as a file name: letters, digits, `-` and `.` kept, everything else `_`.
fn file_name(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The x-axis tick labels for `n` bins (`docs/cleanroom/bins_and_brackets.md` section 8): vertical beyond 30 bins,
/// and their size (before the 2/3 of the drawing) four bin widths, kept within [0.085, 0.09].
fn tick_label_layout(n: usize) -> (bool, f64) {
    let bin = 0.81 / n as f64;
    (n > 30, (4.0 * bin).clamp(0.085, 0.09))
}

/// Whether the bins' tick labels are drawn: only when they are not all the same.
fn tick_labels_differ(labels: &[String]) -> bool {
    labels.windows(2).any(|pair| pair[0] != pair[1])
}

/// One mark of the bracket tiers: x in canvas-width fractions, y in ratio-pad fractions from its bottom edge.
#[derive(Debug, Clone, PartialEq)]
enum Mark {
    /// A gray line from (x1, y1) to (x2, y2).
    Line(f64, f64, f64, f64),
    /// A text: string, x, y, size, TLatex alignment.
    Text(String, f64, f64, f64, u8),
}

/// The bracket tiers under the ratio pad (`docs/cleanroom/bins_and_brackets.md` section 9), in drawing order.
fn bracket_marks(tiers: &[bins::Tier], tick_labels: &[String]) -> Vec<Mark> {
    let mut marks = Vec::new();
    let k = tiers.len();
    if k == 0 || tick_labels.is_empty() {
        return marks;
    }
    let n = tick_labels.len();
    let bin = 0.81 / n as f64;
    let ticks_drawn = tick_labels_differ(tick_labels);
    let (vertical, tick_size) = tick_label_layout(n);
    // the room the tick labels take below the axis
    let clearance = if !ticks_drawn {
        0.005
    } else if vertical {
        let longest = tick_labels
            .iter()
            .map(|l| l.len())
            .max()
            .unwrap_or(0)
            .max(1) as f64;
        (0.005 + tick_size * 0.55 * longest + 0.01).min(0.175)
    } else {
        (0.005 + tick_size * 1.01 + 0.001).min(0.175)
    };
    let zone = 0.35 - clearance;
    let height = 0.95 * zone / k as f64;
    for (t, tier) in tiers.iter().enumerate() {
        let upper = zone - t as f64 * height;
        let lower = upper - height;
        let bar = upper - 0.12 * height;
        let quiet = t == 0 && !ticks_drawn;
        for b in &tier.brackets {
            let x1 = LEFT + (b.bins.start() - 1) as f64 * bin + 0.004;
            let x2 = LEFT + *b.bins.end() as f64 * bin - 0.004;
            let xc = (x1 + x2) / 2.0;
            let (y, size) = if quiet {
                ((upper + lower) / 2.0, (0.8 * bin).clamp(0.03, 0.1))
            } else {
                let end = bar + 0.30 * height;
                marks.extend([
                    Mark::Line(x1, bar, x2, bar),
                    Mark::Line(x1, bar, x1, end),
                    Mark::Line(x2, bar, x2, end),
                ]);
                let padding = if b.text.contains(['^', '_']) {
                    0.13 * height
                } else {
                    0.08 * height
                };
                let by_width = (0.65 * (x2 - x1)).clamp(0.02, 0.1) + 0.004 * t as f64;
                let by_bin = (0.8 * bin).clamp(0.04, 0.1);
                let size = (bar - lower - 2.0 * padding)
                    .max(0.02)
                    .min(by_width.max(by_bin))
                    .min(0.1);
                ((bar + lower) / 2.0 - 0.001, size)
            };
            marks.push(Mark::Text(b.text.clone(), xc, y, size, 22));
            if !b.caption.is_empty() {
                marks.push(Mark::Text(b.caption.clone(), 0.06, y, size, 32));
            }
        }
    }
    marks
}

/// Draw the bracket tiers under the ratio pad.
fn draw_brackets(c: &mut Canvas, pad: &PadBox, tiers: &[bins::Tier], tick_labels: &[String]) {
    let gray = thin(GRAY2);
    for mark in bracket_marks(tiers, tick_labels) {
        match mark {
            Mark::Line(x1, y1, x2, y2) => c.line(x1 * W, pad.y(y1), x2 * W, pad.y(y2), &gray),
            Mark::Text(s, x, y, size, align) => {
                Latex::new(&s, pix(x * W), pix(pad.y(y)), size, 42, align).draw(c, &pad.text)
            }
        }
    }
}

/// Major and minor tick values of a linear axis over [lo, hi]: about `n1` labelled steps, each split in about `n2`
/// (the minor list holds every tick, majors included). A tick must lie inside the range itself, up to rounding: a
/// zero just below a range starting at 0.01 is left out.
fn linear_ticks(lo: f64, hi: f64, n1: i32, n2: i32) -> (Vec<f64>, Vec<f64>) {
    let axis = linear(lo, hi, 100 * n2 + n1);
    let labelled = axis.labels.len();
    let step = if labelled > 1 {
        (axis.high - axis.low) / (labelled - 1) as f64
    } else {
        hi - lo
    };
    let slack = 1e-9 * (hi - lo);
    let inside = |v: &f64| *v >= lo - slack && *v <= hi + slack;
    let majors = (0..labelled)
        .map(|i| axis.low + i as f64 * step)
        .filter(inside)
        .collect();
    let minors = axis
        .ticks
        .iter()
        .map(|t| lo + t.at * (hi - lo))
        .filter(inside)
        .collect();
    (majors, minors)
}

/// A linear axis label as ROOT prints it ("0.5", "1", "1.5", "10000").
fn number(v: f64) -> String {
    let r = (v * 1e9).round() / 1e9;
    let s = format!("{r}");
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

impl Style for Ku {
    fn order_channels(&self, channels: &mut [String]) {
        if self.preset == Preset::Ku {
            bins::sort(channels);
        }
    }

    fn stack_path(&self, group: &str, fit: &str, ext: &str) -> PathBuf {
        // PlottingTools.h: pdfs/<SanitizeString(group)>/can_stack_shapes_<fit>_<group>.pdf
        let clean: String = group
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        PathBuf::from(&clean).join(format!("can_stack_shapes_{fit}_{clean}.{ext}"))
    }

    fn add_processes(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut mine = Table {
            labels: HashMap::new(),
            colors: HashMap::new(),
            fallback: Vec::new(),
        };
        Table::parse(&text, &mut mine).map_err(|e| format!("{}: {e}", path.display()))?;
        self.user_labels.extend(mine.labels.clone());
        self.user_colors.extend(mine.colors.clone());
        Table::parse(&text, &mut self.table).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn significance(&self, set: &crate::significance::Set) -> Result<Canvas, String> {
        significance::draw(self, set)
    }

    fn significance_path(&self, set: &str, ext: &str) -> PathBuf {
        if set.is_empty() {
            PathBuf::from(format!("Significance.{ext}"))
        } else {
            PathBuf::from(format!("Significance_{}.{ext}", file_name(set)))
        }
    }

    fn cutflow2d(&self, table: &crate::cutflow::Table, lumi: i64) -> Result<Canvas, String> {
        cutflow2d::draw(self, table, lumi)
    }

    fn cutflow2d_path(&self, group: &str, mode: &str, ext: &str) -> PathBuf {
        PathBuf::from(format!(
            "{}_Cutflow2D_{mode}.{ext}",
            group.replace([' ', '/'], "_")
        ))
    }

    fn impacts(
        &self,
        impacts: &crate::impacts::Impacts,
        options: &ImpactsOptions,
    ) -> Result<Vec<Figure>, String> {
        impacts::draw(self, impacts, options)
    }

    fn limits_with(
        &self,
        limits: &crate::limits::Limits,
        options: &LimitsOptions,
    ) -> Result<Vec<Figure>, String> {
        limits::draw(self, limits, options)
    }

    fn zscore(&self, histogram: &crate::zscore::Histogram) -> Result<Vec<Figure>, String> {
        zscore::draw(self, histogram)
    }

    fn stack(&self, fig: &StackFigure) -> Result<Canvas, String> {
        stack_figure::draw(self, fig)
    }

    fn set_exp_label(&mut self, label: Option<String>) {
        self.exp_label = label;
    }

    fn set_preset(&mut self, preset: Preset) {
        self.preset = preset;
        self.explicit_preset = true;
    }

    fn set_experiment(&mut self, experiment: Option<crate::plots::Experiment>) {
        self.experiment = experiment;
        if !self.explicit_preset {
            self.preset = Preset::resolve(None, experiment);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_axis_like_root() {
        // the reference 0J High-PTISR Mid-RISR fit_b ratio pad: range 0.4671..1.6641 gives 0.5, 1, 1.5
        let (maj, min) = linear_ticks(0.4671, 1.6641, 5, 5);
        assert_eq!(
            maj.iter().map(|v| number(*v)).collect::<Vec<_>>(),
            ["0.5", "1", "1.5"]
        );
        assert!(min.len() == 12, "{min:?}");
        let (maj, _) = linear_ticks(0.55, 1.48, 5, 5);
        assert_eq!(
            maj.iter().map(|v| number(*v)).collect::<Vec<_>>(),
            ["0.6", "0.8", "1", "1.2", "1.4"]
        );
    }

    #[test]
    fn process_label_overrides_and_fallbacks() {
        let mut ku = Ku::new();
        assert_eq!(ku.significance_label("sig_m300"), "sig_m300");
        assert_eq!(ku.cutflow_label("ttbar"), "t #bar{t} + X");
        assert_eq!(ku.cutflow_label("sig_m300"), "sig_m300");
        ku.user_labels
            .insert("sig_m300".into(), "Signal (m = 300 GeV)".into());
        assert_eq!(ku.significance_label("sig_m300"), "Signal (m = 300 GeV)");
        assert_eq!(ku.cutflow_label("sig_m300"), "Signal (m = 300 GeV)");
    }

    #[test]
    fn tick_layout_spec_section_8() {
        for (n, vertical, size) in [
            (1, false, 0.09),
            (30, false, 0.09),
            (31, true, 0.09),
            (37, true, 0.087567567568),
            (38, true, 0.085263157895),
            (456, true, 0.085),
        ] {
            let (v, s) = tick_label_layout(n);
            assert_eq!(v, vertical, "{n}");
            assert!((s - size).abs() < 1e-12, "{n}: {s}");
        }
    }

    fn tiers(spans: &[&[(usize, usize, &str, &str)]]) -> Vec<bins::Tier> {
        let bracket = |&(first, last, text, caption): &(usize, usize, &str, &str)| bins::Bracket {
            bins: first..=last,
            text: text.into(),
            caption: caption.into(),
        };
        spans
            .iter()
            .map(|tier| bins::Tier {
                variable: "tier",
                brackets: tier.iter().map(bracket).collect(),
            })
            .collect()
    }

    fn assert_marks(got: &[Mark], want: &[Mark]) {
        assert_eq!(got.len(), want.len(), "{got:?}");
        let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
        for (g, w) in got.iter().zip(want) {
            let same = match (g, w) {
                (Mark::Line(a, b, c, d), Mark::Line(e, f, g, h)) => {
                    near(*a, *e) && near(*b, *f) && near(*c, *g) && near(*d, *h)
                }
                (Mark::Text(s, x, y, z, a), Mark::Text(t, u, v, w, b)) => {
                    s == t && near(*x, *u) && near(*y, *v) && near(*z, *w) && a == b
                }
                _ => false,
            };
            assert!(same, "{g:?} != {w:?}");
        }
    }

    #[test]
    fn brackets_spec_section_9() {
        let text =
            |s: &str, x: f64, y: f64, size: f64, align: u8| Mark::Text(s.into(), x, y, size, align);
        // all_ticks_same: the innermost tier is quiet when the tick labels are not drawn
        let t = tiers(&[
            &[
                (1, 1, "[0,10]", "M_{#perp}"),
                (2, 2, " > 10", ""),
                (3, 3, "[0,10]", ""),
                (4, 4, " > 10", ""),
            ],
            &[(1, 2, "[0.8,0.9]", "R_{ISR}"), (3, 4, "[0.9,1]", "")],
        ]);
        let ticks = vec!["#it{l}^{#pm}#it{l}^{#pm}".to_string(); 4];
        assert_marks(
            &bracket_marks(&t, &ticks),
            &[
                text("[0,10]", 0.17125, 0.2630625, 0.1, 22),
                text("M_{#perp}", 0.06, 0.2630625, 0.1, 32),
                text(" > 10", 0.37375, 0.2630625, 0.1, 22),
                text("[0,10]", 0.57625, 0.2630625, 0.1, 22),
                text(" > 10", 0.77875, 0.2630625, 0.1, 22),
                Mark::Line(0.074, 0.16146, 0.471, 0.16146),
                Mark::Line(0.074, 0.16146, 0.074, 0.2106225),
                Mark::Line(0.471, 0.16146, 0.471, 0.2106225),
                text("[0.8,0.9]", 0.2725, 0.088355, 0.1, 22),
                text("R_{ISR}", 0.06, 0.088355, 0.1, 32),
                Mark::Line(0.479, 0.16146, 0.876, 0.16146),
                Mark::Line(0.479, 0.16146, 0.479, 0.2106225),
                Mark::Line(0.876, 0.16146, 0.876, 0.2106225),
                text("[0.9,1]", 0.6775, 0.088355, 0.1, 22),
            ],
        );
        // vertical_32_bins, first span of each tier: vertical tick labels, the longest 14 bytes
        let mperp: Vec<(usize, usize, &str, &str)> = (1..=16)
            .map(|i| {
                (
                    2 * i - 1,
                    2 * i,
                    ["[0,10]", "[10,20]", "[20,30]", " > 30"][(i - 1) % 4],
                    if i == 1 { "M_{#perp}" } else { "" },
                )
            })
            .collect();
        let risr: Vec<(usize, usize, &str, &str)> = (1..=4)
            .map(|i| {
                (
                    8 * i - 7,
                    8 * i,
                    ["[0.6,0.7]", "[0.7,0.8]", "[0.8,0.9]", "[0.9,1]"][i - 1],
                    if i == 1 { "R_{ISR}" } else { "" },
                )
            })
            .collect();
        let t = tiers(&[&mperp, &risr]);
        let ticks: Vec<String> = (0..32)
            .map(|i| {
                if i % 2 == 0 {
                    "e^{+}e^{-}"
                } else {
                    "#mu^{+}#mu^{-}"
                }
                .to_string()
            })
            .collect();
        let marks = bracket_marks(&t, &ticks);
        assert_eq!(marks.len(), 16 * 4 + 1 + 4 * 4 + 1);
        assert_marks(
            &marks[..5],
            &[
                Mark::Line(0.074, 0.165025, 0.116625, 0.165025),
                Mark::Line(0.074, 0.165025, 0.074, 0.1899625),
                Mark::Line(0.116625, 0.165025, 0.116625, 0.1899625),
                text("[0,10]", 0.0953125, 0.12745, 0.04, 22),
                text("M_{#perp}", 0.06, 0.12745, 0.04, 32),
            ],
        );
        assert_marks(
            &marks[65..70],
            &[
                Mark::Line(0.074, 0.0819, 0.2685, 0.0819),
                Mark::Line(0.074, 0.0819, 0.074, 0.1068375),
                Mark::Line(0.2685, 0.0819, 0.2685, 0.1068375),
                text("[0.6,0.7]", 0.17125, 0.044325, 0.05985, 22),
                text("R_{ISR}", 0.06, 0.044325, 0.05985, 32),
            ],
        );
        // one_bin and no tiers: nothing
        assert!(bracket_marks(&[], &ticks).is_empty());
    }

    #[test]
    fn hatch_lines_where_root_puts_them() {
        // Run2_3L_Silver fit_b, ROOT's PDF (points, y up): in the ratio pad (rows 336..638.4, 303 whole pixels)
        // the band of the bin 345.827..371.339 has a hatch line from (371.339, 84.0656) to (357.914, 70.6681).
        let ratio = PadBox {
            top: 0.5 * H,
            bottom: 0.95 * H,
            text: Pad {
                height: 0.45 * H,
                ttf_height: 302.0,
            },
        };
        let px = |x: f64, y: f64| (x / PT, (H * PT - y) / PT);
        let (lo, hi) = (px(345.827, 70.6681), px(371.339, 120.0));
        let mut c = Canvas::new(W, H, PT);
        hatch(&mut c, &ratio, lo.0, hi.1, hi.0, lo.1);
        let near = |a: f64, b: f64| (a - b).abs() * PT < 2e-3;
        let (p, q) = (px(371.339, 84.0656), px(357.914, 70.6681));
        let found = c.svg().lines().any(|l| {
            let v: Vec<f64> = l
                .split('"')
                .skip(1)
                .step_by(2)
                .take(4)
                .filter_map(|t| t.parse().ok())
                .collect();
            v.len() == 4 && near(v[0], p.0) && near(v[1], p.1) && near(v[2], q.0) && near(v[3], q.1)
        });
        assert!(found, "{}", c.svg());
    }
}
