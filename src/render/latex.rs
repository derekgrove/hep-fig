// Derived from ROOT 6.30 graf2d/graf/src/TLatex.cxx (LGPL-2.1-or-later);
// translated to Rust and modified for hepfig, 2026. See NOTICE.

//! ROOT's TLatex text layout, for the subset of its `#` syntax that analysis figures use.
//!
//! This is a port of the layout rules of ROOT's `TLatex::Analyse` (ROOT 6.30, graf2d/graf/src/TLatex.cxx), so
//! labels land where ROOT puts them: a string splits at its first top-level `}` or `#command`; `^{}` and `_{}`
//! are 1/1.5 the size, raised by 0.6 of the base's ink height plus the script's depth (lowered by the base's
//! depth plus 0.6 of the script's height); sizes and positions are whole pixels the way ROOT's FreeType layer
//! reports them. Supported: `^{}`, `_{}` (also together), `#frac{}{}`, `#sqrt{}`, `#bf{}`, `#it{}`, `#color[n]{}`,
//! `#scale[f]{}`, `#font[n]{}`, `#kern[dx]{}`, `#lower[dy]{}`, `#minus`, `#plus`, Greek letters (`#mu`,
//! `#chi`, `#Delta`, ...), `#pm`, `#mp`, `#perp`, `#times`, `#leq`, `#geq`, `#rightarrow`, `#bar{}`, `#tilde{}`,
//! `#hat{}` and the other ROOT symbols with a Unicode equivalent. Unknown `#commands` are printed as written.

use super::canvas::{Canvas, Color, Stroke};
use super::fonts::{self, Face};

/// ROOT's TTF size factor (`kScale` in TTF.cxx): text of size s on a pad h pixels high is int(s*h*0.93376+0.5) px.
pub const TTF_SCALE: f64 = 0.93376;
const FACTOR_SIZE: f64 = 1.5;
const FACTOR_POS: f64 = 0.6;
const LIMIT_FACTOR_SIZE: f64 = 3.0;

/// The pad a text is drawn in, in canvas pixels.
#[derive(Debug, Clone, Copy)]
pub struct Pad {
    /// `TLatex::GetHeight()`: the smaller of the pad's width and height, in pixels (not rounded).
    pub height: f64,
    /// The pad height in whole pixels, which ROOT's text sizes use.
    pub ttf_height: f64,
}

impl Pad {
    /// The pixel size of text of size `size` (a fraction of the pad height).
    pub fn px(&self, size: f64) -> f64 {
        (size * self.ttf_height * TTF_SCALE + 0.5).floor()
    }

    /// How large a pixel of text is drawn, in canvas pixels (ROOT's PDF output scales text by the pad's exact
    /// height over its whole-pixel height).
    pub fn draw_scale(&self) -> f64 {
        self.height / self.ttf_height
    }
}

/// A formula's extent: width, height above the baseline (`over`) and below it (`under`), in pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FormSize {
    pub width: f64,
    pub over: f64,
    pub under: f64,
}

impl FormSize {
    fn new(width: f64, over: f64, under: f64) -> Self {
        FormSize { width, over, under }
    }
    pub fn height(&self) -> f64 {
        self.over + self.under
    }
    fn plus(self, o: FormSize) -> FormSize {
        FormSize::new(self.width + o.width, self.over.max(o.over), self.under.max(o.under))
    }
}

#[derive(Debug, Clone, Copy)]
struct Spec {
    size: f64,
    font: u16,
    /// A `#color[n]{}` colour, else the text's own.
    color: Option<Color>,
}

/// What a formula paints, in unrotated pixels.
#[derive(Debug, Clone)]
enum Item {
    Text { x: f64, y: f64, text: String, font: u16, size: f64, turn: f64, color: Option<Color> },
    /// A line `w` ROOT line widths wide.
    Line { x1: f64, y1: f64, x2: f64, y2: f64, w: f64, color: Option<Color> },
    /// A mark ROOT's PDF output places itself (TPDF::Text): anchored at the whole pixel of (x, y), then moved by
    /// (dx, dy) in the text's own frame without rounding.
    Mark { x: f64, y: f64, dx: f64, dy: f64, text: String, font: u16, size: f64 },
}

struct Layout<'a> {
    pad: &'a Pad,
    origin_size: f64,
    italic: bool,
    items: Vec<Item>,
}

