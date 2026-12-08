//! Combine's `fitDiagnostics.root`, read without ROOT, by hep-root.
//!
//! `shapes_prefit`, `shapes_fit_b` and `shapes_fit_s` hold one directory per channel with a `TH1F` per process
//! (and Combine's `total*` histograms) and the observed counts as a `TGraphAsymmErrors` named `data`, one point
//! per bin. Checked on the reference run: all 456 data graphs, sum 67500, equal to uproot.
//!
//! Combine writes both as densities, events per unit of the observable (`FitDiagnostics.cc` scales a histogram to
//! `norm / Integral("width")` and makes the graph with `asDensity`), so a bin's yield is its content times its
//! width: the content itself for the bins of width 1 that a template gets.
//!
//! A channel of one bin keeps its name. One of several bins is read as the channels `<channel>__b<k>`, k from 1:
//! the names combine-fit's `diagnostics.json` gives the bins of such a channel, so both inputs draw the same columns.
//!
//! Combine gives every channel of templates the bins of the widest (`ShapeTools.py`: one `CMS_th1x` of the
//! largest number of bins), so a narrower channel ends in bins that are not on the card: the data are 0 there and
//! the histograms hold nothing (with `autoMCStats`) or the 1e-9 of the rate that Combine's template pdf keeps in
//! an empty bin. The empty bins a channel ends in are left out (its first always stays), empty meaning no yield
//! and no uncertainty as large as [`ABSENT`], the 1e-7 below which the stack takes a process as absent, and no
//! data. A bin the card does have at the end of a channel that holds as little cannot be told from them and is
//! left out too.

use std::collections::HashMap;
use std::path::Path;

use hep_root::{Graph, Histogram1D, LocalFile, RootFile};

use crate::shapes::{Channel, Data, Fit, Shapes, Yield};
use crate::stack::ABSENT;

/// Point `k` of a `TGraphAsymmErrors`: (y, error low, error high).
fn graph_point(g: &Graph, k: usize) -> Option<(f64, f64, f64)> {
    match (g.y.get(k), g.ey_low.get(k), g.ey_high.get(k)) {
        (Some(&y), Some(&l), Some(&h)) => Some((y, l, h)),
        (Some(&y), _, _) => Some((y, 0.0, 0.0)),
        _ => None,
    }
}

/// The widths of a histogram's bins.
fn widths(h: &Histogram1D) -> Vec<f64> {
    if h.edges.len() == h.bins + 1 {
        h.edges.windows(2).map(|e| e[1] - e[0]).collect()
    } else {
        vec![(h.x_max - h.x_min) / h.bins as f64; h.bins]
    }
}

/// The bins of one channel directory, every one of them, in order: its yields and data bin by bin.
///
/// `hists` are the directory's histograms in file order, `data` its graph. The bins are those of the first
/// histogram (the graph's points when there is none, each taken as it is); a histogram or a graph that does not
/// have as many is an error, since no bin of it can be told from another's.
fn bins_of(hists: &[Histogram1D], data: Option<&Graph>) -> Result<Vec<Channel>, String> {
    let width = match hists.first() {
        Some(h) => widths(h),
        None => vec![1.0; data.map_or(0, |g| g.y.len())],
    };
    let n = width.len();
    if let (Some(h), 0) = (hists.first(), n) {
        return Err(format!("{} has no bins", h.name));
    }
    if let Some(w) = width.iter().find(|w| !(w.is_finite() && **w > 0.0)) {
        return Err(format!("{} has a bin of width {w}", hists[0].name));
    }
    if let Some(h) = hists.iter().find(|h| h.bins != n) {
        return Err(format!(
            "{} has {} bins and {} has {n}",
            h.name, h.bins, hists[0].name
        ));
    }
    if let Some(g) = data.filter(|g| !hists.is_empty() && g.y.len() != n) {
        return Err(format!(
            "{} has {} points and {} has {n} bins",
            g.name,
            g.y.len(),
            hists[0].name
        ));
    }
    let errors: Vec<Vec<f64>> = hists.iter().map(Histogram1D::errors).collect();
    // a directory with nothing in it is still a channel, as it always was
    let mut bins: Vec<Channel> = Vec::with_capacity(n.max(1));
    for k in 0..n.max(1) {
        let w = width.get(k).copied().unwrap_or(1.0);
        let mut ch = Channel::default();
        for (h, e) in hists.iter().zip(&errors) {
            ch.processes.push(Yield {
                name: h.name.clone(),
                value: h.values()[k] * w,
                error: e[k] * w,
            });
        }
        if let Some((y, lo, hi)) = data.and_then(|g| graph_point(g, k)) {
            ch.data = Some(Data {
                value: y * w,
                err_lo: lo * w,
                err_hi: hi * w,
            });
        }
        bins.push(ch);
    }
    Ok(bins)
}

