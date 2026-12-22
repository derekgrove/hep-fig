//! 95% CL expected exclusion limit loading and `r_exp = 1.0` iso-contour polyline extraction
//! for the `yields3d` interactive exclusion contour minimap.
//!
//! Strictly 95% CL expected limits (`r_exp = 1.0`) ONLY — zero 5σ discovery contours.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde_json::{json, Value};

use crate::render::contour::{delaunay_to_grid, extract_contours, ContourPolyline};

use super::{
    load_json_maybe_gz, normalize_hex, parse_signal_info, round_sig_figs, SignalInfo,
    VARIANT_PALETTE,
};

/// Minimum / maximum grid resolution for Delaunay-to-regular-grid `r_exp = 1.0` extraction.
/// Adapts upward along compressed axes (e.g. `Δm = 1.0, 1.5, 2.0 GeV` inside `[0.6, 220] GeV`)
/// so narrow low-Δm exclusion boundaries are never skipped between grid rows.
const CONTOUR_GRID_MIN: usize = 85;
const CONTOUR_GRID_MAX: usize = 480;

/// Sub-pixel normalized Douglas-Peucker tolerance (`0.12%` of axis span) to keep JSON compact
/// without altering contour geometry even under 4× minimap zoom.
const SIMPLIFY_NORM_EPS: f64 = 0.0012;

/// Drop tiny closed interior pinhole rings whose arc-length is `< 0.35 * max_span` when `len > 1`,
/// matching `KU_SUSY_framework/src/ku_susy/rd_plots/plots.py`.
const PINHOLE_SPAN_FRAC: f64 = 0.35;

/// Default color for the `reference` curve in KU `limits_95cl.json`.
pub const REFERENCE_CURVE_COLOR: &str = "#1F2937";
/// Default color for the `candidate` curve in KU `limits_95cl.json` and single-curve generic inputs.
pub const CANDIDATE_CURVE_COLOR: &str = "#D55E00";

/// One mass-plane point `(m_parent, delta_m, r_exp)` linked to its signal key `k`.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitPoint {
    pub m: f64,
    pub dm: f64,
    pub r: f64,
    pub k: String,
}

/// All 95% CL expected limit points and extracted `r_exp = 1.0` contour polylines for one model.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitModelData {
    pub x_label: String,
    pub y_label: String,
    pub x_range: [f64; 2],
    pub y_range: [f64; 2],
    pub n_excluded: usize,
    pub points: Vec<LimitPoint>,
    pub contours: Vec<Vec<[f64; 2]>>,
}

/// One named exclusion curve (e.g., `"reference"`, `"candidate"`, or one comparison variant ID).
#[derive(Debug, Clone, PartialEq)]
pub struct LimitCurve {
    pub id: String,
    pub label: String,
    pub color: String,
    pub models: BTreeMap<String, LimitModelData>,
}

/// Complete 95% CL exclusion limit payload attached to a [`super::Yields3dDataset`].
#[derive(Debug, Clone, PartialEq)]
pub struct LimitsData {
    pub active_id: String,
    pub curves: Vec<LimitCurve>,
}

fn clean_mass(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

fn mass_grid_key(model: &str, m: f64, dm: f64) -> (String, i64, i64) {
    (
        model.to_string(),
        (m * 1000.0).round() as i64,
        (dm * 1000.0).round() as i64,
    )
}

/// Default CMS axis ranges for known SUSY models, and auto-padded min/max for any other model.
pub fn default_model_axis_ranges(model: &str, points: &[LimitPoint]) -> ([f64; 2], [f64; 2]) {
    let ml = model.to_ascii_lowercase();
    if ml == "tslepslep" || ml.starts_with("tslepslep") {
        return ([100.0, 325.0], [0.0, 60.0]);
    }
    if ml == "tchiwz_genht50" || ml.starts_with("tchiwz") {
        return ([100.0, 400.0], [0.0, 75.0]);
    }
    if ml == "tchiww" || ml.starts_with("tchiww") {
        return ([100.0, 275.0], [0.0, 65.0]);
    }

    if points.is_empty() {
        return ([0.0, 1.0], [0.0, 1.0]);
    }

    let (mut xmin, mut xmax) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut ymin, mut ymax) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in points {
        if p.m.is_finite() {
            xmin = xmin.min(p.m);
            xmax = xmax.max(p.m);
        }
        if p.dm.is_finite() {
            ymin = ymin.min(p.dm);
            ymax = ymax.max(p.dm);
        }
    }
    if !(xmin.is_finite() && xmax.is_finite() && ymin.is_finite() && ymax.is_finite()) {
        return ([0.0, 1.0], [0.0, 1.0]);
    }

    let dx = xmax - xmin;
    let dy = ymax - ymin;
    let pad_x = if dx > 0.0 {
        0.05 * dx
    } else {
        (0.1 * xmin.abs()).max(1.0)
    };
    let pad_y = if dy > 0.0 {
        0.05 * dy
    } else {
        (0.1 * ymin.abs()).max(1.0)
    };

    let x0_raw = if xmin >= 0.0 {
        (xmin - pad_x).max(0.0)
    } else {
        xmin - pad_x
    };
    let y0_raw = if ymin >= 0.0 {
        (ymin - pad_y).max(0.0)
    } else {
        ymin - pad_y
    };

    let x0 = round_sig_figs(x0_raw, 4);
    let mut x1 = round_sig_figs(xmax + pad_x, 4);
    if x1 <= x0 {
        x1 = x0 + 1.0;
    }
    let y0 = round_sig_figs(y0_raw, 4);
    let mut y1 = round_sig_figs(ymax + pad_y, 4);
    if y1 <= y0 {
        y1 = y0 + 1.0;
    }
    ([x0, x1], [y0, y1])
}

