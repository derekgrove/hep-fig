//! Combine's `fitDiagnostics.root`, read without ROOT, by hep-root.
//!
//! `shapes_prefit`, `shapes_fit_b` and `shapes_fit_s` hold one directory per channel with a one-bin `TH1F` per
//! process (and Combine's `total*` histograms) and the observed count as a `TGraphAsymmErrors` named `data`.
//! Checked on the reference run: all 456 data graphs, sum 67500, equal to uproot.

use std::collections::HashMap;
use std::path::Path;

use hep_root::{Graph, LocalFile, RootFile};

use crate::shapes::{Channel, Data, Fit, Shapes, Yield};

/// The first point of a `TGraphAsymmErrors`: (y, error low, error high).
fn graph_point(g: &Graph) -> Option<(f64, f64, f64)> {
    match (g.y.first(), g.ey_low.first(), g.ey_high.first()) {
        (Some(&y), Some(&l), Some(&h)) => Some((y, l, h)),
        (Some(&y), _, _) => Some((y, 0.0, 0.0)),
        _ => None,
    }
}

fn err(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

/// Read the requested fits' shapes.
pub fn load(path: &Path, fits: &[&str]) -> Result<Shapes, String> {
    let file = RootFile::open(LocalFile::open(path).map_err(|e| err(path, e))?).map_err(|e| err(path, e))?;
    let available: Vec<String> = file
        .keys()
        .iter()
        .filter(|k| k.class_name.starts_with("TDirectory") && k.name.starts_with("shapes_"))
        .map(|k| k.name.trim_start_matches("shapes_").to_string())
        .collect();
    let mut shapes = Shapes { source: path.display().to_string(), ..Shapes::default() };
    for &fit in fits {
        let dir = format!("shapes_{fit}");
        if !available.iter().any(|a| a == fit) {
            return Err(format!(
                "{}: no {dir} in this file (it has: {}){}",
                path.display(),
                available.iter().map(|a| a.as_str()).collect::<Vec<_>>().join(", "),
                if fit == "fit_s" { "; Combine skips it with --skipSBFit" } else { "" }
            ));
        }
        let keys = file.directory_keys_at(&dir).map_err(|e| err(path, e))?;
        let channel_keys: Vec<_> = hep_root::file::latest_cycles(&keys)
            .into_iter()
            .filter(|k| k.class_name.starts_with("TDirectory"))
            .cloned()
            .collect();
        let mut out = Fit { channels: HashMap::new() };
        let mut names = Vec::new();
        for ck in &channel_keys {
            let mut ch = Channel::default();
            let inner = file.directory_keys(ck).map_err(|e| err(path, format!("{dir}/{}: {e}", ck.name)))?;
            for k in hep_root::file::latest_cycles(&inner) {
                if hep_root::histogram::is_histogram1d(&k.class_name) {
                    let h = file.histogram(k).map_err(|e| err(path, format!("{dir}/{}/{}: {e}", ck.name, k.name)))?;
                    let (v, e) = (h.values().first().copied().unwrap_or(0.0), h.errors().first().copied().unwrap_or(0.0));
                    ch.processes.push(Yield { name: k.name.clone(), value: v, error: e });
                } else if k.class_name == "TGraphAsymmErrors" {
                    let g = file.graph(k).map_err(|e| err(path, format!("{dir}/{}/{}: {e}", ck.name, k.name)))?;
                    if let Some((y, lo, hi)) = graph_point(&g) {
                        ch.data = Some(Data { value: y, err_lo: lo, err_hi: hi });
                    }
                }
            }
            names.push(ck.name.clone());
            out.channels.insert(ck.name.clone(), ch);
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

    #[test]
    fn the_first_point_of_a_data_graph() {
        assert_eq!(graph_point(&graph(&[7.0, 1.0], &[2.5, 0.5], &[3.5, 1.5])), Some((7.0, 2.5, 3.5)));
        // a graph without errors (a plain TGraph's vectors are empty)
        assert_eq!(graph_point(&graph(&[7.0], &[], &[])), Some((7.0, 0.0, 0.0)));
        assert_eq!(graph_point(&graph(&[], &[], &[])), None);
    }
}
