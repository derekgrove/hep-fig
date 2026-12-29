//! Styled 2D yield tables with a leading `"Sum"` column, custom row/column labels, optional `R_ISR` brackets,
//! and tight cropped pages.
//!
//! - a 1200x900 base canvas (widened automatically for dense multi-column tables), margins left 0.19, right 0.14,
//!   bottom 0.30, top 0.07, grid in x and y;
//! - a first column `"Sum"`: all bins of the table merged (yields and raw events added with Neumaier compensated
//!   summation, errors in quadrature, each table's formula applied to the merged totals), set off by a thick line;
//! - column labels from the labels file's `bin_labels` (else a short form of the bin name), tilted down by 20
//!   degrees, size 0.022 beyond 6 columns (0.032 up to 6); row labels from `process_labels` (else the process name
//!   without a `_Run2`/`_Run3` suffix), size 0.03 beyond 12 rows (0.035 up to 12);
//! - cell text sized dynamically so numbers never collide across columns;
//! - under the column labels, when the table spans several `R_ISR` bins, one bracket line per run of columns of the
//!   same `R_ISR` with `R_{ISR} lo-hi` under it (`hi` from `risr_upper`, else `lo + 0.1`);
//! - the experiment label at the top left, the table's title (`group_titles`, else its name) at the top right;
//! - the page cropped to the drawing with a 6 pt margin.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::cutflow::{self, Mode, SumRow, Summation, Table, Yields};
use crate::files;
use crate::groups::Groups;
use crate::json::Fields as _;
use crate::plots::{Experiment, NamedPalette};
use crate::render::axis::format_g;
use crate::render::{Canvas, Color, Stroke};
use crate::styles::painter::{f32v, text_width, theme};
use crate::styles::{palette_named, Figure, Preset};

use super::bins::{leading_digits, risr_of, tagged};
use super::cutflow2d::{fit_text_size, frame_width, paint, x_label_bounds, x_label_layout, Look};
use super::{pix, W};

/// The drawing area of a 1200x900 TCanvas.
const H: f64 = 872.0;
const LEFT: f32 = 0.19;
const RIGHT: f32 = 0.14;
const BOTTOM: f32 = 0.30;
const TOP: f32 = 0.07;
/// `pdfcrop --margins`, points.
const CROP_MARGIN: f64 = 6.0;

/// How the tables are labelled (`--labels` JSON file); every map may be empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableLabels {
    /// Row label of a process.
    pub process_labels: HashMap<String, String>,
    /// Column label of a bin.
    pub bin_labels: HashMap<String, String>,
    /// The upper R_ISR edge of a bin, by bin name (or by the lower edge as Python prints it, e.g. "0.8").
    pub risr_upper: HashMap<String, f64>,
    /// Title of a table, by its name.
    pub group_titles: HashMap<String, String>,
    /// Optional custom summary rows inserted into the table.
    pub sum_rows: Vec<SumRow>,
}

impl TableLabels {
    /// From the labels JSON: `{"process_labels": {..}, "bin_labels": {..}, "risr_upper": {..}, "group_titles":
    /// {..}, "sum_rows": [{"name": .., "include": [..], "after": ..}]}`, each optional.
    pub fn from_json(text: &str) -> Result<TableLabels, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        let texts = |key: &str| {
            let text = |x: &Value| x.as_str().map(str::to_string);
            section(&v, key, "a string", text)
        };
        let sum_row = |(i, item): (usize, &Value)| {
            if let Some(spec) = item.as_str() {
                return SumRow::parse(spec);
            }
            if !item.is_object() {
                return Err(format!("sum_rows[{i}]: expected object or string"));
            }
            let name = item
                .str_at("name")
                .ok_or(format!("sum_rows[{i}]: missing string \"name\""))?;
            let include = item.array_at("include").into_iter().flatten();
            Ok(SumRow {
                name: name.to_string(),
                include: include
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect(),
                after: item.str_at("after").map(String::from),
            })
        };
        let sum_rows = v.array_at("sum_rows").into_iter().flatten().enumerate();
        Ok(TableLabels {
            risr_upper: section(&v, "risr_upper", "a number", Value::as_f64)?,
            sum_rows: sum_rows.map(sum_row).collect::<Result<_, _>>()?,
            process_labels: texts("process_labels")?,
            bin_labels: texts("bin_labels")?,
            group_titles: texts("group_titles")?,
        })
    }

    pub fn load(path: &Path) -> Result<TableLabels, String> {
        files::read(path, TableLabels::from_json)
    }
}