fn polyline_arc_len(pts: &[(f64, f64)]) -> f64 {
    pts.windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .filter(|d| d.is_finite())
        .sum()
}

fn is_closed_ring(poly: &ContourPolyline) -> bool {
    if poly.closed {
        return true;
    }
    if poly.points.len() >= 3 {
        let first = poly.points[0];
        let last = *poly.points.last().unwrap();
        return (first.0 - last.0).hypot(first.1 - last.1) < 1e-6;
    }
    false
}

fn adaptive_grid_n(vals: &[f64], span: f64) -> usize {
    if vals.len() < 2 || !(span.is_finite() && span > 0.0) {
        return CONTOUR_GRID_MIN;
    }
    let mut sorted: Vec<f64> = vals.iter().copied().filter(|v| v.is_finite()).collect();
    sorted.sort_by(f64::total_cmp);
    // Find smallest meaningful step between distinct coordinates (ignore tiny numerical jitter).
    let jitter = span * 1e-4;
    let mut min_gap = f64::INFINITY;
    for w in sorted.windows(2) {
        let g = w[1] - w[0];
        if g > jitter && g < min_gap {
            min_gap = g;
        }
    }
    if !min_gap.is_finite() || min_gap <= 0.0 {
        return CONTOUR_GRID_MIN;
    }
    // Sample at ~2 cells per minimum coordinate step, bounded to [CONTOUR_GRID_MIN, CONTOUR_GRID_MAX].
    let target = (2.0 * span / min_gap).ceil() as usize;
    target.clamp(CONTOUR_GRID_MIN, CONTOUR_GRID_MAX)
}

fn rdp_simplify_indices(
    pts: &[(f64, f64)],
    start: usize,
    end: usize,
    x_span: f64,
    y_span: f64,
    eps: f64,
    keep: &mut [bool],
) {
    if end <= start + 1 {
        return;
    }
    let a = pts[start];
    let b = pts[end];
    let dx = (b.0 - a.0) / x_span;
    let dy = (b.1 - a.1) / y_span;
    let seg_len = dx.hypot(dy);
    let mut max_d = -1.0_f64;
    let mut max_idx = start;
    for (i, &p) in pts.iter().enumerate().take(end).skip(start + 1) {
        let px = (p.0 - a.0) / x_span;
        let py = (p.1 - a.1) / y_span;
        let d = if seg_len > 1e-12 {
            (px * dy - py * dx).abs() / seg_len
        } else {
            px.hypot(py)
        };
        if d > max_d {
            max_d = d;
            max_idx = i;
        }
    }
    if max_d > eps && max_idx > start && max_idx < end {
        keep[max_idx] = true;
        rdp_simplify_indices(pts, start, max_idx, x_span, y_span, eps, keep);
        rdp_simplify_indices(pts, max_idx, end, x_span, y_span, eps, keep);
    }
}

