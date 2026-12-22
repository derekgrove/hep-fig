//! Static side-by-side 3D renderer using [`crate::render::Canvas`].
//!
//! Renders a landscape publication figure (`1440 × 660 px`) with two matched 3D orthographic
//! panels side by side:
//! - **Left panel**: Signal ONLY (vivid shaded 3D bars, independently Z-scaled or matched via `--match-z`).
//! - **Right panel**: Background ONLY (exact same `(X, Y)` footprint, stacked by process color).
//!
//! Uses a clean-room orthographic 3D projection matrix (`Projection3d`), auto-flipping 3-wall back
//! axis cages, strict back-to-front `(ix, iy)` painter's ordering (zero z-fighting), 3-face
//! directional shading (`1.00x` top, `0.85x` left, `0.70x` right) with crisp `#1E293B` `0.7px`
//! bar edges, and collision-free axis labels.

use std::collections::{BTreeMap, BTreeSet};

use crate::plots::Experiment;
use crate::render::axis::optimize;
use crate::render::{Canvas, Color, Latex, LineJoin, Pad, Stroke, StrokeStyle};

use super::{
    bin_matches_region, bin_matches_tier, cmp_natural, interval_sort_key, BinEntry, BkgMode,
    ProcessInfo, SignalInfo, Yields3dDataset,
};

const CANVAS_W: f64 = 1440.0;
const CANVAS_H: f64 = 660.0;
/// 720 × 330 pt landscape page (10.0 × 4.58 in).
const PT_PER_PX: f64 = 0.5;

/// Supported categorical / kinematic dimensions for `--x-axis` and `--y-axis`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisDim {
    Category,
    BinIdx,
    Risr,
    Mperp,
    Ptisr,
    Region,
    Tier,
    Group,
}

impl AxisDim {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "category" | "cat" | "flavour" | "flavor" => Some(Self::Category),
            "bin_idx" | "bin" | "bins" | "idx" | "kinematic" => Some(Self::BinIdx),
            "risr" | "r_isr" => Some(Self::Risr),
            "mperp" | "m_perp" => Some(Self::Mperp),
            "ptisr" | "pt_isr" => Some(Self::Ptisr),
            "region" | "reg" => Some(Self::Region),
            "tier" | "quality" => Some(Self::Tier),
            "group" => Some(Self::Group),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Category => "Category",
            Self::BinIdx => "Kinematic bin",
            Self::Risr => "R_{ISR}",
            Self::Mperp => "M_{#perp} [GeV]",
            Self::Ptisr => "p_{T}^{ISR} [GeV]",
            Self::Region => "Region",
            Self::Tier => "Lepton tier",
            Self::Group => "Bin group",
        }
    }
}

/// Configuration for rendering a static side-by-side 3D [`Canvas`].
#[derive(Debug, Clone)]
pub struct StaticOptions {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub cms_label: String,
    pub lumi_label: String,
    pub experiment: Experiment,
    pub region: Option<String>,
    pub tier: Option<String>,
    pub signal_select: Option<String>,
    pub bkg_mode: Option<BkgMode>,
    pub x_axis: Option<AxisDim>,
    pub y_axis: Option<AxisDim>,
    pub yaw_deg: f64,
    pub pitch_deg: f64,
    pub log_z: bool,
    pub match_z: bool,
}

impl Default for StaticOptions {
    fn default() -> Self {
        Self {
            title: None,
            subtitle: None,
            cms_label: "#bf{CMS} #it{Simulation}".into(),
            lumi_label: String::new(),
            experiment: Experiment::Cms,
            region: None,
            tier: None,
            signal_select: None,
            bkg_mode: None,
            x_axis: None,
            y_axis: None,
            yaw_deg: 38.0,
            pitch_deg: 28.0,
            log_z: false,
            match_z: false,
        }
    }
}

/// Clean-room 3D orthographic projection mapping normalized box coordinates `[0,1]³` into a 2D
/// canvas viewport (`y` pointing down).
#[derive(Debug, Clone, Copy)]
pub struct Projection3d {
    pub yaw_deg: f64,
    pub pitch_deg: f64,
    pub aspect_x: f64,
    pub aspect_y: f64,
    pub aspect_z: f64,
    pub right: (f64, f64, f64),
    pub up: (f64, f64, f64),
    pub view: (f64, f64, f64),
    pub scale: f64,
    pub cx: f64,
    pub cy: f64,
}

impl Projection3d {
    /// Build a projection centered and fitted inside `[vx0, vx0 + vw] × [vy0, vy0 + vh]`.
    #[allow(clippy::too_many_arguments)]
    pub fn fit(
        yaw_deg: f64,
        pitch_deg: f64,
        nx: usize,
        ny: usize,
        vx0: f64,
        vy0: f64,
        vw: f64,
        vh: f64,
    ) -> Self {
        let pitch = pitch_deg.clamp(5.0, 85.0);
        let alpha = yaw_deg.to_radians();
        let beta = pitch.to_radians();
        let (sa, ca) = (alpha.sin(), alpha.cos());
        let (sb, cb) = (beta.sin(), beta.cos());

        // Right-handed orthonormal camera basis (right × up == view, view points toward camera)
        let right = (ca, -sa, 0.0);
        let up = (sa * sb, ca * sb, cb);
        let view = (-sa * cb, -ca * cb, sb);

        let ratio = (nx.max(1) as f64 / ny.max(1) as f64).clamp(0.62, 1.60);
        let aspect_x = ratio.sqrt();
        let aspect_y = 1.0 / ratio.sqrt();
        let aspect_z = 0.72;

        let mut p = Self {
            yaw_deg,
            pitch_deg: pitch,
            aspect_x,
            aspect_y,
            aspect_z,
            right,
            up,
            view,
            scale: 1.0,
            cx: 0.0,
            cy: 0.0,
        };

        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
        for &x in &[0.0, 1.0] {
            for &y in &[0.0, 1.0] {
                for &z in &[0.0, 1.0] {
                    let (rx, ry) = p.project_raw(x, y, z);
                    min_x = min_x.min(rx);
                    max_x = max_x.max(rx);
                    min_y = min_y.min(ry);
                    max_y = max_y.max(ry);
                }
            }
        }
        let raw_w = (max_x - min_x).max(1e-6);
        let raw_h = (max_y - min_y).max(1e-6);
        let scale = (vw / raw_w).min(vh / raw_h);
        p.scale = scale;
        p.cx = vx0 + 0.5 * vw - 0.5 * (min_x + max_x) * scale;
        p.cy = vy0 + 0.5 * vh - 0.5 * (min_y + max_y) * scale;
        p
    }

    /// Raw orthographic projection before viewport scaling (`y` pointing down).
    pub fn project_raw(&self, x: f64, y: f64, z: f64) -> (f64, f64) {
        let wx = (x - 0.5) * self.aspect_x;
        let wy = (y - 0.5) * self.aspect_y;
        let wz = (z - 0.5) * self.aspect_z;
        let sx = wx * self.right.0 + wy * self.right.1 + wz * self.right.2;
        let sy_up = wx * self.up.0 + wy * self.up.1 + wz * self.up.2;
        (sx, -sy_up)
    }

    /// Project a normalized 3D point `(x, y, z) ∈ [0, 1]³` into canvas pixels `(px, py)`.
    pub fn project(&self, x: f64, y: f64, z: f64) -> (f64, f64) {
        let (rx, ry) = self.project_raw(x, y, z);
        (self.cx + rx * self.scale, self.cy + ry * self.scale)
    }

    /// Camera depth of `(x, y, z)` (larger = closer to the viewer).
    pub fn depth(&self, x: f64, y: f64, z: f64) -> f64 {
        let wx = (x - 0.5) * self.aspect_x;
        let wy = (y - 0.5) * self.aspect_y;
        let wz = (z - 0.5) * self.aspect_z;
        wx * self.view.0 + wy * self.view.1 + wz * self.view.2
    }

