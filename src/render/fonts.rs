//! Embedded fonts and font metrics.
//!
//! ROOT PDFs reference the PostScript base fonts (Helvetica, Times, Symbol) without embedding them.
//! `hep-fig` renders using TeX Gyre Heros and TeX Gyre Termes (GUST Font License,
//! `assets/fonts/GUST-FONT-LICENSE.txt`), metric-compatible free clones of Helvetica and Times.
//! Text layout (widths, bounding boxes, and alignments) uses ROOT's own font metrics
//! (`assets/metrics/rootfonts.txt`: FreeSans, FreeSerif, and `symbol.ttf` advances and bounding
//! boxes; no kerning pairs). Symbols missing from `symbol.ttf` fall back to Adobe's core-14
//! Symbol metrics (`assets/metrics/Symbol.afm`, see its `readme.txt`). Symbol glyphs (Greek, `±`)
//! are rendered with TeX Gyre Termes, which shares the same upright design.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use resvg::usvg;

const SANS: &[u8] = include_bytes!("../../assets/fonts/texgyreheros-regular.otf");
const SANS_BOLD: &[u8] = include_bytes!("../../assets/fonts/texgyreheros-bold.otf");
const SANS_ITALIC: &[u8] = include_bytes!("../../assets/fonts/texgyreheros-italic.otf");
const SANS_BOLD_ITALIC: &[u8] = include_bytes!("../../assets/fonts/texgyreheros-bolditalic.otf");
const SERIF: &[u8] = include_bytes!("../../assets/fonts/texgyretermes-regular.otf");
/// TeX Gyre Heros draws `<` and `>` as narrow chevrons; Helvetica's are wide. Those two come from Liberation Sans
/// (SIL Open Font License 1.1, `assets/fonts/LICENSE_LIBERATION`), whose `<` and `>` have Helvetica's shape.
const ANGLES: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Regular.ttf");

const ROOT_FONTS: &str = include_str!("../../assets/metrics/rootfonts.txt");
const SYMBOL_AFM: &str = include_str!("../../assets/metrics/Symbol.afm");

/// One face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// Helvetica (ROOT font 4x).
    Sans,
    /// Helvetica-Bold (6x).
    SansBold,
    /// Helvetica-Oblique (5x).
    SansItalic,
    /// Times (1x, 2x, 3x, 13x).
    Serif,
    /// Symbol (12x, 15x).
    Symbol,
    /// Helvetica-BoldOblique (7x).
    SansBoldItalic,
}

impl Face {
    /// The face of a ROOT font number (`42`, `132`, ...: the tens give the font, the last digit the precision).
    pub fn of_root(font: u16) -> Face {
        match font / 10 {
            5 => Face::SansItalic,
            6 => Face::SansBold,
            7 => Face::SansBoldItalic,
            12 | 15 => Face::Symbol,
            1 | 2 | 3 | 13 => Face::Serif,
            _ => Face::Sans,
        }
    }