/// Parses an optional JSON object at `key` using `read` for every entry, propagating any parse error.
fn section<T>(
    v: &Value,
    key: &str,
    what: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Result<HashMap<String, T>, String> {
    let entries = v
        .field(key)
        .and_then(Value::as_object)
        .into_iter()
        .flatten();
    let entry = |(k, x): (&String, &Value)| {
        let x = read(x).ok_or(format!("{key}.{k}: not {what}"))?;
        Ok((k.clone(), x))
    };
    entries.map(entry).collect()
}

/// The yield tables of every table in `tables` that has bins in `yields`, one figure per table and mode
/// (`<table>_Cutflow2D_<mode>`), tables in name order. `yields` keeps its numbers as given ([`cutflow::load_exact`]);
/// `tables` lists each table's bins (merge rules applied if it has any); `lumi` (fb^-1) is printed in the yield
/// table's colour-axis title as `%g`; `cms_label` is the text at the top left, e.g. `"#bf{CMS} Simulation"`.
pub fn yield_tables(
    yields: &Yields,
    tables: &Groups,
    labels: &TableLabels,
    lumi: f64,
    cms_label: &str,
    modes: &[Mode],
) -> Result<Vec<Figure>, String> {
    yield_tables_with_signals(yields, tables, labels, lumi, cms_label, modes, &[])
}

/// [`yield_tables`] with optional `--signal` wildcard patterns (empty falls back to default signal detection).
pub fn yield_tables_with_signals(
    yields: &Yields,
    tables: &Groups,
    labels: &TableLabels,
    lumi: f64,
    cms_label: &str,
    modes: &[Mode],
    signals: &[String],
) -> Result<Vec<Figure>, String> {
    yield_tables_with_options(yields, tables, labels, lumi, cms_label, modes, signals, &[])
}

/// [`yield_tables`] with explicit `--signal` patterns and extra CLI `--sum-row` specifications
/// (appended to any `labels.sum_rows`).
#[allow(clippy::too_many_arguments)]
pub fn yield_tables_with_options(
    yields: &Yields,
    tables: &Groups,
    labels: &TableLabels,
    lumi: f64,
    cms_label: &str,
    modes: &[Mode],
    signals: &[String],
    extra_sum_rows: &[SumRow],
) -> Result<Vec<Figure>, String> {
    yield_tables_with_preset(
        yields,
        tables,
        labels,
        lumi,
        cms_label,
        modes,
        signals,
        extra_sum_rows,
        Preset::Ku,
        None,
        None,
    )
}

/// [`yield_tables_with_options`] with explicit [`Preset`], [`Experiment`] theme, and optional colour palette.
///
/// Under [`Preset::Generic`], tables adopt the active experiment's font and stamp, switch from `kBird` +
/// hardcoded red text to a perceptually uniform palette (`viridis` by default) with automatic white/black
/// cell text contrast, and disable KU-specific bin-name heuristics (`M_perp`/`SJlt`/`R_ISR` brackets).
#[allow(clippy::too_many_arguments)]
pub fn yield_tables_with_preset(
    yields: &Yields,
    tables: &Groups,
    labels: &TableLabels,
    lumi: f64,
    cms_label: &str,
    modes: &[Mode],
    signals: &[String],
    extra_sum_rows: &[SumRow],
    preset: Preset,
    experiment: Option<Experiment>,
    palette: Option<&str>,
) -> Result<Vec<Figure>, String> {
    let palette = match palette {
        Some(name) => Some(palette_named(name)?),
        None if preset == Preset::Generic => Some(NamedPalette::Viridis.colors(false)),
        None => None,
    };
    let mut sum_rows = labels.sum_rows.clone();
    sum_rows.extend_from_slice(extra_sum_rows);
    let summation = Summation::Compensated;
    let mut out = Vec::new();
    for g in cutflow::group(yields, tables) {
        let g = g.with_sum(summation);
        for &mode in modes {
            let has_data = yields.has_data;
            let Some(t) = g.table_with_options(mode, has_data, summation, signals, &sum_rows)
            else {
                continue;
            };
            let name = format!("{}_Cutflow2D_{}", file_key(&t.group), mode.name());
            let palette = palette.clone();
            let page = draw_with_preset(&t, labels, lumi, cms_label, preset, experiment, palette)?;
            out.push(Figure {
                name: name.into(),
                pages: vec![page],
            });
        }
    }
    Ok(out)
}

/// [`yield_tables`] written as PDFs into `dir` (`<table>_Cutflow2D_<mode>.pdf`); returns the files.
pub fn write_yield_tables(
    dir: &Path,
    yields: &Yields,
    tables: &Groups,
    labels: &TableLabels,
    lumi: f64,
    cms_label: &str,
    modes: &[Mode],
) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for f in yield_tables(yields, tables, labels, lumi, cms_label, modes)? {
        let path = dir.join(f.name.with_extension("pdf"));
        f.pages[0].save(&path, 200.0)?;
        files.push(path);
    }
    Ok(files)
}

