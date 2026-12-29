//! The static figure: signal and background of one run as two 3D bar charts side by side.
//!
//! Both charts stand on the same floor: columns along the right front edge, rows along the left
//! one, one bar per cell. A bar is as high as the sum over all eras of the bins in its cell. Bars
//! are painted from back to front, so that near ones cover the ones behind them.

use crate::render::axis::optimize;
use crate::render::{Canvas, Color, Latex, LineJoin, Pad, Stroke, StrokeStyle};

use super::contract::{Run, View};
use super::page;

/// Camera angles in degrees; everything else comes from the page options.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub yaw: f64,
    /// Kept between 5 and 85.
    pub pitch: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            yaw: 38.0,
            pitch: 28.0,
        }
    }
}

/// Canvas size in pixels; with half a point per pixel the page is 720 × 330 pt.
const WIDTH: f64 = 1440.0;
const HEIGHT: f64 = 660.0;

/// The two panels: left edges, width, upper and lower edge, and the height of the title strip.
const PANELS: [f64; 2] = [24.0, 732.0];
const PANEL: f64 = 684.0;
const TOP: f64 = 64.0;
const BOTTOM: f64 = 584.0;
const STRIP: f64 = 36.0;

const INK: Color = rgb(0x0F172A);
const OUTLINE: Color = rgb(0x1E293B);
const DARK: Color = rgb(0x334155);
const MUTED: Color = rgb(0x475569);
const EDGE: Color = rgb(0x94A3B8);
const BORDER: Color = rgb(0xCBD5E1);
const GRID: Color = rgb(0xE2E8F0);
const BAND: Color = rgb(0xF1F5F9);
const PALE: Color = rgb(0xF8FAFC);
const WALL: Color = rgb(0xFAFBFD);

const fn rgb(hex: u32) -> Color {
    Color(
        (hex >> 16) as f64 / 255.0,
        (hex >> 8 & 255) as f64 / 255.0,
        (hex & 255) as f64 / 255.0,
    )
}

pub fn figure(run: &Run, options: &page::Options, camera: Camera) -> Result<Canvas, String> {
    let view = options.view(std::slice::from_ref(run))?;
    let floor = Floor::new(run, &view);
    let signal = view.signal.or((!run.signals.is_empty()).then_some(0));
    let by_source = options.background.as_deref() == Some("source");
    let sides = [
        signal.map(|s| signal_side(run, &floor, s)),
        Some(background_side(run, &floor, by_source)),
    ];
    let highest_of = |side: &Option<Side>| side.as_ref().map_or(0.0, Side::highest);
    let mut highest = sides.each_ref().map(highest_of);
    if options.match_z {
        highest = [highest[0].max(highest[1]); 2];
    }
    let scale_note = match (options.log_z, options.match_z) {
        (true, true) => "  [log Z, matched]",
        (true, false) => "  [log Z]",
        (false, true) => "  [matched Z]",
        (false, false) => "",
    };

    let mut c = Canvas::new(WIDTH, HEIGHT, 0.5);
    let title = format!("{}  —  {}", shown_part(run, &view), run.label);
    header(&mut c, run, options.title.as_ref().unwrap_or(&title));
    for ((side, left), highest) in sides.iter().zip(PANELS).zip(highest) {
        let Some(side) = side else {
            frame(&mut c, left, None, "Signal", "");
            let middle = (left + 0.5 * PANEL, 0.5 * (TOP + STRIP + BOTTOM));
            let style = Style(13.5, REGULAR, MUTED);
            text(&mut c, "This run has no signals", middle, 22, style);
            continue;
        };
        let sum = format!("{}{scale_note}", side.sum);
        frame(&mut c, left, side.swatch, &side.title, &sum);
        let scale = Scale::new(highest, options.log_z);
        chart(&mut c, left, &floor, &side.bars, &scale, camera);
    }
    legend(&mut c, &sides);
    Ok(c)
}

// ---------------------------------------------------------------- the numbers

/// The floor of both charts, and the cell on which every bin of the run stands (`None`: not
/// shown).
struct Floor {
    columns: Axis,
    rows: Axis,
    cell_of: Vec<Option<usize>>,
}

/// One edge of the floor. Without a title nothing is written along it.
struct Axis {
    title: String,
    labels: Vec<String>,
}

impl Floor {
    fn new(run: &Run, view: &View) -> Floor {
        let bins = shown_bins(run, view);
        // without a dimension for the columns the rows lie along the right edge, where bars hide
        // each other less
        let (columns, rows) = match view.columns {
            Some(columns) => (columns, Some(view.rows)),
            None => (view.rows, None),
        };
        let (columns, column_of) = Axis::new(run, Some(columns), &bins);
        let (rows, row_of) = Axis::new(run, rows, &bins);
        let mut floor = Floor {
            columns,
            rows,
            cell_of: vec![None; run.bins.len()],
        };
        for ((bin, column), row) in bins.into_iter().zip(column_of).zip(row_of) {
            floor.cell_of[bin] = Some(floor.cell(column, row));
        }
        floor
    }

    fn cell(&self, column: usize, row: usize) -> usize {
        column * self.rows.labels.len() + row
    }

    /// Number of columns and rows.
    fn size(&self) -> (usize, usize) {
        (self.columns.labels.len(), self.rows.labels.len())
    }

    /// Per cell the sum of `value` for every part, where row i of a table belongs to `bin[i]` and
    /// `part[i]`.
    fn add_up(&self, parts: usize, bin: &[u32], part: &[u32], value: &[f64]) -> Vec<Vec<f64>> {
        let (columns, rows) = self.size();
        let mut yields = vec![vec![0.0; parts]; columns * rows];
        for ((bin, part), value) in bin.iter().zip(part).zip(value) {
            if let Some(cell) = self.cell_of[*bin as usize] {
                yields[cell][*part as usize] += value;
            }
        }
        yields
    }
}

