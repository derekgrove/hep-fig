// Derived from ROOT 6.30 graf2d/graf/src/TGaxis.cxx and hist/hist/src/THLimitsFinder.cxx (LGPL-2.1-or-later);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! ROOT's axis painting (`TGaxis::PaintAxis`, ROOT 6.30) for the axes the figures use: numeric linear and
//! logarithmic axes (`THLimitsFinder::Optimize` divisions, ROOT's label formats), and the tick and grid layout of
//! alphanumeric (bin-label) axes.
//!
//! Positions are canvas pixels (y down). ROOT measures an axis in pad NDC, so lengths that ROOT takes from the
//! axis length but applies across it (tick lengths) are converted with the canvas width and height.

use super::canvas::{Canvas, Stroke};
use super::latex::{Latex, Pad};

/// `THLimitsFinder::Optimize` (decimal case): a round bin width and the bins covering [a1, a2].
/// Returns (low, high, nbins, width).
pub fn optimize(a1: f64, a2: f64, nold: i32) -> (f64, f64, i32, f64) {
    let (al, mut ah) = (a1.min(a2), a1.max(a2));
    if al == ah {
        ah = al + 1.0;
    }
    let mut ntemp = nold.max(2);
    loop {
        let awidth = (ah - al) / ntemp as f64;
        if awidth <= 0.0 || !awidth.is_finite() {
            return (al, ah, nold, ah - al);
        }
        let mut jlog = awidth.log10() as i32;
        if awidth <= 1.0 {
            jlog -= 1;
        }
        let sigfig = awidth * 10f64.powi(-jlog) - 1e-10;
        let siground = if sigfig <= 1.0 {
            1.0
        } else if sigfig <= 2.0 {
            2.0
        } else if sigfig <= 5.0 {
            5.0
        } else {
            jlog += 1;
            1.0
        };
        let bw = siground * 10f64.powi(jlog);
        let alb = al / bw;
        let mut lwid = alb as i64;
        if alb < 0.0 {
            lwid -= 1;
        }
        let mut low = bw * lwid as f64;
        let ahb = ah / bw + 1.00001;
        let mut kwid = ahb as i64;
        if ahb < 0.0 {
            kwid -= 1;
        }
        let mut high = bw * kwid as f64;
        let mut nbins = (kwid - lwid) as i32;
        if nold > 5 && 2 * nbins == nold {
            ntemp += 1;
            continue;
        }
        let (ol, oh, on) = (low, high, nbins);
        let atest = bw * 0.0001;
        if al - low >= atest {
            low += bw;
            nbins -= 1;
        }
        if high - ah >= atest {
            high -= bw;
            nbins -= 1;
        }
        if low >= high {
            return (ol, oh, on, bw);
        }
        return (low, high, nbins, bw);
    }
}

/// A tick: its position along the axis (0 at `wmin`, 1 at `wmax`) and its rank (0 major, 1 and 2 shorter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    pub at: f64,
    pub rank: u8,
}

/// A label: position along the axis (0..1) and text (TLatex syntax).
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub at: f64,
    pub text: String,
}

/// What an axis shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Divisions {
    pub ticks: Vec<Tick>,
    pub labels: Vec<Label>,
    /// `x10^{n}` written at the end of the axis (ROOT's exponent for very small or large labels), 0 if none.
    pub exponent: i32,
    /// The first and last labelled values (TGaxis's optimised `binLow`, `binHigh`).
    pub low: f64,
    pub high: f64,
}

/// ROOT's default `TGaxis::fgMaxDigits`.
const MAX_DIGITS: i32 = 5;
const EPSILON: f64 = 1e-5;