/// The table's filename key (spaces and slashes replaced with `_`).
fn file_key(group: &str) -> String {
    group.replace([' ', '/'], "_")
}

#[cfg(test)]
fn draw(t: &Table, labels: &TableLabels, lumi: f64, cms_label: &str) -> Result<Canvas, String> {
    draw_with_preset(t, labels, lumi, cms_label, Preset::Ku, None, None)
}

fn draw_with_preset(
    t: &Table,
    labels: &TableLabels,
    lumi: f64,
    cms_label: &str,
    preset: Preset,
    experiment: Option<Experiment>,
    palette: Option<Vec<Color>>,
) -> Result<Canvas, String> {
    let is_generic = preset == Preset::Generic;
    let font = theme(preset, experiment).font;
    let (nx, ny) = (t.bins.len(), t.rows.len());
    let wide = nx > 6;
    let column = |b: &String| match labels.bin_labels.get(b) {
        _ if b == "Sum" => "#bf{Sum}".to_string(),
        Some(given) => given.clone(),
        None if is_generic => b.clone(),
        None => short_label(b),
    };
    let row = |name: &String| match labels.process_labels.get(name) {
        Some(given) => given.clone(),
        None if is_generic => name.clone(),
        None => row_label(name),
    };
    let x_labels: Vec<String> = t.bins.iter().map(column).collect();
    let y_labels: Vec<String> = t.rows.iter().map(|r| row(&r.name)).collect();
    let z_title = match t.mode {
        Mode::Yield => format!("N_{{events}}, {} fb^{{-1}}", format_g(lumi, 6)),
        Mode::Raw => "raw MC events".into(),
        Mode::SoB => "S / B".into(),
        Mode::SoverSqrtB => "S / #sqrt{B}".into(),
        Mode::Zbi => "Z_{bi}".into(),
        Mode::Effective => "yield^{2} / err^{2}".into(),
    };
    let left_px = LEFT as f64 * W;
    let mut right_px = RIGHT as f64 * W;
    let (frame_w, columns) = frame_width(nx, W - left_px - right_px);
    let top_px = TOP as f64 * H;
    let frame_h = (1.0 - BOTTOM as f64 - TOP as f64) * H;

    // Nominal cell text size; `paint` shrinks it to fit within cells as needed.
    let by_columns = 0.04 - 0.0016 * columns.saturating_sub(10) as f64;
    let by_height = 0.75 * frame_h / (ny.max(1) as f64 * H);
    let by_width = 0.34 * (frame_w / nx.max(1) as f64) / W;
    let text_size = by_columns.min(by_height).min(by_width).max(0.004);

    let margins = |w: f64, h: f64, right_px: f64| {
        let bottom = (h - top_px - frame_h) / h;
        (left_px / w, right_px / w, bottom, top_px / h)
    };
    let mut w = left_px + frame_w + right_px;
    let mut look = Look {
        canvas: (w, H),
        margins: margins(w, H, right_px),
        x_labels: &x_labels,
        y_labels: &y_labels,
        x_label_size: f32v(if wide { 0.022 } else { 0.032 }),
        y_label_size: f32v(if ny > 12 { 0.03 } else { 0.035 }),
        x_labels_down: true,
        text_size: f32v(text_size),
        z_title: &z_title,
        z_title_size: 0.032,
        z_title_offset: 1.25,
        font,
        palette: palette.as_deref(),
        auto_contrast: is_generic,
    };
    // Expand canvas width and height as needed so tilted column labels and brackets never clip.
    let (x_size, _) = x_label_layout(&look);
    let (labels_right, labels_bottom) = x_label_bounds(&look, x_size);
    if labels_right + 6.0 > w {
        right_px += labels_right + 6.0 - w;
        w = left_px + frame_w + right_px;
    }
    let blocks = if !is_generic || !labels.risr_upper.is_empty() {
        risr_blocks(&t.bins, labels)
    } else {
        Vec::new()
    };
    let bracket_y = if wide { 0.215 } else { 0.19 };
    let bracket_y = ((1.0 - bracket_y) * H).max(labels_bottom + 10.0);
    let needed_h = if blocks.is_empty() {
        labels_bottom + 12.0
    } else {
        bracket_y + 0.03 * H + 24.0
    };
    let h = needed_h.max(H).ceil();
    look.canvas = (w, h);
    look.margins = margins(w, h, right_px);

    let mut p = paint(&look, t)?;
    let f = p.frame;
    let header_y = (1.0 - 0.965) * H;
    p.write(cms_label, f.x0, header_y, 0.04, 11);

    // Place the table title at top-right within the space left by the stamp.
    let key = file_key(&t.group);
    let title = match labels.group_titles.get(&key) {
        Some(given) => given.clone(),
        None => key.replace('_', " "),
    };
    let title = if is_generic {
        title
    } else {
        title
            .replace("PTISR", "p_{T}^{ISR}")
            .replace("RISR", "R_{ISR}")
            .replace("TauSjet p", "TauSjet, p")
            .replace("} R_", "}, R_")
    };
    let long = title.chars().count() >= 16;
    let size = if long { 0.032 } else { 0.04 };
    let x = pix(f.x1 + 0.01 * W);
    let label_end = pix(f.x0) + text_width(cms_label, 0.04, font, &p.text);
    let room = (x - label_end - 12.0).max(40.0);
    let size = fit_text_size(&p.text, [&title[..]], size, font, room, f64::INFINITY);
    p.write(&title, x, header_y, size, 31);

    // a thick line between the Sum column and the bins
    let unit = p.canvas.line_unit();
    if t.bins.first().is_some_and(|b| b == "Sum") {
        let rule = Stroke::solid(Color::BLACK, 3.0 * unit);
        let x = f.px(1.5);
        p.canvas.line(x, f.bottom, x, f.top, &rule);
    }
    // the R_ISR bins under the column labels: a line over each run of columns with the same R_ISR, its range under it
    let column = (f.x1 - f.x0) / nx as f64;
    let inset = (0.004 * W).min(0.15 * column);
    let rule = Stroke::solid(Color::BLACK, 2.0 * unit);
    for (first, last, label) in blocks {
        let x0 = f.x0 + (first - 1) as f64 * column;
        let x1 = f.x0 + last as f64 * column;
        p.canvas
            .line(x0 + inset, bracket_y, x1 - inset, bracket_y, &rule);
        let room = (x1 - x0 - 4.0).max(16.0);
        let size = fit_text_size(&p.text, [&label[..]], 0.03, font, room, f64::INFINITY);
        p.write(&label, 0.5 * (x0 + x1), bracket_y + 0.03 * H, size, 22);
    }
    p.canvas.crop_to_ink(CROP_MARGIN)?;
    Ok(p.canvas)
}