/// How many of a channel directory's bins are the channel's: all up to the last that is not empty, at least one.
/// Empty is no yield and no error as large as [`ABSENT`] and no data: Combine's filling up to its widest channel.
fn filled(bins: &[Channel]) -> usize {
    // not `x < ABSENT`: a yield that is not a number is not nothing
    let nothing = |x: f64| x.abs() < ABSENT;
    let empty = |ch: &Channel| {
        ch.processes
            .iter()
            .all(|p| nothing(p.value) && nothing(p.error))
            && ch.data.is_none_or(|d| d.value == 0.0)
    };
    bins.iter().rposition(|ch| !empty(ch)).map_or(1, |k| k + 1)
}

/// The first `keep` bins of a channel directory as channels: itself for one bin, `<name>__b<k>` for several.
fn named(
    name: &str,
    bins: Vec<Channel>,
    keep: usize,
) -> impl Iterator<Item = (String, Channel)> + '_ {
    let one = keep == 1;
    bins.into_iter().take(keep).enumerate().map(move |(k, ch)| {
        (
            if one {
                name.to_string()
            } else {
                format!("{name}__b{}", k + 1)
            },
            ch,
        )
    })
}

/// One fit's channel directories in file order, each with its bins.
type Directories = Vec<(String, Vec<Channel>)>;