    /// Coordinates (`0.0` or `1.0`) of the back walls facing away from the camera.
    pub fn back_walls(&self) -> (f64, f64) {
        let bx = if self.view.0 < 0.0 { 1.0 } else { 0.0 };
        let by = if self.view.1 < 0.0 { 1.0 } else { 0.0 };
        (bx, by)
    }

    /// Strict back-to-front grid index traversal order for `(nx, ny)` cells.
    pub fn back_to_front_indices(&self, nx: usize, ny: usize) -> (Vec<usize>, Vec<usize>) {
        let xs: Vec<usize> = if self.view.0 < 0.0 {
            (0..nx).rev().collect()
        } else {
            (0..nx).collect()
        };
        let ys: Vec<usize> = if self.view.1 < 0.0 {
            (0..ny).rev().collect()
        } else {
            (0..ny).collect()
        };
        (xs, ys)
    }

    /// Leftmost vertical silhouette corner `(zx, zy)` for clean non-overlapping Z-axis ticks.
    pub fn z_axis_corner(&self) -> (f64, f64) {
        let (bx, by) = self.back_walls();
        let (fx, fy) = (1.0 - bx, 1.0 - by);
        let c1 = (fx, by);
        let c2 = (bx, fy);
        if self.project(c1.0, c1.1, 0.0).0 <= self.project(c2.0, c2.1, 0.0).0 {
            c1
        } else {
            c2
        }
    }
}

/// Aggregated 2D grid of signal and per-process background yields ready for side-by-side 3D rendering.
struct LegoGrid {
    x_dim: AxisDim,
    y_dim: AxisDim,
    x_labels: Vec<String>,
    y_labels: Vec<String>,
    /// Signal yield at `[ix][iy]`.
    sig: Vec<Vec<f64>>,
    /// Stacked background process yields at `[ix][iy][proc_idx]`.
    bkg: Vec<Vec<Vec<f64>>>,
    total_sig: f64,
    total_bkg: f64,
    total_fakes: f64,
}

#[derive(Debug, Clone, Copy)]
struct DimVisibility {
    ptisr: bool,
    risr: bool,
    mperp: bool,
    lephad: bool,
    region: bool,
    tier: bool,
}

impl DimVisibility {
    fn from_bins(bins: &[&BinEntry]) -> Self {
        let distinct = |f: fn(&BinEntry) -> &str| -> usize {
            bins.iter()
                .map(|b| f(b))
                .filter(|s| !s.eq_ignore_ascii_case("all") && !s.is_empty())
                .collect::<BTreeSet<_>>()
                .len()
        };
        let any_real = |f: fn(&BinEntry) -> &str| -> bool {
            bins.iter()
                .any(|b| !f(b).eq_ignore_ascii_case("all") && !f(b).is_empty())
        };
        Self {
            ptisr: any_real(|b| &b.meta.ptisr) && distinct(|b| &b.meta.ptisr) > 1,
            risr: any_real(|b| &b.meta.risr) && distinct(|b| &b.meta.risr) > 1,
            mperp: any_real(|b| &b.meta.mperp) && distinct(|b| &b.meta.mperp) > 1,
            lephad: any_real(|b| &b.meta.lephad) && distinct(|b| &b.meta.lephad) > 1,
            region: distinct(|b| &b.meta.region) > 1,
            tier: distinct(|b| &b.meta.tier) > 1,
        }
    }
}

fn format_kinematic_bin_label(b: &BinEntry, vis: DimVisibility, include_reg_tier: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if include_reg_tier && vis.region {
        parts.push(b.meta.region.clone());
    }
    if include_reg_tier && vis.tier {
        parts.push(b.meta.tier.clone());
    }
    if vis.ptisr && !b.meta.ptisr.eq_ignore_ascii_case("all") {
        parts.push(format!("P{}", compact_interval(&b.meta.ptisr)));
    }
    if vis.risr && !b.meta.risr.eq_ignore_ascii_case("all") {
        parts.push(format!("R{}", compact_interval(&b.meta.risr)));
    }
    if vis.mperp && !b.meta.mperp.eq_ignore_ascii_case("all") {
        parts.push(format!("M{}", compact_interval(&b.meta.mperp)));
    }
    if vis.lephad && !b.meta.lephad.eq_ignore_ascii_case("all") {
        parts.push(format!("L{}", compact_interval(&b.meta.lephad)));
    }
    if parts.is_empty() {
        // Check if any single kinematic interval exists even if constant
        for (pfx, val) in [
            ("P", b.meta.ptisr.as_str()),
            ("R", b.meta.risr.as_str()),
            ("M", b.meta.mperp.as_str()),
        ] {
            if !val.eq_ignore_ascii_case("all") && !val.is_empty() {
                parts.push(format!("{pfx}{}", compact_interval(val)));
            }
        }
    }
    if parts.is_empty() {
        b.bin.clone()
    } else {
        parts.join(" ")
    }
}

fn compact_interval(s: &str) -> String {
    s.replace("\u{2013}\u{221E}", "+")
        .replace("-\u{221E}", "+")
        .replace("toinf", "+")
}

fn format_category_display(cat: &str) -> String {
    match cat {
        "OS_ee" => "OS ee".into(),
        "OS_mumu" => "OS \u{03BC}\u{03BC}".into(),
        "OS_emu" => "OS e\u{03BC}".into(),
        "SS" => "SS".into(),
        "minMll_OSSF" => "OSSF".into(),
        "minMll_OSOF" => "OSOF".into(),
        "minMll_SS" => "3L SS".into(),
        "hemispheres_3_1" => "3+1".into(),
        "hemispheres_2_2" => "2+2".into(),
        "sideband" => "Sideband".into(),
        "all" => "All".into(),
        other => other.replace('_', " "),
    }
}

fn axis_value(b: &BinEntry, dim: AxisDim, vis: DimVisibility) -> String {
    match dim {
        AxisDim::Category => b.meta.category.clone(),
        AxisDim::BinIdx => format_kinematic_bin_label(b, vis, false),
        AxisDim::Group => format_kinematic_bin_label(b, vis, true),
        AxisDim::Risr => b.meta.risr.clone(),
        AxisDim::Mperp => b.meta.mperp.clone(),
        AxisDim::Ptisr => b.meta.ptisr.clone(),
        AxisDim::Region => b.meta.region.clone(),
        AxisDim::Tier => b.meta.tier.clone(),
    }
}

fn axis_display_label(raw: &str, dim: AxisDim) -> String {
    match dim {
        AxisDim::Category => format_category_display(raw),
        AxisDim::Ptisr | AxisDim::Risr | AxisDim::Mperp => compact_interval(raw),
        _ => raw.replace('_', " "),
    }
}

fn sort_axis_keys(keys: &mut [String], dim: AxisDim) {
    match dim {
        AxisDim::Ptisr | AxisDim::Risr | AxisDim::Mperp => {
            keys.sort_by(|a, b| {
                let (ka, loa, hia) = interval_sort_key(a);
                let (kb, lob, hib) = interval_sort_key(b);
                ka.cmp(&kb)
                    .then_with(|| loa.total_cmp(&lob))
                    .then_with(|| hia.total_cmp(&hib))
                    .then_with(|| cmp_natural(a, b))
            });
        }
        AxisDim::Category | AxisDim::Region | AxisDim::Tier | AxisDim::BinIdx | AxisDim::Group => {
            // Preserve the already-canonical insertion order from sorted dataset bins!
        }
    }
}

