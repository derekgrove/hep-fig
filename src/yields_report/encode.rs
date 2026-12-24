//! Packs the signal yields and the histograms of a page into small byte streams. `assets/data.js`
//! unpacks them again; docs/yields_report.md, "Page format", lists every stream by name.
//!
//! Three ideas keep the streams small:
//! - **Steps.** A yield is stored as a whole number of steps in ln(yield). That is right to 0.05%,
//!   whatever the size of the yield.
//! - **Guess first.** The page can guess most numbers: a yield from its events, an error from yield
//!   and events, a run from the run before it. Only the miss is stored, and small numbers compress
//!   well.
//! - **Sort by kind.** Bytes that mean the same stand next to each other, not cell by cell.
//!
//! Words: a *cell* is one (bin, signal, era) and a *pair* one (signal, bin), numbered in this
//! order. A *slot* is one place of a histogram, underflow and overflow included, counted through
//! all variables.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::contract::{Hists, Run};

/// A yield is stored in steps of 1/1024 in ln(yield), an error in steps of 1/512.
const YIELD_STEPS: f64 = 1024.0;
const ERROR_STEPS: f64 = 512.0;
/// More steps do not fit two bytes. Such numbers are listed in full, like zero and negative ones.
const MAX_STEPS: f64 = 32000.0;
/// Stands for the steps of a cell that is listed in full.
const LISTED: i16 = i16::MIN;
/// Code of the highest slot of a histogram, and the largest code of an underflow or overflow.
const PEAK: f64 = 63.0;
const MAX_CODE: f64 = 32767.0;

