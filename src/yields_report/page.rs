//! The HTML page: metadata, compressed streams, styles and scripts in one offline file.

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

use flate2::{write::GzEncoder, Compression};
use serde_json::{json, Map, Value};

use crate::render::canvas::base64_encode;

use super::contract::{find, Model, Part, Run, Signal, View, MODEL_COLORS};
use super::encode::{encode, signal_union, Streams};
use super::limits;

const LOADER: &str = include_str!("assets/loader.js");
const DATA: &str = include_str!("assets/data.js");
const VIEWER: &str = include_str!("assets/viewer.js");
const STYLE: &str = include_str!("assets/viewer.css");

/// The first entry of each list is the default.
const THEMES: [&str; 3] = ["cms_light", "paper", "slate"];
const MODES: [&str; 3] = ["table", "3d", "2d"];
const BACKGROUNDS: [&str; 2] = ["process", "source"];
/// One for every run that a page can hold.
pub const RUN_COLORS: [&str; 9] = [
    "#1F2937", "#0072B2", "#D55E00", "#009E73", "#7B2CBF", "#CC79A7", "#00AEC6", "#88A800",
    "#881414",
];

/// Choices from the command line; `None` keeps what the first run's `view` says.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Page heading; the run labels without it.
    pub title: Option<String>,
    /// `cms_light`, `paper` or `slate`
    pub theme: Option<String>,
    /// `table`, `3d` or `2d`
    pub mode: Option<String>,
    /// `process` or `source`
    pub background: Option<String>,
    /// (dimension key, value text)
    pub show: Vec<(String, String)>,
    pub rows: Option<String>,
    /// Dimension key or `compact`
    pub columns: Option<String>,
    pub signal: Option<String>,
    pub log_z: bool,
    pub match_z: bool,
    pub contour_open: bool,
}

impl Options {
    /// How the page opens: the first run's `view` with these options put in. `signal` becomes a
    /// position in the page's signal list ([`signal_union`]); with one run that is its own list.
    pub fn view(&self, runs: &[Run]) -> Result<View, String> {
        let first = &runs[0];
        for (name, choice, known) in [
            ("theme", &self.theme, &THEMES[..]),
            ("view", &self.mode, &MODES),
            ("background", &self.background, &BACKGROUNDS),
        ] {
            let known: Vec<String> = known.iter().map(|k| k.to_string()).collect();
            if let Some(choice) = choice {
                find(name, choice, known.iter()).map_err(about(name))?;
            }
        }
        if self.background.as_deref() == Some("source") && first.sources.is_empty() {
            return Err("--background source: these runs have no sources".into());
        }

        let mut view = first.view.clone();
        // An option that takes the dimension of the other side swaps the two.
        if let Some(key) = &self.rows {
            let rows = first.dimension(key).map_err(about("rows"))?;
            if view.columns == Some(rows) {
                view.columns = Some(view.rows);
            }
            view.rows = rows;
        }
        match self.columns.as_deref() {
            None => {}
            Some("compact") => view.columns = None,
            Some(key) => {
                let columns = first.dimension(key).map_err(about("columns"))?;
                if columns == view.rows {
                    let mut others = (0..first.dimensions.len()).filter(|&d| d != columns);
                    let other = view.columns.or_else(|| others.next());
                    let other = other.filter(|_| self.rows.is_none());
                    view.rows =
                        other.ok_or(format!("--columns {key}: the rows show it already"))?;
                }
                view.columns = Some(columns);
            }
        }
        if !self.show.is_empty() {
            view.start = first.select(&self.show).map_err(about("show"))?;
        }
        if let Some(key) = &self.signal {
            let signals = signal_union(runs).into_iter();
            let keys = signals.map(|(r, s)| &runs[r].signals[s].key);
            view.signal = Some(find("signal", key, keys).map_err(about("signal"))?);
        }
        Ok(view)
    }
}

/// Puts the name of an option in front of an error.
fn about(option: &str) -> impl Fn(String) -> String + '_ {
    move |error| format!("--{option}: {error}")
}

