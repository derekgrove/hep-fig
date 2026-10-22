//! The embedded fonts and their metrics.
//!
//! ROOT's PDFs name the PostScript base fonts (Helvetica, Times, Symbol) without embedding them. hepfig draws with
//! TeX Gyre Heros and TeX Gyre Termes (GUST Font License, `assets/fonts/GUST-FONT-LICENSE.txt`), free clones of
//! Helvetica and Times with the same shapes and widths, and lays text out with Adobe's metrics of the real fonts
//! (`assets/metrics`, the core-14 AFM files, free to use with their readme), so widths, ink boxes and therefore
//! alignments are ROOT's. Symbol (Greek, `±`) is drawn with TeX Gyre Termes, whose Greek is the same upright design.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use resvg::usvg;

const SANS: &[u8] = include_bytes!("../../assets/fonts/texgyreheros-regular.otf");
const SANS_BOLD: &[u8] = include_bytes!("../../assets/fonts/texgyreheros-bold.otf");
const SANS_ITALIC: &[u8] = include_bytes!("../../assets/fonts/texgyreheros-italic.otf");
const SERIF: &[u8] = include_bytes!("../../assets/fonts/texgyretermes-regular.otf");
/// TeX Gyre Heros draws `<` and `>` as narrow chevrons; Helvetica's are wide. Those two come from Liberation Sans
/// (SIL Open Font License 1.1, `assets/fonts/LICENSE_LIBERATION`), whose `<` and `>` have Helvetica's shape.
const ANGLES: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Regular.ttf");

const AFM: [&str; 5] = [
    include_str!("../../assets/metrics/Helvetica.afm"),
    include_str!("../../assets/metrics/Helvetica-Bold.afm"),
    include_str!("../../assets/metrics/Helvetica-Oblique.afm"),
    include_str!("../../assets/metrics/Times-Roman.afm"),
    include_str!("../../assets/metrics/Symbol.afm"),
];

/// One face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// Helvetica (ROOT font 4x).
    Sans,
    /// Helvetica-Bold (6x, 7x).
    SansBold,
    /// Helvetica-Oblique (5x).
    SansItalic,
    /// Times (1x, 2x, 3x, 13x).
    Serif,
    /// Symbol (12x, 15x).
    Symbol,
}

impl Face {
    /// The face of a ROOT font number (`42`, `132`, ...: the tens give the font, the last digit the precision).
    pub fn of_root(font: u16) -> Face {
        match font / 10 {
            5 => Face::SansItalic,
            6 | 7 => Face::SansBold,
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
            Face::Serif | Face::Symbol => "font-family=\"TeX Gyre Termes\"",
        }
    }

    /// Whether this is a Helvetica face (whose `<` and `>` are drawn from Liberation Sans).
    pub fn is_sans(self) -> bool {
        matches!(self, Face::Sans | Face::SansBold | Face::SansItalic)
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Unicode for the Adobe glyph names hepfig can meet outside ASCII.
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
        ' ' => 32,
        c if c.is_ascii() => c as u8,
        _ => return None,
    })
}

/// Advance and ink box (x min, y min, x max, y max) in ems, `None` box for blank glyphs.
type Metric = (f64, Option<(f64, f64, f64, f64)>);

fn afm_tables() -> &'static [HashMap<char, Metric>; 5] {
    static T: OnceLock<[HashMap<char, Metric>; 5]> = OnceLock::new();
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
                for c in (32u8..=126).map(char::from).chain("αβχδεφγηιϕκλμνοπθρστυϖωξψζΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ±×≤≥∞↔←↑→↓°∝∂•÷≠≡≈…ℵ⊗⊕∩∪⊃⊂∈∉∇∏√·∧∨∑∫∀∃".chars()) {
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
        [parse(AFM[0], false), parse(AFM[1], false), parse(AFM[2], false), parse(AFM[3], false), parse(AFM[4], true)]
    })
}

