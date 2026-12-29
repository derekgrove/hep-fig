//! Z-ordered layer painter and composition engine for [`FigureSpec`].

mod axes;
mod binned;
mod heatmap;
mod layers;
mod legend;
mod ranges;
mod sidebar;
mod text;

use crate::plots::cmap::luminance;
use crate::plots::{draw_marker_with_edge, LegendObstacles, LineStyle, UnifiedLegendEntry};
use crate::render::axis::Divisions;
use crate::render::contour::RegularGrid;
use crate::render::pad::Frame;
use crate::render::{Canvas, Color, Stroke};

use super::layout::{
    header_texts, panel_label_loc, solve_layout, suptitle_font, x2_top_reserve, Lettering,
    PanelLayout, SolvedLayout,
};
use super::spec::{
    DataErrorMode, FigureSpec, LayerKind, PanelSpec, SidebarBlock, StackUncertaintySpec,
};
use axes::divisions;
use heatmap::ColorScale;
use ranges::Frames;

/// Render a complete [`FigureSpec`] into a publication-ready vector [`Canvas`].
pub fn draw(spec: &FigureSpec) -> Result<Canvas, String> {
    if spec.panels.iter().all(|p| p.inset.is_some()) {
        return Err("figure spec requires at least one non-inset main panel".into());
    }
    let layout = solve_layout(spec);
    let mut c = Canvas::new(layout.width, layout.height, layout.pt_per_px);
    let (w, h) = (layout.width, layout.height);
    c.rect(0.0, 0.0, w, h, Some(Color::WHITE), None);

    // A panel legend displays explicit entries or auto-collected layer entries. When a sidebar
    // claims the panel's legend, skip drawing an inline legend unless explicitly requested.
    let of_layers: Vec<_> = spec.panels.iter().map(legend::layer_entries).collect();
    let entries: Vec<&[UnifiedLegendEntry]> = (spec.panels.iter().zip(&of_layers))
        .map(|(panel, of_layers)| {
            let own = panel.legend.as_ref().and_then(|l| l.entries.as_ref());
            own.unwrap_or(of_layers).as_slice()
        })
        .collect();
    let blocks = spec.sidebar.as_ref().map_or(&[][..], |sb| &sb.blocks);
    let in_sidebar: Vec<usize> = (blocks.iter())
        .filter_map(|block| match block {
            SidebarBlock::Legend { panel, .. } => Some(*panel),
            _ => None,
        })
        .collect();
    let frames = ranges::panel_frames(spec, &layout, &entries, &in_sidebar);

    // Draw inset panels last so they sit above base panels.
    let mut order: Vec<usize> = (0..spec.panels.len()).collect();
    order.sort_by_key(|&idx| spec.panels[idx].inset.is_some());
    for idx in order {
        let has_legend = spec.panels[idx].legend.is_some() || !in_sidebar.contains(&idx);
        let entries = if has_legend { entries[idx] } else { &[] };
        paint_panel(&mut c, spec, &layout.panels[idx], frames[idx], entries)?;
    }
    let letters = Lettering {
        font: spec.theme.font,
        pad: layout.fig_pad,
    };
    if let Some(rect) = layout.sidebar_rect {
        sidebar::draw_sidebar(&mut c, blocks, rect, letters, &of_layers);
    }
    draw_figure_texts(&mut c, spec, &layout, letters);
    Ok(c)
}

/// Draws figure-level suptitle, external header line, and footnote.
fn draw_figure_texts(c: &mut Canvas, spec: &FigureSpec, layout: &SolvedLayout, letters: Lettering) {
    let pad = &letters.pad;
    if let (Some(title), Some((x, y))) = (&spec.suptitle, layout.suptitle_pos) {
        let font = suptitle_font(title, letters.font);
        let letters = Lettering { font, ..letters };
        letters.label(title, x, y, 0.042, 23).draw(c, pad);
    }
    if let Some(y) = layout.fig_header_y {
        let (x0, x1) = layout.fig_header_span;
        if let Some(text) = &spec.header_left {
            letters.label(text, x0, y, 0.036, 11).draw(c, pad);
        }
        if let Some(text) = &spec.header_right {
            letters.label(text, x1, y, 0.034, 31).draw(c, pad);
        }
    }
    if let (Some(text), Some((x, y))) = (&spec.footnote, layout.footnote_pos) {
        let label = letters.label(text, x, y, 0.025, 11);
        label.color(Color(0.32, 0.32, 0.32)).draw(c, pad);
    }
}

