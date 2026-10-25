//! Text layout for the `#` markup of analysis labels (sub- and superscripts, Greek letters and symbols, fractions,
//! roots, accents, bold and italic, colour and scale): measuring a label and drawing it on a canvas.
//!
//! A label is read into a small tree ([`Node`]), the tree is laid out into a [`Block`] (a box with its width and its
//! extent above and below the baseline, holding positioned text runs and lines), and the block is drawn at the
//! label's anchor. Plain runs are measured with [`fonts::extent`], so sizes and positions are whole-pixel boxes.

use super::canvas::{Canvas, Color, Stroke};
use super::colors;
use super::fonts::{self, Face};

/// The pad a text is drawn in, in canvas pixels.
#[derive(Debug, Clone, Copy)]
pub struct Pad {
    /// The smaller of the pad's width and height, in pixels (not rounded): text sizes are fractions of it.
    pub height: f64,
    /// The pad height in whole pixels, which the pixel size of text is taken from.
    pub ttf_height: f64,
}

/// Glyph size in pixels per unit of text size times pad height.
const PX_PER_SIZE: f64 = 0.934;

impl Pad {
    /// The whole-pixel size of text of size `size` (a fraction of the pad height).
    pub fn px(&self, size: f64) -> f64 {
        (PX_PER_SIZE * size * self.ttf_height).round()
    }

    /// How large a pixel of text is drawn, in canvas pixels.
    pub fn draw_scale(&self) -> f64 {
        if self.ttf_height > 0.0 {
            self.height / self.ttf_height
        } else {
            1.0
        }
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
    pub fn height(&self) -> f64 {
        self.over + self.under
    }
}

/// A label: text, position (canvas pixels, y down), alignment (11..33: tens horizontal, units vertical), angle
/// (degrees, counter-clockwise), size (fraction of the pad height), font number and colour.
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

    /// The laid-out formula, its baseline starting at (0, 0).
    fn block(&self, pad: &Pad) -> Block {
        let nodes = Reader::new(self.text).list(false);
        let style = Style { size: self.size, depth: 0, font: Font::of(self.font), color: self.color };
        Typesetter { pad }.list(&nodes, &style)
    }

    /// The formula's extent in pixels.
    pub fn size(&self, pad: &Pad) -> FormSize {
        if self.text.is_empty() || self.size <= 0.0 {
            return FormSize::default();
        }
        let b = self.block(pad);
        FormSize { width: b.width, over: b.over, under: b.under }
    }

    /// Paint the formula: laid out around the anchor by the alignment, turned by the angle about it.
    pub fn draw(&self, canvas: &mut Canvas, pad: &Pad) {
        if self.text.is_empty() || self.size <= 0.0 {
            return;
        }
        let b = self.block(pad);
        let dx = match self.align / 10 {
            2 => -(0.5 * b.width).floor(),
            3 => -b.width,
            _ => 0.0,
        };
        let dy = match self.align % 10 {
            0 => -b.under,
            // centred on the box, a pixel low
            2 => 0.5 * (b.over - b.under) + 1.0,
            3 => b.over,
            _ => 0.0,
        };
        let (ax, ay) = (self.x.round(), self.y.round());
        let (sin, cos) = self.angle.to_radians().sin_cos();
        // layout frame (x right, y down) to canvas, turned counter-clockwise about the anchor
        let at = |x: f64, y: f64| {
            let (u, v) = (x + dx, y + dy);
            (ax + u * cos + v * sin, ay - u * sin + v * cos)
        };
        let scale = pad.draw_scale();
        let unit = canvas.line_unit();
        for p in &b.pieces {
            match p {
                Piece::Text { x, y, text, face, px, color, turned } => {
                    let (cx, cy) = at(*x, *y);
                    let angle = if *turned { self.angle + 180.0 } else { self.angle };
                    canvas.text(cx.round(), cy.round(), text, *face, px * scale, *color, angle);
                }
                Piece::Line { x1, y1, x2, y2, width, color } => {
                    let (mut p, mut q) = (at(*x1, *y1), at(*x2, *y2));
                    // straight lines sit on whole pixels, slanted strokes keep their shape
                    if (p.0 - q.0).abs() < 1e-9 || (p.1 - q.1).abs() < 1e-9 {
                        p = (p.0.round(), p.1.round());
                        q = (q.0.round(), q.1.round());
                    }
                    canvas.line(p.0, p.1, q.0, q.1, &Stroke::solid(*color, width * unit));
                }
            }
        }
    }
}

/// A line width of 1 in canvas pixels of a 1196-pixel-wide figure on a 20 cm page (566.929/1196 points per pixel):
/// width w is drawn 0.75*w points wide. Other canvases: [`Canvas::line_unit`].
pub const LINE_UNIT: f64 = 0.75 / (566.929_133_858_267_7 / 1196.0);

// ---------------------------------------------------------------------------------------------------------------
// Reading the markup

