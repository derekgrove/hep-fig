//! End-to-end integration tests for the UHI 1.2.1 histogram input adapter (`feature = "uhi"`):
//! UHI JSON (`Single` and `Named`, dense and sparse), UHI ZIP (stored & Deflate, dense & sparse,
//! selective key lookup), Format 1.0 UHI-in-RNTuple, and direct mapping into `hep-fig`'s `shapes`
//! and `scene` rendering pipelines.

use std::collections::BTreeMap;
use std::path::PathBuf;

use hep_hist::json::WriteOptions as JsonWriteOptions;
use hep_hist::root::{write_rntuples_file, RntupleOptions};
use hep_hist::zip::{self, Compression, WriteOptions as ZipWriteOptions};
use hep_hist::{Axis, Histogram, Storage};

use hep_fig::input::uhi::{
    self, data_mc_figure_spec, overlay_figure_spec, stack_layer, UhiHist, UhiHist1D, UhiHist2D,
};
use hep_fig::scene::{draw, LayerKind};
use hep_fig::shapes::{self, garwood};

fn tmp_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn weighted_1d(name: &str, label: &str, edges: &[f64], vals: &[f64], vars: &[f64]) -> Histogram {
    let mut v = vec![0.0];
    v.extend_from_slice(vals);
    v.push(0.0);
    let mut e = vec![0.0];
    e.extend_from_slice(vars);
    e.push(0.0);
    Histogram::new(
        vec![Axis::variable(edges.to_vec())
            .with_metadata("name", "pt")
            .with_metadata("label", "p_{T} [GeV]")],
        Storage::Weighted {
            values: v,
            variances: e,
        },
    )
    .unwrap()
    .with_metadata("name", name)
    .with_metadata("label", label)
}

fn cat_1d_weighted(
    name: &str,
    label: &str,
    cats: &[&str],
    vals: &[f64],
    vars: &[f64],
) -> Histogram {
    let mut v = vals.to_vec();
    v.push(0.0); // category flow bin
    let mut e = vars.to_vec();
    e.push(0.0);
    Histogram::new(
        vec![Axis::category_str(cats.iter().copied())
            .with_metadata("name", "region")
            .with_metadata("label", "Signal Region")],
        Storage::Weighted {
            values: v,
            variances: e,
        },
    )
    .unwrap()
    .with_metadata("name", name)
    .with_metadata("label", label)
}

fn cat_1d_counts(name: &str, label: &str, cats: &[&str], counts: &[i64]) -> Histogram {
    let mut v = counts.to_vec();
    v.push(0); // category flow bin
    Histogram::new(
        vec![Axis::category_str(cats.iter().copied())
            .with_metadata("name", "region")
            .with_metadata("label", "Signal Region")],
        Storage::Int { values: v },
    )
    .unwrap()
    .with_metadata("name", name)
    .with_metadata("label", label)
}

fn weighted_2d_sample() -> Histogram {
    // nx = 3 (variable), ny = 2 (regular) without flow bins; row-major [ix * ny + iy]
    Histogram::new(
        vec![
            Axis::variable([0.0, 20.0, 60.0, 150.0])
                .without_flow()
                .with_metadata("name", "m1")
                .with_metadata("label", "m_{1} [GeV]"),
            Axis::regular(2, 0.0, 100.0)
                .without_flow()
                .with_metadata("name", "m2")
                .with_metadata("label", "m_{2} [GeV]"),
        ],
        Storage::Weighted {
            values: vec![12.0, 24.0, 5.0, 0.0, 31.0, 8.0],
            variances: vec![9.0, 16.0, 4.0, 0.0, 25.0, 4.0],
        },
    )
    .unwrap()
    .with_metadata("name", "mass_plane")
    .with_metadata("label", "Signal Yield Map")
}