/// The streams of one run (name, bytes before compression) and what the page needs to read them.
#[derive(Debug, Clone, Default)]
pub struct Streams {
    pub parts: Vec<(&'static str, Vec<u8>)>,
    pub signal: Option<SignalHeader>,
    /// Earlier runs whose shapes this run may point to, newest first; `None` without histograms.
    pub same_as: Option<Vec<usize>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SignalHeader {
    /// The run these yields are stored relative to; `None`: stored in full.
    pub base: Option<usize>,
    /// Cells with a single event have error = yield, which is not stored.
    pub e1: bool,
    /// Smallest miss of the guessed errors; the stored misses count from here.
    pub p0: i64,
}

/// The page's signal list: every signal of every run, in order of first appearance, as (run,
/// position in that run).
pub fn signal_union(runs: &[Run]) -> Vec<(usize, usize)> {
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    for (r, run) in runs.iter().enumerate() {
        for (s, signal) in run.signals.iter().enumerate() {
            if seen.insert(&signal.key) {
                all.push((r, s));
            }
        }
    }
    all
}

/// Pack all runs. They hold the same bins, processes and sources ([`super::stack::check`]).
pub fn encode(runs: &[Run]) -> Result<Vec<Streams>, String> {
    let signals = signal_union(runs);
    let keys = signals.iter().map(|&(r, s)| &runs[r].signals[s].key);
    let places: HashMap<&String, usize> = keys.zip(0..).collect();
    let mut known: Vec<Known> = Vec::new();
    let mut streams = Vec::new();
    for (r, run) in runs.iter().enumerate() {
        let mut now = Known::new(r, run, &places);
        let mut out = Streams::default();
        let same_eras = |old: &&Known| old.run.eras == run.eras;
        if !run.signals.is_empty() {
            let before = known.last().filter(same_eras);
            let before = before.filter(|old| !old.run.signals.is_empty());
            now.encode_signals(before, &mut out);
        }
        if let Some(hists) = &run.hists {
            let mut earlier: Vec<_> = known.iter().rev().filter(same_eras).collect();
            earlier.retain(|old| edges(old.run) == edges(run));
            now.encode_signal_hists(hists, &earlier, &mut out)?;
            encode_background_hists(run, hists, &mut out);
            out.same_as = Some(earlier.iter().map(|old| old.r).collect());
        }
        known.push(now);
        streams.push(out);
    }
    Ok(streams)
}

fn edges(run: &Run) -> Vec<&Vec<f64>> {
    let variables = run.hists.iter().flat_map(|hists| &hists.variables);
    variables.map(|v| &v.edges).collect()
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Cell {
    /// Simulated events; 0 in an empty cell, 1 in the filled cells of a run without event numbers.
    events: u32,
    /// Yield and error in steps.
    y: i16,
    e: i16,
}

/// A run as the page knows it after unpacking. Later runs are stored relative to this.
struct Known<'a> {
    run: &'a Run,
    /// Position of the run on the page.
    r: usize,
    /// Positions of the run's signals in the signal list of the page, which has `signals` entries.
    on_page: Vec<usize>,
    signals: usize,
    bins: usize,
    eras: usize,
    cells: Vec<Cell>,
    /// For every pair the yield that its histograms are stored relative to.
    yields: Vec<f64>,
    /// Histogram codes of the pairs with events; those of pair p are at `starts[p]..starts[p + 1]`.
    codes: Vec<i16>,
    starts: Vec<usize>,
}

impl<'a> Known<'a> {
    fn new(r: usize, run: &'a Run, places: &HashMap<&String, usize>) -> Known<'a> {
        let (signals, bins, eras) = (places.len(), run.bins.len(), run.eras.len());
        Known {
            run,
            r,
            on_page: run.signals.iter().map(|s| places[&s.key]).collect(),
            signals,
            bins,
            eras,
            cells: vec![Cell::default(); bins * signals * eras],
            yields: vec![0.0; signals * bins],
            codes: Vec::new(),
            starts: Vec::new(),
        }
    }

    /// The pair for a signal and a bin of the run.
    fn pair(&self, signal: u32, bin: u32) -> usize {
        self.on_page[signal as usize] * self.bins + bin as usize
    }
    /// The cells of a pair, one per era.
    fn cells(&self, pair: usize) -> Range<usize> {
        let (signal, bin) = (pair / self.bins, pair % self.bins);
        let first = (bin * self.signals + signal) * self.eras;
        first..first + self.eras
    }
    /// The events of a pair in every era.
    fn events(&self, pair: usize) -> impl Iterator<Item = u32> + '_ {
        self.cells[self.cells(pair)].iter().map(|cell| cell.events)
    }
    fn shape(&self, pair: usize) -> &[i16] {
        &self.codes[self.starts[pair]..self.starts[pair + 1]]
    }
    fn has_shape(&self, pair: usize) -> bool {
        self.shape(pair).iter().any(|&code| code != 0)
    }

    fn encode_signals(&mut self, before: Option<&Known>, out: &mut Streams) {
        let table = &self.run.signal;

        // 1. Numbers to steps. Those that have none are listed in full (`xi`, `xv`, `xe`). The error
        //    of a single event is its yield. If that holds in the whole table, one flag replaces all
        //    these errors (`e1`).
        let mut listed = Vec::new();
        let mut e1 = true;
        for i in 0..table.value.len() {
            let pair = self.pair(table.signal[i], table.bin[i]);
            let c = self.cells(pair).start + table.era[i] as usize;
            let events = table.raw.as_ref().map_or(1, |raw| raw[i]);
            let (value, error) = (table.value[i], table.error.as_ref().map(|e| e[i]));
            let y = steps(value, YIELD_STEPS);
            let e = steps(error.unwrap_or(1.0), ERROR_STEPS);
            let (y, e) = y.zip(e).unwrap_or_else(|| {
                listed.push((c, pair, value as f32, error.unwrap_or(0.0) as f32));
                (LISTED, 0)
            });
            self.cells[c] = Cell { events, y, e };
            self.yields[pair] += value;
            if events == 1 && y != LISTED {
                e1 &= error.is_none_or(|error| (error / value - 1.0).abs() < 5e-4);
            }
        }
        listed.sort_by_key(|entry| entry.0);
        for &(_, pair, ..) in &listed {
            self.yields[pair] = 1.0; // the sum may be zero
        }
        if e1 {
            let single = self.cells.iter_mut().filter(|cell| cell.events == 1);
            single.for_each(|cell| cell.e = 0);
        }

        // 2. Which cells to store: all filled ones (`occ`), or those that differ from the run
        //    before if that is less (`chg`).
        let all = 0..self.cells.len();
        let filled = all.clone().filter(|&c| self.cells[c].events > 0);
        let mut stored: Vec<usize> = filled.collect();
        let mut base = None;
        if let Some(old) = before {
            // Yield and error of a listed cell come from the list, so only its events count here.
            let same = |a: Cell, b: Cell| a == b || a.y == LISTED && a.events == b.events;
            let changed = all.filter(|&c| !same(self.cells[c], old.cells[c]));
            let changed: Vec<usize> = changed.collect();
            if changed.len() < stored.len() {
                (base, stored) = (Some(old), changed);
                // On the page, a cell that is not stored stays as it was.
                for &(c, ..) in &listed {
                    if same(self.cells[c], old.cells[c]) {
                        self.cells[c] = old.cells[c];
                    }
                }
            }
        }
        let old = |c: usize| base.map_or(Cell::default(), |old| old.cells[c]);
        let per_bin = self.signals * self.eras;
        let stride = per_bin.div_ceil(8);
        let mut map = vec![0u8; self.bins * stride];
        for &c in &stored {
            map[c / per_bin * stride + c % per_bin / 8] |= 128 >> (c % per_bin % 8);
        }

        // 3. How to guess a yield. A cell that has events in the run before: like there, scaled by
        //    the events. Any other cell: the events times a typical yield per event, fitted to
        //    these cells as ln(yield / events) = a[signal, era] + f[bin, era]. Cells with more
        //    events count more, up to 50.
        let (n_a, n_f, eras) = (per_bin, self.bins * self.eras, self.eras);
        let in_a = |c: usize| c % per_bin;
        let in_f = |c: usize| c / per_bin * eras + c % eras;
        let mut points = Vec::new();
        for &c in &stored {
            let Cell { events, y, .. } = self.cells[c];
            if events > 0 && y != LISTED && old(c).events == 0 {
                let per_event = f64::from(i32::from(y) - ln(events));
                points.push((in_a(c), in_f(c), f64::from(events.min(50)), per_event));
            }
        }
        let (a, f) = fit(points, n_a, n_f);

        // 4. The stored cells: their events (`n`), and by how much the guesses for yield (`vh`,
        //    `vl`) and error (`e`) miss. What does not fit its byte follows in full (`nx`, `vx`,
        //    `ex`).
        let fewest = if e1 { 2 } else { 1 };
        let has_error = |cell: &Cell| table.error.is_some() && cell.events >= fewest;
        let error_miss = |cell: Cell| i32::from(cell.e) - guess_error(cell.y, cell.events);
        let guessed = stored.iter().map(|&c| self.cells[c]);
        let guessed = guessed.filter(|cell| has_error(cell) && cell.y != LISTED);
        let p0 = guessed.map(error_miss).min().unwrap_or(0);
        let mut events = match base {
            Some(_) => Bytes::new(0, 2..255),
            None => Bytes::new(255, 0..255),
        };
        let (mut high, mut low) = (Bytes::new(0, 1..256), Vec::new());
        let mut errors = Bytes::new(255, 0..255);
        for &c in &stored {
            let (cell, old) = (&mut self.cells[c], old(c));
            let more = i64::from(cell.events) - i64::from(old.events);
            let byte = if base.is_some() { 128 + more } else { more };
            events.push(byte, cell.events.into());
            if cell.events == 0 {
                continue;
            }
            let guess = match old.events {
                0 => ln(cell.events) + i32::from(a[in_a(c)]) + i32::from(f[in_f(c)]),
                n => ln(cell.events) - ln(n) + i32::from(old.y),
            };
            // The page never shows the steps of a listed cell. The guess is the cheapest to store.
            let is_listed = cell.y == LISTED;
            if is_listed {
                cell.y = guess.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            }
            // The low four bits of a miss are noise. On their own they do not spoil the rest.
            let miss = i64::from(i32::from(cell.y) - guess);
            high.push(128 + (miss >> 4), miss);
            low.push((miss & 15) as u8);
            if has_error(cell) {
                let miss = if is_listed { 0 } else { error_miss(*cell) - p0 };
                cell.e = (guess_error(cell.y, cell.events) + p0 + miss) as i16;
                errors.push(miss.into(), miss.into());
            }
        }

        let low = low.chunks(2).map(|c| c[0] << 4 | c.get(1).unwrap_or(&0));
        let xi = listed.iter().flat_map(|l| (l.0 as u32).to_le_bytes());
        let xv = listed.iter().flat_map(|l| l.2.to_le_bytes());
        let xe = listed.iter().flat_map(|l| l.3.to_le_bytes());
        out.parts.extend([
            (if base.is_some() { "chg" } else { "occ" }, map),
            ("n", events.bytes),
            ("nx", events.full),
            ("a", planes(a.iter().map(|a| a.to_le_bytes()))),
            ("f", planes(f.iter().map(|f| f.to_le_bytes()))),
            ("vh", high.bytes),
            ("vx", high.full),
            ("vl", low.collect()),
            ("e", errors.bytes),
            ("ex", errors.full),
            ("xi", xi.collect()),
            ("xv", xv.collect()),
            ("xe", xe.collect()),
        ]);
        let base = base.map(|old| old.r);
        let p0 = p0.into();
        out.signal = Some(SignalHeader { base, e1, p0 });
    }

    /// Signal histograms. They fit the yields, or it is an error.
    fn encode_signal_hists(
        &mut self,
        hists: &Hists,
        earlier: &[&Known],
        out: &mut Streams,
    ) -> Result<(), String> {
        let (first, outside) = slots(hists);
        let (n_pairs, n_slots) = (self.yields.len(), outside.len());
        let filled = (0..n_pairs).filter(|&pair| self.events(pair).any(|n| n > 0));
        let filled: Vec<usize> = filled.collect();
        self.starts = vec![0; n_pairs + 1];
        for &pair in &filled {
            self.starts[pair + 1] = n_slots;
        }
        for pair in 0..n_pairs {
            self.starts[pair + 1] += self.starts[pair];
        }
        self.codes = vec![0; filled.len() * n_slots];

        // 1. Shape and size apart. A shape is stored as 63 sqrt(content / highest slot), which is
        //    as exact as its statistics deserve. The page needs only the ratios of these codes. The
        //    size, the sum of all slots, is stored relative to the yield, in steps (`hr`).
        let mut sizes = vec![vec![0i16; n_pairs]; hists.variables.len()];
        for (v, (first, sizes)) in first.into_iter().zip(&mut sizes).enumerate() {
            let t = &hists.variables[v].signal;
            let (mut inner, mut outer) = (vec![0.0f64; n_pairs], vec![0.0f64; n_pairs]);
            let (mut sums, mut squares) = (vec![0.0; n_pairs], vec![0.0; n_pairs]);
            for i in 0..t.value.len() {
                let pair = self.pair(t.signal[i], t.bin[i]);
                let (slot, value) = (first + t.slot[i] as usize, t.value[i].abs());
                let highest = if outside[slot] {
                    &mut outer[pair]
                } else {
                    &mut inner[pair]
                };
                *highest = highest.max(value);
                sums[pair] += value;
            }
            // Highest means inside the axis. Underflow and overflow count only when there is nothing
            // else, or so little that their own codes would not fit two bytes.
            let highest = |pair: usize| match inner[pair] > 0.0 {
                true => inner[pair].max(outer[pair] * (PEAK / MAX_CODE).powi(2)),
                false => outer[pair],
            };
            for i in (0..t.value.len()).filter(|&i| t.value[i] != 0.0) {
                let pair = self.pair(t.signal[i], t.bin[i]);
                let slot = first + t.slot[i] as usize;
                let part = (t.value[i] / highest(pair)).abs();
                let code = (PEAK * part.sqrt() + 0.5).floor().clamp(1.0, MAX_CODE);
                squares[pair] += code * code;
                self.codes[self.starts[pair] + slot] = code.copysign(t.value[i]) as i16;
            }
            // The page takes a slot as its part of all squared codes.
            let square = |pair: usize, value: f64| PEAK * PEAK * (value / highest(pair)).abs();
            let mut uneven: HashMap<usize, Vec<(f64, usize)>> = HashMap::new();
            for pair in (0..n_pairs).filter(|&pair| sums[pair] > 0.0) {
                // One or two leptons per event make this 1 or 2 almost everywhere. The rounding
                // noise around it would cost bytes.
                let mut size = sums[pair] / self.yields[pair];
                let whole = size.round();
                if whole >= 1.0 && (size - whole).abs() <= 0.002 * whole {
                    size = whole;
                }
                sizes[pair] = steps(size, YIELD_STEPS).ok_or_else(|| {
                    let signal = self.on_page.iter().position(|&s| s == pair / self.bins);
                    let signal = signal.map_or("", |s| &self.run.signals[s].key);
                    let bin = &self.run.bins[pair % self.bins].key;
                    let y = &self.run.signal;
                    let rows =
                        (0..y.value.len()).filter(|&i| self.pair(y.signal[i], y.bin[i]) == pair);
                    let total: f64 = rows.map(|i| y.value[i]).sum();
                    let place = format!("{}: hists.json: variables[{v}].signal", self.run.label);
                    let sum = sums[pair];
                    format!(
                        "{place}: {signal} in {bin} adds up to {sum:?}, but the yield is {total:?}"
                    )
                })?;
                let exact = square(pair, sums[pair]);
                if (squares[pair] - exact).abs() > 0.02 * exact {
                    uneven.insert(pair, Vec::new());
                }
            }
            // With a hundred nearly empty slots, rounding errors add up and take 3% from the peak.
            // Then every slot, from low to high, passes its error on to the next one.
            for i in 0..t.value.len() {
                if let Some(slots) = uneven.get_mut(&self.pair(t.signal[i], t.bin[i])) {
                    slots.push((t.value[i], first + t.slot[i] as usize));
                }
            }
            for (pair, mut slots) in uneven {
                slots.sort_by(|a, b| a.0.abs().total_cmp(&b.0.abs()).then(a.1.cmp(&b.1)));
                let mut carry = 0.0;
                for (value, slot) in slots {
                    let wanted = square(pair, value) + carry;
                    let code = (wanted.max(0.0).sqrt() + 0.5).floor().min(MAX_CODE);
                    carry = wanted - code * code;
                    self.codes[self.starts[pair] + slot] = code.copysign(value) as i16;
                }
            }
        }
        let mut pairs = filled.clone();
        pairs.retain(|&pair| self.has_shape(pair));
        let has_shape = bitmap(filled.iter().map(|&pair| self.has_shape(pair)));
        let sizes = sizes.iter().flat_map(|v| pairs.iter().map(|&pair| v[pair]));
        let sizes = planes(sizes.map(|size| size.to_le_bytes()));

        // 2. A pair with the same events as in an earlier run mostly has the same shape there. One
        //    bit says so (`hs`).
        let mut same = Vec::new();
        for old in earlier {
            pairs.retain(|&pair| {
                if !old.has_shape(pair) || !old.events(pair).eq(self.events(pair)) {
                    return true;
                }
                let same_shape = old.shape(pair) == self.shape(pair);
                same.push(same_shape);
                !same_shape
            });
        }

        // 3. The other shapes, from few events to many, so that neighbours look alike: which slots
        //    are filled (`hm`), then the codes inside (`hc`) and outside the axis (`ho`).
        pairs.sort_by_cached_key(|&pair| {
            let events: u64 = self.events(pair).map(u64::from).sum();
            events.min((1 << 20) - 1) // the page sorts with 20 bits
        });
        let mut masks = vec![0u8; pairs.len() * n_slots.div_ceil(8)];
        let (mut inner, mut outer) = (Vec::new(), Vec::new());
        for (i, &pair) in pairs.iter().enumerate() {
            for (slot, &code) in self.shape(pair).iter().enumerate() {
                if code == 0 {
                    continue;
                }
                masks[slot / 8 * pairs.len() + i] |= 128 >> (slot % 8);
                let (size, minus) = (code.unsigned_abs(), u16::from(code < 0));
                if outside[slot] {
                    outer.push((minus << 15 | size).to_le_bytes());
                } else {
                    inner.push((minus << 7 | size) as u8);
                }
            }
        }
        out.parts.extend([
            ("hp", has_shape),
            ("hr", sizes),
            ("hs", bitmap(same.into_iter())),
            ("hm", masks),
            ("hc", inner),
            ("ho", planes(outer.into_iter())),
        ]);
        Ok(())
    }
}

/// Background histograms, split by process and once more by source: the filled slots, ordered by
/// bin (`bo` says where each bin starts), era (`be`), process or source (`bc`) and slot (`bs`).
fn encode_background_hists(run: &Run, hists: &Hists, out: &mut Streams) {
    let (first, outside) = slots(hists);
    let (n_slots, n_processes) = (outside.len(), run.processes.len());
    let n_parts = n_processes + run.sources.len();
    let mut rows = vec![Vec::new(); run.bins.len()];
    for (v, variable) in hists.variables.iter().enumerate() {
        for (i, &bin) in variable.background.bin.iter().enumerate() {
            rows[bin as usize].push((v, i));
        }
    }
    let mut starts = vec![0u32];
    let (mut eras, mut parts) = (Vec::new(), Vec::new());
    let (mut slots, mut values) = (Vec::new(), Vec::new());
    for rows in rows {
        let mut sums = vec![0.0; run.eras.len() * n_parts * n_slots];
        for (v, i) in rows {
            let t = &hists.variables[v].background;
            let slot = first[v] + t.slot[i] as usize;
            let mut add = |part: usize| {
                sums[(t.era[i] as usize * n_parts + part) * n_slots + slot] += t.value[i];
            };
            add(t.process[i] as usize);
            if let Some(&source) = t.source.get(i) {
                add(n_processes + source as usize);
            }
        }
        for (i, &sum) in sums.iter().enumerate() {
            if sum == 0.0 {
                continue;
            }
            eras.push((i / n_slots / n_parts) as u8);
            parts.push(((i / n_slots % n_parts) as u16).to_le_bytes());
            slots.push(((i % n_slots) as u16).to_le_bytes());
            // A 32-bit float cut to 7 binary digits after the point: right to 0.4%, and two of its
            // four bytes are zero.
            let bits = (sum as f32).to_bits() + (1 << 15);
            values.push((bits >> 16 << 16).to_le_bytes());
        }
        starts.push(eras.len() as u32);
    }
    let starts = starts.iter().flat_map(|start| start.to_le_bytes());
    out.parts.extend([
        ("bo", starts.collect()),
        ("be", eras),
        ("bc", planes(parts.into_iter())),
        ("bs", planes(slots.into_iter())),
        ("bv", planes(values.into_iter())),
    ]);
}

/// The first slot of every variable, and for every slot whether it is an underflow or overflow.
fn slots(hists: &Hists) -> (Vec<usize>, Vec<bool>) {
    let (mut first, mut outside) = (Vec::new(), Vec::new());
    for v in &hists.variables {
        first.push(outside.len());
        let last = v.edges.len();
        outside.extend((0..=last).map(|slot| slot == 0 || slot == last));
    }
    (first, outside)
}

// ---------------------------------------------------------------- steps and guesses

/// `x` in steps of ln(x); `None` for zero, negative and extreme numbers.
fn steps(x: f64, per_unit: f64) -> Option<i16> {
    let n = (per_unit * x.ln() + 0.5).floor();
    (n.abs() <= MAX_STEPS).then_some(n as i16)
}

/// ln(events) in the steps of a yield.
fn ln(events: u32) -> i32 {
    (YIELD_STEPS * f64::from(events).ln() + 0.5).floor() as i32
}

/// Guessed steps of an error: events of equal weight have error = yield / sqrt(events).
fn guess_error(y: i16, events: u32) -> i32 {
    (2 * i32::from(y) - ln(events) + 2) >> 2
}

/// Fits y = a[i] + f[j] to points (i, j, weight, y) by turns: the best `a` for the last `f`, then
/// the best `f` for this `a`. Four rounds are enough, because a poor guess only costs bytes.
fn fit(points: Vec<(usize, usize, f64, f64)>, n_a: usize, n_f: usize) -> (Vec<i16>, Vec<i16>) {
    let (mut a, mut f) = (Vec::new(), vec![0.0; n_f]);
    for _ in 0..4 {
        a = means(n_a, points.iter().map(|&(i, j, w, y)| (i, w, y - f[j])));
        f = means(n_f, points.iter().map(|&(i, j, w, y)| (j, w, y - a[i])));
    }
    let whole = |v: &f64| v.round_ties_even().clamp(-MAX_STEPS, MAX_STEPS) as i16;
    (a.iter().map(whole).collect(), f.iter().map(whole).collect())
}

/// Weighted mean of every group from (group, weight, value); 0 for an empty group.
fn means(groups: usize, entries: impl Iterator<Item = (usize, f64, f64)>) -> Vec<f64> {
    let mut sums = vec![(0.0, 0.0); groups];
    for (group, weight, value) in entries {
        sums[group].0 += weight * value;
        sums[group].1 += weight;
    }
    let mean = |(sum, weight)| if weight > 0.0 { sum / weight } else { 0.0 };
    sums.into_iter().map(mean).collect()
}

// ---------------------------------------------------------------- bytes

/// One byte per number. A number whose byte is not in `fits` leaves `mark` there and follows with
/// 32 bits in `full`.
struct Bytes {
    mark: u8,
    fits: Range<i64>,
    bytes: Vec<u8>,
    full: Vec<u8>,
}

impl Bytes {
    fn new(mark: u8, fits: Range<i64>) -> Bytes {
        Bytes {
            mark,
            fits,
            bytes: Vec::new(),
            full: Vec::new(),
        }
    }
    fn push(&mut self, byte: i64, number: i64) {
        if self.fits.contains(&byte) {
            self.bytes.push(byte as u8);
        } else {
            self.bytes.push(self.mark);
            self.full.extend((number as u32).to_le_bytes());
        }
    }
}

/// All first bytes of the numbers, then all second bytes, ...
fn planes<const N: usize>(numbers: impl Iterator<Item = [u8; N]>) -> Vec<u8> {
    let numbers: Vec<[u8; N]> = numbers.collect();
    let plane = |k: usize| numbers.iter().map(move |bytes| bytes[k]);
    (0..N).flat_map(plane).collect()
}

/// One bit per entry, the first in the highest bit of the first byte.
fn bitmap(entries: impl ExactSizeIterator<Item = bool>) -> Vec<u8> {
    let mut out = vec![0; entries.len().div_ceil(8)];
    for (i, on) in entries.enumerate() {
        out[i / 8] |= u8::from(on) << (7 - i % 8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::contract::{Bin, Era, Part, Signal, SignalHists, Variable};
    use super::*;

    /// A run with two bins, one era and the given signals. `cells`: bin, signal, events, yield,
    /// error.
    fn run(signals: &[&str], cells: &[(u32, u32, u32, f64, f64)]) -> Run {
        let bin = |key: &str| Bin {
            key: key.into(),
            control: false,
            object: None,
            at: Vec::new(),
        };
        let signal = |key: &&str| Signal {
            key: key.to_string(),
            model: 0,
            x: None,
            y: None,
            label: String::new(),
        };
        let mut run = Run {
            label: "Test".into(),
            eras: vec![Era::default()],
            processes: vec![Part::default(); 2],
            sources: vec![Part::default()],
            signals: signals.iter().map(signal).collect(),
            bins: vec![bin("sr1"), bin("sr2")],
            ..Run::default()
        };
        let table = &mut run.signal;
        table.era = vec![0; cells.len()];
        table.bin = cells.iter().map(|c| c.0).collect();
        table.signal = cells.iter().map(|c| c.1).collect();
        table.raw = Some(cells.iter().map(|c| c.2).collect());
        table.value = cells.iter().map(|c| c.3).collect();
        table.error = Some(cells.iter().map(|c| c.4).collect());
        run
    }

    /// Adds a histogram with two bins. `slots`: bin, signal, slot, content.
    fn with_hist(mut run: Run, slots: &[(u32, u32, u32, f64)]) -> Run {
        let signal = SignalHists {
            bin: slots.iter().map(|s| s.0).collect(),
            signal: slots.iter().map(|s| s.1).collect(),
            slot: slots.iter().map(|s| s.2).collect(),
            value: slots.iter().map(|s| s.3).collect(),
        };
        let variable = Variable {
            key: "pt".into(),
            edges: vec![0.0, 1.0, 2.0],
            signal,
            ..Variable::default()
        };
        let variables = vec![variable];
        run.hists = Some(Hists { variables });
        run
    }

    /// The streams that are not empty.
    fn filled(streams: &Streams) -> Vec<(&str, &[u8])> {
        let parts = streams.parts.iter().filter(|part| !part.1.is_empty());
        parts.map(|(name, bytes)| (*name, &bytes[..])).collect()
    }

    fn stream<'a>(streams: &'a Streams, name: &str) -> &'a [u8] {
        &streams.parts.iter().find(|part| part.0 == name).unwrap().1
    }

    /// Little-endian bytes, number by number.
    fn little<const N: usize>(numbers: [u32; N]) -> Vec<u8> {
        numbers.into_iter().flat_map(u32::to_le_bytes).collect()
    }

    fn base(streams: &Streams) -> Option<usize> {
        streams.signal.as_ref().unwrap().base
    }

    #[test]
    fn a_cell_that_is_guessed_right_costs_zeros() {
        // Four events of weight 0.5. ln(2 / 4) is -710 steps, and that is what the fit finds.
        let out = encode(&[run(&["a", "b"], &[(0, 0, 4, 2.0, 1.0)])]).unwrap();
        let expected: [(&str, &[u8]); 7] = [
            ("occ", &[0b1000_0000, 0]),
            ("n", &[4]),
            ("a", &[0x3a, 0, 0xfd, 0]),
            ("f", &[0; 4]),
            ("vh", &[128]),
            ("vl", &[0]),
            ("e", &[0]),
        ];
        assert_eq!(filled(&out[0]), expected);
        let header = out[0].signal.clone().unwrap();
        assert_eq!((header.base, header.e1, header.p0), (None, true, 0));
        assert_eq!(out[0].same_as, None);
    }

    #[test]
    fn single_events_need_no_error_if_it_is_their_yield() {
        let cells = |error| [(0, 0, 1, 0.5, 0.5), (0, 1, 1, 0.25, error)];
        let same = encode(&[run(&["a", "b"], &cells(0.25))]).unwrap();
        assert!(same[0].signal.as_ref().unwrap().e1);
        assert!(stream(&same[0], "e").is_empty());
        // ln(0.3) and ln(0.25) are -616 and -710 steps.
        let other = encode(&[run(&["a", "b"], &cells(0.3))]).unwrap();
        assert!(!other[0].signal.as_ref().unwrap().e1);
        assert_eq!(stream(&other[0], "e"), [0, 94]);
        // An error 0.2% beside the yield is the same step, but not the same number.
        let near = encode(&[run(&["a", "b"], &cells(0.2505))]).unwrap();
        assert!(!near[0].signal.as_ref().unwrap().e1);
    }

    /// Four cells of a first run.
    const FIRST: [(u32, u32, u32, f64, f64); 4] = [
        (0, 0, 4, 2.0, 1.0),
        (0, 1, 9, 3.0, 1.0),
        (1, 0, 4, 2.0, 1.0),
        (1, 1, 7, 4.0, 1.5),
    ];

    #[test]
    fn a_later_run_stores_only_what_changes() {
        // One event more in the first cell, none in the second, the signals in another order.
        let second = [
            (1, 0, 7, 4.0, 1.5),
            (0, 1, 5, 2.5, 1.1),
            (1, 1, 4, 2.0, 1.0),
        ];
        let mut runs = [run(&["a", "b"], &FIRST), run(&["b", "a"], &second)];
        let out = encode(&runs).unwrap();
        assert_eq!(base(&out[1]), Some(0));
        assert_eq!(stream(&out[1], "chg"), [0b1100_0000, 0]);
        assert_eq!(stream(&out[1], "n"), [128 + 1, 128 - 9]);
        // The yield per event is that of the first run, so the guess is right.
        assert_eq!(stream(&out[1], "vh"), [128]);

        runs[1].eras[0].key = "other".into();
        let out = encode(&runs).unwrap();
        assert_eq!(base(&out[1]), None);
        assert_eq!(stream(&out[1], "n"), [5, 4, 7]);
    }

    #[test]
    fn what_does_not_fit_a_byte_follows_in_full() {
        let mut second = FIRST;
        second[0] = (0, 0, 131, 1e5, 1e4);
        second[2] = (1, 0, 4, 0.2728, 0.1);
        let out = encode(&[run(&["a", "b"], &FIRST), run(&["a", "b"], &second)]).unwrap();
        // The first cell has 127 events more.
        assert_eq!(stream(&out[1], "n"), [0, 128]);
        assert_eq!(stream(&out[1], "nx"), little([131]));
        // Its yield has 11789 steps, the guess is 4992 - 1420 + 710. The other yield falls from 710
        // to -1330 steps. In units of 16 that is -128, whose byte is the mark itself.
        assert_eq!(stream(&out[1], "vh"), [0, 0]);
        assert_eq!(stream(&out[1], "vx"), little([7507, -2040i32 as u32]));
    }

    #[test]
    fn numbers_without_steps_are_listed_in_full() {
        let cells = [
            (1, 1, 3, 0.0, 0.5),
            (0, 1, 2, -1.5, 2.0),
            (1, 0, 255, 6.0, 0.0),
            (0, 0, 7, 1e-20, 1.0),
        ];
        let run = with_hist(run(&["a", "b"], &cells), &[(1, 1, 1, 2.0)]);
        let out = encode(&[run.clone(), run]).unwrap();
        let yields = [1e-20f32, -1.5, 6.0, 0.0].map(f32::to_bits);
        let errors = [1.0f32, 2.0, 0.0, 0.5].map(f32::to_bits);
        for out in &out {
            assert_eq!(stream(out, "xi"), little([0, 1, 2, 3]));
            assert_eq!(stream(out, "xv"), little(yields));
            assert_eq!(stream(out, "xe"), little(errors));
            // Next to a zero yield, a histogram is stored as it is: ln(2) is 710 steps.
            assert_eq!(stream(out, "hr"), 710u16.to_le_bytes());
        }
        assert_eq!(stream(&out[0], "n"), [7, 2, 255, 3]);
        assert_eq!(stream(&out[0], "nx"), little([255]));
        // The list is there in every run, so nothing else changes.
        assert_eq!(base(&out[1]), Some(0));
        assert!(stream(&out[1], "n").is_empty());
    }

    #[test]
    fn an_equal_run_in_between_makes_no_difference() {
        let mut listed = FIRST;
        listed[1].3 = 0.0;
        let [listed, last] = [listed, FIRST].map(|cells| run(&["a", "b"], &cells));
        let two = encode(&[listed.clone(), last.clone()]).unwrap();
        let three = encode(&[listed.clone(), listed, last]).unwrap();
        assert_eq!((base(&two[1]), base(&three[2])), (Some(0), Some(1)));
        assert_eq!(two[1].parts, three[2].parts);
    }

    #[test]
    fn a_shape_is_stored_relative_to_its_highest_slot() {
        let cells = [
            (0, 0, 9, 14.02, 1.0),
            (1, 0, 5, 3.0, 1.0),
            (0, 1, 5, 3.0, 1.0),
            (1, 1, 6, 2.0, 1.0),
        ];
        // Slots 1 and 2 lie inside the axis, 0 is the underflow and 3 the overflow. The third cell
        // has no histogram.
        let slots = [
            (0, 0, 1, 4.0),
            (0, 0, 2, 1.0),
            (0, 0, 3, 9.0),
            (1, 0, 1, 3.2),
            (1, 0, 2, -1.0),
            (1, 1, 0, 2.0),
        ];
        let out = encode(&[with_hist(run(&["a", "b"], &cells), &slots)]).unwrap();
        assert_eq!(out[0].same_as, Some(vec![]));
        assert_eq!(stream(&out[0], "hp"), [0b1101_0000]);
        // Sum of the slots over yield: almost 1, 1.4 and 1. That is 0, 345 and 0 steps.
        assert_eq!(stream(&out[0], "hr"), [0, 0x59, 0, 0, 0x01, 0]);
        // From here on the pairs are sorted by events: 5, 6, 9.
        let masks = [0b0110_0000, 0b1000_0000, 0b0111_0000];
        assert_eq!(stream(&out[0], "hm"), masks);
        // 63 sqrt(1 / 3.2) is 35 and 63 sqrt(1 / 4) is 32. The highest bit is the sign.
        assert_eq!(stream(&out[0], "hc"), [63, 128 + 35, 63, 32]);
        // An underflow alone is the highest slot; 63 sqrt(9 / 4) is 95.
        assert_eq!(stream(&out[0], "ho"), [63, 95, 0, 0]);
    }

    #[test]
    fn a_huge_underflow_and_overflow_keep_their_ratio() {
        // Measured by the slot inside the axis, both codes would be near a million.
        let slots = [(0, 0, 0, 4.0), (0, 0, 1, 1e-8), (0, 0, 3, 0.9)];
        let run = with_hist(run(&["a"], &[(0, 0, 9, 4.9, 1.0)]), &slots);
        let out = encode(&[run]).unwrap();
        assert_eq!(stream(&out[0], "hc"), [2]);
        // 32767 sqrt(0.9 / 4) is 15543.
        let [under, over] = [32767u16.to_le_bytes(), 15543u16.to_le_bytes()];
        assert_eq!(
            stream(&out[0], "ho"),
            [under[0], over[0], under[1], over[1]]
        );
    }

    /// One high slot between 499 equal low ones, whose codes alone would be off by up to a half. The last hundred are negative.
    #[test]
    fn many_small_slots_do_not_shift_the_peak() {
        for low in [2e-5, 7e-5, 1e-3, 0.02] {
            let content = |slot| match slot {
                101 => 1.0,
                401.. => -low,
                _ => low,
            };
            let slots: Vec<_> = (1..=500).map(|slot| (0, 0, slot, content(slot))).collect();
            let mut run = with_hist(run(&["a"], &[(0, 0, 9, 1.0, 0.1)]), &slots);
            run.hists.as_mut().unwrap().variables[0].edges = (0..=500).map(f64::from).collect();
            let out = encode(&[run]).unwrap();
            let codes = stream(&out[0], "hc");
            let sum = |minus| -> f64 {
                let own = codes.iter().filter(|&code| code & 128 == minus);
                own.map(|code| f64::from(code & 127).powi(2)).sum()
            };
            let peak = PEAK * PEAK / (sum(0) + sum(128)) * (1.0 + 499.0 * low);
            assert!((peak - 1.0).abs() < 0.02, "{low}: {peak}");
            let negative = sum(128) / (PEAK * PEAK * 100.0 * low);
            assert!((negative - 1.0).abs() < 0.2, "{low}: {negative}");
        }
    }

    #[test]
    fn an_equal_shape_in_a_later_run_takes_one_bit() {
        let cells = |events| [(0, 0, events, 4.0, 1.0), (1, 0, 5, 3.0, 1.0)];
        let slots = |low| [(0, 0, 1, 4.0), (1, 0, 1, low), (1, 0, 2, 3.0 - low)];
        let second = |events, low| {
            let first = with_hist(run(&["a"], &cells(4)), &slots(1.0));
            let second = with_hist(run(&["a"], &cells(events)), &slots(low));
            encode(&[first, second]).unwrap().pop().unwrap()
        };
        let same = second(4, 1.0);
        assert_eq!(same.same_as, Some(vec![0]));
        assert_eq!(stream(&same, "hs"), [0b1100_0000]);
        assert!(stream(&same, "hc").is_empty());
        // Another shape in the second bin.
        let other = second(4, 1.1);
        assert_eq!(stream(&other, "hs"), [0b1000_0000]);
        assert_eq!(stream(&other, "hm"), [0b0110_0000]);
        // Other events in the first bin: not compared, so the bit belongs to the second.
        let other = second(6, 1.0);
        assert_eq!(stream(&other, "hs"), [0b1000_0000]);
        assert_eq!(stream(&other, "hc"), [63]);
    }

    #[test]
    fn a_histogram_must_fit_its_yield() {
        let run = run(&["a", "b"], &[(1, 1, 3, 1e-9, 1e-9)]);
        let error = encode(&[with_hist(run, &[(1, 1, 1, 1e9)])]).unwrap_err();
        assert_eq!(
            error,
            "Test: hists.json: variables[0].signal: b in sr2 adds up to 1000000000.0, but the yield is 1e-9"
        );
    }

    #[test]
    fn background_histograms_are_split_twice() {
        let mut run = with_hist(run(&[], &[]), &[]);
        let table = &mut run.hists.as_mut().unwrap().variables[0].background;
        table.era = vec![0; 3];
        table.bin = vec![1; 3];
        table.process = vec![0, 1, 0];
        table.source = vec![0; 3];
        table.slot = vec![2, 2, 3];
        table.value = vec![1.24, 0.5, 0.0];
        let out = encode(std::slice::from_ref(&run)).unwrap();
        assert_eq!(out[0].signal, None);
        let names: Vec<&str> = filled(&out[0]).iter().map(|part| part.0).collect();
        assert_eq!(names, ["bo", "be", "bc", "bs", "bv"]);
        // Three filled slots in the second bin: two processes, and the source with their sum.
        assert_eq!(stream(&out[0], "bo"), little([0, 0, 3]));
        assert_eq!(stream(&out[0], "be"), [0, 0, 0]);
        assert_eq!(stream(&out[0], "bc"), [0, 1, 2, 0, 0, 0]);
        assert_eq!(stream(&out[0], "bs"), [2, 2, 2, 0, 0, 0]);
        // 1.24 and 1.74 become 159/128 and 223/128.
        let bits = [159.0f32 / 128.0, 0.5, 223.0 / 128.0].map(|v| v.to_bits().to_be_bytes());
        let (high, low) = (bits.map(|b| b[0]), bits.map(|b| b[1]));
        assert_eq!(stream(&out[0], "bv"), [[0; 3], [0; 3], low, high].concat());
    }

    #[test]
    fn the_order_of_the_rows_does_not_matter() {
        let mut cells = FIRST;
        let inside = FIRST.map(|(bin, signal, _, value, _)| (bin, signal, 1 + bin, value));
        let mut slots = [&inside[..], &[(0, 0, 3, 99.0)]].concat(); // and an overflow
        let page = |cells: &[_], slots: &[_]| {
            let run = with_hist(run(&["a", "b"], cells), slots);
            encode(&[run]).unwrap()[0].parts.clone()
        };
        let sorted = page(&cells, &slots);
        cells.reverse();
        slots.reverse();
        assert_eq!(page(&cells, &slots), sorted);
    }

    #[test]
    fn many_events_count_as_fifty_in_the_fit() {
        // ln(yield / events) is 0 and -710 steps. The mean with weights 50 and 10 is -118.
        let cells = [(0, 0, 100, 100.0, 1.0), (1, 0, 10, 5.0, 1.0)];
        let out = encode(&[run(&["a"], &cells)]).unwrap();
        assert_eq!(stream(&out[0], "a"), (-118i16).to_le_bytes());
    }

    #[test]
    fn the_fit_finds_a_sum_of_two_terms() {
        assert_eq!(
            means(2, [(0, 3.0, 1.0), (0, 1.0, 5.0)].into_iter()),
            [2.0, 0.0]
        );
        let points = [
            (0, 0, 1.0, 3.0),
            (0, 1, 1.0, 13.0),
            (1, 0, 1.0, 5.0),
            (1, 1, 1.0, 15.0),
        ];
        let (a, f) = fit(points.to_vec(), 2, 2);
        assert_eq!(points.map(|(i, j, ..)| a[i] + f[j]), [3, 13, 5, 15]);
    }
}