/// Accents drawn over their argument.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Accent {
    Bar,
    Hat,
    Tilde,
    Vec,
    Dot,
    Ddot,
    Acute,
    Grave,
    Check,
    Slash,
}

/// What a group argument changes.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    Bold,
    Italic,
    Plain,
    Color(i32),
    Scale(f64),
    Font(u16),
    Kern(f64),
    Lower(f64),
}

/// One element of a formula.
#[derive(Debug, Clone, PartialEq)]
enum Node {
    /// A run of plain text.
    Text(String),
    /// A Greek letter or symbol, drawn in the symbol face.
    Symbol(char),
    /// A symbol turned upside down (`#mp`).
    Turned(char),
    /// A sign whose slot is half the text size wide (`#minus`, `#plus`).
    Sign(char),
    /// The perpendicular sign, drawn with lines.
    Perp,
    /// An empty group `{}`: nothing, but a script after it has no base.
    Empty,
    /// A base (the previous element, if any) with a superscript and/or subscript; `sup_last` says which of the two
    /// was written last (a further script goes into that one).
    Scripts {
        base: Option<Box<Node>>,
        sup: Option<Vec<Node>>,
        sub: Option<Vec<Node>>,
        sup_last: bool,
    },
    Frac(Vec<Node>, Vec<Node>),
    Sqrt(Vec<Node>),
    Accent(Accent, Vec<Node>),
    Group(Change, Vec<Node>),
}

const GREEK: [(&str, char); 54] = [
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("epsilon", 'ε'),
    ("zeta", 'ζ'),
    ("eta", 'η'),
    ("theta", 'θ'),
    ("iota", 'ι'),
    ("kappa", 'κ'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("nu", 'ν'),
    ("xi", 'ξ'),
    ("omicron", 'ο'),
    ("pi", 'π'),
    ("rho", 'ρ'),
    ("sigma", 'σ'),
    ("tau", 'τ'),
    ("upsilon", 'υ'),
    ("phi", 'φ'),
    ("chi", 'χ'),
    ("psi", 'ψ'),
    ("omega", 'ω'),
    ("Alpha", 'Α'),
    ("Beta", 'Β'),
    ("Gamma", 'Γ'),
    ("Delta", 'Δ'),
    ("Epsilon", 'Ε'),
    ("Zeta", 'Ζ'),
    ("Eta", 'Η'),
    ("Theta", 'Θ'),
    ("Iota", 'Ι'),
    ("Kappa", 'Κ'),
    ("Lambda", 'Λ'),
    ("Mu", 'Μ'),
    ("Nu", 'Ν'),
    ("Xi", 'Ξ'),
    ("Omicron", 'Ο'),
    ("Pi", 'Π'),
    ("Rho", 'Ρ'),
    ("Sigma", 'Σ'),
    ("Tau", 'Τ'),
    ("Upsilon", 'Υ'),
    ("Phi", 'Φ'),
    ("Chi", 'Χ'),
    ("Psi", 'Ψ'),
    ("Omega", 'Ω'),
    ("varepsilon", 'ε'),
    ("vartheta", 'ϑ'),
    ("varphi", 'ϕ'),
    ("varsigma", 'ς'),
    ("varomega", 'ϖ'),
    ("varUpsilon", 'ϒ'),
];

const SYMBOLS: [(&str, char); 43] = [
    ("pm", '±'),
    ("times", '×'),
    ("leq", '≤'),
    ("geq", '≥'),
    ("rightarrow", '→'),
    ("leftarrow", '←'),
    ("leftrightarrow", '↔'),
    ("uparrow", '↑'),
    ("downarrow", '↓'),
    ("infty", '∞'),
    ("approx", '≈'),
    ("neq", '≠'),
    ("equiv", '≡'),
    ("propto", '∝'),
    ("partial", '∂'),
    ("circ", '°'),
    ("bullet", '•'),
    ("divide", '÷'),
    ("3dots", '…'),
    ("sum", '∑'),
    ("prod", '∏'),
    ("int", '∫'),
    ("nabla", '∇'),
    ("in", '∈'),
    ("notin", '∉'),
    ("cap", '∩'),
    ("cup", '∪'),
    ("subset", '⊂'),
    ("supset", '⊃'),
    ("otimes", '⊗'),
    ("oplus", '⊕'),
    ("wedge", '∧'),
    ("vee", '∨'),
    ("forall", '∀'),
    ("exists", '∃'),
    ("aleph", 'ℵ'),
    ("surd", '√'),
    ("upoint", '·'),
    ("club", '♣'),
    ("diamond", '♦'),
    ("heart", '♥'),
    ("spade", '♠'),
    ("doublequote", '"'),
];

/// Commands that take `{}` arguments, and those that take a `[]` value before one.
const ARGUMENTS: [&str; 15] = [
    "bar", "hat", "tilde", "vec", "dot", "ddot", "acute", "grave", "check", "slash", "sqrt", "bf", "it", "mbox", "frac",
];
const VALUED: [&str; 5] = ["color", "scale", "font", "kern", "lower"];
/// Signs drawn in their own way: turned, with a fixed slot, or with lines.
const DRAWN: [&str; 4] = ["mp", "minus", "plus", "perp"];

/// The longest command name that `word` starts with.
fn command_in(word: &str) -> Option<&'static str> {
    GREEK
        .iter()
        .chain(SYMBOLS.iter())
        .map(|(n, _)| *n)
        .chain(ARGUMENTS)
        .chain(VALUED)
        .chain(DRAWN)
        .filter(|n| word.starts_with(n))
        .max_by_key(|n| n.len())
}

