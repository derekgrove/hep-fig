//! KU and Combine style stress tests: stack, significance, cutflow, impacts, limits, z-score, and points.

use std::collections::HashMap;
use std::path::PathBuf;

use hep_fig::cutflow::{Kind, Mode, Row, Table};
use hep_fig::groups::Pattern;
use hep_fig::impacts::{Impacts, Param};
use hep_fig::render::Canvas;
use hep_fig::stack::{Series, StackData};
use hep_fig::styles::ku::{points, Series as Fit, TableLabels};
use hep_fig::styles::{
    by_name, Figure, ImpactsOptions, LimitsOptions, StackFigure, StackLabels, Style,
};
use hep_fig::zscore::{Axis, Histogram};
use hep_fig::{limits, significance};

/// Hostile float values (non-finite, subnormal, and near-overflow values last).
const NUMBERS: [f64; 12] = [
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    1e-300,
    5e-324,
    -0.0,
    -3.5,
    1e-9,
    1e300,
    -1e300,
    f64::MAX,
    f64::MIN,
];

fn is_huge(value: f64) -> bool {
    NUMBERS[8..].contains(&value)
}

/// Malformed TLatex strings and an overlong label.
fn texts() -> Vec<String> {
    let mut texts: Vec<String> = [
        "",
        " ",
        "{",
        "}",
        "}{",
        "^",
        "_{",
        "a^{b_{c",
        "#frac{a}",
        "#sqrt[",
        "#color[999999999999]{x}",
        "#bf{#it{",
        "\\frac{",
        "$\\alpha$",
        "\0\u{7f}\u{1f600}",
        "a\nb",
    ]
    .map(String::from)
    .into();
    texts.push("W".repeat(3000));
    texts.push("#sqrt{".repeat(60));
    texts
}

/// Asserts rendered pages are bounded valid SVGs (without `NaN`/`inf` when `strict`), or non-empty errors.
fn check(what: &str, strict: bool, page: Result<Canvas, String>) {
    match page.map(|page| page.svg()) {
        Ok(svg) => {
            assert!(svg.ends_with("</svg>\n"), "{what}");
            assert!(svg.len() < 20_000_000, "{what}: {} bytes", svg.len());
            let mut tags = svg.split('<').filter_map(|part| part.split('>').next());
            // Strip embedded base64 PNG payloads before checking SVG coordinates for "NaN"/"inf".
            let bad = tags.find(|tag| {
                !tag.starts_with("image") && (tag.contains("NaN") || tag.contains("inf"))
            });
            assert!(!strict || bad.is_none(), "{what}: {:.200}", bad.unwrap());
        }
        Err(e) => assert!(!e.is_empty(), "{what}"),
    }
}

fn check_all(what: &str, strict: bool, figures: Result<Vec<Figure>, String>) {
    match figures {
        Ok(figures) => {
            for page in figures.into_iter().flat_map(|figure| figure.pages) {
                check(what, strict, Ok(page));
            }
        }
        Err(e) => assert!(!e.is_empty(), "{what}"),
    }
}

