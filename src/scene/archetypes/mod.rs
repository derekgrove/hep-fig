//! Five core semantic HEP publication figure archetypes compiled cleanly onto
//! [`crate::scene::FigureSpec`] with zero duplicated drawing code.
//!
//! - [`dist1d`]: 1D binned distributions, stacked Data/MC, multi-region SR summaries, cut arrows,
//!   and auto-computed ratio / pull / Cousins-Highland significance lower pads.
//! - [`plane2d`]: 2D parameter planes, heatmaps & Delaunay maps, iso-contours, multi-experiment
//!   paired obs/exp contours, forbidden wedges, LEP strips, insets, and right sidebars.
//! - [`curve1d`]: 1D continuous curves, vertical & transposed horizontal Brazil limits,
//!   Clopper-Pearson efficiencies, spectra with stat+syst errors, dual axes, and ratio pads.
//! - [`table2d`]: 2D categorical correlation/covariance/migration matrices and yield/cutflow tables
//!   with auto-rotated dense labels, auto-contrast cell annotations, and block dividers.
//! - [`summary1d`]: 1D categorical horizontal (forest/impacts) and vertical (significance/pulls)
//!   multi-series parameter summaries with optional signed bars and reference bands.

pub mod curve1d;
pub mod dist1d;
pub mod plane2d;
pub mod summary1d;
pub mod table2d;

use serde_json::{json, Map, Value};

use crate::render::Canvas;
use crate::scene::{draw, FigureSpec};
use crate::stats::{beta_incomplete, gamma_p, normal_quantile};

/// Names of the 5 core semantic archetypes.
pub const ARCHETYPE_NAMES: &[&str] = &["dist1d", "plane2d", "curve1d", "table2d", "summary1d"];

/// Machine-readable JSON schema for any of the 5 core archetypes.
pub fn schema(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "dist1d" => Some(dist1d::SCHEMA),
        "plane2d" => Some(plane2d::SCHEMA),
        "curve1d" => Some(curve1d::SCHEMA),
        "table2d" => Some(table2d::SCHEMA),
        "summary1d" => Some(summary1d::SCHEMA),
        _ => None,
    }
}

/// Compile any of the 5 semantic archetypes from JSON into a declarative [`FigureSpec`].
pub fn compile_json(kind: &str, text: &str) -> Result<FigureSpec, String> {
    match kind.to_ascii_lowercase().as_str() {
        "dist1d" => dist1d::compile_json(text),
        "plane2d" => plane2d::compile_json(text),
        "curve1d" => curve1d::compile_json(text),
        "table2d" => table2d::compile_json(text),
        "summary1d" => summary1d::compile_json(text),
        other => Err(format!("unknown archetype '{other}'")),
    }
}

/// Compile any of the 5 semantic archetypes from JSON and render strictly via [`crate::scene::draw`].
pub fn draw_json(kind: &str, text: &str) -> Result<Canvas, String> {
    let spec = compile_json(kind, text)?;
    draw(&spec)
}

// ---------------------------------------------------------------------------
// Shared JSON-to-FigureSpec IR helpers (zero drawing code)
// ---------------------------------------------------------------------------

pub(crate) fn parse_root_object(text: &str, kind: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("invalid {kind} JSON: {e}"))?;
    if !v.is_object() {
        return Err(format!("{kind} spec must be a JSON object"));
    }
    Ok(v)
}

pub(crate) fn copy_if_present(
    dst: &mut Map<String, Value>,
    src: &Map<String, Value>,
    keys: &[&str],
) {
    for &k in keys {
        if let Some(val) = src.get(k) {
            if !val.is_null() {
                dst.insert(k.to_string(), val.clone());
            }
        }
    }
}

/// Copy standard top-level figure chrome & theme fields into a Scene IR root object.
pub(crate) fn copy_figure_meta(dst: &mut Map<String, Value>, src: &Map<String, Value>) {
    copy_if_present(
        dst,
        src,
        &[
            "width",
            "height",
            "experiment",
            "status",
            "cms_label",
            "exp_label",
            "lumi_label",
            "lumi",
            "header_left",
            "header_right",
            "extra_lines",
            "label_loc",
            "suptitle",
            "footnote",
            "legend_frame",
            "title_align",
        ],
    );
}

pub(crate) fn parse_f64_vec(v: &Value, field: &str) -> Result<Vec<f64>, String> {
    let arr = v
        .as_array()
        .ok_or_else(|| format!("\"{field}\" must be an array of numbers"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        if item.is_null() {
            out.push(f64::NAN);
        } else if let Some(x) = item.as_f64() {
            out.push(x);
        } else {
            return Err(format!("\"{field}\"[{i}] is not a number"));
        }
    }
    Ok(out)
}

pub(crate) fn parse_opt_f64_vec(
    v: Option<&Value>,
    field: &str,
) -> Result<Option<Vec<f64>>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(val) => parse_f64_vec(val, field).map(Some),
    }
}

