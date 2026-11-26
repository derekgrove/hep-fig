//! The two ROOT inputs, read from files written here with hep-root's writer: a `fitDiagnostics`-shaped file
//! (`shapes_<fit>/<channel>/<process>` histograms) and an `Analysis.root`-shaped one (histograms at the top).
//! The observed counts of a real fitDiagnostics file are `TGraphAsymmErrors`, which the writer does not write;
//! `input::fitdiag`'s unit test covers that part.

use std::path::PathBuf;

use hep_root::write::{Axis, Directory, Histogram, HistogramClass, Options};

fn written(name: &str, top: &Directory) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    top.write_file(&path, &Options::default()).unwrap();
    path
}

/// A one-bin `TH1F` of `value` with error `error`, as Combine writes a process's yield.
fn one_bin(name: &str, value: f64, error: f64) -> Histogram {
    Histogram::new(HistogramClass::TH1F, name, name, Axis::Fixed { bins: 1, min: 0.0, max: 1.0 }).with_values(&[value]).with_variances(&[error * error])
}

#[test]
fn shapes_of_a_fit_diagnostics_file() {
    let mut top = Directory::new();
    for (fit, scale) in [("shapes_prefit", 1.0), ("shapes_fit_b", 2.0)] {
        let shapes = top.add_directory(fit, Directory::new()).unwrap();
        for channel in ["ch2_high", "ch1_low"] {
            let d = shapes.add_directory(channel, Directory::new()).unwrap();
            d.add_histogram(one_bin("ttbar", 12.5 * scale, 1.5)).unwrap();
            d.add_histogram(one_bin("total_background", 20.0 * scale, 2.0)).unwrap();
        }
    }
    // not a fit: skipped, as Combine's other top-level objects are
    top.add_histogram(one_bin("nuisances", 1.0, 0.0)).unwrap();
    let path = written("fitdiag.root", &top);

    let shapes = hepfig::shapes::load(&path, &["prefit", "fit_b"]).unwrap();
    assert_eq!(shapes.channels, ["ch2_high", "ch1_low"]);
    assert_eq!(shapes.fits.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["prefit", "fit_b"]);
    for (fit, scale) in [("prefit", 1.0), ("fit_b", 2.0)] {
        let channel = &shapes.fit(fit).unwrap().channels["ch1_low"];
        let got: Vec<_> = channel.processes.iter().map(|p| (p.name.as_str(), p.value, p.error)).collect();
        assert_eq!(got, [("ttbar", 12.5 * scale, 1.5), ("total_background", 20.0 * scale, 2.0)]);
        assert_eq!(channel.data, None);
    }
    let missing = hepfig::shapes::load(&path, &["fit_s"]).unwrap_err();
    assert!(missing.ends_with("no shapes_fit_s in this file (it has: prefit, fit_b); Combine skips it with --skipSBFit"), "{missing}");
}

#[test]
fn histograms_of_an_analysis_file() {
    let mut top = Directory::new();
    // bins at 0.5 and 1.5 with 1 and 3 entries, and the sums ROOT would have kept from the fills
    let mut z = Histogram::new(HistogramClass::TH1F, "histz", "z-scores", Axis::Fixed { bins: 2, min: 0.0, max: 2.0 }).with_values(&[1.0, 3.0]);
    z.entries = Some(4.0);
    z.stats = Some(vec![4.0, 4.0, 5.5, 8.5]);
    z.x_title = "z".into();
    top.add_histogram(z).unwrap();
    let wide = Histogram::new(HistogramClass::TH1D, "wide", "variable bins", Axis::Variable(vec![0.0, 1.0, 4.0])).with_values(&[2.0, 6.0]).with_variances(&[0.5, 1.5]);
    top.add_histogram(wide).unwrap();
    // histograms below the top are not z-score histograms
    top.add_directory("other", Directory::new()).unwrap().add_histogram(one_bin("below", 1.0, 1.0)).unwrap();
    let path = written("Analysis.root", &top);

    let hists = hepfig::zscore::load(&path).unwrap();
    assert_eq!(hists.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["histz", "wide"]);
    let z = &hists[0];
    assert_eq!((z.title.as_str(), z.bins(), z.xaxis.min, z.xaxis.max, z.entries), ("z-scores", 2, 0.0, 2.0, 4.0));
    assert_eq!((z.contents.as_slice(), z.sumw2.len(), z.error(2)), (&[0.0, 1.0, 3.0, 0.0][..], 0, 3f64.sqrt()));
    // TH1::GetMean and GetStdDev from the stored sums: 5.5 / 4 and sqrt(8.5 / 4 - 1.375^2)
    assert_eq!((z.mean(), z.std_dev()), (1.375, (8.5f64 / 4.0 - 1.375 * 1.375).sqrt()));
    assert_eq!((z.integral(), z.maximum(), z.effective_entries()), (4.0, 3.0, 4.0));
    // the axis attributes the figure inherits are ROOT's defaults, as the writer writes them
    assert_eq!((z.xaxis.ndivisions, z.xaxis.label_font, z.xaxis.title_font, z.yaxis.title_offset), (510, 42, 42, 0.0));
    assert_eq!((z.xaxis.label_size, z.xaxis.tick_length), (0.035f32 as f64, 0.03f32 as f64));
    let wide = &hists[1];
    assert_eq!((wide.edges.as_slice(), wide.width(2), wide.center(2), wide.low_edge(2)), (&[0.0, 1.0, 4.0][..], 3.0, 2.5, 1.0));
    assert_eq!((wide.sumw2.as_slice(), wide.error(1)), (&[0.0, 0.5, 1.5, 0.0][..], 0.5f64.sqrt()));

    let none = written("empty.root", &Directory::new());
    assert!(hepfig::zscore::load(&none).unwrap_err().ends_with("no TH1F/TH1D/TH1I histograms at the top of the file"));
}