/// Reads markup into nodes. Braces and brackets that open no argument, and closing braces that close nothing, are
/// ordinary characters.
struct Reader {
    s: Vec<char>,
    i: usize,
}

impl Reader {
    fn new(text: &str) -> Reader {
        Reader { s: text.chars().collect(), i: 0 }
    }

    fn peek(&self, k: usize) -> Option<char> {
        self.s.get(self.i + k).copied()
    }

    /// Nodes up to the end, or (inside an argument) up to the `}` that closes it.
    fn list(&mut self, in_argument: bool) -> Vec<Node> {
        let mut out = Vec::new();
        let mut text = String::new();
        let flush = |text: &mut String, out: &mut Vec<Node>| {
            if !text.is_empty() {
                out.push(Node::Text(std::mem::take(text)));
            }
        };
        while let Some(c) = self.peek(0) {
            match c {
                '}' if in_argument => {
                    self.i += 1;
                    break;
                }
                '{' if self.peek(1) == Some('}') => {
                    flush(&mut text, &mut out);
                    self.i += 2;
                    out.push(Node::Empty);
                }
                '^' | '_' if self.peek(1) == Some('{') => {
                    flush(&mut text, &mut out);
                    self.i += 2;
                    let arg = self.list(true);
                    attach(&mut out, c == '^', arg);
                }
                '#' => {
                    let start = self.i;
                    match self.command() {
                        Some(node) => {
                            flush(&mut text, &mut out);
                            out.push(node);
                        }
                        None => {
                            self.i = start + 1;
                            text.push('#');
                        }
                    }
                }
                _ => {
                    self.i += 1;
                    text.push(c);
                }
            }
        }
        flush(&mut text, &mut out);
        out
    }

    /// A `{...}` argument at the reading position.
    fn argument(&mut self) -> Option<Vec<Node>> {
        if self.peek(0) != Some('{') {
            return None;
        }
        self.i += 1;
        Some(self.list(true))
    }

    /// A `[...]` value at the reading position.
    fn value(&mut self) -> Option<String> {
        if self.peek(0) != Some('[') {
            return None;
        }
        let close = self.s[self.i..].iter().position(|&c| c == ']')? + self.i;
        let v = self.s[self.i + 1..close].iter().collect();
        self.i = close + 1;
        Some(v)
    }

    /// The command at a `#`, with its arguments; `None` (and the position anywhere) when it is not one.
    fn command(&mut self) -> Option<Node> {
        self.i += 1;
        if self.peek(0) == Some('/') {
            self.i += 1;
            return Some(Node::Symbol('⁄'));
        }
        let word: String = self.s[self.i..].iter().take_while(|c| c.is_ascii_alphanumeric()).collect();
        let name = command_in(&word)?;
        self.i += name.len();
        let lookup = |t: &[(&str, char)]| t.iter().find(|(n, _)| *n == name).map(|(_, c)| *c);
        if let Some(c) = lookup(&GREEK) {
            return Some(Node::Symbol(c));
        }
        Some(match name {
            "mp" => Node::Turned('±'),
            "minus" => Node::Sign('−'),
            "plus" => Node::Sign('+'),
            "perp" => Node::Perp,
            "frac" => {
                let a = self.argument()?;
                Node::Frac(a, self.argument()?)
            }
            "sqrt" => Node::Sqrt(self.argument()?),
            "bf" => Node::Group(Change::Bold, self.argument()?),
            "it" => Node::Group(Change::Italic, self.argument()?),
            "mbox" => Node::Group(Change::Plain, self.argument()?),
            "color" | "scale" | "font" | "kern" | "lower" => {
                let v = self.value()?;
                let v = v.trim();
                let change = match name {
                    "color" => Change::Color(v.parse().ok()?),
                    "scale" => Change::Scale(v.parse().ok()?),
                    "font" => Change::Font(v.parse().ok()?),
                    "kern" => Change::Kern(v.parse().ok()?),
                    _ => Change::Lower(v.parse().ok()?),
                };
                Node::Group(change, self.argument()?)
            }
            _ => match lookup(&SYMBOLS) {
                Some(c) => Node::Symbol(c),
                None => {
                    let a = match name {
                        "bar" => Accent::Bar,
                        "hat" => Accent::Hat,
                        "tilde" => Accent::Tilde,
                        "vec" => Accent::Vec,
                        "dot" => Accent::Dot,
                        "ddot" => Accent::Ddot,
                        "acute" => Accent::Acute,
                        "grave" => Accent::Grave,
                        "check" => Accent::Check,
                        _ => Accent::Slash,
                    };
                    Node::Accent(a, self.argument()?)
                }
            },
        })
    }
}

