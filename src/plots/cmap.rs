//! Shared continuous colourmaps, discrete quantization (`n_levels` / `z_levels`), custom stop
//! interpolation, and rasterization mode shared across 2D plot types (`hist2d`, `matrix`, `limits`).

use serde_json::Value;

use crate::json::Fields as _;
use crate::render::palette;
use crate::render::zaxis::{gradient, viridis};
use crate::render::Color;

use super::{resolve_color, Theme};

/// Rasterization policy for dense 2D heatmap cell layers inside SVG/PDF outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RasterMode {
    /// Rasterize automatically when cell count exceeds the threshold (`> 2500` cells).
    #[default]
    Auto,
    /// Always embed heatmap cells as a lossless compressed PNG image layer.
    Always,
    /// Keep every cell as pure vector rectangles (with horizontal RLE merging where applicable).
    Never,
}

impl RasterMode {
    /// Parse `"auto" | "true" | "always" | "on" | "false" | "never" | "off" | "vector"`.
    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "true" | "always" | "on" | "yes" | "1" => Some(Self::Always),
            "false" | "never" | "off" | "no" | "0" | "vector" => Some(Self::Never),
            _ => None,
        }
    }

    /// Parse from a JSON value (`bool` or `string`), defaulting to [`RasterMode::Auto`].
    pub fn from_json(v: Option<&Value>) -> Self {
        match v {
            Some(Value::Bool(true)) => Self::Always,
            Some(Value::Bool(false)) => Self::Never,
            Some(Value::String(s)) => Self::parse_str(s).unwrap_or(Self::Auto),
            _ => Self::Auto,
        }
    }
}

/// Built-in 2D continuous colourmaps (all 19 reversible via a `_r` suffix).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedPalette {
    Viridis,
    Bird,
    Plasma,
    Inferno,
    Magma,
    Cividis,
    Turbo,
    Coolwarm,
    RdBu,
    YlGnBu,
    YlOrRd,
    PuBu,
    PuBuGn,
    BuPu,
    Spectral,
    Blues,
    Reds,
    Greens,
    Greys,
}

