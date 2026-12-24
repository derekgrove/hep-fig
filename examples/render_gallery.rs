//! Regenerates synthetic binary/grid fixtures (`limits.json`, `zscore.root`) and renders every
//! figure shown in `docs/figures.md` using the `hep-fig` CLI binary.
//!
//! Run from the repository root:
//! ```text
//! cargo run --example render_gallery
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use hep_root::write::{Axis, Directory, Histogram, HistogramClass, Options};

fn write_limits_json(path: &Path) {
    let mut entries = Vec::new();
    for m1 in (200..=600).step_by(25) {
        for dm in (20..=180).step_by(20) {
            let m2 = m1 - dm;
            if m2 < 20 {
                continue;
            }
            let m1_lim = 250.0 + 230.0 * (1.0 - (-((dm as f64 - 10.0) / 55.0)).exp());
            let exp0 =
                ((m1 as f64 - m1_lim) / 140.0).exp() * (0.4 + 1.8 * (-(dm as f64) / 85.0).exp());
            let exp_m1 = 0.74 * exp0;
            let exp_p1 = 1.35 * exp0;
            let obs = 0.94 * exp0;
            entries.push(format!(
                "  \"sig_{m1}_{m2}\": {{\"exp-1\": {exp_m1:.4}, \"exp0\": {exp0:.4}, \"exp+1\": {exp_p1:.4}, \"obs\": {obs:.4}}}"
            ));
        }
    }
    let body = format!("{{\n{}\n}}\n", entries.join(",\n"));
    fs::write(path, body).expect("write limits.json");
}