impl Axis {
    /// The values that `bins` have for a dimension, and the place of every bin among them. Bins
    /// without a cut on the dimension come first, as on the page. Without a dimension all bins
    /// share one place.
    fn new(run: &Run, dimension: Option<usize>, bins: &[usize]) -> (Axis, Vec<usize>) {
        let Some(d) = dimension else {
            let (title, labels) = (String::new(), vec![String::new()]);
            return (Axis { title, labels }, vec![0; bins.len()]);
        };
        let of_bin: Vec<Option<usize>> = bins.iter().map(|b| run.bins[*b].at[d]).collect();
        let mut values = of_bin.clone();
        values.sort_unstable();
        values.dedup();
        let place = |value: &Option<usize>| values.partition_point(|v| v < value);

        let dimension = &run.dimensions[d];
        let label = |value: &Option<usize>| match value {
            Some(v) => dimension.values[*v].clone(),
            None => format!("any {}", dimension.short),
        };
        let title = match &dimension.unit {
            Some(unit) => format!("{} [{unit}]", dimension.label),
            None => dimension.label.clone(),
        };
        let labels = values.iter().map(label).collect();
        (Axis { title, labels }, of_bin.iter().map(place).collect())
    }
}

/// The main bins of the chosen part, or its control bins when it has no others.
fn shown_bins(run: &Run, view: &View) -> Vec<usize> {
    let chosen = |b: &usize| {
        let at = &run.bins[*b].at;
        view.start.iter().all(|&(d, value)| at[d] == Some(value))
    };
    let bins = (0..run.bins.len()).filter(chosen);
    let (control, main): (Vec<_>, Vec<_>) = bins.partition(|b| run.bins[*b].control);
    if main.is_empty() {
        control
    } else {
        main
    }
}

/// The chosen part in words, e.g. `2L0SJ Gold`; a range follows the short name of its dimension,
/// e.g. `R 0.9–0.95`.
fn shown_part(run: &Run, view: &View) -> String {
    let words = |&(d, value): &(usize, usize)| {
        let dimension = &run.dimensions[d];
        match dimension.ranges {
            Some(_) => format!("{} {}", dimension.short, dimension.values[value]),
            None => dimension.values[value].clone(),
        }
    };
    let part = view.start.iter().map(words).collect::<Vec<_>>().join(" ");
    let control = shown_bins(run, view).iter().any(|b| run.bins[*b].control);
    let bins = match control {
        true => run.control_label.as_str(),
        false if run.bins.iter().any(|b| b.control) => "main bins",
        false => "bins",
    };
    match part.is_empty() {
        true => format!("All {bins}"),
        false if control => format!("{part} {bins}"),
        false => part,
    }
}

/// One half of the figure.
struct Side {
    title: String,
    /// The colour in front of the title.
    swatch: Option<Color>,
    /// The sum over all cells in words.
    sum: String,
    bars: Vec<Bar>,
    legend: Vec<(Color, String)>,
}

/// The pieces of a bar from the floor up: (upper end, colour).
type Bar = Vec<(f64, Color)>;

impl Side {
    fn highest(&self) -> f64 {
        let ends = self.bars.iter().flatten().map(|piece| piece.0);
        ends.fold(0.0, f64::max)
    }
}

fn signal_side(run: &Run, floor: &Floor, signal: usize) -> Side {
    let table = &run.signal;
    let yields = floor.add_up(run.signals.len(), &table.bin, &table.signal, &table.value);
    let yields = yields.iter().map(|cell| cell[signal]);
    let color = color(&run.models[run.signals[signal].model].color);
    let title = format!("Signal: {}", run.signals[signal].label);
    Side {
        swatch: Some(color),
        sum: format!("Σ = {}", number(yields.clone().sum())),
        bars: yields.map(|value| bar(&[value], &[color])).collect(),
        legend: vec![(color, title.clone())],
        title,
    }
}

fn background_side(run: &Run, floor: &Floor, by_source: bool) -> Side {
    let table = &run.background;
    let add_up = |parts: usize, part: &[u32]| floor.add_up(parts, &table.bin, part, &table.value);
    let (parts, yields) = match by_source {
        true => (&run.sources, add_up(run.sources.len(), &table.source)),
        false => (&run.processes, add_up(run.processes.len(), &table.process)),
    };
    let sum: f64 = yields.iter().flatten().sum();
    let mut words = format!("Σ = {}", number(sum));
    if run.sources.iter().any(|s| s.fake) && sum > 0.0 {
        let is_fake = |source: &u32| u32::from(run.sources[*source as usize].fake);
        let is_fake: Vec<u32> = table.source.iter().map(is_fake).collect();
        let fakes: f64 = add_up(2, &is_fake).iter().map(|cell| cell[1]).sum();
        words += &format!(", {:.1}% fake", 100.0 * fakes / sum);
    }
    if !run.sources.is_empty() {
        words += match by_source {
            true => "  [By Source]",
            false => "  [By Process]",
        };
    }
    let colors: Vec<Color> = parts.iter().map(|p| color(&p.color)).collect();
    let labels = parts.iter().map(|p| p.label.clone());
    Side {
        title: "Background".into(),
        swatch: None,
        sum: words,
        bars: yields.iter().map(|cell| bar(cell, &colors)).collect(),
        legend: colors.iter().copied().zip(labels).collect(),
    }
}

/// The parts of a cell on top of each other. A negative part cannot be drawn, so the others shrink
/// until the bar ends at the true sum.
fn bar(parts: &[f64], colors: &[Color]) -> Bar {
    let sum: f64 = parts.iter().sum();
    let positive: f64 = parts.iter().filter(|v| **v > 0.0).sum();
    let mut pieces = Vec::new();
    let mut end = 0.0;
    for (value, color) in parts.iter().zip(colors) {
        if *value > 0.0 && sum > 0.0 {
            end += value * sum / positive;
            pieces.push((end, *color));
        }
    }
    pieces
}

/// The height axis: linear from 0 to a round number, or log10(1 + yield), which keeps 0 on the
/// floor.
struct Scale {
    log: bool,
    end: f64,
    /// (height from 0 to 1, text)
    ticks: Vec<(f64, String)>,
}

