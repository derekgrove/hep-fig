//! The input of the yields report: one folder per run with `yields.json`, and optionally `hists.json` and `limits.json`
//! (each may be gzipped, `.json.gz`). [`read`] checks everything, so the rest of the module can trust every position.
//!
//! Structs with `Deserialize` are parts of the files: their fields are the keys, and `Option` or `default` marks what
//! may be left out. Labels and colours that were left out are filled in. For `remote = "Self"` see [`Object`].

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Display};
use std::io::Read;
use std::marker::PhantomData;
use std::path::Path;

use serde::de::{DeserializeOwned, Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Stop with this message.
macro_rules! bail {
    ($($message:tt)*) => { return Err(format!($($message)*)) };
}

/// One finished run. All positions (`era`, `bin`, `process`, ...) point into the lists of this struct.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub label: String,
    /// Bold part of the stamp on figures, e.g. `CMS`; no stamp without it.
    pub experiment: Option<String>,
    /// Italic part of the stamp, e.g. `Simulation`.
    pub status: Option<String>,
    pub control_label: String,
    pub eras: Vec<Era>,
    /// First split of the background; at least one entry.
    pub processes: Vec<Part>,
    /// Second split of the background (where the leptons come from, ...); empty when the run has none.
    pub sources: Vec<Part>,
    pub models: Vec<Model>,
    pub signals: Vec<Signal>,
    pub dimensions: Vec<Dimension>,
    pub bins: Vec<Bin>,
    pub view: View,
    pub background: Background,
    pub signal: SignalYields,
    pub hists: Option<Hists>,
    pub limits: Option<Limits>,
    /// Free text and numbers about how the run was made, shown under "About".
    pub provenance: BTreeMap<String, Value>,
    pub files: Vec<File>,
    /// What the user should know, though it is no error.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
pub struct Era {
    pub key: String,
    pub label: String,
    pub lumi_fb: Option<f64>,
    pub energy_tev: Option<f64>,
}

/// A process or a source.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
pub struct Part {
    pub key: String,
    pub label: String,
    /// `#RRGGBB`
    pub color: String,
    /// Only for sources: counts towards the fake yield.
    pub fake: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
pub struct Model {
    pub key: String,
    pub label: String,
    pub color: String,
    pub x_title: String,
    pub y_title: String,
    pub x_range: Option<[f64; 2]>,
    pub y_range: Option<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub key: String,
    pub model: usize,
    /// Both or neither.
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub label: String,
}

/// A bin edge pair; `None` is an open end.
pub type Range = [Option<f64>; 2];

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
pub struct Dimension {
    pub key: String,
    pub label: String,
    pub short: String,
    pub unit: Option<String>,
    /// The distinct values as display text: ranges by number, text in the order of first appearance.
    #[serde(skip)]
    pub values: Vec<String>,
    #[serde(skip)]
    pub ranges: Option<Vec<Range>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bin {
    pub key: String,
    pub control: bool,
    /// What the in-bin distributions count in this bin, e.g. `e±`.
    pub object: Option<String>,
    /// Per dimension the position in its `values`; `None` when the bin does not cut on it.
    pub at: Vec<Option<usize>>,
}

/// How the page opens.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// Up to two dimensions the page steps through, e.g. region and tier.
    pub split: Vec<usize>,
    pub rows: usize,
    /// `None`: compact grid.
    pub columns: Option<usize>,
    /// (dimension, value) to start with.
    pub start: Vec<(usize, usize)>,
    pub signal: Option<usize>,
}

/// Background yields, one row per filled (era, bin, process, source).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Background {
    pub era: Vec<u32>,
    pub bin: Vec<u32>,
    pub process: Vec<u32>,
    /// Empty when the run has no sources.
    #[serde(default)]
    pub source: Vec<u32>,
    pub raw: Option<Vec<u32>>,
    pub value: Vec<f64>,
    pub error: Option<Vec<f64>>,
}

/// Signal yields, one row per filled (era, bin, signal).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct SignalYields {
    pub era: Vec<u32>,
    pub bin: Vec<u32>,
    pub signal: Vec<u32>,
    pub raw: Option<Vec<u32>>,
    pub value: Vec<f64>,
    pub error: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Default)]
pub struct Hists {
    pub variables: Vec<Variable>,
}

/// One in-bin distribution. Slot 0 is the underflow, slot `edges.len()` the overflow.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Variable {
    pub key: String,
    #[serde(default)]
    pub label: String,
    pub unit: Option<String>,
    /// Generic word for what is counted, used where the bin names no `object`.
    pub object: Option<String>,
    pub edges: Vec<f64>,
    #[serde(default)]
    pub lines: Vec<Line>,
    pub background: BackgroundHists,
    #[serde(default)]
    pub signal: SignalHists,
}

/// A vertical marker line.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Line {
    pub x: f64,
    pub label: Option<String>,
    #[serde(default)]
    pub color: String,
    /// Bin objects for which the line is left out.
    #[serde(default)]
    pub hide_for: Vec<String>,
}

/// Background histograms of one variable, one row per filled slot.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct BackgroundHists {
    pub era: Vec<u32>,
    pub bin: Vec<u32>,
    pub process: Vec<u32>,
    /// Empty when the run has no sources.
    #[serde(default)]
    pub source: Vec<u32>,
    pub slot: Vec<u32>,
    pub value: Vec<f64>,
}

/// Signal histograms of one variable, summed over all eras.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct SignalHists {
    pub bin: Vec<u32>,
    pub signal: Vec<u32>,
    pub slot: Vec<u32>,
    pub value: Vec<f64>,
}

/// Expected 95% CL limits: per model key the points `[x, y, r]`.
#[derive(Debug, Clone, Default)]
pub struct Limits {
    pub points: BTreeMap<String, Vec<[f64; 3]>>,
    /// Lines `[x, y]` that the file gives for a model. The page draws them instead of its own.
    pub contour: BTreeMap<String, Vec<Vec<[f64; 2]>>>,
    pub references: Vec<Reference>,
}

/// A published or older result, drawn dashed on single-run pages.
#[derive(Debug, Clone, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Reference {
    pub label: String,
    #[serde(default)]
    pub color: String,
    #[serde(deserialize_with = "by_key")]
    pub points: BTreeMap<String, Vec<[f64; 3]>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub name: String,
    pub sha256: String,
}

// ---------------------------------------------------------------- the files, where they differ from the types above

#[derive(Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
struct YieldsFile {
    schema: Option<String>,
    version: Option<String>,
    label: String,
    experiment: Option<String>,
    status: Option<String>,
    eras: Vec<Era>,
    processes: Vec<Part>,
    #[serde(default)]
    sources: Vec<Part>,
    models: Option<Vec<Model>>,
    signals: Option<Vec<SignalEntry>>,
    dimensions: Vec<Dimension>,
    bins: Vec<BinEntry>,
    control_label: Option<String>,
    background: Background,
    signal: Option<SignalYields>,
    #[serde(default)]
    view: ViewEntry,
    #[serde(default, deserialize_with = "by_key")]
    provenance: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
struct SignalEntry {
    key: String,
    model: String,
    x: Option<f64>,
    y: Option<f64>,
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
struct BinEntry {
    key: String,
    /// By dimension key.
    #[serde(deserialize_with = "by_key")]
    at: BTreeMap<String, Cut>,
    #[serde(default)]
    control: bool,
    object: Option<String>,
}

/// What a bin takes of a dimension.
#[derive(PartialEq, Deserialize)]
#[serde(untagged, expecting = "needs a text or a range [low, high]")]
enum Cut {
    Text(String),
    Range(Range),
}

#[derive(Default, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
struct ViewEntry {
    split: Vec<String>,
    rows: Option<String>,
    columns: Option<String>,
    #[serde(deserialize_with = "by_key")]
    start: BTreeMap<String, Cut>,
    signal: Option<String>,
}

#[derive(Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
struct HistsFile {
    schema: Option<String>,
    version: Option<String>,
    eras: Vec<String>,
    bins: Vec<String>,
    processes: Vec<String>,
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    signals: Vec<String>,
    variables: Vec<Variable>,
}

#[derive(Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
struct LimitsFile {
    schema: Option<String>,
    version: Option<String>,
    #[serde(deserialize_with = "by_key")]
    points: BTreeMap<String, Vec<[f64; 3]>>,
    #[serde(default, deserialize_with = "by_key")]
    contour: BTreeMap<String, Vec<Vec<[f64; 2]>>>,
    #[serde(default)]
    references: Vec<Reference>,
    #[serde(default, rename = "provenance", deserialize_with = "by_key")]
    _provenance: BTreeMap<String, Value>,
}

/// What every file starts with, whatever else is in it.
#[derive(Deserialize)]
#[serde(remote = "Self")]
struct Head {
    schema: Option<String>,
    version: Option<String>,
}

// ---------------------------------------------------------------- objects

/// A derived `Deserialize` also takes a list for a struct and goes by position, so mixed-up columns would go
/// unnoticed. With `remote = "Self"` the derived reader is only a function of the type, and this puts it behind a
/// file that has nothing but objects for structs.
macro_rules! from_objects {
    ($($part:ident)*) => {$(
        impl<'de> Deserialize<'de> for $part {
            fn deserialize<D: Deserializer<'de>>(file: D) -> Result<Self, D::Error> {
                $part::deserialize(Object(file))
            }
        }
    )*};
}
from_objects! {
    Era Part Model Dimension Background SignalYields Variable BackgroundHists SignalHists Line Reference
    YieldsFile SignalEntry BinEntry ViewEntry HistsFile LimitsFile Head
}

struct Object<D>(D);

impl<'de, D: Deserializer<'de>> Deserializer<'de> for Object<D> {
    type Error = D::Error;
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, D::Error> {
        self.0.deserialize_map(visitor)
    }
    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes byte_buf option unit unit_struct
        newtype_struct seq tuple tuple_struct map struct enum identifier ignored_any
    }
}