const GREEK: [&str; 54] = [
    "alpha", "beta", "chi", "delta", "varepsilon", "phi", "gamma", "eta", "iota", "varphi", "kappa", "lambda",
    "mu", "nu", "omicron", "pi", "theta", "rho", "sigma", "tau", "upsilon", "varomega", "omega", "xi", "psi",
    "zeta", "Alpha", "Beta", "Chi", "Delta", "Epsilon", "Phi", "Gamma", "Eta", "Iota", "vartheta", "Kappa",
    "Lambda", "Mu", "Nu", "Omicron", "Pi", "Theta", "Rho", "Sigma", "Tau", "Upsilon", "varsigma", "Omega", "Xi",
    "Psi", "Zeta", "varUpsilon", "epsilon",
];
const GREEK_UNICODE: [char; 54] = [
    'α', 'β', 'χ', 'δ', 'ε', 'φ', 'γ', 'η', 'ι', 'ϕ', 'κ', 'λ', 'μ', 'ν', 'ο', 'π', 'θ', 'ρ', 'σ', 'τ', 'υ', 'ϖ',
    'ω', 'ξ', 'ψ', 'ζ', 'Α', 'Β', 'Χ', 'Δ', 'Ε', 'Φ', 'Γ', 'Η', 'Ι', 'ϑ', 'Κ', 'Λ', 'Μ', 'Ν', 'Ο', 'Π', 'Θ', 'Ρ',
    'Σ', 'Τ', 'Υ', 'ς', 'Ω', 'Ξ', 'Ψ', 'Ζ', 'ϒ', 'ϵ',
];
/// ROOT's special characters (TLatex `tab2`) that have a Unicode equivalent.
const SPECIAL: [(&str, char); 44] = [
    ("leq", '≤'), ("/", '⁄'), ("infty", '∞'), ("club", '♣'), ("diamond", '♦'), ("heart", '♥'), ("spade", '♠'),
    ("leftrightarrow", '↔'), ("leftarrow", '←'), ("uparrow", '↑'), ("rightarrow", '→'), ("downarrow", '↓'),
    ("circ", '°'), ("pm", '±'), ("doublequote", '"'), ("geq", '≥'), ("times", '×'), ("propto", '∝'),
    ("partial", '∂'), ("bullet", '•'), ("divide", '÷'), ("neq", '≠'), ("equiv", '≡'), ("approx", '≈'),
    ("3dots", '…'), ("aleph", 'ℵ'), ("otimes", '⊗'), ("oplus", '⊕'), ("cap", '∩'), ("cup", '∪'),
    ("supset", '⊃'), ("subset", '⊂'), ("in", '∈'), ("notin", '∉'), ("nabla", '∇'), ("prod", '∏'), ("surd", '√'),
    ("upoint", '·'), ("wedge", '∧'), ("vee", '∨'), ("sum", '∑'), ("int", '∫'), ("forall", '∀'), ("exists", '∃'),
];
const ABOVE: [&str; 10] = ["bar", "vec", "dot", "hat", "ddot", "acute", "grave", "check", "tilde", "slash"];

/// The Symbol font number for the current italic state.
fn symbol(italic: bool) -> u16 {
    if italic {
        152
    } else {
        122
    }
}

impl<'a> Layout<'a> {
    fn trunc(&self, v: f64) -> f64 {
        v.trunc()
    }

    /// The extent of a plain string, as `TText::GetTextExtent` / `GetTextAscentDescent` report it.
    fn plain(&self, spec: Spec, text: &str) -> FormSize {
        let px = self.pad.px(spec.size);
        let e = fonts::extent(text, Face::of_root(spec.font), px);
        FormSize::new(e.width, e.ascent, e.descent)
    }

