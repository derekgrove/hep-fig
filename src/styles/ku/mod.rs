//! The KU look: the figures CascadesCombine (60032a6) draws with ROOT 6.30. This file holds the stack plots of
//! `PlotFitDiagnostics.x` (PlottingTools.h `Plot_Stack`, PlottingHelpers.h) and the shared pieces (process titles,
//! colours, canvas size); `significance.rs` is `PlotSignificances.x`, `cutflow2d.rs` is `PlotYields.x`.
//!
//! The stack plots reproduce what that code does, including its quirks, so the figures match the framework's:
//! - a 1200x700 TCanvas (1196x672 pixels drawn, a 20 cm wide PDF page); top pad 0.5-1, ratio pad 0.05-0.5;
//! - backgrounds sorted by yield, largest on top; every bin floored to the smallest positive content of the
//!   figure (`hmin`); the red "SM total" is the sum of the floored processes;
//! - "Bkg unc." is the per-process errors added in quadrature (no correlations), hatched (ROOT style 3354);
//! - log y from max(0.9 hmin, 0.5) to 1.8 hmax (hmax: the largest single process or data bin);
//! - ratio = data / SM total with ROOT's `TH1::Divide` errors, its range from the points and errors, never
//!   inside [0.6, 1.4];
//! - tick labels, bracketed tiers and the header from the channel names (`bins.rs`);
//! - text sizes in whole pixels, Helvetica (TeX Gyre Heros) except the legend in Times (TeX Gyre Termes), anchored
//!   on the whole pixel ROOT truncates to.

mod bins;
mod cutflow2d;
mod impacts;
mod limits;
mod significance;
mod xsec;
mod zscore;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::render::axis::optimize;
use crate::render::latex::LINE_UNIT;
use crate::render::{Canvas, Color, Latex, Pad, Stroke};
use crate::stack::Series;

use super::{Figure, ImpactsOptions, StackFigure, Style};

/// Canvas size in pixels (ROOT's drawing area of a 1200x700 TCanvas).
const W: f64 = 1196.0;
const H: f64 = 672.0;
/// Points per pixel: ROOT's PDF is 20 cm wide.
const PT: f64 = 566.929_133_858_267_7 / W;
/// Pad margins (`hlo - 0.02`, `hhi - 0.1` with data).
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
            into.fallback = f.iter().filter_map(|c| c.as_str().and_then(Color::hex)).collect();
        }
        if let Some(p) = v.get("process").and_then(|p| p.as_table()) {
            for (name, e) in p {
                if let Some(l) = e.get("label").and_then(|l| l.as_str()) {
                    into.labels.insert(name.clone(), l.to_string());
                }
                if let Some(c) = e.get("color").and_then(|c| c.as_str()) {
                    let c = Color::hex(c).ok_or(format!("process {name}: color '{c}' is not #rrggbb"))?;
                    into.colors.insert(name.clone(), c);
                }
            }
        }
        Ok(())
    }
}

/// The KU style.
pub struct Ku {
    table: Table,
    /// Colours handed out to processes the table does not know, in order of appearance (the framework keeps
    /// these for the rest of the run).
    assigned: RefCell<(usize, HashMap<String, Color>)>,
    /// Labels from `--processes` files: these win over every built-in rule.
    user_labels: HashMap<String, String>,
}

impl Ku {
    pub fn new() -> Ku {
        let mut table = Table { labels: HashMap::new(), colors: HashMap::new(), fallback: Vec::new() };
        Table::parse(include_str!("processes.toml"), &mut table).expect("the built-in process table");
        Ku { table, assigned: RefCell::new((0, HashMap::new())), user_labels: HashMap::new() }
    }

    fn color(&self, process: &str) -> Color {
        if let Some(c) = self.table.colors.get(process) {
            return *c;
        }
        let mut a = self.assigned.borrow_mut();
        if let Some(c) = a.1.get(process) {
            return *c;
        }
        let c = self.table.fallback.get(a.0 % self.table.fallback.len().max(1)).copied().unwrap_or(Color::BLACK);
        a.0 += 1;
        a.1.insert(process.to_string(), c);
        c
    }

    fn label(&self, process: &str) -> String {
        self.table.labels.get(process).cloned().unwrap_or_default()
    }