fn simplify_polyline(
    pts: &[(f64, f64)],
    closed: bool,
    x_span: f64,
    y_span: f64,
) -> Vec<(f64, f64)> {
    if pts.len() <= 3 {
        return pts.to_vec();
    }
    if closed {
        let unique = &pts[..pts.len() - 1];
        if unique.len() <= 3 {
            return pts.to_vec();
        }
        // Split closed ring at vertex farthest from unique[0] so RDP preserves both halves cleanly.
        let p0 = unique[0];
        let mut far_idx = unique.len() / 2;
        let mut far_d = -1.0_f64;
        for (i, &p) in unique.iter().enumerate().skip(1) {
            let d = ((p.0 - p0.0) / x_span).hypot((p.1 - p0.1) / y_span);
            if d > far_d {
                far_d = d;
                far_idx = i;
            }
        }
        let mut keep = vec![false; pts.len()];
        keep[0] = true;
        keep[far_idx] = true;
        keep[pts.len() - 1] = true;
        rdp_simplify_indices(pts, 0, far_idx, x_span, y_span, SIMPLIFY_NORM_EPS, &mut keep);
        rdp_simplify_indices(
            pts,
            far_idx,
            pts.len() - 1,
            x_span,
            y_span,
            SIMPLIFY_NORM_EPS,
            &mut keep,
        );
        pts.iter()
            .zip(keep)
            .filter_map(|(&p, k)| k.then_some(p))
            .collect()
    } else {
        let mut keep = vec![false; pts.len()];
        keep[0] = true;
        keep[pts.len() - 1] = true;
        rdp_simplify_indices(
            pts,
            0,
            pts.len() - 1,
            x_span,
            y_span,
            SIMPLIFY_NORM_EPS,
            &mut keep,
        );
        pts.iter()
            .zip(keep)
            .filter_map(|(&p, k)| k.then_some(p))
            .collect()
    }
}

/// Extract exact 95% CL `r_exp = 1.0` iso-contour polylines from scattered `(m, dm, r)` points
/// via Delaunay triangulation + marching squares, filtering tiny closed interior pinhole rings.
pub fn compute_exclusion_contours(raw_pts: &[(f64, f64, f64)]) -> Vec<Vec<[f64; 2]>> {
    // Deduplicate (m, dm) coordinates while ignoring non-finite or r <= 0 entries.
    let mut uniq_map: BTreeMap<(i64, i64), (f64, f64, f64)> = BTreeMap::new();
    let mut has_below = false;
    let mut has_above = false;
    for &(m, dm, r) in raw_pts {
        if !(m.is_finite() && dm.is_finite() && r.is_finite() && r > 0.0) {
            continue;
        }
        if r < 1.0 {
            has_below = true;
        } else {
            has_above = true;
        }
        let key = ((m * 1e6).round() as i64, (dm * 1e6).round() as i64);
        uniq_map.insert(key, (m, dm, r));
    }

    if uniq_map.len() < 3 || !has_below || !has_above {
        return Vec::new();
    }

    let pts: Vec<(f64, f64, f64)> = uniq_map.into_values().collect();
    let (xmin, xmax) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &(x, _, _)| {
        (lo.min(x), hi.max(x))
    });
    let (ymin, ymax) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &(_, y, _)| {
        (lo.min(y), hi.max(y))
    });
    let x_span = xmax - xmin;
    let y_span = ymax - ymin;
    if !(x_span > 0.0 && y_span > 0.0) {
        return Vec::new();
    }
    let xs_raw: Vec<f64> = pts.iter().map(|p| p.0).collect();
    let ys_raw: Vec<f64> = pts.iter().map(|p| p.1).collect();
    let nx = adaptive_grid_n(&xs_raw, x_span);
    let ny = adaptive_grid_n(&ys_raw, y_span);
    // Pad the grid edges by half a cell so `x_centers[0..n]` / `y_centers[0..n]` hit the exact
    // data bounding box `[xmin, xmax] x [ymin, ymax]` with zero gap along the axis borders.
    let half_dx = 0.5 * x_span / (nx - 1) as f64;
    let half_dy = 0.5 * y_span / (ny - 1) as f64;
    let Ok(grid) = delaunay_to_grid(
        &pts,
        nx,
        ny,
        Some((xmin - half_dx, xmax + half_dx)),
        Some((ymin - half_dy, ymax + half_dy)),
        false,
    ) else {
        return Vec::new();
    };

    let polys = extract_contours(&grid.x_centers, &grid.y_centers, &grid.values, 1.0, false);
    if polys.is_empty() {
        return Vec::new();
    }

    let spans: Vec<f64> = polys.iter().map(|p| polyline_arc_len(&p.points)).collect();
    let max_span = spans.iter().copied().fold(0.0_f64, f64::max);
    let filter_pinholes = polys.len() > 1 && max_span > 0.0;

    let mut kept: Vec<(f64, Vec<[f64; 2]>)> = Vec::with_capacity(polys.len());
    for (poly, span) in polys.into_iter().zip(spans) {
        let closed = is_closed_ring(&poly);
        if filter_pinholes && closed && span < PINHOLE_SPAN_FRAC * max_span {
            continue;
        }
        let simplified = simplify_polyline(&poly.points, closed, x_span, y_span);
        let mut rounded: Vec<[f64; 2]> = Vec::with_capacity(simplified.len());
        for (x, y) in simplified {
            if !(x.is_finite() && y.is_finite()) {
                continue;
            }
            let pt = [round_sig_figs(x, 4), round_sig_figs(y, 4)];
            if rounded.last() != Some(&pt) {
                rounded.push(pt);
            }
        }
        if closed && rounded.len() >= 3 && rounded.first() != rounded.last() {
            rounded.push(rounded[0]);
        }
        if rounded.len() >= 2 {
            kept.push((span, rounded));
        }
    }

    // Sort longest contour first for deterministic JSON output.
    kept.sort_by(|a, b| b.0.total_cmp(&a.0));
    kept.into_iter().map(|(_, pts)| pts).collect()
}