    fn analyse(&mut self, x: f64, y: f64, spec: Spec, t: &str, show: bool) -> FormSize {
        let b = t.as_bytes();
        // strip enclosing braces
        let (mut deb, mut fin) = (0usize, 0usize);
        loop {
            let len = b.len() - deb - fin;
            if len == 0 {
                return FormSize::default();
            }
            if b[deb] == b'{' && b[b.len() - fin - 1] == b'}' {
                let mut n = 0i32;
                let mut same = true;
                for i in deb..b.len() - fin {
                    // "@{" and "@}" (CheckLatexSyntax's marks for braces outside an operator) do not count
                    let marked = i > 0 && b[i - 1] == b'@';
                    if b[i] == b'{' && !marked {
                        n += 1;
                    }
                    if b[i] == b'}' && !marked {
                        n -= 1;
                    }
                    if n == 0 && i + 2 < b.len() - fin {
                        same = false;
                        break;
                    }
                }
                if same {
                    deb += 1;
                    fin += 1;
                    if deb + fin >= b.len() {
                        return FormSize::default();
                    }
                    continue;
                }
            }
            break;
        }
        let text = &t[deb..t.len() - fin];
        let b = text.as_bytes();
        let length = b.len();

        let mut indice = spec.size / FACTOR_SIZE;
        if indice < self.origin_size / FACTOR_SIZE.powf(LIMIT_FACTOR_SIZE) - 0.001 {
            indice = spec.size;
        }
        let small = Spec { size: indice, ..spec };

        let (mut op_power, mut op_under, mut op_frac) = (-1i64, -1i64, -1i64);
        let (mut op_curly_curly, mut op_close_curly) = (-1i64, -2i64);
        let (mut op_bf, mut op_it, mut op_greek, mut op_spec, mut op_above) = (-1i64, -1i64, -1i64, -1i64, -1i64);
        let (mut op_mp, mut op_perp, mut op_minus, mut op_plus, mut op_sqrt) = (false, false, false, false, false);
        let mut op_other: Option<(usize, usize)> = None; // #color[..]{..}, #font, #scale, #kern, #lower, #mbox: show the argument
        let mut found = false;
        let mut braces = 0i32;
        let mut spec_len = 0usize;
        let mut i = 0usize;
        while i < length {
            let marked = i > 0 && b[i - 1] == b'@';
            match b[i] {
                b'{' if !marked => braces += 1,
                b'}' => {
                    if !marked {
                        braces -= 1;
                    }
                    if braces == 0 {
                        if i + 1 < length && b[i + 1] == b'{' && op_curly_curly == -1 {
                            op_curly_curly = i as i64;
                        }
                        if i + 2 < length {
                            if b[i + 1] != b'{'
                                && !(b[i + 2] == b'{' && (b[i + 1] == b'^' || b[i + 1] == b'_'))
                                && op_close_curly == -2
                            {
                                op_close_curly = i as i64;
                            }
                        } else if i + 1 < length {
                            if b[i + 1] != b'{' && op_close_curly == -2 {
                                op_close_curly = i as i64;
                            }
                        } else if op_close_curly == -2 {
                            op_close_curly = i as i64;
                        }
                    }
                }
                _ => {}
            }
            if i + 1 < length {
                if &b[i..i + 2] == b"^{" && op_power == -1 && braces == 0 {
                    op_power = i as i64;
                }
                if &b[i..i + 2] == b"_{" && op_under == -1 && braces == 0 {
                    op_under = i as i64;
                }
            }
            if b[i] == b'#' && !found && braces == 0 {
                let rest = &text[i + 1..];
                let split = |found: &mut bool, close: &mut i64| {
                    *found = true;
                    if i > 0 && *close == -2 {
                        *close = i as i64 - 1;
                    }
                };
                if rest.starts_with("frac{") {
                    op_frac = i as i64;
                    split(&mut found, &mut op_close_curly);
                } else if rest.starts_with("sqrt{") {
                    op_sqrt = true;
                    split(&mut found, &mut op_close_curly);
                } else if rest.starts_with("minus") {
                    op_minus = true;
                    split(&mut found, &mut op_close_curly);
                } else if rest.starts_with("plus") {
                    op_plus = true;
                    split(&mut found, &mut op_close_curly);
                } else if ["color", "font", "scale", "kern", "lower", "mbox"]
                    .iter()
                    .any(|k| rest.starts_with(&format!("{k}[")) || rest.starts_with(&format!("{k}{{")))
                {
                    op_other = Some((i, rest.find('{').map_or(1, |p| p + 1)));
                    split(&mut found, &mut op_close_curly);
                } else if rest.starts_with("perp") {
                    op_perp = true;
                    split(&mut found, &mut op_close_curly);
                } else if rest.starts_with("bf{") || rest.starts_with("bf[") {
                    op_bf = i as i64;
                    split(&mut found, &mut op_close_curly);
                } else if rest.starts_with("it{") || rest.starts_with("it[") {
                    op_it = i as i64;
                    split(&mut found, &mut op_close_curly);
                } else if rest.starts_with("mp") {
                    op_mp = true;
                    split(&mut found, &mut op_close_curly);
                } else {
                    for (k, g) in GREEK.iter().enumerate() {
                        if !found && rest.len() > g.len() - 1 && rest.starts_with(g) {
                            op_greek = k as i64;
                            split(&mut found, &mut op_close_curly);
                        }
                    }
                    for (k, a) in ABOVE.iter().enumerate() {
                        if !found && rest.starts_with(a) {
                            op_above = k as i64;
                            split(&mut found, &mut op_close_curly);
                        }
                    }
                    if !found {
                        for (k, (s, _)) in SPECIAL.iter().enumerate() {
                            if (op_spec == -1 || s.len() > spec_len) && rest.starts_with(s) {
                                spec_len = s.len();
                                op_spec = k as i64;
                            }
                        }
                        if op_spec > -1 {
                            split(&mut found, &mut op_close_curly);
                        }
                    }
                }
            }
            i += 1;
        }

        let len = length as i64;
        if op_close_curly > -1 && op_close_curly < len - 1 {
            let cut = op_close_curly as usize + 1;
            let fs1 = self.analyse(x, y, spec, &text[..cut], false);
            let fs2 = self.analyse(x, y, spec, &text[cut..], false);
            if show {
                self.analyse(x + fs1.width, y, spec, &text[cut..], true);
                self.analyse(x, y, spec, &text[..cut], true);
            }
            return fs1.plus(fs2);
        }
        if op_power > -1 && op_under > -1 {
            let (min, max) = (op_power.min(op_under) as usize, op_power.max(op_under) as usize);
            let fs1 = self.analyse(x, y, spec, &text[..min], false);
            let fs2 = self.analyse(x, y, small, &text[min + 1..max], false);
            let fs3 = self.analyse(x, y, small, &text[max + 1..], false);
            let (h1, h2) = if op_power < op_under {
                (-fs1.over * FACTOR_POS - fs2.under, fs1.under + fs3.over * FACTOR_POS)
            } else {
                (fs1.under + fs2.over * FACTOR_POS, -fs1.over * FACTOR_POS - fs3.under)
            };
            if show {
                self.analyse(x + fs1.width, y + h2, small, &text[max + 1..], true);
                self.analyse(x + fs1.width, y + h1, small, &text[min + 1..max], true);
                self.analyse(x, y, spec, &text[..min], true);
            }
            let w = fs1.width + fs2.width.max(fs3.width);
            return if op_power < op_under {
                FormSize::new(w, fs1.over * FACTOR_POS + fs2.height(), fs1.under + fs3.height() - fs3.over * (1.0 - FACTOR_POS))
            } else {
                FormSize::new(w, fs1.over * FACTOR_POS + fs3.height(), fs1.under + fs2.height() - fs2.over * (1.0 - FACTOR_POS))
            };
        }
        if op_power > -1 {
            let p = op_power as usize;
            let fs1 = self.analyse(x, y, spec, &text[..p], false);
            let fs2 = self.analyse(x, y, small, &text[p + 1..], false);
            if show {
                let over = if fs1.over <= 0.0 { 1.5 * fs2.over } else { fs1.over };
                self.analyse(x + fs1.width, y - over * FACTOR_POS - fs2.under, small, &text[p + 1..], true);
                self.analyse(x, y, spec, &text[..p], true);
            }
            return FormSize::new(fs1.width + fs2.width, fs1.over * FACTOR_POS + fs2.over, fs1.under);
        }
        if op_under > -1 {
            let p = op_under as usize;
            let fs1 = self.analyse(x, y, spec, &text[..p], false);
            let fs2 = self.analyse(x, y, small, &text[p + 1..], false);
            if show {
                self.analyse(x + fs1.width, y + fs1.under + fs2.over * FACTOR_POS, small, &text[p + 1..], true);
                self.analyse(x, y, spec, &text[..p], true);
            }
            return FormSize::new(fs1.width + fs2.width, fs1.over, fs1.under + fs2.under + fs2.over * FACTOR_POS);
        }
        if op_minus {
            // TLatex: a Symbol "-" (minus), the rest half the text size to the right
            let square = self.pad.height * spec.size / 2.0;
            let fs1 = self.analyse(x + square, y, spec, &text[6..], show);
            if show {
                self.items.push(Item::Text { x, y, text: "\u{2212}".into(), font: 122, size: spec.size, turn: 0.0, color: spec.color });
            }
            return fs1.plus(FormSize::new(square, square, 0.0));
        }
        if op_plus {
            // TLatex: a Symbol "+", the rest half the text size to the right
            let square = self.pad.height * spec.size / 2.0;
            let fs1 = self.analyse(x + square, y, spec, &text[5..], show);
            if show {
                self.items.push(Item::Text { x, y, text: "+".into(), font: 122, size: spec.size, turn: 0.0, color: spec.color });
            }
            return fs1.plus(FormSize::new(square, square, 0.0));
        }
        if op_sqrt {
            // TLatex `#sqrt{arg}`: the argument half the text size to the right, under a radical of three lines
            let unit = self.pad.height * spec.size;
            let arg = &text[6..length - 1];
            let fs1 = self.analyse(x + unit / 2.0, y, spec, arg, show);
            if show {
                let (x1, x2) = (x + unit * 2.0 / 5.0, x + unit / 2.0 + fs1.width);
                let (y1, y2) = (y - fs1.over, y + fs1.under);
                let y3 = y1 - unit / 4.0;
                let dx = (y2 - y3) / 8.0;
                let ascent = fonts::extent(text, Face::of_root(spec.font), self.pad.px(spec.size)).ascent;
                let (w1, w2) = if ascent > 12.0 { (2f64.max((dx / 2.0).trunc()), 1f64.max((dx / 4.0).trunc())) } else { (1.0, 1.0) };
                self.items.push(Item::Line { x1: x1 - 2.0 * dx, y1, x2: x1 - dx, y2, w: w1, color: spec.color });
                self.items.push(Item::Line { x1: x1 - dx, y1: y2, x2: x1, y2: y3, w: w2, color: spec.color });
                self.items.push(Item::Line { x1, y1: y3, x2, y2: y3, w: w2, color: spec.color });
            }
            return FormSize::new(fs1.width + unit / 2.0, fs1.over + unit / 4.0, fs1.under);
        }
        if op_mp {
            let square = self.pad.height * spec.size / 2.0;
            let fs1 = self.analyse(x + square, y, spec, &text[3..], show);
            if show {
                // ROOT draws a Symbol "±" turned by 180 degrees
                self.items.push(Item::Text {
                    x: x + square,
                    y: y - 1.25 * square,
                    text: "±".into(),
                    font: symbol(self.italic),
                    size: spec.size,
                    turn: 180.0,
                    color: spec.color,
                });
            }
            return fs1.plus(FormSize::new(square, square, 0.0));
        }
        if op_perp {
            let square = self.pad.height * spec.size / 1.4;
            let fs1 = self.analyse(x + 0.5 * square, y, spec, &text[5..], show);
            if show {
                let x0 = x + 0.5 * square;
                let (x1, x2) = (x0 - 0.48 * square, x0 + 0.48 * square);
                let y1 = y + 0.6 * square;
                let y2 = y1 - 1.3 * square;
                self.items.push(Item::Line { x1, y1, x2, y2: y1, w: 2.0, color: spec.color });
                self.items.push(Item::Line { x1: x0, y1, x2: x0, y2, w: 2.0, color: spec.color });
            }
            return fs1;
        }
        if op_greek > -1 {
            let k = op_greek as usize;
            let letter = GREEK_UNICODE[k].to_string();
            let gspec = Spec { font: symbol(self.italic), ..spec };
            let fs1 = self.analyse(x, y, gspec, &letter, false);
            let rest = &text[1 + GREEK[k].len()..];
            let fs2 = self.analyse(x, y, spec, rest, false);
            if show {
                self.analyse(x + fs1.width, y, spec, rest, true);
                self.analyse(x, y, gspec, &letter, true);
            }
            return fs1.plus(fs2);
        }
        if op_spec > -1 {
            let (name, ch) = SPECIAL[op_spec as usize];
            let letter = ch.to_string();
            let gspec = Spec { font: symbol(self.italic), ..spec };
            let fs1 = self.analyse(x, y, gspec, &letter, false);
            let rest = &text[1 + name.len()..];
            let fs2 = self.analyse(x, y, spec, rest, false);
            if show {
                self.analyse(x + fs1.width, y, spec, rest, true);
                self.analyse(x, y, gspec, &letter, true);
            }
            return fs1.plus(fs2);
        }
        if op_above > -1 {
            let k = op_above as usize;
            let arg = &text[1 + ABOVE[k].len()..];
            let fs1 = self.analyse(x, y, spec, arg, show);
            if show {
                let sub = self.pad.height * spec.size / 14.0;
                match ABOVE[k] {
                    "bar" => {
                        let yp = y - fs1.over - sub;
                        self.items.push(Item::Line { x1: x, y1: yp, x2: x + fs1.width, y2: yp, w: 2.0, color: spec.color });
                    }
                    "tilde" => {
                        // TLatex hands the tilde to the PDF writer at (centre, top - 4 sub) with alignment 22, in the
                        // font and size of the last text it wrote (the accented one); TPDF::Text then centres it with
                        // FreeType's width and lowers it by 0.4 of the whole-pixel text size
                        let (font, size) = match self.items.last() {
                            Some(Item::Text { font, size, .. }) => (*font, *size),
                            _ => (spec.font, spec.size),
                        };
                        let face = Face::of_root(font);
                        let w = fonts::extent("~", face, self.pad.px(size)).width;
                        self.items.push(Item::Mark {
                            x: x + fs1.width / 2.0,
                            y: y - fs1.over - 4.0 * sub,
                            dx: -w / 2.0,
                            dy: 0.4 * (size * self.pad.height).trunc(),
                            // Symbol's "similar" (code 126) is drawn with TeX Gyre Termes' "~", the same shape and place
                            text: "~".into(),
                            font,
                            size,
                        });
                    }
                    "hat" => {
                        // two strokes meeting above the middle (TLatex: y1 = y - 9 sub, 2 sub higher at the tip)
                        let x2 = x + fs1.width / 2.0;
                        let y1 = y - 9.0 * sub;
                        let y2 = y1 - 2.0 * sub;
                        let (x1, x3) = (x2 - fs1.width / 3.0, x2 + fs1.width / 3.0);
                        self.items.push(Item::Line { x1, y1, x2, y2, w: 2.0, color: spec.color });
                        self.items.push(Item::Line { x1: x2, y1: y2, x2: x3, y2: y1, w: 2.0, color: spec.color });
                    }
                    _ => {}
                }
            }
            // TLatex: the accent adds 1/3 of the text size above (1/4 for #vec)
            let extra = self.pad.height * spec.size / if ABOVE[k] == "vec" { 4.0 } else { 3.0 };
            return FormSize::new(fs1.width, fs1.over + extra, fs1.under);
        }
        if op_frac > -1 && op_curly_curly > -1 {
            let f = op_frac as usize;
            let cc = op_curly_curly as usize;
            let num = &text[f + 6..cc];
            let den = &text[cc + 2..length - 1];
            let height = self.pad.height * spec.size / 8.0;
            let fs1 = self.analyse(x, y, spec, num, false);
            let fs2 = self.analyse(x, y, spec, den, false);
            if show {
                let (w1, w2) = if fs1.width < fs2.width {
                    ((fs2.width - fs1.width) / 2.0, 0.0)
                } else {
                    (0.0, (fs1.width - fs2.width) / 2.0)
                };
                self.analyse(x + w2, y + fs2.over - height, spec, den, true);
                self.analyse(x + w1, y - fs1.under - 3.0 * height, spec, num, true);
                let yb = y - 2.0 * height;
                self.items.push(Item::Line { x1: x, y1: yb, x2: x + fs1.width.max(fs2.width), y2: yb, w: 2.0, color: spec.color });
            }
            return FormSize::new(fs1.width.max(fs2.width), fs1.height() + 3.0 * height, fs2.height() - height);
        }
        if let Some((start, open)) = op_other {
            // #name[param]{arg}: the argument from its opening brace to the end
            let arg = &text[start + open..length];
            let head = &text[start + 1..start + open];
            let (name, param) = match head.split_once('[') {
                Some((n, p)) => (n, p.trim_end_matches(']')),
                None => (head, ""),
            };
            let number = param.trim().parse::<f64>().ok();
            let mut inner = spec;
            match (name, number) {
                ("color", Some(n)) => inner.color = Some(super::colors::root(n as i32).unwrap_or(Color::BLACK)),
                ("font", Some(n)) => inner.font = n as u16,
                ("scale", Some(f)) => inner.size = f * spec.size,
                ("kern", Some(dx)) => {
                    let fs1 = self.analyse(x, y, spec, arg, false);
                    let ddx = (dx as f32 as f64) * fs1.width;
                    if show {
                        self.analyse(x + ddx, y, spec, arg, true);
                    }
                    return FormSize::new(fs1.width + ddx, fs1.over, fs1.under);
                }
                ("lower", Some(dy)) => {
                    let fs1 = self.analyse(x, y, spec, arg, false);
                    let ddy = (dy as f32 as f64) * fs1.height();
                    if show {
                        self.analyse(x, y + ddy, spec, arg, true);
                    }
                    return FormSize::new(fs1.width, fs1.over + ddy, fs1.under + ddy);
                }
                _ => {}
            }
            return self.analyse(x, y, inner, arg, show);
        }
        if op_bf > -1 {
            // ROOT's bold variant of each font
            const LUT: [u16; 15] = [3, 13, 1, 6, 7, 4, 5, 10, 11, 8, 9, 12, 2, 14, 15];
            let id = spec.font / 10;
            let id = if (1..=15).contains(&id) { LUT[id as usize - 1] } else { id };
            let bspec = Spec { font: id * 10 + spec.font % 10, ..spec };
            return self.analyse(x, y, bspec, &text[3..], show);
        }
        if op_it > -1 {
            const LUT: [u16; 15] = [13, 3, 2, 5, 4, 7, 6, 9, 8, 11, 10, 15, 1, 14, 12];
            let id = spec.font / 10;
            let id = if (1..=15).contains(&id) { LUT[id as usize - 1] } else { id };
            let ispec = Spec { font: id * 10 + spec.font % 10, ..spec };
            self.italic = !self.italic;
            let fs = self.analyse(x, y, ispec, &text[3..], show);
            self.italic = !self.italic;
            return fs;
        }
        // a plain string (without the "@" marks before braces and brackets)
        let plain = unmark(text);
        if show {
            self.items.push(Item::Text { x, y, text: plain.clone(), font: spec.font, size: spec.size, turn: 0.0, color: spec.color });
        }
        self.plain(spec, &plain)
    }
}

