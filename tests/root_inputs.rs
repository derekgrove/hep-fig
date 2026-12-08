//! The two ROOT inputs, read from files written here with hep-root's writer: a `fitDiagnostics`-shaped file
//! (`shapes_<fit>/<channel>/<process>` histograms and the `data` graph) and an `Analysis.root`-shaped one
//! (histograms at the top).

use std::path::PathBuf;

use hep_root::write::{Axis, Directory, Graph, Histogram, HistogramClass, Options};

fn written(name: &str, top: &Directory) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    top.write_file(&path, &Options::default()).unwrap();
    path
}

/// A one-bin `TH1F` of `value` with error `error`, as Combine writes a process's yield.
fn one_bin(name: &str, value: f64, error: f64) -> Histogram {
    Histogram::new(
        HistogramClass::TH1F,
        name,
        name,
        Axis::Fixed {
            bins: 1,
            min: 0.0,
            max: 1.0,
        },
    )
    .with_values(&[value])
    .with_variances(&[error * error])
}

#[test]
fn shapes_of_a_fit_diagnostics_file() {
    let mut top = Directory::new();
    for (fit, scale) in [("shapes_prefit", 1.0), ("shapes_fit_b", 2.0)] {
        let shapes = top.add_directory(fit, Directory::new()).unwrap();
        for channel in ["ch2_high", "ch1_low"] {
            let d = shapes.add_directory(channel, Directory::new()).unwrap();
            d.add_histogram(one_bin("ttbar", 12.5 * scale, 1.5))
                .unwrap();
            d.add_histogram(one_bin("total_background", 20.0 * scale, 2.0))
                .unwrap();
        }
    }
    // not a fit: skipped, as Combine's other top-level objects are
    top.add_histogram(one_bin("nuisances", 1.0, 0.0)).unwrap();
    let path = written("fitdiag.root", &top);

    let shapes = hep_fig::shapes::load(&path, &["prefit", "fit_b"]).unwrap();
    assert_eq!(shapes.channels, ["ch2_high", "ch1_low"]);
    assert_eq!(
        shapes
            .fits
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["prefit", "fit_b"]
    );
    for (fit, scale) in [("prefit", 1.0), ("fit_b", 2.0)] {
        let channel = &shapes.fit(fit).unwrap().channels["ch1_low"];
        let got: Vec<_> = channel
            .processes
            .iter()
            .map(|p| (p.name.as_str(), p.value, p.error))
            .collect();
        assert_eq!(
            got,
            [
                ("ttbar", 12.5 * scale, 1.5),
                ("total_background", 20.0 * scale, 2.0)
            ]
        );
        assert_eq!(channel.data, None);
    }
    let missing = hep_fig::shapes::load(&path, &["fit_s"]).unwrap_err();
    assert!(missing.ends_with("no shapes_fit_s in this file (it has: prefit, fit_b); Combine skips it with --skipSBFit"), "{missing}");
}

/// A `TH1F` of these contents and errors over `axis`, as Combine writes a process over a channel's bins.
fn binned(name: &str, axis: Axis, values: &[f64], errors: &[f64]) -> Histogram {
    let variances: Vec<f64> = errors.iter().map(|e| e * e).collect();
    Histogram::new(HistogramClass::TH1F, name, name, axis)
        .with_values(values)
        .with_variances(&variances)
}

/// The `data` graph Combine writes for a channel: one point a bin, at its centre.
fn data(centres: &[f64], half_widths: &[f64], y: &[f64], low: &[f64], high: &[f64]) -> Graph {
    Graph::with_asymmetric_errors(
        "data",
        "data",
        centres.to_vec(),
        y.to_vec(),
        half_widths.to_vec(),
        half_widths.to_vec(),
        low.to_vec(),
        high.to_vec(),
    )
}