struct SignalLookup<'a> {
    exact: HashSet<&'a str>,
    by_mass: HashMap<(String, i64, i64), &'a str>,
}

impl<'a> SignalLookup<'a> {
    fn new(signals: &'a [SignalInfo]) -> Self {
        let mut exact = HashSet::with_capacity(signals.len());
        let mut by_mass = HashMap::with_capacity(signals.len());
        for s in signals {
            exact.insert(s.key.as_str());
            if let (Some(mp), Some(dm)) = (s.m_parent, s.delta_m) {
                by_mass
                    .entry(mass_grid_key(&s.model, mp, dm))
                    .or_insert(s.key.as_str());
            }
        }
        Self { exact, by_mass }
    }

    fn resolve_key(&self, model: &str, raw_pt_key: Option<&str>, m: f64, dm: f64) -> String {
        if let Some(rk) = raw_pt_key.map(str::trim).filter(|s| !s.is_empty()) {
            if self.exact.contains(rk) {
                return rk.to_string();
            }
            if !rk.contains(':') && !model.is_empty() && model != "Signal" {
                let prefixed = format!("{model}:{rk}");
                if self.exact.contains(prefixed.as_str()) {
                    return prefixed;
                }
            }
        }
        if let Some(&matched) = self.by_mass.get(&mass_grid_key(model, m, dm)) {
            return matched.to_string();
        }
        if let Some(rk) = raw_pt_key.map(str::trim).filter(|s| !s.is_empty()) {
            if rk.contains(':')
                || model.is_empty()
                || model == "Signal"
                || rk.starts_with(&format!("{model}_"))
            {
                return rk.to_string();
            }
            return format!("{model}:{rk}");
        }
        let mp_centi = (m * 100.0).round() as i64;
        let mc_centi = ((m - dm).max(0.0) * 100.0).round() as i64;
        if model.is_empty() || model == "Signal" {
            format!("SMS_{mp_centi}_{mc_centi}")
        } else {
            format!("{model}:SMS_{mp_centi}_{mc_centi}")
        }
    }
}

fn extract_r_value(v: &Value) -> Option<f64> {
    if let Some(r) = v.as_f64() {
        return (r.is_finite() && r > 0.0).then_some(r);
    }
    let obj = v.as_object()?;
    for k in [
        "r_exp", "r", "expected", "limit", "median", "0.5", "0.500", "exp0", "value",
    ] {
        if let Some(r) = obj.get(k).and_then(Value::as_f64) {
            if r.is_finite() && r > 0.0 {
                return Some(r);
            }
        }
    }
    None
}

/// Parse `(m_parent, delta_m)` from a point key like `SMS_25000_24500`, `250_245`, `m250_dm5`, etc.
fn parse_point_masses(model: &str, pt_key: &str) -> Option<(f64, f64)> {
    let full = if pt_key.contains(':') || model.is_empty() {
        pt_key.to_string()
    } else {
        format!("{model}:{pt_key}")
    };
    let info = parse_signal_info(&full, "#000000");
    if let (Some(mp), Some(dm)) = (info.m_parent, info.delta_m) {
        return Some((mp, dm));
    }

    // Fallback: `m<mp>_dm<dm>` or `M<mp>_dM<dm>`
    let lower = pt_key.to_ascii_lowercase();
    let tokens: Vec<&str> = lower.split('_').collect();
    let mut mp_opt: Option<f64> = None;
    let mut dm_opt: Option<f64> = None;
    for tok in tokens {
        if let Some(rem) = tok.strip_prefix("dm") {
            if let Ok(v) = rem.replace('p', ".").parse::<f64>() {
                if v.is_finite() && v >= 0.0 {
                    dm_opt = Some(v);
                }
            }
        } else if let Some(rem) = tok.strip_prefix('m') {
            if let Ok(v) = rem.replace('p', ".").parse::<f64>() {
                if v.is_finite() && v > 0.0 {
                    mp_opt = Some(v);
                }
            }
        }
    }
    match (mp_opt, dm_opt) {
        (Some(mp), Some(dm)) => Some((mp, dm)),
        _ => None,
    }
}