/// Attach a script to the last node of `list`: it becomes the base of a new script pair, or fills the free slot of
/// a pair; when the pair has both, the script goes to the one written last.
fn attach(list: &mut Vec<Node>, sup: bool, arg: Vec<Node>) {
    if let Some(Node::Scripts { sup: up, sub: down, sup_last, .. }) = list.last_mut() {
        let slot = if sup { &mut *up } else { &mut *down };
        if slot.is_none() {
            *slot = Some(arg);
            *sup_last = sup;
        } else if let Some(last) = if *sup_last { up.as_mut() } else { down.as_mut() } {
            attach(last, sup, arg);
        }
        return;
    }
    let base = list.pop().map(Box::new);
    let (up, down) = if sup { (Some(arg), None) } else { (None, Some(arg)) };
    list.push(Node::Scripts { base, sup: up, sub: down, sup_last: sup });
}

// ---------------------------------------------------------------------------------------------------------------
// Laying out

/// The face family and its bold and italic switches.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Font {
    Sans { bold: bool, italic: bool },
    Serif,
    Symbol,
}

impl Font {
    fn of(number: u16) -> Font {
        match Face::of_root(number) {
            Face::Sans => Font::Sans { bold: false, italic: false },
            Face::SansBold => Font::Sans { bold: true, italic: false },
            Face::SansItalic => Font::Sans { bold: false, italic: true },
            Face::SansBoldItalic => Font::Sans { bold: true, italic: true },
            Face::Serif => Font::Serif,
            Face::Symbol => Font::Symbol,
        }
    }

    fn face(self) -> Face {
        match self {
            Font::Sans { bold: false, italic: false } => Face::Sans,
            Font::Sans { bold: true, italic: false } => Face::SansBold,
            Font::Sans { bold: false, italic: true } => Face::SansItalic,
            Font::Sans { bold: true, italic: true } => Face::SansBoldItalic,
            Font::Serif => Face::Serif,
            Font::Symbol => Face::Symbol,
        }
    }
}

/// How the current part of a formula is set.
#[derive(Debug, Clone, Copy)]
struct Style {
    /// Text size, a fraction of the pad height.
    size: f64,
    /// Script nesting depth.
    depth: u8,
    font: Font,
    color: Color,
}

impl Style {
    /// The style of a script: two thirds of the size, down to three levels deep.
    fn script(&self) -> Style {
        let size = if self.depth < 3 { self.size * 2.0 / 3.0 } else { self.size };
        Style { size, depth: self.depth + 1, ..*self }
    }
}

/// Something drawn, positioned relative to the formula's origin (x right, y down, baseline at y = 0).
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    /// A run of text with its baseline starting at (x, y); `turned` draws it upside down.
    Text { x: f64, y: f64, text: String, face: Face, px: f64, color: Color, turned: bool },
    /// A line of width `width` (in line units).
    Line { x1: f64, y1: f64, x2: f64, y2: f64, width: f64, color: Color },
}

impl Piece {
    fn shift(&mut self, dx: f64, dy: f64) {
        match self {
            Piece::Text { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Piece::Line { x1, y1, x2, y2, .. } => {
                *x1 += dx;
                *x2 += dx;
                *y1 += dy;
                *y2 += dy;
            }
        }
    }
}

/// A laid-out part of a formula: its width, extent above and below the baseline, and what it draws.
#[derive(Debug, Clone, Default)]
struct Block {
    width: f64,
    over: f64,
    under: f64,
    pieces: Vec<Piece>,
}

impl Block {
    /// Put `other` with its origin at (dx, dy).
    fn put(&mut self, other: Block, dx: f64, dy: f64) {
        self.width = self.width.max(dx + other.width);
        self.over = self.over.max(other.over - dy);
        self.under = self.under.max(other.under + dy);
        self.pieces.extend(other.pieces.into_iter().map(|mut p| {
            p.shift(dx, dy);
            p
        }));
    }

    /// Put `other` after this one on the baseline.
    fn append(&mut self, other: Block) {
        let w = self.width;
        self.put(other, w, 0.0);
    }