#[test]
fn uhi_json_single_and_named_dense_and_sparse_render_via_scene() {
    let h_single = weighted_1d(
        "ttbar",
        "t#bar{t} + jets",
        &[0.0, 50.0, 120.0, 250.0],
        &[120.0, 48.0, 11.0],
        &[144.0, 36.0, 9.0],
    );

    // 1. Single-histogram UHI JSON (sparse)
    let single_path = tmp_path("uhi_single_sparse.json");
    let single_text =
        hep_hist::json::to_string_with(&h_single, &JsonWriteOptions::new().with_sparse(true))
            .unwrap();
    std::fs::write(&single_path, &single_text).unwrap();
    assert!(uhi::is_uhi_json(&single_text));

    let loaded_single = UhiHist1D::load(&single_path, None).unwrap();
    assert_eq!(loaded_single.name.as_deref(), Some("ttbar"));
    assert_eq!(loaded_single.label.as_deref(), Some("t#bar{t} + jets"));
    assert_eq!(loaded_single.x_title(), "p_{T} [GeV]");
    assert_eq!(loaded_single.edges(), Some(&[0.0, 50.0, 120.0, 250.0][..]));
    assert_eq!(loaded_single.values, vec![120.0, 48.0, 11.0]);
    assert_eq!(loaded_single.errors, Some(vec![12.0, 6.0, 3.0]));
    // Matching key succeeds; mismatched key is refused
    assert!(uhi::load_json_one(&single_path, Some("ttbar")).is_ok());
    assert!(uhi::load_json_one(&single_path, Some("other")).is_err());

    let fig1 = loaded_single.to_figure_spec();
    let canvas1 = draw(&fig1).expect("render 1D UHI JSON figure");
    assert!(canvas1.svg().contains("GeV"));
    assert!(canvas1.to_png(120.0).unwrap().starts_with(b"\x89PNG"));
    assert!(canvas1.to_pdf().unwrap().starts_with(b"%PDF-"));

    // 2. Named-dictionary UHI JSON holding both 1D and 2D histograms
    let h_wjets = weighted_1d(
        "wjets",
        "W + jets",
        &[0.0, 50.0, 120.0, 250.0],
        &[80.0, 30.0, 7.0],
        &[64.0, 16.0, 4.0],
    );
    let h_2d = weighted_2d_sample();
    let named_path = tmp_path("uhi_named.json");
    let named_text = hep_hist::json::to_string_named([
        ("ttbar", &h_single),
        ("wjets", &h_wjets),
        ("plane", &h_2d),
    ])
    .unwrap();
    std::fs::write(&named_path, &named_text).unwrap();

    let all = uhi::load_all(&named_path).unwrap();
    assert_eq!(
        all.keys().map(String::as_str).collect::<Vec<_>>(),
        ["plane", "ttbar", "wjets"]
    );
    // Ambiguous None key on multi-histogram JSON is refused with available key names
    let err = uhi::load_one(&named_path, None).unwrap_err();
    assert!(err.contains("plane") && err.contains("ttbar"), "{err}");

    let u1_a = UhiHist1D::load(&named_path, Some("ttbar")).unwrap();
    let u1_b = UhiHist1D::load(&named_path, Some("wjets")).unwrap();
    let overlay = overlay_figure_spec(&[&u1_a, &u1_b]).unwrap();
    let ov_canvas = draw(&overlay).expect("render 1D overlay");
    assert!(ov_canvas.to_png(120.0).unwrap().len() > 8_000);

    let u2 = match UhiHist::load(&named_path, Some("plane")).unwrap() {
        UhiHist::Hist2D(h) => h,
        UhiHist::Hist1D(_) => panic!("expected 2D histogram"),
    };
    assert_eq!(u2.values, vec![vec![12.0, 5.0, 31.0], vec![24.0, 0.0, 8.0]]);
    assert_eq!(u2.x_title(), "m_{1} [GeV]");
    assert_eq!(u2.y_title(), "m_{2} [GeV]");
    let canvas2 = draw(&u2.to_figure_spec()).expect("render 2D UHI JSON heatmap");
    assert!(canvas2.svg().contains("Signal Yield Map"));
    assert!(canvas2.to_png(120.0).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn uhi_zip_stored_and_deflated_dense_and_sparse_with_selective_key_lookup() {
    let cats = ["SR1a", "SR1b", "SR2a", "SR2b"];
    let ttbar = cat_1d_weighted(
        "ttbar",
        "t#bar{t}",
        &cats,
        &[95.0, 42.0, 18.0, 5.0],
        &[100.0, 25.0, 9.0, 4.0],
    );
    let wjets = cat_1d_weighted(
        "wjets",
        "W+jets",
        &cats,
        &[35.0, 15.0, 7.0, 0.0],
        &[16.0, 9.0, 4.0, 0.0],
    );
    let sig = cat_1d_weighted(
        "signal",
        "Signal",
        &cats,
        &[3.0, 8.0, 14.0, 9.0],
        &[1.0, 4.0, 9.0, 4.0],
    );
    let data = cat_1d_counts("data", "Data", &cats, &[134, 55, 29, 4]);
    let map2d = weighted_2d_sample();

    // Test both (Stored, dense) and (Deflated, sparse) ZIP encodings
    for (fname, opts) in [
        ("uhi_stored_dense.zip", ZipWriteOptions::new()),
        (
            "uhi_deflate_sparse.zip",
            ZipWriteOptions::new()
                .with_compression(Compression::Deflated)
                .with_sparse(true),
        ),
    ] {
        let path = tmp_path(fname);
        zip::write_file_with(
            &path,
            [
                ("ttbar", &ttbar),
                ("wjets", &wjets),
                ("signal", &sig),
                ("data", &data),
                ("map2d", &map2d),
            ],
            &opts,
        )
        .unwrap();

        assert_eq!(
            uhi::list_names(&path).unwrap(),
            ["ttbar", "wjets", "signal", "data", "map2d"]
        );

        // Selective single-key and multi-key lookup via ZipReader
        let sel = uhi::load_selected(&path, &["ttbar", "wjets", "data"]).unwrap();
        assert_eq!(sel.len(), 3);
        assert_eq!(sel["ttbar"], ttbar);
        assert_eq!(sel["wjets"], wjets);
        assert_eq!(sel["data"], data);

        // Missing key reports available names
        let missing = uhi::load_zip_one(&path, "nope").unwrap_err();
        assert!(
            missing.contains("nope") && missing.contains("ttbar"),
            "{missing}"
        );

        // Compose full Data/MC stacked Scene figure directly from selected UHI histograms
        let u_tt = UhiHist1D::from_histogram(&sel["ttbar"], Some("ttbar")).unwrap();
        let u_wj = UhiHist1D::from_histogram(&sel["wjets"], Some("wjets")).unwrap();
        let u_sig = UhiHist1D::load(&path, Some("signal")).unwrap();
        let u_data = UhiHist1D::from_histogram(&sel["data"], Some("data")).unwrap();

        // Check stack quadrature uncertainty: sqrt(100+16), sqrt(25+9), sqrt(9+4), sqrt(4+0)
        let stack = stack_layer(&[&u_wj, &u_tt], None).unwrap();
        let LayerKind::HistStack { uncertainty, .. } = stack.kind else {
            panic!("expected HistStack");
        };
        let unc = uncertainty.expect("quadrature uncertainty band");
        assert!((unc.errors_hi[0] - 116f64.sqrt()).abs() < 1e-12);
        assert!((unc.errors_hi[3] - 2.0).abs() < 1e-12);

        let fig = data_mc_figure_spec(&[&u_wj, &u_tt], Some(&u_data), &[&u_sig]).unwrap();
        assert_eq!(fig.panels[0].x_axis.categories, cats);
        let canvas = draw(&fig).expect("render categorical Data/MC figure from UHI ZIP");
        let svg = canvas.svg();
        assert!(svg.contains("SR1a") && svg.contains("SR2b"));
        assert!(canvas.to_png(120.0).unwrap().starts_with(b"\x89PNG"));

        // 2D entry from the same archive
        let u2 = UhiHist2D::load(&path, Some("map2d")).unwrap();
        assert_eq!(u2.values, vec![vec![12.0, 5.0, 31.0], vec![24.0, 0.0, 8.0]]);
    }
}

#[test]
fn uhi_zip_selective_lookup_skips_unrequested_corrupt_sibling() {
    let good = weighted_1d("good", "Good", &[0.0, 1.0, 2.0], &[4.0, 9.0], &[1.0, 4.0]);
    let sibling = weighted_1d(
        "broken",
        "MARKER_CORRUPT_TARGET",
        &[0.0, 1.0, 2.0],
        &[1.0, 2.0],
        &[1.0, 1.0],
    );
    let mut bytes = zip::write(
        std::io::Cursor::new(Vec::new()),
        [("good", &good), ("broken", &sibling)],
    )
    .unwrap()
    .into_inner();

    // Corrupt the stored payload bytes of the unrequested `"broken"` entry (breaks both JSON and CRC32)
    let needle = b"MARKER_CORRUPT_TARGET";
    let pos = bytes
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("stored JSON marker in zip payload");
    bytes[pos..pos + 6].copy_from_slice(b"{{{bad");

    let bad_path = tmp_path("uhi_selective_sibling.zip");
    std::fs::write(&bad_path, &bytes).unwrap();

    // Names inspection succeeds (both keys present in central directory)
    assert_eq!(uhi::zip_names(&bad_path).unwrap(), ["good", "broken"]);
    // Full read fails because of the corrupt sibling
    assert!(uhi::load_zip(&bad_path).is_err());
    // Selective lookup decodes ONLY "good" and succeeds!
    let only_good = uhi::load_zip_one(&bad_path, "good").unwrap();
    assert_eq!(only_good, good);
    let u1 = UhiHist1D::load(&bad_path, Some("good")).unwrap();
    assert_eq!(u1.values, vec![4.0, 9.0]);
}

#[test]
fn uhi_rntuple_dense_and_sparse_map_to_shapes_and_scene() {
    let h_pre_tt = weighted_1d(
        "ttbar",
        "t#bar{t}",
        &[0.0, 1.0, 2.0],
        &[50.0, 20.0],
        &[25.0, 4.0],
    );
    let h_pre_wj = weighted_1d(
        "wjets",
        "W+jets",
        &[0.0, 1.0, 2.0],
        &[15.0, 5.0],
        &[9.0, 1.0],
    );
    let h_fit_tt = weighted_1d(
        "ttbar",
        "t#bar{t}",
        &[0.0, 1.0, 2.0],
        &[54.0, 18.0],
        &[16.0, 4.0],
    );
    let h_fit_wj = weighted_1d(
        "wjets",
        "W+jets",
        &[0.0, 1.0, 2.0],
        &[14.0, 6.0],
        &[4.0, 1.0],
    );
    let h_data = Histogram::new(
        vec![Axis::regular(2, 0.0, 2.0)],
        Storage::Int {
            values: vec![0, 68, 25, 0],
        },
    )
    .unwrap()
    .with_metadata("name", "data");

    let rnt_path = tmp_path("uhi_shapes_rntuple.root");
    write_rntuples_file(
        &rnt_path,
        [
            ("shapes_prefit/SR1/ttbar", &h_pre_tt),
            ("shapes_prefit/SR1/wjets", &h_pre_wj),
            ("shapes_prefit/SR1/data", &h_data),
            ("shapes_fit_b/SR1/ttbar", &h_fit_tt),
            ("shapes_fit_b/SR1/wjets", &h_fit_wj),
            ("shapes_fit_b/SR1/data", &h_data),
        ],
        &RntupleOptions::new().with_sparse(true),
    )
    .unwrap();

    // Direct selective RNTuple read & full RNTuple discovery
    assert_eq!(
        uhi::load_rntuple_one(&rnt_path, "shapes_fit_b/SR1/ttbar").unwrap(),
        h_fit_tt
    );
    let all = uhi::load_rntuples(&rnt_path).unwrap();
    assert_eq!(all.len(), 6);

    // Load directly through `hep_fig::shapes::load` (dispatches to UHI-in-RNTuple seamlessly!)
    let shapes = shapes::load(&rnt_path, &["prefit", "fit_b"]).unwrap();
    assert_eq!(shapes.channels, ["SR1__b1", "SR1__b2"]);
    assert_eq!(
        shapes
            .fits
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>(),
        ["prefit", "fit_b"]
    );

    let fit_b = shapes.fit("fit_b").unwrap();
    let ch1 = &fit_b.channels["SR1__b1"];
    let yields: BTreeMap<&str, (f64, f64)> = ch1
        .processes
        .iter()
        .map(|p| (p.name.as_str(), (p.value, p.error)))
        .collect();
    assert_eq!(yields["ttbar"], (54.0, 4.0));
    assert_eq!(yields["wjets"], (14.0, 2.0));
    let d1 = ch1.data.expect("data counts");
    let (glo, ghi) = garwood(68.0);
    assert_eq!(d1.value, 68.0);
    assert!((d1.err_lo - glo).abs() < 1e-12 && (d1.err_hi - ghi).abs() < 1e-12);

    // Feed into `hep_fig::stack::build`
    let built = hep_fig::stack::build(fit_b, &shapes.channels, &[]);
    assert_eq!(built.channels, ["SR1__b1", "SR1__b2"]);
    assert_eq!(built.data.unwrap().values, [68.0, 25.0]);

    // Missing requested fit reports available fits clearly
    let err = shapes::load(&rnt_path, &["fit_s"]).unwrap_err();
    assert!(
        err.contains("fit_s") && err.contains("fit_b") && err.contains("prefit"),
        "{err}"
    );

    // Also verify a 2D UHI-in-RNTuple renders via Scene
    let h2 = weighted_2d_sample();
    let rnt2d_path = tmp_path("uhi_2d_rntuple.root");
    write_rntuples_file(&rnt2d_path, [("map2d", &h2)], &RntupleOptions::default()).unwrap();
    let u2 = UhiHist2D::load(&rnt2d_path, None).unwrap();
    assert_eq!(u2.values, vec![vec![12.0, 5.0, 31.0], vec![24.0, 0.0, 8.0]]);
    assert!(draw(&u2.to_figure_spec())
        .unwrap()
        .to_png(120.0)
        .unwrap()
        .starts_with(b"\x89PNG"));
}

#[test]
fn uhi_categorical_shapes_from_zip_and_json_via_shapes_load() {
    let cats = ["CR_tt", "SR_lo", "SR_hi"];
    let ttbar = cat_1d_weighted(
        "ttbar",
        "t#bar{t}",
        &cats,
        &[200.0, 30.0, 8.0],
        &[225.0, 25.0, 4.0],
    );
    let sig = cat_1d_weighted(
        "sig_250",
        "Signal 250",
        &cats,
        &[0.5, 6.0, 12.0],
        &[0.04, 1.0, 4.0],
    );
    let data = cat_1d_counts("data_obs", "Data", &cats, &[204, 34, 19]);

    let zip_path = tmp_path("uhi_cat_shapes.zip");
    zip::write_file(
        &zip_path,
        [("ttbar", &ttbar), ("sig_250", &sig), ("data_obs", &data)],
    )
    .unwrap();

    let json_path = tmp_path("uhi_cat_shapes.json");
    std::fs::write(
        &json_path,
        hep_hist::json::to_string_named([
            ("ttbar", &ttbar),
            ("sig_250", &sig),
            ("data_obs", &data),
        ])
        .unwrap(),
    )
    .unwrap();

    for path in [&zip_path, &json_path] {
        let s = shapes::load(path, &["prefit"]).unwrap();
        assert_eq!(s.channels, ["CR_tt", "SR_lo", "SR_hi"]);
        let pre = s.fit("prefit").unwrap();
        let sr_hi = &pre.channels["SR_hi"];
        assert_eq!(sr_hi.data.unwrap().value, 19.0);
        let stack = hep_fig::stack::build(pre, &s.channels, &[]);
        assert_eq!(stack.signals.len(), 1);
        assert_eq!(stack.signals[0].name, "sig_250");
        assert_eq!(stack.signals[0].values, [0.5, 6.0, 12.0]);
        assert_eq!(stack.backgrounds[0].values, [200.0, 30.0, 8.0]);
    }
}

#[test]
fn uhi_2d_categorical_and_boolean_axes_render_cleanly() {
    let h = Histogram::new(
        vec![
            Axis::category_str(["e", "mu", "tau"])
                .without_flow()
                .with_metadata("label", "Lepton Flavour"),
            Axis::boolean().with_metadata("label", "Pass Trigger"),
        ],
        Storage::Double {
            values: vec![10.0, 90.0, 5.0, 95.0, 40.0, 60.0],
        },
    )
    .unwrap()
    .with_metadata("label", "Trigger Efficiency Table");

    let u2 = UhiHist2D::from_histogram(&h, None).unwrap();
    assert_eq!(
        u2.x_categories(),
        Some(&["e".to_string(), "mu".to_string(), "tau".to_string()][..])
    );
    assert_eq!(
        u2.y_categories(),
        Some(&["false".to_string(), "true".to_string()][..])
    );
    assert_eq!(
        u2.values,
        vec![vec![10.0, 5.0, 40.0], vec![90.0, 95.0, 60.0]]
    );

    let mut fig = u2.to_figure_spec();
    if let LayerKind::Heatmap {
        ref mut annotate, ..
    } = fig.panels[0].layers[0].kind
    {
        *annotate = true;
    }
    let canvas = draw(&fig).expect("render 2D categorical UHI heatmap");
    let svg = canvas.svg();
    assert!(svg.contains("Lepton Flavour") && svg.contains("Pass Trigger"));
    assert!(canvas.to_png(120.0).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn uhi_json_detection_category_int_incompatibilities_and_cli_stack_end_to_end() {
    // combine-fit diagnostics.json is NOT detected as UHI JSON
    let combine_diag = r#"{"bins":["ch1"],"data":{"ch1":10},"prefit":{"bins":{"ch1":{"processes":{"ttbar":[9.0,1.0]}}}}}"#;
    assert!(!uhi::is_uhi_json(combine_diag));

    // UHI WeightedMean JSON containing Python `NaN` variance IS detected as UHI JSON
    let h_wm = Histogram::new(
        vec![Axis::category_int([10, 20])
            .without_flow()
            .with_metadata("label", "Jet Mult.")],
        Storage::WeightedMean {
            sum_of_weights: vec![5.0, 0.0],
            sum_of_weights_squared: vec![12.5, 0.0],
            values: vec![42.0, 0.0],
            variances: vec![9.0, f64::NAN],
        },
    )
    .unwrap()
    .with_metadata("name", "prof");
    let wm_text = hep_hist::json::to_string(&h_wm).unwrap();
    assert!(wm_text.contains("NaN"));
    assert!(uhi::is_uhi_json(&wm_text));
    let loaded_wm = uhi::load_json_str(&wm_text).unwrap();
    let u_wm = UhiHist1D::from_histogram(&loaded_wm["prof"], None).unwrap();
    assert_eq!(
        u_wm.categories(),
        Some(&["10".to_string(), "20".to_string()][..])
    );
    assert!((u_wm.errors.as_ref().unwrap()[0] - (9.0 * 12.5 / 25.0f64).sqrt()).abs() < 1e-12);
    assert_eq!(u_wm.errors.as_ref().unwrap()[1], 0.0);

    // Incompatible axes are refused in stack_layer and overlay_figure_spec
    let h_a = UhiHist1D::from_histogram(
        &weighted_1d("a", "A", &[0.0, 1.0, 2.0], &[1.0, 2.0], &[1.0, 1.0]),
        None,
    )
    .unwrap();
    let h_b = UhiHist1D::from_histogram(
        &weighted_1d("b", "B", &[0.0, 1.0, 3.0], &[1.0, 2.0], &[1.0, 1.0]),
        None,
    )
    .unwrap();
    assert!(stack_layer(&[&h_a, &h_b], None).is_err());
    assert!(overlay_figure_spec(&[&h_a, &h_b]).is_err());

    // Two-segment `<channel>/<process>` UHI shapes layout (single fit) + multi-fit refusal
    let h_ch1_tt = weighted_1d("ttbar", "t#bar{t}", &[0.0, 1.0], &[30.0], &[9.0]);
    let h_ch1_da = Histogram::new(
        vec![Axis::regular(1, 0.0, 1.0)],
        Storage::Int {
            values: vec![0, 32, 0],
        },
    )
    .unwrap();
    let h_ch2_tt = weighted_1d("ttbar", "t#bar{t}", &[0.0, 1.0], &[12.0], &[4.0]);
    let h_ch2_da = Histogram::new(
        vec![Axis::regular(1, 0.0, 1.0)],
        Storage::Int {
            values: vec![0, 11, 0],
        },
    )
    .unwrap();
    let two_seg = tmp_path("uhi_two_seg.zip");
    zip::write_file(
        &two_seg,
        [
            ("SR1/ttbar", &h_ch1_tt),
            ("SR1/data", &h_ch1_da),
            ("SR2/ttbar", &h_ch2_tt),
            ("SR2/data", &h_ch2_da),
        ],
    )
    .unwrap();
    assert!(shapes::load(&two_seg, &["prefit", "fit_b"]).is_err());
    let s2 = shapes::load(&two_seg, &["fit_b"]).unwrap();
    assert_eq!(s2.channels, ["SR1", "SR2"]);
    assert_eq!(
        s2.fit("fit_b").unwrap().channels["SR1"].data.unwrap().value,
        32.0
    );

    // End-to-end `hep-fig stack` CLI directly consuming a UHI `.zip` file!
    let labels_path = tmp_path("uhi_cli_labels.json");
    std::fs::write(
        &labels_path,
        r#"{"figures":[{"name":"sr","heading":"UHI ZIP Stack","channels":["SR1","SR2"],"ticks":["SR1","SR2"]}]}"#,
    )
    .unwrap();
    let out_pdf = tmp_path("uhi_cli_stack.pdf");
    let args: Vec<String> = [
        "stack",
        two_seg.to_str().unwrap(),
        "--labels",
        labels_path.to_str().unwrap(),
        "--fit",
        "fit_b",
        "--preset",
        "generic",
        "--out",
        out_pdf.to_str().unwrap(),
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let written = hep_fig::cli::run_collect(&args, true).expect("CLI stack on UHI zip");
    assert_eq!(written, vec![out_pdf.clone()]);
    assert!(std::fs::read(&out_pdf).unwrap().starts_with(b"%PDF-"));
}