pub(crate) fn parse_range(v: Option<&Value>) -> Option<(f64, f64)> {
    let arr = v?.as_array()?;
    let (lo, hi) = (arr.first()?.as_f64()?, arr.get(1)?.as_f64()?);
    (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
}

pub(crate) fn f64_slice_to_json(vals: &[f64]) -> Value {
    Value::Array(
        vals.iter()
            .map(|&x| if x.is_finite() { json!(x) } else { Value::Null })
            .collect(),
    )
}

/// Normalize a `vlines` array (numbers or objects) into `{"kind": "vline", ...}` Scene layers.
pub(crate) fn push_vlines(
    layers: &mut Vec<Value>,
    v: Option<&Value>,
    default_z: f64,
) -> Result<(), String> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Ok(());
    };
    for (i, item) in arr.iter().enumerate() {
        let mut obj = Map::new();
        obj.insert("kind".into(), json!("vline"));
        obj.insert("zorder".into(), json!(default_z));
        if let Some(x) = item.as_f64() {
            obj.insert("x".into(), json!(x));
        } else if let Some(src) = item.as_object() {
            let x = src
                .get("x")
                .or_else(|| src.get("pos"))
                .or_else(|| src.get("value"))
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("vlines[{i}] missing numeric \"x\""))?;
            obj.insert("x".into(), json!(x));
            copy_if_present(
                &mut obj,
                src,
                &[
                    "color",
                    "style",
                    "width",
                    "label",
                    "label_y",
                    "label_angle",
                    "zorder",
                ],
            );
            if !src.contains_key("style") {
                if let Some(ls) = src.get("line_style") {
                    obj.insert("style".into(), ls.clone());
                }
            }
            if !src.contains_key("width") {
                if let Some(lw) = src.get("line_width") {
                    obj.insert("width".into(), lw.clone());
                }
            }
        } else {
            return Err(format!("vlines[{i}] must be a number or object"));
        }
        layers.push(Value::Object(obj));
    }
    Ok(())
}

/// Normalize an `hlines` array (numbers or objects) into `{"kind": "hline", ...}` Scene layers.
pub(crate) fn push_hlines(
    layers: &mut Vec<Value>,
    v: Option<&Value>,
    default_z: f64,
) -> Result<(), String> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Ok(());
    };
    for (i, item) in arr.iter().enumerate() {
        let mut obj = Map::new();
        obj.insert("kind".into(), json!("hline"));
        obj.insert("zorder".into(), json!(default_z));
        if let Some(y) = item.as_f64() {
            obj.insert("y".into(), json!(y));
        } else if let Some(src) = item.as_object() {
            let y = src
                .get("y")
                .or_else(|| src.get("pos"))
                .or_else(|| src.get("value"))
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("hlines[{i}] missing numeric \"y\""))?;
            obj.insert("y".into(), json!(y));
            copy_if_present(
                &mut obj,
                src,
                &[
                    "color", "style", "width", "label", "label_x", "axis", "zorder",
                ],
            );
            if !src.contains_key("style") {
                if let Some(ls) = src.get("line_style") {
                    obj.insert("style".into(), ls.clone());
                }
            }
            if !src.contains_key("width") {
                if let Some(lw) = src.get("line_width") {
                    obj.insert("width".into(), lw.clone());
                }
            }
        } else {
            return Err(format!("hlines[{i}] must be a number or object"));
        }
        layers.push(Value::Object(obj));
    }
    Ok(())
}

/// Normalize a `vspans` array into `{"kind": "vspan", ...}` Scene layers.
pub(crate) fn push_vspans(
    layers: &mut Vec<Value>,
    v: Option<&Value>,
    default_z: f64,
) -> Result<(), String> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Ok(());
    };
    for (i, item) in arr.iter().enumerate() {
        let Some(src) = item.as_object() else {
            return Err(format!("vspans[{i}] must be an object"));
        };
        let mut obj = src.clone();
        obj.insert("kind".into(), json!("vspan"));
        obj.entry("zorder").or_insert_with(|| json!(default_z));
        layers.push(Value::Object(obj));
    }
    Ok(())
}

/// Normalize an `hspans` array into `{"kind": "hspan", ...}` Scene layers.
pub(crate) fn push_hspans(
    layers: &mut Vec<Value>,
    v: Option<&Value>,
    default_z: f64,
) -> Result<(), String> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Ok(());
    };
    for (i, item) in arr.iter().enumerate() {
        let Some(src) = item.as_object() else {
            return Err(format!("hspans[{i}] must be an object"));
        };
        let mut obj = src.clone();
        obj.insert("kind".into(), json!("hspan"));
        obj.entry("zorder").or_insert_with(|| json!(default_z));
        layers.push(Value::Object(obj));
    }
    Ok(())
}

/// Normalize an `arrows` array into `{"kind": "arrow", ...}` Scene layers.
pub(crate) fn push_arrows(
    layers: &mut Vec<Value>,
    v: Option<&Value>,
    default_z: f64,
) -> Result<(), String> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Ok(());
    };
    for (i, item) in arr.iter().enumerate() {
        let Some(src) = item.as_object() else {
            return Err(format!("arrows[{i}] must be an object"));
        };
        let mut obj = src.clone();
        obj.insert("kind".into(), json!("arrow"));
        obj.entry("zorder").or_insert_with(|| json!(default_z));
        layers.push(Value::Object(obj));
    }
    Ok(())
}

/// Normalize an `annotations` array into `{"kind": "annotation", ...}` Scene layers.
pub(crate) fn push_annotations(
    layers: &mut Vec<Value>,
    v: Option<&Value>,
    default_z: f64,
) -> Result<(), String> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Ok(());
    };
    for (i, item) in arr.iter().enumerate() {
        let Some(src) = item.as_object() else {
            return Err(format!("annotations[{i}] must be an object"));
        };
        let mut obj = src.clone();
        obj.insert("kind".into(), json!("annotation"));
        obj.entry("zorder").or_insert_with(|| json!(default_z));
        layers.push(Value::Object(obj));
    }
    Ok(())
}