impl Scale {
    fn new(highest: f64, log: bool) -> Scale {
        let highest = if highest > 0.0 { highest } else { 1.0 };
        if !log {
            let step = optimize(0.0, 1.06 * highest, 6).3;
            let steps = (1.04 * highest / step).ceil().max(2.0) as usize;
            let every = if steps > 7 { 2 } else { 1 };
            let at = |i: usize| (i as f64 / steps as f64, tick(i as f64 * step, step));
            let ticks = (0..=steps).step_by(every).map(at).collect();
            let end = steps as f64 * step;
            return Scale { log, end, ticks };
        }
        let end = (1.0 + 1.15 * highest).log10().max(0.35);
        let mut ticks = vec![(0.0, "0".to_string())];
        let decades = (0..).map(|n| 10f64.powi(n));
        for value in decades.flat_map(|decade| [0.5, 1.0, 2.0].map(|digit| digit * decade)) {
            let height = (1.0 + value).log10() / end;
            if height > 1.0 {
                break;
            }
            if height - ticks[ticks.len() - 1].0 >= 0.14 {
                ticks.push((height, tick(value, value)));
            }
        }
        Scale { log, end, ticks }
    }

    fn height(&self, value: f64) -> f64 {
        match self.log {
            true => (1.0 + value).log10() / self.end,
            false => value / self.end,
        }
    }
}

/// An axis number with the decimals that its step needs.
fn tick(value: f64, step: f64) -> String {
    let (unit, letter) = match value {
        v if v >= 1e6 => (1e6, "M"),
        v if v >= 1e4 => (1e3, "k"),
        _ => (1.0, ""),
    };
    let decimals = (-(step / unit).log10()).ceil().max(0.0) as usize;
    let mut digits = format!("{:.decimals$}", value / unit);
    if decimals > 0 {
        digits = digits.trim_end_matches('0').trim_end_matches('.').into();
    }
    digits + letter
}

/// A yield to read: one decimal from 10 on, two below, and two digits for tiny ones.
fn number(value: f64) -> String {
    let decimals = match value.abs() {
        v if v >= 1e4 || v == 0.0 => 0,
        v if v >= 10.0 => 1,
        v if v >= 0.1 => 2,
        v => (1.0 - v.log10().floor()) as usize,
    };
    format!("{value:.decimals$}").replace('-', "−")
}

/// Luminosity and energy, e.g. `137.6 fb⁻¹ (13 TeV)`, or the names of the eras when one has no
/// luminosity. The page writes the same (`eraText` in data.js).
fn era_text(run: &Run) -> String {
    let mut sums: Vec<(Option<f64>, f64)> = Vec::new();
    for era in &run.eras {
        let Some(lumi) = era.lumi_fb else {
            let labels: Vec<_> = run.eras.iter().map(|era| era.label.as_str()).collect();
            return labels.join(" + ");
        };
        match sums.iter_mut().find(|(tev, _)| *tev == era.energy_tev) {
            Some((_, sum)) => *sum += lumi,
            None => sums.push((era.energy_tev, lumi)),
        }
    }
    // 4.25 lies in the middle, where Rust and JavaScript round to different sides. A hair more decides it.
    let words = |(tev, lumi): &(Option<f64>, f64)| match (tev, lumi + 1e-9) {
        (Some(tev), lumi) => format!("{lumi:.1} fb⁻¹ ({tev} TeV)"),
        (None, lumi) => format!("{lumi:.1} fb⁻¹"),
    };
    sums.iter().map(words).collect::<Vec<_>>().join(" + ")
}

// ---------------------------------------------------------------- the camera

type Point = (f64, f64);

/// A camera far away. Floor and bars live in a box from 0 to 1 in x (columns), y (rows) and z
/// (height). From far away every edge of the box has one direction and length on the canvas, so a
/// point is the origin plus a part of each edge.
struct Projection {
    origin: Point,
    x: Point,
    y: Point,
    z: Point,
    /// The corner of the floor behind the bars, where the two walls meet, and the one in front.
    /// Both are 0 or 1 in x and y.
    back: Point,
    front: Point,
}

impl Projection {
    /// The box turned and tilted by `camera`, as large as the rectangle at `corner` allows.
    fn new(camera: Camera, floor: (usize, usize), corner: Point, size: Point) -> Projection {
        let (sin, cos) = camera.yaw.to_radians().sin_cos();
        let (rise, upright) = camera.pitch.clamp(5.0, 85.0).to_radians().sin_cos();
        let long = (floor.0 as f64 / floor.1 as f64).clamp(0.62, 1.6).sqrt();
        let x = (long * cos, -long * sin * rise);
        let y = (-sin / long, -cos * rise / long);
        let z = (0.0, -0.72 * upright);

        let (width, height) = (x.0.abs() + y.0.abs(), x.1.abs() + y.1.abs() + z.1.abs());
        let scale = (size.0 / width).min(size.1 / height);
        let scaled = |edge: Point| (scale * edge.0, scale * edge.1);
        let (x, y, z) = (scaled(x), scaled(y), scaled(z));
        // edges that run left or up start on the other side of the rectangle
        let start = |edges: [f64; 3], corner: f64, size: f64| {
            let length: f64 = edges.iter().map(|e| e.abs()).sum();
            let before: f64 = edges.iter().map(|e| e.min(0.0)).sum();
            corner + 0.5 * (size - length) - before
        };
        let left = start([x.0, y.0, z.0], corner.0, size.0);
        let top = start([x.1, y.1, z.1], corner.1, size.1);
        let back = (f64::from(sin > 0.0), f64::from(cos > 0.0));
        Projection {
            origin: (left, top),
            x,
            y,
            z,
            back,
            front: (1.0 - back.0, 1.0 - back.1),
        }
    }