fn choose_axes(
    bins: &[&BinEntry],
    req_x: Option<AxisDim>,
    req_y: Option<AxisDim>,
) -> (AxisDim, AxisDim) {
    if let (Some(x), Some(y)) = (req_x, req_y) {
        return (x, y);
    }
    let n_cats = bins
        .iter()
        .map(|b| b.meta.category.as_str())
        .collect::<BTreeSet<_>>()
        .len();
    let n_regs = bins
        .iter()
        .map(|b| b.meta.region.as_str())
        .collect::<BTreeSet<_>>()
        .len();
    let n_risr = bins
        .iter()
        .map(|b| b.meta.risr.as_str())
        .filter(|s| !s.eq_ignore_ascii_case("all"))
        .collect::<BTreeSet<_>>()
        .len();
    let n_mperp = bins
        .iter()
        .map(|b| b.meta.mperp.as_str())
        .filter(|s| !s.eq_ignore_ascii_case("all"))
        .collect::<BTreeSet<_>>()
        .len();

    let (def_x, def_y) = if n_cats > 1 {
        (AxisDim::Category, AxisDim::BinIdx)
    } else if n_regs > 1 {
        (AxisDim::Region, AxisDim::BinIdx)
    } else if n_risr > 1 && n_mperp > 1 {
        (AxisDim::Risr, AxisDim::Mperp)
    } else {
        (AxisDim::BinIdx, AxisDim::Category)
    };

    match (req_x, req_y) {
        (Some(x), None) => {
            let y = if x == def_y {
                if x == AxisDim::BinIdx {
                    AxisDim::Category
                } else {
                    AxisDim::BinIdx
                }
            } else {
                def_y
            };
            (x, y)
        }
        (None, Some(y)) => {
            let x = if y == def_x {
                if y == AxisDim::Category {
                    AxisDim::BinIdx
                } else {
                    AxisDim::Category
                }
            } else {
                def_x
            };
            (x, y)
        }
        _ => (def_x, def_y),
    }
}

fn build_grid(
    active_procs: &[ProcessInfo],
    use_fake_map: bool,
    bins: &[&BinEntry],
    signal_key: &str,
    req_x: Option<AxisDim>,
    req_y: Option<AxisDim>,
) -> LegoGrid {
    let (x_dim, y_dim) = choose_axes(bins, req_x, req_y);
    let vis = DimVisibility::from_bins(bins);

    let mut x_raw: Vec<String> = Vec::new();
    let mut y_raw: Vec<String> = Vec::new();
    let mut x_seen: BTreeSet<String> = BTreeSet::new();
    let mut y_seen: BTreeSet<String> = BTreeSet::new();

    for b in bins {
        let xv = axis_value(b, x_dim, vis);
        if x_seen.insert(xv.clone()) {
            x_raw.push(xv);
        }
        let yv = axis_value(b, y_dim, vis);
        if y_seen.insert(yv.clone()) {
            y_raw.push(yv);
        }
    }
    sort_axis_keys(&mut x_raw, x_dim);
    sort_axis_keys(&mut y_raw, y_dim);

    if x_raw.is_empty() {
        x_raw.push("All".into());
    }
    if y_raw.is_empty() {
        y_raw.push("All".into());
    }

    let x_index: BTreeMap<&str, usize> = x_raw
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let y_index: BTreeMap<&str, usize> = y_raw
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();

    let nx = x_raw.len();
    let ny = y_raw.len();
    let n_procs = active_procs.len();

    let mut sig = vec![vec![0.0; ny]; nx];
    let mut bkg = vec![vec![vec![0.0; n_procs]; ny]; nx];
    let mut total_sig = 0.0;
    let mut total_bkg = 0.0;
    let mut total_fakes = 0.0;

    for b in bins {
        let xv = axis_value(b, x_dim, vis);
        let yv = axis_value(b, y_dim, vis);
        let ix = x_index[xv.as_str()];
        let iy = y_index[yv.as_str()];
        if !signal_key.is_empty() {
            let sv = b.signals.get(signal_key).copied().unwrap_or(0.0);
            if sv.is_finite() {
                sig[ix][iy] += sv;
                total_sig += sv;
            }
        }
        let bkg_source = if use_fake_map { &b.bkg_by_fake } else { &b.bkg };
        for (ip, p) in active_procs.iter().enumerate() {
            let bv = bkg_source.get(&p.key).copied().unwrap_or(0.0);
            if bv.is_finite() {
                bkg[ix][iy][ip] += bv;
            }
        }
        total_bkg += b.total_bkg;
        total_fakes += b.total_fakes;
    }

    let x_labels = x_raw
        .iter()
        .map(|s| axis_display_label(s, x_dim))
        .collect();
    let y_labels = y_raw
        .iter()
        .map(|s| axis_display_label(s, y_dim))
        .collect();

    LegoGrid {
        x_dim,
        y_dim,
        x_labels,
        y_labels,
        sig,
        bkg,
        total_sig,
        total_bkg,
        total_fakes,
    }
}

/// Scale RGB brightness uniformly (clamped to `[0, 1]`) for directional 3D face shading.
fn shade_color(c: Color, factor: f64) -> Color {
    Color(
        (c.0 * factor).clamp(0.0, 1.0),
        (c.1 * factor).clamp(0.0, 1.0),
        (c.2 * factor).clamp(0.0, 1.0),
    )
}

/// Format a numeric yield cleanly for headers and Z-axis ticks.
fn fmt_yield(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let a = v.abs();
    if a == 0.0 {
        "0".into()
    } else if a >= 10000.0 {
        format!("{:.0}", v)
    } else if a >= 10.0 {
        format!("{:.1}", v)
    } else {
        format!("{:.2}", v)
    }
}

/// Format a Z-axis tick cleanly (concise, no trailing `.0`, `k` suffix for large numbers).
fn fmt_tick(v: f64) -> String {
    if v.abs() < 1e-12 {
        return "0".into();
    }
    if v >= 1_000_000.0 {
        let m = v / 1_000_000.0;
        return format!("{}M", trim_num(m, 1));
    }
    if v >= 10_000.0 {
        let k = v / 1_000.0;
        return format!("{}k", trim_num(k, 1));
    }
    if v >= 10.0 {
        trim_num(v, 1)
    } else if v >= 1.0 {
        trim_num(v, 2)
    } else {
        trim_num(v, 3)
    }
}

