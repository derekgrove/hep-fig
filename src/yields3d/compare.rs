//! Multi-ID comparison (`--compare SPEC.json`) and rendered-HTML stitching (`--stitch LABEL=PAGE.html`)
//! with canonical union & index alignment across variants.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use serde_json::Value;

use super::limits::{load_limits_file, parse_limits_value, LimitCurve, LimitsData};
use super::{
    bkg_process_rank, cmp_bins, cmp_signals, era_rank, fmt_compact_num, normalize_hex,
    tlatex_to_unicode, BinEntry, BinHistBkgRecord, BinHistSigPair, BinHistsData, BinMeta,
    EraBkgData, EraInfo, HistVariable, HistVline, LoadOptions, ProcessInfo, SignalInfo,
    SignalRecord, YieldTriple, Yields3dDataset, VARIANT_PALETTE,
};

/// One aligned comparison variant stored inside a multi-ID [`Yields3dDataset`].
#[derive(Debug, Clone, PartialEq)]
pub struct VariantData {
    pub id: String,
    pub label: String,
    pub title: String,
    pub color: String,
    /// Per-era sparse background triples aligned to the parent dataset's canonical `eras`, `bins`,
    /// `processes`, and `fakes`.
    pub bkg_eras: Vec<EraBkgData>,
    /// Per-(signal, era) sparse signal records aligned to canonical `signals`, `eras`, and `bins`.
    pub signal_records: Vec<Vec<SignalRecord>>,
    /// Optional 1D in-bin kinematic distributions aligned to canonical `bins`, `eras`, `processes`,
    /// `fakes`, and `signals`.
    pub bin_hists: Option<BinHistsData>,
}