fn err(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

/// Read the requested fits' shapes.
pub fn load(path: &Path, fits: &[&str]) -> Result<Shapes, String> {
    let file = RootFile::open(LocalFile::open(path).map_err(|e| err(path, e))?)
        .map_err(|e| err(path, e))?;
    let available: Vec<String> = file
        .keys()
        .iter()
        .filter(|k| k.class_name.starts_with("TDirectory") && k.name.starts_with("shapes_"))
        .map(|k| k.name.trim_start_matches("shapes_").to_string())
        .collect();
    // every fit's channel directories, bin by bin, and the bins each channel has in any of the fits: a channel
    // is the same columns in every fit, whatever a fit leaves in its last bins
    let mut read: Vec<(&str, Directories)> = Vec::new();
    let mut keep: HashMap<String, usize> = HashMap::new();
    for &fit in fits {
        let dir = format!("shapes_{fit}");
        if !available.iter().any(|a| a == fit) {
            return Err(format!(
                "{}: no {dir} in this file (it has: {}){}",
                path.display(),
                available
                    .iter()
                    .map(|a| a.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                if fit == "fit_s" {
                    "; Combine skips it with --skipSBFit"
                } else {
                    ""
                }
            ));
        }
        let keys = file.directory_keys_at(&dir).map_err(|e| err(path, e))?;
        let channel_keys: Vec<_> = hep_root::file::latest_cycles(&keys)
            .into_iter()
            .filter(|k| k.class_name.starts_with("TDirectory"))
            .cloned()
            .collect();
        let mut directories = Vec::new();
        for ck in &channel_keys {
            let at = |name: &str| format!("{dir}/{}/{name}", ck.name);
            let inner = file
                .directory_keys(ck)
                .map_err(|e| err(path, format!("{dir}/{}: {e}", ck.name)))?;
            let (mut hists, mut data) = (Vec::new(), None);
            for k in hep_root::file::latest_cycles(&inner) {
                if hep_root::histogram::is_histogram1d(&k.class_name) {
                    let mut h = file
                        .histogram(k)
                        .map_err(|e| err(path, format!("{}: {e}", at(&k.name))))?;
                    // the key's name is the process, as it was read before
                    h.name = k.name.clone();
                    hists.push(h);
                } else if k.class_name == "TGraphAsymmErrors" {
                    let g = file
                        .graph(k)
                        .map_err(|e| err(path, format!("{}: {e}", at(&k.name))))?;
                    // a graph without points says nothing of the data, and takes nothing from one that does
                    if !g.y.is_empty() {
                        data = Some(g);
                    }
                }
            }
            let bins = bins_of(&hists, data.as_ref())
                .map_err(|e| err(path, format!("{dir}/{}: {e}", ck.name)))?;
            let kept = keep.entry(ck.name.clone()).or_insert(1);
            *kept = (*kept).max(filled(&bins));
            directories.push((ck.name.clone(), bins));
        }
        read.push((fit, directories));
    }
    // a card without shapes lines: Combine makes each fit's directory and puts nothing in it
    if !read.is_empty() && read.iter().all(|(_, directories)| directories.is_empty()) {
        let dirs: Vec<String> = fits.iter().map(|fit| format!("shapes_{fit}")).collect();
        return Err(err(
            path,
            format!(
                "no channel in {}: Combine leaves these empty for a card without shapes lines, and fills them once the card says `shapes * * FAKE`",
                dirs.join(", ")
            ),
        ));
    }
    let mut shapes = Shapes {
        source: path.display().to_string(),
        ..Shapes::default()
    };
    for (fit, directories) in read {
        let mut out = Fit {
            channels: HashMap::new(),
        };
        let mut names = Vec::new();
        for (directory, bins) in directories {
            for (name, ch) in named(&directory, bins, keep[&directory]) {
                if out.channels.insert(name.clone(), ch).is_some() {
                    return Err(err(
                        path,
                        format!("shapes_{fit}: two channels are named {name}"),
                    ));
                }
                names.push(name);
            }
        }
        if shapes.channels.is_empty() {
            shapes.channels = names;
        }
        shapes.fits.push((fit.to_string(), out));
    }
    Ok(shapes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(y: &[f64], low: &[f64], high: &[f64]) -> Graph {
        Graph {
            class_name: "TGraphAsymmErrors".into(),
            name: "data".into(),
            title: String::new(),
            x: vec![0.5; y.len()],
            y: y.to_vec(),
            ex_low: vec![0.5; low.len()],
            ex_high: vec![0.5; high.len()],
            ey_low: low.to_vec(),
            ey_high: high.to_vec(),
            minimum: -1111.0,
            maximum: -1111.0,
        }
    }

    /// A histogram of these bin contents with errors `errors`, over `edges` (fixed-width bins when `fixed`).
    fn hist(name: &str, edges: &[f64], fixed: bool, values: &[f64], errors: &[f64]) -> Histogram1D {
        let cells = |v: &[f64]| [&[0.0], v, &[0.0]].concat();
        Histogram1D {
            class_name: "TH1F".into(),
            name: name.into(),
            title: String::new(),
            bins: values.len(),
            x_min: edges[0],
            x_max: edges[edges.len() - 1],
            edges: if fixed { Vec::new() } else { edges.to_vec() },
            entries: 0.0,
            contents: cells(values),
            sumw2: cells(&errors.iter().map(|e| e * e).collect::<Vec<_>>()),
            x_axis: Default::default(),
            y_axis: Default::default(),
            z_axis: Default::default(),
            tsumw: 0.0,
            tsumw2: 0.0,
            tsumwx: 0.0,
            tsumwx2: 0.0,
            bin_error_option: hep_root::BinErrorOption::Normal,
        }
    }

    /// What one channel directory gives when it is read alone.
    fn channels_of(
        name: &str,
        hists: &[Histogram1D],
        data: Option<&Graph>,
    ) -> Result<Vec<(String, Channel)>, String> {
        let bins = bins_of(hists, data)?;
        let keep = filled(&bins);
        Ok(named(name, bins, keep).collect())
    }

    fn yields(ch: &Channel) -> Vec<(&str, f64, f64)> {
        ch.processes
            .iter()
            .map(|p| (p.name.as_str(), p.value, p.error))
            .collect()
    }

    #[test]
    fn a_point_of_a_data_graph() {
        let g = graph(&[7.0, 1.0], &[2.5, 0.5], &[3.5, 1.5]);
        assert_eq!(graph_point(&g, 0), Some((7.0, 2.5, 3.5)));
        assert_eq!(graph_point(&g, 1), Some((1.0, 0.5, 1.5)));
        assert_eq!(graph_point(&g, 2), None);
        // a graph without errors (a plain TGraph's vectors are empty)
        assert_eq!(
            graph_point(&graph(&[7.0], &[], &[]), 0),
            Some((7.0, 0.0, 0.0))
        );
        assert_eq!(graph_point(&graph(&[], &[], &[]), 0), None);
    }

    #[test]
    fn a_channel_of_one_bin_keeps_its_name_and_its_numbers() {
        let hists = [
            hist("ttbar", &[0.0, 1.0], true, &[12.5], &[1.5]),
            hist("total", &[0.0, 1.0], true, &[20.0], &[2.0]),
        ];
        let got = channels_of("ch1", &hists, Some(&graph(&[7.0], &[2.5], &[3.5]))).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "ch1");
        assert_eq!(
            yields(&got[0].1),
            [("ttbar", 12.5, 1.5), ("total", 20.0, 2.0)]
        );
        assert_eq!(
            got[0].1.data,
            Some(Data {
                value: 7.0,
                err_lo: 2.5,
                err_hi: 3.5
            })
        );
        // without a graph there is no data; without anything there is still the channel
        assert_eq!(channels_of("ch1", &hists, None).unwrap()[0].1.data, None);
        assert_eq!(
            channels_of("empty", &[], None).unwrap(),
            [("empty".to_string(), Channel::default())]
        );
    }

    #[test]
    fn a_channel_of_several_bins_is_read_bin_by_bin() {
        // Combine's unit-width bins of a template: the contents are the yields
        let hists = [
            hist(
                "bkg",
                &[0.0, 3.0],
                true,
                &[50.0, 40.0, 30.0],
                &[5.0, 4.0, 3.0],
            ),
            hist("sig", &[0.0, 3.0], true, &[3.0, 2.0, 0.0], &[0.0; 3]),
        ];
        let data = graph(&[54.0, 42.0, 33.0], &[7.0, 6.0, 5.0], &[8.0, 7.0, 6.0]);
        let got = channels_of("A", &hists, Some(&data)).unwrap();
        assert_eq!(
            got.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["A__b1", "A__b2", "A__b3"]
        );
        assert_eq!(yields(&got[0].1), [("bkg", 50.0, 5.0), ("sig", 3.0, 0.0)]);
        assert_eq!(yields(&got[2].1), [("bkg", 30.0, 3.0), ("sig", 0.0, 0.0)]);
        assert_eq!(
            got[1].1.data,
            Some(Data {
                value: 42.0,
                err_lo: 6.0,
                err_hi: 7.0
            })
        );
        // every bin is there: the yields add up to the histograms' integrals
        let sum = |p: usize| got.iter().map(|(_, c)| c.processes[p].value).sum::<f64>();
        assert_eq!((sum(0), sum(1)), (120.0, 5.0));
    }

    #[test]
    fn a_density_is_read_as_the_yield_of_its_bin() {
        // bins of width 2 and 0.5: 10 events per unit are 20 and 5 events
        for (edges, fixed, w) in [
            (&[100.0, 102.0, 104.0][..], true, [2.0, 2.0]),
            (&[0.0, 2.0, 2.5][..], false, [2.0, 0.5]),
        ] {
            let hists = [hist("bkg", edges, fixed, &[10.0, 8.0], &[1.0, 3.0])];
            let got = channels_of(
                "m",
                &hists,
                Some(&graph(&[11.0, 6.0], &[3.0, 2.0], &[4.0, 3.0])),
            )
            .unwrap();
            assert_eq!(yields(&got[0].1), [("bkg", 10.0 * w[0], 1.0 * w[0])]);
            assert_eq!(yields(&got[1].1), [("bkg", 8.0 * w[1], 3.0 * w[1])]);
            assert_eq!(
                got[0].1.data,
                Some(Data {
                    value: 11.0 * w[0],
                    err_lo: 3.0 * w[0],
                    err_hi: 4.0 * w[0]
                })
            );
            assert_eq!(
                got[1].1.data,
                Some(Data {
                    value: 6.0 * w[1],
                    err_lo: 2.0 * w[1],
                    err_hi: 3.0 * w[1]
                })
            );
        }
        // one bin of width 4 too
        let got =
            channels_of("c", &[hist("bkg", &[0.0, 4.0], true, &[2.5], &[0.5])], None).unwrap();
        assert_eq!(
            (got[0].0.as_str(), yields(&got[0].1)),
            ("c", vec![("bkg", 10.0, 2.0)])
        );
    }

    #[test]
    fn the_empty_bins_a_channel_ends_in_are_left_out() {
        // Combine's channel B of three bins beside a channel of five: two more bins of nothing, the data 0 +1.841
        let five = &[0.0, 5.0][..];
        let hists = [
            hist("sig", five, true, &[0.0; 5], &[0.0; 5]),
            hist(
                "bkg",
                five,
                true,
                &[18.0, 9.0, 2.0, 0.0, 0.0],
                &[1.5, 1.0, 0.5, 0.0, 0.0],
            ),
        ];
        let data = graph(
            &[19.0, 11.0, 4.0, 0.0, 0.0],
            &[4.0, 3.0, 2.0, 0.0, 0.0],
            &[5.0, 4.0, 3.0, 1.841, 1.841],
        );
        let got = channels_of("B", &hists, Some(&data)).unwrap();
        assert_eq!(
            got.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["B__b1", "B__b2", "B__b3"]
        );
        assert_eq!(yields(&got[2].1), [("sig", 0.0, 0.0), ("bkg", 2.0, 0.5)]);
        // one bin filled up to five is the channel of one bin it is on the card
        let one = [hist(
            "bkg",
            five,
            true,
            &[7.0, 0.0, 0.0, 0.0, 0.0],
            &[0.0; 5],
        )];
        let got = channels_of(
            "C",
            &one,
            Some(&graph(&[6.0, 0.0, 0.0, 0.0, 0.0], &[0.0; 5], &[1.841; 5])),
        )
        .unwrap();
        assert_eq!(
            (got.len(), got[0].0.as_str(), yields(&got[0].1)),
            (1, "C", vec![("bkg", 7.0, 0.0)])
        );
        // an empty bin between filled ones stays, and so does a last bin with only an uncertainty, or only data
        let names = |h: &[Histogram1D], g: Option<&Graph>| {
            channels_of("A", h, g)
                .unwrap()
                .into_iter()
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        let four = &[0.0, 4.0][..];
        assert_eq!(
            names(
                &[hist("bkg", four, true, &[5.0, 0.0, 3.0, 0.0], &[0.0; 4])],
                None
            ),
            ["A__b1", "A__b2", "A__b3"]
        );
        assert_eq!(
            names(
                &[hist(
                    "bkg",
                    four,
                    true,
                    &[5.0, 0.0, 0.0, 0.0],
                    &[0.0, 0.0, 0.0, 0.7]
                )],
                None
            )
            .len(),
            4
        );
        let observed = graph(&[5.0, 0.0, 0.0, 2.0], &[0.0; 4], &[0.0; 4]);
        assert_eq!(
            names(
                &[hist("bkg", four, true, &[5.0, 0.0, 0.0, 0.0], &[0.0; 4])],
                Some(&observed)
            )
            .len(),
            4
        );
        // nothing anywhere: the channel, once
        assert_eq!(
            names(&[hist("bkg", four, true, &[0.0; 4], &[0.0; 4])], None),
            ["A"]
        );
        // without autoMCStats Combine's filling is 1e-9 of the rate, with an error as small: still no bin
        let floor = [
            hist(
                "sig",
                five,
                true,
                &[0.5, 1.0, 1.5, 3e-9, 3e-9],
                &[0.01, 0.02, 0.04, 7e-11, 7e-11],
            ),
            hist(
                "bkg",
                five,
                true,
                &[18.0, 8.0, 1.5, 2.75e-8, 2.75e-8],
                &[2.7, 0.8, 0.4, 3.2e-9, 3.2e-9],
            ),
        ];
        assert_eq!(names(&floor, Some(&data)), ["A__b1", "A__b2", "A__b3"]);
        // what the stack would draw is a bin: a yield or an uncertainty of 1e-7, or anything that is not a number
        assert_eq!(
            names(
                &[hist("bkg", four, true, &[5.0, 0.0, 0.0, 1e-7], &[0.0; 4])],
                None
            )
            .len(),
            4
        );
        assert_eq!(
            names(
                &[hist(
                    "bkg",
                    four,
                    true,
                    &[5.0, 0.0, 0.0, 0.0],
                    &[0.0, 0.0, 0.0, 1e-7]
                )],
                None
            )
            .len(),
            4
        );
        assert_eq!(
            names(
                &[hist(
                    "bkg",
                    four,
                    true,
                    &[5.0, 0.0, 0.0, f64::NAN],
                    &[0.0; 4]
                )],
                None
            )
            .len(),
            4
        );
        assert_eq!(
            names(
                &[hist("bkg", four, true, &[5.0, 0.0, 0.0, -2.0], &[0.0; 4])],
                None
            )
            .len(),
            4
        );
    }

    #[test]
    fn data_alone_is_taken_point_by_point() {
        let got = channels_of(
            "A",
            &[],
            Some(&graph(&[5.0, 6.0], &[1.0, 2.0], &[3.0, 4.0])),
        )
        .unwrap();
        assert_eq!(
            got.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["A__b1", "A__b2"]
        );
        assert_eq!(
            got[1].1.data,
            Some(Data {
                value: 6.0,
                err_lo: 2.0,
                err_hi: 4.0
            })
        );
        assert!(got[1].1.processes.is_empty());
    }

    #[test]
    fn what_does_not_have_the_channels_bins_is_refused() {
        let three = hist("bkg", &[0.0, 3.0], true, &[1.0, 2.0, 3.0], &[0.0; 3]);
        let two = hist("sig", &[0.0, 2.0], true, &[1.0, 2.0], &[0.0; 2]);
        assert_eq!(
            channels_of("A", &[three.clone(), two], None).unwrap_err(),
            "sig has 2 bins and bkg has 3"
        );
        let data = graph(&[1.0, 2.0], &[0.0; 2], &[0.0; 2]);
        assert_eq!(
            channels_of("A", &[three], Some(&data)).unwrap_err(),
            "data has 2 points and bkg has 3 bins"
        );
        // an axis that gives its bins no width, or has no bins, says nothing of a yield
        let flat = hist("bkg", &[1.0, 1.0], true, &[4.0], &[0.0]);
        assert_eq!(
            channels_of("A", &[flat], None).unwrap_err(),
            "bkg has a bin of width 0"
        );
        let backwards = hist("bkg", &[0.0, 2.0, 1.0], false, &[4.0, 4.0], &[0.0; 2]);
        assert_eq!(
            channels_of("A", &[backwards], None).unwrap_err(),
            "bkg has a bin of width -1"
        );
        let mut none = hist("bkg", &[0.0, 1.0], true, &[], &[]);
        none.bins = 0;
        assert_eq!(
            channels_of("A", &[none], None).unwrap_err(),
            "bkg has no bins"
        );
    }
}
