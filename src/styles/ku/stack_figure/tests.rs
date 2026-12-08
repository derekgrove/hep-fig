//! Unit tests for the KU stack figure: unfloored SM total, negative-component inclusion,
//! correlated `total_background` uncertainties, unclipped log-scale ceiling, asymmetric Garwood
//! data error bars, safe non-positive denominator handling, legend/ticks, and rendering.
// the vectors' data errors are square roots of counts, e.g. sqrt(2), not stand-ins for the constants
#![allow(clippy::approx_constant)]

use super::*;
use crate::groups::Pattern;
use crate::stack::StackData;
use crate::styles::Style;

/// One test case for `stack_up`, `LogScale`, `quotients`, and `quotient_range`.
struct Vector {
    name: &'static str,
    backgrounds: &'static [(&'static str, &'static [f64], &'static [f64])],
    data: (&'static [f64], &'static [f64]),
    order: &'static [&'static str],
    floor: f64,
    tops: &'static [&'static [f64]],
    model: &'static [f64],
    spread: &'static [f64],
    valid: &'static [bool],
    ratio: &'static [f64],
    ratio_err: &'static [f64],
    power: i32,
}

fn series(name: &str, values: &[f64], errors: &[f64]) -> Series {
    Series {
        name: name.into(),
        values: values.to_vec(),
        errors: errors.to_vec(),
    }
}