/// `TLatex::Analyse` on a plain string: an "@" before a brace or bracket is dropped.
fn unmark(text: &str) -> String {
    if !text.contains('@') {
        return text.to_string();
    }
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &ch) in c.iter().enumerate() {
        if ch == '@' && matches!(c.get(i + 1), Some('{' | '}' | '[' | ']')) {
            continue;
        }
        out.push(ch);
    }
    out
}

/// `TLatex::CheckLatexSyntax`'s rewrite: every brace or bracket that does not belong to an operator (`^{`, `_{`,
/// `#bf{`, `#frac{..}{..}`, `#color[..]{..}`, ...) and every unmatched `}` gets an "@" in front, which the layout
/// then ignores (e.g. `#~{#chi}` lays out as "#~{", a chi and "}").
fn check_syntax(text: &str) -> String {
    const KW1: [&str; 24] = [
        "{}^{", "{}_{", "^{", "_{", "#scale{", "#color{", "#font{", "#sqrt{", "#[]{", "#{}{", "#||{", "#bar{", "#vec{", "#dot{",
        "#hat{", "#ddot{", "#acute{", "#grave{", "#check{", "#tilde{", "#slash{", "#bf{", "#it{", "#mbox{",
    ];
    const KW1B: [&str; 20] = [
        "\\scale{", "\\color{", "\\font{", "\\sqrt{", "\\[]{", "\\{}{", "\\||{", "#(){", "\\(){", "\\bar{", "\\vec{", "\\dot{",
        "\\hat{", "\\ddot{", "\\acute{", "\\grave{", "\\check{", "\\bf{", "\\it{", "\\mbox{",
    ];
    const KW2: [&str; 12] =
        ["#scale[", "#color[", "#font[", "#sqrt[", "#kern[", "#lower[", "\\scale[", "\\color[", "\\font[", "\\sqrt[", "\\kern[", "\\lower["];
    const KW3: [&str; 4] = ["#frac{", "\\frac{", "#splitline{", "\\splitline{"];
    if !text.contains(['{', '}', '[', ']']) {
        return text.to_string();
    }
    let mut t: Vec<u8> = text.as_bytes().to_vec();
    let (mut curly, mut frac, mut square) = (0i32, 0i32, 0i32);
    let mut i = 0usize;
    while i < t.len() {
        let rest = &t[i..];
        if let Some(k) = KW1.iter().chain(KW1B.iter()).find(|k| rest.starts_with(k.as_bytes())) {
            i += k.len();
            curly += 1;
            continue;
        }
        if let Some(k) = KW2.iter().find(|k| rest.starts_with(k.as_bytes())) {
            i += k.len();
            square += 1;
            continue;
        }
        if let Some(k) = KW3.iter().find(|k| rest.starts_with(k.as_bytes())) {
            i += k.len();
            frac += 1;
            curly += 1;
            continue;
        }
        if rest.starts_with(b"}{") && frac > 0 {
            frac -= 1;
            i += 2;
        } else if rest.starts_with(b"]{") && square > 0 {
            i += 2;
            curly += 1;
            square -= 1;
        } else if rest.starts_with(b"@{") || rest.starts_with(b"@}") || rest.starts_with(b"@[") || rest.starts_with(b"@]") {
            i += 2;
        } else if matches!(t[i], b']' | b'[' | b'{') {
            t.insert(i, b'@');
            i += 2;
        } else if t[i] == b'}' {
            if curly > 0 {
                curly -= 1;
                i += 1;
            } else {
                t.insert(i, b'@');
                i += 2;
            }
        } else {
            i += 1;
        }
    }
    String::from_utf8(t).unwrap_or_else(|_| text.to_string())
}