    /// The framework's title of a process (`m_Title`), if it has a non-empty one.
    fn title(&self, process: &str) -> Option<String> {
        self.table.labels.get(process).filter(|l| !l.is_empty()).cloned()
    }

    /// A signal's axis label in PlotSignificances: a `--processes` label, else the framework's title, else the
    /// TChiWZ masses, else the name.
    fn significance_label(&self, signal: &str) -> String {
        if let Some(l) = self.user_labels.get(signal) {
            return l.clone();
        }
        match self.table.labels.get(signal) {
            Some(l) => l.clone(),
            None if signal.contains("TChiWZ") => sms_title(signal),
            None => signal.to_string(),
        }
    }

    /// A row label in PlotYields' tables: a `--processes` label, else the TChiWZ masses, else the framework's
    /// title, else the name.
    fn cutflow_label(&self, process: &str) -> String {
        if let Some(l) = self.user_labels.get(process) {
            return l.clone();
        }
        if process.contains("TChiWZ") {
            return sms_title(process);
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
        Frame { x0: LEFT * W, x1: (1.0 - RIGHT) * W, top: self.y(1.0 - top_margin), bottom: self.y(bottom_margin) }
    }
}

use crate::render::axis::pixel as pix;

fn thin(color: Color) -> Stroke {
    Stroke::solid(color, LINE_UNIT)
}

fn dotted() -> Stroke {
    Stroke { color: Color::BLACK, width: LINE_UNIT, dash: Some(vec![1.0 / PT, 2.0 / PT]) }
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
        c.line(xl, y, x - GAP, y, &s);
        c.line(x + GAP, y, xh, y, &s);
        c.circle(x, y, radius, Color::BLACK);
    }
}

/// A set name as a file name: letters, digits, `-` and `.` kept, everything else `_`.
fn file_name(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect()
}

/// PlottingHelpers.h `makeSMSChiTitle`: "#tilde{#chi}^{0}_{2} #tilde{#chi}^{#pm}_{1} m1, m2, m3" from a name
/// ending in `_<m1>_<m3>` (m2 = m1, or the mean for "Sandwich" models). The framework divides the masses by 100
/// (its signal names carry masses x100, `UnquantizeMass`); names with plain GeV masses (a parent below 10000, as in
/// cascades_yields and older CascadesCombine runs) are shown as they are.
fn sms_title(key: &str) -> String {
    let model = if key.contains("TChiWZ") {
        "TChiWZ"
    } else if key.contains("TChiHZ") {
        "TChiHZ"
    } else if key.contains("TChipmWW") || key.contains("TChiWW") {
        "TChipmWW"
    } else {
        "Unknown"
    };
    let particles = match model {
        "TChiWZ" | "TChiHZ" => "#tilde{#chi}^{0}_{2} #tilde{#chi}^{#pm}_{1}",
        "TChipmWW" => "#tilde{#chi}^{#pm}_{1} #tilde{#chi}^{#mp}_{1}",
        _ => "#tilde{#chi} #tilde{#chi}",
    };
    let mut parts = key.rsplit('_');
    let (Some(m3), Some(m1)) = (parts.next(), parts.next()) else { return "Invalid".into() };
    // std::stoi: leading digits
    let stoi = |s: &str| -> Option<i64> {
        let t = s.trim_start();
        let n: String = t.chars().enumerate().take_while(|(i, c)| c.is_ascii_digit() || (*i == 0 && (*c == '-' || *c == '+'))).map(|(_, c)| c).collect();
        n.parse().ok()
    };
    let (Some(m1), Some(m3)) = (stoi(m1), stoi(m3)) else { return "Invalid".into() };
    let m2 = if key.contains("Sandwich") && model != "TChipmWW" { (m1 + m3) / 2 } else { m1 };
    let unquantize = |m: i64| if m1 >= 10000 { ((m as f32) / 100.0) as i64 } else { m };
    let mut extra = String::new();
    if key.contains("preUL") {
        extra += "preUL ";
    }
    if key.contains("TEST") {
        extra += "TEST ";
    }
    format!("{extra}{particles} {}, {}, {}", unquantize(m1), unquantize(m2), unquantize(m3))
}