/// Reads an object with free keys. The map of the standard library would keep the last of two equal keys.
fn by_key<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    file: D,
) -> Result<BTreeMap<String, T>, D::Error> {
    struct Entries<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
        type Value = BTreeMap<String, T>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut file: A) -> Result<Self::Value, A::Error> {
            let mut entries = BTreeMap::new();
            while let Some((key, value)) = file.next_entry::<String, T>()? {
                if entries.contains_key(&key) {
                    return Err(A::Error::custom(format!("duplicate field `{key}`")));
                }
                entries.insert(key, value);
            }
            Ok(entries)
        }
    }
    file.deserialize_map(Entries(PhantomData))
}

// ---------------------------------------------------------------- reading

/// Name of a file and the `schema` it must give.
type Kind = (&'static str, &'static str);
const YIELDS: Kind = ("yields.json", "hep-fig/bin-yields");
const HISTS: Kind = ("hists.json", "hep-fig/bin-hists");
const LIMITS: Kind = ("limits.json", "hep-fig/limits");

/// Read and check the run in `folder`. An error names the file and the place in it.
pub fn read(folder: &Path) -> Result<Run, String> {
    read_parts(folder, true, true)
}

/// Like [`read`], but `hists.json` or `limits.json` can be left out; they are not even opened then.
pub fn read_parts(folder: &Path, hists: bool, limits: bool) -> Result<Run, String> {
    let name = folder.display();
    if !folder.exists() {
        bail!("{name}: no such folder");
    }
    if !folder.is_dir() {
        bail!("{name}: a run is a folder, not a file");
    }
    let (mut files, mut missing) = (Vec::new(), Vec::new());
    let Some((mut run, yields)) = load(folder, YIELDS, &mut files, run_of)? else {
        bail!("{name}: no yields.json or yields.json.gz here");
    };
    if hists {
        run.hists = load(folder, HISTS, &mut files, |file| hists_of(file, yields))?;
        missing.extend(run.hists.is_none().then_some(HISTS.0));
    }
    if limits {
        run.limits = load(folder, LIMITS, &mut files, |file| limits_of(file, &run))?;
        missing.extend(run.limits.is_none().then_some(LIMITS.0));
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    run.files = files;
    let notes = doubts(&run, folder, &missing).into_iter();
    run.notes = notes.map(|note| format!("{name}: {note}")).collect();
    Ok(run)
}

/// What is no error, but hardly meant.
fn doubts(run: &Run, folder: &Path, missing: &[&str]) -> Vec<String> {
    let mut notes = Vec::new();
    // There may be more limits than signals. But where no limit belongs to a signal, something is mixed up.
    for (model, points) in run.limits.iter().flat_map(|limits| &limits.points) {
        let of_model = |s: &&Signal| run.models[s.model].key == *model && s.x.is_some();
        let has_limit = |s: &Signal| {
            points
                .iter()
                .any(|p| (Some(p[0]), Some(p[1])) == (s.x, s.y))
        };
        let mut signals = run.signals.iter().filter(of_model).peekable();
        if !points.is_empty() && signals.peek().is_some() && !signals.any(has_limit) {
            let n = points.len();
            notes.push(format!(
                "none of the {n} limits of \"{model}\" is at the point of a signal; x and y must be those of yields.json"
            ));
        }
    }
    // One of the other files may be a misspelt hists.json.
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    let mut others: Vec<String> = names
        .filter(|name| {
            let name = name.trim_end_matches(".gz");
            name.ends_with(".json") && ![YIELDS.0, HISTS.0, LIMITS.0].contains(&name)
        })
        .collect();
    others.sort();
    if !missing.is_empty() && !others.is_empty() {
        let (missing, others) = (missing.join(" and "), others.join(", "));
        notes.push(format!("there is no {missing}; not read: {others}"));
    }
    notes
}

/// Read one file, plain or gzipped, and let `check` make a `T` of it. `None` without such a file.
fn load<F: DeserializeOwned, T>(
    folder: &Path,
    kind: Kind,
    files: &mut Vec<File>,
    check: impl FnOnce(F) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let mut names = vec![kind.0.to_string(), format!("{}.gz", kind.0)];
    // A link to nowhere counts too: then the run has this file, but it cannot be read.
    names.retain(|name| folder.join(name).symlink_metadata().is_ok());
    if names.len() == 2 {
        let name = folder.display();
        bail!(
            "{name}: {} and {} are both here; keep only one",
            names[0],
            names[1]
        );
    }
    let Some(name) = names.pop() else {
        return Ok(None);
    };
    let path = folder.join(&name);
    let in_file = |error: String| format!("{}: {error}", path.display());
    let mut text = std::fs::read(&path).map_err(|e| in_file(e.to_string()))?;
    let sha256 = format!("{:x}", Sha256::digest(&text));
    if text.starts_with(b"\x1f\x8b") {
        text = unpack(&text).map_err(in_file)?; // gzipped, whatever the name says
    }
    files.push(File { name, sha256 });
    let file = parse(&text, kind).map_err(in_file)?;
    drop(text);
    check(file).map(Some).map_err(in_file)
}

fn unpack(bytes: &[u8]) -> Result<Vec<u8>, String> {
    // The last four bytes hold the size of the text. One allocation of that size saves memory.
    let size = bytes.last_chunk().map_or(0, |b| u32::from_le_bytes(*b));
    let mut text = Vec::with_capacity((size as usize).min(50 * bytes.len()) + 1);
    match flate2::read::MultiGzDecoder::new(bytes).read_to_end(&mut text) {
        Ok(_) => Ok(text),
        Err(e) => bail!("cannot be unpacked ({e}); it is damaged or incomplete, write it again"),
    }
}

fn parse<F: DeserializeOwned>(text: &[u8], kind: Kind) -> Result<F, String> {
    serde_json::from_slice(text).or_else(|error| {
        // Another kind of file or version explains every other error, so that is said first.
        if let Ok(head) = serde_json::from_slice::<Head>(text) {
            check_kind(head.schema, head.version, kind)?;
        }
        Err(explain::<F>(text, error))
    })
}

fn check_kind(schema: Option<String>, version: Option<String>, kind: Kind) -> Result<(), String> {
    let wanted = kind.1;
    let Some(schema) = schema else {
        bail!("this is not a {wanted} file (no \"schema\"); see docs/yields_report.md");
    };
    if schema != wanted {
        bail!("\"schema\" is \"{schema}\", but must be \"{wanted}\" here");
    }
    let Some(version) = version else {
        bail!("\"version\" is missing; it must be \"1.0\"");
    };
    match version.split('.').next().map(str::parse) {
        Some(Ok(1)) => Ok(()),
        Some(Ok(2..)) => {
            bail!("version {version} is newer than this hep-fig understands (1.x); update hep-fig")
        }
        _ => bail!("\"version\" is \"{version}\", but must be \"1.0\""),
    }
}

/// Say in plain words what serde found wrong, and where. This parses the text again and is slow.
fn explain<F: DeserializeOwned>(text: &[u8], error: serde_json::Error) -> String {
    let marks: [&[u8]; 3] = [b"\xef\xbb\xbf", b"\xff\xfe", b"\xfe\xff"];
    if marks.iter().any(|mark| text.starts_with(mark)) {
        return "starts with a byte order mark; save it as plain UTF-8".into();
    }
    let parser = &mut serde_json::Deserializer::from_slice(text);
    let (place, error) = match serde_path_to_error::deserialize::<_, F>(parser) {
        Err(e) => (e.path().to_string(), e.into_inner()),
        Ok(_) => (String::new(), error), // the data are fine, but something follows them
    };
    let place = place.trim_end_matches(['.', '?']);
    let at = |place: &str| match place {
        "" => String::new(),
        _ => format!(" at {place}"),
    };
    let message = error.to_string();
    let message = message.rsplit_once(" at line ").map_or(&*message, |m| m.0);
    let mut quoted = message.split('`').skip(1).step_by(2);
    let name = quoted.next().unwrap_or_default();

    if error.is_eof() {
        return format!("the file ends in the middle{}; write it again", at(place));
    }
    if message.starts_with("unknown field") {
        let parent = place
            .strip_suffix(name)
            .unwrap_or(place)
            .trim_end_matches('.');
        let known = quoted.collect::<Vec<_>>().join(", ");
        return format!("unknown key \"{name}\"{} (known: {known})", at(parent));
    }
    if message.starts_with("missing field") {
        return format!("\"{name}\" is missing{}", at(place));
    }
    if message.starts_with("duplicate field") {
        return format!("\"{name}\" is given twice{}", at(place));
    }
    let place = if place.is_empty() { "the file" } else { place };
    if error.is_syntax() {
        let mut lines = text.split(|&b| b == b'\n');
        let line = lines
            .nth(error.line().saturating_sub(1))
            .unwrap_or_default();
        let at = error.column().saturating_sub(1).min(line.len());
        if line[at..].starts_with(b"NaN") || line[at..].starts_with(b"Infinity") {
            return format!("{place}: NaN and Infinity are not allowed; leave this row out");
        }
        let near = &line[at.saturating_sub(15)..line.len().min(at + 15)];
        let near = String::from_utf8_lossy(near).replace(char::is_control, " ");
        let message = match message {
            "trailing characters" if place != "the file" => "too many entries",
            _ => message,
        };
        let line = error.line();
        return format!("{place}: {message} in line {line}, near {near}");
    }
    let Some((found, wanted)) = message.rsplit_once(", expected ") else {
        return format!("{place}: {message}");
    };
    let mut found = match found.split_once(": ").map_or(found, |f| f.1) {
        "map" => "an object".into(),
        "sequence" => "a list".into(),
        found => found.replace('`', "").replace("invalid ", ""),
    };
    if let Some((end, _)) = found.char_indices().nth(40) {
        found.replace_range(end.., "…");
    }
    let wanted = match wanted {
        "f64" => "a number",
        "u32" => "a whole number from 0 to 4294967295",
        "a string" => "a text in quotes",
        "a boolean" => "true or false",
        "a sequence" => "a list",
        "an array of length 2" => "a range [low, high]",
        "an array of length 3" => "a point [x, y, r]",
        _ => "an object {…}",
    };
    format!("{place}: {found} is given, but {wanted} is needed")
}

// ---------------------------------------------------------------- yields.json

/// Colours of processes and sources that name none.
const COLORS: [&str; 10] = [
    "#4E79A7", "#F28E2B", "#E15759", "#76B7B2", "#59A14F", "#EDC948", "#B07AA1", "#FF9DA7",
    "#9C755F", "#BAB0AC",
];
pub(super) const MODEL_COLORS: [&str; 8] = [
    "#D94E28", "#7B2CBF", "#0F766E", "#1D4ED8", "#B45309", "#BE123C", "#0369A1", "#4D7C0F",
];
/// Marker lines and reference contours.
const GREY: &str = "#64748B";
/// Larger yields, errors and limits are mistakes, and the packed numbers of the page could not hold them.
const LARGEST: f64 = 1e30;

/// What `hists.json` has to match.
struct Yields {
    keys: Keys,
    /// Cells with background. The source does not count: every object in a histogram has its own,
    /// so an event with one fake lepton also fills prompt ones.
    background: Filled,
    /// Cells with signal in any era.
    signal: Filled,
}

fn run_of(mut file: YieldsFile) -> Result<(Run, Yields), String> {
    check_kind(file.schema, file.version, YIELDS)?;
    if file.label.trim().is_empty() {
        bail!("\"label\" is empty, but it names the run");
    }
    if [file.models.is_some(), file.signals.is_some()] != [file.signal.is_some(); 2] {
        bail!("\"models\", \"signals\" and \"signal\" come together, but one is missing");
    }
    let (models, signals) = (
        file.models.unwrap_or_default(),
        file.signals.unwrap_or_default(),
    );
    let keys = Keys::from([
        ("era", keys_of("eras", &file.eras, |e| &e.key)?),
        ("bin", keys_of("bins", &file.bins, |b| &b.key)?),
        (
            "process",
            keys_of("processes", &file.processes, |p| &p.key)?,
        ),
        ("source", keys_of("sources", &file.sources, |s| &s.key)?),
        ("signal", keys_of("signals", &signals, |s| &s.key)?),
        ("model", keys_of("models", &models, |m| &m.key)?),
        (
            "dimension",
            keys_of("dimensions", &file.dimensions, |d| &d.key)?,
        ),
    ]);
    for column in ["era", "bin", "process", "dimension"] {
        if keys[column].is_empty() {
            bail!("\"{}\" is empty", list_of(column));
        }
    }
    // The page stores an era in one byte, and a process or source in two.
    let parts = keys["process"].len() + keys["source"].len();
    for (what, n, most) in [
        ("eras", keys["era"].len(), 1 << 8),
        ("processes and sources", parts, 1 << 16),
    ] {
        check_count(what, n, most)?;
    }
    let models = models_of(models)?;
    let mut run = Run {
        label: file.label,
        experiment: file.experiment,
        status: file.status,
        control_label: file.control_label.unwrap_or("control bins".into()),
        eras: eras_of(file.eras)?,
        processes: parts_of("processes", file.processes)?,
        sources: parts_of("sources", file.sources)?,
        signals: signals_of(signals, &models)?,
        models,
        bins: bins_of(file.bins, &mut file.dimensions, &keys["dimension"])?,
        dimensions: file.dimensions,
        background: file.background,
        signal: file.signal.unwrap_or_default(),
        provenance: file.provenance,
        ..Run::default()
    };
    run.view = view_of(file.view, &run).map_err(|e| format!("view.{e}"))?;

    let b = &run.background;
    let columns = [
        ("era", &b.era),
        ("bin", &b.bin),
        ("process", &b.process),
        ("source", &b.source),
    ];
    let table = Table::new("background", &b.value, &keys, &columns)?;
    table.check_numbers(&b.raw, &b.error)?;
    table.check_repeats()?;
    let background = table.filled(&["era", "bin", "process"]);

    let s = &run.signal;
    let columns = [("era", &s.era), ("bin", &s.bin), ("signal", &s.signal)];
    let table = Table::new("signal", &s.value, &keys, &columns)?;
    table.check_numbers(&s.raw, &s.error)?;
    table.check_repeats()?;
    let signal = table.filled(&["bin", "signal"]);

    let has = [
        (b.raw.is_some(), b.error.is_some()),
        (s.raw.is_some(), s.error.is_some()),
    ];
    if !run.signals.is_empty() && has[0] != has[1] {
        bail!("\"raw\" and \"error\" must be in both \"background\" and \"signal\", or in neither");
    }
    let yields = Yields {
        keys,
        background,
        signal,
    };
    Ok((run, yields))
}

fn eras_of(mut eras: Vec<Era>) -> Result<Vec<Era>, String> {
    for (i, era) in eras.iter_mut().enumerate() {
        fill(&mut era.label, &era.key);
        for (name, number) in [("lumi_fb", era.lumi_fb), ("energy_tev", era.energy_tev)] {
            check_positive(format_args!("eras[{i}]"), name, number.unwrap_or(1.0))?;
        }
    }
    Ok(eras)
}

fn parts_of(list: &str, mut parts: Vec<Part>) -> Result<Vec<Part>, String> {
    for (i, part) in parts.iter_mut().enumerate() {
        fill(&mut part.label, &part.key);
        fill_color(list, i, &mut part.color, COLORS[i % COLORS.len()])?;
        if part.fake && list != "sources" {
            bail!("{list}[{i}].fake: only a source can be fake");
        }
    }
    Ok(parts)
}

fn models_of(mut models: Vec<Model>) -> Result<Vec<Model>, String> {
    for (i, model) in models.iter_mut().enumerate() {
        fill(&mut model.label, &model.key);
        fill(&mut model.x_title, "x");
        fill(&mut model.y_title, "y");
        let color = MODEL_COLORS[i % MODEL_COLORS.len()];
        fill_color("models", i, &mut model.color, color)?;
        for (name, range) in [("x_range", model.x_range), ("y_range", model.y_range)] {
            if let Some([low, high]) = range.filter(|[low, high]| low >= high) {
                bail!("models[{i}].{name}: {low} is not below {high}");
            }
        }
    }
    Ok(models)
}

fn signals_of(entries: Vec<SignalEntry>, models: &[Model]) -> Result<Vec<Signal>, String> {
    let signal = |(i, entry): (usize, SignalEntry)| {
        let model = find("model", &entry.model, models.iter().map(|m| &m.key));
        let model = model.map_err(|e| format!("signals[{i}].model: {e}"))?;
        let mut label = entry.label.unwrap_or_default();
        match (entry.x, entry.y) {
            (Some(x), Some(y)) => {
                check_size(format_args!("signals[{i}]"), x.abs().max(y.abs()))?;
                fill(&mut label, &format!("{} ({x}, {y})", models[model].label));
            }
            (None, None) => fill(&mut label, &entry.key),
            _ => bail!("signals[{i}]: \"x\" and \"y\" come together, but one is missing"),
        }
        Ok(Signal {
            model,
            key: entry.key,
            x: entry.x,
            y: entry.y,
            label,
        })
    };
    entries.into_iter().enumerate().map(signal).collect()
}

/// The bins, with their cuts as positions in the values of each dimension. The values come from the cuts.
fn bins_of(
    entries: Vec<BinEntry>,
    dimensions: &mut [Dimension],
    keys: &[String],
) -> Result<Vec<Bin>, String> {
    for (i, entry) in entries.iter().enumerate() {
        for key in entry.at.keys() {
            find("dimension", key, keys).map_err(|e| format!("bins[{i}].at: {e}"))?;
        }
    }
    let mut at = vec![Vec::new(); entries.len()];
    for dimension in dimensions {
        let cuts: Vec<_> = entries.iter().map(|e| e.at.get(&dimension.key)).collect();
        let values = values_of(&dimension.key, &cuts)?;
        for (at, cut) in at.iter_mut().zip(cuts) {
            at.push(values.iter().position(|value| Some(*value) == cut));
        }
        dimension.values = values.iter().map(|value| value.to_string()).collect();
        let ranges: Option<Vec<Range>> = values.iter().map(|value| value.range()).collect();
        dimension.ranges = ranges.filter(|ranges| !ranges.is_empty());
        fill(&mut dimension.label, &dimension.key);
        fill(&mut dimension.short, &dimension.label);
    }
    let bin = |(entry, at): (BinEntry, _)| Bin {
        key: entry.key,
        control: entry.control,
        object: entry.object,
        at,
    };
    Ok(entries.into_iter().zip(at).map(bin).collect())
}

/// The different cuts on a dimension: ranges by number, texts in the order of the bins.
fn values_of<'a>(key: &str, cuts: &[Option<&'a Cut>]) -> Result<Vec<&'a Cut>, String> {
    let mut values: Vec<&Cut> = Vec::new();
    for (i, cut) in cuts.iter().enumerate() {
        let Some(cut) = *cut else { continue };
        let place = format!("bins[{i}].at.{key}");
        if let Cut::Range([Some(low), Some(high)]) = cut {
            if low >= high {
                bail!("{place}: {low} is not below {high}");
            }
        }
        match (cut, values.first()) {
            (Cut::Range([None, None]), _) => {
                bail!("{place}: both ends are open; leave \"{key}\" out")
            }
            (Cut::Text(text), Some(Cut::Range(_))) => bail!(
                "{place}: \"{text}\" is a text, but the bins before it give ranges for \"{key}\""
            ),
            (Cut::Range(_), Some(Cut::Text(_))) => {
                bail!("{place}: {cut} is a range, but the bins before it give texts for \"{key}\"")
            }
            _ if values.contains(&cut) => {}
            _ => values.push(cut),
        }
    }
    // Texts have no ends, so they all compare as equal and keep their order.
    let ends = |cut: &Cut| {
        let [low, high] = cut.range()?;
        Some([
            low.unwrap_or(f64::NEG_INFINITY),
            high.unwrap_or(f64::INFINITY),
        ])
    };
    values.sort_by(|a, b| ends(a).partial_cmp(&ends(b)).unwrap_or(Ordering::Equal));
    Ok(values)
}

