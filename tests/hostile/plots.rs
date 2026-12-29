//! The binned specs (`hep-fig hist`, `hist2d`, `overlay`, `spectrum`, `massfit`) and what all specs share.

use hep_fig::plots::hist;

use super::soon;

fn draw_hist(spec: serde_json::Value) -> Result<String, String> {
    let text = spec.to_string();
    soon(&text.clone(), move || {
        hist::draw(&hist::HistSpec::from_json(&text)?).map(|canvas| canvas.svg())
    })
}

#[test]
fn an_error_far_beyond_the_axis_is_hatched_with_a_bounded_number_of_lines() {
    let svg = draw_hist(serde_json::json!({
        "edges": [0, 1, 2],
        "y_range": [0.0, 100.0],
        "histograms": [{"values": [50, 70], "errors": [10, 1e9], "error_style": "hatch"}]
    }))
    .unwrap();
    assert!(svg.len() < 20_000_000, "{} bytes", svg.len());
}