/// Major and minor tick values of a linear axis over [lo, hi] with ROOT divisions `n1` (primary) and `n2`.
fn linear_ticks(lo: f64, hi: f64, n1: i32, n2: i32) -> (Vec<f64>, Vec<f64>) {
    let (mut bl, mut bh, mut nb, bw) = optimize(lo, hi, n1);
    let eps = 1e-5;
    if lo - bl > eps {
        bl += bw;
        nb -= 1;
    }
    if bh - hi > eps {
        bh -= bw;
        nb -= 1;
    }
    let _ = bh;
    let (_, _, nb2, bw2) = optimize(bl, bl + bw, n2);
    let step = bw / nb2.max(1) as f64;
    let majors: Vec<f64> = (0..=nb.max(0)).map(|i| bl + i as f64 * bw).filter(|v| *v <= hi + eps * bw).collect();
    let _ = bw2;
    let mut minors = Vec::new();
    let k0 = ((lo - bl) / step).ceil() as i64;
    let k1 = ((hi - bl) / step).floor() as i64;
    for k in k0..=k1 {
        minors.push(bl + k as f64 * step);
    }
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
        bins::sort(channels);
    }

    fn stack_path(&self, group: &str, fit: &str, ext: &str) -> PathBuf {
        // PlottingTools.h: pdfs/<SanitizeString(group)>/can_stack_shapes_<fit>_<group>.pdf
        let clean: String = group.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
        PathBuf::from(&clean).join(format!("can_stack_shapes_{fit}_{clean}.{ext}"))
    }

    fn add_processes(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut mine = Table { labels: HashMap::new(), colors: HashMap::new(), fallback: Vec::new() };
        Table::parse(&text, &mut mine).map_err(|e| format!("{}: {e}", path.display()))?;
        self.user_labels.extend(mine.labels.clone());
        Table::parse(&text, &mut self.table).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn significance(&self, set: &crate::significance::Set) -> Result<Canvas, String> {
        significance::draw(self, set)
    }

    fn significance_path(&self, set: &str, ext: &str) -> PathBuf {
        // PlotSignificances: pdfs/Significance.pdf; one per combination and run for cascades_yields' tables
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
        // PlotYields: pdfs/<group>_Cutflow2D_<mode>.pdf, spaces and slashes in the group made '_'
        PathBuf::from(format!("{}_Cutflow2D_{mode}.{ext}", group.replace([' ', '/'], "_")))
    }

    fn impacts(&self, impacts: &crate::impacts::Impacts, options: &ImpactsOptions) -> Result<Vec<Figure>, String> {
        impacts::draw(self, impacts, options)
    }

    fn limits(&self, limits: &crate::limits::Limits) -> Result<Vec<Figure>, String> {
        limits::draw(self, limits)
    }

    fn zscore(&self, histogram: &crate::zscore::Histogram) -> Result<Vec<Figure>, String> {
        zscore::draw(self, histogram)
    }

    fn stack(&self, fig: &StackFigure) -> Result<Canvas, String> {
        let s = &fig.stack;
        let n = s.channels.len();
        if n == 0 {
            return Err(format!("group {}: no channels", fig.group.name));
        }
        let data = s.data.as_ref().ok_or_else(|| {
            format!(
                "group {}: the input has no data for these channels; the KU stack layout is the one with data and a ratio pad",
                fig.group.name
            )
        })?;
        if s.backgrounds.is_empty() {
            return Err(format!("group {}: no background processes above 1e-7", fig.group.name));
        }

        // ---- the histograms, as Plot_Stack prepares them
        let mut bkg: Vec<Series> = s.backgrounds.clone();
        bkg.sort_by(|a, b| b.integral().partial_cmp(&a.integral()).unwrap_or(std::cmp::Ordering::Equal));
        let (mut hmin, mut hmax) = (f64::MAX, 0.0f64);
        for h in bkg.iter().chain(std::iter::once(data)) {
            for &v in &h.values {
                if v > 0.0 && v < hmin {
                    hmin = v;
                }
                hmax = hmax.max(v);
            }
        }
        if hmin > 1e98 || hmin <= 0.0 {
            hmin = 0.1;
        }
        for h in bkg.iter_mut() {
            for v in h.values.iter_mut() {
                if *v < hmin {
                    *v = hmin;
                }
            }
        }
        // stacked[k] = sum of processes k.. (bkgHists[k] after Plot_Stack's accumulation)
        let mut stacked: Vec<Vec<f64>> = vec![vec![0.0; n]; bkg.len()];
        for k in (0..bkg.len()).rev() {
            let below = if k + 1 < bkg.len() { stacked[k + 1].clone() } else { vec![0.0; n] };
            stacked[k] = bkg[k].values.iter().zip(&below).map(|(v, b)| v + b).collect();
        }
        let total = stacked[0].clone();
        let total_err: Vec<f64> = (0..n).map(|i| bkg.iter().map(|h| h.errors[i].powi(2)).sum::<f64>().sqrt()).collect();
        let ymin = (0.9 * hmin).max(0.5);
        let ymax = 1.8 * hmax;

        let top = PadBox { top: 0.0, bottom: 0.5 * H, text: Pad { height: 0.5 * H, ttf_height: (0.5 * H).round() } };
        let ratio_pad = PadBox {
            top: 0.5 * H,
            bottom: 0.95 * H,
            text: Pad { height: 0.45 * H, ttf_height: (0.45 * H).floor() },
        };
        let ft = top.frame(0.10, 0.01);
        let fr = ratio_pad.frame(0.01, 0.35);
        let bw = (ft.x1 - ft.x0) / n as f64;
        let xe = |i: usize| ft.x0 + i as f64 * bw;
        let (lmin, lmax) = (ymin.log10(), ymax.log10());
        let yt = |v: f64| -> f64 {
            if v <= 0.0 {
                return ft.bottom;
            }
            (ft.bottom - (v.log10() - lmin) / (lmax - lmin) * (ft.bottom - ft.top)).clamp(ft.top, ft.bottom)
        };
        let yt_raw = |v: f64| -> f64 {
            if v <= 0.0 {
                return f64::INFINITY;
            }
            ft.bottom - (v.log10() - lmin) / (lmax - lmin) * (ft.bottom - ft.top)
        };

        let mut c = Canvas::new(W, H, PT);
        // ROOT's PDF page is the canvas rounded up to whole points (567 x 319), the canvas in its lower-left corner
        c.set_page((W * PT).ceil(), (H * PT).ceil());
        let black = thin(Color::BLACK);

        // ---- top pad: frame, axis lines, grid at every log tick
        c.rect(ft.x0, ft.top, ft.x1 - ft.x0, ft.bottom - ft.top, Some(Color::WHITE), Some(&black));
        c.line(ft.x0, ft.bottom, ft.x1, ft.bottom, &black);
        c.line(ft.x0, ft.bottom, ft.x0, ft.top, &black);
        let mut log_ticks: Vec<(f64, bool)> = Vec::new();
        for d in (lmin.floor() as i32 - 1)..=(lmax.ceil() as i32) {
            for m in 1..=9 {
                let v = m as f64 * 10f64.powi(d);
                if v >= ymin * (1.0 - 1e-9) && v <= ymax * (1.0 + 1e-9) {
                    log_ticks.push((v, m == 1));
                }
            }
        }
        for &(v, _) in &log_ticks {
            let y = yt(v);
            c.line(ft.x1, y, ft.x0, y, &dotted());
        }

        let layer = |c: &mut Canvas, values: &[f64], fill: Option<Color>, stroke: &Stroke| {
            let mut top_line = Vec::with_capacity(2 * n);
            for (i, &v) in values.iter().enumerate() {
                top_line.push((xe(i), yt(v)));
                top_line.push((xe(i + 1), yt(v)));
            }
            if let Some(fill) = fill {
                let mut poly = vec![(ft.x0, ft.bottom)];
                poly.extend(&top_line);
                poly.push((ft.x1, ft.bottom));
                c.fill(&poly, fill);
            }
            c.polyline(&top_line, stroke);
        };
        // the axis histogram (the full stack, in the first process's colour) is drawn before the axes
        layer(&mut c, &stacked[0], Some(self.color(&bkg[0].name)), &black);

        // ---- top pad axes (painted with the axis histogram, so later layers cover them)
        let xtick = 0.03 * (ft.x1 - ft.x0) / W * top.height();
        c.line(ft.x0, ft.bottom, ft.x1, ft.bottom, &black);
        for i in 0..=n {
            c.line(xe(i), ft.bottom - xtick, xe(i), ft.bottom, &black);
        }
        c.line(ft.x0, ft.bottom, ft.x0, ft.top, &black);
        let ytick = 0.03 * (ft.bottom - ft.top) / top.height() * W;
        for &(v, major) in &log_ticks {
            let y = yt(v);
            let len = if major { ytick } else { 0.5 * ytick };
            c.line(ft.x0 + len, y, ft.x0, y, &black);
            if major {
                let d = v.log10().round() as i32;
                let label = match d {
                    0 => "1".to_string(),
                    1 => "10".to_string(),
                    _ => format!("10^{{{d}}}"),
                };
                Latex::new(&label, pix(TOP_LABEL_RIGHT), pix(y), 0.05, 42, 32).draw(&mut c, &top.text);
            }
        }
        Latex::new("N_{events}", pix(TOP_TITLE_X), pix(0.5 * (ft.top + ft.bottom)), 0.072, 42, 22)
            .angle(90.0)
            .draw(&mut c, &top.text);

        // ---- the stack, largest process on top
        for (k, h) in bkg.iter().enumerate() {
            layer(&mut c, &stacked[k], Some(self.color(&h.name)), &black);
        }
        layer(&mut c, &total, None, &Stroke::solid(Color::RED, 3.0 * LINE_UNIT));

        // ---- data
        for i in 0..n {
            let (v, e) = (data.values[i], data.errors[i]);
            if v <= 0.0 {
                continue;
            }
            point(&mut c, &ft, xe(i), xe(i + 1), yt_raw(v), yt_raw(v - e).min(ft.bottom + 1.0), yt_raw(v + e), 0.8 * 4.0);
        }
        // ---- background uncertainty band (drawn over the data, as in the framework)
        for i in 0..n {
            let (lo, hi) = (yt(total[i] - total_err[i]), yt(total[i] + total_err[i]));
            hatch(&mut c, &top, xe(i), hi, xe(i + 1), lo);
            let y = yt_raw(total[i]);
            if y >= ft.top && y <= ft.bottom {
                let xc = 0.5 * (xe(i) + xe(i + 1));
                c.line(xc - 1.0 / PT, y, xc, y, &black);
            }
        }

        // ---- legend (top-pad NDC), TLegend layout
        let nb = bkg.len() as f64;
        let (lx1, lx2, ly2) = (1.0 - 0.22 + 0.01 + 0.1, 0.98 + 0.02, 1.0 - 0.07 - 0.005);
        let ly1 = 1.0 - (nb + 2.0) * (1.0 - 0.49) / 9.0 - 0.12;
        let rows = nb + 3.0;
        c.rect(lx1 * W, top.y(ly2), (lx2 - lx1) * W, top.y(ly1) - top.y(ly2), Some(Color::WHITE), None);
        let margin = 0.25 * (lx2 - lx1);
        let boxw = margin * 0.35 * W;
        let yspace = (ly2 - ly1) / rows;
        let xsym = (lx1 + margin / 2.0) * W;
        let mut entries: Vec<(String, &str, Option<Color>)> = vec![("SM total".into(), "L", None)];
        for h in &bkg {
            entries.push((self.label(&h.name), "F", Some(self.color(&h.name))));
        }
        entries.push(("Data".into(), "EP", None));
        entries.push(("Bkg unc.".into(), "H", None));
        for (i, (label, kind, color)) in entries.iter().enumerate() {
            let ytext = ly2 - (i as f64 + 0.5) * yspace;
            let ysym = top.y(ytext);
            let dy = 0.35 * yspace * top.height();
            match *kind {
                "L" => c.line(xsym - boxw, ysym, xsym + boxw, ysym, &Stroke::solid(Color::RED, 3.0 * LINE_UNIT)),
                "F" => {
                    c.fill(
                        &[(xsym - boxw, ysym + dy), (xsym + boxw, ysym + dy), (xsym + boxw, ysym - dy), (xsym - boxw, ysym - dy)],
                        color.unwrap_or(Color::BLACK),
                    );
                    c.line(xsym - boxw, ysym - dy, xsym + boxw, ysym - dy, &black);
                    c.line(xsym - boxw, ysym + dy, xsym + boxw, ysym + dy, &black);
                    c.line(xsym + boxw, ysym + dy, xsym + boxw, ysym - dy, &black);
                    c.line(xsym - boxw, ysym + dy, xsym - boxw, ysym - dy, &black);
                }
                "EP" => {
                    let bar = 0.30 * yspace * top.height();
                    c.line(xsym, ysym - GAP, xsym, ysym - bar, &black);
                    c.line(xsym, ysym + GAP, xsym, ysym + bar, &black);
                    c.circle(xsym, ysym, 0.8 * 4.0, Color::BLACK);
                }
                _ => hatch(&mut c, &top, xsym - boxw, ysym - dy, xsym + boxw, ysym + dy),
            }
            if !label.is_empty() {
                let y = top.y(ytext - 0.9 * yspace / 4.0);
                Latex::new(label, pix((lx1 + margin) * W), pix(y), 0.05, 132, 11).draw(&mut c, &top.text);
            }
        }

        // ---- header
        let order: Vec<String> = s.channels.clone();
        let neighbours = bins::risr_neighbours(fig.all_groups);
        let tiers = bins::tiers(&order, fig.group, &neighbours);
        let title = bins::title(fig.group, fig.all_groups, &tiers, &order);
        Latex::new("#bf{CMS} Preliminary", pix(LEFT * W), pix(top.y(0.94)), 0.06, 42, 11).draw(&mut c, &top.text);
        Latex::new(&title, pix((1.0 - RIGHT) * W), pix(top.y(0.94)), 0.06, 42, 31).draw(&mut c, &top.text);

        // ---- ratio pad
        let mut ratio = vec![0.0; n];
        let mut ratio_err = vec![0.0; n];
        for i in 0..n {
            let (d, ed, b, eb) = (data.values[i], data.errors[i], total[i], total_err[i]);
            if b != 0.0 {
                ratio[i] = d / b;
                ratio_err[i] = ((ed * ed * b * b + eb * eb * d * d) / (b * b * b * b)).sqrt();
            }
        }
        let (mut rmin, mut rmax) = (1e9f64, -1e9f64);
        for i in 0..n {
            if ratio[i] == 0.0 && ratio_err[i] == 0.0 {
                continue;
            }
            rmin = rmin.min(ratio[i] - ratio_err[i]);
            rmax = rmax.max(ratio[i] + ratio_err[i]);
        }
        let pad = 0.05 * (rmax - rmin);
        if rmin - pad <= 0.0 {
            rmin = 0.01;
        } else {
            rmin -= pad;
        }
        rmax += pad;
        rmin = rmin.min(0.6);
        rmax = rmax.max(1.4);
        let yr_raw = |v: f64| fr.bottom - (v - rmin) / (rmax - rmin) * (fr.bottom - fr.top);
        let yr = |v: f64| yr_raw(v).clamp(fr.top, fr.bottom);
        let (majors, minors) = linear_ticks(rmin, rmax, 5, 5);

        c.rect(fr.x0, fr.top, fr.x1 - fr.x0, fr.bottom - fr.top, Some(Color::WHITE), Some(&black));
        c.line(fr.x0, fr.bottom, fr.x1, fr.bottom, &black);
        c.line(fr.x0, fr.bottom, fr.x0, fr.top, &black);
        for &v in &majors {
            let y = yr(v);
            c.line(fr.x1, y, fr.x0, y, &dotted());
        }
        for i in 0..n {
            if ratio[i] == 0.0 {
                continue;
            }
            point(&mut c, &fr, xe(i), xe(i + 1), yr_raw(ratio[i]), yr_raw(ratio[i] - ratio_err[i]), yr_raw(ratio[i] + ratio_err[i]), 0.85 * 4.0);
        }
        for i in 0..n {
            if total[i] <= 0.0 {
                continue;
            }
            let e = total_err[i] / total[i];
            hatch(&mut c, &ratio_pad, xe(i), yr(1.0 + e), xe(i + 1), yr(1.0 - e));
            let y = yr_raw(1.0);
            if y >= fr.top && y <= fr.bottom {
                let xc = 0.5 * (xe(i) + xe(i + 1));
                c.line(xc - 1.0 / PT, y, xc, y, &black);
            }
        }

        // x axis: tick labels from the channel names, ticks at the bin edges
        c.line(fr.x0, fr.bottom, fr.x1, fr.bottom, &black);
        let labels: Vec<String> = order.iter().map(|b| bins::short_label(b)).collect();
        let all_same = labels.iter().all(|l| *l == labels[0]);
        let bin_ndc = (1.0 - RIGHT - LEFT) / n as f64;
        let vertical = n > 30;
        let label_size = 0.090f64.min(0.085f64.max(bin_ndc * 4.0));
        if !all_same {
            for (i, l) in labels.iter().enumerate() {
                let x = 0.5 * (xe(i) + xe(i + 1));
                let y = fr.bottom + 0.005 * ratio_pad.height() + TICK_LABEL_DY;
                let t = Latex::new(l, pix(x), pix(y), label_size * 2.0 / 3.0, 42, if vertical { 32 } else { 23 });
                if vertical { t.angle(90.0) } else { t }.draw(&mut c, &ratio_pad.text);
            }
        }
        let rxtick = 0.03 * (fr.x1 - fr.x0) / W * ratio_pad.height();
        for i in 0..=n {
            c.line(xe(i), fr.bottom - rxtick, xe(i), fr.bottom, &black);
        }
        // y axis
        c.line(fr.x0, fr.bottom, fr.x0, fr.top, &black);
        let rytick = 0.03 * (fr.bottom - fr.top) / ratio_pad.height() * W;
        for &v in &minors {
            let major = majors.iter().any(|m| (m - v).abs() < 1e-9 * (1.0 + v.abs()));
            let len = if major { rytick } else { 0.5 * rytick };
            c.line(fr.x0 + len, yr(v), fr.x0, yr(v), &black);
        }
        // more than 5 digits: ROOT divides the labels by 10^(3k) and writes "x10^{3k}" above the axis, where the
        // pad edge cuts it off
        let biggest = majors.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let exponent = if biggest >= 1e5 { 3 * (biggest.log10() / 3.0).floor() as i32 } else { 0 };
        for &v in &majors {
            let label = number(v / 10f64.powi(exponent));
            Latex::new(&label, pix(RATIO_LABEL_RIGHT), pix(yr(v)), 0.055, 42, 32).draw(&mut c, &ratio_pad.text);
        }
        if exponent != 0 {
            c.begin_clip(0.0, ratio_pad.top, W, ratio_pad.height());
            let times = format!("#times10^{{{exponent}}}");
            Latex::new(&times, pix(EXPONENT_X), pix(ratio_pad.top + 1.0), 0.055, 42, 11).draw(&mut c, &ratio_pad.text);
            c.end_clip();
        }
        Latex::new("#frac{data}{bkg model}", pix(RATIO_TITLE_X), pix(0.5 * (fr.top + fr.bottom)), 0.07, 42, 22)
            .angle(90.0)
            .draw(&mut c, &ratio_pad.text);

        // ---- bracketed tiers under the ratio pad (DrawBinAxisBrackets, ratio-pad NDC)
        let n_tiers = tiers.tiers.len();
        if n_tiers > 0 {
            let pad_bot = 0.35;
            let clearance = if all_same {
                0.005
            } else if vertical {
                let max_chars = labels.iter().map(|l| l.len()).max().unwrap_or(1).max(1) as f64;
                (0.005 + label_size * max_chars * 0.55 + 0.01).min(0.5 * pad_bot)
            } else {
                (0.005 + label_size * 1.01 + 0.001).min(0.5 * pad_bot)
            };
            let zone_top = pad_bot - clearance;
            let mut tier_h = 0.95 * zone_top / n_tiers as f64;
            if zone_top - n_tiers as f64 * tier_h < 0.0 {
                tier_h = zone_top / n_tiers as f64;
            }
            let gray = thin(GRAY2);
            for (t, spans) in tiers.tiers.iter().enumerate() {
                let y_top = zone_top - t as f64 * tier_h;
                let y_bot = y_top - tier_h;
                let y_line = y_top - 0.12 * tier_h;
                let y_tick = y_line + 0.30 * tier_h;
                let suppress = all_same && t == 0;
                for sp in spans {
                    let xl = LEFT + (sp.first as f64 - 1.0) * bin_ndc + 0.004;
                    let xr = LEFT + sp.last as f64 * bin_ndc - 0.004;
                    let xm = 0.5 * (xl + xr);
                    if !suppress {
                        let (yl, yk) = (ratio_pad.y(y_line), ratio_pad.y(y_tick));
                        c.line(xl * W, yl, xr * W, yl, &gray);
                        c.line(xl * W, yl, xl * W, yk, &gray);
                        c.line(xr * W, yl, xr * W, yk, &gray);
                    }
                    let pad_scale = if sp.label.contains('^') || sp.label.contains('_') { 0.13 } else { 0.08 };
                    let label_pad = pad_scale * tier_h;
                    let size = if suppress {
                        0.1f64.min(0.03f64.max(bin_ndc * 0.8))
                    } else {
                        let mut s = 0.02f64.max(0.1f64.min((xr - xl) * 0.65));
                        s += 0.004 * t as f64;
                        s = s.max(0.1f64.min(0.04f64.max(bin_ndc * 0.8)));
                        s = s.min(0.02f64.max(y_line - y_bot - 2.0 * label_pad));
                        s.min(0.1)
                    };
                    let y_text = if suppress { 0.5 * (y_top + y_bot) } else { 0.5 * (y_line + y_bot) - 0.001 };
                    Latex::new(&sp.label, pix(xm * W), pix(ratio_pad.y(y_text)), size, 42, 22).draw(&mut c, &ratio_pad.text);
                    if !sp.side.is_empty() {
                        Latex::new(&sp.side, pix((LEFT - 0.01) * W), pix(ratio_pad.y(y_text)), size, 42, 32)
                            .draw(&mut c, &ratio_pad.text);
                    }
                }
            }
        }
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_axis_like_root() {
        // the reference 0J High-PTISR Mid-RISR fit_b ratio pad: range 0.4671..1.6641 gives 0.5, 1, 1.5
        let (maj, min) = linear_ticks(0.4671, 1.6641, 5, 5);
        assert_eq!(maj.iter().map(|v| number(*v)).collect::<Vec<_>>(), ["0.5", "1", "1.5"]);
        assert!(min.len() == 12, "{min:?}");
        let (maj, _) = linear_ticks(0.55, 1.48, 5, 5);
        assert_eq!(maj.iter().map(|v| number(*v)).collect::<Vec<_>>(), ["0.6", "0.8", "1", "1.2", "1.4"]);
    }

    #[test]
    fn hatch_lines_where_root_puts_them() {
        // Run2_3L_Silver fit_b, ROOT's PDF (points, y up): in the ratio pad (rows 336..638.4, 303 whole pixels)
        // the band of the bin 345.827..371.339 has a hatch line from (371.339, 84.0656) to (357.914, 70.6681).
        let ratio = PadBox { top: 0.5 * H, bottom: 0.95 * H, text: Pad { height: 0.45 * H, ttf_height: 302.0 } };
        let px = |x: f64, y: f64| (x / PT, (H * PT - y) / PT);
        let (lo, hi) = (px(345.827, 70.6681), px(371.339, 120.0));
        let mut c = Canvas::new(W, H, PT);
        hatch(&mut c, &ratio, lo.0, hi.1, hi.0, lo.1);
        let near = |a: f64, b: f64| (a - b).abs() * PT < 2e-3;
        let (p, q) = (px(371.339, 84.0656), px(357.914, 70.6681));
        let found = c.svg().lines().any(|l| {
            let v: Vec<f64> = l.split('"').skip(1).step_by(2).take(4).filter_map(|t| t.parse().ok()).collect();
            v.len() == 4 && near(v[0], p.0) && near(v[1], p.1) && near(v[2], q.0) && near(v[3], q.1)
        });
        assert!(found, "{}", c.svg());
    }
}