/// A linear axis over [wmin, wmax] with ROOT divisions `ndiv` (e.g. 510), optimised like TGaxis does.
pub fn linear(wmin: f64, wmax: f64, ndiv: i32) -> Divisions {
    let ndiv = ndiv.abs();
    let mut n1a = ndiv % 100;
    let n2a = (ndiv % 10000 - n1a) / 100;
    let n3a = (ndiv % 1_000_000 - n2a * 100 - n1a) / 10000;
    if wmin == wmax || n1a <= 1 {
        return Divisions::default();
    }
    let (mut bin_low, mut bin_high, mut nbins, bw) = optimize(wmin, wmax, n1a);
    if wmin - bin_low > EPSILON {
        bin_low += bw;
        nbins -= 1;
    }
    if bin_high - wmax > EPSILON {
        bin_high -= bw;
        nbins -= 1;
    }
    let pos = |w: f64| (w - wmin) / (wmax - wmin);
    let (p_low, p_high) = (pos(bin_low), pos(bin_high));
    let mut nb2 = n2a;
    let mut bw2 = 0.0;
    if n2a > 1 && bw > 0.0 {
        let o = optimize(bin_low, bin_low + bw, n2a);
        nb2 = o.2;
        bw2 = o.3;
    }
    let mut nb3 = n3a;
    if n3a > 1 && bw2 > 0.0 {
        nb3 = optimize(bin_low, bin_low + bw2, n3a).2;
    }
    n1a = nbins;
    let nn3 = nb3.max(1);
    let nn2 = nb2.max(1) * nn3;
    let nticks = n1a.max(1) * nn2 + 1;
    let rank = |k: i32| -> u8 {
        if k % nn2 == 0 {
            0
        } else if k % nn3 == 0 {
            1
        } else {
            2
        }
    };
    let mut ticks = Vec::new();
    let length_n = p_high - p_low;
    if nticks > 1 {
        let dx = length_n / (nticks - 1) as f64;
        for k in 0..nticks {
            ticks.push(Tick { at: p_low + k as f64 * dx, rank: rank(k) });
        }
        // ticks below the first and above the last label (TGaxis draws the first of each again)
        if p_low > 0.0 && dx > 0.0 {
            let n0 = ((p_low / dx) as i32).min(1000);
            for k in 0..=n0 {
                ticks.push(Tick { at: p_low - k as f64 * dx, rank: rank(k) });
            }
        }
        if 1.0 - p_high > 0.0 && dx > 0.0 {
            let n1 = (((1.0 - p_high) / dx) as i32).min(1000);
            for k in 0..=n1 {
                ticks.push(Tick { at: p_high + k as f64 * dx, rank: rank(k) });
            }
        }
    }
    let (texts, exponent) = linear_labels(bin_low, bin_high, n1a);
    let labels = texts
        .into_iter()
        .enumerate()
        .map(|(k, text)| Label { at: p_low + k as f64 * length_n / n1a.max(1) as f64, text })
        .collect();
    Divisions { ticks, labels, exponent, low: bin_low, high: bin_high }
}

/// The ticks of an axis with one label per bin (`nbins` bins): TGaxis takes the number of bins as its divisions
/// (`ndiv`), so up to 99 bins every bin edge gets a major tick; beyond that the digits of `ndiv` are read as
/// primary/secondary divisions, as ROOT does (e.g. 144 bins: 44 divisions over the axis).
pub fn label_ticks(nbins: usize) -> Vec<Tick> {
    let ndiv = nbins as i32;
    let n1a = ndiv % 100;
    let n2a = (ndiv % 10000 - n1a) / 100;
    let n3a = (ndiv % 1_000_000 - n2a * 100 - n1a) / 10000;
    let nn3 = n3a.max(1);
    let nn2 = n2a.max(1) * nn3;
    let nticks = n1a.max(1) * nn2 + 1;
    (0..nticks)
        .map(|k| Tick { at: k as f64 / (nticks - 1) as f64, rank: if k % nn2 == 0 { 0 } else if k % nn3 == 0 { 1 } else { 2 } })
        .collect()
}