fn trim_num(v: f64, decimals: usize) -> String {
    let s = format!("{v:.*}", decimals);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars || max_chars < 3 {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('\u{2026}');
    out
}

/// Convert Unicode physics glyphs used in JSON/HTML labels into ROOT `#` TLatex tokens so
/// [`Latex`] renders them with exact Symbol/bold metrics in PDF, PNG, and SVG outputs.
fn unicode_to_tlatex(s: &str) -> String {
    s.replace("t\u{0304}", "#bar{t}")
        .replace("q\u{0304}", "#bar{q}")
        .replace("b\u{0304}", "#bar{b}")
        .replace("e\u{00B1}", "e^{#pm}")
        .replace("\u{03BC}\u{00B1}", "#mu^{#pm}")
        .replace("\u{0394}", "#Delta")
        .replace("\u{03BC}", "#mu")
        .replace("\u{03B3}", "#gamma")
        .replace("\u{00B1}", "#pm")
        .replace("\u{221E}", "#infty")
        .replace("\u{03A3}", "#Sigma")
        .replace("\u{207B}\u{00B9}", "^{-1}")
}

/// Z-axis scaling (either linear `[0, z_top]` or `log10(1 + z)`).
struct ZScale {
    log_z: bool,
    top: f64,
    ticks: Vec<(f64, String)>, // (z_norm in 0..=1, tick text)
}

impl ZScale {
    fn build(raw_max: f64, log_z: bool) -> Self {
        let max_v = if raw_max.is_finite() && raw_max > 0.0 {
            raw_max
        } else {
            1.0
        };
        if !log_z {
            let (_, _, _, step) = optimize(0.0, max_v * 1.06, 6);
            let step = if step > 0.0 && step.is_finite() {
                step
            } else {
                1.0
            };
            let n_steps = ((max_v * 1.04) / step).ceil().max(2.0) as usize;
            let top = (n_steps as f64) * step;
            let stride = if n_steps > 7 { 2 } else { 1 };
            let mut ticks = Vec::new();
            for i in (0..=n_steps).step_by(stride) {
                let val = (i as f64) * step;
                ticks.push(((val / top).clamp(0.0, 1.0), fmt_tick(val)));
            }
            if ticks.last().is_none_or(|(t, _)| *t < 0.999) {
                ticks.push((1.0, fmt_tick(top)));
            }
            Self {
                log_z: false,
                top,
                ticks,
            }
        } else {
            let log_top = (1.0 + max_v * 1.15).log10().max(0.35);
            let candidates: [f64; 22] = [
                0.0, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0,
                5_000.0, 10_000.0, 20_000.0, 50_000.0, 100_000.0, 200_000.0, 500_000.0,
                1_000_000.0, 5_000_000.0,
            ];
            let mut ticks: Vec<(f64, String)> = Vec::new();
            let mut last_t = -1.0_f64;
            for &val in &candidates {
                let t = (1.0 + val).log10() / log_top;
                if t > 1.001 {
                    break;
                }
                if last_t < 0.0 || (t - last_t) >= 0.14 {
                    ticks.push((t.clamp(0.0, 1.0), fmt_tick(val)));
                    last_t = t;
                }
            }
            if ticks.len() < 2 {
                ticks.push((1.0, fmt_tick(10f64.powf(log_top) - 1.0)));
            }
            Self {
                log_z: true,
                top: log_top,
                ticks,
            }
        }
    }

    fn map(&self, value: f64) -> f64 {
        let v = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        if self.log_z {
            ((1.0 + v).log10() / self.top).clamp(0.0, 1.0)
        } else {
            (v / self.top).clamp(0.0, 1.0)
        }
    }
}

/// Draw a single 3D rectangular prism `[x0, x1] × [y0, y1] × [z0, z1]` with 3-face directional lighting.
#[allow(clippy::too_many_arguments)]
fn draw_bar_segment(
    c: &mut Canvas,
    proj: &Projection3d,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    z0: f64,
    z1: f64,
    base_color: Color,
    edge_stroke: &StrokeStyle,
) {
    if z1 - z0 <= 1e-6 {
        return;
    }
    let (front_x, nx_sign) = if proj.view.0 < 0.0 {
        (x0, -1.0)
    } else {
        (x1, 1.0)
    };
    let (front_y, ny_sign) = if proj.view.1 < 0.0 {
        (y0, -1.0)
    } else {
        (y1, 1.0)
    };

    // Determine which visible vertical face points more toward screen-left (0.85x) vs screen-right (0.70x)
    let dot_x = nx_sign * proj.right.0;
    let dot_y = ny_sign * proj.right.1;
    let (shade_x, shade_y) = if dot_x <= dot_y {
        (0.85, 0.70)
    } else {
        (0.70, 0.85)
    };

    let face_x = [
        proj.project(front_x, y0, z0),
        proj.project(front_x, y1, z0),
        proj.project(front_x, y1, z1),
        proj.project(front_x, y0, z1),
    ];
    let face_y = [
        proj.project(x0, front_y, z0),
        proj.project(x1, front_y, z0),
        proj.project(x1, front_y, z1),
        proj.project(x0, front_y, z1),
    ];
    let face_top = [
        proj.project(x0, y0, z1),
        proj.project(x1, y0, z1),
        proj.project(x1, y1, z1),
        proj.project(x0, y1, z1),
    ];

    let col_x = shade_color(base_color, shade_x);
    let col_y = shade_color(base_color, shade_y);
    let col_top = shade_color(base_color, 1.00);

    c.fill(&face_x, col_x);
    c.polygon_styled(&face_x, edge_stroke.clone());

    c.fill(&face_y, col_y);
    c.polygon_styled(&face_y, edge_stroke.clone());

    c.fill(&face_top, col_top);
    c.polygon_styled(&face_top, edge_stroke.clone());
}

/// Draw the auto-flipping 3-wall back axis cage, subtle floor category bands, gridlines, and Z ticks.
#[allow(clippy::too_many_arguments)]
fn draw_back_cage(
    c: &mut Canvas,
    pad: &Pad,
    font: u16,
    proj: &Projection3d,
    nx: usize,
    ny: usize,
    z_scale: &ZScale,
    panel_x0: f64,
) {
    let (bx, by) = proj.back_walls();
    let (fx, fy) = (1.0 - bx, 1.0 - by);

    let floor_even = Color::hex("#F8FAFC").unwrap();
    let floor_odd = Color::hex("#F1F5F9").unwrap();
    let wall_fill = Color::hex("#FAFBFD").unwrap();
    let grid_stroke = Stroke::solid(Color::hex("#E2E8F0").unwrap(), 0.85);
    let cage_edge = Stroke::solid(Color::hex("#94A3B8").unwrap(), 1.0);
    let front_axis = Stroke::solid(Color::hex("#475569").unwrap(), 1.25);
    let tick_color = Color::hex("#334155").unwrap();
    let title_color = Color::hex("#1E293B").unwrap();

    // 1. Subtle alternating floor bands along X
    for ix in 0..nx.max(1) {
        let x0 = ix as f64 / nx.max(1) as f64;
        let x1 = (ix + 1) as f64 / nx.max(1) as f64;
        let quad = [
            proj.project(x0, 0.0, 0.0),
            proj.project(x1, 0.0, 0.0),
            proj.project(x1, 1.0, 0.0),
            proj.project(x0, 1.0, 0.0),
        ];
        c.fill(&quad, if ix % 2 == 0 { floor_even } else { floor_odd });
    }

    // 2. Back vertical walls (x = bx, y = by)
    let wall_x = [
        proj.project(bx, 0.0, 0.0),
        proj.project(bx, 1.0, 0.0),
        proj.project(bx, 1.0, 1.0),
        proj.project(bx, 0.0, 1.0),
    ];
    let wall_y = [
        proj.project(0.0, by, 0.0),
        proj.project(1.0, by, 0.0),
        proj.project(1.0, by, 1.0),
        proj.project(0.0, by, 1.0),
    ];
    c.fill(&wall_x, wall_fill);
    c.fill(&wall_y, wall_fill);

    // 3. Floor gridlines (along X and Y cell boundaries)
    for ix in 1..nx {
        let u = ix as f64 / nx as f64;
        let p0 = proj.project(u, 0.0, 0.0);
        let p1 = proj.project(u, 1.0, 0.0);
        c.line(p0.0, p0.1, p1.0, p1.1, &grid_stroke);
        // Vertical line up the back Y wall
        let w0 = proj.project(u, by, 0.0);
        let w1 = proj.project(u, by, 1.0);
        c.line(w0.0, w0.1, w1.0, w1.1, &grid_stroke);
    }
    for iy in 1..ny {
        let v = iy as f64 / ny as f64;
        let p0 = proj.project(0.0, v, 0.0);
        let p1 = proj.project(1.0, v, 0.0);
        c.line(p0.0, p0.1, p1.0, p1.1, &grid_stroke);
        // Vertical line up the back X wall
        let w0 = proj.project(bx, v, 0.0);
        let w1 = proj.project(bx, v, 1.0);
        c.line(w0.0, w0.1, w1.0, w1.1, &grid_stroke);
    }

    // 4. Horizontal Z gridlines across both back walls + Z tick labels on outer-left vertical edge
    let (zx, zy) = proj.z_axis_corner();
    let tick_stroke = Stroke::solid(Color::hex("#475569").unwrap(), 1.0);
    let mut min_label_x = proj.project(zx, zy, 0.0).0;

    for &(zt, ref label) in &z_scale.ticks {
        // Horizontal line on back X wall
        let a0 = proj.project(bx, 0.0, zt);
        let a1 = proj.project(bx, 1.0, zt);
        c.line(a0.0, a0.1, a1.0, a1.1, &grid_stroke);

        // Horizontal line on back Y wall
        let b0 = proj.project(0.0, by, zt);
        let b1 = proj.project(1.0, by, zt);
        c.line(b0.0, b0.1, b1.0, b1.1, &grid_stroke);

        // Tick mark & label at left vertical silhouette corner
        let pt = proj.project(zx, zy, zt);
        c.line(pt.0, pt.1, pt.0 - 6.0, pt.1, &tick_stroke);
        let y_nudge = if zt < 1e-6 { -4.5 } else { 0.0 };
        let lbl = Latex::new(label, pt.0 - 10.5, pt.1 + y_nudge, 11.5 / pad.height, font, 32)
            .color(tick_color);
        let sz = lbl.size(pad);
        min_label_x = min_label_x.min(pt.0 - 10.5 - sz.width);
        lbl.draw(c, pad);
    }

    // 5. Crisp cage perimeter lines
    let draw_seg = |c: &mut Canvas, p0: (f64, f64), p1: (f64, f64), st: &Stroke| {
        c.line(p0.0, p0.1, p1.0, p1.1, st);
    };
    // Back corner vertical spine and top wall rims
    draw_seg(c, proj.project(bx, by, 0.0), proj.project(bx, by, 1.0), &cage_edge);
    draw_seg(c, proj.project(bx, fy, 0.0), proj.project(bx, fy, 1.0), &cage_edge);
    draw_seg(c, proj.project(fx, by, 0.0), proj.project(fx, by, 1.0), &cage_edge);
    draw_seg(c, proj.project(bx, 0.0, 1.0), proj.project(bx, 1.0, 1.0), &cage_edge);
    draw_seg(c, proj.project(0.0, by, 1.0), proj.project(1.0, by, 1.0), &cage_edge);
    // Floor back edges
    draw_seg(c, proj.project(bx, 0.0, 0.0), proj.project(bx, 1.0, 0.0), &cage_edge);
    draw_seg(c, proj.project(0.0, by, 0.0), proj.project(1.0, by, 0.0), &cage_edge);
    // Prominent front floor axes + Z axis spine
    draw_seg(c, proj.project(0.0, fy, 0.0), proj.project(1.0, fy, 0.0), &front_axis);
    draw_seg(c, proj.project(fx, 0.0, 0.0), proj.project(fx, 1.0, 0.0), &front_axis);
    draw_seg(c, proj.project(zx, zy, 0.0), proj.project(zx, zy, 1.0), &front_axis);

    // 6. Rotated Z-axis title cleanly left of tick labels
    let z_mid = proj.project(zx, zy, 0.5);
    let z_title = if z_scale.log_z {
        "Yield  [log_{10}(1 + y)]"
    } else {
        "Yield"
    };
    let z_title_x = (min_label_x - 14.0).max(panel_x0 + 16.0);
    Latex::new(z_title, z_title_x, z_mid.1, 12.0 / pad.height, font, 22)
        .angle(90.0)
        .color(title_color)
        .draw(c, pad);
}

/// Draw thinned, non-overlapping X and Y floor tick labels and axis titles.
#[allow(clippy::too_many_arguments)]
fn draw_floor_axes(
    c: &mut Canvas,
    pad: &Pad,
    font: u16,
    proj: &Projection3d,
    grid: &LegoGrid,
    panel_x0: f64,
    panel_x1: f64,
    panel_y1: f64,
) {
    let (bx, by) = proj.back_walls();
    let (fx, fy) = (1.0 - bx, 1.0 - by);
    let tick_stroke = Stroke::solid(Color::hex("#475569").unwrap(), 1.0);
    let tick_color = Color::hex("#334155").unwrap();
    let title_color = Color::hex("#0F172A").unwrap();

    // Helper for one horizontal floor axis (either X along y = fy, or Y along x = fx)
    let draw_edge = |c: &mut Canvas,
                     labels: &[String],
                     title: &str,
                     is_x: bool| {
        let n = labels.len();
        if n == 0 {
            return;
        }
        let (p_start, p_end, p_mid, p_out) = if is_x {
            let out_dir = if fy == 0.0 { -0.10 } else { 0.10 };
            (
                proj.project(0.0, fy, 0.0),
                proj.project(1.0, fy, 0.0),
                proj.project(0.5, fy, 0.0),
                proj.project(0.5, fy + out_dir, 0.0),
            )
        } else {
            let out_dir = if fx == 0.0 { -0.10 } else { 0.10 };
            (
                proj.project(fx, 0.0, 0.0),
                proj.project(fx, 1.0, 0.0),
                proj.project(fx, 0.5, 0.0),
                proj.project(fx + out_dir, 0.5, 0.0),
            )
        };
        let odx = p_out.0 - p_mid.0;
        let ody = p_out.1 - p_mid.1;
        let olen = odx.hypot(ody).max(1e-6);
        let (ox, oy) = (odx / olen, ody / olen);

        let edx = (p_end.0 - p_start.0).abs();
        let edy = (p_end.1 - p_start.1).abs();
        let edge_len = edx.hypot(edy).max(1.0);
        // Require wider spacing when edge runs nearly horizontal, tighter when steep
        let min_gap = (16.0 * (edy / edge_len) + 34.0 * (edx / edge_len)).max(16.0);
        let stride = ((n as f64 * min_gap) / edge_len).ceil().max(1.0) as usize;

        let align: u8 = if ox > 0.22 {
            12
        } else if ox < -0.22 {
            32
        } else {
            23
        };
        let max_chars = if n <= 6 { 18 } else { 24 };
        let font_sz = if n <= 8 { 10.5 } else { 9.5 } / pad.height;

        let mut max_y_used = p_mid.1;
        for (i, raw_label) in labels.iter().enumerate() {
            let t = (i as f64 + 0.5) / n as f64;
            let base = if is_x {
                proj.project(t, fy, 0.0)
            } else {
                proj.project(fx, t, 0.0)
            };
            // Tick mark on every cell (short) and slightly longer on labeled cells
            let is_labeled = i % stride == 0 || (n <= 8);
            let tick_len = if is_labeled { 6.0 } else { 2.5 };
            c.line(
                base.0,
                base.1,
                base.0 + ox * tick_len,
                base.1 + oy * tick_len,
                &tick_stroke,
            );
            if !is_labeled {
                continue;
            }
            let down_nudge = if oy > 0.0 { 5.0 } else { 0.0 };
            let mut lx = base.0 + ox * 14.5;
            let mut ly = base.1 + oy * 14.5 + down_nudge;
            // Choose truncation budget based on real horizontal space to the panel edge
            let avail_w = match align / 10 {
                1 => (panel_x1 - lx - 10.0).max(40.0),
                3 => (lx - panel_x0 - 10.0).max(40.0),
                _ => (panel_x1 - panel_x0 - 20.0).max(40.0),
            };
            let char_budget = ((avail_w / 5.4).floor() as usize).clamp(8, max_chars);
            let text = unicode_to_tlatex(&truncate_label(raw_label, char_budget));
            let est_w = Latex::new(&text, 0.0, 0.0, font_sz, font, align)
                .size(pad)
                .width;
            match align / 10 {
                1 => lx = lx.min(panel_x1 - est_w - 8.0).max(panel_x0 + 8.0),
                3 => lx = lx.max(panel_x0 + est_w + 8.0).min(panel_x1 - 8.0),
                _ => lx = lx.clamp(panel_x0 + 0.5 * est_w + 8.0, panel_x1 - 0.5 * est_w - 8.0),
            }
            ly = ly.min(panel_y1 - 24.0);
            max_y_used = max_y_used.max(ly);
            Latex::new(&text, lx, ly, font_sz, font, align)
                .color(tick_color)
                .draw(c, pad);
        }

        // Axis title positioned cleanly beyond the tick labels
        let mut tx = p_mid.0 + ox * 46.0;
        let mut ty = (p_mid.1 + oy * 40.0).max(max_y_used + 17.0);
        tx = tx.clamp(panel_x0 + 58.0, panel_x1 - 58.0);
        ty = ty.min(panel_y1 - 10.0);
        Latex::new(title, tx, ty, 11.5 / pad.height, font, 22)
            .color(title_color)
            .draw(c, pad);
    };

    draw_edge(c, &grid.x_labels, grid.x_dim.title(), true);
    if grid.y_labels.len() > 1 || grid.y_labels.first().is_some_and(|s| s != "All") {
        draw_edge(c, &grid.y_labels, grid.y_dim.title(), false);
    }
}

/// Render a crisp landscape side-by-side 3D figure (Left: Signal ONLY, Right: Background ONLY).
pub fn render_static_lego(
    dataset: &Yields3dDataset,
    opts: &StaticOptions,
) -> Result<Canvas, String> {
    let region = dataset.resolve_default_region(opts.region.as_deref());
    let tier = dataset.resolve_default_tier(&region, opts.tier.as_deref());
    let signal_key =
        dataset.resolve_default_signal_in_slice(&region, &tier, opts.signal_select.as_deref());
    let signal_info: Option<&SignalInfo> = dataset.signals.iter().find(|s| s.key == signal_key);

    let filtered: Vec<&BinEntry> = dataset
        .bins
        .iter()
        .filter(|b| bin_matches_region(b, &region) && bin_matches_tier(b, &tier))
        .collect();
    if filtered.is_empty() {
        return Err(format!(
            "no bins match region='{region}' and tier='{tier}'"
        ));
    }

    let bkg_mode = dataset.resolve_default_bkg_mode(opts.bkg_mode);
    let use_fake_map = bkg_mode == BkgMode::Fake && !dataset.fakes.is_empty();
    let active_procs: &[ProcessInfo] = if use_fake_map {
        &dataset.fakes
    } else {
        &dataset.processes
    };

    let grid = build_grid(
        active_procs,
        use_fake_map,
        &filtered,
        &signal_key,
        opts.x_axis,
        opts.y_axis,
    );
    let nx = grid.x_labels.len();
    let ny = grid.y_labels.len();

    // Compute per-panel Z maxima
    let sig_max = grid
        .sig
        .iter()
        .flat_map(|col| col.iter())
        .copied()
        .filter(|v| v.is_finite())
        .fold(0.0_f64, f64::max);

    let bkg_max = grid
        .bkg
        .iter()
        .flat_map(|col| col.iter())
        .map(|stack| {
            stack
                .iter()
                .copied()
                .filter(|v| v.is_finite() && *v > 0.0)
                .sum::<f64>()
        })
        .fold(0.0_f64, f64::max);

    let (sig_zmax, bkg_zmax) = if opts.match_z {
        let m = sig_max.max(bkg_max);
        (m, m)
    } else {
        (sig_max, bkg_max)
    };
    let z_scale_sig = ZScale::build(sig_zmax, opts.log_z);
    let z_scale_bkg = ZScale::build(bkg_zmax, opts.log_z);

    let mut c = Canvas::new(CANVAS_W, CANVAS_H, PT_PER_PX);
    let pad = Pad {
        height: CANVAS_H,
        ttf_height: CANVAS_H,
    };
    let font = if opts.experiment == Experiment::Lhcb {
        132
    } else {
        42
    };
    let bold_font = if font == 132 { 132 } else { 62 };

    // Colors
    let ink = Color::hex("#0F172A").unwrap();
    let muted = Color::hex("#475569").unwrap();
    let border = Color::hex("#CBD5E1").unwrap();
    let header_bg = Color::hex("#F8FAFC").unwrap();
    let divider = Color::hex("#E2E8F0").unwrap();
    let bar_edge = StrokeStyle::solid(Color::hex("#1E293B").unwrap(), 0.7).with_join(LineJoin::Round);

    // -------------------------------------------------------------------------
    // Top Header Bar
    // -------------------------------------------------------------------------
    if !opts.cms_label.is_empty() {
        Latex::new(&opts.cms_label, 26.0, 36.0, 21.0 / CANVAS_H, font, 11)
            .color(ink)
            .draw(&mut c, &pad);
    }
    if !opts.lumi_label.is_empty() {
        Latex::new(
            &opts.lumi_label,
            CANVAS_W - 26.0,
            36.0,
            16.0 / CANVAS_H,
            font,
            31,
        )
        .color(muted)
        .draw(&mut c, &pad);
    }

    let auto_slice = match (region.as_str(), tier.as_str()) {
        ("__ALL__", "__ALL__") => "All bins".to_string(),
        ("__MAIN__", "__ALL__") => "Main signal regions".to_string(),
        ("__ALL__", t) => format!("All regions ({t})"),
        ("__MAIN__", t) => format!("Main regions ({t})"),
        (r, "__ALL__") => r.replace('_', " "),
        (r, t) => format!("{} {t}", r.replace('_', " ")),
    };
    let center_title = opts
        .title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| format!("{auto_slice}  \u{2014}  Signal vs. Background"));
    Latex::new(
        &center_title,
        0.5 * CANVAS_W,
        if opts.subtitle.as_deref().is_some_and(|s| !s.is_empty()) {
            26.0
        } else {
            34.0
        },
        17.5 / CANVAS_H,
        bold_font,
        22,
    )
    .color(ink)
    .draw(&mut c, &pad);

    if let Some(sub) = opts.subtitle.as_deref().filter(|s| !s.is_empty()) {
        Latex::new(sub, 0.5 * CANVAS_W, 45.0, 11.5 / CANVAS_H, font, 22)
            .color(muted)
            .draw(&mut c, &pad);
    }
    c.line(24.0, 54.0, CANVAS_W - 24.0, 54.0, &Stroke::solid(divider, 1.0));

    // -------------------------------------------------------------------------
    // Side-by-Side Panel Geometry
    // -------------------------------------------------------------------------
    let panel_y0 = 64.0;
    let panel_y1 = 584.0;
    let panel_h = panel_y1 - panel_y0;
    let left_x0 = 24.0;
    let left_x1 = 708.0;
    let right_x0 = 732.0;
    let right_x1 = 1416.0;
    let panel_w = left_x1 - left_x0;
    let hdr_h = 36.0;

    let sig_color = signal_info
        .and_then(|s| Color::hex(&s.color))
        .unwrap_or_else(|| Color::hex("#D94E28").unwrap());

    let mode_tag = match (opts.log_z, opts.match_z) {
        (true, true) => "  [log Z, matched]",
        (true, false) => "  [log Z]",
        (false, true) => "  [matched Z]",
        (false, false) => "",
    };

    // Draw panel cards + headers
    let draw_panel_frame = |c: &mut Canvas,
                            x0: f64,
                            swatch: Option<Color>,
                            title_text: &str,
                            stat_text: &str| {
        c.rounded_rect(
            x0,
            panel_y0,
            panel_w,
            panel_h,
            6.0,
            Some(Color::WHITE),
            1.0,
            None,
        );
        c.rounded_rect(
            x0,
            panel_y0,
            panel_w,
            hdr_h,
            6.0,
            Some(header_bg),
            1.0,
            None,
        );
        // Square off the bottom corners of the header strip cleanly before drawing the outer card border
        c.rect(
            x0,
            panel_y0 + hdr_h - 6.0,
            panel_w,
            6.0,
            Some(header_bg),
            None,
        );
        c.line(
            x0,
            panel_y0 + hdr_h,
            x0 + panel_w,
            panel_y0 + hdr_h,
            &Stroke::solid(divider, 1.0),
        );
        c.rounded_rect(
            x0,
            panel_y0,
            panel_w,
            panel_h,
            6.0,
            None,
            0.0,
            Some(&Stroke::solid(border, 1.0)),
        );
        let mut tx = x0 + 14.0;
        if let Some(col) = swatch {
            c.rect(
                tx,
                panel_y0 + 11.0,
                13.0,
                13.0,
                Some(col),
                Some(&Stroke::solid(Color::hex("#1E293B").unwrap(), 0.7)),
            );
            tx += 20.0;
        }
        Latex::new(
            title_text,
            tx,
            panel_y0 + 0.5 * hdr_h,
            14.0 / CANVAS_H,
            bold_font,
            12,
        )
        .color(ink)
        .draw(c, &pad);
        Latex::new(
            stat_text,
            x0 + panel_w - 14.0,
            panel_y0 + 0.5 * hdr_h,
            12.5 / CANVAS_H,
            font,
            32,
        )
        .color(muted)
        .draw(c, &pad);
    };

    let sig_panel_title = match signal_info {
        Some(s) => format!(
            "Signal: {}",
            unicode_to_tlatex(&truncate_label(&s.label, 34))
        ),
        None => "Signal".to_string(),
    };
    let sig_stat = format!("#Sigma = {}{mode_tag}", fmt_yield(grid.total_sig));
    draw_panel_frame(&mut c, left_x0, Some(sig_color), &sig_panel_title, &sig_stat);

    let has_dual_partition = !dataset.fakes.is_empty() && dataset.has_sm_processes();
    let partition_tag = if has_dual_partition {
        match bkg_mode {
            BkgMode::Process => "  [By Process]",
            BkgMode::Fake => "  [By Fake]",
        }
    } else {
        ""
    };
    let bkg_stat = if grid.total_bkg > 0.0 && grid.total_fakes > 0.0 {
        let fake_pct = (100.0 * grid.total_fakes / grid.total_bkg).clamp(0.0, 100.0);
        format!(
            "#Sigma = {}, {:.1}% fake{partition_tag}{mode_tag}",
            fmt_yield(grid.total_bkg),
            fake_pct
        )
    } else {
        format!("#Sigma = {}{partition_tag}{mode_tag}", fmt_yield(grid.total_bkg))
    };
    draw_panel_frame(&mut c, right_x0, None, "Background", &bkg_stat);

    // -------------------------------------------------------------------------
    // 3D Panels (identical footprint, back-to-front painter's order)
    // -------------------------------------------------------------------------
    let vp_pad_l = 74.0;
    let vp_pad_r = 26.0;
    let vp_pad_t = hdr_h + 14.0;
    let vp_pad_b = 58.0;

    let proj_left = Projection3d::fit(
        opts.yaw_deg,
        opts.pitch_deg,
        nx,
        ny,
        left_x0 + vp_pad_l,
        panel_y0 + vp_pad_t,
        panel_w - vp_pad_l - vp_pad_r,
        panel_h - vp_pad_t - vp_pad_b,
    );
    let proj_right = Projection3d::fit(
        opts.yaw_deg,
        opts.pitch_deg,
        nx,
        ny,
        right_x0 + vp_pad_l,
        panel_y0 + vp_pad_t,
        panel_w - vp_pad_l - vp_pad_r,
        panel_h - vp_pad_t - vp_pad_b,
    );

    let (x_order, y_order) = proj_left.back_to_front_indices(nx, ny);
    let cell_w = 1.0 / nx.max(1) as f64;
    let cell_d = 1.0 / ny.max(1) as f64;
    let bar_margin = 0.14;

    // LEFT PANEL: Signal ONLY
    draw_back_cage(&mut c, &pad, font, &proj_left, nx, ny, &z_scale_sig, left_x0);
    for &ix in &x_order {
        let bx0 = (ix as f64 + bar_margin) * cell_w;
        let bx1 = (ix as f64 + 1.0 - bar_margin) * cell_w;
        for &iy in &y_order {
            let val = grid.sig[ix][iy];
            if val <= 0.0 || !val.is_finite() {
                continue;
            }
            let by0 = (iy as f64 + bar_margin) * cell_d;
            let by1 = (iy as f64 + 1.0 - bar_margin) * cell_d;
            let z1 = z_scale_sig.map(val);
            draw_bar_segment(
                &mut c,
                &proj_left,
                bx0,
                bx1,
                by0,
                by1,
                0.0,
                z1,
                sig_color,
                &bar_edge,
            );
        }
    }
    draw_floor_axes(
        &mut c, &pad, font, &proj_left, &grid, left_x0, left_x1, panel_y1,
    );
    if signal_info.is_none() {
        Latex::new(
            "No signal process found in input",
            left_x0 + 0.5 * panel_w,
            panel_y0 + 0.5 * panel_h,
            13.5 / CANVAS_H,
            font,
            22,
        )
        .color(muted)
        .draw(&mut c, &pad);
    }

    // RIGHT PANEL: Background ONLY (stacked by active partition: By Process or By Fake)
    let proc_colors: Vec<Color> = active_procs
        .iter()
        .map(|p| Color::hex(&p.color).unwrap_or(Color(0.3, 0.47, 0.65)))
        .collect();

    draw_back_cage(&mut c, &pad, font, &proj_right, nx, ny, &z_scale_bkg, right_x0);
    for &ix in &x_order {
        let bx0 = (ix as f64 + bar_margin) * cell_w;
        let bx1 = (ix as f64 + 1.0 - bar_margin) * cell_w;
        for &iy in &y_order {
            let by0 = (iy as f64 + bar_margin) * cell_d;
            let by1 = (iy as f64 + 1.0 - bar_margin) * cell_d;
            let mut cum = 0.0_f64;
            for (ip, &val) in grid.bkg[ix][iy].iter().enumerate() {
                if val <= 0.0 || !val.is_finite() {
                    continue;
                }
                let z0 = z_scale_bkg.map(cum);
                cum += val;
                let z1 = z_scale_bkg.map(cum);
                draw_bar_segment(
                    &mut c,
                    &proj_right,
                    bx0,
                    bx1,
                    by0,
                    by1,
                    z0,
                    z1,
                    proc_colors[ip],
                    &bar_edge,
                );
            }
        }
    }
    draw_floor_axes(
        &mut c, &pad, font, &proj_right, &grid, right_x0, right_x1, panel_y1,
    );

    // -------------------------------------------------------------------------
    // Bottom Legend Strip
    // -------------------------------------------------------------------------
    draw_bottom_legend(
        &mut c,
        &pad,
        font,
        signal_info,
        sig_color,
        active_procs,
        &proc_colors,
    );

    Ok(c)
}