fn parse_range_pair(v: Option<&Value>) -> Option<[f64; 2]> {
    let arr = v?.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    let a = arr[0].as_f64()?;
    let b = arr[1].as_f64()?;
    if a.is_finite() && b.is_finite() && b > a {
        Some([a, b])
    } else {
        None
    }
}

fn parse_precomputed_contours(v: Option<&Value>) -> Option<Vec<Vec<[f64; 2]>>> {
    let arr = v?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for poly_val in arr {
        let Some(poly_arr) = poly_val.as_array() else {
            continue;
        };
        let mut pts = Vec::with_capacity(poly_arr.len());
        for pt_val in poly_arr {
            let Some(pair) = pt_val.as_array() else {
                continue;
            };
            if pair.len() >= 2 {
                if let (Some(x), Some(y)) = (pair[0].as_f64(), pair[1].as_f64()) {
                    if x.is_finite() && y.is_finite() {
                        pts.push([x, y]);
                    }
                }
            }
        }
        if pts.len() >= 2 {
            out.push(pts);
        }
    }
    Some(out)
}

fn parse_point_object(
    obj: &serde_json::Map<String, Value>,
    default_model: &str,
    lookup: &SignalLookup<'_>,
) -> Option<(String, f64, f64, f64, String)> {
    let r = ["r", "r_exp", "expected", "limit", "median", "value"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_f64))
        .filter(|v| v.is_finite() && *v > 0.0)?;

    let model = obj
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_model)
        .to_string();

    let raw_key = ["k", "key", "signal", "point"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let m_opt = ["m_parent", "m", "mp", "x"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_f64))
        .filter(|v| v.is_finite());

    let dm_opt = ["delta_m", "dm", "y"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_f64))
        .filter(|v| v.is_finite())
        .or_else(|| {
            let mp = m_opt?;
            let mc = ["m_child", "mc", "m_lsp", "mlsp"]
                .iter()
                .find_map(|k| obj.get(*k).and_then(Value::as_f64))
                .filter(|v| v.is_finite())?;
            Some(mp - mc)
        });

    let (m, dm) = match (m_opt, dm_opt) {
        (Some(m), Some(dm)) => (m, dm),
        _ => {
            let rk = raw_key?;
            parse_point_masses(&model, rk)?
        }
    };

    let k = lookup.resolve_key(&model, raw_key, m, dm);
    Some((model, m, dm, r, k))
}

#[derive(Default)]
struct ModelBuildOpts {
    x_label: Option<String>,
    y_label: Option<String>,
    x_range: Option<[f64; 2]>,
    y_range: Option<[f64; 2]>,
    precomputed_contours: Option<Vec<Vec<[f64; 2]>>>,
    precomputed_n_excluded: Option<usize>,
}

fn build_model_data(
    model_name: &str,
    raw_entries: Vec<(f64, f64, f64, String)>,
    opts: ModelBuildOpts,
) -> Option<LimitModelData> {
    if raw_entries.is_empty() && opts.precomputed_contours.as_ref().is_none_or(Vec::is_empty) {
        return None;
    }

    let mut n_excluded = 0usize;
    let mut raw_triples: Vec<(f64, f64, f64)> = Vec::with_capacity(raw_entries.len());
    let mut points: Vec<LimitPoint> = Vec::with_capacity(raw_entries.len());
    for (m, dm, r, k) in raw_entries {
        if !(m.is_finite() && dm.is_finite() && r.is_finite() && r > 0.0) {
            continue;
        }
        if r < 1.0 {
            n_excluded += 1;
        }
        let cm = clean_mass(m);
        let cdm = clean_mass(dm);
        raw_triples.push((cm, cdm, r));
        points.push(LimitPoint {
            m: cm,
            dm: cdm,
            r: round_sig_figs(r, 4),
            k,
        });
    }
    if points.is_empty() && opts.precomputed_contours.as_ref().is_none_or(Vec::is_empty) {
        return None;
    }

    points.sort_by(|a, b| {
        a.m.total_cmp(&b.m)
            .then_with(|| a.dm.total_cmp(&b.dm))
            .then_with(|| a.k.cmp(&b.k))
    });

    let (def_xr, def_yr) = default_model_axis_ranges(model_name, &points);
    let x_range = opts.x_range.unwrap_or(def_xr);
    let y_range = opts.y_range.unwrap_or(def_yr);
    let contours = opts
        .precomputed_contours
        .unwrap_or_else(|| compute_exclusion_contours(&raw_triples));
    let n_ex = opts.precomputed_n_excluded.unwrap_or(n_excluded);

    Some(LimitModelData {
        x_label: opts.x_label.unwrap_or_else(|| "m_parent [GeV]".into()),
        y_label: opts.y_label.unwrap_or_else(|| "\u{0394}m [GeV]".into()),
        x_range,
        y_range,
        n_excluded: n_ex,
        points,
        contours,
    })
}