/// The runs of columns (first, last, counting from 1) whose bins have the same R_ISR, with their labels; none when
/// the table has only one R_ISR. The Sum column belongs to no run.
fn risr_blocks(bins: &[String], labels: &TableLabels) -> Vec<(usize, usize, String)> {
    let columns = (1..).zip(bins).filter(|(_, b)| *b != "Sum");
    let columns: Vec<(usize, f64)> = columns.map(|(i, b)| (i, risr(b))).collect();
    let runs = columns.chunk_by(|a, b| a.1 == b.1);
    if runs.clone().count() < 2 {
        return Vec::new();
    }
    let block = |run: &[(usize, f64)]| {
        let ((first, lower), (last, _)) = (run[0], run[run.len() - 1]);
        let given = labels.risr_upper.get(&bins[first - 1]);
        let upper = given
            .or_else(|| labels.risr_upper.get(&python_str(lower)))
            .copied()
            .unwrap_or_else(|| ((lower + 0.1) * 100.0).round() / 100.0);
        let (lower, upper) = (format_g(lower, 6), format_g(upper, 6));
        (first, last, format!("R_{{ISR}} {lower}-{upper}"))
    };
    runs.map(block).collect()
}

/// A float as Python's `str()` prints it (`0.8`, `1.0`).
fn python_str(v: f64) -> String {
    let s = format!("{v}");
    if s.contains(['.', 'e', 'i', 'N']) {
        s
    } else {
        format!("{s}.0")
    }
}