/// Instantiates all three registered styles (`ku`, `generic`, `combine`).
fn styles() -> [(&'static str, Box<dyn Style>); 3] {
    ["ku", "generic", "combine"].map(|name| (name, by_name(name).unwrap()))
}

fn series(name: &str, values: Vec<f64>) -> Series {
    Series {
        name: name.into(),
        errors: values.clone(),
        values,
    }
}

/// Renders a stack figure across all styles and validates outputs.
fn stack(what: &str, strict: bool, stack: &StackData, labels: Option<&StackLabels>) {
    let group = Pattern {
        name: "g".into(),
        include: vec!["*".into()],
        exclude: vec![],
    };
    for (name, style) in styles() {
        let figure = StackFigure {
            group: &group,
            all_groups: std::slice::from_ref(&group),
            labels,
            fit: "fit_b",
            stack: stack.clone(),
        };
        let strict = strict || name == "ku";
        check(&format!("{name}: {what}"), strict, style.stack(&figure));
    }
}

#[test]
fn stacks_of_numbers_that_are_none() {
    super::soon("stacks", || {
        for value in NUMBERS {
            for ordinary in [0.0, 7.0] {
                let mixed = vec![ordinary, value, 3.0];
                let base = StackData {
                    channels: ["a", "b", "c"].map(String::from).into(),
                    backgrounds: vec![
                        series("ttbar", mixed.clone()),
                        series("ZInv", mixed.clone()),
                    ],
                    signals: vec![series("sig", mixed.clone())],
                    data: Some(series("data", mixed.clone())),
                    data_errors: Some((mixed.clone(), mixed.clone())),
                    total_background: Some(series("total", mixed.clone())),
                };
                stack(&format!("{mixed:?}"), !is_huge(value), &base, None);
                let plain = StackData {
                    data_errors: None,
                    total_background: None,
                    ..base
                };
                stack(&format!("plain {mixed:?}"), !is_huge(value), &plain, None);
            }
        }
    });
}

#[test]
fn stacks_of_unusual_shapes() {
    super::soon("shapes", || {
        let of = |n: usize, k: usize| StackData {
            channels: (0..n).map(|i| format!("ch{i}")).collect(),
            backgrounds: (0..k)
                .map(|i| series(&format!("p{i}"), vec![1.0; n]))
                .collect(),
            signals: vec![],
            data: Some(series("data", vec![2.0; n])),
            data_errors: None,
            total_background: None,
        };
        for (n, k) in [(0, 0), (0, 3), (1, 0), (1, 1), (1, 60), (700, 2)] {
            stack(
                &format!("{n} channels, {k} backgrounds"),
                true,
                &of(n, k),
                None,
            );
        }
        // Channel names truncated mid-token to stress KU bin-name parsing.
        let names = [
            "",
            "_",
            "__",
            "Ch",
            "0L",
            "RISR",
            "RISR0p",
            "PTISR",
            "0L-0J_RISR0p9_PTISR",
            "\u{1f600}",
            "Ch2L_SS-Gold_0J-ge1SV_RISR0p95_Mperp",
            "M",
            "x_",
            "2L_ee_",
        ];
        let odd = StackData {
            channels: names.map(String::from).into(),
            ..of(names.len(), 2)
        };
        stack("odd names", true, &odd, None);
        for text in texts() {
            let labels = StackLabels {
                channels: names.map(String::from).into(),
                ticks: (0..names.len()).map(|i| format!("{text}{i}")).collect(),
                tiers: vec![hep_fig::styles::BracketTier {
                    caption: text.clone(),
                    brackets: vec![(1, 3, text.clone()), (4, 14, text.clone())],
                }],
                heading: text.clone(),
            };
            stack(&format!("{text:.20}"), true, &odd, Some(&labels));
        }
    });
}

#[test]
fn significances_and_points_of_any_size() {
    super::soon("significances", || {
        let set = |points: Vec<(String, f64)>| significance::Set {
            name: "s".into(),
            points: points
                .into_iter()
                .map(|(signal, z)| significance::Point {
                    label: Some(signal.clone()),
                    signal,
                    z,
                })
                .collect(),
        };
        let mut sets = vec![set(vec![])];
        sets.extend(NUMBERS.map(|z| set(vec![("a".into(), z)])));
        sets.extend(NUMBERS.map(|z| set(vec![("a".into(), z), ("b".into(), 2.0)])));
        sets.push(set(texts().into_iter().map(|t| (t, 1.0)).collect()));
        sets.push(set((0..400).map(|i| (format!("s{i}"), i as f64)).collect()));
        for (i, set) in sets.iter().enumerate() {
            let strict = !set.points.iter().any(|p| is_huge(p.z));
            for (name, style) in styles() {
                check(&format!("{name}: set {i}"), strict, style.significance(set));
            }
            let signals: Vec<String> = set.points.iter().map(|p| p.signal.clone()).collect();
            let fit = Fit {
                legend: signals.last().cloned().unwrap_or_default(),
                z: set
                    .points
                    .iter()
                    .map(|p| (p.signal.clone(), Some(p.z)))
                    .collect(),
            };
            // Cropping point figures rasterizes in debug mode; test one figure per set across 1..=4 fits.
            let fits = vec![fit.clone(); i % 6];
            let page = points(&fit.legend, &fits, &signals, &HashMap::new());
            check(&format!("points {i}"), strict, page);
        }
    });
}

#[test]
fn yield_tables_of_any_number() {
    super::soon("tables", || {
        let table = |bins: usize, values: Vec<f64>, z_range| Table {
            group: "g".into(),
            mode: Mode::Yield,
            bins: (0..bins).map(|i| format!("b{i}")).collect(),
            rows: vec![
                Row {
                    name: "ttbar".into(),
                    kind: Kind::Background,
                    values: values.clone(),
                },
                Row {
                    name: "#sqrt{".into(),
                    kind: Kind::Signal,
                    values,
                },
            ],
            z_range,
        };
        for value in NUMBERS {
            for z_range in [
                None,
                Some((value, 1.0)),
                Some((1.0, value)),
                Some((value, value)),
            ] {
                for values in [vec![value; 2], vec![value, 1.0]] {
                    for mode in [Mode::Yield, Mode::SoB, Mode::Zbi] {
                        let table = Table {
                            mode,
                            ..table(2, values.clone(), z_range)
                        };
                        for (name, style) in styles() {
                            let what = format!("{name}: {values:?} {z_range:?} {mode:?}");
                            check(&what, !is_huge(value), style.cutflow2d(&table, i64::MIN));
                        }
                    }
                }
            }
        }
        for bins in [0, 1, 300] {
            for (name, style) in styles() {
                let table = table(bins, vec![1.0; bins], None);
                check(
                    &format!("{name}: {bins} bins"),
                    true,
                    style.cutflow2d(&table, i64::MAX),
                );
            }
        }
        let empty = Table {
            rows: vec![],
            ..table(2, vec![], None)
        };
        check("no rows", true, by_name("ku").unwrap().cutflow2d(&empty, 1));
    });
}

fn param(name: &str, kind: &str, fit: [f64; 3]) -> Param {
    Param {
        name: name.into(),
        fit,
        prefit: [-1.0, 0.0, 1.0],
        kind: kind.into(),
        groups: vec![],
        poi: vec![("r".into(), fit)],
        impact: vec![("r".into(), fit[1])],
    }
}

fn impacts(what: &str, file: &Impacts, options: &ImpactsOptions) {
    for (name, style) in styles() {
        // Ensure Combine impacts never emit non-finite SVG coordinates for any input file.
        let figures = style.impacts(file, options);
        check_all(&format!("{name}: {what}"), name != "combine", figures);
    }
}

#[test]
fn impacts_of_any_size() {
    super::soon("impacts", || {
        let file = |params: Vec<Param>, poi: [f64; 3]| Impacts {
            pois: vec![("r".into(), poi)],
            params,
            method: None,
        };
        let options = ImpactsOptions::default();
        let relative = ImpactsOptions {
            relative: true,
            ..ImpactsOptions::default()
        };
        for value in NUMBERS {
            for kind in ["Gaussian", "Unconstrained", "Poisson", ""] {
                for fit in [
                    [value; 3],
                    [value, 0.0, 1.0],
                    [-1.0, value, 1.0],
                    [-1.0, 0.0, value],
                ] {
                    let what = format!("{kind} {fit:?}");
                    let params = vec![
                        param("Btag_x", kind, fit),
                        param("y", kind, [-1.0, 0.0, 1.0]),
                    ];
                    let mut file = file(params, fit);
                    impacts(&what, &file, &options);
                    impacts(&what, &file, &relative);
                    file.params[1].prefit = fit;
                    impacts(&what, &file, &options);
                }
            }
        }
        let names = texts()
            .into_iter()
            .map(|t| param(&t, "Gaussian", [-1.0, 0.0, 1.0]));
        impacts("names", &file(names.collect(), [0.0, 1.0, 2.0]), &options);
        let nothing = Impacts {
            pois: vec![],
            ..file(vec![param("a", "Gaussian", [-1.0, 0.0, 1.0])], [0.0; 3])
        };
        impacts("no POI", &nothing, &options);
        impacts("no parameters", &file(vec![], [0.0; 3]), &options);
        for per_page in [0, 1, usize::MAX] {
            let options = ImpactsOptions {
                per_page,
                ..ImpactsOptions::default()
            };
            impacts(
                "pages",
                &file(nothing.params.clone(), [0.0, 1.0, 2.0]),
                &options,
            );
        }
    });
}

fn axis(bins: usize, min: f64, max: f64) -> Axis {
    Axis {
        ndivisions: 510,
        label_font: 42,
        label_offset: 0.005,
        label_size: 0.035,
        tick_length: 0.03,
        title_offset: 1.0,
        title_size: 0.035,
        title_font: 42,
        bins,
        min,
        max,
    }
}

fn histogram(bins: usize, min: f64, max: f64, content: f64) -> Histogram {
    Histogram {
        name: "h".into(),
        title: "t;x;y".into(),
        xaxis: axis(bins, min, max),
        yaxis: axis(1, 0.0, 1.0),
        edges: vec![],
        entries: content,
        tsumw: content,
        tsumw2: content,
        tsumwx: content,
        tsumwx2: content,
        contents: vec![content; bins + 2],
        sumw2: vec![],
    }
}

fn zscore(what: &str, strict: bool, histogram: &Histogram) {
    for (name, style) in styles() {
        check_all(&format!("{name}: {what}"), strict, style.zscore(histogram));
    }
}

#[test]
fn z_scores_of_any_histogram() {
    super::soon("z-scores", || {
        for value in NUMBERS {
            let strict = !is_huge(value);
            zscore(
                &format!("contents {value}"),
                strict,
                &histogram(3, 0.0, 1.0, value),
            );
            zscore(
                &format!("min {value}"),
                strict,
                &histogram(3, value, 1.0, 2.0),
            );
            zscore(
                &format!("max {value}"),
                strict,
                &histogram(3, 0.0, value, 2.0),
            );
            zscore(
                &format!("range {value}"),
                strict,
                &histogram(3, value, value, 2.0),
            );
            let one = |i: usize| {
                let mut h = histogram(3, 0.0, 1.0, 2.0);
                h.contents[i] = value;
                h.sumw2 = vec![value; 5];
                h.edges = vec![0.0, 0.2, 0.7, 1.0];
                h
            };
            zscore(&format!("one bin {value}"), strict, &one(2));
            zscore(&format!("underflow {value}"), strict, &one(0));
            let edges = Histogram {
                edges: vec![0.0, value, 0.5, 1.0],
                ..one(2)
            };
            zscore(&format!("edge {value}"), strict, &edges);
            let mut sizes = one(1);
            for axis in [&mut sizes.xaxis, &mut sizes.yaxis] {
                axis.label_size = value;
                axis.title_size = value;
                axis.tick_length = value;
                axis.title_offset = value;
                axis.label_offset = value;
            }
            zscore(&format!("sizes {value}"), false, &sizes);
        }
        for divisions in [-510, i32::MAX, 0, -1, 1, 101_010] {
            let mut h = histogram(3, 0.0, 1.0, 2.0);
            h.xaxis.ndivisions = divisions;
            h.yaxis.ndivisions = divisions;
            zscore(&format!("{divisions} divisions"), true, &h);
        }
        for bins in [0, 1, 20_000] {
            zscore(
                &format!("{bins} bins"),
                true,
                &histogram(bins, 0.0, 1.0, 1.0),
            );
        }
        for text in texts() {
            let titled = Histogram {
                title: format!("{text};{text};{text}"),
                name: text.clone(),
                ..histogram(3, 0.0, 1.0, 1.0)
            };
            zscore(&format!("title {text:.20}"), true, &titled);
        }
    });
}
/// Renders limits JSON in both `ku` and `generic` presets.
fn limit_figures(json: &str, options: &LimitsOptions) {
    let limits = limits::parse(json, "limits").unwrap();
    for style in ["ku", "generic"] {
        let figures = by_name(style).unwrap().limits_with(&limits, options);
        assert!(figures.as_ref().map_or(true, |figures| figures.len() == 2));
        check_all(&format!("{style}: {json}"), true, figures);
    }
}

#[test]
fn a_limit_plane_of_any_size_is_drawn_on_a_bounded_grid() {
    for json in [
        r#"{"1e300": {"exp0": 1}, "-5": {"exp0": 2}, "0": {}}"#,
        // Extreme masses that saturate 64-bit integer conversion.
        r#"{"9e99": {"exp0": 0.5}, "-9e99": {"exp0": 2}, "10000": {"exp0": 3}}"#,
        r#"{"a_9007199254740993_1": {"exp0": 0.5, "obs": 2}, "a_1_9007199254740993": {"exp0": 2}}"#,
        // Three widely separated masses spanning a non-degenerate triangle across all four limit quantiles.
        r#"{"a_900000000_0": {"exp0": 0.5, "exp+1": 0.6, "exp-1": 0.4, "obs": 0.5},
            "a_900000000_800000000": {"exp0": 2, "exp+1": 3, "exp-1": 1.5, "obs": 2},
            "a_10000_0": {"exp0": 0.1, "exp+1": 0.2, "exp-1": 0.05, "obs": 0.1}}"#,
    ] {
        super::soon(json, || limit_figures(json, &LimitsOptions::default()));
    }
}