impl Vector {
    fn backgrounds(&self) -> Vec<Series> {
        self.backgrounds
            .iter()
            .map(|(name, v, e)| series(name, v, e))
            .collect()
    }
    fn data(&self) -> Series {
        series("data", self.data.0, self.data.1)
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn all_near(what: &str, got: &[f64], want: &[f64]) {
    assert!(
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| near(*a, *b)),
        "{what}: {got:?} != {want:?}"
    );
}

fn vectors() -> Vec<Vector> {
    vec![
        Vector {
            name: "basic",
            backgrounds: &[
                ("top", &[10.0, 20.0, 5.0], &[1.0, 2.0, 0.5]),
                ("diboson", &[40.0, 30.0, 25.0], &[4.0, 3.0, 2.5]),
            ],
            data: (
                &[52.0, 47.0, 33.0],
                &[7.211102550927978, 6.855654600401044, 5.744562646538029],
            ),
            order: &["diboson", "top"],
            floor: 5.0,
            tops: &[&[50.0, 50.0, 30.0], &[10.0, 20.0, 5.0]],
            model: &[50.0, 50.0, 30.0],
            spread: &[4.123105625617661, 3.605551275463989, 2.5495097567963922],
            valid: &[true, true, true],
            ratio: &[1.04, 0.94, 1.1],
            ratio_err: &[
                0.16779415961230593,
                0.15295332621424093,
                0.21308579388489404,
            ],
            power: 0,
        },
        Vector {
            name: "tie_keeps_input_order",
            backgrounds: &[
                ("top", &[10.0, 20.0, 5.0], &[1.0, 1.0, 1.0]),
                ("boson", &[5.0, 20.0, 10.0], &[1.0, 1.0, 1.0]),
                ("triboson", &[1.0, 1.0, 1.0], &[0.1, 0.1, 0.1]),
            ],
            data: (
                &[30.0, 40.0, 20.0],
                &[5.477225575051661, 6.324555320336759, 4.47213595499958],
            ),
            order: &["top", "boson", "triboson"],
            floor: 1.0,
            tops: &[&[16.0, 41.0, 16.0], &[6.0, 21.0, 11.0], &[1.0, 1.0, 1.0]],
            model: &[16.0, 41.0, 16.0],
            spread: &[1.4177446878757824, 1.4177446878757824, 1.4177446878757824],
            valid: &[true, true, true],
            ratio: &[1.875, 0.975609756097561, 1.25],
            ratio_err: &[
                0.38051366521330415,
                0.15790332612819863,
                0.30065439695146656,
            ],
            power: 0,
        },
        Vector {
            name: "zeros_not_inflated",
            backgrounds: &[
                ("top", &[3.0, 0.0, 0.7, 12.0], &[0.3, 0.0, 0.2, 1.0]),
                ("diboson", &[0.0, 2.0, 0.0, 5.0], &[0.0, 0.5, 0.0, 0.8]),
            ],
            data: (
                &[4.0, 2.0, 0.0, 15.0],
                &[2.0, 1.4142135623730951, 0.0, 3.872983346207417],
            ),
            order: &["top", "diboson"],
            floor: 0.7,
            tops: &[&[3.0, 2.0, 0.7, 17.0], &[0.0, 2.0, 0.0, 5.0]],
            model: &[3.0, 2.0, 0.7, 17.0],
            spread: &[0.3, 0.5, 0.2, 1.2806248474865698],
            valid: &[true, true, true, true],
            ratio: &[4.0 / 3.0, 1.0, 0.0, 15.0 / 17.0],
            ratio_err: &[0.679_869_268_479_038, 0.75, 0.0, 0.23732080552916607],
            power: 0,
        },
        Vector {
            name: "floor_from_data",
            backgrounds: &[
                ("top", &[3.0, 0.0, 8.0], &[0.3, 0.0, 1.0]),
                ("diboson", &[2.0, 0.0, 5.0], &[0.2, 0.0, 0.5]),
            ],
            data: (
                &[4.0, 0.2, 15.0],
                &[2.0, 0.4472135954999579, 3.872983346207417],
            ),
            order: &["top", "diboson"],
            floor: 0.2,
            tops: &[&[5.0, 0.0, 13.0], &[2.0, 0.0, 5.0]],
            model: &[5.0, 0.0, 13.0],
            spread: &[0.36055512754639896, 0.0, 1.118033988749895],
            valid: &[true, false, true],
            ratio: &[0.8, 0.0, 15.0 / 13.0],
            ratio_err: &[0.40413859009008285, 0.0, 0.3140139180519975],
            power: 0,
        },
        Vector {
            name: "negative_background",
            backgrounds: &[
                ("top", &[3.0, -1.5, 8.0], &[0.3, 0.4, 1.0]),
                ("diboson", &[2.0, 0.6, 5.0], &[0.2, 0.1, 0.5]),
            ],
            data: (&[4.0, 1.0, 15.0], &[2.0, 1.0, 3.872983346207417]),
            order: &["top", "diboson"],
            floor: 0.6,
            tops: &[&[5.0, 0.6, 13.0], &[2.0, 0.6, 5.0]],
            model: &[5.0, -0.9, 13.0],
            spread: &[0.36055512754639896, 0.4123105625617661, 1.118033988749895],
            valid: &[true, false, true],
            ratio: &[0.8, 0.0, 15.0 / 13.0],
            ratio_err: &[0.40413859009008285, 0.0, 0.3140139180519975],
            power: 0,
        },
        Vector {
            name: "all_zero_backgrounds",
            backgrounds: &[("top", &[0.0, 0.0, 0.0], &[0.0, 0.0, 0.0])],
            data: (
                &[1.0, 2.0, 3.0],
                &[1.0, 1.4142135623730951, 1.7320508075688772],
            ),
            order: &["top"],
            floor: 1.0,
            tops: &[&[0.0, 0.0, 0.0]],
            model: &[0.0, 0.0, 0.0],
            spread: &[0.0, 0.0, 0.0],
            valid: &[false, false, false],
            ratio: &[0.0, 0.0, 0.0],
            ratio_err: &[0.0, 0.0, 0.0],
            power: 0,
        },
        Vector {
            name: "all_zero",
            backgrounds: &[("top", &[0.0, 0.0, 0.0], &[0.0, 0.0, 0.0])],
            data: (&[0.0, 0.0, 0.0], &[0.0, 0.0, 0.0]),
            order: &["top"],
            floor: 0.1,
            tops: &[&[0.0, 0.0, 0.0]],
            model: &[0.0, 0.0, 0.0],
            spread: &[0.0, 0.0, 0.0],
            valid: &[false, false, false],
            ratio: &[0.0, 0.0, 0.0],
            ratio_err: &[0.0, 0.0, 0.0],
            power: 0,
        },
        Vector {
            name: "all_negative",
            backgrounds: &[("top", &[-1.0, -2.0, -3.0], &[0.0, 0.0, 0.0])],
            data: (&[-1.0, 0.0, 0.0], &[1.0, 0.0, 0.0]),
            order: &["top"],
            floor: 0.1,
            tops: &[&[0.0, 0.0, 0.0]],
            model: &[-1.0, -2.0, -3.0],
            spread: &[0.0, 0.0, 0.0],
            valid: &[false, false, false],
            ratio: &[0.0, 0.0, 0.0],
            ratio_err: &[0.0, 0.0, 0.0],
            power: 0,
        },
        Vector {
            name: "small_floor_clamped_to_half",
            backgrounds: &[
                ("top", &[0.01, 2.0, 30.0], &[0.01, 0.2, 3.0]),
                ("diboson", &[0.3, 0.02, 3.0], &[0.1, 0.01, 0.3]),
            ],
            data: (
                &[1.0, 2.0, 30.0],
                &[1.0, 1.4142135623730951, 5.477225575051661],
            ),
            order: &["top", "diboson"],
            floor: 0.01,
            tops: &[&[0.31, 2.02, 33.0], &[0.3, 0.02, 3.0]],
            model: &[0.31, 2.02, 33.0],
            spread: &[0.1004987562112089, 0.2002498439450079, 3.014962686336267],
            valid: &[true, true, true],
            ratio: &[3.2258064516129035, 0.9900990099009901, 0.9090909090909091],
            ratio_err: &[3.391086521706623, 0.7069525108922811, 0.18559807452012642],
            power: 0,
        },
        Vector {
            name: "floor_between_half_and_one",
            backgrounds: &[
                ("top", &[0.7, 2.0, 30.0], &[0.1, 0.2, 3.0]),
                ("diboson", &[0.8, 1.2, 3.0], &[0.1, 0.1, 0.3]),
            ],
            data: (
                &[1.0, 2.0, 30.0],
                &[1.0, 1.4142135623730951, 5.477225575051661],
            ),
            order: &["top", "diboson"],
            floor: 0.7,
            tops: &[&[1.5, 3.2, 33.0], &[0.8, 1.2, 3.0]],
            model: &[1.5, 3.2, 33.0],
            spread: &[0.14142135623730953, 0.223606797749979, 3.014962686336267],
            valid: &[true, true, true],
            ratio: &[0.6666666666666666, 0.625, 0.9090909090909091],
            ratio_err: &[0.6696230743697494, 0.4440944140977372, 0.18559807452012642],
            power: 0,
        },
        Vector {
            name: "large_counts",
            backgrounds: &[
                (
                    "top",
                    &[200000.0, 150000.0, 30000.0, 800.0],
                    &[2000.0, 1000.0, 300.0, 30.0],
                ),
                (
                    "ttbar",
                    &[50000.0, 90000.0, 10000.0, 50.0],
                    &[500.0, 900.0, 100.0, 5.0],
                ),
            ],
            data: (
                &[240000.0, 250000.0, 42000.0, 820.0],
                &[
                    489.89794855663564,
                    500.0,
                    204.93901531919198,
                    28.635642126552707,
                ],
            ),
            order: &["top", "ttbar"],
            floor: 50.0,
            tops: &[
                &[250000.0, 240000.0, 40000.0, 850.0],
                &[50000.0, 90000.0, 10000.0, 50.0],
            ],
            model: &[250000.0, 240000.0, 40000.0, 850.0],
            spread: &[
                2061.5528128088304,
                1345.362404707371,
                316.22776601683796,
                30.4138126514911,
            ],
            valid: &[true, true, true, true],
            ratio: &[0.96, 1.0416666666666667, 1.05, 0.9647058823529412],
            ratio_err: &[
                0.008155292759919781,
                0.006199764352662881,
                0.009754806507563336,
                0.048233258658457734,
            ],
            power: 0,
        },
        Vector {
            name: "ratio_inside_band",
            backgrounds: &[("top", &[100.0, 100.0, 100.0], &[1.0, 1.0, 1.0])],
            data: (&[101.0, 99.0, 100.0], &[1.0, 1.0, 1.0]),
            order: &["top"],
            floor: 99.0,
            tops: &[&[100.0, 100.0, 100.0]],
            model: &[100.0, 100.0, 100.0],
            spread: &[1.0, 1.0, 1.0],
            valid: &[true, true, true],
            ratio: &[1.01, 0.99, 1.0],
            ratio_err: &[
                0.014213022197970424,
                0.014071602609511114,
                0.01414213562373095,
            ],
            power: 0,
        },
        Vector {
            name: "ratio_wide",
            backgrounds: &[("top", &[10.0, 10.0, 10.0], &[1.0, 1.0, 1.0])],
            data: (&[3.0, 25.0, 10.0], &[1.7, 5.0, 3.2]),
            order: &["top"],
            floor: 3.0,
            tops: &[&[10.0, 10.0, 10.0]],
            model: &[10.0, 10.0, 10.0],
            spread: &[1.0, 1.0, 1.0],
            valid: &[true, true, true],
            ratio: &[0.3, 2.5, 1.0],
            ratio_err: &[0.17262676501632068, 0.5590169943749475, 0.3352610922848042],
            power: 0,
        },
        Vector {
            name: "ratio_low_clamped_to_0p01",
            backgrounds: &[("top", &[10.0, 10.0, 10.0], &[1.0, 1.0, 1.0])],
            data: (&[1.0, 12.0, 10.0], &[1.0, 3.5, 3.2]),
            order: &["top"],
            floor: 1.0,
            tops: &[&[10.0, 10.0, 10.0]],
            model: &[10.0, 10.0, 10.0],
            spread: &[1.0, 1.0, 1.0],
            valid: &[true, true, true],
            ratio: &[0.1, 1.2, 1.0],
            ratio_err: &[0.1004987562112089, 0.37, 0.3352610922848042],
            power: 0,
        },
        Vector {
            name: "zero_data_with_error",
            backgrounds: &[("top", &[2.0, 10.0, 10.0], &[0.5, 1.0, 1.0])],
            data: (&[0.0, 11.0, 9.0], &[1.84, 3.3, 3.0]),
            order: &["top"],
            floor: 2.0,
            tops: &[&[2.0, 10.0, 10.0]],
            model: &[2.0, 10.0, 10.0],
            spread: &[0.5, 1.0, 1.0],
            valid: &[true, true, true],
            ratio: &[0.0, 1.1, 0.9],
            ratio_err: &[0.92, 0.3478505426185217, 0.3132091952673165],
            power: 0,
        },
        Vector {
            name: "zero_data_no_error",
            backgrounds: &[("top", &[2.0, 10.0, 10.0], &[0.5, 1.0, 1.0])],
            data: (&[0.0, 11.0, 9.0], &[0.0, 3.3, 3.0]),
            order: &["top"],
            floor: 2.0,
            tops: &[&[2.0, 10.0, 10.0]],
            model: &[2.0, 10.0, 10.0],
            spread: &[0.5, 1.0, 1.0],
            valid: &[true, true, true],
            ratio: &[0.0, 1.1, 0.9],
            ratio_err: &[0.0, 0.3478505426185217, 0.3132091952673165],
            power: 0,
        },
        Vector {
            name: "data_error_below_zero",
            backgrounds: &[("top", &[2.0, 10.0, 10.0], &[0.5, 1.0, 1.0])],
            data: (&[1.0, 11.0, 9.0], &[1.5, 3.3, 3.0]),
            order: &["top"],
            floor: 1.0,
            tops: &[&[2.0, 10.0, 10.0]],
            model: &[2.0, 10.0, 10.0],
            spread: &[0.5, 1.0, 1.0],
            valid: &[true, true, true],
            ratio: &[0.5, 1.1, 0.9],
            ratio_err: &[0.7603453162872774, 0.3478505426185217, 0.3132091952673165],
            power: 0,
        },
        Vector {
            name: "ratio_huge_exponent",
            backgrounds: &[("top", &[1.0, 1.0, 1.0], &[0.1, 0.1, 0.1])],
            data: (&[200000.0, 1.0, 1.0], &[400.0, 1.0, 1.0]),
            order: &["top"],
            floor: 1.0,
            tops: &[&[1.0, 1.0, 1.0]],
            model: &[1.0, 1.0, 1.0],
            spread: &[0.1, 0.1, 0.1],
            valid: &[true, true, true],
            ratio: &[200000.0, 1.0, 1.0],
            ratio_err: &[20003.999600079984, 1.004987562112089, 1.004987562112089],
            power: 3,
        },
        Vector {
            name: "unknown_processes_fallback",
            backgrounds: &[
                ("procA", &[5.0, 6.0, 7.0], &[1.0, 1.0, 1.0]),
                ("procB", &[1.0, 2.0, 3.0], &[0.5, 0.5, 0.5]),
                ("top", &[2.0, 2.0, 2.0], &[0.1, 0.1, 0.1]),
            ],
            data: (
                &[8.0, 10.0, 12.0],
                &[2.8284271247461903, 3.1622776601683795, 3.4641016151377544],
            ),
            order: &["procA", "procB", "top"],
            floor: 1.0,
            tops: &[&[8.0, 10.0, 12.0], &[3.0, 4.0, 5.0], &[2.0, 2.0, 2.0]],
            model: &[8.0, 10.0, 12.0],
            spread: &[1.1224972160321824, 1.1224972160321824, 1.1224972160321824],
            valid: &[true, true, true],
            ratio: &[1.0, 1.0, 1.0],
            ratio_err: &[0.3803781013675735, 0.3355592347112504, 0.30345235760055206],
            power: 0,
        },
        Vector {
            name: "one_channel",
            backgrounds: &[("top", &[5.0], &[1.0])],
            data: (&[6.0], &[2.449489742783178]),
            order: &["top"],
            floor: 5.0,
            tops: &[&[5.0]],
            model: &[5.0],
            spread: &[1.0],
            valid: &[true],
            ratio: &[1.2],
            ratio_err: &[0.5455272678794342],
            power: 0,
        },
        Vector {
            name: "all_same_tick_labels",
            backgrounds: &[("top", &[5.0, 6.0, 7.0, 8.0], &[1.0, 1.0, 1.0, 1.0])],
            data: (
                &[5.0, 7.0, 6.0, 9.0],
                &[2.23606797749979, 2.6457513110645907, 2.449489742783178, 3.0],
            ),
            order: &["top"],
            floor: 5.0,
            tops: &[&[5.0, 6.0, 7.0, 8.0]],
            model: &[5.0, 6.0, 7.0, 8.0],
            spread: &[1.0, 1.0, 1.0, 1.0],
            valid: &[true, true, true, true],
            ratio: &[1.0, 1.1666666666666667, 0.8571428571428571, 1.125],
            ratio_err: &[
                0.4898979485566356,
                0.4819264325804854,
                0.370732696420101,
                0.40050017556175926,
            ],
            power: 0,
        },
        Vector {
            name: "legend_3_backgrounds",
            backgrounds: &[
                ("top", &[9.0, 3.0, 2.0], &[0.5, 0.2, 0.3]),
                ("boson", &[6.0, 2.0, 2.0], &[0.5, 0.2, 0.3]),
                ("diboson", &[3.0, 1.0, 2.0], &[0.5, 0.2, 0.3]),
            ],
            data: (
                &[18.0, 6.0, 6.0],
                &[4.242640687119285, 2.449489742783178, 2.449489742783178],
            ),
            order: &["top", "boson", "diboson"],
            floor: 1.0,
            tops: &[&[18.0, 6.0, 6.0], &[9.0, 3.0, 4.0], &[3.0, 1.0, 2.0]],
            model: &[18.0, 6.0, 6.0],
            spread: &[0.8660254037844386, 0.3464101615137755, 0.5196152422706632],
            valid: &[true, true, true],
            ratio: &[1.0, 1.0, 1.0],
            ratio_err: &[0.24056261216234406, 0.412310562561766, 0.41733280085163044],
            power: 0,
        },
    ]
}

/// A frame the size of the upper pad's (only the scales' numbers are looked at here).
fn upper_frame() -> Frame {
    UPPER.frame(0.10, 0.01)
}

#[test]
fn preparation_t1() {
    for v in vectors() {
        let backgrounds = v.backgrounds();
        let data = v.data();
        let s = stack_up(&backgrounds, &data, &data.errors, None);
        let order: Vec<&str> = s
            .order
            .iter()
            .map(|&k| backgrounds[k].name.as_str())
            .collect();
        assert_eq!(order, v.order, "{}", v.name);
        assert!(
            near(s.floor, v.floor),
            "{}: floor {} != {}",
            v.name,
            s.floor,
            v.floor
        );
        assert_eq!(s.tops.len(), v.tops.len(), "{}", v.name);
        for (got, want) in s.tops.iter().zip(v.tops) {
            all_near(v.name, got, want);
        }
        all_near(v.name, &s.model, v.model);
        all_near(v.name, &s.spread, v.spread);
        let scale = LogScale::new(s.floor, s.largest, upper_frame());
        // Ceiling must strictly exceed every drawn upper extent (stack top, SM total + spread, data + err)
        for b in 0..data.values.len() {
            if s.largest > 0.0 {
                assert!(scale.high > s.tops[0][b], "{}: top clips ceiling", v.name);
                assert!(
                    scale.high > s.model[b] + s.spread[b],
                    "{}: bkg unc clips ceiling",
                    v.name
                );
                if data.values[b] > 0.0 {
                    assert!(
                        scale.high > data.values[b] + data.errors[b],
                        "{}: data err clips ceiling",
                        v.name
                    );
                }
            }
        }
    }
}

#[test]
fn ratio_t2() {
    for v in vectors() {
        let data = v.data();
        let s = stack_up(&v.backgrounds(), &data, &data.errors, None);
        let q = quotients(&data, &data.errors, &data.errors, &s.model, &s.spread);
        assert_eq!(
            q.iter().map(|q| q.valid).collect::<Vec<_>>(),
            v.valid,
            "{}",
            v.name
        );
        all_near(v.name, &q.iter().map(|q| q.r).collect::<Vec<_>>(), v.ratio);
        all_near(
            v.name,
            &q.iter().map(|q| q.err_lo).collect::<Vec<_>>(),
            v.ratio_err,
        );
        all_near(
            v.name,
            &q.iter().map(|q| q.err_hi).collect::<Vec<_>>(),
            v.ratio_err,
        );
        let (low, high) = quotient_range(&q);
        assert!(
            low <= 0.6 && high >= 1.4 && low.is_finite() && high.is_finite(),
            "{}: {low} {high}",
            v.name
        );
        let (majors, _) = linear_ticks(low, high, 5, 5);
        assert_eq!(label_power(&majors), v.power, "{}", v.name);
    }
}

#[test]
fn ratio_range_worked_example() {
    let q = [
        (1.0810811, 0.5476016),
        (0.74074074, 0.54144731),
        (0.0, 0.0),
        (0.88235294, 0.23732081),
    ];
    let q: Vec<Quotient> = q
        .iter()
        .map(|&(r, err)| Quotient {
            r,
            err_lo: err,
            err_hi: err,
            valid: true,
        })
        .collect();
    let (low, high) = quotient_range(&q);
    assert!(
        (low - 0.1278240).abs() < 1e-6 && (high - 1.7001521).abs() < 1e-6,
        "{low} {high}"
    );
    // nothing counts: exactly [0.6, 1.4]; a lone zero with an error counts
    assert_eq!(
        quotient_range(&[Quotient {
            r: 0.0,
            err_lo: 0.0,
            err_hi: 0.0,
            valid: true
        }]),
        (0.6, 1.4)
    );
    assert_eq!(
        quotient_range(&[Quotient {
            r: 99.0,
            err_lo: 1.0,
            err_hi: 1.0,
            valid: false
        }]),
        (0.6, 1.4)
    );
    assert_eq!(quotient_range(&[]), (0.6, 1.4));
    let (low, high) = quotient_range(&[Quotient {
        r: 0.0,
        err_lo: 0.0,
        err_hi: 2.0,
        valid: true,
    }]);
    assert!(low == 0.01 && near(high, 2.1), "{low} {high}");
}

#[test]
fn ratio_range_low_end_at_most_1e9() {
    // every point far above 1e9: the low end is taken as 1e9 before the 5% room
    let (r, err) = (5e10, 1e8);
    let (low, high) = quotient_range(&[Quotient {
        r,
        err_lo: err,
        err_hi: err,
        valid: true,
    }]);
    let room = 0.05 * (r + err - 1e9);
    assert_eq!(low, 0.01);
    assert!(near(high, r + err + room), "{high}");
}

/// N, box bottom, the first two symbol rows, symbol half height, data bar, text baselines.
type KeyCase = (usize, f64, [f64; 2], f64, f64, &'static [f64]);

#[test]
fn legend_t3() {
    let cases: [KeyCase; 7] = [
        (
            1,
            0.71,
            [34.23, 52.29],
            6.321,
            5.418,
            &[38.0, 56.0, 74.0, 92.0],
        ),
        (
            2,
            0.653333333333,
            [34.328, 52.584],
            6.3896,
            5.4768,
            &[38.0, 56.0, 74.0, 93.0, 111.0],
        ),
        (
            3,
            0.596666666667,
            [34.393333, 52.78],
            6.435333333,
            5.516,
            &[38.0, 56.0, 75.0, 93.0, 112.0, 130.0],
        ),
        (
            5,
            0.483333333333,
            [34.475, 53.025],
            6.4925,
            5.565,
            &[38.0, 57.0, 75.0, 94.0, 112.0, 131.0, 149.0, 168.0],
        ),
        (
            8,
            0.313333333333,
            [34.541818, 53.225455],
            6.539272727,
            5.605090909,
            &[
                38.0, 57.0, 76.0, 94.0, 113.0, 132.0, 150.0, 169.0, 188.0, 206.0, 225.0,
            ],
        ),
        (
            12,
            0.0866666666667,
            [34.589333, 53.368],
            6.572533333,
            5.6336,
            &[
                38.0, 57.0, 76.0, 95.0, 113.0, 132.0, 151.0, 170.0, 189.0, 207.0, 226.0, 245.0,
                264.0, 282.0, 301.0,
            ],
        ),
        (
            16,
            -0.14,
            [34.616842, 53.450526],
            6.591789474,
            5.650105263,
            &[
                38.0, 57.0, 76.0, 95.0, 114.0, 133.0, 151.0, 170.0, 189.0, 208.0, 227.0, 246.0,
                264.0, 283.0, 302.0, 321.0, 340.0, 359.0, 377.0,
            ],
        ),
    ];
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
    for (n, bottom, rows, half, bar, baselines) in cases {
        let g = KeyGrid::new(n);
        assert!((g.bottom - bottom).abs() < 1e-11, "{n}: {}", g.bottom);
        assert!(
            close(g.middle(0), rows[0]) && close(g.middle(1), rows[1]),
            "{n}"
        );
        assert!(close(g.half_height(), half) && close(g.bar(), bar), "{n}");
        assert_eq!(
            (0..n + 3).map(|j| g.baseline(j)).collect::<Vec<_>>(),
            baselines,
            "{n}"
        );
    }
    // the symbol column and the text
    assert!(((KEY_LEFT + KEY_SYMBOL / 2.0) * W - 1080.885).abs() < 1e-9);
    assert!((KEY_SYMBOL * 0.35 * W - 11.5115).abs() < 1e-9);
    assert_eq!(pix((KEY_LEFT + KEY_SYMBOL) * W), 1097.0);
}

#[test]
fn log_ticks_t4() {
    let ticks = |low: f64, high: f64| {
        LogScale {
            low,
            high,
            frame: upper_frame(),
        }
        .ticks()
    };
    let shown = |t: &[(f64, bool)]| {
        t.iter()
            .map(|&(v, major)| (format!("{v}"), major))
            .collect::<Vec<_>>()
    };
    let plain = |vals: &[f64], majors: &[f64]| {
        vals.iter()
            .map(|v| (format!("{v}"), majors.contains(v)))
            .collect::<Vec<_>>()
    };
    let basic = ticks(4.5, 93.6);
    assert_eq!(
        shown(&basic),
        plain(
            &[5., 6., 7., 8., 9., 10., 20., 30., 40., 50., 60., 70., 80., 90.],
            &[10.]
        )
    );
    let z = ticks(0.63, 27.0);
    assert_eq!(z.len(), 14);
    assert_eq!(
        z.iter()
            .filter(|t| t.1)
            .map(|t| decade_label(t.0))
            .collect::<Vec<_>>(),
        ["1", "10"]
    );
    assert!(ticks(0.5, 0.0).is_empty());
    assert_eq!(ticks(0.5, 54.0).len(), 19);
    let large = ticks(45.0, 450000.0);
    assert_eq!(large.len(), 36);
    let labels: Vec<String> = large
        .iter()
        .filter(|t| t.1)
        .map(|t| decade_label(t.0))
        .collect();
    assert_eq!(labels, ["10^{2}", "10^{3}", "10^{4}", "10^{5}"]);
    assert_eq!(shown(&ticks(89.1, 181.8)), plain(&[90., 100.], &[100.]));
    let huge = ticks(0.9, 360000.0);
    assert_eq!(
        (huge.len(), huge[0].0, huge.last().unwrap().0),
        (49, 0.9, 300000.0)
    );
    assert_eq!(decade_label(0.1), "10^{-1}");
    // an infinite top stops at the last finite decade
    assert!(ticks(0.5, f64::INFINITY).len() < 9 * 320);
}

#[test]
fn log_rows_clamped_and_free() {
    let f = upper_frame();
    let s = LogScale {
        low: 1.0,
        high: 100.0,
        frame: f,
    };
    assert!((s.row(10.0) - 0.5 * (f.top + f.bottom)).abs() < 1e-9);
    assert_eq!(
        (s.row(1e4), s.row(1e-3), s.row(0.0)),
        (f.top, f.bottom, f.bottom)
    );
    assert!(s.row_free(1e4) < f.top && s.row_free(-1.0) == f64::INFINITY);
    // nothing positive anywhere: the top is 0 and every value sits on the bottom edge
    let flat = LogScale::new(0.1, 0.0, f);
    assert_eq!(
        (flat.high, flat.row(0.1), flat.row(42.0)),
        (0.0, f.bottom, f.bottom)
    );
}

#[test]
fn ratio_ticks_t5() {
    for (low, high, majors, minors) in [
        (0.6, 1.4, vec!["0.6", "0.8", "1", "1.2", "1.4"], 17),
        (0.127823970839, 1.70015214513, vec!["0.5", "1", "1.5"], 16),
        (0.01, 1.4, vec!["0.5", "1"], 14),
        (0.01, 3.20559918234, vec!["1", "2", "3"], 16),
        (
            0.01,
            231004.199829,
            vec!["50000", "100000", "150000", "200000"],
            23,
        ),
        (
            0.581584088496,
            1.4184159115,
            vec!["0.6", "0.8", "1", "1.2", "1.4"],
            17,
        ),
    ] {
        let (got, minor) = linear_ticks(low, high, 5, 5);
        assert_eq!(
            got.iter().map(|v| number(*v)).collect::<Vec<_>>(),
            majors,
            "{low} {high}"
        );
        assert_eq!(minor.len(), minors, "{low} {high}");
    }
    assert_eq!(label_power(&[50000.0, 100000.0, 150000.0, 200000.0]), 3);
    assert_eq!(label_power(&[2e10, 4e10]), 9);
    assert_eq!(label_power(&[0.5, 1.0, 99999.0]), 0);
}

const CHANNELS: [&str; 3] = [
    "Bin_Run2_2L_Bronze_0J_P250_R75_M0_10_OS_ee",
    "Bin_Run2_2L_Bronze_0J_P250_R75_M0_10_OS_mumu",
    "Bin_Run2_2L_Bronze_0J_P250_R75_M0_10_OS_emu",
];

/// Draw with a fresh style, the spec's single group and fit.
fn render(stack: StackData, fit: &str) -> (Ku, Result<Canvas, String>) {
    let group = Pattern {
        name: "Run2_2L_Bronze_0J".into(),
        include: vec!["Run2_2L_Bronze_0J".into()],
        exclude: Vec::new(),
    };
    let all = [group.clone()];
    let ku = Ku::new();
    let out = ku.stack(&StackFigure {
        group: &group,
        all_groups: &all,
        labels: None,
        fit,
        stack,
    });
    (ku, out)
}

fn stack_data(channels: Vec<String>, backgrounds: Vec<Series>, data: Option<Series>) -> StackData {
    StackData {
        channels,
        backgrounds,
        signals: Vec::new(),
        data,
        data_errors: None,
        total_background: None,
    }
}

fn basic() -> StackData {
    let v = &vectors()[0];
    assert_eq!(v.name, "basic");
    stack_data(
        CHANNELS.iter().map(|c| c.to_string()).collect(),
        v.backgrounds(),
        Some(v.data()),
    )
}

#[test]
fn refusals_t6() {
    let group = "group Run2_2L_Bronze_0J";
    let mut no_data = basic();
    no_data.data = None;
    let msg = |s: StackData| render(s, "fit_b").1.err();
    assert_eq!(
        msg(no_data),
        Some(format!(
            "{group}: the input has no data for these channels; the KU stack layout is the one with data and a \
             ratio pad"
        ))
    );
    let none = stack_data(Vec::new(), Vec::new(), None);
    assert_eq!(msg(none), Some(format!("{group}: no channels")));
    let mut no_bkg = basic();
    no_bkg.backgrounds.clear();
    assert_eq!(
        msg(no_bkg),
        Some(format!("{group}: no background processes above 1e-7"))
    );
}

#[test]
fn fit_name_changes_nothing() {
    let plain = render(basic(), "fit_b").1.unwrap().svg();
    assert_eq!(render(basic(), "prefit").1.unwrap().svg(), plain);
}

#[test]
fn signals_are_drawn_with_legend_entries() {
    let plain = render(basic(), "fit_b").1.unwrap().svg();
    let mut with_signal = basic();
    with_signal
        .signals
        .push(series("sig_m300_m250", &[1e4, 0.5, 3.0], &[1.0, 0.2, 0.5]));
    let svg = render(with_signal, "fit_b").1.unwrap().svg();
    assert_ne!(
        svg, plain,
        "signals must be drawn instead of silently ignored"
    );
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
    assert!(
        svg.contains(">sig_m300_m250<"),
        "signal legend entry must appear"
    );
    assert!(
        svg.contains("stroke=\"#0052cc\""),
        "signal styled step curve must appear"
    );
}

#[test]
fn zero_count_garwood_draws_upward_bars_in_yield_and_ratio() {
    let bkgs = vec![series("top", &[2.0, 10.0, 8.0], &[0.4, 1.0, 0.8])];
    let data = series("data", &[0.0, 11.0, 9.0], &[0.92, 3.3, 3.0]);
    let (lo0, hi0) = crate::shapes::garwood(0.0);
    let (lo1, hi1) = crate::shapes::garwood(11.0);
    let (lo2, hi2) = crate::shapes::garwood(9.0);
    let mut stack = stack_data(
        CHANNELS.iter().map(|c| c.to_string()).collect(),
        bkgs,
        Some(data),
    );
    stack.data_errors = Some((vec![lo0, lo1, lo2], vec![hi0, hi1, hi2]));
    let svg = render(stack, "fit_b").1.unwrap().svg();
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
    // Bin 0 centre x: frame x0 = 0.07*1196 = 83.72, x1 = 0.88*1196 = 1052.48 -> width = 968.76, bin 0 center = 245.18
    let bin0_bars: Vec<&str> = svg
        .lines()
        .filter(|l| {
            l.starts_with("<line ")
                && l.contains("x1=\"245.1800\"")
                && l.contains("x2=\"245.1800\"")
        })
        .collect();
    assert!(
        bin0_bars.len() >= 2,
        "expected N=0 Garwood upward error bars in BOTH upper yield pad and lower ratio pad, found {}",
        bin0_bars.len()
    );
}

#[test]
fn long_left_tier_captions_never_clip_left_edge() {
    let mut stack = basic();
    stack.channels = vec!["ch1".into(), "ch2".into(), "ch3".into()];
    let labels = StackLabels {
        channels: stack.channels.clone(),
        ticks: vec!["A".into(), "B".into(), "C".into()],
        tiers: vec![
            BracketTier {
                caption: "Category".into(),
                brackets: vec![(1, 3, "SR".into())],
            },
            BracketTier {
                caption: "p_{T}^{miss} [GeV]".into(),
                brackets: vec![(1, 3, "[250, #infty)".into())],
            },
        ],
        heading: "Test".into(),
    };
    let group = Pattern {
        name: "g".into(),
        include: vec![".*".into()],
        exclude: Vec::new(),
    };
    let all = [group.clone()];
    let svg = Ku::new()
        .stack(&StackFigure {
            group: &group,
            all_groups: &all,
            labels: Some(&labels),
            fit: "fit_b",
            stack,
        })
        .unwrap()
        .svg();
    assert!(!svg.contains("NaN"));
    // Every unrotated <text x="..."> element (outside rotated <g> blocks) must start inside canvas (x >= 3.0)
    let mut rot_depth = 0usize;
    let mut saw_category = false;
    let mut saw_gev = false;
    for line in svg.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("<g transform=\"rotate(") {
            rot_depth += 1;
            continue;
        }
        if trimmed == "</g>" && rot_depth > 0 {
            rot_depth -= 1;
            continue;
        }
        if rot_depth == 0 && trimmed.starts_with("<text ") {
            let x: f64 = trimmed
                .split("x=\"")
                .nth(1)
                .and_then(|s| s.split('"').next())
                .and_then(|s| s.parse().ok())
                .unwrap();
            assert!(x >= 3.0, "clipped text element at x={x}: {trimmed}");
            if trimmed.contains(">Category<") {
                saw_category = true;
            }
            if trimmed.contains("[GeV]") {
                saw_gev = true;
            }
        }
    }
    assert!(
        saw_category && saw_gev,
        "expected tier captions to render cleanly"
    );
}

#[test]
fn sub_half_yields_not_clamped_to_half_and_runaway_ratio_clamped() {
    let f = upper_frame();
    let scale = LogScale::new(0.05, 30.0, f);
    assert!(
        scale.low < 0.1,
        "sub-0.5 yield floor must not clamp to 0.5, got low={}",
        scale.low
    );
    assert!(
        scale.row(0.05) < f.bottom - 1.0,
        "yield 0.05 should sit above frame bottom"
    );

    // 0.001 background bin with N=0 Garwood error (1.841 / 0.001 = 1841) must NOT explode ratio pad to [0, 1900]
    let bkgs = vec![series("top", &[0.001, 10.0, 20.0], &[0.0005, 1.0, 2.0])];
    let data = series("data", &[0.0, 11.0, 19.0], &[0.92, 3.3, 4.4]);
    let (lo0, hi0) = crate::shapes::garwood(0.0);
    let mut stack = stack_data(
        CHANNELS.iter().map(|c| c.to_string()).collect(),
        bkgs,
        Some(data),
    );
    stack.data_errors = Some((vec![lo0, 3.3, 4.4], vec![hi0, 3.3, 4.4]));
    let svg = render(stack, "fit_b").1.unwrap().svg();
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
    assert!(
        !svg.contains(">1000<") && !svg.contains(">1500<") && !svg.contains(">1900<"),
        "ratio pad exploded"
    );
    let (_, cap_hi) = quotient_range_capped(
        &[Quotient {
            r: 0.0,
            err_lo: 0.0,
            err_hi: 1841.0,
            valid: true,
        }],
        RATIO_MAX_AUTO,
    );
    assert!((cap_hi - RATIO_MAX_AUTO).abs() < 1e-9);
}

#[test]
fn every_vector_draws() {
    for v in vectors() {
        let n = v.data.0.len();
        let channels = (0..n)
            .map(|i| CHANNELS[i % 3].replace("P250", &format!("P{}", 250 + i)))
            .collect();
        let stack = stack_data(channels, v.backgrounds(), Some(v.data()));
        let svg = render(stack, "fit_b")
            .1
            .unwrap_or_else(|e| panic!("{}: {e}", v.name))
            .svg();
        assert!(
            !svg.contains("NaN") && !svg.contains("inf"),
            "{}: non-finite SVG coordinate",
            v.name
        );
        for text in [">SM total<", ">Data<", ">Bkg unc.<"] {
            assert_eq!(svg.matches(text).count(), 1, "{}: {text}", v.name);
        }
    }
}

#[test]
fn fallback_colours_follow_the_stacking_order_and_show_labels() {
    // procA (largest) asks first, then procB; top is in the table
    let v = vectors()
        .into_iter()
        .find(|v| v.name == "unknown_processes_fallback")
        .unwrap();
    let stack = stack_data(
        CHANNELS.iter().map(|c| c.to_string()).collect(),
        v.backgrounds().into_iter().rev().collect(),
        Some(v.data()),
    );
    let (ku, out) = render(stack, "fit_b");
    let svg = out.unwrap().svg();
    assert_eq!(ku.color("procA"), Color::hex("#3F90DA").unwrap());
    assert_eq!(ku.color("procB"), Color::hex("#FFA90E").unwrap());
    assert!(
        svg.contains(">procA<") && svg.contains(">procB<"),
        "unknown processes must show legend labels"
    );
}

#[test]
fn negative_component_enters_sm_total_and_spread_without_floor_inflation() {
    // Bin 0: top = 10.0 ± 0.5, fakes = -0.7 ± 0.4, boson = 0.0 ± 0.0 -> true SM total = 9.3, spread = hypot(0.5, 0.4)
    // Legacy bug dropped fakes (-0.7) -> shifted SM total to 10.0 (+7.5%) and dropped 0.4 from spread,
    // AND floored boson (0.0 -> floor) inflating SM total even further!
    let bkgs = vec![
        series("top", &[10.0, 20.0], &[0.5, 1.0]),
        series("fakes", &[-0.7, 2.0], &[0.4, 0.2]),
        series("boson", &[0.0, 1.0], &[0.0, 0.1]),
    ];
    let data = series("data", &[9.0, 23.0], &[3.0, 4.8]);
    let s = stack_up(&bkgs, &data, &data.errors, None);
    assert!(near(s.model[0], 9.3), "model[0] = {}", s.model[0]);
    assert!(near(s.model[1], 23.0), "model[1] = {}", s.model[1]);
    assert!(
        near(s.spread[0], 0.5_f64.hypot(0.4)),
        "spread[0] = {}",
        s.spread[0]
    );
    // Visual stack tops accumulate non-negative layers only (no +floor inflation from boson=0.0)
    assert!(near(s.tops[0][0], 10.0), "tops[0][0] = {}", s.tops[0][0]);
    assert!(near(s.tops[0][1], 23.0), "tops[0][1] = {}", s.tops[0][1]);
    // Ratio uses true unfloored SM total = 9.3
    let q = quotients(&data, &data.errors, &data.errors, &s.model, &s.spread);
    assert!(
        q[0].valid && near(q[0].r, 9.0 / 9.3),
        "ratio[0] = {:?}",
        q[0]
    );
}

#[test]
fn provided_total_background_uses_correlated_uncertainty() {
    // Anti-correlated postfit processes: each has error 3.0 (quadrature = 4.243),
    // but Combine's correlated total_background error is 1.5!
    let bkgs = vec![
        series("top", &[10.0, 8.0], &[3.0, 2.0]),
        series("boson", &[10.0, 8.0], &[3.0, 2.0]),
    ];
    let data = series("data", &[21.0, 15.0], &[4.6, 3.9]);
    let tb = series("total_background", &[20.0, 16.0], &[1.5, 1.0]);
    let s = stack_up(&bkgs, &data, &data.errors, Some(&tb));
    all_near("correlated model", &s.model, &[20.0, 16.0]);
    all_near("correlated spread", &s.spread, &[1.5, 1.0]);
}

#[test]
fn ceiling_covers_sm_total_plus_spread_and_data_plus_err_on_sparse_bins() {
    // Sparse bin like 3L1SJ Silver: 4 small components sum to 2.4 with spread 1.8 -> SM total + spread = 4.2,
    // while max single component is only 0.8 and data = 1 (+2.30 Garwood upper error = 3.30).
    // Legacy bug set high = 1.8 * max(0.8, 1.0) = 1.8, clipping both SM total (2.4) and Bkg unc. (4.2)!
    let bkgs = vec![
        series("top", &[0.8], &[0.9]),
        series("boson", &[0.6], &[0.9]),
        series("diboson", &[0.5], &[0.9]),
        series("triboson", &[0.5], &[0.9]),
    ];
    let data = series("data", &[1.0], &[1.56]);
    let garwood_hi = [2.299526559116];
    let s = stack_up(&bkgs, &data, &garwood_hi, None);
    let expected_top = 2.4 + 1.8; // 4.2 > 1.0 + 2.30 = 3.30
    assert!(near(s.largest, expected_top), "largest = {}", s.largest);
    let f = upper_frame();
    let scale = LogScale::new(s.floor, s.largest, f);
    assert!(scale.high > expected_top, "high = {}", scale.high);
    assert!(
        scale.row_free(s.model[0] + s.spread[0]) > f.top,
        "hatched band must not clip frame top"
    );
    assert!(
        scale.row_free(data.values[0] + garwood_hi[0]) > f.top,
        "data error bar must not clip frame top"
    );
}

#[test]
fn sub_unit_sparse_bins_keep_valid_log_scale() {
    // All yields and errors below 0.5: legacy LogScale set low = 0.5 > high = 0.45, inverting the axis!
    let bkgs = vec![series("top", &[0.12, 0.18], &[0.05, 0.07])];
    let data = series("data", &[0.0, 0.0], &[0.0, 0.0]);
    let s = stack_up(&bkgs, &data, &data.errors, None);
    let f = upper_frame();
    let scale = LogScale::new(s.floor, s.largest, f);
    assert!(
        scale.low > 0.0 && scale.low < s.largest && scale.high > s.largest,
        "low={} high={}",
        scale.low,
        scale.high
    );
    assert!(
        scale.row(0.18) < scale.row(0.12),
        "larger value must sit higher on canvas (smaller y pixel)"
    );
    assert!(
        !scale.ticks().is_empty(),
        "sub-unit scale must still emit ticks"
    );
}

#[test]
fn asymmetric_garwood_data_errors_propagate_to_ratio_and_draw() {
    let bkgs = vec![series("top", &[1.0, 5.0], &[0.2, 0.5])];
    let data = series("data", &[1.0, 5.0], &[1.56338639, 2.77108190]);
    let lo = [0.82724622, 2.15969114];
    let hi = [2.29952656, 3.38247265];
    let s = stack_up(&bkgs, &data, &hi, None);
    let q = quotients(&data, &lo, &hi, &s.model, &s.spread);
    assert!(
        q[0].valid && q[0].err_hi > q[0].err_lo,
        "Garwood asymmetry must be preserved: {:?}",
        q[0]
    );
    // For n = 1, lower error bar ends at 1 - 0.827 > 0 (stays positive on log scale, unlike symmetric 1 - 1.56 < 0!)
    assert!(data.values[0] - lo[0] > 0.0);
    let mut stack = stack_data(
        CHANNELS[..2].iter().map(|c| c.to_string()).collect(),
        bkgs,
        Some(data),
    );
    stack.data_errors = Some((lo.to_vec(), hi.to_vec()));
    let svg = render(stack, "fit_b").1.unwrap().svg();
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
}

#[test]
fn generic_preset_atlas_stack_renders_scene_with_signals_garwood_offscale_and_brackets() {
    use crate::plots::{Experiment, TitleAlign};

    let channels: Vec<String> = ["sr1_ee", "sr1_mm", "sr2_ee", "sr2_mm", "sr3_ee", "sr3_mm"]
        .into_iter()
        .map(String::from)
        .collect();
    let bkgs = vec![
        series(
            "ttbar",
            &[120.0, 130.0, 48.0, 52.0, 12.0, 4.0],
            &[10.0, 11.0, 5.0, 5.5, 2.0, 0.9],
        ),
        series(
            "DY",
            &[85.0, 92.0, 28.0, 31.0, 6.0, 2.0],
            &[8.0, 8.5, 3.2, 3.4, 1.1, 0.5],
        ),
        series(
            "diboson",
            &[32.0, 36.0, 18.0, 20.0, 5.0, 1.5],
            &[3.5, 3.8, 2.2, 2.5, 0.9, 0.4],
        ),
        series(
            "Wjets",
            &[15.0, 14.0, 7.0, 6.5, 1.8, 0.6],
            &[2.2, 2.1, 1.2, 1.1, 0.5, 0.25],
        ),
        series(
            "QCD",
            &[6.0, 5.0, 2.5, 2.0, 0.7, 0.2],
            &[1.5, 1.4, 0.8, 0.7, 0.3, 0.15],
        ),
    ];
    let sigs = vec![
        series("sig_m250", &[8.0, 9.0, 15.0, 16.0, 11.0, 8.5], &[0.5; 6]),
        series("sig_m400", &[2.0, 2.5, 5.5, 6.0, 7.5, 6.2], &[0.3; 6]),
    ];
    // Bin 4 has ratio ~2.9 (triggers offscale upward arrow), bin 5 has N=0 (Garwood upward bar)
    let d_vals = vec![248.0, 284.0, 112.0, 96.0, 74.0, 0.0];
    let (d_lo, d_hi): (Vec<f64>, Vec<f64>) =
        d_vals.iter().map(|&v| crate::shapes::garwood(v)).unzip();
    let data = Series {
        name: "data".into(),
        values: d_vals,
        errors: d_lo.iter().zip(&d_hi).map(|(l, h)| 0.5 * (l + h)).collect(),
    };
    let mut stack = stack_data(channels.clone(), bkgs, Some(data));
    stack.signals = sigs;
    stack.data_errors = Some((d_lo, d_hi));
    let labels = StackLabels {
        channels,
        ticks: vec![
            "e^{+}e^{-}",
            "#mu^{+}#mu^{-}",
            "e^{+}e^{-}",
            "#mu^{+}#mu^{-}",
            "e^{+}e^{-}",
            "#mu^{+}#mu^{-}",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        tiers: vec![
            BracketTier {
                caption: "p_{T}(ll)".into(),
                brackets: vec![
                    (1, 2, "[50,150]".into()),
                    (3, 4, "[150,300]".into()),
                    (5, 6, ">300 GeV".into()),
                ],
            },
            BracketTier {
                caption: "Region".into(),
                brackets: vec![(1, 4, "CR/VR".into()), (5, 6, "SR".into())],
            },
        ],
        heading: "#sqrt{s} = 13 TeV, 140 fb^{-1}".into(),
    };
    let group = Pattern {
        name: "dilepton".into(),
        include: vec![".*".into()],
        exclude: Vec::new(),
    };
    let all = [group.clone()];
    let fig = StackFigure {
        group: &group,
        all_groups: &all,
        labels: Some(&labels),
        fit: "fit_b",
        stack,
    };

    // ATLAS generic compiles into Scene FigureSpec with ATLAS theme, frameless 2-col legend, right-aligned title
    let mut atlas = Ku::new();
    atlas.set_experiment(Some(Experiment::Atlas));
    assert_eq!(atlas.preset, Preset::Generic);
    let spec = compile_generic_scene(&atlas, &fig).unwrap();
    assert_eq!(spec.experiment, Experiment::Atlas);
    assert!(!spec.theme.legend_frame);
    assert!(!spec.theme.grid);
    assert_eq!(spec.theme.title_align, TitleAlign::End);
    assert_eq!(spec.panels.len(), 2);
    assert_eq!(spec.panels[0].legend.as_ref().unwrap().ncol, 2);
    assert_eq!(spec.panels[1].x_axis.brackets.len(), 2);

    let atlas_canvas = atlas.stack(&fig).unwrap();
    let atlas_svg = atlas_canvas.svg();
    assert!(!atlas_svg.contains("NaN") && !atlas_svg.contains("inf"));
    assert!(atlas_svg.contains(">ATLAS<"), "expected ATLAS stamp");
    assert!(
        atlas_svg.contains(">sig_m250<") && atlas_svg.contains(">sig_m400<"),
        "expected signal legend entries"
    );
    assert!(
        atlas_svg.contains("#bd1f01"),
        "expected signal curve / off-scale crimson arrow"
    );
    assert!(
        atlas_svg.contains("<clipPath"),
        "expected vector hatched uncertainty band"
    );
    assert!(atlas_canvas.to_png(120.0).unwrap().starts_with(b"\x89PNG"));

    // Explicit --preset ku keeps classic KU rendering intact
    let mut ku = Ku::new();
    ku.set_preset(Preset::Ku);
    let ku_canvas = ku.stack(&fig).unwrap();
    assert_eq!(ku_canvas.width(), W);
    let ku_svg = ku_canvas.svg();
    assert!(
        ku_svg.contains(">SM total<"),
        "KU preset must retain classic SM total legend entry"
    );
    assert!(
        ku_svg.contains("#ff0000"),
        "KU preset must retain red SM total line"
    );

    if let Ok(dir) = std::env::var("HEP_FIG_VERIFY_DIR") {
        let dir = std::path::Path::new(&dir);
        let _ = std::fs::create_dir_all(dir);
        atlas_canvas
            .save(&dir.join("stack_atlas_generic_signals.png"), 160.0)
            .unwrap();
        ku_canvas
            .save(&dir.join("stack_ku_classic_signals.png"), 160.0)
            .unwrap();
    }
}

#[test]
fn generic_preset_supports_all_themes_and_blinded_single_panel() {
    use crate::plots::Experiment;

    let group = Pattern {
        name: "SR_generic".into(),
        include: vec![".*".into()],
        exclude: Vec::new(),
    };
    let all = [group.clone()];
    for exp in [
        Experiment::Cms,
        Experiment::Atlas,
        Experiment::Lhcb,
        Experiment::Alice,
        Experiment::Dune,
        Experiment::None,
    ] {
        let mut style = Ku::with_preset(Preset::Generic);
        style.set_experiment(Some(exp));
        let mut st = basic();
        st.channels = vec!["bin_a".into(), "bin_b".into(), "bin_c".into()];
        let fig = StackFigure {
            group: &group,
            all_groups: &all,
            labels: None,
            fit: "fit_b",
            stack: st,
        };
        let svg = style.stack(&fig).unwrap().svg();
        assert!(
            !svg.contains("NaN") && !svg.contains("inf"),
            "failed for {exp:?}"
        );
        if exp == Experiment::Lhcb {
            assert!(
                svg.contains("TeX Gyre Termes"),
                "LHCb generic stack should use serif font"
            );
        }
    }

    // Blinded (data: None) renders cleanly as a single yield panel in Generic preset
    let mut style = Ku::with_preset(Preset::Generic);
    style.set_experiment(Some(Experiment::Atlas));
    let mut blinded = basic();
    blinded.data = None;
    let fig = StackFigure {
        group: &group,
        all_groups: &all,
        labels: None,
        fit: "prefit",
        stack: blinded,
    };
    let spec = compile_generic_scene(&style, &fig).unwrap();
    assert_eq!(spec.panels.len(), 1);
    assert!(style
        .stack(&fig)
        .unwrap()
        .to_png(100.0)
        .unwrap()
        .starts_with(b"\x89PNG"));
}