/// The label texts of an optimised linear axis from `wmin` to `wmax` in `n1a` steps, as TGaxis prints them
/// (its `%<w>.<d>f` format, trailing zeros removed, `-` as `#minus`), and the exponent ROOT factors out.
fn linear_labels(wmin: f64, wmax: f64, n1a: i32) -> (Vec<String>, i32) {
    if n1a <= 0 || wmin == wmax {
        return (vec![], 0);
    }
    let mut wlabel = wmin;
    let mut dwlabel = (wmax - wmin) / n1a as f64;
    let mut ww = wmin.abs().max(wmax.abs());
    let mut nexe = 0i32;
    let (mut if1, mut if2);
    // TGaxis: xmicros = 10^-maxDigits (maxDigits is gStyle's 5 unless ndiv carries one)
    let xmicros = 10f64.powi(-MAX_DIGITS);
    let mut done = false;
    if1 = 0;
    if2 = 0;
    if ((wmax - wmin) / n1a as f64).abs() < xmicros {
        let af = ww.log10() + EPSILON;
        if af < 0.0 {
            nexe = af as i32;
            let mut iexe = nexe.abs();
            if iexe % 3 == 1 {
                iexe += 2;
            } else if iexe % 3 == 2 {
                iexe += 1;
            }
            nexe = if nexe < 0 { -iexe } else { iexe };
            wlabel *= 10f64.powi(iexe);
            dwlabel *= 10f64.powi(iexe);
            if1 = MAX_DIGITS;
            if2 = MAX_DIGITS - 2;
            done = true;
        }
    }
    if !done {
        let mut af = if ww >= 1.0 { ww.log10() } else { (ww * 0.0001).log10() };
        af += EPSILON;
        let nf = af as i32 + 1;
        if nf > MAX_DIGITS {
            loop {
                nexe += 1;
                ww /= 10.0;
                wlabel /= 10.0;
                dwlabel /= 10.0;
                if nexe % 3 == 0 && ww <= 10f64.powi(MAX_DIGITS - 1) {
                    break;
                }
            }
        }
        if nf < -MAX_DIGITS {
            let rne = 1.0 / 10f64.powi(MAX_DIGITS - 2);
            loop {
                nexe -= 1;
                ww *= 10.0;
                wlabel *= 10.0;
                dwlabel *= 10.0;
                if nexe % 3 == 0 && ww >= rne {
                    break;
                }
            }
        }
        let mut na = 0;
        for i in (1..MAX_DIGITS).rev() {
            if ww.abs() < 10f64.powi(i) {
                na = MAX_DIGITS - i;
            }
        }
        let mut ndyn = n1a;
        while ndyn != 0 {
            let wdyn = ((wmax - wmin) / ndyn as f64).abs();
            if wdyn <= 0.999 && na < MAX_DIGITS - 2 {
                na += 1;
                ndyn /= 10;
            } else {
                break;
            }
        }
        if2 = na;
        if1 = (nf + na).max(MAX_DIGITS) + 1;
    }
    if wmin.min(wmax) < 0.0 {
        if1 += 1;
    }
    if1 = if1.min(32);
    while dwlabel < 10f64.powi(-if2) {
        if1 += 1;
        if2 += 1;
    }
    let (if1, if2) = (if1.clamp(0, 14) as usize, if2.min(14) as usize);
    let _ = if1;
    let decimals = if if2 > 0 { if2 } else { 1 };
    let mut out = Vec::new();
    for _ in 0..=n1a {
        let mut s = format!("{wlabel:.decimals$}");
        wlabel += dwlabel;
        if s.starts_with('.') {
            s.insert(0, '0');
        }
        if s.starts_with("-.") {
            s.insert(1, '0');
        }
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        if s == "-0" {
            s = "0".into();
        }
        out.push(s.replace('-', "#minus"));
    }
    (out, nexe)
}