#[test]
fn every_bin_of_a_channel_of_a_fit_diagnostics_file() {
    let mut top = Directory::new();
    let shapes = top.add_directory("shapes_fit_b", Directory::new()).unwrap();
    // a template, as Combine writes it: bins of width 1, so the contents are the yields
    let a = shapes.add_directory("A", Directory::new()).unwrap();
    a.add_graph(data(
        &[0.5, 1.5, 2.5],
        &[0.5; 3],
        &[54.0, 42.0, 33.0],
        &[7.0, 6.0, 5.0],
        &[8.0, 7.0, 6.0],
    ))
    .unwrap();
    let unit = Axis::Fixed {
        bins: 3,
        min: 0.0,
        max: 3.0,
    };
    a.add_histogram(binned(
        "bkg",
        unit.clone(),
        &[50.0, 40.0, 30.0],
        &[5.0, 4.0, 3.0],
    ))
    .unwrap();
    a.add_histogram(binned("sig", unit.clone(), &[3.0, 2.0, 0.0], &[0.0; 3]))
        .unwrap();
    a.add_histogram(binned("total", unit, &[53.0, 42.0, 30.0], &[5.0, 4.0, 3.0]))
        .unwrap();
    // an observable with its own bins, of width 2 and 0.5: Combine writes events per unit of it
    let m = shapes.add_directory("mass", Directory::new()).unwrap();
    m.add_graph(data(
        &[101.0, 102.25],
        &[1.0, 0.25],
        &[11.0, 6.0],
        &[3.0, 2.0],
        &[4.0, 3.0],
    ))
    .unwrap();
    m.add_histogram(binned(
        "bkg",
        Axis::Variable(vec![100.0, 102.0, 102.5]),
        &[10.0, 8.0],
        &[1.0, 3.0],
    ))
    .unwrap();
    // one bin: the channel as it always was
    let c = shapes.add_directory("C", Directory::new()).unwrap();
    c.add_graph(data(&[0.5], &[0.5], &[7.0], &[2.5], &[3.5]))
        .unwrap();
    c.add_histogram(one_bin("bkg", 12.5, 1.5)).unwrap();
    // two bins that Combine fills up to the three of the widest template: the third is not on the card
    let d = shapes.add_directory("D", Directory::new()).unwrap();
    d.add_graph(data(
        &[0.5, 1.5, 2.5],
        &[0.5; 3],
        &[9.0, 4.0, 0.0],
        &[3.0, 2.0, 0.0],
        &[4.0, 3.0, 1.841],
    ))
    .unwrap();
    d.add_histogram(binned(
        "bkg",
        Axis::Fixed {
            bins: 3,
            min: 0.0,
            max: 3.0,
        },
        &[8.0, 5.0, 0.0],
        &[1.0, 0.5, 0.0],
    ))
    .unwrap();
    let path = written("fitdiag_bins.root", &top);

    let shapes = hep_fig::shapes::load(&path, &["fit_b"]).unwrap();
    assert_eq!(
        shapes.channels,
        ["A__b1", "A__b2", "A__b3", "mass__b1", "mass__b2", "C", "D__b1", "D__b2"]
    );
    let fit = shapes.fit("fit_b").unwrap();
    let of = |channel: &str| {
        let ch = &fit.channels[channel];
        let yields: Vec<_> = ch
            .processes
            .iter()
            .map(|p| (p.name.as_str(), p.value, p.error))
            .collect();
        let d = ch.data.unwrap();
        (yields, (d.value, d.err_lo, d.err_hi))
    };
    assert_eq!(
        of("A__b1"),
        (
            vec![("bkg", 50.0, 5.0), ("sig", 3.0, 0.0), ("total", 53.0, 5.0)],
            (54.0, 7.0, 8.0)
        )
    );
    assert_eq!(
        of("A__b3"),
        (
            vec![("bkg", 30.0, 3.0), ("sig", 0.0, 0.0), ("total", 30.0, 3.0)],
            (33.0, 5.0, 6.0)
        )
    );
    assert_eq!(of("mass__b1"), (vec![("bkg", 20.0, 2.0)], (22.0, 6.0, 8.0)));
    assert_eq!(of("mass__b2"), (vec![("bkg", 4.0, 1.5)], (3.0, 1.0, 1.5)));
    assert_eq!(of("C"), (vec![("bkg", 12.5, 1.5)], (7.0, 2.5, 3.5)));
    assert_eq!(of("D__b2"), (vec![("bkg", 5.0, 0.5)], (4.0, 2.0, 3.0)));

    // what a stack of them draws: every bin a column, nothing of the channel left out
    let stack = hep_fig::stack::build(fit, &shapes.channels, &[]);
    assert_eq!(stack.channels, shapes.channels);
    let bkg_series = |name: &str| {
        stack
            .backgrounds
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .values
            .clone()
    };
    let sig_series = |name: &str| {
        stack
            .signals
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .values
            .clone()
    };
    assert_eq!(
        bkg_series("bkg"),
        [50.0, 40.0, 30.0, 20.0, 4.0, 12.5, 8.0, 5.0]
    );
    assert_eq!(sig_series("sig"), [3.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(
        stack.data.unwrap().values,
        [54.0, 42.0, 33.0, 22.0, 3.0, 7.0, 9.0, 4.0]
    );
}

#[test]
fn a_channel_is_the_same_columns_in_every_fit() {
    // the third bin holds nothing before the fit and a yield after it: it is a bin of the channel in both.
    // The fourth and fifth hold nothing in either: Combine's filling up to the widest channel
    let axis = Axis::Fixed {
        bins: 5,
        min: 0.0,
        max: 5.0,
    };
    let mut top = Directory::new();
    for (fit, third) in [("shapes_prefit", 3e-8), ("shapes_fit_b", 0.25)] {
        let a = top
            .add_directory(fit, Directory::new())
            .unwrap()
            .add_directory("A", Directory::new())
            .unwrap();
        a.add_graph(data(
            &[0.5, 1.5, 2.5, 3.5, 4.5],
            &[0.5; 5],
            &[9.0, 4.0, 0.0, 0.0, 0.0],
            &[3.0, 2.0, 0.0, 0.0, 0.0],
            &[4.0, 3.0, 1.841, 1.841, 1.841],
        ))
        .unwrap();
        a.add_histogram(binned(
            "bkg",
            axis.clone(),
            &[8.0, 5.0, third, 3e-8, 3e-8],
            &[1.0, 0.5, 0.0, 0.0, 0.0],
        ))
        .unwrap();
    }
    let path = written("fitdiag_fits.root", &top);
    let columns = ["A__b1", "A__b2", "A__b3"];
    for fits in [&["prefit", "fit_b"][..], &["fit_b", "prefit"][..]] {
        let shapes = hep_fig::shapes::load(&path, fits).unwrap();
        assert_eq!(shapes.channels, columns);
        for (name, fit) in &shapes.fits {
            let mut names: Vec<_> = fit.channels.keys().cloned().collect();
            names.sort();
            assert_eq!(names, columns, "{name}");
        }
        let third = |fit: &str| shapes.fit(fit).unwrap().channels["A__b3"].processes[0].value;
        assert_eq!((third("prefit"), third("fit_b")), (3e-8f32 as f64, 0.25));
    }
    // alone, the fit before knows of two bins
    assert_eq!(
        hep_fig::shapes::load(&path, &["prefit"]).unwrap().channels,
        ["A__b1", "A__b2"]
    );
}

#[test]
fn bins_that_cannot_be_told_apart_are_refused() {
    let unit = |bins: usize| Axis::Fixed {
        bins,
        min: 0.0,
        max: bins as f64,
    };
    // two histograms of one channel with different bins
    let mut top = Directory::new();
    let a = top
        .add_directory("shapes_prefit", Directory::new())
        .unwrap()
        .add_directory("A", Directory::new())
        .unwrap();
    a.add_histogram(binned("bkg", unit(3), &[1.0, 2.0, 3.0], &[0.0; 3]))
        .unwrap();
    a.add_histogram(binned("sig", unit(2), &[1.0, 2.0], &[0.0; 2]))
        .unwrap();
    let error =
        hep_fig::shapes::load(&written("fitdiag_mixed.root", &top), &["prefit"]).unwrap_err();
    assert!(
        error.ends_with("fitdiag_mixed.root: shapes_prefit/A: sig has 2 bins and bkg has 3"),
        "{error}"
    );

    // a channel named as a bin of another
    let mut top = Directory::new();
    let shapes = top
        .add_directory("shapes_prefit", Directory::new())
        .unwrap();
    shapes
        .add_directory("A", Directory::new())
        .unwrap()
        .add_histogram(binned("bkg", unit(2), &[1.0, 2.0], &[0.0; 2]))
        .unwrap();
    shapes
        .add_directory("A__b2", Directory::new())
        .unwrap()
        .add_histogram(one_bin("bkg", 1.0, 0.0))
        .unwrap();
    let error =
        hep_fig::shapes::load(&written("fitdiag_twice.root", &top), &["prefit"]).unwrap_err();
    assert!(
        error.ends_with("fitdiag_twice.root: shapes_prefit: two channels are named A__b2"),
        "{error}"
    );
}

/// A card without shapes lines: Combine makes each fit's directory and leaves it empty. Said, with what fills them.
#[test]
fn a_file_without_channels_is_refused_with_the_reason() {
    let mut top = Directory::new();
    top.add_directory("shapes_prefit", Directory::new())
        .unwrap();
    top.add_directory("shapes_fit_b", Directory::new()).unwrap();
    let error = hep_fig::shapes::load(&written("fitdiag_empty.root", &top), &["prefit", "fit_b"])
        .unwrap_err();
    assert!(
        error.contains("fitdiag_empty.root: no channel in shapes_prefit, shapes_fit_b"),
        "{error}"
    );
    assert!(error.contains("shapes * * FAKE"), "{error}");
}

#[test]
fn histograms_of_an_analysis_file() {
    let mut top = Directory::new();
    // bins at 0.5 and 1.5 with 1 and 3 entries, and the sums ROOT would have kept from the fills
    let mut z = Histogram::new(
        HistogramClass::TH1F,
        "histz",
        "z-scores",
        Axis::Fixed {
            bins: 2,
            min: 0.0,
            max: 2.0,
        },
    )
    .with_values(&[1.0, 3.0]);
    z.entries = Some(4.0);
    z.stats = Some(vec![4.0, 4.0, 5.5, 8.5]);
    z.x_title = "z".into();
    top.add_histogram(z).unwrap();
    let wide = Histogram::new(
        HistogramClass::TH1D,
        "wide",
        "variable bins",
        Axis::Variable(vec![0.0, 1.0, 4.0]),
    )
    .with_values(&[2.0, 6.0])
    .with_variances(&[0.5, 1.5]);
    top.add_histogram(wide).unwrap();
    // histograms below the top are not z-score histograms
    top.add_directory("other", Directory::new())
        .unwrap()
        .add_histogram(one_bin("below", 1.0, 1.0))
        .unwrap();
    let path = written("Analysis.root", &top);

    let hists = hep_fig::zscore::load(&path).unwrap();
    assert_eq!(
        hists.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
        ["histz", "wide"]
    );
    let z = &hists[0];
    assert_eq!(
        (
            z.title.as_str(),
            z.bins(),
            z.xaxis.min,
            z.xaxis.max,
            z.entries
        ),
        ("z-scores", 2, 0.0, 2.0, 4.0)
    );
    assert_eq!(
        (z.contents.as_slice(), z.sumw2.len(), z.error(2)),
        (&[0.0, 1.0, 3.0, 0.0][..], 0, 3f64.sqrt())
    );
    // TH1::GetMean and GetStdDev from the stored sums: 5.5 / 4 and sqrt(8.5 / 4 - 1.375^2)
    assert_eq!(
        (z.mean(), z.std_dev()),
        (1.375, (8.5f64 / 4.0 - 1.375 * 1.375).sqrt())
    );
    assert_eq!(
        (z.integral(), z.maximum(), z.effective_entries()),
        (4.0, 3.0, 4.0)
    );
    // the axis attributes the figure inherits are ROOT's defaults, as the writer writes them
    assert_eq!(
        (
            z.xaxis.ndivisions,
            z.xaxis.label_font,
            z.xaxis.title_font,
            z.yaxis.title_offset
        ),
        (510, 42, 42, 0.0)
    );
    assert_eq!(
        (z.xaxis.label_size, z.xaxis.tick_length),
        (0.035f32 as f64, 0.03f32 as f64)
    );
    let wide = &hists[1];
    assert_eq!(
        (
            wide.edges.as_slice(),
            wide.width(2),
            wide.center(2),
            wide.low_edge(2)
        ),
        (&[0.0, 1.0, 4.0][..], 3.0, 2.5, 1.0)
    );
    assert_eq!(
        (wide.sumw2.as_slice(), wide.error(1)),
        (&[0.0, 0.5, 1.5, 0.0][..], 0.5f64.sqrt())
    );

    let none = written("empty.root", &Directory::new());
    assert!(hep_fig::zscore::load(&none)
        .unwrap_err()
        .ends_with("no TH1F/TH1D/TH1I histograms at the top of the file"));
}