impl Cut {
    fn range(&self) -> Option<Range> {
        match self {
            Cut::Text(_) => None,
            Cut::Range(range) => Some(*range),
        }
    }
}

/// `Gold`, `0.7–0.75` or `100–∞`
impl Display for Cut {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let end = |end: &Option<f64>, open: &str| end.map_or(open.into(), |end| end.to_string());
        match self {
            Cut::Text(text) => f.write_str(text),
            Cut::Range([low, high]) => write!(f, "{}–{}", end(low, "−∞"), end(high, "∞")),
        }
    }
}

fn view_of(entry: ViewEntry, run: &Run) -> Result<View, String> {
    let dimension = |name: &str, key: &str| run.dimension(key).map_err(|e| format!("{name}: {e}"));
    let mut split = Vec::new();
    for key in &entry.split {
        split.push(dimension("split", key)?);
    }
    if split.len() > 2 || (split.len() == 2 && split[0] == split[1]) {
        bail!("split: give up to two different dimensions");
    }
    let rows = entry.rows.map_or(Ok(0), |key| dimension("rows", &key))?;
    let columns = match entry.columns.as_deref() {
        Some("compact") => None,
        Some(key) => Some(dimension("columns", key)?),
        None => (0..run.dimensions.len()).find(|&other| other != rows),
    };
    if columns == Some(rows) {
        bail!("columns: must differ from the rows");
    }
    let start: Vec<_> = entry
        .start
        .iter()
        .map(|(key, cut)| (key.clone(), cut.to_string()))
        .collect();
    let start = run.select(&start).map_err(|e| format!("start: {e}"))?;
    let signals = run.signals.iter().map(|s| &s.key);
    let signal = entry
        .signal
        .map(|key| find("signal", &key, signals))
        .transpose();
    Ok(View {
        split,
        rows,
        columns,
        start,
        signal: signal.map_err(|e| format!("signal: {e}"))?,
    })
}