/// A TLatex: text, position (canvas pixels, y down), alignment (ROOT's 11..33), angle, size (fraction of the
/// pad height), ROOT font number and colour.
#[derive(Debug, Clone)]
pub struct Latex<'a> {
    pub text: &'a str,
    pub x: f64,
    pub y: f64,
    pub align: u8,
    pub angle: f64,
    pub size: f64,
    pub font: u16,
    pub color: Color,
}

impl<'a> Latex<'a> {
    pub fn new(text: &'a str, x: f64, y: f64, size: f64, font: u16, align: u8) -> Self {
        Latex { text, x, y, align, angle: 0.0, size, font, color: Color::BLACK }
    }

    pub fn angle(mut self, angle: f64) -> Self {
        self.angle = angle;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// The formula's extent in pixels.
    pub fn size(&self, pad: &Pad) -> FormSize {
        let mut l = Layout { pad, origin_size: self.size, italic: false, items: Vec::new() };
        l.analyse(0.0, 0.0, Spec { size: self.size, font: self.font, color: None }, &check_syntax(self.text), false)
    }

    /// Paint the formula, as `TLatex::PaintLatex` does.
    pub fn draw(&self, canvas: &mut Canvas, pad: &Pad) {
        if self.text.is_empty() || self.size <= 0.0 {
            return;
        }
        let spec = Spec { size: self.size, font: self.font, color: None };
        let mut l = Layout { pad, origin_size: self.size, italic: false, items: Vec::new() };
        let marked = check_syntax(self.text);
        let fs = l.analyse(0.0, 0.0, spec, &marked, false);
        let (x0, y0) = (self.x.round(), self.y.round());
        let (mut x, mut y) = (x0, y0);
        match self.align % 10 {
            0 => y -= fs.under,
            2 => y += fs.height() * 0.5 - fs.under + 1.0,
            3 => y += fs.over,
            _ => {}
        }
        match self.align / 10 {
            2 => x -= fs.width / 2.0,
            3 => x -= fs.width,
            _ => {}
        }
        l.analyse(x, y, spec, &marked, true);
        // TLatex: angle = kPI*fAngle/180, in that order
        let rad = std::f64::consts::PI * self.angle / 180.0;
        let (s, c) = (rad.sin(), rad.cos());
        let place = |px: f64, py: f64| -> (f64, f64) {
            (
                l.trunc((px - x0) * c + (py - y0) * s + x0),
                l.trunc((px - x0) * -s + (py - y0) * c + y0),
            )
        };
        let unit = canvas.line_unit();
        let line = Stroke::solid(self.color, 2.0 * unit);
        for item in &l.items {
            match item {
                Item::Text { x, y, text, font, size, turn, color } => {
                    let face = Face::of_root(*font);
                    let mut chars = text.chars();
                    let shift = match (chars.next(), chars.next()) {
                        (Some(ch), None) => fonts::symbol_shift(ch, face) * pad.px(*size),
                        _ => 0.0,
                    };
                    // ROOT anchors the glyph at a whole pixel; the shift (centring a Termes glyph in the Symbol
                    // glyph's width) is added after that, along the text's direction
                    let (tx, ty) = place(*x, *y);
                    let shift = if *turn == 180.0 { -shift } else { shift };
                    let (tx, ty) = (tx + shift * c, ty - shift * s);
                    let px = pad.px(*size) * pad.draw_scale();
                    canvas.text(tx, ty, text, face, px, color.unwrap_or(self.color), self.angle + turn);
                }
                Item::Mark { x, y, dx, dy, text, font, size } => {
                    let (tx, ty) = place(*x, *y);
                    let px = pad.px(*size) * pad.draw_scale();
                    canvas.text(tx + dx * c + dy * s, ty - dx * s + dy * c, text, Face::of_root(*font), px, self.color, self.angle);
                }
                Item::Line { x1, y1, x2, y2, w, color } => {
                    let (a, b) = place(*x1, *y1);
                    let (cx, d) = place(*x2, *y2);
                    canvas.line(a, b, cx, d, &Stroke { width: w * unit, color: color.unwrap_or(self.color), ..line.clone() });
                }
            }
        }
    }
}

/// A ROOT line width of 1 in canvas pixels of a 1196-pixel-wide figure on a 20 cm page (566.929/1196 points per
/// pixel): ROOT's PDF draws width w as 0.75*w points. Other canvases: [`Canvas::line_unit`].
pub const LINE_UNIT: f64 = 0.75 / (566.929_133_858_267_7 / 1196.0);

#[cfg(test)]
mod tests {
    use super::*;