    /// The SVG font attributes of the face.
    pub fn svg_attributes(self) -> &'static str {
        match self {
            Face::Sans => "font-family=\"TeX Gyre Heros\"",
            Face::SansBold => "font-family=\"TeX Gyre Heros\" font-weight=\"bold\"",
            Face::SansItalic => "font-family=\"TeX Gyre Heros\" font-style=\"italic\"",
            Face::SansBoldItalic => {
                "font-family=\"TeX Gyre Heros\" font-weight=\"bold\" font-style=\"italic\""
            }
            Face::Serif | Face::Symbol => "font-family=\"TeX Gyre Termes\"",
        }
    }

    /// Whether this is a Helvetica face (whose `<` and `>` are drawn from Liberation Sans).
    pub fn is_sans(self) -> bool {
        matches!(
            self,
            Face::Sans | Face::SansBold | Face::SansItalic | Face::SansBoldItalic
        )
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Symbol glyphs present only in `Symbol.afm` (not `rootfonts.txt`), paired with their encoding codes.
const AFM_SIGNS: [(char, u8); 23] = [
    ('∀', 34),
    ('∃', 36),
    ('↔', 171),
    ('←', 172),
    ('↑', 173),
    ('→', 174),
    ('↓', 175),
    ('∝', 181),
    ('∂', 182),
    ('≡', 186),
    ('ℵ', 192),
    ('⊗', 196),
    ('⊕', 197),
    ('∩', 199),
    ('∪', 200),
    ('⊃', 201),
    ('⊂', 204),
    ('∈', 206),
    ('∉', 207),
    ('∇', 209),
    ('∏', 213),
    ('∧', 217),
    ('∨', 218),
];

/// Advance and ink box (x min, y min, x max, y max) in ems, `None` box for blank glyphs.
type Metric = (f64, Option<[f64; 4]>);

/// A glyph's advance and control box (x min, y min, x max, y max) in font units.
type Glyph = (i64, Option<[i64; 4]>);

/// One of ROOT's font files' layout metrics, in font units.
#[derive(Default)]
struct Layout {
    upm: i64,
    glyphs: HashMap<char, Glyph>,
    glyph3: i64,
}

/// The layout metrics of ROOT's fonts for the six faces (FreeSans, FreeSansBold, FreeSansOblique, FreeSerif,
/// symbol.ttf, FreeSansBoldOblique).
fn root_fonts() -> &'static [Layout; 6] {
    const FACES: [&str; 6] = [
        "sans",
        "sansbold",
        "sansitalic",
        "serif",
        "symbol",
        "sansbolditalic",
    ];
    static T: OnceLock<[Layout; 6]> = OnceLock::new();
    T.get_or_init(|| {
        let mut fonts: [Layout; 6] = Default::default();
        for line in ROOT_FONTS.lines().filter(|l| !l.starts_with('#')) {
            let mut fields = line.split_whitespace();
            let (Some(face), Some(what)) = (fields.next(), fields.next()) else {
                continue;
            };
            let Some(font) = FACES.iter().position(|f| *f == face) else {
                continue;
            };
            let font = &mut fonts[font];
            let numbers: Vec<i64> = fields.filter_map(|v| v.parse().ok()).collect();
            match (what, &numbers[..]) {
                ("upm", &[upm]) => font.upm = upm,
                ("glyph3", &[advance]) => font.glyph3 = advance,
                (code, &[advance, ref bbox @ ..]) => {
                    if let Some(c) = code.parse().ok().and_then(char::from_u32) {
                        font.glyphs.insert(c, (advance, bbox.try_into().ok()));
                    }
                }
                _ => {}
            }
        }
        fonts
    })
}

/// Parses metrics for [`AFM_SIGNS`] from `Symbol.afm`.
fn afm_signs() -> &'static HashMap<char, Metric> {
    static T: OnceLock<HashMap<char, Metric>> = OnceLock::new();
    T.get_or_init(|| {
        // C 34 ; WX 713 ; N universal ; B 31 0 681 705 ;
        let metric = |line: &str| -> Option<(char, Metric)> {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let number = |k: usize| fields.get(k)?.parse::<f64>().ok();
            let (sign, _) = AFM_SIGNS
                .iter()
                .find(|(_, code)| number(1) == Some(f64::from(*code)))?;
            let ems = |k: usize| number(k).map(|v| v / 1000.0);
            Some((
                *sign,
                (ems(4)?, Some([ems(10)?, ems(11)?, ems(12)?, ems(13)?])),
            ))
        };
        let glyphs = SYMBOL_AFM.lines().filter(|l| l.starts_with("C "));
        glyphs.filter_map(metric).collect()
    })
}