fn parse_model_value(
    model_name: &str,
    val: &Value,
    lookup: &SignalLookup<'_>,
) -> Option<LimitModelData> {
    let obj = val.as_object()?;

    // Precomputed or point-array model object: `{"points": [...], "contours": [...], ...}`
    if let Some(pts_arr) = obj.get("points").and_then(Value::as_array) {
        let mut raw_entries = Vec::with_capacity(pts_arr.len());
        for pt_val in pts_arr {
            if let Some(pt_obj) = pt_val.as_object() {
                if let Some((_, m, dm, r, k)) = parse_point_object(pt_obj, model_name, lookup) {
                    raw_entries.push((m, dm, r, k));
                }
            }
        }
        let x_label = obj
            .get("x_label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let y_label = obj
            .get("y_label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let x_range = parse_range_pair(obj.get("x_range"));
        let y_range = parse_range_pair(obj.get("y_range"));
        let pre_contours = parse_precomputed_contours(obj.get("contours"));
        let pre_n_ex = if pre_contours.is_some() {
            obj.get("n_excluded")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
        } else {
            None
        };
        return build_model_data(
            model_name,
            raw_entries,
            ModelBuildOpts {
                x_label,
                y_label,
                x_range,
                y_range,
                precomputed_contours: pre_contours,
                precomputed_n_excluded: pre_n_ex,
            },
        );
    }

    // Standard KU / generic map: `{ "SMS_25000_24500": 0.82, ... }`
    let mut raw_entries = Vec::with_capacity(obj.len());
    for (pt_key, r_val) in obj {
        let Some(r) = extract_r_value(r_val) else {
            continue;
        };
        let Some((m, dm)) = parse_point_masses(model_name, pt_key) else {
            continue;
        };
        let k = lookup.resolve_key(model_name, Some(pt_key), m, dm);
        raw_entries.push((m, dm, r, k));
    }
    build_model_data(model_name, raw_entries, ModelBuildOpts::default())
}

fn parse_models_map(
    models_obj: &serde_json::Map<String, Value>,
    lookup: &SignalLookup<'_>,
) -> BTreeMap<String, LimitModelData> {
    let mut models = BTreeMap::new();
    for (model_name, model_val) in models_obj {
        if let Some(md) = parse_model_value(model_name, model_val, lookup) {
            models.insert(model_name.clone(), md);
        }
    }
    models
}

fn parse_points_array_by_model(
    pts_arr: &[Value],
    default_model: &str,
    lookup: &SignalLookup<'_>,
    x_label: Option<&str>,
    y_label: Option<&str>,
) -> BTreeMap<String, LimitModelData> {
    let mut grouped: BTreeMap<String, Vec<(f64, f64, f64, String)>> = BTreeMap::new();
    for item in pts_arr {
        if let Some(pt_obj) = item.as_object() {
            if let Some((model, m, dm, r, k)) = parse_point_object(pt_obj, default_model, lookup) {
                grouped.entry(model).or_default().push((m, dm, r, k));
            }
        }
    }
    let mut models = BTreeMap::new();
    for (model_name, entries) in grouped {
        if let Some(md) = build_model_data(
            &model_name,
            entries,
            ModelBuildOpts {
                x_label: x_label.map(ToString::to_string),
                y_label: y_label.map(ToString::to_string),
                ..ModelBuildOpts::default()
            },
        ) {
            models.insert(model_name, md);
        }
    }
    models
}

fn parse_curve_object(
    obj: &serde_json::Map<String, Value>,
    default_id: &str,
    default_label: &str,
    default_color: &str,
    lookup: &SignalLookup<'_>,
) -> Option<LimitCurve> {
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_id)
        .to_string();
    let label = obj
        .get("label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_label)
        .to_string();
    let color = obj
        .get("color")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_hex)
        .unwrap_or_else(|| normalize_hex(default_color));

    let x_label = obj
        .get("x_label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let y_label = obj
        .get("y_label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let models = if let Some(models_obj) = obj.get("models").and_then(Value::as_object) {
        parse_models_map(models_obj, lookup)
    } else if let Some(pts_arr) = obj.get("points").and_then(Value::as_array) {
        let def_model = obj
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Signal");
        parse_points_array_by_model(pts_arr, def_model, lookup, x_label, y_label)
    } else {
        BTreeMap::new()
    };

    if models.is_empty() {
        return None;
    }

    Some(LimitCurve {
        id,
        label,
        color,
        models,
    })
}

/// Metadata keys skipped when scanning a flat generic `{ "TSlepSlep": { ... } }` limits object.
const LIMITS_META_KEYS: [&str; 10] = [
    "id",
    "label",
    "color",
    "active_id",
    "x_label",
    "y_label",
    "model",
    "meta",
    "metadata",
    "title",
];

/// Parse any supported 95% CL expected limits JSON value into [`LimitsData`]:
/// 1. KU `limits_95cl.json`: `{"candidate": {"label", "models"}, "reference": {"label", "models"}}`
///    (and optional `"curves": [...]`),
/// 2. Explicit `"curves": [...]` with optional `"active_id"`,
/// 3. Raw `hep-combine` `"weightings": {...}` structure,
/// 4. Generic `{"models": {...}}`, `{"points": [...]}`, flat `{"TSlepSlep": {"SMS_...": r}}`,
///    or flat `{"TSlepSlep:SMS_...": r}`.
pub fn parse_limits_value(val: &Value, signals: &[SignalInfo]) -> Result<Option<LimitsData>, String> {
    if val.is_null() {
        return Ok(None);
    }
    let obj = val
        .as_object()
        .ok_or("limits: expected a top-level JSON object")?;
    let lookup = SignalLookup::new(signals);

    // 1. KU `reference` / `candidate` and/or explicit `curves`
    if obj.contains_key("candidate")
        || obj.contains_key("reference")
        || obj.contains_key("curves")
    {
        let mut curves: Vec<LimitCurve> = Vec::new();
        let mut seen_ids: HashSet<String> = HashSet::new();

        // Emit `reference` first (`#1F2937`), then `candidate` (`#D55E00`).
        if let Some(ref_obj) = obj.get("reference").and_then(Value::as_object) {
            if let Some(c) = parse_curve_object(
                ref_obj,
                "reference",
                "Reference",
                REFERENCE_CURVE_COLOR,
                &lookup,
            ) {
                seen_ids.insert(c.id.clone());
                curves.push(c);
            }
        }
        if let Some(cand_obj) = obj.get("candidate").and_then(Value::as_object) {
            if let Some(c) = parse_curve_object(
                cand_obj,
                "candidate",
                "Candidate",
                CANDIDATE_CURVE_COLOR,
                &lookup,
            ) {
                seen_ids.insert(c.id.clone());
                curves.push(c);
            }
        }
        if let Some(arr) = obj.get("curves").and_then(Value::as_array) {
            for (idx, item) in arr.iter().enumerate() {
                let Some(co) = item.as_object() else {
                    continue;
                };
                let def_id = format!("curve_{idx}");
                let def_col = VARIANT_PALETTE[curves.len() % VARIANT_PALETTE.len()];
                if let Some(c) = parse_curve_object(co, &def_id, &def_id, def_col, &lookup) {
                    if seen_ids.insert(c.id.clone()) {
                        curves.push(c);
                    }
                }
            }
        }

        if curves.is_empty() {
            return Ok(None);
        }

        let explicit_active = obj
            .get("active_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| curves.iter().any(|c| c.id == *id))
            .map(ToString::to_string);
        let active_id = explicit_active
            .or_else(|| {
                curves
                    .iter()
                    .find(|c| c.id == "candidate")
                    .map(|c| c.id.clone())
            })
            .unwrap_or_else(|| curves[0].id.clone());

        return Ok(Some(LimitsData { active_id, curves }));
    }

    // 2. Raw `hep-combine` `{"weightings": {"step7-signals-and-all-p0": {"models": {...}}}}`
    if let Some(w_obj) = obj.get("weightings").and_then(Value::as_object) {
        let chosen = w_obj
            .get("step7-signals-and-all-p0")
            .or_else(|| w_obj.values().next())
            .and_then(Value::as_object);
        if let Some(co) = chosen {
            if let Some(c) = parse_curve_object(
                co,
                "candidate",
                "95% CL Expected",
                CANDIDATE_CURVE_COLOR,
                &lookup,
            ) {
                let active_id = c.id.clone();
                return Ok(Some(LimitsData {
                    active_id,
                    curves: vec![c],
                }));
            }
        }
    }

    // 3. Single-curve `{"models": {...}}` or `{"points": [...]}`
    if obj.contains_key("models") || obj.contains_key("points") {
        if let Some(c) = parse_curve_object(
            obj,
            "candidate",
            "95% CL Expected",
            CANDIDATE_CURVE_COLOR,
            &lookup,
        ) {
            let active_id = c.id.clone();
            return Ok(Some(LimitsData {
                active_id,
                curves: vec![c],
            }));
        }
        return Ok(None);
    }

    // 4. Generic flat `{"TSlepSlep": {"SMS_25000_24500": 0.82}}` or `{"TSlepSlep:SMS_25000_24500": 0.82}`
    let mut models: BTreeMap<String, LimitModelData> = BTreeMap::new();
    let mut flat_grouped: BTreeMap<String, Vec<(f64, f64, f64, String)>> = BTreeMap::new();
    for (k, v) in obj {
        if LIMITS_META_KEYS.contains(&k.as_str()) {
            continue;
        }
        if v.is_object() {
            if let Some(md) = parse_model_value(k, v, &lookup) {
                models.insert(k.clone(), md);
            }
        } else if let Some(r) = extract_r_value(v) {
            let info = parse_signal_info(k, "#000000");
            if let (Some(mp), Some(dm)) = (info.m_parent, info.delta_m) {
                let resolved_k = lookup.resolve_key(&info.model, Some(k), mp, dm);
                flat_grouped
                    .entry(info.model)
                    .or_default()
                    .push((mp, dm, r, resolved_k));
            }
        }
    }
    let x_label = obj
        .get("x_label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let y_label = obj
        .get("y_label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    for (model_name, entries) in flat_grouped {
        if let Some(md) = build_model_data(
            &model_name,
            entries,
            ModelBuildOpts {
                x_label: x_label.clone(),
                y_label: y_label.clone(),
                ..ModelBuildOpts::default()
            },
        ) {
            models.entry(model_name).or_insert(md);
        }
    }

    if models.is_empty() {
        return Ok(None);
    }

    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("candidate")
        .to_string();
    let label = obj
        .get("label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("95% CL Expected")
        .to_string();
    let color = obj
        .get("color")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_hex)
        .unwrap_or_else(|| CANDIDATE_CURVE_COLOR.to_string());

    Ok(Some(LimitsData {
        active_id: id.clone(),
        curves: vec![LimitCurve {
            id,
            label,
            color,
            models,
        }],
    }))
}

/// Load a `.json` or `.json.gz` 95% CL limits file from disk and compute `r_exp = 1.0` contours.
pub fn load_limits_file(path: &Path, signals: &[SignalInfo]) -> Result<Option<LimitsData>, String> {
    let val = load_json_maybe_gz(path)?;
    parse_limits_value(&val, signals).map_err(|e| format!("{}: {e}", path.display()))
}

/// Extract a specific, non-generic ID prefix from a display title of the form
/// `"<id_name> — Bin Yield Explorer"`.
pub fn extract_specific_id_prefix(title: &str) -> Option<&str> {
    let (prefix, _) = title.split_once(" \u{2014} ")?;
    let trimmed = prefix.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("candidate id")
        || trimmed.eq_ignore_ascii_case("candidate")
        || trimmed.eq_ignore_ascii_case("signal vs. background yields")
    {
        return None;
    }
    Some(trimmed)
}

/// Serialize [`LimitsData`] into the canonical top-level `"limits"` JSON payload object.
///
/// When `active_id_title_prefix` is `Some(prefix)` (single-ID mode with a specific title prefix
/// before `" — "`), replaces a generic `"Candidate ID"` label on the active curve with `prefix`.
pub fn encode_limits_json(limits: &LimitsData, active_id_title_prefix: Option<&str>) -> Value {
    let curves_json: Vec<Value> = limits
        .curves
        .iter()
        .map(|c| {
            let label = match active_id_title_prefix {
                Some(prefix)
                    if c.id == limits.active_id
                        && c.label.trim().eq_ignore_ascii_case("candidate id") =>
                {
                    prefix
                }
                _ => c.label.as_str(),
            };
            let mut models_map = serde_json::Map::new();
            for (model_name, md) in &c.models {
                let pts_json: Vec<Value> = md
                    .points
                    .iter()
                    .map(|p| {
                        json!({
                            "m": p.m,
                            "dm": p.dm,
                            "r": p.r,
                            "k": p.k,
                        })
                    })
                    .collect();
                let contours_json: Vec<Value> = md
                    .contours
                    .iter()
                    .map(|poly| {
                        Value::Array(poly.iter().map(|&[x, y]| json!([x, y])).collect())
                    })
                    .collect();
                models_map.insert(
                    model_name.clone(),
                    json!({
                        "x_label": md.x_label,
                        "y_label": md.y_label,
                        "x_range": [md.x_range[0], md.x_range[1]],
                        "y_range": [md.y_range[0], md.y_range[1]],
                        "n_excluded": md.n_excluded,
                        "points": pts_json,
                        "contours": contours_json,
                    }),
                );
            }
            json!({
                "id": c.id,
                "label": label,
                "color": c.color,
                "models": Value::Object(models_map),
            })
        })
        .collect();

    json!({
        "active_id": limits.active_id,
        "curves": curves_json,
    })
}
