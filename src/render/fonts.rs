//! The embedded fonts and their metrics.
//!
//! ROOT's PDFs name the PostScript base fonts (Helvetica, Times, Symbol) without embedding them. hep-fig draws with
//! TeX Gyre Heros and TeX Gyre Termes (GUST Font License, `assets/fonts/GUST-FONT-LICENSE.txt`), free clones of
//! Helvetica and Times with the same shapes and widths. Text is laid out (widths, ink boxes, so alignments) with the
//! metrics of the font files ROOT itself lays text out with (`assets/metrics/rootfonts.txt`: ROOT's FreeSans,
//! FreeSerif and symbol.ttf advances, control boxes and kerning pairs); Adobe's core-14 AFM files
//! (`assets/metrics`, free to use with their readme) fill in glyphs those files lack. Symbol (Greek, `±`) is drawn with TeX Gyre Termes, whose Greek is the same upright design.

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

/// By face index; Helvetica-BoldOblique has Helvetica-Bold's widths.
const AFM: [&str; 6] = [
    include_str!("../../assets/metrics/Helvetica.afm"),
    include_str!("../../assets/metrics/Helvetica-Bold.afm"),
    include_str!("../../assets/metrics/Helvetica-Oblique.afm"),
    include_str!("../../assets/metrics/Times-Roman.afm"),
    include_str!("../../assets/metrics/Symbol.afm"),
    include_str!("../../assets/metrics/Helvetica-Bold.afm"),
];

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

/// Unicode for the Adobe glyph names hep-fig can meet outside ASCII.
const NAMES: [(&str, char); 14] = [
    ("plusminus", '±'),
    ("mu", 'μ'),
    ("multiply", '×'),
    ("degree", '°'),
    ("periodcentered", '·'),
    ("quoteright", '\''),
    ("quoteleft", '`'),
    ("minus", '−'),
    ("endash", '–'),
    ("emdash", '—'),
    ("bullet", '•'),
    ("ellipsis", '…'),
    ("divide", '÷'),
    ("logicalnot", '¬'),
];

/// Symbol-encoding codes of the characters ROOT draws in the Symbol font.
fn symbol_code(c: char) -> Option<u8> {
    const LOWER: &str = "αβχδεφγηιϕκλμνοπθρστυϖωξψζ";
    const UPPER: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ";
    if let Some(i) = LOWER.chars().position(|x| x == c) {
        return Some(b'a' + i as u8);
    }
    if let Some(i) = UPPER.chars().position(|x| x == c) {
        return Some(b'A' + i as u8);
    }
    Some(match c {
        '±' => 177,
        '−' => 45,
        '×' => 180,
        '≤' => 163,
        '≥' => 179,
        '∞' => 165,
        '↔' => 171,
        '←' => 172,
        '↑' => 173,
        '→' => 174,
        '↓' => 175,
        '°' => 176,
        '∝' => 181,
        '∂' => 182,
        '•' => 183,
        '÷' => 184,
        '≠' => 185,
        '≡' => 186,
        '≈' => 187,
        '…' => 188,
        'ℵ' => 192,
        '⊗' => 196,
        '⊕' => 197,
        '∩' => 199,
        '∪' => 200,
        '⊃' => 201,
        '⊂' => 204,
        '∈' => 206,
        '∉' => 207,
        '∇' => 209,
        '∏' => 213,
        '√' => 214,
        '·' => 215,
        '∧' => 217,
        '∨' => 218,
        '∑' => 229,
        '∫' => 242,
        '∀' => 34,
        '∃' => 36,
        '⊥' => 94,
        ' ' => 32,
        c if c.is_ascii() => c as u8,
        _ => return None,
    })
}

/// Advance and ink box (x min, y min, x max, y max) in ems, `None` box for blank glyphs.
type Metric = (f64, Option<(f64, f64, f64, f64)>);

const ROOT_FONTS: &str = include_str!("../../assets/metrics/rootfonts.txt");

/// A glyph's advance and control box (x min, y min, x max, y max) in font units.
type Glyph = (i64, Option<(i64, i64, i64, i64)>);

/// One of ROOT's font files' layout metrics, in font units.
#[derive(Default)]
struct Layout {
    upm: i64,
    glyphs: HashMap<char, Glyph>,
    kern: HashMap<(char, char), i64>,
    glyph3: i64,
}