/// The drawing fonts: TeX Gyre Heros regular, bold, italic, TeX Gyre Termes, Heros bold-italic, and Liberation Sans.
fn ttf_faces() -> &'static [ttf_parser::Face<'static>; 6] {
    static FACES: OnceLock<[ttf_parser::Face<'static>; 6]> = OnceLock::new();
    FACES.get_or_init(|| {
        let face =
            |data: &'static [u8]| ttf_parser::Face::parse(data, 0).expect("an embedded font");
        [
            face(SANS),
            face(SANS_BOLD),
            face(SANS_ITALIC),
            face(SERIF),
            face(SANS_BOLD_ITALIC),
            face(ANGLES),
        ]
    })
}

/// The drawing font of a face (Symbol is drawn with TeX Gyre Termes).
fn ttf_face(face: Face) -> &'static ttf_parser::Face<'static> {
    let f = ttf_faces();
    match face {
        Face::Sans => &f[0],
        Face::SansBold => &f[1],
        Face::SansItalic => &f[2],
        Face::Serif | Face::Symbol => &f[3],
        Face::SansBoldItalic => &f[4],
    }
}

/// The embedded Liberation Sans face used for Helvetica-shaped angle brackets and fallback symbols.
fn liberation_face() -> &'static ttf_parser::Face<'static> {
    &ttf_faces()[5]
}

/// Whether the primary embedded drawing font for `face` has a glyph for `c`.
pub fn has_glyph(c: char, face: Face) -> bool {
    ttf_face(face).glyph_index(c).is_some()
}

/// Whether the embedded Liberation Sans fallback font has a glyph for `c`.
pub fn has_liberation_glyph(c: char) -> bool {
    liberation_face().glyph_index(c).is_some()
}

/// Extract (advance, bbox) in ems from a `ttf_parser::Face` for glyph `g`.
fn face_glyph_metric(f: &ttf_parser::Face<'_>, g: ttf_parser::GlyphId) -> Metric {
    let u = f.units_per_em() as f64;
    (
        f.glyph_hor_advance(g).unwrap_or(0) as f64 / u,
        f.glyph_bounding_box(g)
            .map(|b| [b.x_min, b.y_min, b.x_max, b.y_max].map(|v| v as f64 / u)),
    )
}

/// Returns metrics for `c` from ROOT's font table, falling back to `Symbol.afm` for Symbol glyphs
/// and then to the embedded drawing fonts (primary face, then Liberation Sans).
fn metric(c: char, face: Face) -> Metric {
    let l = &root_fonts()[face.index()];
    if let Some((adv, bbox)) = l.glyphs.get(&c) {
        let ems = |v: i64| v as f64 / l.upm as f64;
        return (ems(*adv), bbox.map(|b| b.map(ems)));
    }
    if face == Face::Symbol {
        if let Some(m) = afm_signs().get(&c) {
            return *m;
        }
    }
    [ttf_face(face), liberation_face()]
        .into_iter()
        .find_map(|f| f.glyph_index(c).map(|g| face_glyph_metric(f, g)))
        .unwrap_or((0.5, None))
}

/// Advance width of `c` in ems.
pub fn advance(c: char, face: Face) -> f64 {
    metric(c, face).0
}

/// How far (in ems) to move a Symbol character drawn with TeX Gyre Termes (or Liberation fallback) so it sits in the
/// middle of the Symbol glyph's width (Symbol's Greek is wider than Times'); zero for the other faces.
pub fn symbol_shift(c: char, face: Face) -> f64 {
    if face != Face::Symbol {
        return 0.0;
    }
    let drawn = [ttf_face(face), liberation_face()]
        .into_iter()
        .find_map(|f| f.glyph_index(c).map(|g| face_glyph_metric(f, g).0))
        .unwrap_or(0.0);
    0.5 * (advance(c, face) - drawn)
}

/// What FreeType reports for a string laid out at `px` pixels, the way ROOT's `TTF` class uses it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Extent {
    /// `TTF::GetTextExtent` width: ink right edge, plus any ink left of the pen start, plus trailing blanks.
    pub width: f64,
    /// Ink above the baseline (whole pixels).
    pub ascent: f64,
    /// Ink below the baseline (whole pixels, positive).
    pub descent: f64,
}

/// Maximum pixel size clamped during fixed-point text measurement to prevent integer overflow.
const LARGEST: f64 = 1e12;

/// Computes the ink bounding box of `text` in `face` at `px` pixels, rounded up to whole pixels.
pub fn extent(text: &str, face: Face, px: f64) -> Extent {
    let (extent, bottom) = lay_out(text, face, px);
    Extent {
        descent: bottom.div_euclid(64).abs() as f64,
        ..extent
    }
}

/// Returns `(width, ascent, descent)` in pixels for `text` in `face` at `px` pixels.
/// Unlike [`extent`], `descent` is clamped to 0 when all ink lies above the baseline.
pub(super) fn ink(text: &str, face: Face, px: f64) -> (f64, f64, f64) {
    let (extent, bottom) = lay_out(text, face, px);
    let depth = -bottom.min(0).div_euclid(64);
    (extent.width, extent.ascent.max(0.0), depth as f64)
}

