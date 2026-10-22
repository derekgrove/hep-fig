//! Combine's `fitDiagnostics.root`, read without ROOT (hep-root plus two small readers).
//!
//! `shapes_prefit`, `shapes_fit_b` and `shapes_fit_s` hold one directory per channel with a one-bin `TH1F` per
//! process (and Combine's `total*` histograms) and the observed count as a `TGraphAsymmErrors` named `data`.
//! hep-root reads the directories and histograms; the `TGraphAsymmErrors` reader below is the one tested on the
//! reference run (all 456 data graphs, sum 67500, equal to uproot), written on hep-root's public `Cursor`.

use std::collections::HashMap;
use std::path::Path;

use hep_root::cursor::Cursor;
use hep_root::{LocalFile, RootFile};

use crate::shapes::{Channel, Data, Fit, Shapes, Yield};

type R<T> = hep_root::Result<T>;
const BYTE_COUNT: u32 = 0x4000_0000;

/// `Double_t* [fNpoints]`: a flag byte, then n doubles.
fn doubles(c: &mut Cursor, n: usize) -> R<Vec<f64>> {
    if c.u8()? == 0 {
        return Ok(vec![]);
    }
    (0..n).map(|_| c.f64()).collect()
}

/// Skip an object pointer by its byte count (0 = null).
fn skip_pointer(c: &mut Cursor) -> R<()> {
    let w = c.u32()?;
    if w & BYTE_COUNT != 0 {
        c.skip((w & !BYTE_COUNT) as usize)?;
    }
    Ok(())
}

/// The first point of a `TGraphAsymmErrors`: (y, error low, error high).
fn graph_point(obj: &[u8], origin: u64) -> R<Option<(f64, f64, f64)>> {
    let mut c = Cursor::new(obj, origin);
    c.version()?;
    let graph = c.version()?;
    c.tnamed()?;
    c.skip_versioned("TAttLine")?;
    c.skip_versioned("TAttFill")?;
    c.skip_versioned("TAttMarker")?;
    let n = c.i32()?.max(0) as usize;
    let _x = doubles(&mut c, n)?;
    let y = doubles(&mut c, n)?;
    skip_pointer(&mut c)?;
    skip_pointer(&mut c)?;
    if let Some(end) = graph.end {
        c.seek(end)?;
    }
    let _exl = doubles(&mut c, n)?;
    let _exh = doubles(&mut c, n)?;
    let eyl = doubles(&mut c, n)?;
    let eyh = doubles(&mut c, n)?;
    Ok(match (y.first(), eyl.first(), eyh.first()) {
        (Some(&y), Some(&l), Some(&h)) => Some((y, l, h)),
        (Some(&y), _, _) => Some((y, 0.0, 0.0)),
        _ => None,
    })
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
                } else if k.class_name.starts_with("TGraphAsymmErrors") {
                    let (obj, origin) = file.read_object(k).map_err(|e| err(path, e))?;
                    if let Some((y, lo, hi)) = graph_point(&obj, origin)
                        .map_err(|e| err(path, format!("{dir}/{}/{}: {e}", ck.name, k.name)))?
                    {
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