/// A logarithmic axis over [wmin, wmax] (both > 0), primary divisions `n1a`: decade ticks and labels ("1",
/// "10", "10^{n}"), and ticks at 2..9 within each decade, as TGaxis draws them (no intermediate labels).
/// `length` is the axis length in pad NDC, which TGaxis computes the tick positions in (its rounding decides
/// whether a tick on the very end is drawn).
pub fn log(wmin: f64, wmax: f64, n1a: i32, length: f64) -> Divisions {
    if wmin <= 0.0 || wmax <= 0.0 || wmin == wmax {
        return Divisions::default();
    }
    let mut xmnlog = wmin.log10();
    xmnlog += if xmnlog > 0.0 { 1e-6 } else { -1e-6 };
    let h2sav = wmax.log10();
    let h2 = h2sav + if h2sav > 0.0 { 1e-6 } else { -1e-6 };
    let ih1 = xmnlog as i32;
    let ih2 = 1 + h2 as i32;
    let nbinin = ih2 - ih1 + 1;
    let x11 = if length > 0.0 { length } else { 1.0 };
    let axmul = x11 / (h2sav - xmnlog);
    let mut decade = ih1 - 2;
    let mut labelnumber = ih1;
    if xmnlog > 0.0 && xmnlog - ih1 as f64 > 0.0 {
        labelnumber += 1;
    }
    let mut d = Divisions::default();
    let n1a = n1a.max(1);
    let kmod = if nbinin / n1a == 0 { 1_000_000 } else { nbinin / n1a };
    'decades: for j in 1..=nbinin {
        decade += 1;
        let xone = axmul * (decade as f64 - xmnlog);
        if xone >= 0.0 {
            if xone - x11 > EPSILON {
                break;
            }
            d.ticks.push(Tick { at: xone / x11, rank: 0 });
            if nbinin <= n1a || j == 1 || j == nbinin || j % kmod == 0 {
                let text = match labelnumber {
                    0 => "1".to_string(),
                    1 => "10".to_string(),
                    n => format!("10^{{{n}}}"),
                };
                d.labels.push(Label { at: xone / x11, text: text.replace('-', "#minus") });
            }
            labelnumber += 1;
        }
        for k in 2..10 {
            let x = axmul * ((k as f64).log10() + decade as f64 - xmnlog);
            if x < 0.0 {
                continue;
            }
            if x > x11 {
                break 'decades;
            }
            if nbinin <= n1a * 2 || k == 5 {
                d.ticks.push(Tick { at: x / x11, rank: 1 });
            }
        }
    }
    d
}

/// Where a vertical axis's labels go and which way its ticks point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    /// A frame's left axis: ticks into the frame (right), labels on the left, right-aligned.
    Left,
    /// A palette axis (TGaxis options `+L`): ticks to the left, labels on the right, left-aligned.
    Right,
}

/// A vertical numeric axis, drawn as TGaxis draws it.
pub struct VerticalAxis<'a> {
    /// x of the axis line and its bottom and top, canvas pixels.
    pub x: f64,
    pub bottom: f64,
    pub top: f64,
    /// Canvas size in pixels (for ROOT's NDC lengths).
    pub canvas: (f64, f64),
    pub side: Side,
    pub divisions: &'a Divisions,
    pub log: bool,
    /// Tick length as a fraction of the axis length (ROOT's 0.03).
    pub tick_size: f64,
    pub label_size: f64,
    pub label_offset: f64,
    pub font: u16,
    /// Grid lines from the axis to this x (dotted), if any.
    pub grid_to: Option<f64>,
}