/// The layout metrics of ROOT's fonts for the six faces (FreeSans, FreeSansBold, FreeSansOblique, FreeSerif,
/// symbol.ttf, FreeSansBoldOblique).
fn root_fonts() -> &'static [Layout; 6] {
    static T: OnceLock<[Layout; 6]> = OnceLock::new();
    T.get_or_init(|| {
        let mut t: [Layout; 6] = Default::default();
        for line in ROOT_FONTS.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split_whitespace().collect();
            let i = match f.first() {
                Some(&"sans") => 0,
                Some(&"sansbold") => 1,
                Some(&"sansitalic") => 2,
                Some(&"serif") => 3,
                Some(&"symbol") => 4,
                Some(&"sansbolditalic") => 5,
                _ => continue,
            };
            let n = |k: usize| f.get(k).and_then(|v| v.parse::<i64>().ok());
            let ch = |k: usize| {
                f.get(k)
                    .and_then(|v| v.parse::<u32>().ok())
                    .and_then(char::from_u32)
            };
            match f.get(1) {
                Some(&"upm") => t[i].upm = n(2).unwrap_or(1000),
                Some(&"glyph3") => t[i].glyph3 = n(2).unwrap_or(0),
                Some(&"kern") => {
                    if let (Some(a), Some(b), Some(k)) = (ch(2), ch(3), n(4)) {
                        t[i].kern.insert((a, b), k);
                    }
                }
                _ => {
                    if let (Some(c), Some(adv)) = (ch(1), n(2)) {
                        let bbox = match (n(3), n(4), n(5), n(6)) {
                            (Some(a), Some(b), Some(cc), Some(d)) => Some((a, b, cc, d)),
                            _ => None,
                        };
                        t[i].glyphs.insert(c, (adv, bbox));
                    }
                }
            }
        }
        t
    })
}

fn afm_tables() -> &'static [HashMap<char, Metric>; 6] {
    static T: OnceLock<[HashMap<char, Metric>; 6]> = OnceLock::new();
    T.get_or_init(|| {
        let parse = |afm: &str, symbol: bool| -> HashMap<char, Metric> {
            let mut by_code: HashMap<i32, Metric> = HashMap::new();
            let mut by_name: HashMap<String, Metric> = HashMap::new();
            for line in afm.lines().filter(|l| l.starts_with("C ")) {
                let (mut code, mut wx, mut name, mut bbox) = (-1, 0.0, String::new(), None);
                for field in line.split(';') {
                    let f: Vec<&str> = field.split_whitespace().collect();
                    match f.first() {
                        Some(&"C") => code = f.get(1).and_then(|v| v.parse().ok()).unwrap_or(-1),
                        Some(&"WX") => wx = f.get(1).and_then(|v| v.parse().ok()).unwrap_or(0.0),
                        Some(&"N") => name = f.get(1).unwrap_or(&"").to_string(),
                        Some(&"B") if f.len() == 5 => {
                            let b: Vec<f64> = f[1..].iter().filter_map(|v| v.parse().ok()).collect();
                            if b.len() == 4 && (b[0], b[1], b[2], b[3]) != (0.0, 0.0, 0.0, 0.0) {
                                bbox = Some((b[0] / 1000.0, b[1] / 1000.0, b[2] / 1000.0, b[3] / 1000.0));
                            }
                        }
                        _ => {}
                    }
                }
                let m = (wx / 1000.0, bbox);
                if code >= 0 {
                    by_code.insert(code, m);
                }
                by_name.insert(name, m);
            }
            let mut out = HashMap::new();
            if symbol {
                for c in (32u8..=126).map(char::from).chain("αβχδεφγηιϕκλμνοπθρστυϖωξψζΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ±×≤≥∞↔←↑→↓°∝∂•÷≠≡≈…ℵ⊗⊕∩∪⊃⊂∈∉∇∏√·∧∨∑∫∀∃−⊥".chars()) {
                    if let Some(m) = symbol_code(c).and_then(|k| by_code.get(&(k as i32))) {
                        out.insert(c, *m);
                    }
                }
            } else {
                for k in 32..=126 {
                    if let Some(m) = by_code.get(&k) {
                        out.insert(char::from(k as u8), *m);
                    }
                }
                // StandardEncoding has curly quotes at 39 and 96; WinAnsi (what ROOT writes) has straight ones
                for (name, c) in [("quotesingle", '\''), ("grave", '`')] {
                    if let Some(m) = by_name.get(name) {
                        out.insert(c, *m);
                    }
                }
                for (name, c) in NAMES {
                    if let (Some(m), false) = (by_name.get(name), out.contains_key(&c)) {
                        out.insert(c, *m);
                    }
                }
            }
            out
        };
        [
            parse(AFM[0], false),
            parse(AFM[1], false),
            parse(AFM[2], false),
            parse(AFM[3], false),
            parse(AFM[4], true),
            parse(AFM[5], false),
        ]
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
        f.glyph_bounding_box(g).map(|b| {
            (
                b.x_min as f64 / u,
                b.y_min as f64 / u,
                b.x_max as f64 / u,
                b.y_max as f64 / u,
            )
        }),
    )
}