impl NamedPalette {
    /// Canonical lowercase names of all 19 built-in colourmaps (append `_r` to reverse any).
    pub const ALL_NAMES: &'static [&'static str] = &[
        "viridis", "bird", "plasma", "inferno", "magma", "cividis", "turbo", "coolwarm", "rdbu",
        "ylgnbu", "ylorrd", "pubu", "pubugn", "bupu", "spectral", "blues", "reds", "greens",
        "greys",
    ];

    /// Strictly parse a palette name (with optional `_r` suffix), returning `None` if unknown.
    pub fn parse_strict(raw: &str) -> Option<(Self, bool)> {
        let norm = raw.trim().to_ascii_lowercase();
        let (base, rev) = match norm.strip_suffix("_r") {
            Some(b) => (b, true),
            None => (norm.as_str(), false),
        };
        let pal = match base {
            "viridis" | "kviridis" => Self::Viridis,
            "bird" | "kbird" => Self::Bird,
            "plasma" => Self::Plasma,
            "inferno" => Self::Inferno,
            "magma" => Self::Magma,
            "cividis" => Self::Cividis,
            "turbo" => Self::Turbo,
            "coolwarm" => Self::Coolwarm,
            "rdbu" => Self::RdBu,
            "ylgnbu" => Self::YlGnBu,
            "ylorrd" => Self::YlOrRd,
            "pubu" => Self::PuBu,
            "pubugn" => Self::PuBuGn,
            "bupu" => Self::BuPu,
            "spectral" => Self::Spectral,
            "blues" | "blue" => Self::Blues,
            "reds" | "red" => Self::Reds,
            "greens" | "green" => Self::Greens,
            "greys" | "grays" | "grey" | "gray" => Self::Greys,
            _ => return None,
        };
        Some((pal, rev))
    }

    /// Parse an optional palette name (with optional `_r` suffix), falling back to `(default, false)`.
    pub fn parse(s: Option<&str>, default: Self) -> (Self, bool) {
        s.and_then(Self::parse_strict).unwrap_or((default, false))
    }

    /// Whether this palette is a symmetric diverging colourmap (centered at 0 by default).
    pub fn is_diverging(self) -> bool {
        matches!(self, Self::RdBu | Self::Coolwarm | Self::Spectral)
    }

    /// Whether low/background values in this palette are light (used for contrasting grid/contour defaults).
    pub fn is_light_background(self, reversed: bool) -> bool {
        if reversed {
            matches!(
                self,
                Self::Viridis
                    | Self::Bird
                    | Self::Plasma
                    | Self::Inferno
                    | Self::Magma
                    | Self::Cividis
            )
        } else {
            matches!(
                self,
                Self::Blues
                    | Self::Reds
                    | Self::Greens
                    | Self::Greys
                    | Self::Coolwarm
                    | Self::RdBu
                    | Self::YlGnBu
                    | Self::YlOrRd
                    | Self::PuBu
                    | Self::PuBuGn
                    | Self::BuPu
                    | Self::Spectral
            )
        }
    }

    /// Build the 255-entry colour lookup table for this palette.
    pub fn colors(self, reversed: bool) -> Vec<Color> {
        /// The colours through anchors at equal distances.
        fn even<const N: usize>(red: [f64; N], green: [f64; N], blue: [f64; N]) -> Vec<Color> {
            let stops: [f64; N] = std::array::from_fn(|k| k as f64 / (N - 1) as f64);
            gradient(&stops, &red, &green, &blue, 255)
        }
        /// The colours of a map with a single hue.
        fn tinted(red: [f64; 4], green: [f64; 4], blue: [f64; 4]) -> Vec<Color> {
            gradient(&[0.0, 0.35, 0.70, 1.0], &red, &green, &blue, 255)
        }
        let mut cols = match self {
            Self::Viridis => viridis(),
            Self::Bird => (0..palette::NCOLORS).map(palette::bird).collect(),
            Self::Plasma => even(
                [0.050, 0.494, 0.798, 0.973, 0.940],
                [0.030, 0.012, 0.280, 0.584, 0.975],
                [0.528, 0.658, 0.470, 0.251, 0.131],
            ),
            Self::Inferno => even(
                [0.001, 0.341, 0.735, 0.978, 0.988],
                [0.000, 0.062, 0.216, 0.553, 0.998],
                [0.014, 0.429, 0.330, 0.038, 0.645],
            ),
            Self::Magma => even(
                [0.001, 0.316, 0.716, 0.988, 0.987],
                [0.000, 0.071, 0.215, 0.553, 0.991],
                [0.014, 0.485, 0.475, 0.391, 0.750],
            ),
            Self::Cividis => even(
                [0.000, 0.256, 0.489, 0.742, 0.996],
                [0.135, 0.305, 0.486, 0.684, 0.916],
                [0.305, 0.423, 0.471, 0.423, 0.219],
            ),
            Self::Turbo => even(
                [0.190, 0.253, 0.160, 0.633, 0.968, 0.480],
                [0.072, 0.588, 0.858, 0.988, 0.471, 0.016],
                [0.232, 0.973, 0.616, 0.235, 0.114, 0.011],
            ),
            Self::Coolwarm => even(
                [0.230, 0.553, 0.865, 0.958, 0.706],
                [0.299, 0.688, 0.865, 0.602, 0.016],
                [0.754, 0.995, 0.865, 0.482, 0.150],
            ),
            Self::RdBu => even(
                [0.129, 0.404, 0.985, 0.937, 0.698],
                [0.400, 0.663, 0.985, 0.541, 0.094],
                [0.675, 0.812, 0.985, 0.384, 0.169],
            ),
            Self::YlGnBu => even(
                [
                    1.000, 0.929, 0.780, 0.498, 0.255, 0.114, 0.133, 0.145, 0.031,
                ],
                [
                    1.000, 0.973, 0.914, 0.804, 0.714, 0.569, 0.369, 0.204, 0.114,
                ],
                [
                    0.851, 0.694, 0.706, 0.733, 0.769, 0.753, 0.659, 0.580, 0.345,
                ],
            ),
            Self::YlOrRd => even(
                [1.000, 0.996, 0.992, 0.890, 0.502],
                [1.000, 0.851, 0.553, 0.102, 0.000],
                [0.800, 0.463, 0.235, 0.110, 0.149],
            ),
            Self::PuBu => even(
                [1.000, 0.816, 0.455, 0.020, 0.008],
                [0.969, 0.820, 0.663, 0.439, 0.220],
                [0.984, 0.902, 0.812, 0.690, 0.345],
            ),
            Self::PuBuGn => even(
                [1.000, 0.816, 0.404, 0.008, 0.004],
                [0.969, 0.820, 0.663, 0.506, 0.275],
                [0.984, 0.902, 0.812, 0.541, 0.212],
            ),
            Self::BuPu => even(
                [0.969, 0.749, 0.549, 0.533, 0.302],
                [0.988, 0.827, 0.588, 0.255, 0.000],
                [0.992, 0.902, 0.776, 0.616, 0.294],
            ),
            Self::Spectral => even(
                [0.620, 0.957, 1.000, 0.400, 0.369],
                [0.004, 0.427, 1.000, 0.761, 0.310],
                [0.259, 0.263, 0.749, 0.647, 0.635],
            ),
            Self::Blues => tinted(
                [0.969, 0.620, 0.192, 0.031],
                [0.984, 0.792, 0.510, 0.188],
                [1.000, 0.882, 0.741, 0.420],
            ),
            Self::Reds => tinted(
                [1.000, 0.988, 0.871, 0.404],
                [0.961, 0.682, 0.176, 0.000],
                [0.941, 0.569, 0.149, 0.051],
            ),
            Self::Greens => tinted(
                [0.969, 0.631, 0.192, 0.000],
                [0.988, 0.851, 0.639, 0.267],
                [0.961, 0.608, 0.329, 0.106],
            ),
            Self::Greys => even([0.97, 0.52, 0.05], [0.97, 0.52, 0.05], [0.97, 0.52, 0.05]),
        };
        if reversed {
            cols.reverse();
        }
        cols
    }
}