/// Build a Scene `legend` value from either a structured `"legend"` field or flat `legend_*` fields.
pub(crate) fn build_legend_value(src: &Map<String, Value>) -> Option<Value> {
    if let Some(leg) = src.get("legend") {
        if !leg.is_null() {
            return Some(leg.clone());
        }
    }
    let mut obj = Map::new();
    if let Some(pos) = src.get("legend_pos") {
        obj.insert("pos".into(), pos.clone());
    }
    if let Some(ncol) = src.get("legend_ncol") {
        obj.insert("ncol".into(), ncol.clone());
    }
    if let Some(title) = src.get("legend_title") {
        obj.insert("title".into(), title.clone());
    }
    if let Some(frame) = src.get("legend_frame") {
        obj.insert("frame".into(), frame.clone());
    }
    if let Some(alpha) = src.get("legend_alpha") {
        obj.insert("alpha".into(), alpha.clone());
    }
    if let Some(bg) = src.get("legend_bg") {
        obj.insert("bg".into(), bg.clone());
    }
    if let Some(size) = src.get("legend_size") {
        obj.insert("size".into(), size.clone());
    }
    if let Some(entries) = src.get("legend_entries") {
        obj.insert("entries".into(), entries.clone());
    }
    if obj.is_empty() {
        None
    } else {
        Some(Value::Object(obj))
    }
}

pub(crate) type ErrorPair = (Vec<f64>, Vec<f64>);

/// Resolve symmetric or asymmetric `(lo, hi)` error arrays from an object.
pub(crate) fn resolve_sym_or_asym(
    obj: &Value,
    n: usize,
    sym_key: &str,
    lo_key: &str,
    hi_key: &str,
    ctx: &str,
) -> Result<Option<ErrorPair>, String> {
    let elo = parse_opt_f64_vec(obj.get(lo_key), &format!("{ctx}.{lo_key}"))?;
    let ehi = parse_opt_f64_vec(obj.get(hi_key), &format!("{ctx}.{hi_key}"))?;
    let sym = parse_opt_f64_vec(obj.get(sym_key), &format!("{ctx}.{sym_key}"))?;
    let pair = match (elo, ehi, sym) {
        (Some(l), Some(h), _) => Some((l, h)),
        (Some(l), None, Some(s)) => Some((l, s)),
        (None, Some(h), Some(s)) => Some((s, h)),
        (Some(l), None, None) => Some((l.clone(), l)),
        (None, Some(h), None) => Some((h.clone(), h)),
        (None, None, Some(s)) => Some((s.clone(), s)),
        (None, None, None) => None,
    };
    if let Some((ref l, ref h)) = pair {
        if l.len() != n {
            return Err(format!("{ctx}.{lo_key} length ({}) != {n}", l.len()));
        }
        if h.len() != n {
            return Err(format!("{ctx}.{hi_key} length ({}) != {n}", h.len()));
        }
    }
    Ok(pair)
}

// ---------------------------------------------------------------------------
// Shared HEP statistical helpers for auto-computed pads
// ---------------------------------------------------------------------------

/// Asymptotic signed Cowan–Cranmer–Gross–Vitells (2011) significance with background uncertainty.
fn ccgv_asymptotic_significance(obs: f64, b: f64, sigma_b: f64) -> f64 {
    if !(obs.is_finite() && b.is_finite() && b > 0.0 && obs >= 0.0) {
        return 0.0;
    }
    let sign = if obs > b {
        1.0
    } else if obs < b {
        -1.0
    } else {
        return 0.0;
    };
    let s2 = (sigma_b.max(0.0)).powi(2);
    let q = if s2 <= 1e-18 * b * b {
        let term = if obs > 0.0 {
            obs * (obs / b).ln() - (obs - b)
        } else {
            b
        };
        2.0 * term.max(0.0)
    } else {
        let b2 = b * b;
        let term1 = if obs > 0.0 {
            obs * ((obs * (b + s2)) / (b2 + obs * s2)).ln()
        } else {
            0.0
        };
        let arg = 1.0 + (s2 * (obs - b)) / (b * (b + s2));
        let term2 = if arg > 0.0 { (b2 / s2) * arg.ln() } else { 0.0 };
        2.0 * (term1 - term2).max(0.0)
    };
    sign * q.sqrt()
}