fn write_zscore_root(path: &Path) {
    // 32 bins over [-4, 4] (bin width 0.25), synthetic pulls drawn from a near-unit normal (~460 entries)
    let bins = 32usize;
    let xmin = -4.0f64;
    let xmax = 4.0f64;
    let bw = (xmax - xmin) / bins as f64;
    let counts: [f64; 32] = [
        0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 3.0, 5.0, 9.0, 14.0, 21.0, 29.0, 36.0, 41.0, 45.0, 47.0,
        44.0, 43.0, 37.0, 31.0, 23.0, 16.0, 11.0, 6.0, 3.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    let mut tsumw = 0.0;
    let mut tsumw2 = 0.0;
    let mut tsumwx = 0.0;
    let mut tsumwx2 = 0.0;
    for (i, &w) in counts.iter().enumerate() {
        let x = xmin + (i as f64 + 0.5) * bw;
        tsumw += w;
        tsumw2 += w;
        tsumwx += w * x;
        tsumwx2 += w * x * x;
    }
    let mut h = Histogram::new(
        HistogramClass::TH1D,
        "histz",
        "Post-fit pull distribution",
        Axis::Fixed {
            bins,
            min: xmin,
            max: xmax,
        },
    )
    .with_values(&counts)
    .with_variances(&counts);
    h.entries = Some(tsumw);
    h.stats = Some(vec![tsumw, tsumw2, tsumwx, tsumwx2]);
    h.x_title = "z-score".into();
    h.y_title = "Fit bins / 0.25".into();

    let mut top = Directory::new();
    top.add_histogram(h).expect("add histz");
    top.write_file(path, &Options::default())
        .expect("write zscore.root");
}

fn write_massfit_json(path: &Path) {
    // Classic LHCb-style B+ -> J/psi K+ invariant-mass peak over [5160, 5400] MeV/c^2
    let n_bins = 32usize;
    let lo = 5160.0f64;
    let hi = 5400.0f64;
    let bw = (hi - lo) / n_bins as f64;
    let sig = |m: f64| 620.0 * (-0.5 * ((m - 5279.3) / 16.5).powi(2)).exp();
    let comb = |m: f64| 52.0 * (-0.0028 * (m - lo)).exp();
    let part = |m: f64| 88.0 * (-0.5 * ((m - 5172.0) / 18.0).powi(2)).exp();
    let edges: Vec<f64> = (0..=n_bins).map(|i| lo + i as f64 * bw).collect();
    // Deterministic realistic Poisson fluctuations (~[-1.8, +1.8] sigma)
    let z_fluct: [f64; 32] = [
        0.5, -0.7, 0.9, -0.4, 1.1, -0.8, 0.3, -1.2, 0.6, 0.4, -0.9, 1.3, -0.5, 0.8, -0.6, 1.0,
        -0.4, 0.7, -1.1, 0.5, -0.8, 1.2, -0.3, 0.9, -0.6, 0.2, -1.0, 0.8, -0.5, 0.6, -0.9, 0.4,
    ];
    let counts: Vec<f64> = (0..n_bins)
        .map(|i| {
            let m = lo + (i as f64 + 0.5) * bw;
            let mu = sig(m) + comb(m) + part(m);
            (mu + z_fluct[i] * mu.sqrt()).max(1.0).round()
        })
        .collect();
    let n_fit = 96usize;
    let fit_x: Vec<f64> = (0..=n_fit)
        .map(|i| lo + (hi - lo) * i as f64 / n_fit as f64)
        .collect();
    let fit_sig: Vec<f64> = fit_x.iter().map(|&m| sig(m)).collect();
    let fit_comb: Vec<f64> = fit_x.iter().map(|&m| comb(m)).collect();
    let fit_part: Vec<f64> = fit_x.iter().map(|&m| part(m)).collect();
    let fit_y: Vec<f64> = fit_x.iter().map(|&m| sig(m) + comb(m) + part(m)).collect();
    let fmt = |v: &[f64]| {
        v.iter()
            .map(|x| format!("{x:.2}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let body = format!(
        r##"{{
  "experiment": "lhcb",
  "status": "Preliminary",
  "lumi_label": "9 fb^{{-1}}",
  "extra_lines": ["B^{{+}} #rightarrow J/#psi K^{{+}}"],
  "x_title": "m(J/#psi K^{{+}}) [MeV/c^{{2}}]",
  "y_title": "Candidates / (7.5 MeV/c^{{2}})",
  "edges": [{}],
  "counts": [{}],
  "fit_x": [{}],
  "fit_y": [{}],
  "fit_label": "Total fit",
  "fit_color": "#0078FF",
  "components": [
    {{"label": "Signal peak", "y": [{}], "color": "#0AAFB6", "style": "solid", "fill_alpha": 0.25}},
    {{"label": "Combinatorial", "y": [{}], "color": "#FF6600", "style": "dashed"}},
    {{"label": "Part. reco.", "y": [{}], "color": "#FF3333", "style": "dotted"}}
  ]
}}
"##,
        fmt(&edges),
        fmt(&counts),
        fmt(&fit_x),
        fmt(&fit_y),
        fmt(&fit_sig),
        fmt(&fit_comb),
        fmt(&fit_part),
    );
    fs::write(path, body).expect("write massfit.json");
}

fn write_hist2d_json(path: &Path) {
    // Classic 3-body Dalitz / phase-space density map with two crossing resonance bands
    let n = 36usize;
    let (lo, hi) = (0.0f64, 3.0f64);
    let edges: Vec<f64> = (0..=n)
        .map(|i| lo + (hi - lo) * i as f64 / n as f64)
        .collect();
    let inside_dalitz = |x: f64, y: f64| -> bool {
        let u = (x - 0.12) / 2.55;
        let v = (y - 0.12) / 2.55;
        u > 0.0 && v > 0.0 && (u + v) < 1.0 && (u.powf(0.85) + v.powf(0.85)) < 1.04
    };
    let mut rows = Vec::with_capacity(n);
    for iy in 0..n {
        let y = 0.5 * (edges[iy] + edges[iy + 1]);
        let mut row = Vec::with_capacity(n);
        for ix in 0..n {
            let x = 0.5 * (edges[ix] + edges[ix + 1]);
            let val = if inside_dalitz(x, y) {
                let bw1 = 1.0 / ((x - 0.80).powi(2) + 0.035);
                let bw2 = 1.0 / ((y - 0.62).powi(2) + 0.030);
                let bw3 = 1.0 / ((x + y - 2.05).powi(2) + 0.045);
                (18.0 + 4.8 * bw1 + 4.2 * bw2 + 2.4 * bw3).round()
            } else {
                0.0
            };
            row.push(format!("{val:.0}"));
        }
        rows.push(format!("    [{}]", row.join(", ")));
    }
    // Smooth kinematic boundary overlay curve
    let mut bx = Vec::new();
    let mut by = Vec::new();
    for k in 0..=40 {
        let t = k as f64 / 40.0;
        let x = 0.12 + 2.55 * t;
        let y = 0.12 + 2.55 * (1.0 - t).max(0.0);
        bx.push(format!("{x:.3}"));
        by.push(format!("{y:.3}"));
    }
    let fmt = |v: &[f64]| {
        v.iter()
            .map(|x| format!("{x:.3}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let body = format!(
        r##"{{
  "experiment": "atlas",
  "status": "Simulation Preliminary",
  "label_loc": "top-right",
  "lumi_label": "#sqrt{{s}} = 13 TeV",
  "extra_lines": ["Three-body Dalitz plane"],
  "x_title": "m^{{2}}_{{12}} [GeV^{{2}}]",
  "y_title": "m^{{2}}_{{23}} [GeV^{{2}}]",
  "z_title": "Candidates / bin",
  "palette": "viridis",
  "mask_zeros": true,
  "x_edges": [{}],
  "y_edges": [{}],
  "values": [
{}
  ],
  "overlays": [
    {{"x": [{}], "y": [{}], "color": "#222222", "style": "dashed"}}
  ]
}}
"##,
        fmt(&edges),
        fmt(&edges),
        rows.join(",\n"),
        bx.join(", "),
        by.join(", "),
    );
    fs::write(path, body).expect("write hist2d.json");
}

fn run_cli(bin: &Path, args: &[&str]) {
    let status = Command::new(bin)
        .args(args)
        .status()
        .expect("launch hep-fig");
    assert!(status.success(), "hep-fig {:?} failed with {status}", args);
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let inputs = root.join("docs/examples/inputs");
    let figures = root.join("docs/examples/figures");
    fs::create_dir_all(&inputs).expect("create inputs dir");
    fs::create_dir_all(&figures).expect("create figures dir");

    write_limits_json(&inputs.join("limits.json"));
    write_zscore_root(&inputs.join("zscore.root"));
    write_massfit_json(&inputs.join("massfit.json"));
    write_hist2d_json(&inputs.join("hist2d.json"));

    // Build hep-fig binary via cargo so gallery renders use the current workspace binary
    let build = Command::new("cargo")
        .args(["build", "--bin", "hep-fig"])
        .current_dir(&root)
        .status()
        .expect("cargo build");
    assert!(build.success(), "cargo build --bin hep-fig failed");
    let bin = root.join("target/debug/hep-fig");

    let inp = |f: &str| inputs.join(f).to_string_lossy().into_owned();
    let fig = |f: &str| figures.join(f).to_string_lossy().into_owned();

    // 1. Stack plot
    run_cli(
        &bin,
        &[
            "stack",
            &inp("diagnostics.json"),
            "--labels",
            &inp("stack_labels.json"),
            "--processes",
            &inp("processes.toml"),
            "--fit",
            "fit_b",
            "--dpi",
            "180",
            "--out",
            &fig("stack.png"),
        ],
    );

    // 2. Expected significance
    run_cli(
        &bin,
        &[
            "significance",
            &inp("significance.json"),
            "--processes",
            &inp("processes.toml"),
            "--dpi",
            "180",
            "--out",
            &fig("significance.png"),
        ],
    );

    // 3. Multi-fit significance comparison points
    run_cli(
        &bin,
        &[
            "points",
            &inp("points_spec.json"),
            "--dpi",
            "180",
            "--out",
            &fig("points.png"),
        ],
    );

    // 4. Cutflow2D: yield table
    run_cli(
        &bin,
        &[
            "cutflow2d",
            &inp("yields.json"),
            "--groups",
            &inp("cutflow_groups.toml"),
            "--processes",
            &inp("processes.toml"),
            "--lumi",
            "138",
            "--mode",
            "yield",
            "--dpi",
            "180",
            "--out",
            &fig("cutflow2d_yield.png"),
        ],
    );

    // 5. Cutflow2D: Zbi sensitivity table
    run_cli(
        &bin,
        &[
            "cutflow2d",
            &inp("yields.json"),
            "--groups",
            &inp("cutflow_groups.toml"),
            "--processes",
            &inp("processes.toml"),
            "--lumi",
            "138",
            "--mode",
            "Zbi",
            "--dpi",
            "180",
            "--out",
            &fig("cutflow2d_zbi.png"),
        ],
    );

    // 6. Styled yield tables with Sum column
    run_cli(
        &bin,
        &[
            "tables",
            &inp("yields.json"),
            "--tables",
            &inp("cutflow_groups.toml"),
            "--labels",
            &inp("table_labels.json"),
            "--lumi",
            "138",
            "--mode",
            "yield",
            "--dpi",
            "180",
            "--out",
            &fig("tables_yield.png"),
        ],
    );

    // 7. Impacts (Combine style)
    run_cli(
        &bin,
        &[
            "impacts",
            &inp("impacts.json"),
            "--translate",
            &inp("impacts_translate.json"),
            "--dpi",
            "180",
            "--out",
            &fig("impacts_combine.png"),
        ],
    );

    // 8. Impacts (custom grouped scale-factor style)
    run_cli(
        &bin,
        &[
            "impacts",
            &inp("impacts.json"),
            "--style",
            "custom",
            "--datacard",
            &inp("datacard.txt"),
            "--group",
            "all_impact",
            "--dpi",
            "180",
            "--out",
            &fig("impacts_custom.png"),
        ],
    );

    // 9 & 10. Limits (2D mass planes: can_MC and can_dM)
    let limits_tmp = root.join("target/gallery_limits");
    let _ = fs::remove_dir_all(&limits_tmp);
    fs::create_dir_all(&limits_tmp).expect("create temp limits dir");
    run_cli(
        &bin,
        &[
            "limits",
            &inp("limits.json"),
            "--xsec",
            &inp("xsec.csv"),
            "--lumi-label",
            "138 fb^{-1} (13 TeV)",
            "--format",
            "png",
            "--dpi",
            "180",
            "--out",
            &limits_tmp.to_string_lossy(),
        ],
    );
    fs::copy(
        limits_tmp.join("limits_can_MC.png"),
        figures.join("limits_mc.png"),
    )
    .expect("copy limits_mc.png");
    fs::copy(
        limits_tmp.join("limits_can_dM.png"),
        figures.join("limits_dm.png"),
    )
    .expect("copy limits_dm.png");
    let _ = fs::remove_dir_all(&limits_tmp);

    // 11. Z-score pull distribution
    run_cli(
        &bin,
        &[
            "zscore",
            &inp("zscore.root"),
            "--hist",
            "histz",
            "--dpi",
            "180",
            "--out",
            &fig("zscore.png"),
        ],
    );

    // 12–23. Standard JSON-driven HEP publication figures
    for kind in [
        "brazil", "nll", "matrix", "overlay", "forest", "gof", "eff", "roc", "massfit", "spectrum",
        "hist", "hist2d",
    ] {
        run_cli(
            &bin,
            &[
                kind,
                &inp(&format!("{kind}.json")),
                "--dpi",
                "180",
                "--out",
                &fig(&format!("{kind}.png")),
            ],
        );
    }

    // 24. Generic 2D log-x / log-y / log-z histogram with over-cell major+minor grid and iso-contours
    {
        let n = 16usize;
        let edges: Vec<f64> = (0..=n)
            .map(|i| (10f64.powf(1.0 + 2.0 * (i as f64 / n as f64)) * 100.0).round() / 100.0)
            .collect();
        let mut rows = Vec::with_capacity(n);
        for iy in 0..n {
            let ly = 0.5 * (edges[iy].log10() + edges[iy + 1].log10());
            let mut row = Vec::with_capacity(n);
            for ix in 0..n {
                let lx = 0.5 * (edges[ix].log10() + edges[ix + 1].log10());
                let d1 = ((lx - 2.02) + (ly - 1.92)) / 0.50;
                let d2 = ((lx - 2.02) - (ly - 1.92)) / 0.23;
                let z = 1800.0 * (-0.5 * (d1 * d1 + d2 * d2)).exp()
                    + 260.0
                        * (-0.5 * (((lx - 1.55) / 0.28).powi(2) + ((ly - 2.25) / 0.25).powi(2)))
                            .exp();
                let rounded = if z < 1.2 {
                    0.0
                } else {
                    (z * 10.0).round() / 10.0
                };
                row.push(rounded);
            }
            rows.push(row);
        }
        let spec = serde_json::json!({
            "experiment": "none",
            "lumi_label": "#sqrt{s} = 13.6 TeV",
            "x_title": "Leading jet p_{T} [GeV]",
            "y_title": "Subleading jet p_{T} [GeV]",
            "z_title": "Events / bin",
            "x_edges": edges,
            "y_edges": edges,
            "values": rows,
            "palette": "inferno",
            "log_x": true,
            "log_y": true,
            "log_z": true,
            "grid": true,
            "minor_grid": true,
            "grid_style": "dashed",
            "contours": [15.0, 90.0, 420.0, 1200.0],
            "contour_color": "white",
            "contour_width": 1.6
        });
        fs::write(
            inputs.join("hist2d_log.json"),
            serde_json::to_string_pretty(&spec).expect("serialize hist2d_log.json"),
        )
        .expect("write hist2d_log.json");
        run_cli(
            &bin,
            &[
                "hist2d",
                &inp("hist2d_log.json"),
                "--dpi",
                "180",
                "--out",
                &fig("hist2d_log.png"),
            ],
        );
    }

    // 25. Dense 2D mass-plane exclusion figure with auto-rasterized 20-level YlGnBu_r heatmap,
    // shaded ±1σ band, compound 3-line legend swatch, auto-corner frameless legend, rotated diagonal
    // kinematic annotation (`slope: 1.0`), and unclipped frame-border markers (`clip_markers: false`).
    {
        let n = 100usize;
        let (x0, x1) = (100.0, 900.0);
        let (y0, y1) = (0.0, 650.0);
        let mut rows = Vec::with_capacity(n);
        for iy in 0..n {
            let y = y0 + (iy as f64 + 0.5) * (y1 - y0) / n as f64;
            let mut row = Vec::with_capacity(n);
            for ix in 0..n {
                let x = x0 + (ix as f64 + 0.5) * (x1 - x0) / n as f64;
                if y > x - 80.0 {
                    row.push(0.0);
                } else {
                    let dm = (x - y).max(20.0);
                    let z = 0.08 * ((x - 100.0) / 145.0).exp() * (1.0 + 45.0 / dm);
                    row.push((z * 1000.0).round() / 1000.0);
                }
            }
            rows.push(row);
        }
        // Smooth analytic 2D exclusion contours + ±1σ ribbon in the lower-left mass plane
        let t_vals: Vec<f64> = (0..=40)
            .map(|k| k as f64 / 40.0 * std::f64::consts::FRAC_PI_2)
            .collect();
        let contour = |rx: f64, ry: f64| -> (Vec<f64>, Vec<f64>) {
            let mut xs = Vec::new();
            let mut ys = Vec::new();
            for &t in &t_vals {
                let cx = 100.0 + rx * t.cos();
                let cy = ry * t.sin();
                if cy <= cx - 82.0 {
                    xs.push((cx * 10.0).round() / 10.0);
                    ys.push((cy * 10.0).round() / 10.0);
                }
            }
            (xs, ys)
        };
        let (ex_lo_x, ex_lo_y) = contour(510.0, 310.0);
        let (ex_mid_x, ex_mid_y) = contour(565.0, 355.0);
        let (ex_hi_x, ex_hi_y) = contour(620.0, 400.0);
        let (obs_x, obs_y) = contour(545.0, 340.0);
        let spec = serde_json::json!({
            "experiment": "cms",
            "status": "Preliminary",
            "lumi_label": "138 fb^{-1} (13 TeV)",
            "extra_lines": ["pp #rightarrow X_{1} X_{2} (simplified plane)"],
            "x_title": "m_{1} [GeV]",
            "y_title": "m_{2} [GeV]",
            "z_title": "95% CL upper limit on #sigma [pb]",
            "x_range": [x0, x1],
            "y_range": [y0, y1],
            "values": rows,
            "palette": "ylgnbu_r",
            "n_levels": 20,
            "log_z": true,
            "z_range": [0.05, 50.0],
            "rasterize": "auto",
            "legend_pos": "auto",
            "legend_frame": false,
            "clip_markers": false,
            "bands": [{
                "label": "Expected #pm 1#sigma_{exp}",
                "x_lo": ex_lo_x, "y_lo": ex_lo_y,
                "x_hi": ex_hi_x, "y_hi": ex_hi_y,
                "color": "#C0392B",
                "alpha": 0.22,
                "edge_color": "#C0392B",
                "edge_style": "dotted",
                "edge_width": 1.6,
                "center_x": ex_mid_x, "center_y": ex_mid_y,
                "center_color": "#C0392B",
                "center_style": "dashed",
                "center_width": 2.4
            }],
            "overlays": [
                {
                    "label": "Observed",
                    "x": obs_x, "y": obs_y,
                    "color": "black",
                    "style": "solid",
                    "line_width": 2.6
                },
                {
                    "label": "Benchmark grid",
                    "x": [100.0, 200.0, 350.0, 500.0, 650.0, 800.0, 900.0],
                    "y": [0.0, 0.0, 120.0, 220.0, 320.0, 420.0, 0.0],
                    "color": "#111111",
                    "style": "none",
                    "marker": "diamond",
                    "marker_size": 1.15,
                    "marker_edge_color": "white"
                },
                {
                    "x": [100.0, 730.0],
                    "y": [20.0, 650.0],
                    "color": "#666666",
                    "style": "dashed",
                    "line_width": 1.3
                }
            ],
            "annotations": [
                {
                    "text": "m_{1} #minus m_{2} < 80 GeV (forbidden)",
                    "x": 385.0, "y": 355.0,
                    "slope": 1.0,
                    "color": "#555555",
                    "size": 0.032
                },
                {
                    "text": "95% CL excluded",
                    "x": 285.0, "y": 52.0,
                    "color": "white",
                    "size": 0.030
                }
            ]
        });
        fs::write(
            inputs.join("hist2d_bands.json"),
            serde_json::to_string_pretty(&spec).expect("serialize hist2d_bands.json"),
        )
        .expect("write hist2d_bands.json");
        run_cli(
            &bin,
            &[
                "hist2d",
                &inp("hist2d_bands.json"),
                "--dpi",
                "180",
                "--out",
                &fig("hist2d_bands.png"),
            ],
        );
    }

    // 26. Yields report: static 3D figure of one run
    run_cli(
        &bin,
        &[
            "yields-report",
            &inp("yields_report/current"),
            "--out",
            &fig("yields_report.png"),
        ],
    );

    // Cross-experiment theme showcase: the exact same brazil.json rendered in CMS, ATLAS, LHCb, and ALICE themes
    for (exp, status) in [
        ("cms", "Preliminary"),
        ("atlas", "Internal"),
        ("lhcb", "Preliminary"),
        ("alice", "Performance"),
    ] {
        run_cli(
            &bin,
            &[
                "brazil",
                &inp("brazil.json"),
                "--experiment",
                exp,
                "--status",
                status,
                "--dpi",
                "160",
                "--out",
                &fig(&format!("theme_{exp}.png")),
            ],
        );
    }

    println!("Rendered all gallery figures into {}", figures.display());
}