/// The page for `runs`, which [`super::stack::check`] has accepted.
pub fn page(runs: &[Run], options: &Options) -> Result<String, String> {
    let view = options.view(runs)?;
    let streams = encode(runs)?;
    let labels: Vec<&str> = runs.iter().map(|run| run.label.as_str()).collect();
    let title = options.title.clone().unwrap_or(labels.join(" vs "));
    let theme = options.theme.as_deref().unwrap_or(THEMES[0]);
    let meta = metadata(runs, &streams, &title, options, &view).to_string();

    // What gets compressed, and its place in the data block: the run, if it belongs to one, and the
    // name. Empty streams are written too, because a missing one tells the page that it is damaged.
    let mut parts: Vec<(Option<usize>, &str, &[u8])> = vec![
        (None, "css", STYLE.as_bytes()),
        (None, "data", DATA.as_bytes()),
        (None, "viewer", VIEWER.as_bytes()),
        (None, "meta", meta.as_bytes()),
    ];
    for (r, run) in streams.iter().enumerate() {
        let streams = run.parts.iter();
        parts.extend(streams.map(|(name, bytes)| (Some(r), *name, &bytes[..])));
    }
    let mut page = json!({"runs": vec![json!({}); runs.len()]});
    for (run, name, text) in pack(parts) {
        let block = match run {
            Some(r) => &mut page["runs"][r],
            None => &mut page,
        };
        block[name] = text.into();
    }

    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    // The loader stands before the data, so that it still runs and says so when the file was cut off.
    Ok(format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} — Yields report</title>
</head>
<body class="yr-page" data-theme="{theme}">
<div class="yr-page-wrap"><div class="yr-root" data-theme="{theme}"><p class="yr-boot">Loading the yields report …</p><noscript>This page needs JavaScript.</noscript></div></div>
<script>
{LOADER}</script>
<script type="application/json" id="hep-fig-page">{page}</script>
</body>
</html>
"#
    ))
}

/// Everything of the page but the packed streams, as `assets/data.js` reads it.
fn metadata(
    runs: &[Run],
    streams: &[Streams],
    title: &str,
    options: &Options,
    view: &View,
) -> Value {
    let first = &runs[0];
    let signals = signal_union(runs).into_iter();
    let signals = signals.map(|(r, s)| (&runs[r], &runs[r].signals[s]));
    let signals: Vec<(&Run, &Signal)> = signals.collect();
    let models = model_union(runs);
    let model_of = |(run, signal): &(&Run, &Signal)| {
        let key = &run.models[signal.model].key;
        models.iter().position(|m| m.key == *key)
    };
    let dimension = |d: usize| &first.dimensions[d].key;
    let at = |d: usize| {
        let values = first.bins.iter().map(|bin| bin.at[d]);
        let values = values.map(|value| value.map_or(-1, |v| v as i64));
        (dimension(d).clone(), values.collect::<Value>())
    };
    let start = |&(d, value): &(usize, usize)| {
        let value = &first.dimensions[d].values[value];
        (dimension(d).clone(), json!(value))
    };
    let run_entry = |(r, run): (usize, &Run)| {
        let own: HashSet<&String> = run.signals.iter().map(|s| &s.key).collect();
        let missing = (0..signals.len()).filter(|&s| !own.contains(&signals[s].1.key));
        let mut entry = run_metadata(run, &streams[r], runs.len() == 1);
        entry["color"] = json!(RUN_COLORS[r % RUN_COLORS.len()]);
        entry["missing"] = missing.collect();
        entry
    };
    json!({
        "format": 2,
        "made_by": concat!("hep-fig ", env!("CARGO_PKG_VERSION")),
        "title": title,
        "control_label": first.control_label,
        "processes": first.processes.iter().map(part).collect::<Value>(),
        "sources": first.sources.iter().map(part).collect::<Value>(),
        "models": models.iter().map(|m| json!({
            "key": m.key, "label": m.label, "color": m.color,
            "x_title": m.x_title, "y_title": m.y_title,
            "x_range": m.x_range, "y_range": m.y_range,
        })).collect::<Value>(),
        "signals": {
            "key": signals.iter().map(|(_, s)| s.key.as_str()).collect::<Value>(),
            "model": signals.iter().map(model_of).collect::<Vec<_>>(),
            "x": signals.iter().map(|(_, s)| s.x).collect::<Vec<_>>(),
            "y": signals.iter().map(|(_, s)| s.y).collect::<Vec<_>>(),
            "label": signals.iter().map(|(_, s)| s.label.as_str()).collect::<Value>(),
        },
        "dimensions": first.dimensions.iter().map(|d| json!({
            "key": d.key, "label": d.label, "short": d.short, "unit": d.unit,
            "values": d.values, "ranges": d.ranges,
        })).collect::<Value>(),
        "bins": {
            "key": first.bins.iter().map(|b| b.key.as_str()).collect::<Value>(),
            "control": first.bins.iter().map(|b| u8::from(b.control)).collect::<Value>(),
            "object": first.bins.iter().map(|b| b.object.as_deref()).collect::<Vec<_>>(),
            "at": (0..first.dimensions.len()).map(at).collect::<Value>(),
        },
        "view": {
            "split": view.split.iter().map(|&d| dimension(d).as_str()).collect::<Value>(),
            "rows": dimension(view.rows),
            "columns": view.columns.map_or("compact", |d| dimension(d)),
            "start": view.start.iter().map(start).collect::<Value>(),
            "signal": view.signal.map(|s| &signals[s].1.key),
            "mode": options.mode.as_deref().unwrap_or(MODES[0]),
            "background": options.background.as_deref().unwrap_or(BACKGROUNDS[0]),
            "theme": options.theme.as_deref().unwrap_or(THEMES[0]),
            "log_z": options.log_z,
            "match_z": options.match_z,
            "contour_open": options.contour_open,
        },
        "runs": runs.iter().enumerate().map(run_entry).collect::<Value>(),
    })
}