/// Parse optional custom colourmap stops from either `"palette_stops": [[t, color], ...]`
/// or `"palette": [color1, color2, ...]`.
pub fn parse_custom_palette(v: &Value, theme: Theme) -> Result<Vec<(f64, Color)>, String> {
    let color = |name: &str, label: &str| {
        resolve_color(name, Some(theme)).ok_or_else(|| format!("{label}: unknown colour '{name}'"))
    };
    if let Some(stops) = v.array_at("palette_stops") {
        if stops.len() < 2 {
            return Err("\"palette_stops\" requires at least 2 [stop, color] entries".into());
        }
        let read = |(i, stop): (usize, &Value)| {
            let label = format!("palette_stops[{i}]");
            let pair = stop
                .as_array()
                .ok_or_else(|| format!("{label} must be [stop, color]"))?;
            let at = pair.first().and_then(Value::as_f64);
            let at = at.ok_or_else(|| format!("{label}[0] is not a number"))?;
            let name = pair.get(1).and_then(Value::as_str);
            let name = name.ok_or_else(|| format!("{label}[1] is not a string"))?;
            Ok((at.clamp(0.0, 1.0), color(name, &label)?))
        };
        let stops = stops.iter().enumerate().map(read);
        let mut stops = stops.collect::<Result<Vec<_>, String>>()?;
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        return Ok(stops);
    }
    let Some(names) = v.array_at("palette") else {
        return Ok(Vec::new());
    };
    if names.len() < 2 {
        return Err("custom \"palette\" array requires at least 2 colours".into());
    }
    let read = |(i, name): (usize, &Value)| {
        let label = format!("palette[{i}]");
        let name = name
            .as_str()
            .ok_or_else(|| format!("{label} must be a colour string"))?;
        Ok((i as f64 / (names.len() - 1) as f64, color(name, &label)?))
    };
    names.iter().enumerate().map(read).collect()
}