fn ttf_faces() -> &'static [ttf_parser::Face<'static>; 4] {
    static FACES: OnceLock<[ttf_parser::Face<'static>; 4]> = OnceLock::new();
    FACES.get_or_init(|| {
        let face = |data: &'static [u8]| ttf_parser::Face::parse(data, 0).expect("an embedded font");
        [face(SANS), face(SANS_BOLD), face(SANS_ITALIC), face(SERIF)]
    })
}

/// The metrics of `c`: Adobe's for the PostScript font, else the drawing font's.
fn metric(c: char, face: Face) -> Metric {
    if let Some(m) = afm_tables()[face.index()].get(&c) {
        return *m;
    }
    let f = &ttf_faces()[face.index().min(3)];
    let u = f.units_per_em() as f64;
    match f.glyph_index(c) {
        Some(g) => (
            f.glyph_hor_advance(g).unwrap_or(0) as f64 / u,
            f.glyph_bounding_box(g).map(|b| (b.x_min as f64 / u, b.y_min as f64 / u, b.x_max as f64 / u, b.y_max as f64 / u)),
        ),
        None => (0.5, None),
    }
}

/// Advance width of `c` in ems.
pub fn advance(c: char, face: Face) -> f64 {
    metric(c, face).0
}

/// How far (in ems) to move a Symbol character drawn with TeX Gyre Termes so it sits in the middle of the
/// Symbol glyph's width (Symbol's Greek is wider than Times'); zero for the other faces.
pub fn symbol_shift(c: char, face: Face) -> f64 {
    if face != Face::Symbol {
        return 0.0;
    }
    let f = &ttf_faces()[3];
    let drawn = f.glyph_index(c).and_then(|g| f.glyph_hor_advance(g)).map_or(0.0, |a| a as f64 / f.units_per_em() as f64);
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

/// The extent of `text` in `face` at `px` pixels: the ink box of the laid-out glyphs, grown to whole pixels.
pub fn extent(text: &str, face: Face, px: f64) -> Extent {
    if text.is_empty() {
        return Extent::default();
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut pen = 0.0;
    for c in text.chars() {
        let (adv, bbox) = metric(c, face);
        let (a, b, cx, d) = bbox.map_or((0.0, 0.0, 0.0, 0.0), |(a, b, c2, d)| (pen + a * px, b * px, pen + c2 * px, d * px));
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(cx);
        y1 = y1.max(d);
        pen += adv * px;
    }
    let trailing: f64 = text.chars().rev().take_while(|&c| c == ' ').map(|c| advance(c, face) * px).sum();
    let (x0, y0, x1, y1) = (x0.floor(), y0.floor(), x1.ceil(), y1.ceil());
    Extent { width: x1 + (-x0).max(0.0) + trailing, ascent: y1, descent: y0.abs() }
}

/// The fonts as the SVG renderers look them up.
pub fn database() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        for data in [SANS, SANS_BOLD, SANS_ITALIC, SERIF, ANGLES] {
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
        // Helvetica: '0' is 556/1000 wide, 'M' 833/1000; Times 'M' 889; Symbol mu 576
        assert!((advance('0', Face::Sans) - 0.556).abs() < 1e-9);
        assert!((advance('M', Face::Sans) - 0.833).abs() < 1e-9);
        assert!((advance('M', Face::Serif) - 0.889).abs() < 1e-9);
        assert!((advance('μ', Face::Symbol) - 0.576).abs() < 1e-9);
        assert!((advance('±', Face::Symbol) - 0.549).abs() < 1e-9);
        // the drawing fonts have the same widths
        let f = &ttf_faces()[0];
        let g = f.glyph_index('M').unwrap();
        assert!((f.glyph_hor_advance(g).unwrap() as f64 / f.units_per_em() as f64 - 0.833).abs() < 0.001);
        let e = extent("10", Face::Sans, 16.0);
        assert!(e.width > 16.0 && e.width < 19.0 && e.ascent == 12.0, "{e:?}");
    }
}