    fn pad() -> Pad {
        Pad { height: 336.0, ttf_height: 336.0 }
    }

    #[test]
    fn scripts_follow_root() {
        // "p_{T}^{ISR}" after a header: the subscript drops by the base's depth plus 0.6 of its height
        let p = pad();
        let mut l = Layout { pad: &p, origin_size: 0.06, italic: false, items: Vec::new() };
        l.analyse(0.0, 20.0, Spec { size: 0.06, font: 42, color: None }, "Run-2, 0J, p_{T}^{ISR} > 350", true);
        let texts: Vec<(f64, &str)> = l
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { y, text, .. } => Some((*y, text.as_str())),
                _ => None,
            })
            .collect();
        let y = |s: &str| texts.iter().find(|t| t.1 == s).unwrap().0;
        assert_eq!(p.px(0.06), 19.0);
        assert!((y("T") - 31.0).abs() <= 2.0, "{texts:?}"); // ROOT lays out with hinted FreeSans: within 2 px
        assert!((y("ISR") - 10.6).abs() <= 2.0, "{texts:?}");
        assert_eq!(y(" > 350"), 20.0);
    }

    #[test]
    fn marks_stray_braces_like_checklatexsyntax() {
        // braces outside an operator get an "@" (and an unmatched "}" too); operators' braces do not
        assert_eq!(check_syntax("m_{#~{#chi}^{0}_{1}} [GeV]"), "m_{#~@{#chi}^{0}_{1}@} @[GeV@]");
        assert_eq!(check_syntax("#frac{a}{b} #color[4]{x}"), "#frac{a}{b} #color[4]{x}");
        assert_eq!(check_syntax("p_{T}^{ISR}"), "p_{T}^{ISR}");
        assert_eq!(unmark("@} @[GeV@]"), "} [GeV]");
        // the layout ROOT gives: "#~{" then a chi in the subscript, "}" back on the baseline
        let p = pad();
        let mut l = Layout { pad: &p, origin_size: 0.05, italic: false, items: Vec::new() };
        l.analyse(0.0, 0.0, Spec { size: 0.05, font: 42, color: None }, &check_syntax("m_{#~{#chi}^{0}_{1}} [GeV]"), true);
        let texts: Vec<String> = l
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        for t in ["#~{", "χ", "}", " [GeV]", "m", "0", "1"] {
            assert!(texts.contains(&t.to_string()), "{t} in {texts:?}");
        }
    }

    #[test]
    fn splits_like_root() {
        let p = pad();
        let mut l = Layout { pad: &p, origin_size: 0.05, italic: false, items: Vec::new() };
        l.analyse(0.0, 0.0, Spec { size: 0.05, font: 132, color: None }, "LF fake #mu^{#pm}", true);
        let names: Vec<String> = l
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert!(names.contains(&"LF fake ".to_string()) && names.contains(&"μ".to_string()));
    }
}