/// Axis-aligned rectangle `(x0, y0, x1, y1)` in canvas pixels.
type Rect = (f64, f64, f64, f64);

type Points = Vec<(f64, f64)>;

fn map_x(x: f64, f: &Frame) -> f64 {
    let clamped = if f.logx { x.max(f.xmin * 0.25) } else { x };
    f.px(f.ux(clamped))
}

fn map_y(y: f64, f: &Frame) -> f64 {
    let clamped = if f.logy { y.max(f.ymin * 0.25) } else { y };
    f.py(f.uy(clamped))
}

/// Returns `true` if `(x, y)` is finite and strictly positive on any logarithmic axis.
fn drawable((x, y): (f64, f64), f: &Frame) -> bool {
    x.is_finite() && y.is_finite() && (!f.logx || x > 0.0) && (!f.logy || y > 0.0)
}

/// Returns `true` if a stroke has a visible style and positive width.
fn visible(style: LineStyle, width: f64) -> bool {
    !style.is_none() && width > 0.0
}

/// Computes `(err_lo, err_hi)` for data point `i` with value `v` from explicit arrays or `mode`.
fn data_error(
    mode: DataErrorMode,
    v: f64,
    errors_lo: &Option<Vec<f64>>,
    errors_hi: &Option<Vec<f64>>,
    i: usize,
) -> (f64, f64) {
    let given = |errors: &Option<Vec<f64>>| {
        let error = errors.as_ref().and_then(|errors| errors.get(i));
        error.copied().unwrap_or(0.0)
    };
    match mode {
        DataErrorMode::None => (0.0, 0.0),
        DataErrorMode::Explicit => (given(errors_lo), given(errors_hi)),
        DataErrorMode::Sqrt => {
            let error = if v > 0.0 { v.sqrt() } else { 0.0 };
            (error, error)
        }
        DataErrorMode::Garwood => crate::shapes::garwood(v),
    }
}

fn default_hatch_color(fill: Color) -> Color {
    if luminance(fill) > 0.78 {
        Color(0.52, 0.54, 0.58)
    } else {
        fill
    }
}

/// Resolves uncertainty hatch opacity over a stack, ensuring unbacked hatches remain legible.
fn stack_hatch_alpha(band: &StackUncertaintySpec) -> f64 {
    if band.fill.is_none() && band.alpha > 0.0 {
        band.alpha.max(0.70)
    } else {
        band.alpha
    }
}

/// Hatch stroke overlay drawn on top of a filled region.
#[derive(Clone, Copy)]
struct Hatch<'p> {
    pattern: &'p str,
    color: Color,
    width: f64,
    spacing: f64,
    alpha: f64,
}

impl<'p> Hatch<'p> {
    fn of(pattern: &'p str, color: Color, spacing: f64) -> Self {
        Self {
            pattern,
            color,
            width: 1.0,
            spacing,
            alpha: 0.80,
        }
    }

    fn new(pattern: &'p Option<String>, color: Color, spacing: f64) -> Option<Self> {
        (pattern.as_ref()).map(|pattern| Self::of(pattern, color, spacing))
    }
}

/// Marker style code, size, fill color, and optional outline color.
#[derive(Clone, Copy)]
struct Marker(i32, f64, Color, Option<Color>);

impl Marker {
    fn draw(self, c: &mut Canvas, (x, y): (f64, f64)) {
        let Self(style, size, color, edge) = self;
        draw_marker_with_edge(c, style, x, y, size, color, edge);
    }
}

