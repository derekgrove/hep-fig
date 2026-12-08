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
use crate::groups::Groups;
use crate::plots::{Experiment, NamedPalette, Theme};
use crate::render::axis::format_g;
use crate::render::{Canvas, Color, Latex, Stroke};
use crate::styles::{Figure, Preset};

use super::cutflow2d::{fit_text_size, paint, x_label_bounds, x_label_layout, Look, MIN_COL_PX};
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
        let section = |key: &str| {
            v.get(key)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default()
        };
        let texts = |key: &str| -> Result<HashMap<String, String>, String> {
            section(key)
                .into_iter()
                .map(|(k, x)| {
                    x.as_str()
                        .map(|s| (k.clone(), s.to_string()))
                        .ok_or(format!("{key}.{k}: not a string"))
                })
                .collect()
        };
        let risr_upper = section("risr_upper")
            .into_iter()
            .map(|(k, x)| {
                x.as_f64()
                    .map(|f| (k.clone(), f))
                    .ok_or(format!("risr_upper.{k}: not a number"))
            })
            .collect::<Result<_, _>>()?;
        let mut sum_rows = Vec::new();
        if let Some(arr) = v.get("sum_rows").and_then(Value::as_array) {
            for (i, item) in arr.iter().enumerate() {
                if let Some(spec) = item.as_str() {
                    sum_rows.push(SumRow::parse(spec)?);
                    continue;
                }
                let obj = item
                    .as_object()
                    .ok_or(format!("sum_rows[{i}]: expected object or string"))?;
                let name = obj
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or(format!("sum_rows[{i}]: missing string \"name\""))?
                    .to_string();
                let include: Vec<String> = obj
                    .get("include")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let after = obj.get("after").and_then(Value::as_str).map(String::from);
                sum_rows.push(SumRow {
                    name,
                    include,
                    after,
                });
            }
        }
        Ok(TableLabels {
            process_labels: texts("process_labels")?,
            bin_labels: texts("bin_labels")?,
            risr_upper,
            group_titles: texts("group_titles")?,
            sum_rows,
        })
    }

    pub fn load(path: &Path) -> Result<TableLabels, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        TableLabels::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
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
    let palette_colors = match palette {
        Some(name) => {
            let (kind, rev) = NamedPalette::parse_strict(name).ok_or_else(|| {
                format!(
                    "unknown --palette '{name}' (available: {}, optionally with _r suffix)",
                    NamedPalette::ALL_NAMES.join(", ")
                )
            })?;
            Some(kind.colors(rev))
        }
        None if preset == Preset::Generic => Some(NamedPalette::Viridis.colors(false)),
        None => None,
    };
    let mut sum_rows = labels.sum_rows.clone();
    sum_rows.extend_from_slice(extra_sum_rows);
    let mut out = Vec::new();
    for g in cutflow::group(yields, tables) {
        let g = g.with_sum(Summation::Compensated);
        for &mode in modes {
            if let Some(t) = g.table_with_options(
                mode,
                yields.has_data,
                Summation::Compensated,
                signals,
                &sum_rows,
            ) {
                let key = file_key(&t.group);
                let name = PathBuf::from(format!("{key}_Cutflow2D_{}", mode.name()));
                let page = draw_with_preset(
                    &t,
                    labels,
                    lumi,
                    cms_label,
                    preset,
                    experiment,
                    palette_colors.clone(),
                )?;
                out.push(Figure {
                    name,
                    pages: vec![page],
                });
            }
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
    let theme = Theme::for_experiment(
        experiment.unwrap_or(Experiment::Cms),
        None,
        None,
        None,
        None,
    );
    let font = if is_generic { theme.font } else { 42 };
    let (nx, ny) = (t.bins.len(), t.rows.len());
    let wide = nx > 6;
    let x_labels: Vec<String> = t
        .bins
        .iter()
        .map(|b| match b.as_str() {
            "Sum" => "#bf{Sum}".to_string(),
            _ => labels.bin_labels.get(b).cloned().unwrap_or_else(|| {
                if is_generic {
                    b.clone()
                } else {
                    short_label(b)
                }
            }),
        })
        .collect();
    let y_labels: Vec<String> = t
        .rows
        .iter()
        .map(|r| {
            labels
                .process_labels
                .get(&r.name)
                .cloned()
                .unwrap_or_else(|| {
                    if is_generic {
                        r.name.clone()
                    } else {
                        row_label(&r.name)
                    }
                })
        })
        .collect();
    let z_title = match t.mode {
        Mode::Yield => format!("N_{{events}}, {} fb^{{-1}}", format_g(lumi, 6)),
        Mode::Raw => "raw MC events".into(),
        Mode::SoB => "S / B".into(),
        Mode::SoverSqrtB => "S / #sqrt{B}".into(),
        Mode::Zbi => "Z_{bi}".into(),
        Mode::Effective => "yield^{2} / err^{2}".into(),
    };
    let m = |v: f32| v as f64;
    let left_px = m(LEFT) * W;
    let mut right_px = m(RIGHT) * W;
    let base_frame_w = W - left_px - right_px;
    // Widen dense tables (beyond ~14 columns) so every column stays at least MIN_COL_PX wide and
    // 8-9 character scientific strings + tilted x-axis labels stay crisp with zero overlap.
    let frame_w = base_frame_w.max(nx as f64 * MIN_COL_PX);
    let col_w = frame_w / nx.max(1) as f64;
    let eff_nx = (base_frame_w / col_w).round().max(1.0) as usize;
    let mut w = left_px + frame_w + right_px;
    let mut h = H;
    let top_px = m(TOP) * H;
    let frame_h = (1.0 - m(BOTTOM) - m(TOP)) * H;

    // Nominal number size from the effective column density and row count (exact cell bounding-box
    // fitting inside `cutflow2d::paint` guarantees no cell text can ever overflow its column).
    let mut ts = 0.04;
    if eff_nx > 10 {
        ts -= 0.0016 * (eff_nx - 10) as f64;
    }
    ts = ts
        .min(0.75 * frame_h / (ny.max(1) as f64 * H))
        .min(0.34 * col_w / W);
    let x_label_size = m(if wide { 0.022 } else { 0.032 });
    let y_label_size = m(if ny > 12 { 0.03 } else { 0.035 });
    let text_size = m(ts.max(0.004) as f32);

    let make_look = |w: f64, h: f64, right_px: f64, pal: Option<Vec<Color>>| Look {
        canvas: (w, h),
        margins: (
            left_px / w,
            right_px / w,
            (h - top_px - frame_h) / h,
            top_px / h,
        ),
        x_labels: &x_labels,
        y_labels: &y_labels,
        x_label_size,
        y_label_size,
        x_labels_down: true,
        text_size,
        z_title: &z_title,
        z_title_size: 0.032,
        z_title_offset: 1.25,
        font,
        palette: pal,
        auto_contrast: is_generic,
    };

    // Check tilted x-axis label bounds so neither the rightmost label clips the canvas edge nor
    // long tilted labels collide with the R_ISR brackets below them.
    let probe = make_look(w, h, right_px, None);
    let (xsize, xangle, xalign) = x_label_layout(&probe, nx);
    let (max_lx, max_ly) = x_label_bounds(&probe, nx, xsize, xangle, xalign);
    if max_lx + 6.0 > w {
        right_px += max_lx + 6.0 - w;
        w = left_px + frame_w + right_px;
    }
    let blocks = if !is_generic || !labels.risr_upper.is_empty() {
        risr_blocks(&t.bins, labels)
    } else {
        Vec::new()
    };
    let base_yl = if wide { 0.215 } else { 0.19 };
    let bracket_y = ((1.0 - base_yl) * H).max(max_ly + 10.0);
    let needed_h = if blocks.is_empty() {
        (max_ly + 12.0).max(H)
    } else {
        (bracket_y + 0.03 * H + 24.0).max(H)
    };
    if needed_h > h {
        h = needed_h.ceil();
    }

    let look = make_look(w, h, right_px, palette);
    let mut c = paint(&look, t)?;
    let pad = look.pad();
    let (x0, x1, top, bottom) = look.frame();

    let header_y = pix((1.0 - 0.965) * H);
    if !cms_label.is_empty() {
        Latex::new(cms_label, pix(x0), header_y, 0.04, font, 11).draw(&mut c, &pad);
    }

    // the title at the top right (anchored to the frame's right edge)
    let key = file_key(&t.group);
    let mut title = labels
        .group_titles
        .get(&key)
        .cloned()
        .unwrap_or_else(|| key.replace('_', " "));
    if !is_generic {
        title = title
            .replace("PTISR", "p_{T}^{ISR}")
            .replace("RISR", "R_{ISR}");
        title = title
            .replace("TauSjet p", "TauSjet, p")
            .replace("} R_", "}, R_");
    }
    let size = if title.chars().count() < 16 {
        0.04
    } else {
        0.032
    };
    let tx = pix(x1 + 0.01 * W);
    let cms_end = if cms_label.is_empty() {
        pix(x0)
    } else {
        pix(x0)
            + Latex::new(cms_label, 0.0, 0.0, 0.04, font, 11)
                .size(&pad)
                .width
    };
    let title_avail = (tx - cms_end - 12.0).max(40.0);
    let title_size = fit_text_size(
        &pad,
        [title.as_str()],
        size,
        font,
        31,
        title_avail,
        f64::INFINITY,
    );
    Latex::new(&title, tx, header_y, title_size, font, 31).draw(&mut c, &pad);

    // a thick line between the Sum column and the bins
    if t.bins.first().is_some_and(|b| b == "Sum") {
        let x = x0 + (x1 - x0) / nx as f64;
        c.line(
            x,
            bottom,
            x,
            top,
            &Stroke::solid(Color::BLACK, 3.0 * c.line_unit()),
        );
    }

    // the R_ISR bins under the column labels: a line over each run of columns with the same R_ISR, its range under it
    let col_px = (x1 - x0) / nx as f64;
    let inset = (0.004 * W).min(0.15 * col_px);
    for (c0, c1, label) in blocks {
        let (xa, xb) = (x0 + (c0 - 1) as f64 * col_px, x0 + c1 as f64 * col_px);
        c.line(
            xa + inset,
            bracket_y,
            xb - inset,
            bracket_y,
            &Stroke::solid(Color::BLACK, 2.0 * c.line_unit()),
        );
        let (lx, ly) = (pix(0.5 * (xa + xb)), pix(bracket_y + 0.03 * H));
        let lbl_avail = (xb - xa - 4.0).max(16.0);
        let lbl_size = fit_text_size(
            &pad,
            [label.as_str()],
            0.03,
            font,
            22,
            lbl_avail,
            f64::INFINITY,
        );
        Latex::new(&label, lx, ly, lbl_size, font, 22).draw(&mut c, &pad);
    }
    c.crop_to_ink(CROP_MARGIN)?;
    Ok(c)
}

/// The runs of columns (first, last, counting from 1) whose bins have the same R_ISR, with their labels; none when
/// the table has only one R_ISR. The Sum column belongs to no run.
fn risr_blocks(bins: &[String], labels: &TableLabels) -> Vec<(usize, usize, String)> {
    let real: Vec<(usize, f64)> = bins
        .iter()
        .enumerate()
        .filter(|(_, b)| *b != "Sum")
        .map(|(i, b)| (i + 1, risr(b)))
        .collect();
    let mut distinct: Vec<f64> = real.iter().map(|r| r.1).collect();
    distinct.sort_by(f64::total_cmp);
    distinct.dedup();
    if distinct.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=real.len() {
        if i == real.len() || real[i].1 != real[start].1 {
            let (first, r) = real[start];
            let upper = labels
                .risr_upper
                .get(&bins[first - 1])
                .or_else(|| labels.risr_upper.get(&python_str(r)))
                .copied()
                .unwrap_or_else(|| format!("{:.2}", r + 0.1).parse().unwrap_or(r + 0.1));
            out.push((
                first,
                real[i - 1].0,
                format!("R_{{ISR}} {}-{}", format_g(r, 6), format_g(upper, 6)),
            ));
            start = i;
        }
    }
    out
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

/// The digit run starting at byte `i` of `s`.
fn digits_at(s: &str, i: usize) -> &str {
    let rest = &s[i..];
    &rest[..rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len())]
}

/// The digit runs after each `prefix` in `s`, with what follows each run.
fn runs_after<'a>(s: &'a str, prefix: &str) -> Vec<(&'a str, &'a str)> {
    s.match_indices(prefix)
        .map(|(i, _)| {
            let d = digits_at(s, i + prefix.len());
            (d, &s[i + prefix.len() + d.len()..])
        })
        .filter(|(d, _)| !d.is_empty())
        .collect()
}