/// Build the 255-entry colour lookup table from `custom_stops` (if non-empty) or built-in `palette`.
pub fn resolve_palette_colors(
    palette: NamedPalette,
    reversed: bool,
    custom_stops: &[(f64, Color)],
) -> Vec<Color> {
    let (Some(first), Some(last)) = (custom_stops.first(), custom_stops.last()) else {
        return palette.colors(reversed);
    };
    let mut stops = custom_stops.to_vec();
    if first.0 > 0.0 {
        stops.insert(0, (0.0, first.1));
    }
    if last.0 < 1.0 {
        stops.push((1.0, last.1));
    }
    (0..255)
        .map(|i| {
            let t = i as f64 / 254.0;
            let inner = &stops[1..stops.len() - 1];
            let k = inner.iter().take_while(|stop| stop.0 <= t).count();
            let ((t0, c0), (t1, c1)) = (stops[k], stops[k + 1]);
            let u = if (t1 - t0).abs() > 1e-12 {
                ((t - t0) / (t1 - t0)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mix = |a: f64, b: f64| a + u * (b - a);
            Color(mix(c0.0, c1.0), mix(c0.1, c1.1), mix(c0.2, c1.2))
        })
        .collect()
}

/// Quantize a continuous 255-entry colour table into `n` discrete evenly sampled bands (matching
/// ROOT's `SetNumberContours(n)` and Matplotlib's `BoundaryNorm`).
pub fn quantize_colors(colors: &[Color], n: usize) -> Vec<Color> {
    let n = n.max(2);
    let last = (colors.len() - 1) as f64;
    (0..n)
        .map(|k| {
            let idx = ((k as f64 / (n - 1) as f64) * last).round() as usize;
            colors[idx.min(colors.len() - 1)]
        })
        .collect()
}

/// Map a cell value `z` to a discrete colour index in `0..colors_len`.
#[allow(clippy::too_many_arguments)]
pub fn color_index_for(
    z: f64,
    zmin: f64,
    zmax: f64,
    log_z: bool,
    log_lo: f64,
    log_hi: f64,
    z_levels: Option<&[f64]>,
    colors_len: usize,
) -> usize {
    if let Some(lv) = z_levels {
        let n_int = lv.len().saturating_sub(1).max(1);
        let bin = if z <= lv[0] {
            0
        } else if z >= lv[n_int] {
            n_int - 1
        } else {
            lv.partition_point(|&e| e <= z)
                .saturating_sub(1)
                .min(n_int - 1)
        };
        let frac = if n_int > 1 {
            bin as f64 / (n_int - 1) as f64
        } else {
            0.0
        };
        return ((frac * (colors_len - 1) as f64).round() as usize).min(colors_len - 1);
    }
    // unlike `clamp`, this takes a range that is upside down
    let z = z.max(zmin).min(zmax);
    let t = if log_z {
        (z.log10() - log_lo) / (log_hi - log_lo)
    } else {
        (z - zmin) / (zmax - zmin)
    };
    ((t.clamp(0.0, 1.0) * (colors_len - 1) as f64).round() as usize).min(colors_len - 1)
}

/// The colours of a map and the values they stand for.
pub(crate) struct ColorScale<'a> {
    pub colors: Vec<Color>,
    /// Divisions of the colour bar's axis: one for each colour, if there are only a few.
    pub divisions: i32,
    pub min: f64,
    pub max: f64,
    pub log: bool,
    /// The logarithms that the first and the last colour stand for.
    log_range: (f64, f64),
    levels: Option<&'a [f64]>,
}

impl<'a> ColorScale<'a> {
    /// Colours of `palette` (its name, whether it is reversed, custom stops instead) for values from `min` to `max`:
    /// one for each bin between `levels`, or `n_levels` in all, or a continuous range.
    pub fn new(
        palette: (NamedPalette, bool, &[(f64, Color)]),
        levels: Option<&'a [f64]>,
        n_levels: Option<usize>,
        (min, max): (f64, f64),
        log: bool,
    ) -> Self {
        let colors = resolve_palette_colors(palette.0, palette.1, palette.2);
        let bins = levels.map(|levels| levels.len().saturating_sub(1).max(2));
        let discrete = bins.or(n_levels);
        let lowest = if min > 0.0 { min } else { 1e-12 };
        Self {
            colors: match discrete {
                Some(n) => quantize_colors(&colors, n),
                None => colors,
            },
            divisions: discrete.map_or(50, |n| n as i32),
            min,
            max,
            log,
            log_range: (lowest.log10(), max.max(min * 1.01).log10()),
            levels,
        }
    }

    /// Which of the colours stands for `z`.
    pub fn index(&self, z: f64) -> usize {
        color_index_for(
            z,
            self.min,
            self.max,
            self.log,
            self.log_range.0,
            self.log_range.1,
            self.levels,
            self.colors.len(),
        )
    }

    /// The value at the share `t` of the way from the lowest to the highest one.
    pub fn value(&self, t: f64) -> f64 {
        if self.log {
            let (lo, hi) = self.log_range;
            10f64.powf(lo + t * (hi - lo))
        } else {
            self.min + t * (self.max - self.min)
        }
    }
}

/// Relative perceived luminance in `[0, 1]` for automatic black-vs-white cell text contrast.
pub fn luminance(c: Color) -> f64 {
    0.2126 * c.0 + 0.7152 * c.1 + 0.0722 * c.2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_named_palettes_resolve_and_reverse() {
        for &name in NamedPalette::ALL_NAMES {
            let (p, rev) =
                NamedPalette::parse_strict(name).unwrap_or_else(|| panic!("missing {name}"));
            assert!(!rev);
            let (pr, rev2) = NamedPalette::parse_strict(&format!("{name}_r")).unwrap();
            assert_eq!(p, pr);
            assert!(rev2);
            let fwd = p.colors(false);
            let bwd = p.colors(true);
            assert_eq!(fwd.len(), bwd.len());
            assert_eq!(fwd[0], *bwd.last().unwrap());
        }
        assert!(NamedPalette::parse_strict("not_a_palette").is_none());
    }

    #[test]
    fn custom_stops_and_quantization_work() {
        let v = serde_json::json!({ "palette_stops": [[0.0, "#000000"], [1.0, "#ffffff"]] });
        let stops = parse_custom_palette(
            &v,
            Theme::for_experiment(super::super::Experiment::None, None, None, None, None),
        )
        .unwrap();
        let cols = resolve_palette_colors(NamedPalette::Viridis, false, &stops);
        assert_eq!(cols.len(), 255);
        assert!(cols[0].0 < 1e-6 && (cols[254].0 - 1.0).abs() < 1e-6);
        let q = quantize_colors(&cols, 5);
        assert_eq!(q.len(), 5);
        assert!((q[2].0 - 0.5).abs() < 0.01);
        assert_eq!(
            color_index_for(
                0.5,
                0.0,
                1.0,
                false,
                0.0,
                0.0,
                Some(&[0.0, 0.2, 0.6, 1.0]),
                3
            ),
            1
        );
    }

    #[test]
    fn a_colour_scale_covers_its_whole_range() {
        let continuous = |range, log| {
            ColorScale::new((NamedPalette::Viridis, false, &[]), None, None, range, log)
        };
        for (range, log, middle) in [
            ((-4.0, 4.0), false, 0.0),
            ((1e-20, 1.0), true, 1e-10),
            ((1.0, 100.0), true, 10.0),
        ] {
            let scale = continuous(range, log);
            for (z, index) in [(range.0, 0), (middle, 127), (range.1, 254)] {
                assert_eq!(scale.index(z), index, "{z} in {range:?}");
                let value = scale.value(index as f64 / 254.0);
                assert!((value - z).abs() <= 1e-9 * range.1, "{value} for {z}");
            }
            assert_eq!(scale.index(2.0 * range.1), 254);
        }
    }

    #[test]
    fn a_colour_scale_with_levels_has_a_colour_for_every_bin() {
        let palette = (NamedPalette::Viridis, false, &[][..]);
        let levels = [0.0, 1.0, 10.0, 100.0];
        let scale = ColorScale::new(palette, Some(&levels), Some(9), (0.0, 100.0), false);
        assert_eq!((scale.colors.len(), scale.divisions), (3, 3));
        let indices = [-1.0, 0.5, 1.0, 9.0, 10.0, 500.0].map(|z| scale.index(z));
        assert_eq!(indices, [0, 0, 1, 1, 2, 2]);
        // a range that is upside down still has a colour for every value
        assert!(color_index_for(3.0, 5.0, 1.0, false, 0.0, 0.0, None, 4) < 4);
    }
}