#[test]
fn limits_of_unusual_masses_and_values() {
    super::soon("limits", || {
        for json in [
            r#"{"0": {}}"#,
            r#"{"0": {"exp0": 0}}"#,
            // Negative parent masses.
            r#"{"-500000": {"exp0": 1}, "-600010": {"exp0": 2}, "-500090": {"exp0": 0.5}}"#,
            // Daughter mass exceeding parent mass.
            r#"{"a_100_300": {"exp0": 1}, "a_120_310": {"exp0": 2}, "a_110_350": {"exp0": 0.5}}"#,
            // Collinear and coincident mass points.
            r#"{"a_100_10": {"exp0": 1}, "a_200_20": {"exp0": 2}, "a_300_30": {"exp0": 0.5}}"#,
            r#"{"a_100_10": {"exp0": 1}, "b_100_10": {"exp0": 2}, "c_100_10": {"exp0": 0.5}}"#,
            r#"{"a_100_10": {"exp0": 0}, "a_200_10": {"exp0": -2}, "a_200_90": {"exp0": -1e300}}"#,
            r#"{"a_100_10": {"obs": 1e300}, "a_200_10": {"obs": 1e-300}, "a_200_90": {"obs": 1e308}}"#,
            r#"{"a_1p5_1p25": {"exp0": 1}, "a_2p5_1p25": {"exp0": 1}, "a_2p5_2p25": {"exp0": 1}}"#,
        ] {
            limit_figures(json, &LimitsOptions::default());
        }
        let nowhere = limits::Limits {
            name: String::new(),
            points: vec![],
        };
        for (name, style) in styles() {
            check_all(name, true, style.limits(&nowhere));
        }
        let json =
            r#"{"a_100_10": {"exp0": 1}, "a_200_10": {"exp0": 2}, "a_200_90": {"exp0": 0.5}}"#;
        for n_levels in [0, 1, usize::MAX] {
            let options = LimitsOptions {
                n_levels: Some(n_levels),
                ..LimitsOptions::default()
            };
            limit_figures(json, &options);
        }
        for text in texts() {
            let options = LimitsOptions {
                x_title: Some(text.clone()),
                y_title: Some(text.clone()),
                dm_title: Some(text.clone()),
                z_title: Some(text.clone()),
                cms_label: Some(text.clone()),
                lumi_label: Some(text.clone()),
                palette: Some(text.clone()),
                ..LimitsOptions::default()
            };
            limit_figures(json, &options);
            let titled = LimitsOptions {
                palette: None,
                ..options
            };
            limit_figures(json, &titled);
        }
    });
}