    fn at(&self, x: f64, y: f64, z: f64) -> Point {
        (
            self.origin.0 + x * self.x.0 + y * self.y.0 + z * self.z.0,
            self.origin.1 + x * self.x.1 + y * self.y.1 + z * self.z.1,
        )
    }

    /// All cells as (column, row), the far ones first.
    fn back_to_front(&self, (columns, rows): (usize, usize)) -> Vec<(usize, usize)> {
        let far = |i: usize, n: usize, back: f64| if back > 0.0 { n - 1 - i } else { i };
        let (back_x, back_y) = self.back;
        let cells = (0..columns).flat_map(|x| (0..rows).map(move |y| (x, y)));
        cells
            .map(|(x, y)| (far(x, columns, back_x), far(y, rows, back_y)))
            .collect()
    }
}

// ---------------------------------------------------------------- painting

/// Stamp, title and luminosity above the panels.
fn header(c: &mut Canvas, run: &Run, title: &str) {
    let line = 36.0;
    let (mut left, right) = (PANELS[0] + 2.0, PANELS[1] + PANEL - 2.0);
    let status = run.experiment.as_ref().and(run.status.as_ref());
    for (word, font) in [(run.experiment.as_ref(), BOLD), (status, ITALIC)] {
        let Some(word) = word else { continue };
        let style = Style(21.0, font, INK);
        let word = fit(word, 260.0, style);
        text(c, &word, (left, line), 11, style);
        left += width(&word, style) + 6.0;
    }
    let small = Style(16.0, REGULAR, MUTED);
    let eras = fit(&era_text(run), 420.0, small);
    text(c, &eras, (right, line), 31, small);
    let middle = 0.5 * WIDTH;
    let room = 2.0 * (middle - left).min(right - width(&eras, small) - middle) - 40.0;
    let large = Style(17.5, BOLD, INK);
    text(c, &fit(title, room, large), (middle, line), 21, large);
    let rule = Stroke::solid(GRID, 1.0);
    c.line(PANELS[0], 54.0, PANELS[1] + PANEL, 54.0, &rule);
}

/// An empty panel with its title on the left and its sum on the right.
fn frame(c: &mut Canvas, left: f64, color: Option<Color>, title: &str, sum: &str) {
    let (height, below) = (BOTTOM - TOP, TOP + STRIP);
    let (white, pale) = (Some(Color::WHITE), Some(PALE));
    c.rounded_rect(left, TOP, PANEL, height, 6.0, white, 1.0, None);
    c.rounded_rect(left, TOP, PANEL, STRIP, 6.0, pale, 1.0, None);
    c.rect(left, below - 6.0, PANEL, 6.0, pale, None);
    c.line(left, below, left + PANEL, below, &Stroke::solid(GRID, 1.0));
    let border = Stroke::solid(BORDER, 1.0);
    c.rounded_rect(left, TOP, PANEL, height, 6.0, None, 0.0, Some(&border));

    let middle = TOP + 0.5 * STRIP;
    let (heading, small) = (Style(14.0, BOLD, INK), Style(12.5, REGULAR, MUTED));
    let (mut x, right) = (left + 14.0, left + PANEL - 14.0);
    if let Some(color) = color {
        swatch(c, x, middle - 7.0, 13.0, color);
        x += 20.0;
    }
    let sum = plain(sum);
    text(c, &sum, (right, middle), 32, small);
    let room = right - width(&sum, small) - 20.0 - x;
    text(c, &fit(title, room, heading), (x, middle), 12, heading);
}

fn swatch(c: &mut Canvas, x: f64, y: f64, size: f64, color: Color) {
    let outline = Stroke::solid(OUTLINE, 0.7);
    c.rect(x, y, size, size, Some(color), Some(&outline));
}

/// One 3D chart inside the panel at `left`.
fn chart(c: &mut Canvas, left: f64, floor: &Floor, bars: &[Bar], scale: &Scale, camera: Camera) {
    let (columns, rows) = floor.size();
    let corner = (left + 74.0, TOP + STRIP + 14.0);
    let size = (PANEL - 100.0, BOTTOM - 58.0 - corner.1);
    let p = Projection::new(camera, floor.size(), corner, size);
    cage(c, &p, floor.size(), scale);
    // a bar leaves 14% of its cell free on every side
    let sides = |i: usize, n: usize| [0.14, 0.86].map(|side| (i as f64 + side) / n as f64);
    for (column, row) in p.back_to_front(floor.size()) {
        let (x, y) = (sides(column, columns), sides(row, rows));
        let mut start = 0.0;
        for (end, color) in &bars[floor.cell(column, row)] {
            let end = scale.height(*end);
            block(c, &p, x, y, [start, end], *color);
            start = end;
        }
    }

    let (x, y) = p.front;
    let outward = |edge: Point, front: f64| match front > 0.0 {
        true => edge,
        false => (-edge.0, -edge.1),
    };
    let panel = (left, left + PANEL);
    let edge = [p.at(0.0, y, 0.0), p.at(1.0, y, 0.0)];
    floor_axis(c, &floor.columns, edge, outward(p.y, y), panel);
    let edge = [p.at(x, 0.0, 0.0), p.at(x, 1.0, 0.0)];
    floor_axis(c, &floor.rows, edge, outward(p.x, x), panel);
}

/// The three visible faces of a box. The top has the colour of the legend, the left side is
/// darker, the right one darkest.
fn block(c: &mut Canvas, p: &Projection, x: [f64; 2], y: [f64; 2], z: [f64; 2], color: Color) {
    let at = |i: usize, j: usize, k: usize| p.at(x[i], y[j], z[k]);
    let (i, j) = (p.front.0 as usize, p.front.1 as usize);
    let x_side = [at(i, 0, 0), at(i, 1, 0), at(i, 1, 1), at(i, 0, 1)];
    let y_side = [at(0, j, 0), at(1, j, 0), at(1, j, 1), at(0, j, 1)];
    let top = [at(0, 0, 1), at(1, 0, 1), at(1, 1, 1), at(0, 1, 1)];
    let x_is_left = x_side[0].0 + x_side[1].0 <= y_side[0].0 + y_side[1].0;
    let (x_light, y_light) = if x_is_left { (0.85, 0.7) } else { (0.7, 0.85) };
    let outline = StrokeStyle::solid(OUTLINE, 0.7).with_join(LineJoin::Round);
    let Color(r, g, b) = color;
    for (face, light) in [(x_side, x_light), (y_side, y_light), (top, 1.0)] {
        c.fill(&face, Color(light * r, light * g, light * b));
        c.polygon_styled(&face, outline.clone());
    }
}