impl VerticalAxis<'_> {
    fn y(&self, at: f64) -> f64 {
        self.bottom - at * (self.bottom - self.top)
    }

    /// The axis line, ticks (with grid lines after each major tick, as ROOT interleaves them) and labels.
    pub fn draw(&self, c: &mut Canvas, pad: &Pad, line: &Stroke, grid: &Stroke) {
        let (w, h) = self.canvas;
        c.line(self.x, self.bottom, self.x, self.top, line);
        let length = (self.bottom - self.top) / h;
        let dir = if self.side == Side::Left { 1.0 } else { -1.0 };
        let tick = |rank: u8| self.tick_size * length * w * 0.5f64.powi(rank as i32);
        let label = |c: &mut Canvas, l: &Label| {
            let ch = self.label_size;
            let (x, align) = match (self.side, self.log) {
                (Side::Left, false) => (self.x - self.label_offset * w, 32),
                (Side::Left, true) => (self.x - (self.label_offset + 0.08 * ch) * w, 32),
                (Side::Right, false) => (self.x + self.label_offset * w, 12),
                (Side::Right, true) => (self.x + (self.label_offset + 0.17 * ch) * w, 12),
            };
            Latex::new(&l.text, pixel(x), pixel(self.y(l.at)), self.label_size, self.font, align).draw(c, pad);
        };
        let mut labels = self.divisions.labels.iter();
        for t in &self.divisions.ticks {
            let y = self.y(t.at);
            c.line(self.x + dir * tick(t.rank), y, self.x, y, line);
            if t.rank == 0 {
                if let Some(to) = self.grid_to {
                    c.line(to, y, self.x, y, grid);
                }
                // TGaxis writes a log axis's decade label right after its tick
                if self.log {
                    if let Some(l) = labels.clone().next().filter(|l| (l.at - t.at).abs() < 1e-9) {
                        label(c, l);
                        labels.next();
                    }
                }
            }
        }
        if !self.log {
            for l in &self.divisions.labels {
                label(c, l);
            }
        }
    }
}

/// A horizontal numeric axis, drawn as TGaxis draws an x axis: ticks up into the frame and labels below, or ticks
/// down and no labels (the top axis a pad's `SetTickx` adds).
pub struct HorizontalAxis<'a> {
    /// y of the axis line and its left and right ends, canvas pixels.
    pub y: f64,
    pub left: f64,
    pub right: f64,
    /// The pad's width and height in pixels (ROOT measures tick lengths, label offsets and sizes in pad NDC).
    pub pad_w: f64,
    pub pad_h: f64,
    pub divisions: &'a Divisions,
    /// Tick length as a fraction of the axis length.
    pub tick_size: f64,
    /// Ticks pointing down (TGaxis option `-`): the top axis.
    pub down: bool,
    /// Whether labels are drawn (not on the top axis), their size, offset and font.
    pub labels: bool,
    pub label_size: f64,
    pub label_offset: f64,
    pub font: u16,
    /// Grid lines from the axis to this y (dotted), drawn after each major tick.
    pub grid_to: Option<f64>,
}

impl HorizontalAxis<'_> {
    fn x(&self, at: f64) -> f64 {
        self.left + at * (self.right - self.left)
    }

    /// The axis line, ticks (with grid lines after each major tick) and labels.
    pub fn draw(&self, c: &mut Canvas, pad: &Pad, line: &Stroke, grid: &Stroke) {
        c.line(self.left, self.y, self.right, self.y, line);
        // TGaxis: tick length = tick size x axis length (pad NDC x), applied along pad NDC y
        let length = (self.right - self.left) / self.pad_w;
        let dir = if self.down { 1.0 } else { -1.0 };
        let tick = |rank: u8| self.tick_size * length * self.pad_h * 0.5f64.powi(rank as i32);
        for t in &self.divisions.ticks {
            let x = self.x(t.at);
            c.line(x, self.y + dir * tick(t.rank), x, self.y, line);
            if t.rank == 0 {
                if let Some(to) = self.grid_to {
                    c.line(x, to, x, self.y, grid);
                }
            }
        }
        if self.labels {
            // TGaxis: labels `offset` below the axis, then 0.8 of the label size lower, aligned 21 (centred, bottom)
            let y = self.y + (self.label_offset + 0.80 * self.label_size) * self.pad_h;
            for l in &self.divisions.labels {
                Latex::new(&l.text, pixel(self.x(l.at)), pixel(y), self.label_size, self.font, 21).draw(c, pad);
            }
        }
    }
}