/// Per-panel rendering context.
struct Painter<'a> {
    c: &'a mut Canvas,
    spec: &'a FigureSpec,
    panel: &'a PanelSpec,
    pl: &'a PanelLayout,
    text: Lettering,
    frames: Frames,
    /// Clamped frame `(width, height)` in pixels (at least 1 px).
    w: f64,
    h: f64,
    /// Shared heatmap grid and z-axis color mapping for this panel.
    cells: Option<&'a RegularGrid>,
    scale: Option<&'a ColorScale>,
    xdiv: &'a Divisions,
    ydiv: &'a Divisions,
    has_grid_on_heatmap: bool,
    /// Drawn geometry avoided by auto-placed legends.
    obstacles: LegendObstacles,
    /// Unclipped markers deferred until frame clipping ends.
    unclipped_markers: Vec<(Marker, (f64, f64))>,
    /// Out-of-range data points `(x_px, is_above, color)` marked with edge arrows.
    offscale: Vec<(f64, bool, Color)>,
}

fn paint_panel(
    c: &mut Canvas,
    spec: &FigureSpec,
    pl: &PanelLayout,
    frames: Frames,
    entries: &[UnifiedLegendEntry],
) -> Result<(), String> {
    let panel = &spec.panels[pl.panel_idx];
    let f = frames.y1;
    let cells = heatmap::cells(panel, &f)?;
    let scale = ColorScale::of(panel, cells.as_ref());
    let (w, h) = ((f.x1 - f.x0).max(1.0), (f.bottom - f.top).max(1.0));
    let em = pl.text_pad.height;
    let ndiv = if pl.is_inset || h < 145.0 {
        504
    } else if h < 195.0 {
        505
    } else {
        510
    };
    Painter {
        c,
        spec,
        panel,
        pl,
        text: Lettering {
            font: spec.theme.font,
            pad: pl.text_pad,
        },
        frames,
        w,
        h,
        cells: cells.as_ref(),
        scale: scale.as_ref(),
        xdiv: &divisions(f.xmin, f.xmax, f.logx, x_ndiv(pl, w), w / em),
        ydiv: &divisions(f.ymin, f.ymax, f.logy, ndiv, h / em),
        has_grid_on_heatmap: false,
        obstacles: LegendObstacles::default(),
        unclipped_markers: Vec::new(),
        offscale: Vec::new(),
    }
    .paint(entries)
}

/// ROOT tick-division specifier for the x-axis.
fn x_ndiv(pl: &PanelLayout, width: f64) -> i32 {
    if pl.is_inset || width < 260.0 {
        505
    } else {
        510
    }
}