/// The floor, the two walls behind the bars, grid lines, and the height axis.
fn cage(c: &mut Canvas, p: &Projection, (columns, rows): (usize, usize), scale: &Scale) {
    let (b, f) = (p.back, p.front);
    let share = |i: usize, n: usize| i as f64 / n as f64;
    for i in 0..columns {
        let (x0, x1) = (share(i, columns), share(i + 1, columns));
        let at = |x: f64, y: f64| p.at(x, y, 0.0);
        let band = [at(x0, 0.0), at(x1, 0.0), at(x1, 1.0), at(x0, 1.0)];
        c.fill(&band, if i % 2 == 0 { PALE } else { BAND });
    }
    // a line along both walls at the height z
    let around = |z: f64| [p.at(b.0, f.1, z), p.at(b.0, b.1, z), p.at(f.0, b.1, z)];
    let (low, high) = (around(0.0), around(1.0));
    for end in [0, 2] {
        c.fill(&[low[1], low[end], high[end], high[1]], WALL);
    }

    // every line runs over the floor and on up the wall
    let grid = Stroke::solid(GRID, 0.85);
    for x in (1..columns).map(|i| share(i, columns)) {
        let line = [p.at(x, f.1, 0.0), p.at(x, b.1, 0.0), p.at(x, b.1, 1.0)];
        c.polyline(&line, &grid);
    }
    for y in (1..rows).map(|i| share(i, rows)) {
        let line = [p.at(f.0, y, 0.0), p.at(b.0, y, 0.0), p.at(b.0, y, 1.0)];
        c.polyline(&line, &grid);
    }
    for (z, _) in &scale.ticks {
        c.polyline(&around(*z), &grid);
    }
    let edge = Stroke::solid(EDGE, 1.0);
    c.polyline(&low, &edge);
    c.polyline(&high, &edge);
    for (low, high) in low.iter().zip(high) {
        c.line(low.0, low.1, high.0, high.1, &edge);
    }
    let axis = Stroke::solid(MUTED, 1.25);
    c.polyline(&[low[0], p.at(f.0, f.1, 0.0), low[2]], &axis);

    // the height axis stands on the left corner of the floor
    let (x, foot) = if low[0].0 < low[2].0 { low[0] } else { low[2] };
    c.line(x, foot, x, foot + p.z.1, &axis);
    let (style, mark) = (Style(11.5, REGULAR, DARK), Stroke::solid(MUTED, 1.0));
    let mut widest = 0.0f64;
    for (z, label) in &scale.ticks {
        let y = foot + z * p.z.1;
        c.line(x, y, x - 6.0, y, &mark);
        // the lowest label moves up, away from the labels along the floor
        let up = if *z == 0.0 { 4.5 } else { 0.0 };
        text(c, label, (x - 10.5, y - up), 32, style);
        widest = widest.max(width(label, style));
    }
    let title = match scale.log {
        true => "Yield  [log_{10}(1 + y)]",
        false => "Yield",
    };
    let at = (x - 24.5 - widest, foot + 0.5 * p.z.1);
    Latex::new(title, at.0, at.1, 12.0 / HEIGHT, REGULAR, 22)
        .angle(90.0)
        .color(OUTLINE)
        .draw(c, &PAD);
}

/// Labels and title along a front edge of the floor. `outward` leads away from the chart, `panel`
/// is the left and right limit for texts.
fn floor_axis(c: &mut Canvas, axis: &Axis, edge: [Point; 2], outward: Point, panel: Point) {
    if axis.title.is_empty() {
        return;
    }
    let [start, end] = edge;
    let along = (end.0 - start.0, end.1 - start.1);
    let at = |share: f64| (start.0 + share * along.0, start.1 + share * along.1);
    let length = outward.0.hypot(outward.1);
    let out = (outward.0 / length, outward.1 / length);
    let align = match out.0 {
        x if x > 0.22 => 12,
        x if x < -0.22 => 32,
        _ => 23,
    };

    let n = axis.labels.len() as f64;
    let style = Style(if n <= 8.0 { 10.5 } else { 9.5 }, REGULAR, DARK);
    let widths = axis.labels.iter().map(|label| width(&plain(label), style));
    let widest = widths.fold(0.0, f64::max);
    // two written labels must differ enough in height or sideways, else only every second (third,
    // ...) is written
    let apart = (1.25 * style.0 / along.1.abs()).min((widest + 8.0) / along.0.abs());
    let every = (apart * n).ceil().max(1.0) as usize;
    let line = Stroke::solid(MUTED, 1.0);
    let mut lowest = 0.0f64;
    for (i, label) in axis.labels.iter().enumerate() {
        let (x, y) = at((i as f64 + 0.5) / n);
        let written = i % every == 0;
        let mark = if written { 6.0 } else { 2.5 };
        c.line(x, y, x + mark * out.0, y + mark * out.1, &line);
        if written {
            let (x, y) = (x + 14.5 * out.0, y + 14.5 * out.1 + 5.0);
            let room = match align {
                12 => panel.1 - x,
                32 => x - panel.0,
                _ => 2.0 * (panel.1 - x).min(x - panel.0),
            };
            text(c, &fit(label, room - 16.0, style), (x, y), align, style);
            lowest = lowest.max(y);
        }
    }

    let style = Style(11.5, REGULAR, INK);
    let title = fit(&axis.title, 300.0, style);
    let half = 0.5 * width(&title, style) + 8.0;
    let middle = at(0.5);
    // beside a steep edge the title must not run into the chart
    let front = if start.1 > end.1 { start.0 } else { end.0 };
    let x = middle.0 + 46.0 * out.0;
    let x = match align {
        12 => x.max(front + half),
        32 => x.min(front - half),
        _ => x,
    };
    let x = x.clamp(panel.0 + half, panel.1 - half);
    let y = middle.1 + 40.0 * out.1;
    let y = y.max(lowest + 17.0).min(BOTTOM - 10.0);
    text(c, &title, (x, y), 22, style);
}

