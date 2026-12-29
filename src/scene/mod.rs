//! Declarative Scene IR & Composition Engine (`hep-fig figure`).
//!
//! Composes arbitrary multi-panel (`single`, `stack_v`, `grid`), right-sidebar (`legend`,
//! `style_key`, `note`), and inset figures out of 15 z-ordered publication-grade layers on top of
//! [`crate::render`].

pub mod archetypes;
mod fields;
pub mod layout;
pub mod render;
pub mod spec;

pub use layout::{solve_layout, PanelLayout, SolvedLayout};
pub use render::draw;
pub use spec::{
    FigureSpec, Layer, LayerKind, LayoutKind, LayoutSpec, PanelSpec, SidebarBlock, SidebarSpec,
    SCHEMA,
};

use crate::render::Canvas;

/// Parse a declarative `figure` JSON specification string and render it to a [`Canvas`].
pub fn draw_json(text: &str) -> Result<Canvas, String> {
    let spec = FigureSpec::from_json(text)?;
    draw(&spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn maybe_save_verify(canvas: &Canvas, filename: &str) {
        if let Ok(dir) = std::env::var("HEP_FIG_VERIFY_DIR") {
            let p = std::path::Path::new(&dir).join(filename);
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            canvas.save(&p, 160.0).expect("save verification PNG");
        }
    }

    #[test]
    fn showcase_1_three_pad_yield_ratio_significance_with_categories_and_brackets() {
        let cats = [
            "SR1a", "SR1b", "SR1c", "SR2a", "SR2b", "SR2c", "SR3a", "SR3b", "SR3c", "SR4a", "SR4b",
            "SR4c",
        ];
        let spec_json = json!({
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "layout": {
                "kind": "stack_v",
                "heights": [3.2, 1.0, 1.0],
                "shared_x": true,
                "gap": 10.0
            },
            "panels": [
                {
                    "id": "yield",
                    "y_axis": { "title": "Events / bin", "log": true },
                    "grid": { "x": false, "y": true },
                    "legend": { "pos": "top-right", "ncol": 2 },
                    "layers": [
                        {
                            "kind": "hist_stack",
                            "series": [
                                { "label": "Diboson", "values": [12.0, 7.5, 4.2, 9.0, 5.1, 2.2, 4.5, 2.1, 0.9, 1.8, 0.7, 0.3], "color": "#832DB6" },
                                { "label": "W+jets",  "values": [38.0, 22.0, 11.0, 28.0, 14.0, 5.5, 11.0, 5.2, 2.1, 4.2, 1.5, 0.5], "color": "#FFA90E" },
                                { "label": "Z+jets",  "values": [55.0, 31.0, 15.0, 42.0, 20.0, 8.2, 16.0, 7.0, 2.8, 5.0, 1.8, 0.6], "color": "#3D9350" },
                                { "label": "t#bar{t}", "values": [120.0, 68.0, 29.0, 95.0, 46.0, 18.0, 35.0, 15.0, 5.5, 9.0, 3.0, 0.8], "color": "#3F90DA" }
                            ],
                            "uncertainty": {
                                "label": "SM unc.",
                                "errors": [24.0, 14.5, 7.0, 19.0, 10.2, 4.5, 8.5, 4.2, 2.1, 3.2, 1.4, 0.6],
                                "color": "#222222",
                                "hatch": "///"
                            }
                        },
                        {
                            "kind": "hist",
                            "label": "m(#tilde{#chi}) = 250 GeV",
                            "values": [8.0, 14.0, 18.0, 11.0, 16.0, 12.0, 14.0, 11.0, 8.5, 9.5, 6.2, 4.5],
                            "draw": "step",
                            "color": "#BD1F01",
                            "style": "dashed",
                            "width": 2.4
                        },
                        {
                            "kind": "data",
                            "label": "Data",
                            "values": [218.0, 134.0, 54.0, 182.0, 91.0, 31.0, 74.0, 36.0, 15.0, 26.0, 10.0, 0.0],
                            "error_mode": "garwood",
                            "draw_zero_bars": true
                        },
                        { "kind": "vline", "x": 3.0, "color": "#777777", "style": "dotted", "width": 1.2 },
                        { "kind": "vline", "x": 6.0, "color": "#777777", "style": "dotted", "width": 1.2 },
                        { "kind": "vline", "x": 9.0, "color": "#777777", "style": "dotted", "width": 1.2 }
                    ]
                },
                {
                    "id": "ratio",
                    "y_axis": { "title": "Data / Pred.", "range": [0.0, 2.4] },
                    "grid": { "x": false, "y": true },
                    "legend": { "pos": "none" },
                    "layers": [
                        {
                            "kind": "hist",
                            "values": [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
                            "errors": [0.11, 0.11, 0.12, 0.11, 0.12, 0.13, 0.13, 0.14, 0.19, 0.16, 0.20, 0.27],
                            "draw": "none",
                            "error_style": "hatch",
                            "error_color": "#444444",
                            "error_hatch": "///"
                        },
                        { "kind": "hline", "y": 1.0, "color": "#555555", "style": "dashed", "width": 1.2 },
                        {
                            "kind": "data",
                            "values": [0.97, 1.04, 0.91, 1.05, 1.07, 0.91, 1.11, 1.23, 1.33, 1.30, 2.85, 0.0],
                            "errors_lo": [0.07, 0.09, 0.12, 0.08, 0.11, 0.16, 0.13, 0.21, 0.34, 0.26, 0.65, 0.0],
                            "errors_hi": [0.07, 0.09, 0.14, 0.08, 0.12, 0.19, 0.14, 0.24, 0.42, 0.31, 0.80, 0.84],
                            "error_mode": "explicit",
                            "offscale_arrows": true
                        },
                        { "kind": "vline", "x": 3.0, "color": "#777777", "style": "dotted", "width": 1.2 },
                        { "kind": "vline", "x": 6.0, "color": "#777777", "style": "dotted", "width": 1.2 },
                        { "kind": "vline", "x": 9.0, "color": "#777777", "style": "dotted", "width": 1.2 }
                    ]
                },
                {
                    "id": "significance",
                    "x_axis": {
                        "title": "Signal Region Bin",
                        "categories": cats,
                        "label_angle": -45.0,
                        "brackets": [
                            { "caption": "p_{T}^{miss} [GeV]", "spans": [[1, 3, "200#minus300"], [4, 6, "300#minus450"], [7, 9, "450#minus600"], [10, 12, "> 600"]] },
                            { "caption": "Category", "spans": [[1, 6, "Low N_{jets}"], [7, 12, "High N_{jets}"]] }
                        ]
                    },
                    "y_axis": { "title": "Significance", "range": [-3.0, 3.0] },
                    "grid": { "x": false, "y": true },
                    "legend": { "pos": "none" },
                    "layers": [
                        { "kind": "hline", "y": 0.0, "color": "#444444", "style": "solid", "width": 1.0 },
                        { "kind": "hline", "y": 2.0, "color": "#BBBBBB", "style": "dotted", "width": 1.0 },
                        { "kind": "hline", "y": -2.0, "color": "#BBBBBB", "style": "dotted", "width": 1.0 },
                        {
                            "kind": "bars",
                            "values": [-0.35, 0.42, -0.68, 0.50, 0.58, -0.45, 0.78, 1.15, 1.05, 1.10, 1.85, -1.35],
                            "baseline": 0.0,
                            "width_frac": 0.72,
                            "pos_color": "#D62728",
                            "neg_color": "#1F77B4",
                            "alpha": 0.85
                        },
                        { "kind": "vline", "x": 3.0, "color": "#777777", "style": "dotted", "width": 1.2 },
                        { "kind": "vline", "x": 6.0, "color": "#777777", "style": "dotted", "width": 1.2 },
                        { "kind": "vline", "x": 9.0, "color": "#777777", "style": "dotted", "width": 1.2 }
                    ]
                }
            ]
        });

        let spec = FigureSpec::from_value(&spec_json).expect("parse 3-pad figure");
        let layout = solve_layout(&spec);
        // All 3 stacked pads share exact left/right frame alignment and non-overlapping vertical spans.
        assert!((layout.panels[0].frame.x0 - layout.panels[1].frame.x0).abs() < 1e-6);
        assert!((layout.panels[1].frame.x0 - layout.panels[2].frame.x0).abs() < 1e-6);
        assert!((layout.panels[0].frame.x1 - layout.panels[2].frame.x1).abs() < 1e-6);
        assert!(layout.panels[0].frame.bottom < layout.panels[1].frame.top);
        assert!(layout.panels[1].frame.bottom < layout.panels[2].frame.top);
        assert!(
            !layout.panels[0].draw_x_labels
                && !layout.panels[1].draw_x_labels
                && layout.panels[2].draw_x_labels
        );
        assert!(layout.panels[2].cat_axis_margin > 20.0 && layout.panels[2].brackets_height > 30.0);
        assert!(
            layout.panels[2].frame.bottom
                + layout.panels[2].cat_axis_margin
                + layout.panels[2].brackets_height
                <= layout.height
        );

        let canvas = draw(&spec).expect("render 3-pad figure");
        let svg = canvas.svg();
        // Verify off-scale crimson triangle marker & hatched clipPaths exist
        assert!(
            svg.contains("#bd1f01"),
            "expected off-scale red triangle / signal curve"
        );
        assert!(svg.contains("<clipPath"), "expected vector hatch clipPaths");
        let png = canvas.to_png(150.0).expect("PNG render");
        assert!(png.len() > 10_000);
        let pdf = canvas.to_pdf().expect("PDF render");
        assert!(pdf.starts_with(b"%PDF-"));
        maybe_save_verify(&canvas, "showcase_1_3pad_sr_summary.png");
    }

    #[test]
    fn showcase_2_multi_experiment_2d_overlay_with_wedge_lep2_glow_inset_and_sidebar() {
        let spec_json = json!({
            "experiment": "atlas",
            "status": "Preliminary",
            "suptitle": "Compressed Electroweakino 95% CL Exclusion Summary",
            "header_left": "#bf{CMS + ATLAS}  #it{Compilation}",
            "header_right": "#sqrt{s} = 13 TeV, 138#minus140 fb^{-1}",
            "footnote": "Representative multi-experiment comparison rendered natively with hep-fig v1.0 Scene Engine.",
            "sidebar": {
                "side": "right",
                "width_frac": 0.34,
                "blocks": [
                    {
                        "kind": "style_key",
                        "title": "Line Conventions",
                        "frame": true,
                        "entries": [
                            { "label": "Observed 95% CL", "color": "#222222", "line": "#222222", "line_width": 2.4, "style": "solid" },
                            { "label": "Expected 95% CL", "color": "#222222", "line": "#222222", "line_width": 1.9, "style": "dashed" },
                            { "label": "LEP2 excluded",   "color": "#BFC5CC", "fill": "#BFC5CC", "fill_alpha": 0.55 },
                            { "label": "Kinematically forbidden", "color": "#EAECEE", "fill": "#EAECEE", "fill_alpha": 0.65, "hatch": "///", "hatch_color": "#777777" }
                        ]
                    },
                    {
                        "kind": "legend",
                        "title": "Analyses (95% CL)",
                        "panel": 0,
                        "ncol": 1,
                        "frame": true
                    },
                    {
                        "kind": "note",
                        "text": "Higgsino simplified model:\n#tilde{#chi}^{#pm}_{1} #rightarrow W*#tilde{#chi}^{0}_{1}, #tilde{#chi}^{0}_{2} #rightarrow Z*#tilde{#chi}^{0}_{1}\nwith m(#tilde{#chi}^{#pm}_{1}) = #frac{1}{2}[m(#tilde{#chi}^{0}_{2}) + m(#tilde{#chi}^{0}_{1})].",
                        "bg": "#F6F8FA",
                        "border": "#CBD2D9",
                        "rx": 6.0,
                        "size": 0.023
                    }
                ]
            },
            "panels": [
                {
                    "id": "main",
                    "x_axis": { "title": "m(#tilde{#chi}^{0}_{2}) [GeV]", "range": [80.0, 320.0] },
                    "y_axis": { "title": "m(#tilde{#chi}^{0}_{1}) [GeV]", "range": [60.0, 300.0] },
                    "grid": { "x": true, "y": true, "style": "dotted" },
                    "legend": { "pos": "none" },
                    "layers": [
                        {
                            "kind": "band",
                            "zorder": 1.0,
                            "polygons": [[[80.0, 80.0], [300.0, 300.0], [80.0, 300.0]]],
                            "color": "#EAECEE",
                            "alpha": 0.60,
                            "hatch": "///",
                            "hatch_color": "#888888",
                            "edge_color": "#666666",
                            "edge_style": "dashed",
                            "edge_width": 1.3
                        },
                        {
                            "kind": "annotation",
                            "zorder": 2.0,
                            "text": "m(#tilde{#chi}^{0}_{1}) > m(#tilde{#chi}^{0}_{2})",
                            "x": 185.0,
                            "y": 193.0,
                            "coords": "data",
                            "slope": 1.0,
                            "color": "#555555",
                            "size": 0.027,
                            "align": "bottom-center",
                            "clip": true
                        },
                        {
                            "kind": "vspan",
                            "zorder": 2.5,
                            "x0": 80.0,
                            "x1": 103.5,
                            "color": "#BFC5CC",
                            "alpha": 0.55,
                            "edge_color": "#7F8C8D",
                            "edge_style": "solid",
                            "text": "LEP2 limit",
                            "text_angle": 90.0,
                            "text_size": 0.024,
                            "text_color": "#333333"
                        },
                        {
                            "kind": "curve",
                            "zorder": 8.0,
                            "label": "ATLAS 2l soft (139 fb^{-1})",
                            "x": [103.5, 130.0, 165.0, 195.0, 210.0, 190.0, 140.0, 103.5],
                            "y": [100.0, 124.0, 152.0, 175.0, 170.0, 135.0, 90.0, 62.0],
                            "color": "#0072B2",
                            "width": 2.2,
                            "style": "solid"
                        },
                        {
                            "kind": "curve",
                            "zorder": 7.9,
                            "x": [103.5, 135.0, 170.0, 200.0, 215.0, 192.0, 142.0, 103.5],
                            "y": [100.0, 128.0, 155.0, 177.0, 168.0, 132.0, 88.0, 62.0],
                            "color": "#0072B2",
                            "width": 1.8,
                            "style": "dashed"
                        },
                        {
                            "kind": "curve",
                            "zorder": 9.0,
                            "label": "CMS 2l/3l soft (138 fb^{-1})",
                            "x": [103.5, 145.0, 185.0, 220.0, 232.0, 215.0, 165.0, 103.5],
                            "y": [101.0, 138.0, 172.0, 194.0, 184.0, 148.0, 102.0, 68.0],
                            "color": "#D55E00",
                            "width": 2.2,
                            "style": "solid"
                        },
                        {
                            "kind": "curve",
                            "zorder": 11.0,
                            "label": "Combined 2l+3l+ISR (hero)",
                            "segments": [
                                [[103.5, 102.0], [150.0, 146.0], [205.0, 195.0], [248.0, 224.0], [262.0, 208.0], [245.0, 162.0], [190.0, 112.0], [103.5, 65.0]]
                            ],
                            "color": "#BD1F01",
                            "width": 2.8,
                            "style": "solid",
                            "round": true,
                            "glow_alpha": 0.22,
                            "glow_width": 8.0
                        }
                    ]
                },
                {
                    "id": "zoom_inset",
                    "title": "Compressed Zoom",
                    "inset": { "parent": 0, "rect": [0.56, 0.08, 0.40, 0.34] },
                    "x_axis": { "range": [160.0, 270.0] },
                    "y_axis": { "range": [140.0, 240.0] },
                    "grid": { "x": true, "y": true },
                    "legend": { "pos": "none" },
                    "layers": [
                        {
                            "kind": "band",
                            "polygons": [[[160.0, 160.0], [240.0, 240.0], [160.0, 240.0]]],
                            "color": "#EAECEE",
                            "alpha": 0.65,
                            "hatch": "///",
                            "hatch_color": "#888888"
                        },
                        {
                            "kind": "curve",
                            "x": [165.0, 205.0, 248.0, 262.0, 245.0],
                            "y": [155.0, 195.0, 224.0, 208.0, 162.0],
                            "color": "#BD1F01",
                            "width": 2.4,
                            "glow_alpha": 0.22
                        }
                    ]
                }
            ]
        });

        let spec = FigureSpec::from_value(&spec_json).expect("parse 2D overlay + sidebar + inset");
        let layout = solve_layout(&spec);
        assert!(layout.sidebar_rect.is_some());
        let sr = layout.sidebar_rect.unwrap();
        assert!(
            sr.x > layout.panels[0].frame.x1,
            "sidebar must clear main frame"
        );
        assert!(layout.panels[1].is_inset);
        assert!(layout.panels[1].pad_rect.x >= layout.panels[0].frame.x0);
        assert!(
            layout.panels[1].pad_rect.x + layout.panels[1].pad_rect.w
                <= layout.panels[0].frame.x1 + 1.0
        );

        let canvas = draw(&spec).expect("render 2D overlay + sidebar + inset");
        let svg = canvas.svg();
        assert!(svg.contains("Line Conventions"));
        assert!(svg.contains("LEP2 limit"));
        assert!(svg.contains("stroke-linecap=\"round\""));
        let png = canvas.to_png(150.0).expect("PNG render");
        assert!(png.len() > 10_000);
        maybe_save_verify(&canvas, "showcase_2_2d_overlay_sidebar.png");
    }

    #[test]
    fn showcase_3_grid_1x2_reversed_colorbar_delaunay_contours_and_callouts() {
        // Panel 0: regular 20x20 grid with log_z reversed colorbar, triangular clip polygon, smooth labeled contours
        let nx = 20usize;
        let ny = 20usize;
        let x_edges: Vec<f64> = (0..=nx).map(|i| 100.0 + 25.0 * i as f64).collect();
        let y_edges: Vec<f64> = (0..=ny).map(|j| 0.0 + 25.0 * j as f64).collect();
        let mut grid = vec![vec![f64::NAN; nx]; ny];
        for j in 0..ny {
            let y = 0.5 * (y_edges[j] + y_edges[j + 1]);
            for i in 0..nx {
                let x = 0.5 * (x_edges[i] + x_edges[i + 1]);
                if y < x - 20.0 {
                    let r = ((x - 180.0) / 220.0).hypot((y - 60.0) / 180.0);
                    grid[j][i] = (0.18 * (2.6 * r).exp()).clamp(0.15, 12.0);
                }
            }
        }

        // Panel 1: scattered (x, y, z) points interpolated via Delaunay triangulation!
        let mut scatter = Vec::new();
        for ix in 0..11 {
            for iy in 0..11 {
                let x = 200.0 + 60.0 * ix as f64;
                let y = 50.0 + 45.0 * iy as f64;
                if y < x - 80.0 {
                    let eff = 0.45
                        * (-((x - 500.0) / 260.0).powi(2) - ((y - 180.0) / 180.0).powi(2)).exp()
                        + 0.03;
                    scatter.push(json!([x, y, eff]));
                }
            }
        }

        let spec_json = json!({
            "experiment": "atlas",
            "status": "Simulation Internal",
            "suptitle": "2D Signal Plane Limits & Acceptance #times Efficiency",
            "header_left": "#bf{#it{ATLAS}} Simulation Internal",
            "header_right": "#sqrt{s} = 13 TeV, 139 fb^{-1}",
            "layout": { "kind": "grid", "rows": 1, "cols": 2, "col_gap": 22.0 },
            "panels": [
                {
                    "id": "xsec_limit",
                    "title": "95% CL Upper Limit (Inverted Colorbar)",
                    "x_axis": { "title": "m(#tilde{t}_{1}) [GeV]", "range": [100.0, 600.0] },
                    "y_axis": { "title": "m(#tilde{#chi}^{0}_{1}) [GeV]", "range": [0.0, 500.0] },
                    "colorbar": {
                        "show": true,
                        "title": "#sigma_{obs} / #sigma_{SUSY}",
                        "palette": "ylgnbu",
                        "z_range": [0.15, 10.0],
                        "log_z": true,
                        "n_levels": 16,
                        "reversed": true
                    },
                    "legend": { "pos": "top-left" },
                    "layers": [
                        {
                            "kind": "heatmap",
                            "x_edges": x_edges,
                            "y_edges": y_edges,
                            "values": grid,
                            "clip_polygon": [[100.0, 0.0], [600.0, 0.0], [600.0, 500.0], [100.0, 0.0]],
                            "rasterize": "false"
                        },
                        {
                            "kind": "contours",
                            "from_heatmap": true,
                            "levels": [0.5, 1.0, 2.0, 5.0],
                            "smooth": true,
                            "labels": true,
                            "label_fmt": ".2g",
                            "color": "#111111",
                            "width": 2.0,
                            "style": "solid",
                            "legend_label": "#sigma_{obs}/#sigma_{SUSY} contours"
                        },
                        {
                            "kind": "arrow",
                            "x1": 240.0,
                            "y1": 340.0,
                            "x2": 395.0,
                            "y2": 145.0,
                            "coords": "data",
                            "color": "#BD1F01",
                            "width": 2.0,
                            "text": "Benchmark\n(400, 140) GeV",
                            "text_pos": "start",
                            "box": true,
                            "box_bg": "#FFFFFF",
                            "box_border": "#BD1F01",
                            "text_size": 0.025
                        }
                    ]
                },
                {
                    "id": "delaunay_eff",
                    "title": "Delaunay Acceptance #times Efficiency",
                    "x_axis": { "title": "m(#tilde{g}) [GeV]", "range": [200.0, 800.0] },
                    "y_axis": { "title": "m(#tilde{#chi}^{0}_{1}) [GeV]", "range": [50.0, 500.0] },
                    "grid": { "x": true, "y": true, "over_heatmap": true, "style": "dotted" },
                    "colorbar": {
                        "show": true,
                        "title": "A #times #varepsilon",
                        "palette": "viridis",
                        "z_range": [0.0, 0.50],
                        "n_levels": 20
                    },
                    "legend": { "pos": "top-left", "frame": true, "bg": "#FFFFFF", "alpha": 0.94 },
                    "layers": [
                        {
                            "kind": "heatmap",
                            "scatter": scatter,
                            "nx": 64,
                            "ny": 64,
                            "rasterize": "auto"
                        },
                        {
                            "kind": "contours",
                            "from_heatmap": true,
                            "levels": [0.10, 0.20, 0.30, 0.40],
                            "smooth": true,
                            "labels": true,
                            "label_fmt": ".2f",
                            "color": "#FFFFFF",
                            "width": 1.8,
                            "style": "dashed"
                        },
                        {
                            "kind": "contours",
                            "from_heatmap": true,
                            "levels": [0.25],
                            "smooth": true,
                            "labels": false,
                            "color": "#FF6B35",
                            "width": 2.4,
                            "style": "solid",
                            "legend_label": "A #times #varepsilon = 0.25"
                        },
                        {
                            "kind": "vline",
                            "x": 500.0,
                            "color": "#E67E22",
                            "style": "dashed",
                            "width": 1.6,
                            "label": "m_{cut}",
                            "label_y": 0.94
                        },
                        {
                            "kind": "arrow",
                            "x1": 0.50,
                            "y1": 0.78,
                            "x2": 0.62,
                            "y2": 0.78,
                            "coords": "axes",
                            "color": "#E67E22",
                            "width": 2.2
                        }
                    ]
                }
            ]
        });

        let spec = FigureSpec::from_value(&spec_json).expect("parse 1x2 grid");
        let layout = solve_layout(&spec);
        assert!((layout.width - 1200.0).abs() < 1e-6);
        assert!(layout.panels[0].frame.x1 < layout.panels[1].frame.x0);
        assert!((layout.panels[0].frame.top - layout.panels[1].frame.top).abs() < 1e-6);
        assert!(layout.panels[0].has_colorbar && layout.panels[1].has_colorbar);

        let canvas = draw(&spec).expect("render 1x2 grid");
        let svg = canvas.svg();
        assert!(
            svg.contains("data:image/png;base64,"),
            "expected auto-rasterized 64x64 Delaunay heatmap"
        );
        assert!(svg.contains("Benchmark"), "expected callout box text");
        let png = canvas.to_png(150.0).expect("PNG render");
        assert!(png.len() > 15_000);
        maybe_save_verify(&canvas, "showcase_3_grid_1x2_heatmap_contours.png");
    }

    #[test]
    fn secondary_axes_error_rows_hspan_horizontal_bars_and_cli_dispatch() {
        let spec_json = json!({
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "layout": { "kind": "grid", "rows": 1, "cols": 2 },
            "panels": [
                {
                    "title": "Dual Axes (x2 + y2) & HSpan",
                    "x_axis": { "title": "p_{T} [GeV]", "range": [20.0, 220.0], "tick_dir": "out" },
                    "x2_axis": { "title": "E_{T} / m_{W}", "range": [0.25, 2.75], "tick_dir": "out" },
                    "y_axis": { "title": "Efficiency", "range": [0.0, 1.2], "color": "#1F77B4" },
                    "y2_axis": { "title": "Rate [kHz]", "range": [0.0, 100.0], "color": "#BD1F01", "tick_dir": "both" },
                    "layers": [
                        { "kind": "hspan", "y0": 0.90, "y1": 1.00, "color": "#3D9350", "alpha": 0.18, "label": "Plateau 90#minus100%" },
                        {
                            "kind": "band",
                            "x": [20.0, 60.0, 100.0, 140.0, 180.0, 220.0],
                            "y_lo": [0.10, 0.62, 0.88, 0.93, 0.95, 0.95],
                            "y_hi": [0.18, 0.72, 0.94, 0.98, 0.99, 0.99],
                            "center_y": [0.14, 0.67, 0.91, 0.96, 0.97, 0.97],
                            "color": "#1F77B4",
                            "alpha": 0.25,
                            "label": "Trigger eff. (#pm1#sigma)"
                        },
                        {
                            "kind": "curve",
                            "axis": "y2",
                            "x": [20.0, 60.0, 100.0, 140.0, 180.0, 220.0],
                            "y": [88.0, 52.0, 24.0, 11.0, 5.0, 2.5],
                            "color": "#BD1F01",
                            "width": 2.2,
                            "style": "dashed",
                            "marker": "square",
                            "label": "Trigger rate (y2)"
                        }
                    ]
                },
                {
                    "title": "Measurement Forest & Horizontal Bars",
                    "x_axis": { "title": "#mu = #sigma / #sigma_{SM}", "range": [0.4, 1.6] },
                    "y_axis": { "categories": ["ATLAS 2l", "ATLAS 3l", "CMS 2l", "CMS 3l", "Combined"] },
                    "layers": [
                        { "kind": "vline", "x": 1.0, "color": "#3D9350", "style": "dashed", "width": 1.5, "label": "SM" },
                        {
                            "kind": "bars",
                            "horizontal": true,
                            "values": [0.92, 1.08, 0.96, 1.12, 1.02],
                            "baseline": 1.0,
                            "width_frac": 0.35,
                            "pos_color": "#FFA90E",
                            "neg_color": "#3F90DA",
                            "alpha": 0.28,
                            "label": "Shift from SM"
                        },
                        {
                            "kind": "error_rows",
                            "y_positions": [0.0, 1.0, 2.0, 3.0, 4.0],
                            "values": [0.92, 1.08, 0.96, 1.12, 1.02],
                            "stat_lo": [0.12, 0.14, 0.11, 0.15, 0.07],
                            "stat_hi": [0.13, 0.15, 0.12, 0.16, 0.07],
                            "tot_lo": [0.18, 0.21, 0.16, 0.22, 0.11],
                            "tot_hi": [0.19, 0.22, 0.17, 0.23, 0.11],
                            "color": "#1F5A99",
                            "label": "Measured #mu"
                        }
                    ]
                }
            ]
        });

        let text = spec_json.to_string();
        // Verify full dispatch path via cmd::plots::draw_json & schema lookup!
        assert!(crate::plots::SCHEMA_NAMES.contains(&"figure"));
        assert!(crate::plots::schema("figure").is_some());
        let canvas = crate::cmd::plots::draw_json("figure", &text).expect("draw_json figure");
        let svg = canvas.svg();
        assert!(svg.contains("Rate [kHz]"));
        assert!(svg.contains("Combined"));
        let png = canvas.to_png(150.0).expect("PNG render");
        assert!(png.len() > 10_000);
        maybe_save_verify(&canvas, "showcase_4_dual_axes_and_forest.png");
    }

    #[test]
    fn spec_validation_errors_are_descriptive() {
        assert!(FigureSpec::from_json("{}").is_err());
        assert!(FigureSpec::from_json(r#"{"panels": []}"#).is_err());
        assert!(FigureSpec::from_json(r#"{"panels": [{"layers": [{"kind": "bogus"}]}]}"#).is_err());
        assert!(
            FigureSpec::from_json(r#"{"layout": {"kind": "invalid"}, "panels": [{}]}"#).is_err()
        );
        assert!(FigureSpec::from_json(
            r#"{"panels": [{"inset": {"parent": 0, "rect": [0,0,0.5,0.5]}}]}"#
        )
        .is_err());
    }
}