    fn line(&mut self, (x1, y1): (f64, f64), (x2, y2): (f64, f64), width: f64, color: Color) {
        self.pieces.push(Piece::Line { x1, y1, x2, y2, width, color });
    }
}

/// Width, height above and depth below the baseline of a plain run (`fonts::extent` reports the distance of the
/// ink's bottom from the baseline either way; a leading blank, whose box is empty, pins it to the baseline).
fn ink(text: &str, face: Face, px: f64) -> (f64, f64, f64) {
    let e = fonts::extent(text, face, px);
    let pinned = fonts::extent(&format!(" {text}"), face, px);
    (e.width, e.ascent.max(0.0), pinned.descent)
}

/// What an ASCII character stands for in the Symbol font's encoding (Adobe's standard Symbol encoding: letters are
/// Greek, a few signs are mathematical ones); other characters are themselves.
fn symbol_encoded(c: char) -> char {
    const ASCII: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz\"$'*-@\\^~";
    const SYMBOL: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖαβχδεφγηιϕκλμνοπθρστυϖωξψζ∀∃∋∗−≅∴⊥∼";
    ASCII.chars().position(|a| a == c).and_then(|i| SYMBOL.chars().nth(i)).unwrap_or(c)
}

/// Lays nodes out in a pad.
struct Typesetter<'p> {
    pad: &'p Pad,
}