/// All entries in centred rows below the panels; a thin line sets the signal apart.
fn legend(c: &mut Canvas, sides: &[Option<Side>; 2]) {
    /// Colour, text and width.
    type Entry = (Color, String, f64);
    let style = Style(12.0, REGULAR, OUTLINE);
    let (indent, gap) = (18.0, 22.0);
    let width_of = |row: &[Entry]| row.iter().map(|entry| entry.2 + gap).sum::<f64>() - gap;
    let mut rows: Vec<Vec<Entry>> = Vec::new();
    for (color, label) in sides.iter().flatten().flat_map(|side| &side.legend) {
        let label = fit(label, 260.0, style);
        let wide = indent + width(&label, style);
        let entry = (*color, label, wide);
        match rows.last_mut() {
            Some(row) if width_of(row) + gap + wide <= WIDTH - 60.0 => row.push(entry),
            _ => rows.push(vec![entry]),
        }
    }
    let spacing = (60.0 / rows.len() as f64).min(26.0);
    let mut y = 0.5 * (BOTTOM + HEIGHT - spacing * (rows.len() as f64 - 1.0));
    let mut after_signal = sides[0].is_some();
    for row in rows {
        let mut x = 0.5 * (WIDTH - width_of(&row));
        for (color, label, wide) in row {
            swatch(c, x, y - 6.0, 12.0, color);
            text(c, &label, (x + indent, y + 4.3), 11, style);
            x += wide + gap;
            if std::mem::take(&mut after_signal) {
                let x = x - 0.5 * gap;
                c.line(x, y - 8.0, x, y + 8.0, &Stroke::solid(BORDER, 1.2));
            }
        }
        y += spacing;
    }
}

// ---------------------------------------------------------------- text

const PAD: Pad = Pad {
    height: HEIGHT,
    ttf_height: HEIGHT,
};
const REGULAR: u16 = 42;
const ITALIC: u16 = 52;
const BOLD: u16 = 62;

/// Size in pixels, font number and colour.
#[derive(Clone, Copy)]
struct Style(f64, u16, Color);

/// Write `markup`. The tens of `align` mean left, centre, right (1, 2, 3), the units baseline,
/// middle, top.
fn text(c: &mut Canvas, markup: &str, at: Point, align: u8, Style(size, font, color): Style) {
    let text = Latex::new(markup, at.0, at.1, size / HEIGHT, font, align);
    text.color(color).draw(c, &PAD);
}

fn width(markup: &str, Style(size, font, _): Style) -> f64 {
    let text = Latex::new(markup, 0.0, 0.0, size / HEIGHT, font, 11);
    text.size(&PAD).width
}

/// `text` as markup, cut with "…" where it is wider than `room` pixels.
fn fit(text: &str, room: f64, style: Style) -> String {
    let all = text.chars().count();
    let cut = |keep: usize| {
        if keep == all {
            return plain(text);
        }
        let start: String = text.chars().take(keep).collect();
        plain(&format!("{}…", start.trim_end()))
    };
    // Counting down from the end of a text of many pages would take hours, so the count starts at
    // twice a length that is too wide.
    let mut long = 64;
    while long < all && width(&cut(long), style) <= room {
        long *= 2;
    }
    let mut keep = all.min(2 * long);
    while keep > 1 && width(&cut(keep), style) > room {
        keep -= 1;
    }
    cut(keep)
}

/// Markup that shows exactly `text`. An empty group behind `#`, `^`, `_` and `{` takes their
/// meaning away. Raised and lowered characters, bars and tildes over letters become markup,
/// because the fonts do not have them all.
fn plain(text: &str) -> String {
    const RAISED: (&str, &str) = ("⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿ", "0123456789+−=()n");
    const LOWERED: (&str, &str) = ("₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎", "0123456789+−=()");
    const ACCENTS: [(char, &str); 4] = [
        ('\u{303}', "#tilde"),
        ('\u{304}', "#bar"),
        ('\u{305}', "#bar"),
        ('\u{20D7}', "#vec"),
    ];
    let find = |c: char, (from, to): (&str, &str)| {
        let place = from.chars().position(|f| f == c)?;
        to.chars().nth(place)
    };

    let mut out = String::new();
    let mut script = "";
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let (opening, shown) = match (find(c, RAISED), find(c, LOWERED)) {
            (Some(up), _) => ("^{", up),
            (_, Some(down)) => ("_{", down),
            _ => ("", c),
        };
        if opening != script {
            out += if script.is_empty() { "" } else { "}" };
            out += opening;
            script = opening;
        }
        let next = chars.peek().copied().unwrap_or_default();
        match ACCENTS.iter().find(|accent| accent.0 == next) {
            Some((_, accent)) => {
                chars.next();
                out += &format!("{accent}{{{shown}}}");
            }
            None => out.push(shown),
        }
        if "#^_{".contains(shown) {
            out += "#mbox{}";
        }
    }
    out + if script.is_empty() { "" } else { "}" }
}

