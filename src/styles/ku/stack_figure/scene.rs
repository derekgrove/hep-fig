//! Generic-preset stack figure compiled into a theme-aware Scene IR without parsing KU channel names.

use crate::plots::{LegendPlacement, LineStyle};
use crate::render::axis::BracketTierSpec;
use crate::render::Color;
use crate::scene::spec::{
    AxisSpec, DataErrorMode, FigureSpec, HistDraw, HistErrorStyle, Layer, LayerKind, LayoutKind,
    LayoutSpec, PanelGridSpec, PanelLegendSpec, PanelSpec, StackSeriesSpec, StackUncertaintySpec,
    XErrSpec, YAxisRef,
};
use crate::stack::Series;
use crate::styles::StackFigure;

use super::{hex, quotient_range_capped, quotients, stack_up, Ku, Quotient, RATIO_MAX_AUTO};

/// Signal curve colors chosen to stay distinct from Okabe-Ito and Petroff background fills.
const SIGNAL_COLORS: [&str; 6] = [
    "#BD1F01", "#0052CC", "#832DB6", "#008080", "#C2185B", "#2E7D32",
];
const SIGNAL_STYLES: [LineStyle; 4] = [
    LineStyle::Dashed,
    LineStyle::DashDot,
    LineStyle::Dotted,
    LineStyle::LongDash,
];
/// Upper cap for automatic ratio-panel y-axis scaling.
const RATIO_MAX: f64 = 2.4;