impl Typesetter<'_> {
    /// The text size in pad pixels (not rounded): the unit of spacings.
    fn em(&self, st: &Style) -> f64 {
        st.size * self.pad.height
    }

    fn list(&self, nodes: &[Node], st: &Style) -> Block {
        let mut b = Block::default();
        for n in nodes {
            b.append(self.node(n, st));
        }
        b
    }

    fn text(&self, text: &str, face: Face, st: &Style, x: f64, turned: bool) -> Block {
        let px = self.pad.px(st.size);
        let (width, over, under) = ink(text, face, px);
        let piece = Piece::Text { x, y: 0.0, text: text.to_string(), face, px, color: st.color, turned };
        Block { width, over, under, pieces: vec![piece] }
    }

    /// A symbol-face glyph, centred in the slot of the classic Symbol glyph.
    fn symbol(&self, c: char, st: &Style) -> Block {
        if c == '⊥' {
            // TeX Gyre Termes has no perpendicular sign: a foot on the baseline and a stem up its middle, in the box of
            // Symbol's glyph (its ink 0.015-0.652 em wide and 0.674 em tall, strokes about 0.05 em thick)
            let px = self.pad.px(st.size);
            let mut b = self.text("⊥", Face::Symbol, st, 0.0, false);
            b.pieces.clear();
            let (thick, top) = (0.05 * px, 0.674 * px);
            let width = thick / LINE_UNIT;
            b.line((0.015 * px, -0.5 * thick), (0.652 * px, -0.5 * thick), width, st.color);
            b.line((0.3335 * px, -thick), (0.3335 * px, -top), width, st.color);
            return b;
        }
        let shift = fonts::symbol_shift(c, Face::Symbol) * self.pad.px(st.size);
        self.text(&c.to_string(), Face::Symbol, st, shift, false)
    }

    fn node(&self, node: &Node, st: &Style) -> Block {
        let em = self.em(st);
        match node {
            // text in the Symbol font (`#font[122]{^}`): its characters are the font's Greek letters and signs
            Node::Text(t) if st.font == Font::Symbol => {
                let mut b = Block::default();
                for c in t.chars() {
                    b.append(self.symbol(symbol_encoded(c), st));
                }
                b
            }
            Node::Text(t) => self.text(t, st.font.face(), st, 0.0, false),
            Node::Symbol(c) => self.symbol(*c, st),
            Node::Turned(c) => {
                // turned about the middle of its slot: drawn from the opposite corner
                let mut b = self.symbol(*c, st);
                let (w, top) = (b.width, b.over);
                for p in &mut b.pieces {
                    if let Piece::Text { x, y, turned, .. } = p {
                        *x = w - *x;
                        *y = -top;
                        *turned = true;
                    }
                }
                b
            }
            Node::Sign(c) => {
                let mut b = self.symbol(*c, st);
                b.width = 0.5 * em;
                b
            }
            Node::Empty => Block::default(),
            Node::Perp => {
                // an upside-down T hanging across the baseline, its foot 0.4 em below it, then a third of an em of
                // room. It counts no height (its top stays inside whatever it follows), so as a subscript it sits
                // on the base's baseline, like a letter-height subscript would hang.
                let (foot, head) = (0.4 * em, -0.5 * em);
                let mut b = Block { width: 0.7 * em + em / 3.0, over: 0.0, under: foot, pieces: vec![] };
                b.line((0.0, foot), (0.7 * em, foot), 2.0, st.color);
                b.line((0.35 * em, foot), (0.35 * em, head), 2.0, st.color);
                b
            }
            Node::Scripts { base, sup, sub, .. } => self.scripts(base.as_deref(), sup.as_deref(), sub.as_deref(), st),
            Node::Frac(num, den) => {
                let (n, d) = (self.list(num, st), self.list(den, st));
                let w = n.width.max(d.width);
                let mut b = Block { width: w, ..Block::default() };
                b.line((0.0, -0.25 * em), (w, -0.25 * em), 2.0, st.color);
                let (nx, ny) = (0.5 * (w - n.width), -(0.375 * em + n.under));
                let (dx, dy) = (0.5 * (w - d.width), d.over - 0.125 * em);
                b.put(n, nx, ny);
                b.put(d, dx, dy);
                b
            }
            Node::Sqrt(arg) => {
                let a = self.list(arg, st);
                let (top, bottom, end) = (-(a.over + 0.25 * em), a.under, 0.5 * em + a.width);
                let width = if self.pad.px(st.size) >= 24.0 { 2.0 } else { 1.0 };
                let mut b = Block::default();
                let mid = -0.5 * a.over;
                let pts = [(0.0, mid), (0.1 * em, mid - 0.08 * em), (0.24 * em, bottom), (0.4 * em, top), (end, top)];
                for w in pts.windows(2) {
                    b.line(w[0], w[1], width, st.color);
                }
                b.put(a, 0.5 * em, 0.0);
                b.over = b.over.max(-top);
                b
            }
            Node::Accent(kind, arg) => self.accent(*kind, arg, st),
            Node::Group(change, arg) => self.group(change, arg, st),
        }
    }

    /// A base with scripts: the superscript's bottom at 0.6 of the base's height, the subscript's baseline below the
    /// base's depth by 0.6 of its own height; both start after the base.
    fn scripts(&self, base: Option<&Node>, sup: Option<&[Node]>, sub: Option<&[Node]>, st: &Style) -> Block {
        let base = base.filter(|n| **n != Node::Empty);
        let mut b = base.map(|n| self.node(n, st)).unwrap_or_default();
        let (x, over, under) = (b.width, b.over, b.under);
        let small = st.script();
        let mut width = 0.0f64;
        if let Some(s) = sup {
            let s = self.list(s, &small);
            let height = if base.is_some() { over } else { 1.5 * s.over };
            let y = -(0.6 * height + s.under);
            width = width.max(s.width);
            b.put(s, x, y);
        }
        if let Some(s) = sub {
            let s = self.list(s, &small);
            let y = under + 0.6 * s.over;
            width = width.max(s.width);
            b.put(s, x, y);
        }
        b.width = x + width;
        b
    }

    fn accent(&self, kind: Accent, arg: &[Node], st: &Style) -> Block {
        let em = self.em(st);
        let mut b = self.list(arg, st);
        let (w, top) = (b.width, -b.over);
        let c = st.color;
        let mid = 0.5 * w;
        match kind {
            Accent::Bar => {
                let y = top - em / 14.0;
                b.line((0.0, y), (w, y), 2.0, c);
            }
            Accent::Hat | Accent::Check => {
                let (ends, tip) = (top - 0.1 * em, top - 0.25 * em);
                let (ends, tip) = if kind == Accent::Hat { (ends, tip) } else { (tip, ends) };
                b.line((w / 6.0, ends), (mid, tip), 1.0, c);
                b.line((mid, tip), (5.0 * w / 6.0, ends), 1.0, c);
            }
            Accent::Tilde => {
                let face = if st.font == Font::Symbol { Face::Serif } else { st.font.face() };
                let px = self.pad.px(st.size);
                let (tw, _, below) = ink("~", face, px);
                // the glyph floats above its baseline: put its ink bottom just above the argument
                let bottom = if below > 0.0 { -below } else { fonts::extent("~", face, px).descent };
                let y = top - 0.05 * em + bottom;
                let x = mid - 0.5 * tw;
                b.pieces.push(Piece::Text { x, y, text: "~".into(), face, px, color: c, turned: false });
            }
            Accent::Vec => {
                let y = top - 0.12 * em;
                b.line((0.0, y), (w, y), 1.0, c);
                b.line((w - 0.15 * em, y - 0.08 * em), (w, y), 1.0, c);
                b.line((w - 0.15 * em, y + 0.08 * em), (w, y), 1.0, c);
            }
            Accent::Dot | Accent::Ddot => {
                let y = top - 0.15 * em;
                let xs: &[f64] = if kind == Accent::Dot { &[mid] } else { &[mid - 0.15 * em, mid + 0.15 * em] };
                for &x in xs {
                    b.line((x - 0.04 * em, y), (x + 0.04 * em, y), 2.0, c);
                }
            }
            Accent::Acute | Accent::Grave => {
                let (lo, hi) = (top - 0.08 * em, top - 0.28 * em);
                let s = if kind == Accent::Acute { 1.0 } else { -1.0 };
                b.line((mid - s * 0.08 * em, lo), (mid + s * 0.08 * em, hi), 1.0, c);
            }
            Accent::Slash => {
                b.line((0.0, b.under), (w, top), 1.0, c);
                return b;
            }
        }
        b.over += if kind == Accent::Vec { 0.25 * em } else { em / 3.0 };
        b
    }

    fn group(&self, change: &Change, arg: &[Node], st: &Style) -> Block {
        let mut inner = *st;
        match *change {
            Change::Bold | Change::Italic => {
                if let Font::Sans { bold, italic } = &mut inner.font {
                    if *change == Change::Bold {
                        *bold = !*bold;
                    } else {
                        *italic = !*italic;
                    }
                }
            }
            Change::Color(n) => inner.color = colors::root(n).unwrap_or(Color::BLACK),
            Change::Scale(f) => inner.size *= f,
            Change::Font(n) => inner.font = Font::of(n),
            Change::Plain | Change::Kern(_) | Change::Lower(_) => {}
        }
        let a = self.list(arg, &inner);
        let (dx, dy) = match *change {
            Change::Kern(d) => (d * a.width, 0.0),
            Change::Lower(d) => (0.0, d * (a.over + a.under)),
            _ => (0.0, 0.0),
        };
        let mut b = Block::default();
        b.put(a, dx, dy);
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAD: Pad = Pad { height: 336.0, ttf_height: 336.0 };

    fn measure(text: &str) -> FormSize {
        Latex::new(text, 0.0, 0.0, 0.05, 42, 11).size(&PAD)
    }

    /// The text pieces of a formula: (text, x, y, px).
    fn texts(text: &str) -> Vec<(String, f64, f64, f64)> {
        let b = Latex::new(text, 0.0, 0.0, 0.05, 42, 11).block(&PAD);
        b.pieces
            .into_iter()
            .filter_map(|p| match p {
                Piece::Text { text, x, y, px, .. } => Some((text, x, y, px)),
                _ => None,
            })
            .collect()
    }

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn sizes() {
        for (s, px) in [(0.05, 16.0), (0.0333, 10.0), (0.06, 19.0), (0.035, 11.0)] {
            assert_eq!(PAD.px(s), px);
        }
        assert_eq!(PAD.draw_scale(), 1.0);
        let lower = Pad { height: 302.4, ttf_height: 302.0 };
        assert!(near(lower.draw_scale(), 302.4 / 302.0, 1e-12));
        // nested scripts: 16, 10, 7, 5, 5
        let px: Vec<f64> = texts("x^{a^{b^{c^{d}}}}").iter().map(|t| t.3).collect();
        assert_eq!(px, [16.0, 10.0, 7.0, 5.0, 5.0]);
    }

    #[test]
    fn extents_close_to_the_reference() {
        // (formula, width, over, under) of the figures before the rewrite, at 16 px; within a pixel
        let table = [
            ("x", 8.0, 9.0, 0.0),
            ("N_{events}", 41.0, 12.0, 5.2),
            ("p_{T}^{ISR}", 26.0, 14.4, 8.8),
            ("Run-2, 2L, Bronze, 0J, p_{T}^{ISR} > 350", 236.0, 16.2, 8.8),
            ("#frac{data}{bkg model}", 73.0, 19.3, 13.9),
            ("#sqrt{N_{TOT BKG}}", 63.4, 16.2, 5.8),
            ("#tilde{#chi}^{0}_{2}", 15.0, 17.8, 8.8),
            ("e^{#pm}#mu^{#mp}", 30.6, 12.4, 4.0),
            ("#hat{r} = 5^{#plus16}_{#minus5}", 48.6, 16.2, 6.8),
            ("#bf{CMS} Preliminary", 121.0, 12.0, 4.0),
            ("10^{#minus1}", 27.6, 15.2, 1.0),
        ];
        for (t, w, o, u) in table {
            let s = measure(t);
            assert!(near(s.width, w, 1.0) && near(s.over, o, 1.0) && near(s.under, u, 1.0), "{t}: {s:?}");
        }
    }

    #[test]
    fn scripts_take_the_whole_run_as_base() {
        let t = texts("p_{T}^{ISR}");
        let find = |t: &[(String, f64, f64, f64)], s: &str| t.iter().find(|p| p.0 == s).cloned().unwrap();
        assert_eq!(t[0], ("p".into(), 0.0, 0.0, 16.0));
        let (sub, sup) = (find(&t, "T"), find(&t, "ISR"));
        assert!(near(sub.1, 9.0, 1.0) && near(sub.2, 8.8, 0.5) && sub.3 == 10.0, "{t:?}");
        assert!(near(sup.1, 9.0, 1.0) && near(sup.2, -6.4, 0.5), "{t:?}");
        let t = texts("Run-2, 0J, p_{T}^{ISR} > 350");
        assert_eq!(t[0].0, "Run-2, 0J, p");
        // raised by 0.6 of the capital height of the whole run
        assert!(near(find(&t, "ISR").2, -8.2, 0.5), "{t:?}");
        assert!(near(find(&t, " > 350").1, 104.0, 1.0), "{t:?}");
        // a script with no base is raised as if the base were 1.5 times its height
        let t = texts("{}^{0}");
        assert_eq!(t.len(), 1);
        let zero = fonts::extent("0", Face::Sans, 10.0);
        assert!(near(t[0].2, -(0.9 * zero.ascent + 1.0), 1e-9) && t[0].1 == 0.0, "{t:?} {zero:?}");
    }

    #[test]
    fn reads_the_markup() {
        let nodes = Reader::new("#bf{CMS} Preliminary").list(false);
        assert_eq!(nodes.len(), 2);
        assert!(matches!(&nodes[0], Node::Group(Change::Bold, a) if a == &[Node::Text("CMS".into())]));
        // the longer name wins; unknown names are printed; digits may follow a name
        assert_eq!(Reader::new("#leftrightarrow").list(false), [Node::Symbol('↔')]);
        assert_eq!(Reader::new("#minus1").list(false), [Node::Sign('−'), Node::Text("1".into())]);
        assert_eq!(Reader::new("#foo x").list(false), [Node::Text("#foo x".into())]);
        assert_eq!(Reader::new("scale_FAKES_Run2").list(false), [Node::Text("scale_FAKES_Run2".into())]);
        // stray braces and brackets are characters
        assert_eq!(Reader::new("m_{T} [GeV]}").list(false).last(), Some(&Node::Text(" [GeV]}".into())));
    }

    #[test]
    fn stray_braces_like_the_framework() {
        // the subscript ends at the first closing brace; the next scripts pair with it, then go into the
        // superscript; the last brace is printed
        let t = texts("m_{#~{#chi}^{0}_{1}} [GeV]");
        let names: Vec<&str> = t.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(names, ["m", "0", "1", "#~{", "χ", "} [GeV]"]);
        let (sub, zero, one) = (&t[3], &t[1], &t[2]);
        assert!(near(sub.1, 13.0, 1.0) && near(sub.2, 4.8, 0.5) && sub.3 == 10.0, "{t:?}");
        assert!(near(zero.1, 13.0, 1.0) && near(zero.2, -9.4, 0.5), "{t:?}");
        assert!(near(one.1, 19.0, 1.0) && near(one.2, -5.4, 0.5) && one.3 == 7.0, "{t:?}");
        assert!(near(t[5].1, 34.0, 1.5) && t[5].2 == 0.0 && t[5].3 == 16.0, "{t:?}");
        assert!(near(t[4].1, 28.0, 1.5) && near(t[4].2, 4.8, 0.5), "{t:?}");
    }

    #[test]
    fn structures() {
        let b = Latex::new("#frac{data}{bkg model}", 0.0, 0.0, 0.05, 42, 11).block(&PAD);
        let bar = b.pieces.iter().find_map(|p| match p {
            Piece::Line { x1, y1, x2, .. } => Some((*x1, *y1, *x2)),
            _ => None,
        });
        assert_eq!(bar, Some((0.0, -4.2, b.width)));
        let t = texts("#frac{data}{bkg model}");
        assert!(near(t[0].2, -7.3, 0.5) && near(t[1].2, 9.9, 0.5) && t[1].1 == 0.0, "{t:?}");
        let t = texts("#hat{r} = 5^{#plus16}_{#minus5}");
        let plus = t.iter().find(|p| p.0 == "+").unwrap();
        let sixteen = t.iter().find(|p| p.0 == "16").unwrap();
        assert!(near(plus.2, -8.2, 0.5) && near(sixteen.1, 37.6, 1.0) && near(plus.1, 32.0, 1.0), "{t:?}");
        let minus = t.iter().find(|p| p.0 == "−").unwrap();
        assert!(near(minus.2, 5.8, 0.5) && near(minus.1, plus.1, 1e-9), "{t:?}");
        // the root shifts its argument right by half the text size
        let t = texts("#sqrt{N_{TOT BKG}}");
        assert!(near(t[0].1, 8.4, 1e-9) && near(t[1].2, 4.8, 0.5), "{t:?}");
        // a turned sign keeps its slot
        assert!(near(measure("#mp").width, measure("#pm").width, 1e-9));
        // the perpendicular sign as a subscript hangs from the base's baseline, its foot 0.4 em below
        let b = Latex::new("M_{#perp}", 0.0, 0.0, 0.05, 42, 11).block(&PAD);
        let lines: Vec<_> = b.pieces.iter().filter(|p| matches!(p, Piece::Line { .. })).collect();
        assert_eq!(lines.len(), 2);
        assert!(near(b.under, 0.4 * 0.05 * 336.0 * 2.0 / 3.0, 1e-9), "{b:?}");
    }

    #[test]
    fn alignment_and_drawing() {
        let mut c = Canvas::new(200.0, 100.0, 0.5);
        Latex::new("#frac{a}{b} x^{2} #bar{t}", 100.3, 50.6, 0.05, 42, 22).angle(90.0).draw(&mut c, &PAD);
        Latex::new("", 0.0, 0.0, 0.05, 42, 11).draw(&mut c, &PAD);
        Latex::new("x", 0.0, 0.0, 0.0, 42, 11).draw(&mut c, &PAD);
        let svg = c.svg();
        assert_eq!(svg.matches("<text").count(), 5);
        assert_eq!(svg.matches("<line").count(), 2);
        assert!(svg.contains("rotate(-90.0000 "), "{svg}");
        assert_eq!(pixel(2.99999), 3.0);
        assert_eq!(pixel(2.7), 2.0);
        assert_eq!(pixel(-0.5), -1.0);
    }

    use super::super::axis::pixel;
}