/// The whole pixel ROOT anchors a text at: `TPad::XtoAbsPixel` truncates after adding 5e-5.
pub fn pixel(v: f64) -> f64 {
    (v + 0.00005).trunc()
}

/// The text of a number as C's `printf("%.<prec>g")` writes it.
pub fn format_g(v: f64, prec: usize) -> String {
    let p = prec.max(1);
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    if !v.is_finite() {
        return if v.is_nan() { "nan".into() } else if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    // the exponent after rounding to p significant digits
    let e = format!("{:.*e}", p - 1, v);
    let (mantissa, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let x: i32 = exp.parse().unwrap_or(0);
    let strip = |s: String| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    if x < -4 || x >= p as i32 {
        let m = strip(mantissa.to_string());
        format!("{m}e{}{:02}", if x < 0 { '-' } else { '+' }, x.abs())
    } else {
        let decimals = (p as i32 - 1 - x).max(0) as usize;
        strip(format!("{v:.decimals$}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(d: &Divisions) -> Vec<&str> {
        d.labels.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn linear_like_root() {
        // PlotSignificances' y axis: 0..5, 510 divisions
        let d = linear(0.0, 5.0, 510);
        assert_eq!(texts(&d), ["0", "0.5", "1", "1.5", "2", "2.5", "3", "3.5", "4", "4.5", "5"]);
        assert_eq!(d.ticks.iter().filter(|t| t.rank == 0).count(), 11);
        assert_eq!(d.ticks.len(), 51);
        // a Zbi palette: 0.0085..0.1321, 10 divisions: labels 0.02..0.12, a tick at each (the first and last twice,
        // as TGaxis draws them, no room for more beyond)
        let d = linear(0.00846, 0.1321, 10);
        assert_eq!(texts(&d), ["0.02", "0.04", "0.06", "0.08", "0.1", "0.12"]);
        assert_eq!(d.ticks.len(), 8);
        assert!(d.ticks.iter().all(|t| t.rank == 0));
        // negative values use ROOT's minus sign
        let d = linear(-0.5, 1.0, 510);
        assert_eq!(texts(&d)[0], "#minus0.4");
    }

    #[test]
    fn label_axis_ticks() {
        assert_eq!(label_ticks(24).len(), 25);
        assert!(label_ticks(24).iter().all(|t| t.rank == 0));
        assert_eq!(label_ticks(144).len(), 45);
    }

    #[test]
    fn log_like_root() {
        // a yield palette 0.206..205.9: decades 1, 10, 10^2 labelled, 2..9 ticks, the first 0.3
        let d = log(0.206, 205.9, 10, 0.77);
        assert_eq!(texts(&d), ["1", "10", "10^{2}"]);
        assert_eq!(d.ticks.len(), 3 + 7 + 8 + 8 + 1);
        let d = log(0.0206, 2.0, 10, 0.77);
        assert_eq!(texts(&d), ["10^{#minus1}", "1"]);
    }

    #[test]
    fn printf_g() {
        assert_eq!(format_g(0.0139969, 2), "0.014");
        assert_eq!(format_g(110.4, 3), "110");
        assert_eq!(format_g(1.0, 3), "1");
        assert_eq!(format_g(4.9e-5, 2), "4.9e-05");
        assert_eq!(format_g(0.00004949, 2), "4.9e-05");
        assert_eq!(format_g(-0.13, 2), "-0.13");
        assert_eq!(format_g(1234.0, 3), "1.23e+03");
        assert_eq!(format_g(0.0, 2), "0");
        assert_eq!(format_g(0.0999, 2), "0.1");
        assert_eq!(format_g(99.96, 3), "100");
        assert_eq!(format_g(999.6, 3), "1e+03");
    }
}