// ---------------------------------------------------------------- hists.json and limits.json

fn hists_of(mut file: HistsFile, yields: Yields) -> Result<Hists, String> {
    check_kind(file.schema, file.version, HISTS)?;
    if file.variables.is_empty() {
        bail!("\"variables\" is empty; leave the file out instead");
    }
    keys_of("variables", &file.variables, |v| &v.key)?;
    let mut keys = yields.keys;
    if file.sources.is_empty() != keys["source"].is_empty() {
        bail!("\"sources\" must be given here exactly when yields.json has them");
    }
    // The lists of this file may be shorter than those of yields.json. Where are their entries there?
    let mut places = BTreeMap::new();
    for (column, own) in [
        ("era", &file.eras),
        ("bin", &file.bins),
        ("process", &file.processes),
        ("source", &file.sources),
        ("signal", &file.signals),
    ] {
        let list = list_of(column);
        keys_of(&list, own, |key| key)?;
        let there: HashMap<&String, u32> = keys[column].iter().zip(0..).collect();
        let mut place = Vec::with_capacity(own.len());
        for (i, key) in own.iter().enumerate() {
            match there.get(key) {
                Some(&position) => place.push(position),
                None => bail!("{list}[{i}]: \"{key}\" is not in yields.json"),
            }
        }
        places.insert(column, place);
    }
    // The page stores a slot in two bytes, counted through all variables.
    let slots = file.variables.iter().map(|v| v.edges.len() + 1).sum();
    check_count("the bins of all variables", slots, 1 << 16)?;
    for (i, variable) in file.variables.iter_mut().enumerate() {
        let place = format!("variables[{i}]");
        fill(&mut variable.label, &variable.key);
        for (j, line) in variable.lines.iter_mut().enumerate() {
            fill_color(&format!("{place}.lines"), j, &mut line.color, GREY)?;
        }
        let edges = &variable.edges;
        if edges.len() < 2 || !edges.is_sorted_by(|a, b| a < b) {
            bail!("{place}.edges: must be at least 2 numbers in rising order");
        }
        let slots = 0..edges.len() as u32 + 1;
        keys.insert("slot", slots.clone().map(|slot| slot.to_string()).collect());
        places.insert("slot", slots.collect());

        // Turn the positions into those of yields.json, and check that every row has a yield there.
        let check = |table, columns: &mut [(&'static str, &mut Vec<u32>)], values, yields| {
            let place = format!("{place}.{table}");
            for (name, positions) in columns.iter_mut() {
                let places = &places[name];
                check_positions(&place, name, positions, places.len())?;
                for position in positions.iter_mut() {
                    *position = places[*position as usize];
                }
            }
            let columns: Vec<_> = columns.iter().map(|(name, at)| (*name, &**at)).collect();
            let table = Table::new(&place, values, &keys, &columns)?;
            table.check_repeats()?;
            table.check_inside(yields)
        };
        let rows = &mut variable.background;
        let mut columns = [
            ("era", &mut rows.era),
            ("bin", &mut rows.bin),
            ("process", &mut rows.process),
            ("source", &mut rows.source),
            ("slot", &mut rows.slot),
        ];
        check("background", &mut columns, &rows.value, &yields.background)?;
        let rows = &mut variable.signal;
        let mut columns = [
            ("bin", &mut rows.bin),
            ("signal", &mut rows.signal),
            ("slot", &mut rows.slot),
        ];
        check("signal", &mut columns, &rows.value, &yields.signal)?;
    }
    Ok(Hists {
        variables: file.variables,
    })
}

fn limits_of(mut file: LimitsFile, run: &Run) -> Result<Limits, String> {
    check_kind(file.schema, file.version, LIMITS)?;
    check_points("points", &file.points, run)?;
    for (model, lines) in &file.contour {
        if file.points.get(model).is_none_or(Vec::is_empty) {
            bail!("contour: \"{model}\" has no limits in \"points\"");
        }
        for (i, line) in lines.iter().enumerate() {
            if line.len() < 2 {
                bail!("contour.{model}[{i}]: a line needs at least two points [x, y]");
            }
            for [x, y] in line {
                check_size(format_args!("contour.{model}[{i}]"), x.abs().max(y.abs()))?;
            }
        }
    }
    for (i, reference) in file.references.iter_mut().enumerate() {
        fill_color("references", i, &mut reference.color, GREY)?;
        check_points(&format!("references[{i}].points"), &reference.points, run)?;
    }
    // The page finds the limit of a signal by its model and point, so no two signals may share them.
    for (model, points) in &file.points {
        for [x, y, _] in points {
            let here = |s: &&Signal| {
                (s.x, s.y) == (Some(*x), Some(*y)) && run.models[s.model].key == *model
            };
            let mut here = run.signals.iter().filter(here).map(|s| &s.key);
            if let (Some(a), Some(b)) = (here.next(), here.next()) {
                bail!("points.{model}: {a} and {b} are both at ({x}, {y}); give them different models");
            }
        }
    }
    Ok(Limits {
        points: file.points,
        contour: file.contour,
        references: file.references,
    })
}

fn check_points(
    place: &str,
    points: &BTreeMap<String, Vec<[f64; 3]>>,
    run: &Run,
) -> Result<(), String> {
    if points.values().all(Vec::is_empty) {
        bail!("{place}: there are no limits in here; leave it out instead");
    }
    for (model, points) in points {
        let known = run.models.iter().map(|m| &m.key);
        find("model", model, known).map_err(|e| format!("{place}: {e}"))?;
        let mut seen = HashMap::new();
        for (i, [x, y, r]) in points.iter().enumerate() {
            check_size(format_args!("{place}.{model}[{i}]"), x.abs().max(y.abs()))?;
            check_positive(format_args!("{place}.{model}[{i}]"), "r", *r)?;
            if let Some(first) = seen.insert(format!("({x}, {y})"), i) {
                bail!("{place}.{model}[{i}] repeats [{first}], the limit for ({x}, {y})");
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- lists

/// By column name (`era`, `bin`, ...): the keys of the list that the column points into.
type Keys = BTreeMap<&'static str, Vec<String>>;

/// `era` points into `eras`, `process` into `processes`.
pub(super) fn list_of(column: &str) -> String {
    format!("{column}{}", if column == "process" { "es" } else { "s" })
}

/// The keys of a list. They must differ, or nobody could tell which entry is meant.
fn keys_of<T>(
    list: &str,
    entries: &[T],
    key: impl Fn(&T) -> &String,
) -> Result<Vec<String>, String> {
    let mut seen = HashMap::new();
    for (i, key) in entries.iter().map(&key).enumerate() {
        if key.trim().is_empty() {
            bail!("{list}[{i}]: \"key\" is missing or empty");
        }
        if let Some(first) = seen.insert(key, i) {
            bail!("{list}[{i}]: \"{key}\" is already the key of {list}[{first}]");
        }
    }
    Ok(entries.iter().map(|entry| key(entry).clone()).collect())
}

/// Position of a key in a list. The error tells what there is; of a long list only the closest few.
pub(crate) fn find<'a>(
    what: &str,
    key: &str,
    list: impl IntoIterator<Item = &'a String>,
) -> Result<usize, String> {
    let mut list: Vec<&str> = list.into_iter().map(String::as_str).collect();
    if let Some(position) = list.iter().position(|k| *k == key) {
        return Ok(position);
    }
    let hint = match list.len() {
        0 => "there are none",
        1..=30 => "known: ",
        _ => "closest: ",
    };
    if list.len() > 30 {
        list.sort_by_key(|k| edits(&k.to_lowercase(), &key.to_lowercase()));
        list.truncate(4);
    }
    bail!("there is no {what} \"{key}\" ({hint}{})", list.join(", "))
}

/// How many letters must be added, dropped or changed to get from `a` to `b` (Levenshtein distance).
fn edits(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.chars().count()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.chars().enumerate() {
            let changed = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = changed.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[row.len() - 1]
}

impl Run {
    /// Position of a dimension.
    pub fn dimension(&self, key: &str) -> Result<usize, String> {
        find("dimension", key, self.dimensions.iter().map(|d| &d.key))
    }

    /// Positions of a part of the bins that is given as texts (dimension, value). Some bin must lie in it.
    pub fn select(&self, part: &[(String, String)]) -> Result<Vec<(usize, usize)>, String> {
        // On a keyboard, `0.7–0.75` is `0.7-0.75` and `100–∞` is `100-inf`.
        let typed = |text: &str| text.replace(['–', '−'], "-").replace('∞', "inf");
        let mut at = Vec::new();
        for (key, text) in part {
            let d = self.dimension(key)?;
            let values = &self.dimensions[d].values;
            let value = values.iter().position(|value| typed(value) == typed(text));
            at.push((d, value.map_or_else(|| find(key, text, values), Ok)?));
        }
        let inside = |bin: &Bin| at.iter().all(|&(d, value)| bin.at[d] == Some(value));
        if !self.bins.iter().any(inside) {
            let part: Vec<_> = part
                .iter()
                .map(|(key, text)| format!("{key} {text}"))
                .collect();
            bail!("no bin has {}", part.join(" and "));
        }
        Ok(at)
    }
}

/// Use the default for a text that was left out.
fn fill(text: &mut String, default: &str) {
    if text.trim().is_empty() {
        *text = default.into();
    }
}

fn fill_color(list: &str, i: usize, color: &mut String, default: &str) -> Result<(), String> {
    fill(color, default);
    let hex = color.strip_prefix('#').unwrap_or_default();
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("{list}[{i}].color: \"{color}\" is not a colour like \"#4E79A7\"");
    }
    Ok(())
}

// ---------------------------------------------------------------- numbers

fn check_count(what: &str, n: usize, most: usize) -> Result<(), String> {
    if n > most {
        bail!("{what}: a page can hold only {most}, not {n}");
    }
    Ok(())
}

fn check_size(place: impl Display, number: f64) -> Result<(), String> {
    if number.abs() > LARGEST {
        bail!("{place}: {number:?} is too large; a page holds numbers up to {LARGEST:?}");
    }
    Ok(())
}

fn check_positive(place: impl Display, name: &str, number: f64) -> Result<(), String> {
    if number <= 0.0 || number > LARGEST {
        bail!("{place}: {name} is {number:?}, but must be above 0 and at most {LARGEST:?}");
    }
    Ok(())
}

// ---------------------------------------------------------------- tables

/// The columns of a table that hold positions. Each combination of positions is a cell.
struct Table<'a> {
    place: &'a str,
    rows: usize,
    /// Name, keys of its list, positions
    columns: Vec<(&'static str, &'a [String], &'a [u32])>,
}

/// The cells that have a row, seen in some columns only.
struct Filled {
    columns: Vec<&'static str>,
    cells: Vec<bool>,
}

impl<'a> Table<'a> {
    fn new(
        place: &'a str,
        values: &[f64],
        keys: &'a Keys,
        columns: &[(&'static str, &'a Vec<u32>)],
    ) -> Result<Self, String> {
        let rows = values.len();
        for (row, value) in values.iter().enumerate() {
            check_size(format_args!("{place}.value[{row}]"), *value)?;
        }
        let mut table = Table {
            place,
            rows,
            columns: Vec::new(),
        };
        let mut cells = 1.0;
        for &(name, positions) in columns {
            let keys = &keys[name];
            if name == "source" && keys.is_empty() && positions.is_empty() {
                continue; // a run without sources has neither the list nor the column
            }
            check_length(place, name, positions.len(), rows)?;
            check_positions(place, name, positions, keys.len())?;
            table.columns.push((name, keys, positions));
            cells *= keys.len() as f64;
        }
        if cells > 1e9 {
            bail!("{place}: {cells:.1e} possible cells are too many for one page");
        }
        Ok(table)
    }

    /// The same rows with fewer columns.
    fn only(&self, names: &[&str]) -> Table<'a> {
        let columns = self
            .columns
            .iter()
            .filter(|column| names.contains(&column.0));
        Table {
            columns: columns.copied().collect(),
            ..*self
        }
    }

    /// Number of possible cells
    fn cells(&self) -> usize {
        self.columns.iter().map(|(_, keys, _)| keys.len()).product()
    }

    fn cell(&self, row: usize) -> usize {
        let columns = self.columns.iter();
        columns.fold(0, |cell, (_, keys, at)| {
            cell * keys.len() + at[row] as usize
        })
    }

    /// The cell of a row in words: `era 2018, bin SR_1`.
    fn names(&self, row: usize) -> String {
        let columns = self.columns.iter();
        let names = columns.map(|(name, keys, at)| format!("{name} {}", keys[at[row] as usize]));
        names.collect::<Vec<_>>().join(", ")
    }

    fn filled(&self, columns: &[&'static str]) -> Filled {
        let table = self.only(columns);
        let mut cells = vec![false; table.cells()];
        (0..self.rows).for_each(|row| cells[table.cell(row)] = true);
        Filled {
            columns: columns.into(),
            cells,
        }
    }

    fn check_repeats(&self) -> Result<(), String> {
        let mut seen = vec![false; self.cells()];
        for row in 0..self.rows {
            let cell = self.cell(row);
            if seen[cell] {
                let first = (0..row)
                    .find(|&earlier| self.cell(earlier) == cell)
                    .unwrap_or(row);
                bail!(
                    "{} row {row} repeats row {first} ({})",
                    self.place,
                    self.names(row)
                );
            }
            seen[cell] = true;
        }
        Ok(())
    }

    /// Check that a histogram has a yield for every row.
    fn check_inside(&self, yields: &Filled) -> Result<(), String> {
        let table = self.only(&yields.columns);
        if let Some(row) = (0..self.rows).find(|&row| !yields.cells[table.cell(row)]) {
            bail!(
                "{} row {row}: yields.json has no yield for {}",
                self.place,
                table.names(row)
            );
        }
        Ok(())
    }

    /// Check the numbers that come with the yields.
    fn check_numbers(
        &self,
        raw: &Option<Vec<u32>>,
        error: &Option<Vec<f64>>,
    ) -> Result<(), String> {
        let (place, rows) = (self.place, self.rows);
        check_length(place, "raw", raw.as_ref().map_or(rows, Vec::len), rows)?;
        check_length(place, "error", error.as_ref().map_or(rows, Vec::len), rows)?;
        if let Some(row) = raw.iter().flatten().position(|&events| events == 0) {
            bail!("{place}.raw[{row}]: 0 events; leave out cells without events");
        }
        let wrong = |error: &f64| !(0.0..=LARGEST).contains(error);
        if let Some(row) = error.iter().flatten().position(wrong) {
            bail!("{place}.error[{row}]: must be from 0 to {LARGEST:?}");
        }
        Ok(())
    }
}

fn check_length(place: &str, name: &str, n: usize, rows: usize) -> Result<(), String> {
    if n != rows {
        bail!("{place}: \"{name}\" has {n} entries, but \"value\" has {rows}");
    }
    Ok(())
}

/// Check that the positions of a column lie in its list, which has `n` entries.
fn check_positions(place: &str, name: &str, positions: &[u32], n: usize) -> Result<(), String> {
    let Some(row) = positions
        .iter()
        .position(|&position| position as usize >= n)
    else {
        return Ok(());
    };
    let position = positions[row];
    if name == "slot" {
        let last = n - 1;
        bail!("{place}.slot[{row}]: {position} is not a slot (0: underflow, {last}: overflow)");
    }
    let list = list_of(name);
    bail!("{place}.{name}[{row}]: {position} is not a position in \"{list}\" (it has {n} entries)")
}

/// What `hep-fig schema yields-report` prints.
pub const SCHEMA: &str = r##"{
  "command": "hep-fig yields-report [LABEL=]RUN [[LABEL=]RUN ...] [--out FILE] [options]",
  "input": "RUN is a folder with yields.json, and optionally hists.json and limits.json (or .json.gz). Tables are objects of columns with equal lengths; era, bin, process, source and signal in them are 0-based positions in the lists of the same file",
  "fields": {
    "yields.json": {
      "schema": "hep-fig/bin-yields",
      "version": "1.0",
      "label": "string — short name of the run",
      "experiment": "string (optional) — stamp, e.g. CMS",
      "status": "string (optional) — stamp, e.g. Simulation",
      "eras": "[{key, label?, lumi_fb?, energy_tev?}]",
      "processes": "[{key, label?, color?}] — the background processes",
      "sources": "[{key, label?, color?, fake?}] (optional) — second split of the background",
      "models": "[{key, label?, color?, x_title?, y_title?, x_range?, y_range?}] — with signals only",
      "signals": "[{key, model, x?, y?, label?}] (optional)",
      "dimensions": "[{key, label?, short?, unit?}] — what the bins are cut on",
      "bins": "[{key, at: {dimension: text | [low, high]}, control?, object?}] — null is an open end; object is what the histograms count, e.g. e±",
      "control_label": "string (default: control bins) — name of the bins with control: true",
      "background": "{era, bin, process, source, raw?, value, error?} — filled cells only; source exactly with sources; raw is the number of simulated events",
      "signal": "{era, bin, signal, raw?, value, error?} — with signals only",
      "view": "{split?: [up to two dimensions], rows?, columns?: dimension | compact, start?: {dimension: value}, signal?} (optional) — how the page opens",
      "provenance": "object (optional) — how the run was made"
    },
    "hists.json": {
      "schema": "hep-fig/bin-hists",
      "version": "1.0",
      "eras": "string[] — keys from yields.json, as in the other lists here; a part of them is enough",
      "bins": "string[]",
      "processes": "string[]",
      "sources": "string[] — exactly when yields.json has sources",
      "signals": "string[] (optional)",
      "variables": "[{key, label?, unit?, object?, edges, lines?: [{x, label?, color?, hide_for?: [objects]}], background: {era, bin, process, source, slot, value}, signal?: {bin, signal, slot, value}}] — slot 0 is the underflow, slot len(edges) the overflow; signals are summed over the eras"
    },
    "limits.json": {
      "schema": "hep-fig/limits",
      "version": "1.0",
      "points": "{model: [[x, y, r], ...]} — expected 95% CL limits on the signal strength",
      "contour": "{model: [[[x, y], ...], ...]} (optional) — the lines of r = 1, if you have worked them out yourself; without them the page interpolates r between the points",
      "references": "[{label, color?, points}] (optional) — other results, drawn dashed on pages with one run",
      "provenance": "object (optional)"
    }
  },
  "example": {
    "yields.json": {
      "schema": "hep-fig/bin-yields", "version": "1.0", "label": "My run",
      "eras": [{"key": "2018", "lumi_fb": 59.8, "energy_tev": 13}],
      "processes": [{"key": "top", "label": "Top quarks"}, {"key": "diboson"}],
      "models": [{"key": "slepton", "x_title": "Slepton mass [GeV]", "y_title": "Mass difference [GeV]"}],
      "signals": [{"key": "slepton_200_20", "model": "slepton", "x": 200, "y": 20}],
      "dimensions": [{"key": "region"}, {"key": "met", "label": "Missing pT", "unit": "GeV"}],
      "bins": [
        {"key": "SR_low", "at": {"region": "SR", "met": [150, 250]}},
        {"key": "SR_high", "at": {"region": "SR", "met": [250, null]}},
        {"key": "CR", "at": {"region": "CR"}, "control": true}
      ],
      "background": {
        "era": [0, 0, 0, 0], "bin": [0, 0, 1, 2], "process": [0, 1, 0, 0],
        "raw": [410, 95, 38, 900], "value": [21.3, 4.1, 1.9, 48], "error": [1.1, 0.5, 0.3, 1.6]
      },
      "signal": {"era": [0, 0], "bin": [0, 1], "signal": [0, 0], "raw": [120, 300], "value": [1.2, 3.1], "error": [0.1, 0.2]},
      "view": {"split": ["region"], "rows": "met", "start": {"region": "SR"}}
    },
    "hists.json": {
      "schema": "hep-fig/bin-hists", "version": "1.0",
      "eras": ["2018"], "bins": ["SR_low", "SR_high"], "processes": ["top", "diboson"], "signals": ["slepton_200_20"],
      "variables": [{
        "key": "mll", "unit": "GeV", "edges": [0, 20, 40, 60],
        "background": {"era": [0, 0, 0], "bin": [0, 0, 1], "process": [0, 1, 0], "slot": [1, 3, 4], "value": [21.3, 4.1, 1.9]},
        "signal": {"bin": [0, 1], "signal": [0, 0], "slot": [1, 2], "value": [1.2, 3.1]}
      }]
    },
    "limits.json": {
      "schema": "hep-fig/limits", "version": "1.0",
      "points": {"slepton": [[200, 20, 0.7], [300, 20, 1.8], [200, 40, 1.3]]}
    }
  }
}"##;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    /// The files of a small correct run: `yields.json`, `hists.json` and `limits.json`.
    pub fn files() -> [Value; 3] {
        let yields = json!({
            "schema": "hep-fig/bin-yields", "version": "1.0", "label": "Test run",
            "eras": [{"key": "2017", "lumi_fb": 41.5, "energy_tev": 13}, {"key": "2018"}],
            "processes": [{"key": "top"}, {"key": "diboson", "label": "Diboson", "color": "#99498A"}],
            "sources": [{"key": "prompt"}, {"key": "fake", "fake": true}],
            "models": [{"key": "T", "x_range": [0, 500]}],
            "signals": [{"key": "T_100_90", "model": "T", "x": 100, "y": 90},
                        {"key": "T_200_90", "model": "T", "x": 200, "y": 90}],
            "dimensions": [{"key": "tier"}, {"key": "RISR", "label": "R(ISR)", "short": "R"}],
            "bins": [{"key": "SR_0", "at": {"tier": "Gold", "RISR": [0.95, null]}},
                     {"key": "SR_1", "at": {"tier": "Silver", "RISR": [0.7, 0.95]}, "object": "e±"},
                     {"key": "CR", "at": {"tier": "Gold"}, "control": true}],
            "background": {"era": [0, 0, 1], "bin": [0, 1, 2], "process": [0, 1, 0], "source": [0, 1, 0],
                           "raw": [5, 2, 1], "value": [1.5, -0.25, 0], "error": [0.5, 0.25, 0]},
            "signal": {"era": [0, 0], "bin": [0, 0], "signal": [0, 1], "raw": [3, 1], "value": [0.3, 0.1],
                       "error": [0.2, 0.1]},
            "view": {"split": ["tier"], "rows": "RISR", "start": {"tier": "Gold"}, "signal": "T_200_90"},
            "provenance": {"made_by": "a test"}
        });
        // The lists are in another order here, and shorter.
        let hists = json!({
            "schema": "hep-fig/bin-hists", "version": "1.0", "eras": ["2018", "2017"], "bins": ["SR_1", "SR_0"],
            "processes": ["diboson", "top"], "sources": ["fake", "prompt"], "signals": ["T_200_90"],
            "variables": [{
                "key": "mll", "edges": [0, 10, 20], "lines": [{"x": 3.1}],
                "background": {"era": [1, 1], "bin": [1, 0], "process": [1, 0], "source": [1, 0], "slot": [0, 3],
                               "value": [1.5, -0.25]},
                "signal": {"bin": [1], "signal": [0], "slot": [2], "value": [0.1]}
            }]
        });
        let limits = json!({
            "schema": "hep-fig/limits", "version": "1.0", "points": {"T": [[100, 90, 0.5], [300, 90, 1.5]]},
            "references": [{"label": "Older result", "points": {"T": [[100, 90, 0.9]]}}]
        });
        [yields, hists, limits]
    }

    /// Let `test` work in an empty folder.
    pub fn in_folder<T>(test: impl FnOnce(&Path) -> T) -> T {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "hep-fig-test-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Relaxed)
        );
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir(&folder).unwrap();
        let result = test(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        result
    }

    /// Read a run from files with these texts. Messages start with the name of the file.
    fn read_texts(texts: Vec<Vec<u8>>) -> Result<Run, String> {
        in_folder(|folder| {
            for (kind, text) in [YIELDS, HISTS, LIMITS].iter().zip(texts) {
                std::fs::write(folder.join(kind.0), text).unwrap();
            }
            read(folder).map_err(|e| e.replace(&format!("{}/", folder.display()), ""))
        })
    }

    /// Read a run from the first one, two or three files.
    pub fn read_files(files: &[Value]) -> Result<Run, String> {
        read_texts(files.iter().map(|file| file.to_string().into()).collect())
    }

    /// Put a value at a place such as `/bins/1/at/tier`. An object loses the key if there is no value.
    pub fn put(file: &mut Value, place: &str, value: Option<Value>) {
        let (parent, key) = place.rsplit_once('/').unwrap();
        match (file.pointer_mut(parent).unwrap(), value) {
            (Value::Object(object), Some(value)) => drop(object.insert(key.into(), value)),
            (Value::Object(object), None) => drop(object.remove(key).unwrap()),
            (list, value) => list[key.parse::<usize>().unwrap()] = value.unwrap(),
        }
    }

    #[test]
    fn a_run_is_read_and_completed() {
        let mut files = files();
        put(&mut files[0], "/models/0/label", Some(json!("Top squark")));
        let run = read_files(&files).unwrap();
        assert_eq!(
            (&*run.label, &*run.control_label),
            ("Test run", "control bins")
        );
        assert_eq!(
            (&*run.eras[0].label, run.eras[0].lumi_fb),
            ("2017", Some(41.5))
        );
        assert_eq!(
            (&*run.processes[0].label, &*run.processes[0].color),
            ("top", "#4E79A7")
        );
        assert_eq!(
            (&*run.processes[1].label, &*run.processes[1].color),
            ("Diboson", "#99498A")
        );
        assert_eq!(run.signals[1].label, "Top squark (200, 90)");
        assert!(run.notes.is_empty());

        let [tier, risr] = &run.dimensions[..] else {
            panic!()
        };
        assert_eq!(
            (&*tier.short, &*risr.label, &*risr.short),
            ("tier", "R(ISR)", "R")
        );
        assert_eq!(tier.values, ["Gold", "Silver"]);
        assert_eq!(risr.values, ["0.7–0.95", "0.95–∞"]); // by number, not by bin
        assert_eq!(
            risr.ranges,
            Some(vec![[Some(0.7), Some(0.95)], [Some(0.95), None]])
        );
        let at: Vec<_> = run.bins.iter().map(|bin| &bin.at[..]).collect();
        assert_eq!(
            at,
            [[Some(0), Some(1)], [Some(1), Some(0)], [Some(0), None]]
        );
        let view = View {
            split: vec![0],
            rows: 1,
            columns: Some(0),
            start: vec![(0, 0)],
            signal: Some(1),
        };
        assert_eq!(run.view, view);

        // Positions in histograms are those of yields.json, whatever the order in hists.json.
        let variable = &run.hists.unwrap().variables[0];
        let b = &variable.background;
        assert_eq!((&b.era[..], &b.bin[..]), (&[0, 0][..], &[0, 1][..]));
        assert_eq!((&b.process[..], &b.source[..]), (&[0, 1][..], &[0, 1][..]));
        assert_eq!((variable.signal.bin[0], variable.signal.signal[0]), (0, 1));
        assert_eq!((&*variable.label, &*variable.lines[0].color), ("mll", GREY));
        assert_eq!(run.limits.unwrap().points["T"][1], [300.0, 90.0, 1.5]);
        let names: Vec<_> = run.files.iter().map(|file| &*file.name).collect();
        assert_eq!(names, ["hists.json", "limits.json", "yields.json"]);
    }

    #[test]
    fn optional_parts_can_be_left_out() {
        let mut files = files();
        for place in [
            "/view",
            "/provenance",
            "/background/raw",
            "/signal/raw",
            "/background/error",
            "/signal/error",
        ] {
            put(&mut files[0], place, None);
        }
        let run = read_files(&files).unwrap();
        assert_eq!(
            (run.view.rows, run.view.columns, run.view.signal),
            (0, Some(1), None)
        );
        assert!(
            run.view.split.is_empty() && run.background.raw.is_none() && run.signal.error.is_none()
        );

        for place in [
            "/models",
            "/signals",
            "/signal",
            "/sources",
            "/background/source",
        ] {
            put(&mut files[0], place, None);
        }
        in_folder(|folder| {
            std::fs::write(folder.join("yields.json"), files[0].to_string()).unwrap();
            let run = read(folder).unwrap();
            assert!(run.signals.is_empty() && run.hists.is_none() && run.limits.is_none());
            // A file that is left out is not even opened.
            std::fs::write(folder.join("hists.json"), "broken").unwrap();
            assert!(read(folder).is_err() && read_parts(folder, false, true).is_ok());
        });
    }

    /// One rule per line: the file, a place in it, the value put there (`-`: the key is taken away), the message.
    const RULES: &str = r##"
yields | /schema | - | this is not a hep-fig/bin-yields file (no "schema"); see docs/yields_report.md
yields | /schema | "hep-fig/limits" | "schema" is "hep-fig/limits", but must be "hep-fig/bin-yields" here
yields | /version | "2.0" | version 2.0 is newer than this hep-fig understands (1.x); update hep-fig
yields | /version | - | "version" is missing; it must be "1.0"
yields | /version | "one" | "version" is "one", but must be "1.0"
yields | /label | - | "label" is missing
yields | /label | " " | "label" is empty, but it names the run
yields | /label | 5 | label: integer 5 is given, but a text in quotes is needed
yields | /eras | [] | "eras" is empty
yields | /eras | {} | eras: an object is given, but a list is needed
yields | /eras/1/energy_tv | 13 | unknown key "energy_tv" at eras[1] (known: key, label, lumi_fb, energy_tev)
yields | /eras/1/key | - | eras[1]: "key" is missing or empty
yields | /eras/1/key | " " | eras[1]: "key" is missing or empty
yields | /eras/1/key | "2017" | eras[1]: "2017" is already the key of eras[0]
yields | /eras/0/lumi_fb | 0 | eras[0]: lumi_fb is 0.0, but must be above 0 and at most 1e30
yields | /eras/0/energy_tev | 1e300 | eras[0]: energy_tev is 1e300, but must be above 0 and at most 1e30
yields | /eras/0/lumi_fb | "41.5" | eras[0].lumi_fb: string "41.5" is given, but a number is needed
yields | /processes/0/fake | true | processes[0].fake: only a source can be fake
yields | /processes/0/color | "red" | processes[0].color: "red" is not a colour like "#4E79A7"
yields | /models | - | "models", "signals" and "signal" come together, but one is missing
yields | /models/0/x_range | [500, 0] | models[0].x_range: 500 is not below 0
yields | /signals/0/model | "S" | signals[0].model: there is no model "S" (known: T)
yields | /signals/0/y | - | signals[0]: "x" and "y" come together, but one is missing
yields | /signals/0/y | -1e300 | signals[0]: 1e300 is too large; a page holds numbers up to 1e30
yields | /dimensions | [] | "dimensions" is empty
yields | /bins/1/at | - | "at" is missing at bins[1]
yields | /bins/1/at/RISP | "a" | bins[1].at: there is no dimension "RISP" (known: tier, RISR)
yields | /bins/1/at/RISR | [0.95, 0.7] | bins[1].at.RISR: 0.95 is not below 0.7
yields | /bins/1/at/RISR | [0.7] | bins[1].at.RISR: needs a text or a range [low, high]
yields | /bins/1/at/RISR | [null, null] | bins[1].at.RISR: both ends are open; leave "RISR" out
yields | /bins/2/at/RISR | "Gold" | bins[2].at.RISR: "Gold" is a text, but the bins before it give ranges for "RISR"
yields | /bins/2/at/tier | [0, 1] | bins[2].at.tier: 0–1 is a range, but the bins before it give texts for "tier"
yields | /background/bin/1 | 57 | background.bin[1]: 57 is not a position in "bins" (it has 3 entries)
yields | /background/bin/1 | -1 | background.bin[1]: integer -1 is given, but a whole number from 0 to 4294967295 is needed
yields | /background/bin | [0, 1] | background: "bin" has 2 entries, but "value" has 3
yields | /background/source | - | background: "source" has 0 entries, but "value" has 3
yields | /sources | - | background.source[0]: 0 is not a position in "sources" (it has 0 entries)
yields | /background/value/1 | null | background.value[1]: null is given, but a number is needed
yields | /background/raw/1 | 0 | background.raw[1]: 0 events; leave out cells without events
yields | /background/raw | [5, 2] | background: "raw" has 2 entries, but "value" has 3
yields | /background/raw | - | "raw" and "error" must be in both "background" and "signal", or in neither
yields | /background/error/1 | -0.5 | background.error[1]: must be from 0 to 1e30
yields | /signal/value/1 | -1e31 | signal.value[1]: -1e31 is too large; a page holds numbers up to 1e30
yields | /signal/signal/1 | 0 | signal row 1 repeats row 0 (era 2017, bin SR_0, signal T_100_90)
yields | /background | {"era": [0, 0], "bin": [0, 0], "process": [0, 0], "source": [0, 0], "value": [1, 2]} | background row 1 repeats row 0 (era 2017, bin SR_0, process top, source prompt)
yields | /view/split | ["tier", "tier"] | view.split: give up to two different dimensions
yields | /view/rows | "RISP" | view.rows: there is no dimension "RISP" (known: tier, RISR)
yields | /view/columns | "RISR" | view.columns: must differ from the rows
yields | /view/start/tier | "Bronze" | view.start: there is no tier "Bronze" (known: Gold, Silver)
yields | /view/start/RISR | [0.7, 0.95] | view.start: no bin has RISR 0.7–0.95 and tier Gold
yields | /view/signal | "T_300_90" | view.signal: there is no signal "T_300_90" (known: T_100_90, T_200_90)
hists | /variables | [] | "variables" is empty; leave the file out instead
hists | /eras/0 | "2016" | eras[0]: "2016" is not in yields.json
hists | /bins/0 | "SR_0" | bins[1]: "SR_0" is already the key of bins[0]
hists | /sources | [] | "sources" must be given here exactly when yields.json has them
hists | /variables/0/edges | [0, 10, 10] | variables[0].edges: must be at least 2 numbers in rising order
hists | /variables/0/lines/0/color | "#12" | variables[0].lines[0].color: "#12" is not a colour like "#4E79A7"
hists | /variables/0/background/slot/1 | 4 | variables[0].background.slot[1]: 4 is not a slot (0: underflow, 3: overflow)
hists | /variables/0/background/process/1 | 2 | variables[0].background.process[1]: 2 is not a position in "processes" (it has 2 entries)
hists | /variables/0/background/process/1 | 1 | variables[0].background row 1: yields.json has no yield for era 2017, bin SR_1, process top
hists | /variables/0/signal/bin/0 | 0 | variables[0].signal row 0: yields.json has no yield for bin SR_1, signal T_200_90
hists | /variables/0/background/value/1 | 1e300 | variables[0].background.value[1]: 1e300 is too large; a page holds numbers up to 1e30
hists | /variables/0/background/era | - | "era" is missing at variables[0].background
hists | /variables/0/background | {"era": [1, 1], "bin": [1, 1], "process": [1, 1], "source": [1, 1], "slot": [0, 0], "value": [1, 2]} | variables[0].background row 1 repeats row 0 (era 2017, bin SR_0, process top, source prompt, slot 0)
hists | /variables/0/signal | {"bin": [1, 1], "signal": [0, 0], "slot": [2, 2], "value": [1, 2]} | variables[0].signal row 1 repeats row 0 (bin SR_0, signal T_200_90, slot 2)
hists | /variables/0/signal/era | [0] | unknown key "era" at variables[0].signal (known: bin, signal, slot, value)
limits | /points | {} | points: there are no limits in here; leave it out instead
limits | /points/S | [[1, 2, 3]] | points: there is no model "S" (known: T)
limits | /points/T/1 | [100, 90, 2] | points.T[1] repeats [0], the limit for (100, 90)
limits | /points/T/1 | [100, 90] | points.T[1]: length 2 is given, but a point [x, y, r] is needed
limits | /points/T/1/0 | 1e300 | points.T[1]: 1e300 is too large; a page holds numbers up to 1e30
limits | /points/T/1/2 | 0 | points.T[1]: r is 0.0, but must be above 0 and at most 1e30
limits | /points/T/1/2 | 1e300 | points.T[1]: r is 1e300, but must be above 0 and at most 1e30
limits | /contour | {"S": []} | contour: "S" has no limits in "points"
limits | /contour | {"T": [[[100, 90]]]} | contour.T[0]: a line needs at least two points [x, y]
limits | /contour | {"T": [[[100, 90], [1e300, 90]]]} | contour.T[0]: 1e300 is too large; a page holds numbers up to 1e30
limits | /references/0/label | - | "label" is missing at references[0]
limits | /references/0/points/T/0/2 | -1 | references[0].points.T[0]: r is -1.0, but must be above 0 and at most 1e30
"##;

    #[test]
    fn every_rule_names_file_and_place() {
        for rule in RULES.trim().lines() {
            let [file, place, value, message] = rule.splitn(4, " | ").collect::<Vec<_>>()[..]
            else {
                panic!("{rule}")
            };
            let mut files = files();
            let i = ["yields", "hists", "limits"]
                .iter()
                .position(|name| *name == file)
                .unwrap();
            let value = (value != "-").then(|| serde_json::from_str(value).unwrap());
            put(&mut files[i], place, value);
            assert_eq!(
                read_files(&files).unwrap_err(),
                format!("{file}.json: {message}")
            );
        }
    }

    /// Where an object belongs, no list is taken for one.
    const OBJECTS: [(usize, &str); 16] = [
        (0, ""),
        (0, "/eras/0"),
        (0, "/processes/0"),
        (0, "/sources/0"),
        (0, "/models/0"),
        (0, "/signals/0"),
        (0, "/dimensions/0"),
        (0, "/bins/0"),
        (0, "/bins/0/at"),
        (0, "/background"),
        (0, "/signal"),
        (0, "/view"),
        (1, "/variables/0"),
        (1, "/variables/0/lines/0"),
        (1, "/variables/0/background"),
        (2, "/references/0"),
    ];

    #[test]
    fn a_list_is_no_object() {
        for (i, place) in OBJECTS {
            let mut files = files();
            let object = files[i].pointer_mut(place).unwrap();
            *object = object.as_object().unwrap().values().cloned().collect();
            let error = read_files(&files).unwrap_err();
            let wanted = "a list is given, but an object {…} is needed";
            assert!(error.ends_with(wanted), "{place}: {error}");
        }
    }

    /// The text for `hep-fig schema` names every key of the files, and its example is a run.
    #[test]
    fn the_schema_is_complete() {
        let schema: Value = serde_json::from_str(SCHEMA).unwrap();
        let names = ["yields.json", "hists.json", "limits.json"];
        let example = names.map(|name| schema["example"][name].clone());
        let run = read_files(&example).unwrap();
        assert!(run.hists.is_some() && run.limits.is_some());
        for (i, name) in names.iter().enumerate() {
            let mut files = example.clone();
            put(&mut files[i], "/x", Some(json!(1)));
            let error = read_files(&files).unwrap_err();
            let known = error.split_once("(known: ").unwrap().1;
            let mut known: Vec<&str> = known.trim_end_matches(')').split(", ").collect();
            known.sort();
            let fields = schema["fields"][name].as_object().unwrap();
            assert_eq!(fields.keys().collect::<Vec<_>>(), known);
        }
    }

    #[test]
    fn a_limit_belongs_to_one_signal() {
        let mut files = files();
        put(&mut files[0], "/signals/1/x", Some(json!(100)));
        let message = "limits.json: points.T: T_100_90 and T_200_90 are both at (100, 90); give them different models";
        assert_eq!(read_files(&files).unwrap_err(), message);
    }

    #[test]
    fn lists_too_long_for_a_page_are_refused() {
        let eras = (0..300).map(|era| json!({"key": era.to_string()}));
        for (i, place, list, message) in [
            (
                0,
                "/eras",
                eras.collect(),
                "yields.json: eras: a page can hold only 256, not 300",
            ),
            (
                1,
                "/variables/0/edges",
                (0..70_000).collect(),
                "hists.json: the bins of all variables: a page can hold only 65536, not 70001",
            ),
        ] {
            let mut files = files();
            put(&mut files[i], place, Some(list));
            assert_eq!(read_files(&files).unwrap_err(), message);
        }
    }

    /// The file, what is replaced in its text, the replacement, and the message.
    const BROKEN: &str = r#"
yields | [1.5, | [NaN, | background.value[0]: NaN and Infinity are not allowed; leave this row out
yields | [1.5, | [-Infinity, | background.value[0]: NaN and Infinity are not allowed; leave this row out
yields | [1.5, | [1e999, | background.value[0]: number out of range in line 1, near ],"value":[1e999,-0.25,0]},"bi
yields | [1.5, | [1.5 | background.value: expected `,` or `]` in line 1, near 0],"value":[1.5-0.25,0]},"bins
yields | "e±" | None | bins[1].object: expected value in line 1, near SR_1","object":None},{"at":{"t
yields | [0,500] | [0,500,1] | models[0].x_range: too many entries in line 1, near _range":[0,500,1]}],"processes
yields | {"key":"2018"} | {"key":"2018","key":"2019"} | "key" is given twice at eras[1]
yields | "tier":"Gold"} | "tier":"Gold","tier":"Silver"} | "tier" is given twice at bins[0].at
yields | "start":{ | "start":{"tier":"Silver", | "tier" is given twice at view.start
yields | "made_by":"a test" | "made_by":"a","made_by":"b" | "made_by" is given twice at provenance
limits | "points":{"T":[[100,90,0.5] | "points":{"T":[],"T":[[100,90,0.5] | "T" is given twice at points
limits | "points":{"T":[[100,90,0.9] | "points":{"T":[],"T":[[100,90,0.9] | "T" is given twice at references[0].points
"#;

    #[test]
    fn broken_text_is_explained() {
        let texts = files().map(|file| file.to_string());
        for line in BROKEN.trim().lines() {
            let [file, from, to, message] = line.splitn(4, " | ").collect::<Vec<_>>()[..] else {
                panic!("{line}")
            };
            let mut texts = texts.clone();
            let text = &mut texts[if file == "yields" { 0 } else { 2 }];
            *text = text.replacen(from, to, 1);
            let error = read_texts(texts.map(String::into_bytes).into()).unwrap_err();
            assert_eq!(error, format!("{file}.json: {message}"));
        }
        let read = |yields: &str| read_texts(vec![yields.into()]).unwrap_err();
        let (half, _) = texts[0].split_once("\"diboson\"").unwrap();
        let message =
            "yields.json: the file ends in the middle at processes[1].key; write it again";
        assert_eq!(read(half), message);
        assert_eq!(
            read(""),
            "yields.json: the file ends in the middle; write it again"
        );
        assert_eq!(
            read(&format!("\u{feff}{}", texts[0])),
            "yields.json: starts with a byte order mark; save it as plain UTF-8"
        );
        let twice = format!("{0}\n{0}", texts[0]);
        let message =
            "yields.json: the file: trailing characters in line 2, near {\"background\":{";
        assert_eq!(read(&twice), message);
    }

    /// A file that is damaged anywhere is still a run, or is refused in one line.
    #[test]
    fn random_damage_is_no_crash() {
        let good = files().map(|file| file.to_string().into_bytes());
        let mut state = 1u64;
        let mut random = |below: usize| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 33) as usize % below
        };
        for _ in 0..500 {
            let mut texts = good.to_vec();
            let text = &mut texts[random(3)];
            let at = random(text.len());
            match random(4) {
                0 => text.truncate(at),
                1 => drop(text.remove(at)),
                2 => text[at] = random(256) as u8,
                _ => text[at] = b"0123456789.-e,:[]{}\""[random(20)],
            }
            if let Err(error) = read_texts(texts) {
                assert!(
                    error.contains(".json: ") && !error.contains('\n'),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn folders_and_gzip() {
        in_folder(|folder| {
            let name = folder.display();
            let there = |file: &str| read(&folder.join(file)).unwrap_err();
            assert_eq!(there("x"), format!("{name}/x: no such folder"));
            assert_eq!(
                read(folder).unwrap_err(),
                format!("{name}: no yields.json or yields.json.gz here")
            );

            let text = files()[0].to_string();
            let mut packed = Vec::new();
            flate2::read::GzEncoder::new(text.as_bytes(), flate2::Compression::fast())
                .read_to_end(&mut packed)
                .unwrap();
            std::fs::write(folder.join("yields.json.gz"), &packed).unwrap();
            let run = read(folder).unwrap();
            assert_eq!(
                run.files,
                [File {
                    name: "yields.json.gz".into(),
                    sha256: format!("{:x}", Sha256::digest(&packed))
                }]
            );
            assert_eq!(
                there("yields.json.gz"),
                format!("{name}/yields.json.gz: a run is a folder, not a file")
            );

            std::fs::write(folder.join("yields.json"), text).unwrap();
            assert_eq!(
                read(folder).unwrap_err(),
                format!("{name}: yields.json and yields.json.gz are both here; keep only one")
            );
            std::fs::remove_file(folder.join("yields.json")).unwrap();
            std::fs::write(folder.join("yields.json.gz"), &packed[..packed.len() / 2]).unwrap();
            assert!(read(folder)
                .unwrap_err()
                .contains("yields.json.gz: cannot be unpacked"));

            // The first bytes tell that a file is gzipped, not its name.
            std::fs::remove_file(folder.join("yields.json.gz")).unwrap();
            std::fs::write(folder.join("yields.json"), &packed).unwrap();
            assert_eq!(read(folder).unwrap().label, "Test run");
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink("nowhere", folder.join("limits.json")).unwrap();
                let error = read(folder).unwrap_err();
                assert!(
                    error.starts_with(&format!("{name}/limits.json: ")),
                    "{error}"
                );
            }
        });
    }

    #[test]
    fn doubtful_files_are_noted() {
        in_folder(|folder| {
            let name = folder.display();
            let [yields, _, mut limits] = files();
            put(
                &mut limits,
                "/points/T",
                Some(json!([[90, 100, 0.5], [90, 300, 1.5]])),
            );
            for (file, text) in [("yields", yields), ("hist", json!({})), ("limits", limits)] {
                std::fs::write(folder.join(format!("{file}.json")), text.to_string()).unwrap();
            }
            let swapped = "none of the 2 limits of \"T\" is at the point of a signal; x and y must be those of yields.json";
            let misspelt = "there is no hists.json; not read: hist.json";
            let notes = [swapped, misspelt].map(|note| format!("{name}: {note}"));
            assert_eq!(read(folder).unwrap().notes, notes);
            assert_eq!(read_parts(folder, false, true).unwrap().notes, notes[..1]);
        });
    }

    #[test]
    fn a_part_of_the_bins_can_be_typed() {
        let run = read_files(&files()).unwrap();
        let select = |key: &str, value: &str| run.select(&[(key.into(), value.into())]);
        assert_eq!(select("RISR", "0.7-0.95"), Ok(vec![(1, 0)]));
        assert_eq!(select("RISR", "0.95-inf"), Ok(vec![(1, 1)]));
        assert_eq!(select("RISR", "0.95–∞"), Ok(vec![(1, 1)]));
        assert_eq!(
            select("RISR", "0.8").unwrap_err(),
            "there is no RISR \"0.8\" (known: 0.7–0.95, 0.95–∞)"
        );
    }

    #[test]
    fn long_lists_show_the_closest_keys() {
        let keys: Vec<String> = (0..50).map(|i| format!("T_{}_90", 100 + 25 * i)).collect();
        assert_eq!(find("signal", "T_200_90", &keys), Ok(4));
        let error = find("signal", "T_201_90", &keys).unwrap_err();
        assert!(
            error.starts_with("there is no signal \"T_201_90\" (closest: T_200_90, "),
            "{error}"
        );
        assert_eq!(edits("Gold", "Bold"), 1);
        assert_eq!(edits("", "abc"), 3);
    }
}