fn draw_bottom_legend(
    c: &mut Canvas,
    pad: &Pad,
    font: u16,
    signal_info: Option<&SignalInfo>,
    sig_color: Color,
    processes: &[ProcessInfo],
    proc_colors: &[Color],
) {
    let ink = Color::hex("#1E293B").unwrap();
    let swatch_border = Stroke::solid(Color::hex("#1E293B").unwrap(), 0.7);
    let sz = 12.0 / CANVAS_H;

    let mut items: Vec<(Color, String)> = Vec::new();
    if let Some(sig) = signal_info {
        items.push((
            sig_color,
            format!(
                "Signal: {}",
                unicode_to_tlatex(&truncate_label(&sig.label, 28))
            ),
        ));
    }
    for (p, &col) in processes.iter().zip(proc_colors) {
        items.push((col, unicode_to_tlatex(&truncate_label(&p.label, 22))));
    }
    if items.is_empty() {
        return;
    }

    let swatch_w = 12.0;
    let gap_swatch = 6.0;
    let gap_item = 22.0;

    let widths: Vec<f64> = items
        .iter()
        .map(|(_, lbl)| {
            let ext = Latex::new(lbl, 0.0, 0.0, sz, font, 12).size(pad);
            swatch_w + gap_swatch + ext.width
        })
        .collect();

    // Split into 1 or 2 centered rows cleanly
    let max_row_w = CANVAS_W - 60.0;
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut cur_w = 0.0;
    for (i, &w) in widths.iter().enumerate() {
        let extra = if rows.last().unwrap().is_empty() {
            w
        } else {
            gap_item + w
        };
        if !rows.last().unwrap().is_empty() && cur_w + extra > max_row_w && rows.len() < 2 {
            rows.push(vec![i]);
            cur_w = w;
        } else {
            rows.last_mut().unwrap().push(i);
            cur_w += extra;
        }
    }

    let y_centers: Vec<f64> = if rows.len() == 1 {
        vec![622.0]
    } else {
        vec![610.0, 636.0]
    };

    for (row_idx, row) in rows.iter().enumerate() {
        let total_w: f64 = row.iter().map(|&i| widths[i]).sum::<f64>()
            + gap_item * row.len().saturating_sub(1) as f64;
        let mut x = 0.5 * (CANVAS_W - total_w);
        let yc = y_centers[row_idx];
        for (pos, &i) in row.iter().enumerate() {
            let (col, ref lbl) = items[i];
            c.rect(
                x,
                yc - 0.5 * swatch_w,
                swatch_w,
                swatch_w,
                Some(col),
                Some(&swatch_border),
            );
            Latex::new(lbl, x + swatch_w + gap_swatch, yc, sz, font, 12)
                .color(ink)
                .draw(c, pad);
            x += widths[i];
            // Subtle vertical divider between Signal entry and first Background entry
            if row_idx == 0 && pos == 0 && signal_info.is_some() && row.len() > 1 {
                let div_x = x + 0.5 * gap_item;
                c.line(
                    div_x,
                    yc - 8.0,
                    div_x,
                    yc + 8.0,
                    &Stroke::solid(Color::hex("#CBD5E1").unwrap(), 1.2),
                );
            }
            x += gap_item;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutflow::{Yield, Yields};
    use crate::yields3d::LoadOptions;

    fn sample_dataset() -> Yields3dDataset {
        let mut bins = BTreeMap::new();
        for (cat, scale) in [("OS_ee", 1.0), ("OS_mumu", 1.3), ("OS_emu", 0.7), ("SS", 0.4)] {
            for (risr, r_mult) in [("0p85to0p95", 1.0), ("0p95to1", 0.45)] {
                for (mperp, m_mult) in [("0to7", 1.2), ("7to15", 0.7)] {
                    let name = format!("2L0SJ_Gold_{cat}_PTISR350toinf_RISR{risr}_Mperp{mperp}");
                    let mut m = BTreeMap::new();
                    m.insert(
                        "prompt".into(),
                        Yield {
                            raw: 40.0,
                            value: 14.0 * scale * r_mult * m_mult,
                            error: 1.2,
                        },
                    );
                    m.insert(
                        "LF_electron".into(),
                        Yield {
                            raw: 12.0,
                            value: 4.5 * scale * r_mult,
                            error: 0.9,
                        },
                    );
                    m.insert(
                        "HF_muon".into(),
                        Yield {
                            raw: 8.0,
                            value: 2.2 * scale * m_mult,
                            error: 0.5,
                        },
                    );
                    m.insert(
                        "TSlepSlep:SMS_25000_24500".into(),
                        Yield {
                            raw: 25.0,
                            value: 3.8 * (if cat == "SS" { 0.05 } else { scale }) * (2.0 - r_mult),
                            error: 0.4,
                        },
                    );
                    bins.insert(name, m);
                }
            }
        }
        Yields3dDataset::from_yields(&Yields { bins, has_data: false }, &LoadOptions::default())
            .unwrap()
    }

    #[test]
    fn projection_orthonormality_and_back_to_front_depth_order() {
        for yaw in [38.0, 125.0, 215.0, 315.0] {
            let proj = Projection3d::fit(yaw, 28.0, 4, 6, 40.0, 80.0, 580.0, 400.0);
            let dot = |a: (f64, f64, f64), b: (f64, f64, f64)| a.0 * b.0 + a.1 * b.1 + a.2 * b.2;
            assert!((dot(proj.right, proj.right) - 1.0).abs() < 1e-12);
            assert!((dot(proj.up, proj.up) - 1.0).abs() < 1e-12);
            assert!((dot(proj.view, proj.view) - 1.0).abs() < 1e-12);
            assert!(dot(proj.right, proj.up).abs() < 1e-12);
            assert!(dot(proj.right, proj.view).abs() < 1e-12);
            assert!(dot(proj.up, proj.view).abs() < 1e-12);

            // All 8 corners fit inside viewport
            for &x in &[0.0, 1.0] {
                for &y in &[0.0, 1.0] {
                    for &z in &[0.0, 1.0] {
                        let (px, py) = proj.project(x, y, z);
                        assert!((39.9..=620.1).contains(&px), "yaw={yaw} px={px}");
                        assert!((79.9..=480.1).contains(&py), "yaw={yaw} py={py}");
                    }
                }
            }

            // Back-to-front index sequences monotonically increase camera depth along each axis
            let (xs, ys) = proj.back_to_front_indices(4, 6);
            for w in xs.windows(2) {
                let d0 = proj.depth((w[0] as f64 + 0.5) / 4.0, 0.5, 0.0);
                let d1 = proj.depth((w[1] as f64 + 0.5) / 4.0, 0.5, 0.0);
                assert!(d1 >= d0 - 1e-12, "yaw={yaw}: d0={d0}, d1={d1}");
            }
            for w in ys.windows(2) {
                let d0 = proj.depth(0.5, (w[0] as f64 + 0.5) / 6.0, 0.0);
                let d1 = proj.depth(0.5, (w[1] as f64 + 0.5) / 6.0, 0.0);
                assert!(d1 >= d0 - 1e-12, "yaw={yaw}: d0={d0}, d1={d1}");
            }
        }
    }

    #[test]
    fn renders_side_by_side_svg_and_png_linear_and_log() {
        let ds = sample_dataset();
        let canvas = render_static_lego(
            &ds,
            &StaticOptions {
                lumi_label: "138 fb^{-1} (13 TeV)".into(),
                ..StaticOptions::default()
            },
        )
        .unwrap();
        let svg = canvas.svg();
        assert!(svg.contains("<polygon"));
        assert!(svg.contains(">Signal:"));
        assert!(svg.contains(">Background<"));
        let png = canvas.to_png(120.0).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 8_000);

        let canvas_log = render_static_lego(
            &ds,
            &StaticOptions {
                log_z: true,
                match_z: true,
                x_axis: Some(AxisDim::Risr),
                y_axis: Some(AxisDim::Mperp),
                ..StaticOptions::default()
            },
        )
        .unwrap();
        let svg_log = canvas_log.svg();
        assert!(svg_log.contains("log"));
        assert!(canvas_log.to_png(100.0).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn renders_dual_partition_by_process_and_by_fake_modes() {
        let mut bins = BTreeMap::new();
        for (cat, sc) in [("OS_ee", 1.0), ("OS_mumu", 1.2)] {
            let mut m = BTreeMap::new();
            m.insert("top__prompt".into(), Yield { raw: 20.0, value: 8.0 * sc, error: 0.8 });
            m.insert("top__LF_electron".into(), Yield { raw: 6.0, value: 2.0 * sc, error: 0.4 });
            m.insert("boson__prompt".into(), Yield { raw: 15.0, value: 5.0 * sc, error: 0.6 });
            m.insert("boson__HF_muon".into(), Yield { raw: 4.0, value: 1.5 * sc, error: 0.3 });
            m.insert(
                "TSlepSlep:SMS_25000_24500".into(),
                Yield { raw: 12.0, value: 3.5 * sc, error: 0.3 },
            );
            bins.insert(
                format!("2L0SJ_Gold_{cat}_PTISR350toinf_RISR0p95to1_Mperp0to7"),
                m,
            );
        }
        let ds = Yields3dDataset::from_yields(&Yields { bins, has_data: false }, &LoadOptions::default())
            .unwrap();

        let svg_proc = render_static_lego(
            &ds,
            &StaticOptions {
                bkg_mode: Some(BkgMode::Process),
                ..StaticOptions::default()
            },
        )
        .unwrap()
        .svg();
        assert!(svg_proc.contains("[By Process]"));
        assert!(svg_proc.contains(">top<"));
        assert!(svg_proc.contains(">boson<"));

        let svg_fake = render_static_lego(
            &ds,
            &StaticOptions {
                bkg_mode: Some(BkgMode::Fake),
                ..StaticOptions::default()
            },
        )
        .unwrap()
        .svg();
        assert!(svg_fake.contains("[By Fake]"));
        assert!(svg_fake.contains(">Prompt<"));
    }
}
