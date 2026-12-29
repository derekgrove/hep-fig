//! The fit workflows (`hep-fig stack`, `limits`, `impacts`, ...) and what they compute.

use hep_fig::shapes::garwood;

use super::soon;

#[test]
fn garwood_intervals_of_huge_counts_are_quick_and_continuous() {
    let (below, above) = soon("garwood", || (garwood(0.999e9), garwood(1.001e9)));
    // sqrt(n) below and 1 + sqrt(n + 1) above, whichever way they are computed
    for (n, (lo, hi)) in [(0.999e9f64, below), (1.001e9, above)] {
        assert!((lo - n.sqrt()).abs() < 1e-4, "{n}: {lo}");
        assert!((hi - 1.0 - (n + 1.0).sqrt()).abs() < 1e-4, "{n}: {hi}");
    }
    assert_eq!(soon("garwood", || garwood(1e300)).0, 1e150);
    for n in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(garwood(n), (0.0, 0.0));
    }
}