/// Exact signed Cousins–Highland / Poisson-Gamma significance (`obs` observed counts vs expected
/// background `b ± sigma_b`), following Choudalakis & Casadei (Eur. Phys. J. Plus 127 (2012) 25)
/// and ATLAS/CMS `RooStats::NumberCountingUtils`, with smooth CCGV asymptotic fallback in extreme
/// tails where the regularized beta/gamma p-value underflows IEEE-754 double precision.
pub(crate) fn cousins_highland_significance(obs: f64, b: f64, sigma_b: f64) -> f64 {
    if !(obs.is_finite() && b.is_finite() && b > 0.0 && obs >= 0.0) {
        return 0.0;
    }
    if (obs - b).abs() <= 1e-12 * b.max(1.0) {
        return 0.0;
    }
    let sb = if sigma_b.is_finite() && sigma_b > 0.0 {
        sigma_b
    } else {
        0.0
    };
    if sb <= 1e-9 * b {
        // Exact Poisson tail via regularized lower incomplete gamma P(a, x)
        if obs > b {
            let p = gamma_p(obs, b);
            if p > 0.0 && p < 0.5 {
                -normal_quantile(p)
            } else if p <= 0.0 {
                ccgv_asymptotic_significance(obs, b, 0.0)
            } else {
                0.0
            }
        } else {
            let p = 1.0 - gamma_p(obs + 1.0, b);
            if p > 0.0 && p < 0.5 {
                normal_quantile(p)
            } else if p <= 0.0 {
                ccgv_asymptotic_significance(obs, b, 0.0)
            } else {
                0.0
            }
        }
    } else {
        // Poisson-Gamma (Cousins-Highland) binomial tail: tau = b / sigma_b^2, m = b^2 / sigma_b^2
        let tau = b / (sb * sb);
        let m = b * tau;
        if obs > b {
            let p = beta_incomplete(1.0 / (1.0 + tau), obs, m + 1.0);
            if p > 0.0 && p < 0.5 {
                -normal_quantile(p)
            } else if p <= 0.0 {
                ccgv_asymptotic_significance(obs, b, sb)
            } else {
                0.0
            }
        } else {
            let p = 1.0 - beta_incomplete(1.0 / (1.0 + tau), obs + 1.0, m + 1.0);
            if p > 0.0 && p < 0.5 {
                normal_quantile(p)
            } else if p <= 0.0 {
                ccgv_asymptotic_significance(obs, b, sb)
            } else {
                0.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{LayerKind, LayoutKind};

    fn maybe_save_verify(canvas: &Canvas, filename: &str) {
        if let Ok(dir) = std::env::var("HEP_FIG_VERIFY_DIR") {
            let p = std::path::Path::new(&dir).join(filename);
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            canvas.save(&p, 150.0).expect("save verification PNG");
        }
    }

    #[test]
    fn all_five_schemas_are_strict_valid_json_and_minimal_examples_render() {
        for &name in ARCHETYPE_NAMES {
            assert!(
                crate::plots::SCHEMA_NAMES.contains(&name),
                "{name} missing from SCHEMA_NAMES"
            );
            assert!(
                crate::cmd::plots::PLOT_NAMES.contains(&name),
                "{name} missing from PLOT_NAMES"
            );
            let raw =
                crate::plots::schema(name).unwrap_or_else(|| panic!("missing schema for {name}"));
            let parsed: Value = serde_json::from_str(raw)
                .unwrap_or_else(|e| panic!("schema for {name} is not valid JSON: {e}"));
            assert!(
                parsed.get("command").and_then(Value::as_str).is_some(),
                "{name} schema missing command"
            );
            assert!(
                parsed.get("schema").and_then(Value::as_object).is_some(),
                "{name} schema missing schema object"
            );
            let example = parsed
                .get("minimal_example")
                .unwrap_or_else(|| panic!("{name} schema missing minimal_example"));
            let ex_str = serde_json::to_string(example).unwrap();
            let canvas = crate::cmd::plots::draw_json(name, &ex_str)
                .unwrap_or_else(|e| panic!("minimal_example for {name} failed to render: {e}"));
            let png = canvas.to_png(120.0).expect("PNG render");
            assert!(
                png.len() > 8_000,
                "{name} minimal_example PNG too small ({} bytes)",
                png.len()
            );
            assert!(!crate::cmd::plots::help_for(name).is_empty());
        }
    }

    #[test]
    fn cousins_highland_significance_matches_reference_behaviour() {
        // Equal obs and b -> 0
        assert_eq!(cousins_highland_significance(50.0, 50.0, 5.0), 0.0);
        // Excess > 0, deficit < 0, symmetric-ish at large N
        let z_pos = cousins_highland_significance(120.0, 100.0, 10.0);
        let z_neg = cousins_highland_significance(80.0, 100.0, 10.0);
        assert!(z_pos > 1.2 && z_pos < 1.5, "z_pos={z_pos}");
        assert!(z_neg < -1.2 && z_neg > -1.5, "z_neg={z_neg}");
        // Zero count deficit against b=5 ± 1: exact p = (5/6)^26 ≈ 0.00873 -> Z ≈ -2.38
        let z_zero = cousins_highland_significance(0.0, 5.0, 1.0);
        assert!(z_zero < -2.2 && z_zero > -2.6, "z_zero={z_zero}");
        // Zero background uncertainty matches exact Poisson
        let z_pois = cousins_highland_significance(25.0, 10.0, 0.0);
        assert!(z_pois > 3.5 && z_pois < 4.5, "z_pois={z_pois}");
        // Extreme excess falls back cleanly to CCGV asymptotic without NaN/Inf/0
        let z_huge = cousins_highland_significance(500.0, 10.0, 1.0);
        assert!(z_huge.is_finite() && z_huge > 10.0, "z_huge={z_huge}");
    }

    #[test]
    fn dist1d_3pad_sr_summary_with_brackets_cut_arrow_prefit_and_auto_ratio_sig() {
        let spec_json = json!({
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "extra_lines": ["Multi-region SR Summary"],
            "categories": ["SR1a", "SR1b", "SR1c", "SR2a", "SR2b", "SR2c", "SR3a", "SR3b", "SR3c"],
            "x_label_angle": -45.0,
            "x_title": "Signal Region",
            "y_title": "Events / bin",
            "log_y": true,
            "brackets": [
                { "caption": "p_{T}^{miss} [GeV]", "spans": [[1, 3, "200#minus350"], [4, 6, "350#minus500"], [7, 9, "> 500"]] }
            ],
            "stack": [
                { "label": "Diboson", "values": [10.0, 6.0, 3.0, 7.0, 4.0, 2.0, 3.5, 1.5, 0.6], "color": "#832DB6" },
                { "label": "W+jets",  "values": [35.0, 20.0, 10.0, 25.0, 13.0, 5.0, 9.0, 4.0, 1.2], "color": "#FFA90E" },
                { "label": "t#bar{t}", "values": [110.0, 62.0, 27.0, 82.0, 40.0, 16.0, 28.0, 11.0, 3.2], "color": "#3F90DA" }
            ],
            "stack_uncertainty": {
                "label": "SM unc.",
                "errors": [18.0, 11.0, 5.5, 14.0, 7.5, 3.5, 5.5, 2.6, 1.0],
                "color": "#222222",
                "hatch": "///"
            },
            "signals": [
                { "label": "m(#tilde{#chi}) = 250 GeV", "values": [6.0, 12.0, 16.0, 9.0, 15.0, 13.0, 12.0, 9.0, 6.5], "color": "#BD1F01", "style": "dashed" }
            ],
            "data": {
                "label": "Data",
                "values": [151.0, 92.0, 36.0, 118.0, 62.0, 27.0, 48.0, 24.0, 0.0],
                "error_mode": "garwood",
                "draw_zero_bars": true
            },
            "cut_arrows": [
                { "x": 6.0, "direction": "right", "y_frac": 0.56, "color": "#BD1F01", "label": "High-p_{T}^{miss}" }
            ],
            "vlines": [
                { "x": 3.0, "color": "#777777", "style": "dotted", "width": 1.2, "span_pads": true },
                { "x": 6.0, "color": "#777777", "style": "dotted", "width": 1.2, "span_pads": true }
            ],
            "bottom_pads": [
                {
                    "kind": "ratio",
                    "y_title": "Data / Pred.",
                    "y_range": [0.0, 2.2],
                    "offscale_arrows": true,
                    "prefit": {
                        "label": "Pre-fit / Post-fit",
                        "values": [1.05, 1.02, 0.96, 1.04, 0.98, 0.93, 1.08, 1.12, 0.95],
                        "color": "#3F90DA",
                        "style": "dashed"
                    }
                },
                {
                    "kind": "significance",
                    "y_title": "Significance"
                }
            ],
            "legend": { "pos": "top-right", "ncol": 2 }
        });

        let fig = dist1d::compile_value(&spec_json).expect("compile dist1d 3-pad");
        assert_eq!(fig.layout.kind, LayoutKind::StackV);
        assert_eq!(fig.panels.len(), 3);
        assert_eq!(fig.panels[2].x_axis.categories.len(), 9);
        assert_eq!(fig.panels[2].x_axis.brackets.len(), 1);
        // Verify ratio pad auto-computed Data/Pred points and pre-fit overlay
        let has_ratio_data = fig.panels[1]
            .layers
            .iter()
            .any(|l| matches!(l.kind, LayerKind::Data { .. }));
        let has_prefit_hist = fig.panels[1].layers.iter().any(
            |l| matches!(&l.kind, LayerKind::Hist { label, .. } if label == "Pre-fit / Post-fit"),
        );
        assert!(has_ratio_data && has_prefit_hist);
        // Verify significance pad auto-computed signed bars (bin 8 has data=0 vs b=5 -> negative bar!)
        let sig_bars = fig.panels[2]
            .layers
            .iter()
            .find_map(|l| match &l.kind {
                LayerKind::Bars { values, .. } => Some(values.clone()),
                _ => None,
            })
            .expect("significance bars");
        assert_eq!(sig_bars.len(), 9);
        assert!(
            sig_bars[8] < -1.5,
            "expected negative significance for N=0 vs b=5, got {}",
            sig_bars[8]
        );

        let canvas = draw(&fig).expect("draw dist1d");
        let svg = canvas.svg();
        assert!(svg.contains("Pre-fit / Post-fit"));
        assert!(svg.contains("SR1a"));
        let png = canvas.to_png(140.0).expect("dist1d PNG");
        assert!(png.len() > 15_000);
        maybe_save_verify(&canvas, "archetype_1_dist1d_3pad.png");
    }

    #[test]
    fn dist1d_continuous_edges_with_pull_shortcut_and_syst_overlays() {
        let spec_json = json!({
            "experiment": "atlas",
            "status": "Internal",
            "lumi_label": "#sqrt{s} = 13 TeV, 140 fb^{-1}",
            "edges": [0.0, 50.0, 100.0, 150.0, 200.0, 300.0],
            "x_title": "m_{T} [GeV]",
            "y_title": "Events",
            "overlays": [
                { "label": "Nominal", "values": [120.0, 85.0, 48.0, 22.0, 9.0], "color": "#0072B2", "errors": [12.0, 9.0, 6.0, 3.5, 2.0], "error_style": "band" },
                { "label": "JES +1#sigma", "values": [126.0, 91.0, 52.0, 25.0, 10.5], "color": "#D55E00", "style": "dashed" }
            ],
            "data": { "label": "Data", "values": [115.0, 94.0, 44.0, 26.0, 7.0] },
            "pull": true
        });
        let fig = dist1d::compile_value(&spec_json).expect("compile dist1d pull");
        assert_eq!(fig.panels.len(), 2);
        let canvas = draw(&fig).expect("draw dist1d pull");
        assert!(canvas.to_png(120.0).expect("PNG").len() > 10_000);
    }

    #[test]
    fn plane2d_multi_experiment_overlay_wedge_lep2_inset_and_sidebar() {
        let mut scatter = Vec::new();
        for ix in 0..9 {
            for iy in 0..9 {
                let x = 100.0 + 28.0 * ix as f64;
                let y = 60.0 + 26.0 * iy as f64;
                if y < x - 15.0 {
                    let z = 0.25
                        + 1.8 * ((x - 120.0) / 200.0).powi(2)
                        + 0.6 * ((y - 80.0) / 180.0).powi(2);
                    scatter.push(json!([x, y, z]));
                }
            }
        }
        let spec_json = json!({
            "experiment": "atlas",
            "status": "Preliminary",
            "suptitle": "Compressed Electroweakino 95% CL Plane",
            "header_left": "#bf{CMS + ATLAS}  #it{Combination}",
            "header_right": "#sqrt{s} = 13 TeV, 138#minus140 fb^{-1}",
            "footnote": "Rendered via plane2d archetype -> Scene FigureSpec.",
            "x_title": "m(#tilde{#chi}^{0}_{2}) [GeV]",
            "y_title": "m(#tilde{#chi}^{0}_{1}) [GeV]",
            "x_range": [80.0, 320.0],
            "y_range": [60.0, 300.0],
            "grid": { "x": true, "y": true, "over_heatmap": true, "style": "dotted" },
            "heatmap": { "scatter": scatter, "nx": 48, "ny": 48, "rasterize": "auto" },
            "colorbar": { "show": true, "title": "#sigma_{obs} / #sigma_{SUSY}", "palette": "ylgnbu", "z_range": [0.2, 3.0], "log_z": true, "n_levels": 14, "reversed": true },
            "iso_contours": [
                { "levels": [0.5, 1.0, 2.0], "smooth": true, "labels": true, "color": "#222222", "width": 1.4, "style": "dotted" }
            ],
            "regions": [
                {
                    "kind": "forbidden_wedge",
                    "slope": 1.0,
                    "intercept": 0.0,
                    "side": "above",
                    "color": "#EAECEE",
                    "hatch": "///",
                    "label": "m(#tilde{#chi}^{0}_{1}) > m(#tilde{#chi}^{0}_{2})"
                },
                {
                    "kind": "vspan",
                    "x0": 80.0,
                    "x1": 103.5,
                    "color": "#BFC5CC",
                    "alpha": 0.58,
                    "edge_color": "#666666",
                    "text": "LEP2",
                    "text_angle": 90.0
                }
            ],
            "contours": [
                {
                    "label": "ATLAS 2l soft",
                    "color": "#0072B2",
                    "width": 2.2,
                    "obs": [[103.5, 100.0], [150.0, 142.0], [205.0, 174.0], [185.0, 128.0], [103.5, 65.0]],
                    "exp": [[103.5, 100.0], [155.0, 146.0], [212.0, 172.0], [188.0, 125.0], [103.5, 65.0]]
                },
                {
                    "label": "Combined 2l+3l (hero)",
                    "color": "#BD1F01",
                    "width": 2.8,
                    "glow_alpha": 0.24,
                    "zorder": 11.0,
                    "obs": [[103.5, 102.0], [175.0, 170.0], [250.0, 222.0], [240.0, 155.0], [103.5, 68.0]],
                    "exp": [[103.5, 102.0], [180.0, 174.0], [256.0, 220.0], [244.0, 150.0], [103.5, 68.0]]
                }
            ],
            "inset": {
                "rect": [0.56, 0.08, 0.40, 0.34],
                "title": "Zoom",
                "x_range": [160.0, 270.0],
                "y_range": [140.0, 240.0]
            },
            "sidebar": {
                "side": "right",
                "width_frac": 0.32,
                "blocks": [
                    {
                        "kind": "style_key",
                        "title": "Conventions",
                        "entries": [
                            { "label": "Observed 95% CL", "color": "#222222", "line": "#222222", "style": "solid" },
                            { "label": "Expected 95% CL", "color": "#222222", "line": "#222222", "style": "dashed" }
                        ]
                    },
                    { "kind": "legend", "title": "Analyses", "panel": 0 },
                    { "kind": "note", "text": "Higgsino simplified model\nm(#tilde{#chi}^{#pm}_{1}) = #frac{1}{2}(m_{2}+m_{1})" }
                ]
            }
        });

        let fig = plane2d::compile_value(&spec_json).expect("compile plane2d");
        assert_eq!(fig.panels.len(), 2, "expected main + inset panel");
        assert!(fig.sidebar.is_some());
        assert!(fig.panels[1].inset.is_some());
        let canvas = draw(&fig).expect("draw plane2d");
        let svg = canvas.svg();
        assert!(svg.contains("Conventions"));
        assert!(svg.contains("LEP2"));
        assert!(svg.contains("ATLAS 2l soft"));
        let png = canvas.to_png(140.0).expect("plane2d PNG");
        assert!(png.len() > 15_000);
        maybe_save_verify(&canvas, "archetype_2_plane2d_sidebar_inset.png");
    }

    #[test]
    fn curve1d_transposed_horizontal_brazil_and_clopper_pearson_eff_ratio() {
        // 1. Transposed Horizontal Brazil limit (CMS-SUS-21-008 Fig 14a style in ~12 lines!)
        let horiz_brazil = json!({
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "x_title": "95% CL upper limit on #sigma / #sigma_{theory}",
            "y_title": "m(#tilde{#chi}^{0}_{1}) [GeV]",
            "log_x": true,
            "x_range": [0.15, 6.0],
            "brazil": {
                "orientation": "horizontal",
                "x": [100.0, 140.0, 180.0, 220.0, 260.0],
                "exp": [0.42, 0.65, 0.98, 1.55, 2.40],
                "exp_m1": [0.30, 0.46, 0.70, 1.12, 1.72],
                "exp_p1": [0.60, 0.93, 1.40, 2.22, 3.45],
                "exp_m2": [0.22, 0.34, 0.52, 0.84, 1.28],
                "exp_p2": [0.82, 1.28, 1.92, 3.05, 4.70],
                "obs": [0.48, 0.61, 1.08, 1.42, 2.25],
                "band_1s_color": "#85D1FB",
                "band_2s_color": "#FFDF7F",
                "ref_line": 1.0
            },
            "legend": { "pos": "bottom-right" }
        });
        let fig_h = curve1d::compile_value(&horiz_brazil).expect("compile horizontal brazil");
        let has_horiz_band = fig_h.panels[0]
            .layers
            .iter()
            .any(|l| matches!(&l.kind, LayerKind::Band { y, x_lo, x_hi, .. } if y.len() == 5 && x_lo.len() == 5 && x_hi.len() == 5));
        assert!(
            has_horiz_band,
            "expected horizontal (y, x_lo, x_hi) Band layer"
        );
        let canvas_h = draw(&fig_h).expect("draw horizontal brazil");
        assert!(canvas_h.to_png(140.0).expect("PNG").len() > 10_000);
        maybe_save_verify(&canvas_h, "archetype_3a_curve1d_horizontal_brazil.png");

        // 2. Clopper-Pearson efficiency turn-on + dual y2 rate + auto ratio_pad
        let eff_json = json!({
            "experiment": "atlas",
            "status": "Preliminary",
            "lumi_label": "#sqrt{s} = 13.6 TeV, 62 fb^{-1}",
            "x_title": "Leading lepton p_{T} [GeV]",
            "y_title": "Trigger Efficiency",
            "y_range": [0.0, 1.32],
            "y2_axis": { "title": "Trigger Rate [Hz]", "range": [0.0, 120.0], "color": "#BD1F01" },
            "hlines": [{ "y": 1.0, "style": "dotted", "color": "#666666" }],
            "points": [
                {
                    "label": "MC Z #rightarrow #mu#mu",
                    "edges": [15.0, 20.0, 25.0, 30.0, 40.0, 60.0, 100.0],
                    "clopper_pearson": { "passed": [18, 64, 152, 189, 196, 198], "total": [200, 200, 200, 200, 200, 200] },
                    "color": "#0072B2",
                    "marker": "open_circle"
                },
                {
                    "label": "Data 2024",
                    "edges": [15.0, 20.0, 25.0, 30.0, 40.0, 60.0, 100.0],
                    "clopper_pearson": { "passed": [15, 58, 146, 185, 194, 197], "total": [200, 200, 200, 200, 200, 200] },
                    "color": "#000000",
                    "marker": "circle"
                }
            ],
            "curves": [
                {
                    "label": "Rate (right axis)",
                    "axis": "y2",
                    "x": [17.5, 22.5, 27.5, 35.0, 50.0, 80.0],
                    "y": [102.0, 68.0, 36.0, 18.0, 8.0, 3.0],
                    "color": "#BD1F01",
                    "style": "dashed"
                }
            ],
            "ratio_pad": { "y_title": "Data / MC", "y_range": [0.75, 1.25] },
            "legend": { "pos": "bottom-right" }
        });
        let fig_eff = curve1d::compile_value(&eff_json).expect("compile curve1d eff");
        assert_eq!(fig_eff.panels.len(), 2);
        assert!(fig_eff.panels[0].y2_axis.is_some());
        let canvas_eff = draw(&fig_eff).expect("draw curve1d eff");
        assert!(canvas_eff.to_png(140.0).expect("PNG").len() > 12_000);
        maybe_save_verify(&canvas_eff, "archetype_3b_curve1d_eff_ratio_y2.png");
    }

    #[test]
    fn table2d_dense_matrix_and_yield_table_with_dividers_and_auto_rotation() {
        // Dense 12-column yield table with group dividers, Sum column, Total Bkg row, brackets, and auto -90 deg rotation
        let x_labels: Vec<String> = (1..=11)
            .map(|i| format!("SR_{i}"))
            .chain(["Sum".to_string()])
            .collect();
        let y_labels = vec!["t#bar{t}", "W+jets", "Z+jets", "Diboson", "Total Bkg"];
        let rows = vec![
            vec![
                45.0, 32.0, 21.0, 14.0, 38.0, 25.0, 16.0, 9.0, 18.0, 11.0, 5.0, 234.0,
            ],
            vec![
                18.0, 12.0, 8.0, 5.0, 14.0, 9.0, 6.0, 3.0, 7.0, 4.0, 1.5, 87.5,
            ],
            vec![12.0, 8.5, 5.0, 3.2, 9.5, 6.0, 3.8, 2.0, 4.5, 2.5, 1.0, 58.0],
            vec![4.0, 2.8, 1.9, 1.1, 3.2, 2.1, 1.3, 0.7, 1.8, 1.0, 0.5, 20.4],
            vec![
                79.0, 55.3, 35.9, 23.3, 64.7, 42.1, 27.1, 14.7, 31.3, 18.5, 8.0, 399.9,
            ],
        ];
        let spec_json = json!({
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "title": "Expected Background Yields across Signal Regions",
            "x_labels": x_labels,
            "y_labels": y_labels,
            "values": rows,
            "brackets": [
                { "caption": "Category", "spans": [[1, 4, "0 b-tag"], [5, 8, "1 b-tag"], [9, 11, "#geq2 b-tag"]] }
            ],
            "palette": "ylgnbu",
            "z_title": "Expected yield",
            "log_z": true,
            "annotate": true,
            "fmt": ".1f",
            "dividers_x": [4, 8, 11],
            "dividers_y": [4]
        });

        let fig = table2d::compile_value(&spec_json).expect("compile table2d");
        // Verify auto -90 deg rotation when nx >= 12
        assert_eq!(fig.panels[0].x_axis.label_angle, Some(-90.0));
        // Verify top-to-bottom row mapping: y_labels[0] ("t#bar{t}") is at top (last category index)
        assert_eq!(
            fig.panels[0].y_axis.categories.last().map(String::as_str),
            Some("t#bar{t}")
        );
        assert_eq!(
            fig.panels[0].y_axis.categories.first().map(String::as_str),
            Some("Total Bkg")
        );
        // Verify dividers_y: [4] -> y = ny - 4 = 5 - 4 = 1.0 (right above Total Bkg!)
        let has_total_divider = fig.panels[0]
            .layers
            .iter()
            .any(|l| matches!(l.kind, LayerKind::HLine { y, .. } if (y - 1.0).abs() < 1e-9));
        assert!(
            has_total_divider,
            "expected horizontal divider at y=1.0 above Total Bkg"
        );

        let canvas = draw(&fig).expect("draw table2d");
        let svg = canvas.svg();
        assert!(svg.contains("399.9"));
        assert!(svg.contains("Total Bkg"));
        let png = canvas.to_png(140.0).expect("table2d PNG");
        assert!(png.len() > 15_000);
        maybe_save_verify(&canvas, "archetype_4_table2d_yields.png");
    }

    #[test]
    fn summary1d_horizontal_forest_and_vertical_6series_unbounded_significance() {
        // 1. Horizontal forest + signed impact bars + ref_line + ref_band
        let horiz_json = json!({
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "orientation": "horizontal",
            "labels": ["JES Flavor", "b-tag Heavy", "t#bar{t} ISR", "Trigger SF", "Lumi 13 TeV", "Combined #mu"],
            "x_title": "Measured #mu = #sigma / #sigma_{SM}",
            "range": [0.55, 1.55],
            "ref_line": { "value": 1.0, "color": "#3D9350", "style": "dashed", "label": "SM" },
            "ref_band": { "value": 1.0, "err": 0.05, "color": "#3D9350", "alpha": 0.16, "label": "SM #pm 5%" },
            "bars": {
                "label": "Pre-fit shift",
                "values": [0.91, 1.08, 0.95, 1.04, 1.02, 1.03],
                "baseline": 1.0,
                "pos_color": "#FFA90E",
                "neg_color": "#3F90DA",
                "alpha": 0.28
            },
            "series": [
                {
                    "label": "Run 2 (2016#minus2018)",
                    "values": [0.92, 1.09, 0.96, 1.05, 1.01, 1.03],
                    "stat_lo": [0.10, 0.11, 0.09, 0.12, 0.08, 0.06],
                    "stat_hi": [0.11, 0.12, 0.10, 0.12, 0.08, 0.06],
                    "tot_lo": [0.15, 0.17, 0.14, 0.18, 0.11, 0.09],
                    "tot_hi": [0.16, 0.18, 0.15, 0.18, 0.11, 0.09],
                    "color": "#1F5A99"
                },
                {
                    "label": "Run 3 (2022#minus2024)",
                    "values": [0.98, 1.04, 1.02, 0.99, 1.06, 1.05],
                    "errors": [0.13, 0.14, 0.12, 0.15, 0.10, 0.08],
                    "color": "#BD1F01"
                }
            ],
            "legend": { "pos": "top-right" }
        });
        let fig_h = summary1d::compile_value(&horiz_json).expect("compile summary1d horizontal");
        // Verify top-to-bottom label order: labels[0] ("JES Flavor") is at top (last y_axis category)
        assert_eq!(
            fig_h.panels[0].y_axis.categories.last().map(String::as_str),
            Some("JES Flavor")
        );
        let canvas_h = draw(&fig_h).expect("draw summary1d horizontal");
        assert!(canvas_h.to_png(140.0).expect("PNG").len() > 12_000);
        maybe_save_verify(&canvas_h, "archetype_5a_summary1d_horizontal.png");

        // 2. Vertical 6-series significance comparison exceeding 5 sigma (no 4-series cap, no [0,5] cap!)
        let vert_json = json!({
            "experiment": "atlas",
            "status": "Simulation Preliminary",
            "lumi_label": "#sqrt{s} = 13.6 TeV, 300 fb^{-1}",
            "orientation": "vertical",
            "labels": ["m=200", "m=300", "m=400", "m=500", "m=600"],
            "x_title": "Signal Benchmark [GeV]",
            "y_title": "Expected Significance Z_{0} [#sigma]",
            "ref_line": { "value": 5.0, "color": "#BD1F01", "style": "dashed", "label": "5#sigma discovery" },
            "series": [
                { "label": "2l SR", "values": [3.8, 3.1, 2.2, 1.4, 0.8], "errors": [0.2, 0.2, 0.15, 0.1, 0.1] },
                { "label": "3l SR", "values": [4.5, 3.9, 2.9, 1.9, 1.1], "errors": [0.2, 0.2, 0.15, 0.1, 0.1] },
                { "label": "4l SR", "values": [2.4, 2.0, 1.5, 1.0, 0.6], "errors": [0.2, 0.2, 0.15, 0.1, 0.1] },
                { "label": "ISR jet", "values": [3.1, 2.7, 2.1, 1.5, 0.9], "errors": [0.2, 0.2, 0.15, 0.1, 0.1] },
                { "label": "Run 2+3", "values": [6.8, 5.7, 4.3, 2.9, 1.7], "errors": [0.25, 0.2, 0.18, 0.15, 0.1] },
                { "label": "HL-LHC", "values": [9.4, 8.1, 6.4, 4.5, 2.8], "errors": [0.3, 0.25, 0.2, 0.18, 0.15], "connect": true }
            ],
            "legend": { "pos": "top-right", "ncol": 2 }
        });
        let fig_v =
            summary1d::compile_value(&vert_json).expect("compile summary1d vertical 6-series");
        let n_data_layers = fig_v.panels[0]
            .layers
            .iter()
            .filter(|l| matches!(l.kind, LayerKind::Data { .. }))
            .count();
        assert_eq!(
            n_data_layers, 6,
            "all 6 series must be rendered without any 4-series cap"
        );
        let canvas_v = draw(&fig_v).expect("draw summary1d vertical");
        let svg_v = canvas_v.svg();
        assert!(svg_v.contains("HL-LHC"));
        assert!(canvas_v.to_png(140.0).expect("PNG").len() > 12_000);
        maybe_save_verify(&canvas_v, "archetype_5b_summary1d_vertical_6series.png");
    }

    #[test]
    fn archetype_validation_errors_are_clear() {
        assert!(dist1d::compile_json("{}").is_err());
        assert!(plane2d::compile_json("{}").is_err());
        assert!(curve1d::compile_json("{}").is_err());
        assert!(table2d::compile_json("{}").is_err());
        assert!(summary1d::compile_json("{}").is_err());
        assert!(compile_json("bogus", "{}").is_err());
    }
}