fn color(hex: &str) -> Color {
    Color::hex(hex).unwrap_or(INK)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::contract::{read, Bin, Dimension, Era};
    use super::*;

    fn example(name: &str) -> Run {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        read(&root.join("docs/examples/inputs/yields_report").join(name)).unwrap()
    }

    /// The texts of a figure without tags.
    fn words(c: &Canvas) -> String {
        let svg = c.svg();
        let texts = svg.split('<').filter_map(|tag| tag.split_once('>'));
        texts.map(|(_, text)| text.trim_matches('\n')).collect()
    }

    #[test]
    fn the_camera_keeps_shapes_and_paints_far_cells_first() {
        for yaw in [0.0, 38.0, 90.0, 125.0, 215.0, 315.0] {
            let camera = Camera { yaw, pitch: 28.0 };
            let p = Projection::new(camera, (4, 6), (40.0, 80.0), (580.0, 400.0));
            // seen from far away, a cube turned any way has rows of equal length at right angles
            let long = (4.0f64 / 6.0).sqrt();
            let (x, y) = ((p.x.0 / long, p.x.1 / long), (p.y.0 * long, p.y.1 * long));
            let z = p.z.1 / 0.72;
            let across = x.0 * x.0 + y.0 * y.0;
            let upright = x.1 * x.1 + y.1 * y.1 + z * z;
            assert!((across - upright).abs() < 1e-9 * across, "yaw {yaw}");
            assert!((x.0 * x.1 + y.0 * y.1).abs() < 1e-9 * across, "yaw {yaw}");
            for corner in 0..8 {
                let bit = |i: i32| f64::from(corner >> i & 1);
                let (x, y) = p.at(bit(0), bit(1), bit(2));
                let inside = (39.9..620.1).contains(&x) && (79.9..480.1).contains(&y);
                assert!(inside, "yaw {yaw}: {x}, {y}");
            }
            // nearer places on the floor lie lower on the canvas
            let height = |cell: &(usize, usize)| {
                let (x, y) = ((cell.0 as f64 + 0.5) / 4.0, (cell.1 as f64 + 0.5) / 6.0);
                p.at(x, y, 0.0).1
            };
            let order = p.back_to_front((4, 6));
            assert_eq!(order.len(), 24);
            for (i, cell) in order.iter().enumerate() {
                let mut later = order[i..].iter();
                let behind = later.find(|other| {
                    let in_line = other.0 == cell.0 || other.1 == cell.1;
                    in_line && height(other) < height(cell) - 1e-9
                });
                assert_eq!(behind, None, "yaw {yaw}: painted after {cell:?}");
            }
        }
    }

    #[test]
    fn bars_end_at_the_true_sum() {
        let ends = |parts: &[f64]| -> Vec<f64> {
            let pieces = bar(parts, &[INK; 3]);
            pieces.iter().map(|piece| piece.0).collect()
        };
        assert_eq!(ends(&[3.0, 0.0, 2.0]), [3.0, 5.0]);
        assert_eq!(ends(&[3.0, -1.0, 1.0]), [2.25, 3.0]);
        assert!(ends(&[1.0, -2.0, 0.5]).is_empty());
    }

    #[test]
    fn sums_are_the_sums_of_the_file() {
        let run = example("tight");
        let table = &run.background;
        // the main bins of a region with a cut on the flavour, and of one without
        for (region, bins) in [("2ℓ", ["2l_ee", "2l_mm"]), ("3ℓ", ["3l_met", "3l_met"])] {
            let (mut all, mut fake) = (0.0, 0.0);
            for ((bin, source), value) in table.bin.iter().zip(&table.source).zip(&table.value) {
                let key = &run.bins[*bin as usize].key;
                if bins.iter().any(|start| key.starts_with(start)) {
                    all += value;
                    fake += if *source == 1 { *value } else { 0.0 };
                }
            }
            let options = page::Options {
                show: vec![("region".into(), region.into())],
                ..Default::default()
            };
            let words = words(&figure(&run, &options, Camera::default()).unwrap());
            let share = 100.0 * fake / all;
            let expected = format!("Σ = {all:.1}, {share:.1}% fake  [By Process]");
            assert!(words.contains(&expected), "{expected} is not in {words}");
        }
    }

    #[test]
    fn a_part_without_main_bins_shows_its_control_bins() {
        let run = example("tight");
        let part = |start: Vec<(usize, usize)>| {
            let view = View {
                start,
                ..run.view.clone()
            };
            (shown_part(&run, &view), shown_bins(&run, &view).len())
        };
        assert_eq!(part(vec![]), ("All main bins".into(), 8));
        assert_eq!(part(vec![(0, 0)]), ("2ℓ".into(), 6));
        assert_eq!(part(vec![(2, 5)]), ("pTmiss 300–∞".into(), 2));
        let control = "pTmiss 150–∞ b-tagged sidebands";
        assert_eq!(part(vec![(2, 2)]), (control.into(), 2));
    }

    #[test]
    fn any_dimension_can_be_an_edge_of_the_floor() {
        let run = example("current");
        let edges = |rows: usize, columns: Option<usize>| {
            let view = View {
                rows,
                columns,
                ..View::default()
            };
            let floor = Floor::new(&run, &view);
            let words = |axis: Axis| format!("{}: {}", axis.title, axis.labels.join(", "));
            [words(floor.columns), words(floor.rows)]
        };
        let flavour_region = ["Flavour: any Flavour, ee, μμ", "Region: 2ℓ, 3ℓ"];
        assert_eq!(edges(0, Some(1)), flavour_region);
        let met = "pTmiss [GeV]: 150–200, 150–250, 200–300, 250–∞, 300–∞";
        assert_eq!(edges(2, None), [met, ": "]);
    }

    #[test]
    fn axis_numbers_are_round_and_short() {
        let ticks = |highest: f64, log: bool| {
            let ticks = Scale::new(highest, log).ticks.into_iter();
            ticks.map(|tick| tick.1).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(ticks(9.6, false), "0 2 4 6 8 10");
        assert_eq!(ticks(2.3, false), "0 0.5 1 1.5 2 2.5");
        assert_eq!(ticks(0.00003, false), "0 0.00001 0.00002 0.00003 0.00004");
        assert_eq!(ticks(61_000.0, false), "0 20k 40k 60k 80k");
        assert_eq!(ticks(0.0, false), "0 0.2 0.4 0.6 0.8 1 1.2");
        assert_eq!(ticks(300.0, true), "0 2 10 50 200");
        assert_eq!(number(0.0), "0");
        assert_eq!(number(12345.6), "12346");
        assert_eq!(number(45.67), "45.7");
        assert_eq!(number(-1.234), "−1.23");
        assert_eq!(number(0.00346), "0.0035");
    }

    #[test]
    fn bars_are_as_high_as_the_axis_says() {
        for (highest, log) in [(9.6, false), (300.0, true)] {
            let scale = Scale::new(highest, log);
            assert!(scale.height(highest) <= 1.0);
            for (height, text) in &scale.ticks {
                let value: f64 = text.parse().unwrap();
                let apart = (scale.height(value) - height).abs();
                assert!(apart < 1e-12, "{text}, log {log}");
            }
        }
    }

    /// In the first part of the example every cell holds one bin.
    #[test]
    fn every_piece_of_a_bar_is_a_sum_of_the_file() {
        let run = example("current");
        let floor = Floor::new(&run, &run.view);
        let (side, table) = (background_side(&run, &floor, false), &run.background);
        for (b, cell) in floor.cell_of.iter().enumerate() {
            let Some(cell) = cell else { continue };
            let mut end = 0.0;
            for (p, process) in run.processes.iter().enumerate() {
                for i in 0..table.value.len() {
                    if (table.bin[i] as usize, table.process[i] as usize) == (b, p) {
                        end += table.value[i];
                    }
                }
                let (upper, shown) = side.bars[*cell][p];
                let place = format!("{}, {}", run.bins[b].key, process.key);
                assert!((upper - end).abs() < 1e-9 * end, "{place}");
                assert!(shown == color(&process.color), "{place}");
            }
        }
    }

    #[test]
    fn eras_with_one_energy_are_added() {
        let era = |label: &str, lumi_fb, energy_tev| Era {
            key: label.into(),
            label: label.into(),
            lumi_fb,
            energy_tev,
        };
        let mut run = Run {
            eras: vec![
                era("a", Some(100.0), Some(13.0)),
                era("b", Some(37.62), Some(13.0)),
                era("c", Some(62.4), Some(13.6)),
            ],
            ..Default::default()
        };
        assert_eq!(era_text(&run), "137.6 fb⁻¹ (13 TeV) + 62.4 fb⁻¹ (13.6 TeV)");
        run.eras[0].energy_tev = None;
        run.eras[1].energy_tev = None;
        assert_eq!(era_text(&run), "137.6 fb⁻¹ + 62.4 fb⁻¹ (13.6 TeV)");
        run.eras[1].lumi_fb = None;
        assert_eq!(era_text(&run), "a + b + c");
        for (sum, text) in [(4.25, "4.3"), (4.75, "4.8"), (4.2, "4.2")] {
            run.eras = vec![era("a", Some(sum), None)];
            assert_eq!(era_text(&run), format!("{text} fb⁻¹"));
        }
    }

    #[test]
    fn texts_stay_what_they_are() {
        let style = Style(12.0, REGULAR, INK);
        let shown = |markup: &str| {
            let mut c = Canvas::new(WIDTH, HEIGHT, 0.5);
            text(&mut c, &plain(markup), (100.0, 100.0), 11, style);
            words(&c)
        };
        for text in ["x^{2}_{i} {} #mu #", "50% #bf{of} a_b^c", "2ℓ → μμ"] {
            assert_eq!(shown(text), text);
        }
        assert_eq!(shown("A < B & C"), "A &lt; B &amp; C");
        assert_eq!(plain("fb⁻¹ χ̃⁰₁ t̄"), "fb^{−1} #tilde{χ}^{0}_{1} #bar{t}");
        assert_eq!(fit("short", 100.0, style), "short");
        let cut = fit("a label that is much too long", 100.0, style);
        assert!(cut.starts_with("a label") && cut.ends_with('…'), "{cut}");
        assert!(width(&cut, style) <= 100.0);
    }

    #[test]
    fn options_reach_the_figure() {
        let run = example("current");
        let draw = |options: &page::Options| figure(&run, options, Camera::default()).unwrap();
        let plain = draw(&Default::default());
        assert!(plain.to_png(72.0).unwrap().starts_with(b"\x89PNG"));
        let plain = words(&plain);
        for text in ["CMS", "Toy example", "2ℓ  —  Current ID", "W+jets"] {
            assert!(plain.contains(text), "{text}");
        }
        assert!(plain.contains("Signal: Slepton pairs (150, 20)"));
        assert!(plain.contains("pTmiss [GeV]"));
        let other = words(&draw(&page::Options {
            background: Some("source".into()),
            signal: Some("wino_100_5".into()),
            title: Some("My title".into()),
            log_z: true,
            match_z: true,
            ..Default::default()
        }));
        for text in [
            "My title",
            "Wino pairs (100, 5)",
            "log Z, matched",
            "Fake lepton",
        ] {
            assert!(other.contains(text), "{text}");
        }
        // The highest number of the background axis stands on both axes when they are matched.
        let matched = words(&draw(&page::Options {
            match_z: true,
            ..Default::default()
        }));
        let count = |words: &str| words.matches("400").count();
        assert_eq!((count(&plain), count(&matched)), (1, 2));
    }

    #[test]
    fn a_run_may_have_one_dimension_and_no_signals() {
        let bin = |value: usize| Bin {
            key: value.to_string(),
            control: false,
            object: None,
            at: vec![Some(value)],
        };
        let mut run = example("current");
        run.dimensions = vec![Dimension {
            label: "SR".into(),
            values: vec!["A".into(), "B".into()],
            ..Default::default()
        }];
        run.bins = vec![bin(0), bin(1)];
        run.view = View::default();
        run.signals.clear();
        run.background.bin.iter_mut().for_each(|b| *b %= 2);
        let words = words(&figure(&run, &Default::default(), Camera::default()).unwrap());
        assert!(words.contains("This run has no signals"), "{words}");
        assert!(words.contains("All bins  —  Current ID"), "{words}");
    }
}