/// The models of all runs, in order of first appearance.
fn model_union(runs: &[Run]) -> Vec<Model> {
    let default = |place: usize| MODEL_COLORS[place % MODEL_COLORS.len()];
    let mut models: Vec<Model> = Vec::new();
    for run in runs {
        for (i, model) in run.models.iter().enumerate() {
            if models.iter().any(|m| m.key == model.key) {
                continue;
            }
            let mut model = model.clone();
            // Default colours are counted in this list, or two models could look the same.
            if model.color == default(i) {
                model.color = default(models.len()).into();
            }
            models.push(model);
        }
    }
    models
}

fn part(part: &Part) -> Value {
    let mut entry = json!({"key": part.key, "label": part.label, "color": part.color});
    if part.fake {
        entry["fake"] = json!(true);
    }
    entry
}

/// `alone`: the page has no other run. Only then it shows the reference contours.
fn run_metadata(run: &Run, streams: &Streams, alone: bool) -> Value {
    let b = &run.background;
    let mut background = json!({
        "era": b.era, "bin": b.bin, "process": b.process, "value": b.value,
    });
    if !run.sources.is_empty() {
        background["source"] = json!(b.source);
    }
    if let Some(raw) = &b.raw {
        background["raw"] = json!(raw);
    }
    if let Some(error) = &b.error {
        background["error"] = json!(error);
    }
    let shown = run.limits.iter().filter(|_| alone);
    let references = shown.flat_map(|limits| &limits.references);
    json!({
        "label": run.label,
        "experiment": run.experiment,
        "status": run.status,
        "eras": run.eras.iter().map(|e| json!({
            "key": e.key, "label": e.label, "lumi_fb": e.lumi_fb, "energy_tev": e.energy_tev,
        })).collect::<Value>(),
        "has_raw": b.raw.is_some(),
        "has_error": b.error.is_some(),
        "background": background,
        "signal": streams.signal.as_ref().map(|header| json!({
            "base": header.base, "e1": header.e1, "p0": header.p0,
        })),
        "hists": run.hists.as_ref().map(|hists| json!({
            "variables": hists.variables.iter().map(|v| json!({
                "key": v.key, "label": v.label, "unit": v.unit, "object": v.object,
                "edges": v.edges,
                "lines": v.lines.iter().map(|line| json!({
                    "x": line.x, "label": line.label, "color": line.color,
                    "hide_for": line.hide_for,
                })).collect::<Value>(),
            })).collect::<Value>(),
            "same_as": streams.same_as,
        })),
        "limits": run.limits.as_ref().map(|limits| limit_points(&limits.points, &limits.contour)),
        "references": references.map(|r| json!({
            "label": r.label, "color": r.color, "limits": limit_points(&r.points, &BTreeMap::new()),
        })).collect::<Value>(),
        "provenance": run.provenance,
        "files": run.files.iter().map(|file| json!({
            "name": file.name, "sha256": file.sha256,
        })).collect::<Value>(),
    })
}

/// The limit points of every model with the lines of r = 1: those of the file, or else lines through the points.
fn limit_points(
    points: &BTreeMap<String, Vec<[f64; 3]>>,
    contour: &BTreeMap<String, Vec<Vec<[f64; 2]>>>,
) -> Value {
    let filled = points.iter().filter(|(_, points)| !points.is_empty());
    let entry = |(model, points): (&String, &Vec<[f64; 3]>)| {
        let column = |i: usize| points.iter().map(|p| p[i]).collect::<Value>();
        let given = contour.get(model).cloned();
        let lines = given.unwrap_or_else(|| limits::lines(points));
        let entry = json!({"x": column(0), "y": column(1), "r": column(2), "lines": lines});
        (model.clone(), entry)
    };
    json!(filled.map(entry).collect::<Map<_, _>>())
}