/// Compiles a [`StackFigure`] into a Scene IR [`FigureSpec`].
pub(super) fn compile_generic_scene(ku: &Ku, fig: &StackFigure) -> Result<FigureSpec, String> {
    let group = &fig.group.name;
    let input = &fig.stack;
    if input.channels.is_empty() {
        return Err(format!("group {group}: no channels"));
    }
    if input.backgrounds.is_empty() {
        return Err(format!("group {group}: no background processes above 1e-7"));
    }

    let n = input.channels.len();
    let edges: Vec<f64> = (0..=n).map(|i| i as f64).collect();
    let theme = ku.theme();
    let nothing = Series {
        name: "data".into(),
        values: vec![0.0; n],
        errors: vec![0.0; n],
    };
    let data = input.data.as_ref().unwrap_or(&nothing);
    let (data_lo, data_hi): (Vec<f64>, Vec<f64>) = match &input.data_errors {
        Some((lo, hi)) if lo.len() == n && hi.len() == n => (lo.clone(), hi.clone()),
        // Empty data bins without explicit errors receive their upward Garwood error bar.
        _ => (data.values.iter().zip(&data.errors))
            .map(|(&v, &e)| {
                let e = if e.is_finite() { e } else { 0.0 };
                if v == 0.0 && e <= 0.0 {
                    crate::shapes::garwood(0.0)
                } else {
                    (e.abs(), e.abs())
                }
            })
            .unzip(),
    };
    let stacked = stack_up(
        &input.backgrounds,
        data,
        &data_hi,
        input.total_background.as_ref(),
    );

    // Assign theme colors from largest to smallest background; stack layers render bottom-up.
    let mut series: Vec<StackSeriesSpec> = (stacked.order.iter().enumerate())
        .map(|(rank, &k)| {
            let s = &input.backgrounds[k];
            let own = ku.user.colors.get(&s.name).copied();
            StackSeriesSpec {
                label: ku.label(&s.name),
                values: positive(&s.values),
                color: own.unwrap_or_else(|| theme.color(rank)),
                alpha: 1.0,
                line_color: Some(Color(0.15, 0.15, 0.15)),
                line_width: 0.75,
                hatch: None,
            }
        })
        .collect();
    series.reverse();
    let mut layers = vec![Layer {
        zorder: 2.0,
        kind: LayerKind::HistStack {
            edges: Some(edges.clone()),
            series,
            uncertainty: Some(StackUncertaintySpec {
                label: "SM unc.".into(),
                errors_lo: stacked.spread.clone(),
                errors_hi: stacked.spread.clone(),
                color: Color(0.24, 0.24, 0.24),
                hatch: Some("///".into()),
                fill: None,
                alpha: 0.85,
            }),
        },
    }];
    for (i, sig) in input.signals.iter().enumerate() {
        let own = ku.user.colors.get(&sig.name).copied();
        layers.push(Layer {
            zorder: 5.0 + 0.01 * i as f64,
            kind: LayerKind::Hist {
                edges: Some(edges.clone()),
                values: positive(&sig.values),
                errors_lo: None,
                errors_hi: None,
                label: ku.label(&sig.name),
                draw: HistDraw::Step,
                color: own.unwrap_or_else(|| hex(&SIGNAL_COLORS, i)),
                alpha: 1.0,
                style: SIGNAL_STYLES[i % SIGNAL_STYLES.len()],
                width: 2.3,
                hatch: None,
                error_style: HistErrorStyle::None,
                error_color: None,
                error_hatch: String::new(),
                axis: YAxisRef::Y1,
            },
        });
    }

    let (categories, brackets, heading) = match fig.labels {
        Some(given) => {
            let mut ticks = given.ticks.clone();
            if ticks.iter().all(String::is_empty) {
                ticks = vec![String::new(); n];
            }
            let tiers = given.tiers.iter();
            let tiers = tiers.map(|t| BracketTierSpec::new(t.caption.clone(), t.brackets.clone()));
            (ticks, tiers.collect(), given.heading.clone())
        }
        None => (input.channels.clone(), Vec::new(), group.replace('_', " ")),
    };
    let named = |b: &BracketTierSpec| b.caption.eq_ignore_ascii_case("region");
    let x_title = match &brackets[..] {
        [] => "Analysis bin",
        tiers if tiers.iter().any(named) => "Analysis region",
        _ => "Region",
    };
    let named_bins = AxisSpec {
        title: x_title.into(),
        range: Some((0.0, n as f64)),
        categories,
        show_labels: Some(true),
        brackets,
        ..AxisSpec::default()
    };
    let panel = |id: &str, x_axis, y_axis, legend, layers| PanelSpec {
        id: Some(id.into()),
        title: None,
        inset: None,
        x_axis,
        y_axis,
        y2_axis: None,
        x2_axis: None,
        grid: PanelGridSpec {
            x: false,
            y: theme.grid,
            ..PanelGridSpec::from_theme(theme)
        },
        colorbar: None,
        header: None,
        legend: Some(legend),
        layers,
    };
    let entries = stacked.order.len() + input.signals.len() + 1 + input.data.iter().len();
    let legend = PanelLegendSpec {
        placement: LegendPlacement::TopRight,
        ncol: if entries >= 5 { 2 } else { 1 },
        size: Some(0.027),
        ..PanelLegendSpec::default()
    };
    let yields = AxisSpec {
        title: "Events / bin".into(),
        log: true,
        ..AxisSpec::default()
    };

    let mut panels = Vec::new();
    if input.data.is_some() {
        let points = quotients(data, &data_lo, &data_hi, &stacked.model, &stacked.spread);
        layers.push(Layer {
            zorder: 10.0,
            kind: data_points(&edges, data.values.clone(), (data_lo, data_hi), "Data", 1.0),
        });
        let plain_bins = AxisSpec {
            range: Some((0.0, n as f64)),
            categories: vec![String::new(); n],
            show_labels: Some(false),
            ..AxisSpec::default()
        };
        panels.push(panel("yield", plain_bins, yields, legend, layers));

        let ratios = AxisSpec {
            title: "Data / Pred.".into(),
            range: Some(ratio_range(&points)),
            ..AxisSpec::default()
        };
        let band = (stacked.model.iter().zip(&stacked.spread))
            .map(|(&m, &s)| {
                if m.is_finite() && m > 0.0 && s.is_finite() {
                    (s / m).min(RATIO_MAX_AUTO)
                } else {
                    0.0
                }
            })
            .collect();
        let hidden = PanelLegendSpec {
            placement: LegendPlacement::None,
            ..PanelLegendSpec::default()
        };
        let layers = ratio_layers(&edges, band, &points);
        panels.push(panel("ratio", named_bins, ratios, hidden, layers));
    } else {
        panels.push(panel("yield", named_bins, yields, legend, layers));
    }

    let two = panels.len() == 2;
    Ok(FigureSpec {
        width: Some((160.0 + n as f64 * 46.0).clamp(900.0, 1600.0)),
        height: None,
        experiment: ku.experiment.unwrap_or_default(),
        status: "Preliminary".into(),
        cms_label: ku.stamp("Preliminary", ""),
        lumi_label: heading,
        header_left: None,
        header_right: None,
        extra_lines: Vec::new(),
        label_loc: None,
        theme,
        suptitle: None,
        footnote: None,
        layout: LayoutSpec {
            kind: if two {
                LayoutKind::StackV
            } else {
                LayoutKind::Single
            },
            heights: if two { vec![3.2, 1.0] } else { vec![] },
            rows: panels.len(),
            cols: 1,
            shared_x: two,
            gap: two.then_some(10.0),
            col_gap: None,
            row_gap: None,
        },
        sidebar: None,
        panels,
    })
}