/// The metrics of `c`: Adobe's for the PostScript font, else the drawing font's (falling back to Liberation Sans).
fn metric(c: char, face: Face) -> Metric {
    let l = &root_fonts()[face.index()];
    if let Some((adv, bbox)) = l.glyphs.get(&c) {
        let u = l.upm as f64;
        return (
            *adv as f64 / u,
            bbox.map(|(a, b, c2, d)| (a as f64 / u, b as f64 / u, c2 as f64 / u, d as f64 / u)),
        );
    }
    if let Some(m) = afm_tables()[face.index()].get(&c) {
        return *m;
    }
    let f = ttf_face(face);
    if let Some(g) = f.glyph_index(c) {
        return face_glyph_metric(f, g);
    }
    let lib = liberation_face();
    if let Some(g) = lib.glyph_index(c) {
        return face_glyph_metric(lib, g);
    }
    (0.5, None)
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
    let f = &ttf_faces()[3];
    let drawn = if let Some(g) = f.glyph_index(c) {
        f.glyph_hor_advance(g)
            .map_or(0.0, |a| a as f64 / f.units_per_em() as f64)
    } else {
        let lib = liberation_face();
        lib.glyph_index(c)
            .and_then(|g| lib.glyph_hor_advance(g))
            .map_or(0.0, |a| a as f64 / lib.units_per_em() as f64)
    };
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

/// Text is measured at no more pixels than this either way, so that the fixed-point products stay in 64 bits.
const LARGEST: f64 = 1e12;

/// The extent of `text` in `face` at `px` pixels: the ink box of the laid-out glyphs, grown to whole pixels.
pub fn extent(text: &str, face: Face, px: f64) -> Extent {
    if text.is_empty() {
        return Extent::default();
    }
    // FreeType's fixed-point arithmetic (26.6 pixels, 16.16 scale) on ROOT's font files, as ROOT's TTF class gets
    // its boxes; glyphs those files lack fall back to the other metrics, scaled to the file's units
    let l = &root_fonts()[face.index()];
    let upm = if l.upm > 0 { l.upm } else { 1000 };
    let mulfix = |a: i64, b: i64| -> i64 {
        let r = (a.abs() * b.abs() + 0x8000) >> 16;
        if (a < 0) != (b < 0) {
            -r
        } else {
            r
        }
    };
    let px = px.round().clamp(-LARGEST, LARGEST) as i64;
    let scale = (px * 64 * 65536 + upm / 2) / upm;
    let units = |em: f64| (em * upm as f64).round() as i64;
    let glyph = |c: char| -> Glyph {
        l.glyphs.get(&c).copied().unwrap_or_else(|| {
            let (adv, bbox) = metric(c, face);
            (
                units(adv),
                bbox.map(|(a, b, c2, d)| (units(a), units(b), units(c2), units(d))),
            )
        })
    };
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    let mut pen = 0i64;
    let mut prev: Option<char> = None;
    for c in text.chars() {
        // TTF::LayoutGlyphs: kerning between neighbours ('kern' table, unfitted)
        if let Some(p) = prev {
            pen += mulfix(l.kern.get(&(p, c)).copied().unwrap_or(0), scale);
        }
        prev = Some(c);
        let (adv, bbox) = glyph(c);
        // an empty glyph (a blank) has the control box (0, 0, 0, 0), wherever it is
        let (a, b, cx, d) = bbox.map_or((0, 0, 0, 0), |(a, b, c2, d)| {
            (
                pen + mulfix(a, scale),
                mulfix(b, scale),
                pen + mulfix(c2, scale),
                mulfix(d, scale),
            )
        });
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(cx);
        y1 = y1.max(d);
        pen += mulfix(adv, scale);
    }
    // TTF::PrepareString: trailing blanks count the whole-pixel advance of glyph 3 of the font file (quotedbl in
    // FreeSans and FreeSerif, space in symbol.ttf), not the blank's
    let blanks = text.chars().rev().take_while(|&c| c == ' ').count() as i64;
    let glyph3 = if l.glyph3 > 0 {
        l.glyph3
    } else {
        units(advance(' ', face))
    };
    let trailing = blanks * (mulfix(glyph3, scale) >> 6);
    // ft_glyph_bbox_pixels: the box grown to whole pixels
    let (x0, y0) = (x0.div_euclid(64), y0.div_euclid(64));
    let (x1, y1) = ((x1 + 63).div_euclid(64), (y1 + 63).div_euclid(64));
    Extent {
        width: (x1 + (-x0).max(0) + trailing) as f64,
        ascent: y1 as f64,
        descent: y0.abs() as f64,
    }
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