/// Gzips every part and writes it as base64, on several threads. The result has no fixed order.
fn pack<'a>(
    mut parts: Vec<(Option<usize>, &'a str, &[u8])>,
) -> Vec<(Option<usize>, &'a str, String)> {
    // The longest first, so that no thread is left alone with a long one at the end.
    parts.sort_by_key(|part| std::cmp::Reverse(part.2.len()));
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(&(run, name, bytes)) = parts.get(next.fetch_add(1, Ordering::Relaxed)) {
            done.push((run, name, base64_encode(&gzip(bytes))));
        }
        done
    };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|scope| {
        let workers = (0..cores.min(6)).map(|_| scope.spawn(work));
        let workers: Vec<_> = workers.collect();
        let done = workers.into_iter().map(|worker| worker.join().unwrap());
        done.flatten().collect()
    })
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    // Level 8 packs these streams tighter than level 9.
    let mut out = GzEncoder::new(Vec::new(), Compression::new(8));
    let packed = out.write_all(bytes).and_then(|()| out.finish());
    packed.expect("writing to memory cannot fail")
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::path::Path;

    use super::super::contract::{read, Reference};
    use super::*;

    /// Two runs. The second one has four signals more.
    fn examples() -> [Run; 2] {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/examples/inputs");
        ["current", "tight"].map(|run| read(&folder.join("yields_report").join(run)).unwrap())
    }

    /// The data block of a page.
    fn block(page: &str) -> Value {
        let (_, rest) = page.split_once(r#"id="hep-fig-page">"#).unwrap();
        serde_json::from_str(rest.split_once("</script>").unwrap().0).unwrap()
    }

    fn unpack(text: &Value) -> String {
        const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let text = text.as_str().unwrap().trim_end_matches('=').as_bytes();
        let mut bytes = Vec::new();
        for four in text.chunks(4) {
            let place = |letter| LETTERS.iter().position(|l| l == letter).unwrap();
            let bits = four
                .iter()
                .fold(0, |bits, letter| bits << 6 | place(letter));
            let bits = (bits << (6 * (4 - four.len()))) as u32;
            bytes.extend(&bits.to_be_bytes()[1..four.len()]);
        }
        let mut text = String::new();
        let mut unzip = flate2::read::GzDecoder::new(&bytes[..]);
        unzip.read_to_string(&mut text).unwrap();
        text
    }

    fn meta(runs: &[Run], options: &Options) -> Value {
        serde_json::from_str(&unpack(&block(&page(runs, options).unwrap())["meta"])).unwrap()
    }

    #[test]
    fn a_page_is_one_file_that_unpacks_itself() {
        let runs = examples();
        let options = Options {
            title: Some("A < B & </title><script>".into()),
            theme: Some("slate".into()),
            ..Options::default()
        };
        let text = page(&runs, &options).unwrap();
        assert_eq!(text, page(&runs, &options).unwrap());
        assert!(
            text.contains("<title>A &lt; B &amp; &lt;/title>&lt;script> — Yields report</title>")
        );
        assert!(text.contains(r#"<div class="yr-root" data-theme="slate">"#));
        assert!(LOADER.contains(r#"querySelector(".yr-root")"#));
        // The data block and the loader are the only scripts, and neither ends early.
        assert_eq!(text.matches("<script").count(), 2);
        assert_eq!(text.matches("</script").count(), 2);
        assert!(text.find(LOADER) < text.find(r#"id="hep-fig-page""#));

        let block = block(&text);
        for (name, asset) in [("css", STYLE), ("data", DATA), ("viewer", VIEWER)] {
            assert_eq!(unpack(&block[name]), asset);
        }
        let streams = |r: usize| block["runs"][r].as_object().unwrap();
        assert!(streams(0).contains_key("occ") && streams(1).contains_key("hc"));
        assert!(
            streams(0).contains_key("xi"),
            "a missing stream means damage"
        );
        assert_eq!(meta(&runs, &options)["title"], "A < B & </title><script>");
    }

    #[test]
    fn runs_share_one_list_of_signals() {
        let runs = examples();
        let meta = meta(&runs, &Options::default());
        assert_eq!(meta["title"], "Current ID vs Tight ID");
        let keys = meta["signals"]["key"].as_array().unwrap();
        assert_eq!(keys.len(), 16);
        for (key, signal) in keys.iter().zip(&runs[0].signals) {
            assert_eq!(*key, signal.key);
        }
        assert_eq!(keys[12], "slepton_250_5");
        assert_eq!(meta["signals"]["model"][12], 0);
        assert_eq!(meta["signals"]["x"][12], 250.0);
        assert_eq!(meta["runs"][0]["missing"], json!([12, 13, 14, 15]));
        assert_eq!(meta["runs"][1]["missing"], json!([]));
        let colors: HashSet<&str> = RUN_COLORS.into();
        assert_eq!(colors.len(), RUN_COLORS.len());
        assert_eq!(meta["runs"][1]["color"], RUN_COLORS[1]);
        assert_eq!(meta["runs"][1]["hists"]["same_as"], json!([0]));
    }

    #[test]
    fn every_model_has_its_own_colour() {
        let mut runs = examples();
        // A default colour, that of the first place, in a run that comes later.
        runs[1].models[0].key = "other".into();
        let models = model_union(&runs);
        let keys: Vec<&str> = models.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(keys, ["slepton", "wino", "other"]);
        assert_eq!(models[2].color, MODEL_COLORS[2]);
        runs[1].models[0].color = "#123456".into();
        assert_eq!(model_union(&runs)[2].color, "#123456");
    }

    #[test]
    fn bins_and_view_are_named_by_key() {
        let [run, _] = examples();
        let meta = meta(std::slice::from_ref(&run), &Options::default());
        let met = &meta["dimensions"][2];
        assert_eq!(met["values"][5], "300–∞");
        assert_eq!(met["ranges"][5], json!([300.0, null]));
        for (b, bin) in run.bins.iter().enumerate() {
            assert_eq!(meta["bins"]["key"][b], bin.key);
            assert_eq!(meta["bins"]["at"]["met"][b], json!(bin.at[2]));
        }
        let view = &meta["view"];
        assert_eq!(view["split"], json!(["region"]));
        assert_eq!(view["start"], json!({"region": "2ℓ"}));
        assert_eq!([&view["rows"], &view["columns"]], ["flavour", "met"]);
        assert_eq!([&view["mode"], &view["theme"]], ["table", "cms_light"]);
        assert_eq!(view["signal"], "slepton_150_20");
    }

    #[test]
    fn columns_that_a_run_lacks_are_left_out() {
        let [mut run, _] = examples();
        run.background.raw = None;
        run.background.error = None;
        run.background.source.clear();
        run.sources.clear();
        run.signals.clear();
        run.view.signal = None;
        run.hists = None;
        run.limits = None;
        let meta = meta(&[run], &Options::default());
        let run = &meta["runs"][0];
        let columns: Vec<_> = run["background"].as_object().unwrap().keys().collect();
        assert_eq!(columns, ["bin", "era", "process", "value"]);
        assert_eq!([&run["has_raw"], &run["has_error"]], [false, false]);
        for key in ["signal", "hists", "limits"] {
            assert!(run[key].is_null(), "{key}");
        }
    }

    #[test]
    fn a_limit_keeps_all_its_digits() {
        // Cut to 1.025, a browser would show it as 1.02.
        let [mut run, _] = examples();
        let points = &mut run.limits.as_mut().unwrap().points;
        points.get_mut("slepton").unwrap()[0][2] = 1.025009;
        let page = meta(&[run], &Options::default());
        assert_eq!(page["runs"][0]["limits"]["slepton"]["r"][0], 1.025009);
    }

    #[test]
    fn the_contour_of_the_file_replaces_the_own_one() {
        let [mut run, _] = examples();
        let given = vec![
            vec![[150.0, 10.0], [171.5, 20.0]],
            vec![[90.0, 5.0], [95.0, 6.0]],
        ];
        let own = meta(&[run.clone()], &Options::default());
        let limits = run.limits.as_mut().unwrap();
        limits.contour = BTreeMap::from([("slepton".to_string(), given.clone())]);
        let page = meta(&[run.clone()], &Options::default());
        let drawn = &page["runs"][0]["limits"]["slepton"];
        assert_eq!(drawn["lines"], json!(given));
        assert_ne!(drawn["lines"], own["runs"][0]["limits"]["slepton"]["lines"]);
        assert_eq!(drawn["r"], own["runs"][0]["limits"]["slepton"]["r"]);
        // Worked out, and nothing found: then nothing is drawn.
        run.limits
            .as_mut()
            .unwrap()
            .contour
            .insert("slepton".into(), Vec::new());
        let page = meta(&[run], &Options::default());
        assert_eq!(page["runs"][0]["limits"]["slepton"]["lines"], json!([]));
    }

    #[test]
    fn references_need_a_page_with_one_run() {
        let mut runs = examples();
        let limits = runs[0].limits.as_mut().unwrap();
        limits.references = vec![Reference {
            label: "Published".into(),
            color: "#64748B".into(),
            points: limits.points.clone(),
        }];
        let alone = meta(&runs[..1], &Options::default());
        let run = &alone["runs"][0];
        assert_eq!(run["references"][0]["label"], "Published");
        assert_eq!(run["references"][0]["limits"], run["limits"]);
        let lines = run["limits"]["slepton"]["lines"].as_array().unwrap();
        assert!(!lines.is_empty());
        let both = meta(&runs, &Options::default());
        assert_eq!(both["runs"][0]["references"], json!([]));
        assert_eq!(both["runs"][0]["limits"], run["limits"]);
    }

    #[test]
    fn rows_and_columns_never_show_the_same() {
        let [mut run, _] = examples();
        let mut opens = |old: Option<usize>, rows: &str, columns: &str| {
            let given = |key: &str| Some(key.to_string()).filter(|key| !key.is_empty());
            let options = Options {
                rows: given(rows),
                columns: given(columns),
                ..Options::default()
            };
            run.view.columns = old;
            let view = options.view(std::slice::from_ref(&run))?;
            Ok((view.rows, view.columns))
        };
        // The dimensions are region, flavour and met. The file asks for flavour by met.
        let met = Some(2);
        assert_eq!(opens(met, "", ""), Ok((1, Some(2))));
        assert_eq!(opens(met, "region", ""), Ok((0, Some(2))));
        assert_eq!(opens(met, "met", ""), Ok((2, Some(1))));
        assert_eq!(opens(met, "", "flavour"), Ok((2, Some(1))));
        assert_eq!(opens(met, "met", "compact"), Ok((2, None)));
        assert_eq!(opens(None, "", "flavour"), Ok((0, Some(1))));
        let refused = "--columns met: the rows show it already".to_string();
        assert_eq!(opens(met, "met", "met"), Err(refused));
        let error: String = opens(met, "mass", "").unwrap_err();
        assert!(error.starts_with("--rows: ") && error.contains("region, flavour, met"));
    }

    #[test]
    fn a_page_starts_with_the_chosen_bins_and_signal() {
        let runs = examples();
        let start = |dimension: &str, value: &str| {
            let show = vec![(dimension.into(), value.into())];
            let options = Options {
                show,
                ..Options::default()
            };
            options.view(&runs).map(|view| view.start)
        };
        assert_eq!(Options::default().view(&runs).unwrap().start, [(0, 0)]);
        assert_eq!(start("met", "300-inf"), Ok(vec![(2, 5)]));
        let error = start("region", "4ℓ").unwrap_err();
        assert!(error.starts_with("--show: ") && error.contains("2ℓ, 3ℓ"));

        let signal = |runs: &[Run], key: &str| {
            let options = Options {
                signal: Some(key.into()),
                ..Options::default()
            };
            options.view(runs).map(|view| view.signal)
        };
        // Only the second run has this one.
        assert_eq!(signal(&runs, "wino_250_20"), Ok(Some(15)));
        let error = signal(&runs[..1], "wino_250_20").unwrap_err();
        assert!(error.starts_with("--signal: ") && error.contains("wino_200_20"));
    }

    #[test]
    fn choices_outside_the_lists_are_refused() {
        let [mut run, _] = examples();
        let check = |run: &Run, [theme, mode, background]: [&str; 3]| {
            let options = Options {
                theme: Some(theme.into()),
                mode: Some(mode.into()),
                background: Some(background.into()),
                ..Options::default()
            };
            options.view(std::slice::from_ref(run)).map(|_| ())
        };
        assert_eq!(check(&run, ["paper", "3d", "source"]), Ok(()));
        for (choices, known) in [
            (["dark", "3d", "source"], "cms_light, paper, slate"),
            (["paper", "4d", "source"], "table, 3d, 2d"),
            (["paper", "3d", "bin"], "process, source"),
        ] {
            let error = check(&run, choices).unwrap_err();
            assert!(error.contains(known), "{error}");
        }
        run.sources.clear();
        assert!(check(&run, ["paper", "3d", "source"]).is_err());
    }
}