/// Extracts the `R_ISR` lower edge from a bin name ([`risr_of`] in percent), or `9.99` if absent.
fn risr(b: &str) -> f64 {
    risr_of(b).map_or(9.99, |percent| percent as f64 / 100.0)
}

/// A column label from a bin name: the M-perp range, the S-jet pT cut and the lepton pair, e.g.
/// `Bin_Run2_2L_Gold_1J_Pinc_R80_M0_50_SJlt45_OSSF` gives `M_{⊥} < 50, p_{T}^{SJ} < 45, OSSF`; the name itself when
/// none is found.
fn short_label(b: &str) -> String {
    const PERP: &str = "M_{#font[122]{^}}";
    // Leading digits of `s` immediately followed by `_`.
    fn ended(s: &str) -> Option<&str> {
        let digits = leading_digits(s);
        (!digits.is_empty() && s[digits.len()..].starts_with('_')).then_some(digits)
    }
    let after = |marker: &str| {
        let mut places = b.match_indices(marker);
        places.find_map(|(at, _)| ended(&b[at + marker.len()..]))
    };
    let range = tagged(b, "_M").find_map(|(at, lo)| {
        let rest = &b[at + 2 + lo.len()..];
        Some((lo, ended(rest.strip_prefix('_')?)?))
    });
    let mperp = match range {
        Some(("0", hi)) => Some(format!("{PERP} < {hi}")),
        Some((lo, hi)) => Some(format!("{lo} #leq {PERP} < {hi}")),
        None => after("_Mge")
            .map(|n| format!("{PERP} #geq {n}"))
            .or_else(|| after("_Mlt").map(|n| format!("{PERP} < {n}"))),
    };
    let sjet = b.match_indices("_SJ").find_map(|(at, _)| {
        let rest = &b[at + 3..];
        let (sign, n) = match rest.strip_prefix("lt") {
            Some(n) => ("<", n),
            None => ("#geq", rest.strip_prefix("ge")?),
        };
        Some(format!("p_{{T}}^{{SJ}} {sign} {}", ended(n)?))
    });
    let pairs = [
        ("OS_OF", "OS e#mu"),
        ("OS_emu", "OS e#mu"),
        ("OSSF", "OSSF"),
        ("OS_SF", "OSSF"),
        ("SS", "SS"),
    ];
    let pair = pairs.iter().find(|(token, _)| b.contains(token));
    let pair = pair.map(|(_, label)| label.to_string());
    let parts: Vec<String> = [mperp, sjet, pair].into_iter().flatten().collect();
    if parts.is_empty() {
        b.to_string()
    } else {
        parts.join(", ")
    }
}