impl Painter<'_> {
    fn paint(&mut self, entries: &[UnifiedLegendEntry]) -> Result<(), String> {
        let f = self.frames.y1;
        if self.pl.is_inset {
            // Draw an opaque card behind inset panels to mask underlying content.
            let r = self.pl.pad_rect;
            let pen = self.pen(Color(0.68, 0.68, 0.72), 0.9);
            (self.c).rect(r.x, r.y, r.w, r.h, Some(Color::WHITE), Some(&pen));
        }
        let (w, h) = (f.x1 - f.x0, f.bottom - f.top);
        self.c.rect(f.x0, f.top, w, h, Some(Color::WHITE), None);
        let has_heatmap = self.cells.is_some();
        if !(has_heatmap && self.panel.grid.over_heatmap) {
            self.grid_lines(has_heatmap);
        }

        let mut layers: Vec<_> = self.panel.layers.iter().collect();
        layers.sort_by(|a, b| a.zorder.total_cmp(&b.zorder));
        let (free, clipped): (Vec<&LayerKind>, Vec<&LayerKind>) = (layers.iter())
            .map(|layer| &layer.kind)
            .partition(|kind| matches!(kind, LayerKind::Annotation { clip: false, .. }));
        self.c.begin_clip(f.x0, f.top, self.w, self.h);
        for kind in clipped {
            self.layer(kind)?;
        }
        self.c.end_clip();
        for (marker, at) in std::mem::take(&mut self.unclipped_markers) {
            marker.draw(self.c, at);
        }
        self.offscale_arrows();
        for kind in free {
            self.layer(kind)?;
        }

        // Redraw axes and frame on top of clipped data layers.
        self.axes();
        self.colorbar();
        if let (Some(title), Some(y)) = (&self.panel.title, self.pl.title_y) {
            let size = self.by_kind(0.034, 0.038);
            let label = self.text.label(title, 0.5 * (f.x0 + f.x1), y, size, 21);
            label.draw(self.c, &self.text.pad);
        }
        let header_bottom = self.header();
        self.legend(entries, header_bottom);
        Ok(())
    }

    /// Draws the panel's experiment header if configured, returning the pixel y below its lines.
    fn header(&mut self) -> f64 {
        let f = self.frames.y1;
        if !self.pl.show_header {
            return f.top + 16.0;
        }
        let mut theme = self.spec.theme;
        theme.label_loc = panel_label_loc(self.spec, self.panel);
        let (stamp, lumi, extra_lines) = header_texts(self.spec, self.panel);
        let Lettering { font, pad } = self.text;
        // Clear any secondary top x-axis when placing headers above the frame.
        let lift = if theme.label_loc.is_inside() {
            0.0
        } else {
            x2_top_reserve(self.panel, pad, font)
        };
        let frame = Frame {
            top: f.top - lift,
            ..f
        };
        let size = self.by_kind(0.036, 0.042);
        let bottom =
            theme.draw_experiment_header(self.c, &pad, &frame, stamp, lumi, extra_lines, size);
        if lift > 0.0 {
            f.top + 16.0
        } else {
            bottom
        }
    }

    /// Draws edge indicator triangles pointing toward out-of-range y data points.
    fn offscale_arrows(&mut self) {
        let f = self.frames.y1;
        for (x, is_above, color) in std::mem::take(&mut self.offscale) {
            let (y, down) = if is_above {
                (f.top + 8.5, 1.0)
            } else {
                (f.bottom - 8.5, -1.0)
            };
            let pen = self.pen(color, 1.7);
            self.c.line(x, y + 7.5 * down, x, y + 1.0 * down, &pen);
            (self.c).triangle_marker(x, y, 90.0 * down, 9.0, Some(color), None);
        }
    }

    /// Selects `inset` size for inset panels and `main` size for base panels.
    fn by_kind(&self, inset: f64, main: f64) -> f64 {
        if self.pl.is_inset {
            inset
        } else {
            main
        }
    }

    /// Reference height in pixels (`pad.height`) scaling relative text sizes.
    fn em(&self) -> f64 {
        self.text.pad.height
    }

    fn pen(&self, color: Color, width: f64) -> Stroke {
        Stroke::solid(color, width * self.c.line_unit())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discrete_reversed_z_levels_colorbar_places_exact_labels() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "atlas",
                "panels": [{
                    "x_axis": {"range": [90, 160]},
                    "y_axis": {"range": [10, 180]},
                    "colorbar": {
                        "show": true,
                        "palette": "viridis_r",
                        "z_levels": [0.5, 0.75, 1.0, 1.5, 2.0, 10.0],
                        "reversed": true,
                        "title": "#sigma_{obs} / #sigma_{SUSY}"
                    },
                    "layers": [
                        {
                            "kind": "heatmap",
                            "x_edges": [90, 125, 160],
                            "y_edges": [10, 95, 180],
                            "values": [[0.6, 1.2], [1.8, 5.0]]
                        },
                        {
                            "kind": "band",
                            "label": "ATLAS JHEP 05 (2024) 150",
                            "polygons": [[[90, 70], [160, 70], [160, 160], [90, 90]]],
                            "color": "#D3D3D3",
                            "alpha": 0.9,
                            "edge_color": "#FF9900",
                            "edge_width": 2.0
                        }
                    ]
                }]
            }"##,
        )
        .unwrap();
        let canvas = draw(&spec).unwrap();
        let svg = canvas.svg();
        for lbl in [
            ">0.5</text>",
            ">0.75</text>",
            ">1</text>",
            ">1.5</text>",
            ">2</text>",
            ">10</text>",
        ] {
            assert!(
                svg.contains(lbl),
                "missing discrete colorbar boundary label {lbl}"
            );
        }
        // Reversed: 0.5 sits above 10 (smaller y)
        let y_of = |needle: &str| -> f64 {
            let ln = svg.lines().find(|l| l.contains(needle)).unwrap();
            ln.split("y=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse()
                .unwrap()
        };
        assert!(y_of(">0.5</text>") < y_of(">10</text>"));
        // Band edge_color must appear as fill_edge stroke on the legend swatch
        assert!(
            svg.contains("stroke=\"#ff9900\""),
            "expected orange fill_edge on band legend swatch"
        );
    }

    #[test]
    fn narrow_vspan_places_label_right_of_strip_with_white_pill() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "none",
                "width": 800,
                "height": 600,
                "panels": [{
                    "x_axis": {"range": [80, 1050]},
                    "y_axis": {"range": [0, 200]},
                    "layers": [
                        {
                            "kind": "vspan",
                            "x0": 80,
                            "x1": 103.5,
                            "color": "#D8DDE3",
                            "alpha": 0.6,
                            "text": "LEP2"
                        },
                        {"kind": "curve", "x": [100, 500], "y": [50, 150]}
                    ]
                }]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        let f = &lay.panels[0].frame;
        let strip_x1 = f.x0 + ((103.5 - 80.0) / (1050.0 - 80.0)) * (f.x1 - f.x0);
        let svg = draw(&spec).unwrap().svg();
        // Translucent white pill drawn for narrow vspan label
        assert!(
            svg.contains("fill-opacity=\"0.7800\""),
            "expected white pill bg_alpha=0.78 for narrow vspan"
        );
        // Rotated group for LEP2 sits to the right of strip_x1 + 4.0
        let grp = svg
            .lines()
            .find(|l| l.contains("rotate(-90.0000 "))
            .expect("expected 90-deg rotated LEP2 label");
        let parts: Vec<&str> = grp
            .split("rotate(-90.0000 ")
            .nth(1)
            .unwrap()
            .split(')')
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        let cx: f64 = parts[0].parse().unwrap();
        assert!(
            cx > strip_x1 + 4.0,
            "narrow vspan label center ({cx:.1}) must sit right of strip x1+4 ({:.1})",
            strip_x1 + 4.0
        );
    }

    #[test]
    fn atlas_multicolumn_legend_avoids_header_and_masks_vlines() {
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "atlas",
                "status": "",
                "lumi_label": "#sqrt{s} = 13 TeV, 139 fb^{-1}",
                "extra_lines": ["SR-SF-0J"],
                "width": 860,
                "height": 720,
                "layout": {"kind": "stack_v", "heights": [3.0, 1.0], "shared_x": true},
                "panels": [
                    {
                        "y_axis": {"title": "Events", "range": [0.2, 1e5], "log": true},
                        "legend": {"pos": "top-right", "ncol": 2},
                        "layers": [
                            {
                                "kind": "hist_stack",
                                "edges": [100, 150, 200, 250, 280],
                                "series": [
                                    {"label": "WW", "values": [20, 15, 10, 5]},
                                    {"label": "WZ", "values": [10, 8, 6, 3]},
                                    {"label": "ZZ", "values": [5, 4, 3, 2]}
                                ]
                            },
                            {"kind": "hist", "edges": [100, 150, 200, 250, 280], "values": [5, 4, 3, 2], "label": "m(#tilde{#chi}^{#pm}_{1}, #tilde{#chi}^{0}_{1})=(300,50) GeV"},
                            {"kind": "hist", "edges": [100, 150, 200, 250, 280], "values": [3, 3, 2, 1], "label": "m(#tilde{#chi}^{#pm}_{1}, #tilde{#ell}^{#pm}, #tilde{#chi}^{0}_{1})=(600,300,1) GeV"},
                            {"kind": "vline", "x": 220, "style": "dashed", "color": "#888888"}
                        ]
                    },
                    {
                        "x_axis": {"title": "m_{T2} [GeV]"},
                        "y_axis": {"title": "Data / SM", "range": [-2.0, 2.0]},
                        "layers": [
                            {"kind": "hline", "y": 0.0, "style": "dashed"},
                            {"kind": "bars", "edges": [100, 150, 200, 250, 280], "values": [0.5, -0.8, 0.3, -0.4]}
                        ]
                    }
                ]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        assert!(
            lay.panels[1].seam_above,
            "lower shared-x pad must have seam_above=true"
        );
        let svg = draw(&spec).unwrap().svg();
        // Divider-masked frameless legend emits white backing rect with opacity 0.92
        assert!(
            svg.contains("fill-opacity=\"0.9200\""),
            "expected white frameless backing over crossing vline"
        );
        // Lower pad y_range [-2, 2] drops top-most colliding seam label "2" while keeping "-2", "-1", "0", "1"
        let lower_top = lay.panels[1].frame.top;
        let seam_two = svg.lines().any(|l| {
            if !l.contains(">2</text>") {
                return false;
            }
            let y: f64 = l
                .split("y=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            (y - lower_top).abs() < 12.0
        });
        assert!(
            !seam_two,
            "lower shared-x pad should drop top-seam y-tick label '2' near y={lower_top:.1}"
        );
    }

    #[test]
    fn iso_contour_pills_stay_clamped_inside_frame() {
        // Construct a 2D field whose level=500 contour runs right along the bottom edge y=0.2
        let spec = FigureSpec::from_json(
            r##"{
                "experiment": "cms",
                "width": 700,
                "height": 600,
                "panels": [{
                    "x_axis": {"range": [0, 10]},
                    "y_axis": {"range": [0, 10]},
                    "layers": [{
                        "kind": "contours",
                        "x_centers": [0, 2.5, 5, 7.5, 10],
                        "y_centers": [0, 0.2, 5, 10],
                        "values": [
                            [400, 400, 400, 400, 400],
                            [500, 500, 500, 500, 500],
                            [900, 900, 900, 900, 900],
                            [900, 900, 900, 900, 900]
                        ],
                        "levels": [500],
                        "smooth": false,
                        "labels": true,
                        "label_fmt": ".0f",
                        "color": "#FFFFFF"
                    }]
                }]
            }"##,
        )
        .unwrap();
        let lay = solve_layout(&spec);
        let f = &lay.panels[0].frame;
        let svg = draw(&spec).unwrap().svg();
        let pill_line = svg
            .lines()
            .find(|l| l.contains("rx=\"3.0000\""))
            .expect("expected contour label pill rect");
        let y: f64 = pill_line
            .split("y=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let h: f64 = pill_line
            .split("height=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            y + h <= f.bottom - 2.0,
            "contour pill bottom ({:.1}) must stay clamped inside frame.bottom ({:.1})",
            y + h,
            f.bottom
        );
    }

    #[test]
    fn forbidden_wedge_defaults_use_lighter_hatch_and_white_pill() {
        let fig = crate::scene::archetypes::plane2d::compile_json(
            r##"{
                "experiment": "atlas",
                "x_range": [80, 320],
                "y_range": [60, 300],
                "regions": [
                    {"kind": "forbidden_wedge", "slope": 1.0, "intercept": 0.0, "side": "above", "label": "m_{#tilde{#chi}^{0}_{1}} < 0"}
                ]
            }"##,
        )
        .unwrap();
        let has_light_wedge = fig.panels[0].layers.iter().any(|l| {
            matches!(
                &l.kind,
                LayerKind::Band { hatch: Some(h), hatch_color: Some(hc), .. }
                    if h == "/" && *hc == Color::hex("#B5BCC4").unwrap()
            )
        });
        assert!(
            has_light_wedge,
            "expected lighter '/' hatch with #B5BCC4 on forbidden_wedge"
        );
        let has_white_pill = fig.panels[0].layers.iter().any(|l| {
            matches!(
                &l.kind,
                LayerKind::Annotation { bg: Some(bg), bg_alpha, .. }
                    if *bg == Color::WHITE && (*bg_alpha - 0.80).abs() < 1e-6
            )
        });
        assert!(
            has_white_pill,
            "expected white translucent pill bg_alpha=0.80 on forbidden_wedge label"
        );
        // And rendering produces a rotated pill rect in SVG
        let svg = draw(&fig).unwrap().svg();
        assert!(
            svg.contains("fill-opacity=\"0.8000\""),
            "expected rendered rotated white pill in SVG"
        );
    }
}