/// The R_ISR lower edge of a bin name: the first `_R` with exactly two digits (`R75`: 0.75), else the first with
/// one (`R7`: 0.7), else 9.99.
fn risr(b: &str) -> f64 {
    let runs = runs_after(b, "_R");
    if let Some((d, _)) = runs.iter().find(|(d, _)| d.len() == 2) {
        return d.parse::<u32>().unwrap_or(0) as f64 / 100.0;
    }
    if let Some((d, _)) = runs.iter().find(|(d, _)| d.len() == 1) {
        return d.parse::<u32>().unwrap_or(0) as f64 / 10.0;
    }
    9.99
}

/// A column label from a bin name: the M-perp range, the S-jet pT cut and the lepton pair, e.g.
/// `Bin_Run2_2L_Gold_1J_Pinc_R80_M0_50_SJlt45_OSSF` gives `M_{⊥} < 50, p_{T}^{SJ} < 45, OSSF`; the name itself when
/// none is found.
fn short_label(b: &str) -> String {
    const PERP: &str = "M_{#font[122]{^}}";
    let mut parts = Vec::new();
    let range = runs_after(b, "_M").into_iter().find_map(|(lo, rest)| {
        let hi = rest
            .strip_prefix('_')
            .map(|r| digits_at(r, 0))
            .filter(|d| !d.is_empty())?;
        rest[1 + hi.len()..].starts_with('_').then_some((lo, hi))
    });
    let ending = |prefix: &str| {
        runs_after(b, prefix)
            .into_iter()
            .find(|(_, rest)| rest.starts_with('_'))
            .map(|r| r.0)
    };
    if let Some((lo, hi)) = range {
        parts.push(if lo != "0" {
            format!("{lo} #leq {PERP} < {hi}")
        } else {
            format!("{PERP} < {hi}")
        });
    } else if let Some(n) = ending("_Mge") {
        parts.push(format!("{PERP} #geq {n}"));
    } else if let Some(n) = ending("_Mlt") {
        parts.push(format!("{PERP} < {n}"));
    }
    let sj = b.match_indices("_SJ").find_map(|(i, _)| {
        let rest = &b[i + 3..];
        let (sign, rest) = match rest.strip_prefix("lt") {
            Some(r) => ("<", r),
            None => ("#geq", rest.strip_prefix("ge")?),
        };
        let n = digits_at(rest, 0);
        (!n.is_empty() && rest[n.len()..].starts_with('_')).then_some((sign, n))
    });
    if let Some((sign, n)) = sj {
        parts.push(format!("p_{{T}}^{{SJ}} {sign} {n}"));
    }
    let pairs = [
        ("OS_OF", "OS e#mu"),
        ("OS_emu", "OS e#mu"),
        ("OSSF", "OSSF"),
        ("OS_SF", "OSSF"),
        ("SS", "SS"),
    ];
    if let Some((_, label)) = pairs.iter().find(|(tok, _)| b.contains(tok)) {
        parts.push(label.to_string());
    }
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
    use super::*;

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
            22,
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

        let (xsize, angle, align) = x_label_layout(&look, nx);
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