/// Computes `text` extent (with `descent = 0`) and the lowest ink coordinate in 1/64 px above the baseline.
fn lay_out(text: &str, face: Face, px: f64) -> (Extent, i64) {
    if text.is_empty() {
        return Default::default();
    }
    // Replicate FreeType's fixed-point arithmetic (26.6 pixels, 16.16 scale) on ROOT's font metrics,
    // matching ROOT's TTF class; missing glyphs fall back to the other metric tables scaled to UPM.
    let l = &root_fonts()[face.index()];
    let px = px.round().clamp(-LARGEST, LARGEST) as i64;
    let scale = (px * 64 * 65536 + l.upm / 2) / l.upm;
    let scaled = |units: i64| -> i64 {
        let product = units.unsigned_abs() as u128 * scale.unsigned_abs() as u128;
        let magnitude = ((product + 0x8000) >> 16).min(i64::MAX as u128) as i64;
        if (units < 0) != (scale < 0) {
            -magnitude
        } else {
            magnitude
        }
    };
    let glyph = |c: char| -> Glyph {
        l.glyphs.get(&c).copied().unwrap_or_else(|| {
            let units = |em: f64| (em * l.upm as f64).round() as i64;
            let (advance, bbox) = metric(c, face);
            (units(advance), bbox.map(|b| b.map(units)))
        })
    };
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    let mut pen = 0i64;
    for c in text.chars() {
        let (advance, bbox) = glyph(c);
        // Empty glyphs (spaces) have control box (0, 0, 0, 0) regardless of pen position.
        let [left, bottom, right, top] = bbox.map_or([0; 4], |b| {
            let [left, bottom, right, top] = b.map(scaled);
            [
                pen.saturating_add(left),
                bottom,
                pen.saturating_add(right),
                top,
            ]
        });
        x0 = x0.min(left);
        y0 = y0.min(bottom);
        x1 = x1.max(right);
        y1 = y1.max(top);
        pen = pen.saturating_add(scaled(advance));
    }
    // Match TTF::PrepareString: trailing spaces use the whole-pixel advance of glyph 3
    // (quotedbl in FreeSans/FreeSerif, space in symbol.ttf).
    let blanks = text.chars().rev().take_while(|&c| c == ' ').count() as i64;
    let trailing = blanks.saturating_mul(scaled(l.glyph3) >> 6);
    // Match ft_glyph_bbox_pixels: expand box to whole pixels.
    let (left, right) = (x0.div_euclid(64), x1.saturating_add(63).div_euclid(64));
    let extent = Extent {
        width: (right
            .saturating_add((-left).max(0))
            .saturating_add(trailing)) as f64,
        ascent: y1.saturating_add(63).div_euclid(64) as f64,
        descent: 0.0,
    };
    (extent, y0)
}

/// The fonts as the SVG renderers look them up.
pub fn database() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        for data in [
            SANS,
            SANS_BOLD,
            SANS_ITALIC,
            SERIF,
            ANGLES,
            SANS_BOLD_ITALIC,
        ] {
            db.load_font_data(data.to_vec());
        }
        db.set_sans_serif_family("TeX Gyre Heros");
        db.set_serif_family("TeX Gyre Termes");
        Arc::new(db)
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics() {
        // layout (ROOT's FreeSans, FreeSerif, symbol.ttf; 2048 units): Helvetica's widths, '0' 1139, 'M' 1706,
        // ' ' 569; Times 'M' 1821; Symbol mu 1180, plus-minus 1124
        assert!((advance('0', Face::Sans) - 1139.0 / 2048.0).abs() < 1e-9);
        assert!((advance('M', Face::Sans) - 1706.0 / 2048.0).abs() < 1e-9);
        assert!((advance(' ', Face::Sans) - 569.0 / 2048.0).abs() < 1e-9);
        assert!((advance('M', Face::Serif) - 0.889).abs() < 1e-3);
        assert!((advance('μ', Face::Symbol) - 0.576).abs() < 1e-3);
        assert!((advance('±', Face::Symbol) - 0.549).abs() < 1e-3);
        // the drawing fonts have the same widths
        let f = &ttf_faces()[0];
        let g = f.glyph_index('M').unwrap();
        assert!(
            (f.glyph_hor_advance(g).unwrap() as f64 / f.units_per_em() as f64 - 0.833).abs()
                < 0.001
        );
        let e = extent("10", Face::Sans, 16.0);
        assert!(
            e.width > 16.0 && e.width < 19.0 && e.ascent == 12.0,
            "{e:?}"
        );
        // a trailing blank counts glyph 3 (quotedbl, 333/1000) in whole pixels: 15 px -> 5
        assert_eq!(extent(" ", Face::Sans, 15.0).width, 5.0);
    }
}