/// Filters values for a log axis, replacing non-positive or non-finite entries with `0.0`.
fn positive(values: &[f64]) -> Vec<f64> {
    let shown = |&v: &f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    values.iter().map(shown).collect()
}

/// Builds a black data-point layer at bin centers with vertical error bars (including empty bins).
fn data_points(
    edges: &[f64],
    values: Vec<f64>,
    (lo, hi): (Vec<f64>, Vec<f64>),
    label: &str,
    marker_size: f64,
) -> LayerKind {
    LayerKind::Data {
        edges: Some(edges.to_vec()),
        x: None,
        values,
        errors_lo: Some(lo),
        errors_hi: Some(hi),
        x_err: XErrSpec::None,
        syst_lo: None,
        syst_hi: None,
        error_mode: DataErrorMode::Explicit,
        label: label.into(),
        color: Color::BLACK,
        marker: Some(20),
        marker_size,
        marker_edge: None,
        clip_markers: Some(true),
        draw_zero_bars: true,
        offscale_arrows: label.is_empty(),
        axis: YAxisRef::Y1,
    }
}

/// Computes the ratio panel y-range in 0.2 steps (flooring at 0 when points/errors approach 0, capped at [`RATIO_MAX`]).
fn ratio_range(points: &[Quotient]) -> (f64, f64) {
    let (lo, hi) = quotient_range_capped(points, RATIO_MAX);
    let empty_bin = |q: &Quotient| q.valid && q.r == 0.0 && q.err_hi > 0.0;
    let bottom = if lo < 0.2 || points.iter().any(empty_bin) {
        0.0
    } else {
        ((lo * 5.0).floor() / 5.0).min(0.6)
    };
    (bottom, ((hi * 5.0).ceil() / 5.0).clamp(1.4, RATIO_MAX))
}

/// Builds the lower ratio panel containing the hatched relative uncertainty band around 1 and ratio points.
fn ratio_layers(edges: &[f64], band: Vec<f64>, points: &[Quotient]) -> Vec<Layer> {
    let gray = Color(0.32, 0.32, 0.32);
    let band = LayerKind::Hist {
        edges: Some(edges.to_vec()),
        values: vec![1.0; band.len()],
        errors_lo: Some(band.clone()),
        errors_hi: Some(band),
        label: String::new(),
        draw: HistDraw::None,
        color: gray,
        alpha: 1.0,
        style: LineStyle::None,
        width: 0.0,
        hatch: Some("///".into()),
        error_style: HistErrorStyle::Hatch,
        error_color: Some(gray),
        error_hatch: "///".into(),
        axis: YAxisRef::Y1,
    };
    let unity = LayerKind::HLine {
        y: 1.0,
        color: Color(0.45, 0.45, 0.45),
        style: LineStyle::Dashed,
        width: 1.2,
        label: String::new(),
        label_x: None,
        axis: YAxisRef::Y1,
    };
    let values = points.iter().map(|q| if q.valid { q.r } else { f64::NAN });
    let errors = points.iter().map(|q| (q.err_lo, q.err_hi)).unzip();
    let ratios = data_points(edges, values.collect(), errors, "", 0.95);
    [(2.0, band), (3.0, unity), (6.0, ratios)]
        .map(|(zorder, kind)| Layer { zorder, kind })
        .into()
}