/// Pure safe Rust RFC 4648 Base64 decoder (ignores ASCII whitespace).
pub(crate) fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut lut = [255u8; 128];
    for (i, &b) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        lut[b as usize] = i as u8;
    }

    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if !cleaned.len().is_multiple_of(4) {
        return Err(format!(
            "invalid base64 length {} (must be a multiple of 4)",
            cleaned.len()
        ));
    }

    let mut out = Vec::with_capacity(cleaned.len() / 4 * 3);
    for chunk in cleaned.chunks_exact(4) {
        let decode_byte = |b: u8| -> Result<u32, String> {
            if (b as usize) < 128 && lut[b as usize] != 255 {
                Ok(lut[b as usize] as u32)
            } else {
                Err(format!("invalid base64 character byte 0x{b:02x}"))
            }
        };
        let a = decode_byte(chunk[0])?;
        let b = decode_byte(chunk[1])?;
        let c = if chunk[2] == b'=' {
            0
        } else {
            decode_byte(chunk[2])?
        };
        let d = if chunk[3] == b'=' {
            0
        } else {
            decode_byte(chunk[3])?
        };
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((n >> 16) & 0xFF) as u8);
        if chunk[2] != b'=' {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if chunk[3] != b'=' {
            out.push((n & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn gunzip_b64(b64: &str) -> Result<Vec<u8>, String> {
    if b64.is_empty() {
        return Ok(Vec::new());
    }
    let bytes = base64_decode(b64)?;
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut dec = GzDecoder::new(&bytes[..]);
        let mut out = Vec::new();
        dec.read_to_end(&mut out)
            .map_err(|e| format!("gzip decompression failed: {e}"))?;
        Ok(out)
    } else {
        Ok(bytes)
    }
}

fn decode_u32_le_vec(bytes: &[u8], label: &str) -> Result<Vec<u32>, String> {
    if !bytes.len().is_multiple_of(4) {
        return Err(format!("{label}: byte length {} is not a multiple of 4", bytes.len()));
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect())
}

fn decode_u16_le_vec(bytes: &[u8], label: &str) -> Result<Vec<u16>, String> {
    if !bytes.len().is_multiple_of(2) {
        return Err(format!("{label}: byte length {} is not a multiple of 2", bytes.len()));
    }
    Ok(bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect())
}

fn decode_bkg_eras(
    arr: &[Value],
    n_procs: usize,
    n_fakes: usize,
) -> Result<Vec<EraBkgData>, String> {
    let parse_channels = |val: Option<&Value>, expected_len: usize| -> Vec<Vec<(usize, YieldTriple)>> {
        let mut out: Vec<Vec<(usize, YieldTriple)>> = vec![Vec::new(); expected_len];
        let Some(ch_arr) = val.and_then(Value::as_array) else {
            return out;
        };
        for (ci, ch_val) in ch_arr.iter().enumerate().take(expected_len) {
            let Some(flat) = ch_val.as_array() else {
                continue;
            };
            let mut entries = Vec::with_capacity(flat.len() / 4);
            for quad in flat.chunks_exact(4) {
                let Some(bin_idx) = quad[0].as_u64().map(|u| u as usize) else {
                    continue;
                };
                let value = quad[1].as_f64().unwrap_or(0.0);
                let raw = quad[2].as_f64().unwrap_or(0.0);
                let err = quad[3].as_f64().unwrap_or(0.0);
                entries.push((
                    bin_idx,
                    YieldTriple {
                        raw,
                        value,
                        err_sq: err * err,
                    },
                ));
            }
            out[ci] = entries;
        }
        out
    };

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or("bkg_eras entry must be a JSON object")?;
        let era = obj
            .get("era")
            .and_then(Value::as_str)
            .unwrap_or("all")
            .to_string();
        let proc = parse_channels(obj.get("proc"), n_procs);
        let fake = parse_channels(obj.get("fake"), n_fakes);
        out.push(EraBkgData { era, proc, fake });
    }
    Ok(out)
}

fn decode_signal_blob_gz(
    blob: &Value,
    n_signals: usize,
    n_eras: usize,
) -> Result<Vec<Vec<SignalRecord>>, String> {
    let n_slots = n_signals * n_eras;
    if blob.is_null() || n_slots == 0 {
        return Ok(vec![Vec::new(); n_slots]);
    }
    let obj = blob
        .as_object()
        .ok_or("signal_blob_gz must be an object or null")?;
    let offsets_b64 = obj
        .get("offsets_b64")
        .and_then(Value::as_str)
        .ok_or("signal_blob_gz missing offsets_b64")?;
    let data_b64 = obj
        .get("data_b64")
        .and_then(Value::as_str)
        .ok_or("signal_blob_gz missing data_b64")?;

    let off_bytes = gunzip_b64(offsets_b64)?;
    let offsets = decode_u32_le_vec(&off_bytes, "signal_blob_gz.offsets")?;
    if offsets.len() < n_slots + 1 {
        return Err(format!(
            "signal_blob_gz offsets length {} < expected {}",
            offsets.len(),
            n_slots + 1
        ));
    }

    let data = gunzip_b64(data_b64)?;
    let n = data.len() / 14;
    if data.len() != 14 * n {
        return Err(format!(
            "signal_blob_gz data length {} is not a multiple of 14",
            data.len()
        ));
    }

    let raw_base = 2 * n;
    let val_base = 6 * n;
    let err_base = 10 * n;

    let mut flat_records = Vec::with_capacity(n);
    for i in 0..n {
        let bin_idx = u16::from_le_bytes([data[2 * i], data[2 * i + 1]]);
        let raw = u32::from_le_bytes([
            data[raw_base + i],
            data[raw_base + n + i],
            data[raw_base + 2 * n + i],
            data[raw_base + 3 * n + i],
        ]);
        let val_bits = u32::from_le_bytes([
            data[val_base + i],
            data[val_base + n + i],
            data[val_base + 2 * n + i],
            data[val_base + 3 * n + i],
        ]);
        let err_bits = u32::from_le_bytes([
            data[err_base + i],
            data[err_base + n + i],
            data[err_base + 2 * n + i],
            data[err_base + 3 * n + i],
        ]);
        flat_records.push(SignalRecord {
            bin_idx,
            raw,
            value: f32::from_bits(val_bits) as f64,
            err: f32::from_bits(err_bits) as f64,
        });
    }

    let mut slots = Vec::with_capacity(n_slots);
    for s in 0..n_slots {
        let start = (offsets[s] as usize).min(flat_records.len());
        let end = (offsets[s + 1] as usize).min(flat_records.len()).max(start);
        slots.push(flat_records[start..end].to_vec());
    }
    Ok(slots)
}

fn decode_bin_hists_gz(
    blob: &Value,
    n_bins: usize,
    n_signals: usize,
) -> Result<Option<BinHistsData>, String> {
    if blob.is_null() {
        return Ok(None);
    }
    let obj = blob
        .as_object()
        .ok_or("bin_hists_gz must be an object or null")?;
    let vars_arr = obj
        .get("variables")
        .and_then(Value::as_array)
        .ok_or("bin_hists_gz missing variables")?;
    if vars_arr.is_empty() {
        return Ok(None);
    }

    let mut variables = Vec::with_capacity(vars_arr.len());
    let mut max_slot_end = 0u8;
    for (vi, item) in vars_arr.iter().enumerate() {
        let vo = item
            .as_object()
            .ok_or_else(|| format!("bin_hists_gz: variables[{vi}] must be an object"))?;
        let key = vo
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let label = vo
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(&key)
            .to_string();
        let xlabel = vo
            .get("xlabel")
            .and_then(Value::as_str)
            .unwrap_or(&label)
            .to_string();
        let ylabel_unit = vo
            .get("ylabel_unit")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let edges: Vec<f64> = vo
            .get("edges")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        let vlines: Vec<HistVline> = vo
            .get("vlines")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|vl| {
                        let vlo = vl.as_object()?;
                        let x = vlo.get("x")?.as_f64()?;
                        let label = vlo
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let color = vlo
                            .get("color")
                            .and_then(Value::as_str)
                            .unwrap_or("#64748B")
                            .to_string();
                        Some(HistVline { x, label, color })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let slot_offset = vo
            .get("slot_offset")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u8;
        let n_slots = vo
            .get("n_slots")
            .and_then(Value::as_u64)
            .unwrap_or((edges.len().saturating_sub(1) + 2) as u64) as u8;
        max_slot_end = max_slot_end.max(slot_offset.saturating_add(n_slots));
        variables.push(HistVariable {
            key,
            label,
            xlabel,
            ylabel_unit,
            edges,
            vlines,
            slot_offset,
            n_slots,
        });
    }

    let total_slots = obj
        .get("total_slots")
        .and_then(Value::as_u64)
        .map(|v| v as u8)
        .unwrap_or(max_slot_end)
        .max(max_slot_end);

    let bkg_off_bytes = gunzip_b64(
        obj.get("bkg_offsets_b64")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;
    let bkg_offsets = decode_u32_le_vec(&bkg_off_bytes, "bin_hists_gz.bkg_offsets")?;
    let bkg_data = gunzip_b64(
        obj.get("bkg_data_b64")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;
    let n_bkg = bkg_data.len() / 7;
    let val_base = 3 * n_bkg;
    let mut flat_bkg = Vec::with_capacity(n_bkg);
    for i in 0..n_bkg {
        let bits = u32::from_le_bytes([
            bkg_data[val_base + i],
            bkg_data[val_base + n_bkg + i],
            bkg_data[val_base + 2 * n_bkg + i],
            bkg_data[val_base + 3 * n_bkg + i],
        ]);
        flat_bkg.push(BinHistBkgRecord {
            era_idx: bkg_data[i],
            part_comp: bkg_data[n_bkg + i],
            flat_hbin: bkg_data[2 * n_bkg + i],
            value: f32::from_bits(bits) as f64,
        });
    }
    let mut bkg_per_bin = vec![Vec::new(); n_bins];
    for (b, slot) in bkg_per_bin.iter_mut().enumerate() {
        if b + 1 < bkg_offsets.len() {
            let s = (bkg_offsets[b] as usize).min(flat_bkg.len());
            let e = (bkg_offsets[b + 1] as usize).min(flat_bkg.len()).max(s);
            *slot = flat_bkg[s..e].to_vec();
        }
    }

    let sig_off_bytes = gunzip_b64(
        obj.get("sig_offsets_b64")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;
    let sig_offsets = decode_u32_le_vec(&sig_off_bytes, "bin_hists_gz.sig_offsets")?;
    let pair_bins_bytes = gunzip_b64(
        obj.get("sig_pair_bins_b64")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;
    let pair_bins = decode_u16_le_vec(&pair_bins_bytes, "bin_hists_gz.sig_pair_bins")?;
    let pair_mult_bytes = gunzip_b64(
        obj.get("sig_pair_mult_b64")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;
    let pair_mult = decode_u16_le_vec(&pair_mult_bytes, "bin_hists_gz.sig_pair_mult")?;
    let pair_off_bytes = gunzip_b64(
        obj.get("sig_pair_offsets_b64")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;
    let pair_offsets = decode_u32_le_vec(&pair_off_bytes, "bin_hists_gz.sig_pair_offsets")?;
    let sig_hbin = gunzip_b64(
        obj.get("sig_hbin_b64")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;
    let sig_q = gunzip_b64(
        obj.get("sig_q_b64")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;
    let n_sig_entries = sig_hbin.len().min(sig_q.len());

    let n_pairs = pair_bins.len().min(pair_mult.len());
    let mut flat_pairs = Vec::with_capacity(n_pairs);
    for pi in 0..n_pairs {
        let es = pair_offsets
            .get(pi)
            .copied()
            .unwrap_or(0) as usize;
        let ee = pair_offsets
            .get(pi + 1)
            .copied()
            .unwrap_or(es as u32) as usize;
        let es = es.min(n_sig_entries);
        let ee = ee.min(n_sig_entries).max(es);
        let entries: Vec<(u8, u8)> = sig_hbin[es..ee]
            .iter()
            .copied()
            .zip(sig_q[es..ee].iter().copied())
            .collect();
        flat_pairs.push(BinHistSigPair {
            bin_idx: pair_bins[pi],
            mult: (pair_mult[pi] as f64) / 1000.0,
            entries,
        });
    }

    let mut sig_per_signal = vec![Vec::new(); n_signals];
    for (si, slot) in sig_per_signal.iter_mut().enumerate() {
        if si + 1 < sig_offsets.len() {
            let s = (sig_offsets[si] as usize).min(flat_pairs.len());
            let e = (sig_offsets[si + 1] as usize)
                .min(flat_pairs.len())
                .max(s);
            *slot = flat_pairs[s..e].to_vec();
        }
    }

    Ok(Some(BinHistsData {
        variables,
        total_slots,
        bkg_per_bin,
        sig_per_signal,
    }))
}

/// Extract and parse `<script type="application/json" class="hf3d-payload">...</script>` from
/// a rendered `yields_3d.html` document (or embed fragment), unescaping `<\/` -> `</` and
/// `\u003c!--` -> `<!--`.
pub fn extract_html_payload_json(html: &str) -> Result<Value, String> {
    let mut search_from = 0usize;
    let payload_raw = loop {
        let Some(rel_script) = html[search_from..].find("<script") else {
            return Err("HTML does not contain a <script class=\"hf3d-payload\"> block".into());
        };
        let tag_start = search_from + rel_script;
        let Some(rel_gt) = html[tag_start..].find('>') else {
            return Err("malformed <script> tag in HTML".into());
        };
        let open_tag = &html[tag_start..tag_start + rel_gt + 1];
        let body_start = tag_start + rel_gt + 1;
        if open_tag.contains("hf3d-payload") {
            let Some(rel_end) = html[body_start..].find("</script>") else {
                return Err("unterminated <script class=\"hf3d-payload\"> block in HTML".into());
            };
            break &html[body_start..body_start + rel_end];
        }
        search_from = body_start;
    };

    let unescaped = payload_raw
        .trim()
        .replace("<\\/", "</")
        .replace("\\u003c!--", "<!--");
    serde_json::from_str(&unescaped).map_err(|e| format!("invalid embedded hf3d-payload JSON: {e}"))
}

struct VariantInput {
    id: Option<String>,
    label: String,
    title: Option<String>,
    color: Option<String>,
    dataset: Yields3dDataset,
}

#[derive(Default)]
struct CompareMeta {
    title: Option<String>,
    subtitle: Option<String>,
    lumi_label: Option<String>,
    energy_label: Option<String>,
    cms_label: Option<String>,
    sideband_label: Option<String>,
    default_variant: Option<String>,
}

fn format_spec_lumi(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    if let Ok(n) = s.parse::<f64>() {
        if n.is_finite() {
            let num = fmt_compact_num(n);
            return format!("{num} fb\u{207B}\u{00B9}");
        }
    }
    tlatex_to_unicode(s)
}

fn populate_bin_summaries(
    bins: &mut [BinEntry],
    processes: &[ProcessInfo],
    fakes: &[ProcessInfo],
    signals: &[SignalInfo],
    bkg_eras: &[EraBkgData],
    signal_records: &[Vec<SignalRecord>],
) {
    let n_bins = bins.len();
    let mut bin_var_bkg = vec![0.0_f64; n_bins];
    let fake_origin_keys: HashSet<&str> = fakes
        .iter()
        .filter(|f| f.is_fake)
        .map(|f| f.key.as_str())
        .collect();

    for b in bins.iter_mut() {
        b.bkg = processes.iter().map(|p| (p.key.clone(), 0.0)).collect();
        b.bkg_by_fake = fakes.iter().map(|f| (f.key.clone(), 0.0)).collect();
        b.total_bkg = 0.0;
        b.bkg_err = 0.0;
        b.total_fakes = 0.0;
        b.signals.clear();
    }

    for eb in bkg_eras {
        for (pi, entries) in eb.proc.iter().enumerate() {
            let Some(proc_info) = processes.get(pi) else {
                continue;
            };
            for &(bin_idx, t) in entries {
                if let Some(b) = bins.get_mut(bin_idx) {
                    *b.bkg.entry(proc_info.key.clone()).or_insert(0.0) += t.value;
                    b.total_bkg += t.value;
                    bin_var_bkg[bin_idx] += t.err_sq;
                }
            }
        }
        for (fi, entries) in eb.fake.iter().enumerate() {
            let Some(fake_info) = fakes.get(fi) else {
                continue;
            };
            for &(bin_idx, t) in entries {
                if let Some(b) = bins.get_mut(bin_idx) {
                    *b.bkg_by_fake.entry(fake_info.key.clone()).or_insert(0.0) += t.value;
                }
            }
        }
    }

    let n_eras = bkg_eras.len().max(1);
    for (si, sig) in signals.iter().enumerate() {
        for ei in 0..n_eras {
            let slot = si * n_eras + ei;
            if let Some(recs) = signal_records.get(slot) {
                for rec in recs {
                    if let Some(b) = bins.get_mut(rec.bin_idx as usize) {
                        *b.signals.entry(sig.key.clone()).or_insert(0.0) += rec.value;
                    }
                }
            }
        }
    }

    for (bi, b) in bins.iter_mut().enumerate() {
        b.bkg_err = bin_var_bkg[bi].sqrt();
        b.total_fakes = b
            .bkg_by_fake
            .iter()
            .filter(|(k, _)| fake_origin_keys.contains(k.as_str()))
            .map(|(_, &v)| v)
            .sum();
    }
}

fn parse_process_info_array(val: Option<&Value>) -> Vec<ProcessInfo> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let o = item.as_object()?;
            let key = o.get("key")?.as_str()?.to_string();
            let label = o
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or(&key)
                .to_string();
            let color = o
                .get("color")
                .and_then(Value::as_str)
                .map(normalize_hex)
                .unwrap_or_else(|| "#4E79A7".into());
            let is_fake = o.get("is_fake").and_then(Value::as_bool).unwrap_or(false);
            Some(ProcessInfo {
                key,
                label,
                color,
                is_fake,
            })
        })
        .collect()
}

fn parse_signal_info_array(val: Option<&Value>) -> Vec<SignalInfo> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let o = item.as_object()?;
            let key = o.get("key")?.as_str()?.to_string();
            let model = o
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("Signal")
                .to_string();
            let point = o
                .get("point")
                .and_then(Value::as_str)
                .unwrap_or(&key)
                .to_string();
            let m_parent = o.get("m_parent").and_then(Value::as_f64);
            let delta_m = o.get("delta_m").and_then(Value::as_f64);
            let label = o
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or(&key)
                .to_string();
            let color = o
                .get("color")
                .and_then(Value::as_str)
                .map(normalize_hex)
                .unwrap_or_else(|| "#D94E28".into());
            Some(SignalInfo {
                key,
                model,
                point,
                m_parent,
                delta_m,
                label,
                color,
            })
        })
        .collect()
}

fn parse_bins_array(val: Option<&Value>) -> Result<Vec<BinEntry>, String> {
    let arr = val
        .and_then(Value::as_array)
        .ok_or("payload missing \"bins\" array")?;
    let mut bins = Vec::with_capacity(arr.len());
    for item in arr {
        let o = item.as_object().ok_or("bin entry must be a JSON object")?;
        let bin = o
            .get("bin")
            .and_then(Value::as_str)
            .ok_or("bin entry missing \"bin\" string")?
            .to_string();
        let mut attrs = BTreeMap::new();
        if let Some(a_obj) = o.get("attrs").and_then(Value::as_object) {
            for (k, v) in a_obj {
                if let Some(s) = v.as_str() {
                    attrs.insert(k.clone(), s.to_string());
                }
            }
        }
        let meta = BinMeta {
            region: o
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or("All")
                .to_string(),
            is_sideband: o
                .get("is_sideband")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            tier: o
                .get("tier")
                .and_then(Value::as_str)
                .unwrap_or("All")
                .to_string(),
            category: o
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("all")
                .to_string(),
            ptisr: o
                .get("PTISR")
                .and_then(Value::as_str)
                .unwrap_or("all")
                .to_string(),
            risr: o
                .get("RISR")
                .and_then(Value::as_str)
                .unwrap_or("all")
                .to_string(),
            mperp: o
                .get("Mperp")
                .and_then(Value::as_str)
                .unwrap_or("all")
                .to_string(),
            lephad: o
                .get("lephad")
                .and_then(Value::as_str)
                .unwrap_or("all")
                .to_string(),
            attrs,
        };
        bins.push(BinEntry {
            bin,
            meta,
            bkg: BTreeMap::new(),
            bkg_by_fake: BTreeMap::new(),
            bkg_err: 0.0,
            total_bkg: 0.0,
            total_fakes: 0.0,
            signals: BTreeMap::new(),
            data: None,
        });
    }
    Ok(bins)
}

/// Reconstruct one (or more, if stitching an already-multi-variant HTML page without an explicit
/// label) [`VariantInput`]s directly from an extracted `hf3d-payload` JSON value.
fn variant_inputs_from_payload_value(
    val: &Value,
    explicit_label: Option<&str>,
    fallback_stem: &str,
) -> Result<Vec<VariantInput>, String> {
    let obj = val
        .as_object()
        .ok_or("hf3d-payload must be a JSON object")?;

    let opt_str = |key: &str| -> Option<String> {
        obj.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };
    let file_title = opt_str("title");
    let file_subtitle = opt_str("subtitle");
    let file_cms_label = obj
        .get("cms_label")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string());
    let file_lumi_label = opt_str("lumi_label");
    let energy_label = opt_str("energy_label");
    let caps = obj.get("capabilities").and_then(Value::as_object);
    let file_sideband_label = caps
        .and_then(|c| c.get("sideband_label"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let has_raw = caps
        .and_then(|c| c.get("has_raw"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let has_err = caps
        .and_then(|c| c.get("has_err"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let eras: Vec<EraInfo> = obj
        .get("eras")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let eo = e.as_object()?;
                    let key = eo.get("key")?.as_str()?.to_string();
                    let lumi = eo.get("lumi").and_then(Value::as_f64);
                    Some(EraInfo { key, lumi })
                })
                .collect()
        })
        .unwrap_or_default();

    let processes = parse_process_info_array(obj.get("processes"));
    let fakes = parse_process_info_array(obj.get("fakes"));
    let signals = parse_signal_info_array(obj.get("signals"));
    let base_bins = parse_bins_array(obj.get("bins"))?;
    let limits_all = match obj.get("limits") {
        Some(lv) if !lv.is_null() => parse_limits_value(lv, &signals)?,
        _ => None,
    };

    let n_bins = base_bins.len();
    let n_procs = processes.len();
    let n_fakes = fakes.len();
    let n_signals = signals.len();

    // If the HTML page itself already holds `variants: [...]`, unpack cleanly.
    if let Some(var_arr) = obj.get("variants").and_then(Value::as_array) {
        if !var_arr.is_empty() {
            let def_id = obj.get("default_variant").and_then(Value::as_str);
            let selected_indices: Vec<usize> = if explicit_label.is_some() {
                let idx = def_id
                    .and_then(|did| {
                        var_arr
                            .iter()
                            .position(|v| v.get("id").and_then(Value::as_str) == Some(did))
                    })
                    .unwrap_or(0);
                vec![idx]
            } else {
                (0..var_arr.len()).collect()
            };

            let mut out = Vec::with_capacity(selected_indices.len());
            for vi in selected_indices {
                let vo = var_arr[vi]
                    .as_object()
                    .ok_or("payload variants entry must be an object")?;
                let vid = vo
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let vlabel = explicit_label
                    .map(ToString::to_string)
                    .or_else(|| {
                        vo.get("label")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(ToString::to_string)
                    })
                    .or_else(|| file_title.clone())
                    .unwrap_or_else(|| fallback_stem.to_string());
                let vtitle = vo
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .or_else(|| file_title.clone());
                let vcolor = vo
                    .get("color")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(normalize_hex);
                let bkg_arr = vo
                    .get("bkg_eras")
                    .and_then(Value::as_array)
                    .ok_or("variant missing bkg_eras array")?;
                let bkg_eras = decode_bkg_eras(bkg_arr, n_procs, n_fakes)?;
                let n_eras = bkg_eras.len().max(1);
                let signal_records = decode_signal_blob_gz(
                    vo.get("signal_blob_gz").unwrap_or(&Value::Null),
                    n_signals,
                    n_eras,
                )?;
                let bin_hists = decode_bin_hists_gz(
                    vo.get("bin_hists_gz").unwrap_or(&Value::Null),
                    n_bins,
                    n_signals,
                )?;
                let mut bins = base_bins.clone();
                populate_bin_summaries(
                    &mut bins,
                    &processes,
                    &fakes,
                    &signals,
                    &bkg_eras,
                    &signal_records,
                );
                let v_limits = limits_all.as_ref().and_then(|lim| {
                    let target_id = vid.as_deref().unwrap_or(lim.active_id.as_str());
                    lim.curves
                        .iter()
                        .find(|c| c.id == target_id)
                        .cloned()
                        .map(|c| LimitsData {
                            active_id: c.id.clone(),
                            curves: vec![c],
                        })
                });
                let ds = Yields3dDataset {
                    eras: eras.clone(),
                    energy_label: energy_label.clone(),
                    file_title: vtitle.clone().or_else(|| file_title.clone()),
                    file_subtitle: file_subtitle.clone(),
                    file_cms_label: file_cms_label.clone(),
                    file_lumi_label: file_lumi_label.clone(),
                    file_sideband_label: file_sideband_label.clone(),
                    has_raw,
                    has_err,
                    processes: processes.clone(),
                    fakes: fakes.clone(),
                    signals: signals.clone(),
                    bins,
                    bkg_eras,
                    signal_records,
                    bin_hists,
                    limits: v_limits,
                    default_variant: None,
                    variants: Vec::new(),
                    has_data: false,
                };
                out.push(VariantInput {
                    id: if explicit_label.is_some() { None } else { vid },
                    label: vlabel,
                    title: vtitle,
                    color: if explicit_label.is_some() { None } else { vcolor },
                    dataset: ds,
                });
            }
            return Ok(out);
        }
    }

    // Standard single-ID payload
    let bkg_arr = obj
        .get("bkg_eras")
        .and_then(Value::as_array)
        .ok_or("hf3d-payload missing \"bkg_eras\" array")?;
    let bkg_eras = decode_bkg_eras(bkg_arr, n_procs, n_fakes)?;
    let n_eras = bkg_eras.len().max(1);
    let signal_records = decode_signal_blob_gz(
        obj.get("signal_blob_gz").unwrap_or(&Value::Null),
        n_signals,
        n_eras,
    )?;
    let bin_hists = decode_bin_hists_gz(
        obj.get("bin_hists_gz").unwrap_or(&Value::Null),
        n_bins,
        n_signals,
    )?;

    let mut bins = base_bins;
    populate_bin_summaries(
        &mut bins,
        &processes,
        &fakes,
        &signals,
        &bkg_eras,
        &signal_records,
    );

    let label = explicit_label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| file_title.clone())
        .unwrap_or_else(|| fallback_stem.to_string());

    let ds = Yields3dDataset {
        eras,
        energy_label,
        file_title: file_title.clone(),
        file_subtitle,
        file_cms_label,
        file_lumi_label,
        file_sideband_label,
        has_raw,
        has_err,
        processes,
        fakes,
        signals,
        bins,
        bkg_eras,
        signal_records,
        bin_hists,
        limits: limits_all,
        default_variant: None,
        variants: Vec::new(),
        has_data: false,
    };

    Ok(vec![VariantInput {
        id: None,
        label,
        title: file_title,
        color: None,
        dataset: ds,
    }])
}

fn slugify_variant_id(raw: &str, fallback_idx: usize, used: &mut HashSet<String>) -> String {
    let mut base = String::with_capacity(raw.len());
    let mut prev_sep = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            base.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep {
            base.push('_');
            prev_sep = true;
        }
    }
    while base.ends_with('_') {
        base.pop();
    }
    if base.is_empty() {
        base = format!("variant_{}", fallback_idx + 1);
    }
    if used.insert(base.clone()) {
        return base;
    }
    let mut suffix = 2usize;
    loop {
        let cand = format!("{base}_{suffix}");
        if used.insert(cand.clone()) {
            return cand;
        }
        suffix += 1;
    }
}

fn combine_variants(
    inputs: Vec<VariantInput>,
    meta: CompareMeta,
    fallback_limits: Option<&Path>,
) -> Result<Yields3dDataset, String> {
    if inputs.is_empty() {
        return Err("comparison mode requires at least one variant".into());
    }

    // 1. Canonical union of eras
    let any_explicit_eras = inputs.iter().any(|v| !v.dataset.eras.is_empty());
    let (canon_eras, canon_era_keys): (Vec<EraInfo>, Vec<String>) = if !any_explicit_eras {
        (Vec::new(), vec!["all".to_string()])
    } else {
        let mut era_map: BTreeMap<String, Option<f64>> = BTreeMap::new();
        for v in &inputs {
            for e in &v.dataset.eras {
                let slot = era_map.entry(e.key.clone()).or_insert(None);
                if slot.is_none() && e.lumi.is_some() {
                    *slot = e.lumi;
                }
            }
            for eb in &v.dataset.bkg_eras {
                era_map.entry(eb.era.clone()).or_insert(None);
            }
        }
        let mut ordered: Vec<(String, Option<f64>)> = era_map.into_iter().collect();
        ordered.sort_by(|a, b| era_rank(&a.0).cmp(&era_rank(&b.0)));
        let keys = ordered.iter().map(|(k, _)| k.clone()).collect();
        let infos = ordered
            .into_iter()
            .map(|(key, lumi)| EraInfo { key, lumi })
            .collect();
        (infos, keys)
    };
    let canon_n_eras = canon_era_keys.len().max(1);

    // 2. Canonical union of processes & fakes
    let mut proc_map: HashMap<String, ProcessInfo> = HashMap::new();
    let mut fake_map: HashMap<String, ProcessInfo> = HashMap::new();
    for v in &inputs {
        for p in &v.dataset.processes {
            proc_map.entry(p.key.clone()).or_insert_with(|| p.clone());
        }
        for f in &v.dataset.fakes {
            fake_map.entry(f.key.clone()).or_insert_with(|| f.clone());
        }
    }
    let mut canon_procs: Vec<ProcessInfo> = proc_map.into_values().collect();
    canon_procs.sort_by(|a, b| {
        bkg_process_rank(&a.key, a.is_fake).cmp(&bkg_process_rank(&b.key, b.is_fake))
    });
    let mut canon_fakes: Vec<ProcessInfo> = fake_map.into_values().collect();
    canon_fakes.sort_by(|a, b| {
        bkg_process_rank(&a.key, a.is_fake).cmp(&bkg_process_rank(&b.key, b.is_fake))
    });

    // 3. Canonical union of signals
    let mut sig_map: HashMap<String, SignalInfo> = HashMap::new();
    for v in &inputs {
        for s in &v.dataset.signals {
            sig_map.entry(s.key.clone()).or_insert_with(|| s.clone());
        }
    }
    let mut canon_signals: Vec<SignalInfo> = sig_map.into_values().collect();
    canon_signals.sort_by(cmp_signals);

    // 4. Canonical union of bins
    let mut bin_meta_map: HashMap<String, BinMeta> = HashMap::new();
    for v in &inputs {
        for b in &v.dataset.bins {
            bin_meta_map
                .entry(b.bin.clone())
                .and_modify(|existing| {
                    for (ak, av) in &b.meta.attrs {
                        existing.attrs.entry(ak.clone()).or_insert_with(|| av.clone());
                    }
                })
                .or_insert_with(|| b.meta.clone());
        }
    }
    if bin_meta_map.is_empty() {
        return Err("comparison variants contain no bins".into());
    }
    if bin_meta_map.len() > u16::MAX as usize {
        return Err(format!(
            "too many union bins ({}) for u16 binary index (max {})",
            bin_meta_map.len(),
            u16::MAX
        ));
    }

    let mut canon_bins: Vec<BinEntry> = bin_meta_map
        .into_iter()
        .map(|(bin, meta)| BinEntry {
            bin,
            meta,
            bkg: BTreeMap::new(),
            bkg_by_fake: BTreeMap::new(),
            bkg_err: 0.0,
            total_bkg: 0.0,
            total_fakes: 0.0,
            signals: BTreeMap::new(),
            data: None,
        })
        .collect();
    canon_bins.sort_by(cmp_bins);

    let any_bin_hists = inputs.iter().any(|v| v.dataset.bin_hists.is_some());
    if any_bin_hists {
        if canon_procs.len() > 128 {
            return Err(format!(
                "comparison union has too many background processes ({}) for bin_hists 7-bit index (max 128)",
                canon_procs.len()
            ));
        }
        if canon_fakes.len() > 128 {
            return Err(format!(
                "comparison union has too many fake categories ({}) for bin_hists 7-bit index (max 128)",
                canon_fakes.len()
            ));
        }
        if canon_n_eras > 256 {
            return Err(format!(
                "comparison union has too many eras ({}) for bin_hists u8 era index (max 256)",
                canon_n_eras
            ));
        }
    }

    let canon_bin_idx: HashMap<&str, usize> = canon_bins
        .iter()
        .enumerate()
        .map(|(i, b)| (b.bin.as_str(), i))
        .collect();
    let canon_era_idx: HashMap<&str, usize> = canon_era_keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let canon_proc_idx: HashMap<&str, usize> = canon_procs
        .iter()
        .enumerate()
        .map(|(i, p)| (p.key.as_str(), i))
        .collect();
    let canon_fake_idx: HashMap<&str, usize> = canon_fakes
        .iter()
        .enumerate()
        .map(|(i, f)| (f.key.as_str(), i))
        .collect();
    let canon_sig_idx: HashMap<&str, usize> = canon_signals
        .iter()
        .enumerate()
        .map(|(i, s)| (s.key.as_str(), i))
        .collect();

    let n_canon_bins = canon_bins.len();
    let n_canon_procs = canon_procs.len();
    let n_canon_fakes = canon_fakes.len();
    let n_canon_sigs = canon_signals.len();

    // 5. Re-index every variant against canonical indices & merge limit curves
    let mut used_ids: HashSet<String> = HashSet::new();
    let mut variants: Vec<VariantData> = Vec::with_capacity(inputs.len());
    let mut merged_curves: Vec<LimitCurve> = Vec::new();
    let mut has_raw = false;
    let mut has_err = false;
    let mut has_data = false;

    for (idx, vi) in inputs.iter().enumerate() {
        let ds = &vi.dataset;
        has_raw |= ds.has_raw;
        has_err |= ds.has_err;
        has_data |= ds.has_data;

        let id_seed = vi
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&vi.label);
        let id = slugify_variant_id(id_seed, idx, &mut used_ids);
        let label = if vi.label.trim().is_empty() {
            id.clone()
        } else {
            vi.label.trim().to_string()
        };
        let title = vi
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| ds.file_title.clone())
            .unwrap_or_else(|| label.clone());
        let color = vi
            .color
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(normalize_hex)
            .unwrap_or_else(|| VARIANT_PALETTE[idx % VARIANT_PALETTE.len()].to_string());

        let local_bin_map: Vec<usize> = ds
            .bins
            .iter()
            .map(|b| canon_bin_idx[b.bin.as_str()])
            .collect();
        let local_era_map: Vec<usize> = ds
            .bkg_eras
            .iter()
            .map(|eb| canon_era_idx.get(eb.era.as_str()).copied().unwrap_or(0))
            .collect();
        let local_proc_map: Vec<usize> = ds
            .processes
            .iter()
            .map(|p| canon_proc_idx[p.key.as_str()])
            .collect();
        let local_fake_map: Vec<usize> = ds
            .fakes
            .iter()
            .map(|f| canon_fake_idx[f.key.as_str()])
            .collect();
        let local_sig_map: Vec<usize> = ds
            .signals
            .iter()
            .map(|s| canon_sig_idx[s.key.as_str()])
            .collect();

        // 5a. Re-index bkg_eras
        let mut new_bkg_eras: Vec<EraBkgData> = canon_era_keys
            .iter()
            .map(|ek| EraBkgData {
                era: ek.clone(),
                proc: vec![Vec::new(); n_canon_procs],
                fake: vec![Vec::new(); n_canon_fakes],
            })
            .collect();
        for (le, eb) in ds.bkg_eras.iter().enumerate() {
            let ce = local_era_map[le];
            for (lp, entries) in eb.proc.iter().enumerate() {
                let cp = local_proc_map[lp];
                let dst = &mut new_bkg_eras[ce].proc[cp];
                for &(lb, t) in entries {
                    if let Some(&cb) = local_bin_map.get(lb) {
                        dst.push((cb, t));
                    }
                }
            }
            for (lf, entries) in eb.fake.iter().enumerate() {
                let cf = local_fake_map[lf];
                let dst = &mut new_bkg_eras[ce].fake[cf];
                for &(lb, t) in entries {
                    if let Some(&cb) = local_bin_map.get(lb) {
                        dst.push((cb, t));
                    }
                }
            }
        }
        for eb in &mut new_bkg_eras {
            for ch in &mut eb.proc {
                ch.sort_by_key(|&(b, _)| b);
            }
            for ch in &mut eb.fake {
                ch.sort_by_key(|&(b, _)| b);
            }
        }

        // 5b. Re-index signal_records
        let local_n_eras = ds.bkg_eras.len().max(1);
        let mut new_sig_records: Vec<Vec<SignalRecord>> =
            vec![Vec::new(); n_canon_sigs * canon_n_eras];
        for (ls, &cs) in local_sig_map.iter().enumerate() {
            for (le, &ce) in local_era_map.iter().enumerate().take(local_n_eras) {
                let src_slot = ls * local_n_eras + le;
                let Some(src_recs) = ds.signal_records.get(src_slot) else {
                    continue;
                };
                if src_recs.is_empty() {
                    continue;
                }
                let dst = &mut new_sig_records[cs * canon_n_eras + ce];
                for rec in src_recs {
                    if let Some(&cb) = local_bin_map.get(rec.bin_idx as usize) {
                        dst.push(SignalRecord {
                            bin_idx: cb as u16,
                            raw: rec.raw,
                            value: rec.value,
                            err: rec.err,
                        });
                    }
                }
                dst.sort_by_key(|r| r.bin_idx);
            }
        }

        // 5c. Re-index bin_hists
        let new_bin_hists = ds.bin_hists.as_ref().map(|bh| {
            let mut new_bkg_per_bin: Vec<Vec<BinHistBkgRecord>> = vec![Vec::new(); n_canon_bins];
            for (lb, recs) in bh.bkg_per_bin.iter().enumerate() {
                let Some(&cb) = local_bin_map.get(lb) else {
                    continue;
                };
                let dst = &mut new_bkg_per_bin[cb];
                for rec in recs {
                    let Some(&ce) = local_era_map.get(rec.era_idx as usize) else {
                        continue;
                    };
                    let new_pc = if (rec.part_comp & 0x80) == 0 {
                        let Some(&cp) = local_proc_map.get(rec.part_comp as usize) else {
                            continue;
                        };
                        cp as u8
                    } else {
                        let Some(&cf) = local_fake_map.get((rec.part_comp & 0x7F) as usize) else {
                            continue;
                        };
                        0x80 | (cf as u8)
                    };
                    dst.push(BinHistBkgRecord {
                        era_idx: ce as u8,
                        part_comp: new_pc,
                        flat_hbin: rec.flat_hbin,
                        value: rec.value,
                    });
                }
                dst.sort_by_key(|r| (r.era_idx, r.part_comp, r.flat_hbin));
            }

            let mut new_sig_per_signal: Vec<Vec<BinHistSigPair>> = vec![Vec::new(); n_canon_sigs];
            for (ls, pairs) in bh.sig_per_signal.iter().enumerate() {
                let Some(&cs) = local_sig_map.get(ls) else {
                    continue;
                };
                let dst = &mut new_sig_per_signal[cs];
                for p in pairs {
                    if let Some(&cb) = local_bin_map.get(p.bin_idx as usize) {
                        dst.push(BinHistSigPair {
                            bin_idx: cb as u16,
                            mult: p.mult,
                            entries: p.entries.clone(),
                        });
                    }
                }
                dst.sort_by_key(|p| p.bin_idx);
            }

            BinHistsData {
                variables: bh.variables.clone(),
                total_slots: bh.total_slots,
                bkg_per_bin: new_bkg_per_bin,
                sig_per_signal: new_sig_per_signal,
            }
        });

        // 5d. Extract active limit curve for this variant and brand it with variant id/label/color
        if let Some(ref lim) = ds.limits {
            if let Some(active_curve) = lim
                .curves
                .iter()
                .find(|c| c.id == lim.active_id)
                .or_else(|| lim.curves.last())
            {
                let mut curve = active_curve.clone();
                curve.id = id.clone();
                curve.label = label.clone();
                curve.color = color.clone();
                merged_curves.push(curve);
            }
        }

        variants.push(VariantData {
            id,
            label,
            title,
            color,
            bkg_eras: new_bkg_eras,
            signal_records: new_sig_records,
            bin_hists: new_bin_hists,
        });
    }

    // 6. Determine default variant and populate top-level summary fields from it
    let default_idx = meta
        .default_variant
        .as_deref()
        .and_then(|req| variants.iter().position(|v| v.id == req))
        .unwrap_or(0);
    let default_variant_id = variants[default_idx].id.clone();

    populate_bin_summaries(
        &mut canon_bins,
        &canon_procs,
        &canon_fakes,
        &canon_signals,
        &variants[default_idx].bkg_eras,
        &variants[default_idx].signal_records,
    );

    // If default variant had zero signal entries in all bins, populate bin signal presence from
    // other variants so default_signal selection still picks a populated signal hypothesis.
    if canon_bins.iter().all(|b| b.signals.is_empty()) {
        for (vi, v) in variants.iter().enumerate() {
            if vi == default_idx {
                continue;
            }
            for (si, sig) in canon_signals.iter().enumerate() {
                for ei in 0..canon_n_eras {
                    let slot = si * canon_n_eras + ei;
                    if let Some(recs) = v.signal_records.get(slot) {
                        for rec in recs {
                            if let Some(b) = canon_bins.get_mut(rec.bin_idx as usize) {
                                *b.signals.entry(sig.key.clone()).or_insert(0.0) += rec.value;
                            }
                        }
                    }
                }
            }
        }
    }

    let merged_limits = if !merged_curves.is_empty() {
        Some(LimitsData {
            active_id: default_variant_id.clone(),
            curves: merged_curves,
        })
    } else if let Some(path) = fallback_limits {
        load_limits_file(path, &canon_signals)?
    } else {
        None
    };

    let first_meta = |f: fn(&Yields3dDataset) -> Option<String>| -> Option<String> {
        inputs.iter().find_map(|vi| f(&vi.dataset))
    };

    let file_title = meta
        .title
        .or_else(|| first_meta(|d| d.file_title.clone()));
    let file_subtitle = meta
        .subtitle
        .or_else(|| first_meta(|d| d.file_subtitle.clone()));
    let file_cms_label = meta
        .cms_label
        .or_else(|| first_meta(|d| d.file_cms_label.clone()));
    let file_lumi_label = meta
        .lumi_label
        .map(|s| format_spec_lumi(&s))
        .filter(|s| !s.is_empty())
        .or_else(|| first_meta(|d| d.file_lumi_label.clone()));
    let energy_label = meta
        .energy_label
        .or_else(|| first_meta(|d| d.energy_label.clone()));
    let file_sideband_label = meta
        .sideband_label
        .or_else(|| first_meta(|d| d.file_sideband_label.clone()));

    let default_bkg_eras = variants[default_idx].bkg_eras.clone();
    let default_sig_records = variants[default_idx].signal_records.clone();
    let default_bin_hists = variants[default_idx].bin_hists.clone();

    Ok(Yields3dDataset {
        eras: canon_eras,
        energy_label,
        file_title,
        file_subtitle,
        file_cms_label,
        file_lumi_label,
        file_sideband_label,
        has_raw,
        has_err,
        processes: canon_procs,
        fakes: canon_fakes,
        signals: canon_signals,
        bins: canon_bins,
        bkg_eras: default_bkg_eras,
        signal_records: default_sig_records,
        bin_hists: default_bin_hists,
        limits: merged_limits,
        default_variant: Some(default_variant_id),
        variants,
        has_data,
    })
}

fn resolve_rel_path(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

fn opt_nonempty_str(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

/// Load a multi-ID comparison dataset from a `--compare SPEC.json` file.
/// All relative paths inside `SPEC.json` are resolved relative to the spec file's parent directory.
pub fn load_compare_spec(spec_path: &Path, base_opts: &LoadOptions) -> Result<Yields3dDataset, String> {
    let text = std::fs::read_to_string(spec_path)
        .map_err(|e| format!("{}: {e}", spec_path.display()))?;
    let val: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{}: not valid JSON: {e}", spec_path.display()))?;
    let top = val
        .as_object()
        .ok_or_else(|| format!("{}: expected top-level JSON object", spec_path.display()))?;
    let base_dir = spec_path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let cms_label = ["cms_label", "experiment_label"]
        .iter()
        .find_map(|k| top.get(*k).and_then(Value::as_str))
        .map(|s| s.trim().to_string());

    let meta = CompareMeta {
        title: opt_nonempty_str(top, &["title"]),
        subtitle: opt_nonempty_str(top, &["subtitle"]),
        lumi_label: opt_nonempty_str(top, &["lumi_label", "lumi"]),
        energy_label: opt_nonempty_str(top, &["energy_label", "energy_tev"]),
        cms_label,
        sideband_label: opt_nonempty_str(top, &["sideband_label"]),
        default_variant: opt_nonempty_str(top, &["default_variant"]),
    };

    let vars_arr = top
        .get("variants")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{}: missing \"variants\" array", spec_path.display()))?;
    if vars_arr.is_empty() {
        return Err(format!("{}: \"variants\" array must not be empty", spec_path.display()));
    }

    let mut loaded: Vec<VariantInput> = Vec::with_capacity(vars_arr.len());
    for (idx, item) in vars_arr.iter().enumerate() {
        let vo = item.as_object().ok_or_else(|| {
            format!("{}: variants[{idx}] must be a JSON object", spec_path.display())
        })?;
        let vid = opt_nonempty_str(vo, &["id"]);
        let vlabel = opt_nonempty_str(vo, &["label"]);
        let vtitle = opt_nonempty_str(vo, &["title"]);
        let vcolor = opt_nonempty_str(vo, &["color"]);
        let hists_path = opt_nonempty_str(vo, &["hists"]).map(|p| resolve_rel_path(base_dir, &p));
        let limits_path =
            opt_nonempty_str(vo, &["limits"]).map(|p| resolve_rel_path(base_dir, &p));
        let procs_path = opt_nonempty_str(vo, &["processes"])
            .map(|p| resolve_rel_path(base_dir, &p))
            .or_else(|| base_opts.processes_file.clone());
        let bins_path = opt_nonempty_str(vo, &["bins"])
            .map(|p| resolve_rel_path(base_dir, &p))
            .or_else(|| base_opts.bins_file.clone());

        let ds = if let Some(html_rel) = opt_nonempty_str(vo, &["html"]) {
            let html_path = resolve_rel_path(base_dir, &html_rel);
            let html_text = std::fs::read_to_string(&html_path)
                .map_err(|e| format!("{}: {e}", html_path.display()))?;
            let payload = extract_html_payload_json(&html_text)
                .map_err(|e| format!("{}: {e}", html_path.display()))?;
            let stem = html_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("variant");
            let extracted =
                variant_inputs_from_payload_value(&payload, vlabel.as_deref().or(Some(stem)), stem)?;
            let mut d = extracted
                .into_iter()
                .next()
                .ok_or_else(|| format!("{}: no variant data extracted", html_path.display()))?
                .dataset;
            if let Some(lp) = &limits_path {
                d.limits = load_limits_file(lp, &d.signals)?;
            }
            d
        } else if let Some(eras_obj) = vo.get("eras").and_then(Value::as_object) {
            let mut era_files = Vec::with_capacity(eras_obj.len());
            for (era_name, pval) in eras_obj {
                let pstr = pval.as_str().ok_or_else(|| {
                    format!(
                        "{}: variants[{idx}].eras.{era_name} must be a path string",
                        spec_path.display()
                    )
                })?;
                era_files.push((era_name.clone(), resolve_rel_path(base_dir, pstr)));
            }
            let var_opts = LoadOptions {
                signal_patterns: base_opts.signal_patterns.clone(),
                processes_file: procs_path,
                bins_file: bins_path,
                hists_file: hists_path,
                limits_file: limits_path,
                era_files,
            };
            Yields3dDataset::load_with_options(None, &var_opts)?
        } else if let Some(yields_rel) = opt_nonempty_str(vo, &["yields"]) {
            let yields_path = resolve_rel_path(base_dir, &yields_rel);
            let var_opts = LoadOptions {
                signal_patterns: base_opts.signal_patterns.clone(),
                processes_file: procs_path,
                bins_file: bins_path,
                hists_file: hists_path,
                limits_file: limits_path,
                era_files: Vec::new(),
            };
            Yields3dDataset::load_with_options(Some(&yields_path), &var_opts)?
        } else {
            return Err(format!(
                "{}: variants[{idx}] must specify \"yields\", \"eras\", or \"html\"",
                spec_path.display()
            ));
        };

        let label = vlabel
            .or_else(|| vtitle.clone())
            .or_else(|| vid.clone())
            .or_else(|| ds.file_title.clone())
            .unwrap_or_else(|| format!("Variant {}", idx + 1));

        loaded.push(VariantInput {
            id: vid,
            label,
            title: vtitle,
            color: vcolor,
            dataset: ds,
        });
    }

    combine_variants(loaded, meta, base_opts.limits_file.as_deref())
}

/// Stitch two or more already-rendered `yields_3d.html` files directly into a multi-ID comparison
/// [`Yields3dDataset`] by extracting their embedded `hf3d-payload` JSON blocks.
pub fn load_stitched_html(
    inputs: &[(Option<String>, PathBuf)],
    base_opts: &LoadOptions,
) -> Result<Yields3dDataset, String> {
    if inputs.is_empty() {
        return Err("--stitch requires at least one HTML file".into());
    }
    let mut loaded: Vec<VariantInput> = Vec::with_capacity(inputs.len());
    for (opt_label, path) in inputs {
        let html = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let payload = extract_html_payload_json(&html)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("variant");
        let extracted =
            variant_inputs_from_payload_value(&payload, opt_label.as_deref(), stem)?;
        loaded.extend(extracted);
    }

    combine_variants(loaded, CompareMeta::default(), base_opts.limits_file.as_deref())
}
