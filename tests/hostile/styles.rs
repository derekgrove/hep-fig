//! The KU and Combine styles: stack, significance, cutflow, impacts, limits, z-score and point figures.

use hep_fig::styles::by_name;

/// Both limit figures of a limits JSON, as SVG.
fn limits(json: &'static str) -> Vec<String> {
    super::soon(json, move || {
        let limits = hep_fig::limits::parse(json, "limits").unwrap();
        let figures = by_name("ku").unwrap().limits(&limits).unwrap();
        let pages = figures.iter().flat_map(|figure| &figure.pages);
        pages.map(|page| page.svg()).collect()
    })
}

#[test]
fn a_limit_plane_of_any_size_is_drawn_on_a_bounded_grid() {
    for json in [
        r#"{"1e300": {"exp0": 1}, "-5": {"exp0": 2}, "0": {}}"#,
        // the smallest and largest masses a key can hold, which saturate as 64-bit numbers
        r#"{"9e99": {"exp0": 0.5}, "-9e99": {"exp0": 2}, "10000": {"exp0": 3}}"#,
        r#"{"a_9007199254740993_1": {"exp0": 0.5, "obs": 2}, "a_1_9007199254740993": {"exp0": 2}}"#,
        // three masses far apart that do span a triangle, for every kind of limit
        r#"{"a_900000000_0": {"exp0": 0.5, "exp+1": 0.6, "exp-1": 0.4, "obs": 0.5},
            "a_900000000_800000000": {"exp0": 2, "exp+1": 3, "exp-1": 1.5, "obs": 2},
            "a_10000_0": {"exp0": 0.1, "exp+1": 0.2, "exp-1": 0.05, "obs": 0.1}}"#,
    ] {
        let pages = limits(json);
        assert_eq!(pages.len(), 2, "{json}");
        for page in pages {
            assert!(
                page.ends_with("</svg>\n") && page.len() < 20_000_000,
                "{json}"
            );
        }
    }
}
