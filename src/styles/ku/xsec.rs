//! The signal cross section the KU limit plots scale r to: the published wino-like chargino-neutralino (C1N2)
//! production cross sections at 13 TeV (LHC SUSY Cross Section Working Group, NLO+NLL), in fb, used for TChiWZ.

/// (parent mass in GeV, cross section in fb).
const C1N2_WINO: [(f64, f64); 57] = [
    (100.0, 22670.1),
    (125.0, 10034.8),
    (150.0, 5180.86),
    (175.0, 2953.28),
    (200.0, 1807.39),
    (225.0, 1165.09),
    (250.0, 782.487),
    (275.0, 543.03),
    (300.0, 386.936),
    (325.0, 281.911),
    (350.0, 209.439),
    (375.0, 158.06),
    (400.0, 121.013),
    (425.0, 93.771),
    (450.0, 73.4361),
    (475.0, 58.0811),
    (500.0, 46.3533),
    (525.0, 37.2636),
    (550.0, 30.1656),
    (575.0, 24.5798),
    (600.0, 20.1372),
    (625.0, 16.5706),
    (650.0, 13.7303),
    (675.0, 11.3975),
    (700.0, 9.51032),
    (725.0, 7.9595),
    (750.0, 6.69356),
    (775.0, 5.63562),
    (800.0, 4.75843),
    (825.0, 4.02646),
    (850.0, 3.42026),
    (875.0, 2.90547),
    (900.0, 2.49667),
    (925.0, 2.12907),
    (950.0, 1.8164),
    (975.0, 1.56893),
    (1000.0, 1.34352),
    (1025.0, 1.15949),
    (1050.0, 0.997903),
    (1075.0, 0.86504),
    (1100.0, 0.740372),
    (1125.0, 0.647288),
    (1150.0, 0.555594),
    (1175.0, 0.486863),
    (1200.0, 0.415851),
    (1225.0, 0.362455),
    (1250.0, 0.316975),
    (1275.0, 0.276522),
    (1300.0, 0.240739),
    (1325.0, 0.20999),
    (1350.0, 0.185601),
    (1375.0, 0.161343),
    (1400.0, 0.131074),
    (1425.0, 0.121045),
    (1450.0, 0.110889),
    (1475.0, 0.0906868),
    (1500.0, 0.0813221),
];

/// The TChiWZ (wino-like chargino-neutralino) cross section in fb at parent mass `mass` GeV: exponential (straight
/// in log) between the two neighbouring table points, 0 off the table.
pub fn tchiwz(mass: f64) -> f64 {
    let (first, last) = (C1N2_WINO[0].0, C1N2_WINO[C1N2_WINO.len() - 1].0);
    if !(first..=last).contains(&mass) {
        return 0.0;
    }
    // the first point at or above `mass`, never the very first, and the one before it
    let k = C1N2_WINO.partition_point(|&(m, _)| m < mass).max(1);
    let ((m0, s0), (m1, s1)) = (C1N2_WINO[k - 1], C1N2_WINO[k]);
    let falloff = (s0 / s1).ln() / (m1 - m0);
    s0 * (-(falloff * (mass - m0))).exp()
}

#[cfg(test)]
mod tests {
    #[test]
    fn table_points_and_between() {
        assert_eq!(super::tchiwz(100.0), 22670.1);
        assert!((super::tchiwz(300.0) - 386.936).abs() < 1e-9);
        let mid = super::tchiwz(112.5);
        assert!((mid - (22670.1f64 * 10034.8).sqrt()).abs() < 1e-6);
        assert_eq!(super::tchiwz(99.9), 0.0);
        assert_eq!(super::tchiwz(1500.1), 0.0);
        assert!((super::tchiwz(1500.0) - 0.0813221).abs() < 1e-12);
        assert_eq!(super::tchiwz(f64::NAN), 0.0);
    }
}
