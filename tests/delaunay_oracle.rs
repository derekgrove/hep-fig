//! `render::delaunay` against stored outputs of the implementation it replaced (`tests/fixtures/delaunay_oracle.json`,
//! made by running that implementation as a black box): regular grids of many shapes, triangular mass grids with and
//! without holes, the TGraph2D inputs and bin centres of the limits figures, uneven and jittered grids, random,
//! collinear and nearly collinear points, duplicates, and 0 to 4 points.
//!
//! Required: the same triangles (as point sets where points are duplicated, since which copy survives is arbitrary in
//! the oracle), the same number of triangles, and for every query that is not degenerate (within 1e-12 of a hull
//! edge or of a triangle made of three nearly collinear points) the same zero / non-zero value, equal to 1e-13 of the
//! largest |z|. Values agree bit for bit where both compute a triangle's weights from the same vertex; the oracle's
//! choice of that vertex follows its internal bookkeeping, so elsewhere they can differ in the last bits. The
//! counts are printed with `cargo test --test delaunay_oracle -- --nocapture`.

use std::collections::HashSet;

use hep_fig::render::delaunay::{triangulate, Interpolator};
use serde_json::Value;

fn floats(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_f64().unwrap())
        .collect()
}

fn normalised(v: &[f64]) -> Vec<f64> {
    let (lo, hi) = v
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &a| {
            (lo.min(a), hi.max(a))
        });
    let (o, s) = (-(hi + lo) / 2.0, 1.0 / (hi - lo));
    v.iter().map(|a| (a + o) * s).collect()
}

fn sorted(mut t: Vec<[usize; 3]>) -> Vec<[usize; 3]> {
    for t in t.iter_mut() {
        t.sort_unstable();
    }
    t.sort_unstable();
    t
}

#[test]
fn matches_the_oracle() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/delaunay_oracle.json"
    ))
    .unwrap();
    let doc: Value = serde_json::from_str(&text).unwrap();
    let (mut queries, mut identical, mut checked, mut worst) = (0, 0, 0, 0.0f64);
    let mut failures = Vec::new();
    let cases = doc["cases"].as_array().unwrap();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let (x, y, z) = (floats(&case["x"]), floats(&case["y"]), floats(&case["z"]));
        let n = x.len().min(y.len()).min(z.len());
        let expected: Vec<[usize; 3]> = case["triangles"]
            .as_array()
            .unwrap()
            .chunks(3)
            .map(|t| [0, 1, 2].map(|i| t[i].as_u64().unwrap() as usize))
            .collect();
        let it = Interpolator::new(&x, &y, &z);
        if it.triangles() as u64 != case["ntriangles"].as_u64().unwrap() {
            failures.push(format!(
                "{name}: {} triangles, the oracle {}",
                it.triangles(),
                expected.len()
            ));
            continue;
        }
        let pts: Vec<[f64; 2]> = if it.triangles() == 0 {
            Vec::new()
        } else {
            let (xn, yn) = (normalised(&x[..n]), normalised(&y[..n]));
            xn.into_iter().zip(yn).map(|(a, b)| [a, b]).collect()
        };
        let ours = sorted(triangulate(&pts));
        let distinct: HashSet<(u64, u64)> =
            (0..n).map(|i| (x[i].to_bits(), y[i].to_bits())).collect();
        let duplicated = distinct.len() < n;
        let same = if duplicated {
            let at = |t: &[usize; 3]| {
                let mut c = t.map(|i| (pts[i][0].to_bits(), pts[i][1].to_bits()));
                c.sort_unstable();
                c
            };
            let mut a: Vec<_> = ours.iter().map(at).collect();
            let mut b: Vec<_> = expected.iter().map(at).collect();
            a.sort_unstable();
            b.sort_unstable();
            a == b
        } else {
            ours == expected
        };
        if !same {
            failures.push(format!("{name}: triangles differ"));
        }
        let degenerate: HashSet<u64> = case["degenerate"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i.as_u64().unwrap())
            .collect();
        let zmax = z[..n].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        for (i, (q, bits)) in case["q"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["values"].as_array().unwrap())
            .enumerate()
        {
            let q = floats(q);
            let (ours, theirs) = (
                it.interpolate(q[0], q[1]),
                f64::from_bits(bits.as_u64().unwrap()),
            );
            queries += 1;
            identical += (ours.to_bits() == theirs.to_bits()) as usize;
            if duplicated || degenerate.contains(&(i as u64)) {
                continue;
            }
            checked += 1;
            let diff = (ours - theirs).abs() / zmax.max(f64::MIN_POSITIVE);
            worst = worst.max(diff);
            if (ours == 0.0) != (theirs == 0.0) || diff > 1e-13 {
                failures.push(format!(
                    "{name}: at ({}, {}) {ours:e}, the oracle {theirs:e}",
                    q[0], q[1]
                ));
            }
        }
    }
    println!(
        "{} cases, {queries} queries: {identical} bit-identical; {checked} checked, worst |difference| / max|z| = {worst:e}",
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