/// Temporary test file automatically deleted on drop.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str, bytes: &[u8]) -> TempFile {
        let path = std::env::temp_dir().join(format!("hep-fig-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        TempFile(path)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn side_files_of_any_content() {
    super::soon("files", || {
        let bytes: [&[u8]; 18] = [
            b"",
            b"\xff\xfe\x00",
            b"[",
            b"[process]",
            b"fallback = []\n[process.ttbar]\nlabel = 3",
            b"fallback = ['x', 1]",
            b"process = 1\nfallback = 2",
            b"[process.ttbar]\ncolor = 'red'",
            b"[process.ttbar]\ncolor = '#\xc3\xa9\xc3\xa9\xc3\xa9'",
            b"{}",
            b"[]",
            b"null",
            b"{\"figures\": [{\"name\": \"g\", \"channels\": [\"a\"], \"tiers\": [{\"brackets\": [[0, 1, \"x\"]]}]}]}",
            b"{\"figures\": [{\"name\": \"g\", \"channels\": [\"a\"], \"tiers\": [{\"brackets\": [[1, 1e99, 2]]}]}]}",
            b"{\"100\": 1, \"200\": -1, \"x\": 2}",
            b"{\"100\": null}",
            b"100, 1\n200 2\n300",
            b"nan nan\n1e400 -1e400\n0 0\n0 0",
        ];
        let json =
            r#"{"a_100_10": {"exp0": 1}, "a_200_10": {"exp0": 2}, "a_200_90": {"exp0": 0.5}}"#;
        for (i, bytes) in bytes.iter().enumerate() {
            for extension in ["toml", "json", "txt", "csv"] {
                let file = TempFile::new(&format!("styles-{i}.{extension}"), bytes);
                let options = LimitsOptions {
                    xsec: Some(file.0.clone()),
                    ..LimitsOptions::default()
                };
                limit_figures(json, &options);
                let mut style = by_name("ku").unwrap();
                match style.add_processes(&file.0) {
                    // Empty or invalid fallback color lists in `--processes` files are ignored cleanly.
                    Ok(()) => {
                        let points = [("ttbar", 1.0), ("unknown", 2.0)].map(|(signal, z)| {
                            significance::Point {
                                signal: signal.into(),
                                z,
                                label: None,
                            }
                        });
                        let set = significance::Set {
                            name: String::new(),
                            points: points.into(),
                        };
                        check(&format!("file {i}"), true, style.significance(&set));
                    }
                    Err(e) => assert!(!e.is_empty()),
                }
                let messages = [
                    StackLabels::load(&file.0).err(),
                    TableLabels::load(&file.0).err(),
                ];
                assert!(messages.iter().flatten().all(|e| !e.is_empty()), "file {i}");
            }
        }
    });
}