/// A row label without a `process_labels` entry: strips a trailing `_Run2` or `_Run3` suffix if present.
fn row_label(p: &str) -> String {
    p.strip_suffix("_Run2")
        .or_else(|| p.strip_suffix("_Run3"))
        .unwrap_or(p)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::super::cutflow2d::MIN_COL_PX;
    use super::*;
    use crate::render::Latex;

    #[test]
    fn bin_name_rules() {
        assert_eq!(risr("Bin_Run2_2L_Gold_0J_P250_R75_M15_OS_ee"), 0.75);
        assert_eq!(risr("Bin_Run2_4L_Gold_R7_22"), 0.7);
        assert_eq!(risr("Bin_Run2_2L_R755_R8_x"), 0.8);
        assert_eq!(risr("Bin_Run2_2L"), 9.99);
        let perp = "M_{#font[122]{^}}";
        assert_eq!(
            short_label("Bin_Run2_2L_Gold_1J_Pinc_R80_M0_50_SJlt45_OSSF_TauSjet"),
            format!("{perp} < 50, p_{{T}}^{{SJ}} < 45, OSSF")
        );
        assert_eq!(
            short_label("Bin_Run2_2L_R80_M10_50_SJge45_OS_OF"),
            format!("10 #leq {perp} < 50, p_{{T}}^{{SJ}} #geq 45, OS e#mu")
        );
        assert_eq!(
            short_label("Bin_Run2_2L_Gold_R80_Mge50_SS"),
            "M_{#font[122]{^}} #geq 50, SS"
        );
        assert_eq!(
            short_label("Bin_Run2_2L_Gold_R80_Mlt7_x"),
            "M_{#font[122]{^}} < 7"
        );
        assert_eq!(short_label("Bin_X"), "Bin_X");
        assert_eq!(python_str(0.8), "0.8");
        assert_eq!(python_str(1.0), "1.0");
    }

    #[test]
    fn row_labels() {
        assert_eq!(row_label("top_Run3"), "top");
        assert_eq!(row_label("boson_Run2"), "boson");
        assert_eq!(row_label("sig_m300"), "sig_m300");
    }

    #[test]
    fn risr_runs() {
        let bins: Vec<String> = ["Sum", "B_R75_a", "B_R75_b", "B_R8_a", "B_R9_a"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut labels = TableLabels::default();
        labels.risr_upper.insert("B_R8_a".into(), 0.9);
        let got = risr_blocks(&bins, &labels);
        let want = [
            (2, 3, "R_{ISR} 0.75-0.85"),
            (4, 4, "R_{ISR} 0.8-0.9"),
            (5, 5, "R_{ISR} 0.9-1"),
        ];
        assert_eq!(got, want.map(|(a, b, s)| (a, b, s.to_string())));
        assert!(risr_blocks(&bins[..3], &labels).is_empty());
    }

    #[test]
    fn python_sums() {
        // Python: sum([0.1] * 10) == 1.0, sum([1e16, 1.0, -1e16]) == 1.0
        assert_eq!(Summation::Compensated.sum([0.1; 10]), 1.0);
        assert_eq!(Summation::Compensated.sum([1e16, 1.0, -1e16]), 1.0);
        assert_ne!(Summation::Plain.sum([0.1; 10]), 1.0);
    }

    #[test]
    fn wide_29_column_yield_table_avoids_cell_and_axis_overlap() {
        use crate::cutflow::{Kind, Row};

        // Emulate 2L1SJ Bronze: "Sum" + 28 bins across 4 R_ISR runs with 8-9 char scientific values
        let mut bins = vec!["Sum".to_string()];
        let mut x_labels = vec!["#bf{Sum}".to_string()];
        for r in [70, 75, 80, 90] {
            for k in 0..7 {
                let b = format!(
                    "Bin_Run2_2L_Bronze_1J_Pinc_R{r}_M{}_{}_SJlt45_OSSF_{k}",
                    k * 10,
                    (k + 1) * 10
                );
                x_labels.push(short_label(&b));
                bins.push(b);
            }
        }
        let nx = bins.len();
        assert_eq!(nx, 29);
        let rows = vec![
            Row {
                name: "Total Bkg".into(),
                kind: Kind::Total,
                values: vec![1123.0; nx],
            },
            Row {
                name: "top_Run2".into(),
                kind: Kind::Background,
                values: vec![-12.3; nx],
            },
            Row {
                name: "fakes_Run2".into(),
                kind: Kind::Background,
                values: vec![-1123.0; nx],
            },
            Row {
                name: "boson_Run2".into(),
                kind: Kind::Background,
                values: vec![0.045; nx],
            },
        ];
        let table = Table {
            group: "2L1SJ Bronze".into(),
            mode: Mode::Yield,
            bins,
            rows,
            z_range: None,
        };
        let labels = TableLabels::default();

        // Render end-to-end and verify clean SVG without NaN/Inf and with all scientific strings present
        let canvas = draw(&table, &labels, 137.93, "#bf{CMS} Simulation").unwrap();
        assert!(
            canvas.width() > W,
            "29-column table must widen past base width {W}, got {}",
            canvas.width()
        );
        let svg = canvas.svg();
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
        assert!(
            svg.contains(">1.12e+03<") && svg.contains(">-1.12e+03<") && svg.contains(">-12.3<")
        );

        // Verify exact glyph bounding-box invariants for the widened table:
        // 1) cell strings strictly narrower than column width; 2) tilted x-labels fit within perpendicular pitch
        let m = |v: f32| v as f64;
        let left_px = m(LEFT) * W;
        let right_px = m(RIGHT) * W;
        let frame_w = (W - left_px - right_px).max(nx as f64 * MIN_COL_PX);
        let w = left_px + frame_w + right_px;
        let bin_px = frame_w / nx as f64;
        let y_labels: Vec<String> = table.rows.iter().map(|r| row_label(&r.name)).collect();
        let look = Look {
            canvas: (w, H),
            margins: (left_px / w, right_px / w, m(BOTTOM), m(TOP)),
            x_labels: &x_labels,
            y_labels: &y_labels,
            x_label_size: m(0.022),
            y_label_size: m(0.035),
            x_labels_down: true,
            text_size: 0.02,
            z_title: "N_{events}",
            z_title_size: 0.032,
            z_title_offset: 1.25,
            font: 42,
            palette: None,
            auto_contrast: false,
        };
        let pad = look.pad();
        let fitted_cell = fit_text_size(
            &pad,
            ["-1.12e+03", "1.12e+03"],
            look.text_size,
            42,
            0.88 * bin_px,
            100.0,
        );
        let cell_w = Latex::new("-1.12e+03", 0.0, 0.0, fitted_cell, 42, 22)
            .size(&pad)
            .width;
        assert!(
            cell_w < bin_px,
            "cell text width {cell_w} must be strictly < column width {bin_px}"
        );

        let (xsize, (angle, align)) = x_label_layout(&look);
        let perp_pitch = bin_px * angle.to_radians().sin().abs();
        let max_xh = x_labels
            .iter()
            .map(|l| {
                Latex::new(l, 0.0, 0.0, xsize, 42, align)
                    .size(&pad)
                    .height()
            })
            .fold(0.0f64, f64::max);
        assert!(
            max_xh < perp_pitch,
            "tilted x-label height {max_xh} must be < perpendicular pitch {perp_pitch}"
        );
    }

    #[test]
    fn standard_6_column_yield_table_keeps_classic_width() {
        use crate::cutflow::{Kind, Row};

        let bins: Vec<String> = ["Sum", "B_R75_a", "B_R75_b", "B_R8_a", "B_R8_b", "B_R9_a"]
            .into_iter()
            .map(String::from)
            .collect();
        let rows = vec![
            Row {
                name: "Total Bkg".into(),
                kind: Kind::Total,
                values: vec![50.0, 10.0, 10.0, 10.0, 10.0, 10.0],
            },
            Row {
                name: "top_Run2".into(),
                kind: Kind::Background,
                values: vec![50.0, 10.0, 10.0, 10.0, 10.0, 10.0],
            },
        ];
        let table = Table {
            group: "Standard".into(),
            mode: Mode::Yield,
            bins,
            rows,
            z_range: None,
        };
        let canvas = draw(
            &table,
            &TableLabels::default(),
            138.0,
            "#bf{CMS} Simulation",
        )
        .unwrap();
        assert_eq!(canvas.width(), W);
    }

    #[test]
    fn generic_yield_table_auto_contrasts_and_isolates_ku_heuristics() {
        use crate::cutflow::{Kind, Row};

        let table = Table {
            group: "SR_PTISR".into(),
            mode: Mode::Yield,
            bins: vec![
                "Sum".into(),
                "Bin_R75_M0_50_OSSF".into(),
                "Bin_R90_M0_50_OSSF".into(),
            ],
            rows: vec![
                Row {
                    name: "Total Bkg".into(),
                    kind: Kind::Total,
                    values: vec![1010.0, 10.0, 1000.0],
                },
                Row {
                    name: "top_Run2".into(),
                    kind: Kind::Background,
                    values: vec![1010.0, 10.0, 1000.0],
                },
            ],
            z_range: None,
        };
        let canvas = draw_with_preset(
            &table,
            &TableLabels::default(),
            140.0,
            "#bf{#it{ATLAS}} Simulation",
            Preset::Generic,
            Some(Experiment::Atlas),
            Some(NamedPalette::Viridis.colors(false)),
        )
        .unwrap();
        let svg = canvas.svg();
        assert!(
            !svg.contains("NaN") && !svg.contains("#ff0000"),
            "Generic table must use auto-contrast, not red"
        );
        assert!(svg.contains(">ATLAS<"));
        assert!(
            svg.contains("fill=\"#ffffff\""),
            "dark viridis cells should get white text"
        );
        // KU bin-name heuristics (R_ISR brackets / M_perp) must stay isolated from Generic preset
        assert!(!svg.contains("R_{ISR}") && svg.contains("Bin_R75_M0_50_OSSF"));
    }
}
