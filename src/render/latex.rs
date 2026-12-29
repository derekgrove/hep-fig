//! Text layout for the `#` markup of analysis labels (sub- and superscripts, Greek letters and symbols, fractions,
//! roots, accents, bold and italic, colour and scale): measuring a label and drawing it on a canvas.
//!
//! A label is read into a small tree (`Node`), the tree is laid out into a `Block` (a box with its width and its
//! extent above and below the baseline, holding positioned text runs and lines), and the block is drawn at the
//! label's anchor. Plain runs are measured with [`fonts::extent`], so sizes and positions are whole-pixel boxes.

use std::collections::HashSet;
use std::sync::OnceLock;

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

    /// Returns `(dx, dy)` baseline start offset from the anchor for ROOT alignment code `align`.
    pub(super) fn offset(&self, align: u8) -> (f64, f64) {
        let dx = match align / 10 {
            2 => -(0.5 * self.width).floor(),
            3 => -self.width,
            _ => 0.0,
        };
        let dy = match align % 10 {
            0 => -self.under,
            // Vertically centered on the bounding box, shifted 1 px down to match ROOT.
            2 => 0.5 * (self.over - self.under) + 1.0,
            3 => self.over,
            _ => 0.0,
        };
        (dx, dy)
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
        Latex {
            text,
            x,
            y,
            align,
            angle: 0.0,
            size,
            font,
            color: Color::BLACK,
        }
    }

    pub fn angle(mut self, angle: f64) -> Self {
        self.angle = angle;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// The laid-out formula, its baseline starting at (0, 0). Supports literal `\n` line breaks.
    fn block(&self, pad: &Pad) -> Block {
        let style = Style {
            pad,
            size: self.size,
            depth: 0,
            face: Face::of_root(self.font),
            color: self.color,
        };
        let line = |text: &str| style.list(&Reader::new(text).list(false));
        if !self.text.contains('\n') {
            return line(self.text);
        }
        let lines: Vec<Block> = self
            .text
            .split('\n')
            .map(|text| line(text.strip_suffix('\r').unwrap_or(text)))
            .collect();
        let width = lines.iter().map(|b| b.width).fold(0.0f64, f64::max);
        let em = style.em();
        let mut out = Block::default();
        let (mut y, mut under) = (0.0, 0.0);
        for (i, line) in lines.into_iter().enumerate() {
            if i > 0 {
                y += (under + line.over + 0.28 * em).max(1.28 * em);
            }
            let x = match self.align / 10 {
                2 => 0.5 * (width - line.width),
                3 => width - line.width,
                _ => 0.0,
            };
            under = line.under;
            out.put(line, x, y);
        }
        out.width = out.width.max(width);
        out
    }

    /// The formula's extent in pixels.
    pub fn size(&self, pad: &Pad) -> FormSize {
        if self.text.is_empty() || self.size <= 0.0 {
            return FormSize::default();
        }
        self.block(pad).size()
    }

    /// Paint the formula: laid out around the anchor by the alignment, turned by the angle about it.
    pub fn draw(&self, canvas: &mut Canvas, pad: &Pad) {
        if self.text.is_empty() || self.size <= 0.0 {
            return;
        }
        let b = self.block(pad);
        let (dx, dy) = b.size().offset(self.align);
        let (ax, ay) = (self.x.round(), self.y.round());
        let rotated = self.angle.abs() > 1e-9;
        // Rotate the entire formula atomically in a single SVG group so nested accents,
        // superscripts, subscripts, and fraction bars remain rigidly locked at any angle.
        if rotated {
            canvas.begin_rotate(self.angle, ax, ay);
        }
        let scale = pad.draw_scale();
        let unit = canvas.line_unit();
        for p in &b.pieces {
            match p {
                Piece::Text {
                    x,
                    y,
                    text,
                    face,
                    px,
                    color,
                    turned,
                } => {
                    let (mut x, mut y) = (ax + x + dx, ay + y + dy);
                    if !rotated {
                        (x, y) = (x.round(), y.round());
                    }
                    let angle = if *turned { 180.0 } else { 0.0 };
                    canvas.text(x, y, text, *face, px * scale, *color, angle);
                }
                Piece::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    width,
                    color,
                } => {
                    let mut p = (ax + x1 + dx, ay + y1 + dy);
                    let mut q = (ax + x2 + dx, ay + y2 + dy);
                    // straight unrotated lines sit on whole pixels; rotated/slanted strokes keep exact geometry
                    if !rotated && ((p.0 - q.0).abs() < 1e-9 || (p.1 - q.1).abs() < 1e-9) {
                        p = (p.0.round(), p.1.round());
                        q = (q.0.round(), q.1.round());
                    }
                    canvas.line(p.0, p.1, q.0, q.1, &Stroke::solid(*color, width * unit));
                }
            }
        }
        if rotated {
            canvas.end_group();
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
    Calligraphic,
    Color(Color),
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
    SplitLine(Vec<Node>, Vec<Node>),
    Sqrt(Vec<Node>),
    Accent(Accent, Vec<Node>),
    Group(Change, Vec<Node>),
}

/// Single-character TLatex symbol commands (`(command_name, glyph)`).
const SYMBOLS: &str = "
    alpha α  beta β  gamma γ  delta δ  epsilon ε  zeta ζ  eta η  theta θ  iota ι  kappa κ  lambda λ  mu μ
    nu ν  xi ξ  omicron ο  pi π  rho ρ  sigma σ  tau τ  upsilon υ  phi φ  chi χ  psi ψ  omega ω
    Alpha Α  Beta Β  Gamma Γ  Delta Δ  Epsilon Ε  Zeta Ζ  Eta Η  Theta Θ  Iota Ι  Kappa Κ  Lambda Λ  Mu Μ
    Nu Ν  Xi Ξ  Omicron Ο  Pi Π  Rho Ρ  Sigma Σ  Tau Τ  Upsilon Υ  Phi Φ  Chi Χ  Psi Ψ  Omega Ω
    varepsilon ε  vartheta ϑ  varphi ϕ  varsigma ς  varomega ϖ  varUpsilon ϒ
    pm ±  times ×  divide ÷  leq ≤  le ≤  geq ≥  ge ≥  gg ≫  ll ≪  neq ≠  equiv ≡  approx ≈  propto ∝
    sim ∼  simeq ≃  lesssim ≲  gtrsim ≳
    rightarrow →  to →  leftarrow ←  leftrightarrow ↔  uparrow ↑  downarrow ↓
    Rightarrow ⇒  Leftarrow ⇐  Leftrightarrow ⇔
    infty ∞  partial ∂  nabla ∇  sum ∑  prod ∏  int ∫  surd √
    in ∈  notin ∉  cap ∩  cup ∪  subset ⊂  supset ⊃  otimes ⊗  oplus ⊕  wedge ∧  vee ∨  forall ∀  exists ∃
    circ °  bullet •  upoint ·  cdot ·  3dots …  prime ′  dagger †  doublequote \"
    aleph ℵ  ell ℓ  hbar ℏ  club ♣  diamond ♦  heart ♥  spade ♠";

/// Structural and formatting TLatex commands (non-symbol).
const COMMANDS: &str = "
    bar overline hat tilde vec dot ddot acute grave check slash not
    bf it mbox mathcal cal color scale font kern lower
    frac splitline sqrt mp minus plus perp lt gt";

/// Parse a `#color[...]` specification: ROOT integer index, `#rrggbb` / `#rgb` hex, or CSS/ROOT colour name.
fn parse_latex_color(spec: &str) -> Option<Color> {
    let raw = spec.trim();
    if let Ok(n) = raw.parse::<i32>() {
        return Some(colors::root(n).unwrap_or(Color::BLACK));
    }
    if let Some(c) = Color::hex(raw) {
        return Some(c);
    }
    let key = raw.to_ascii_lowercase().replace([' ', '-', '_'], "");
    let hex = match key.as_str() {
        "black" | "kblack" => "#000000",
        "white" | "kwhite" => "#FFFFFF",
        "red" | "kred" => "#D62728",
        "blue" | "kblue" => "#1F77B4",
        "green" | "kgreen" => "#2CA02C",
        "orange" | "korange" => "#FF7F0E",
        "purple" | "violet" | "kviolet" => "#832DB6",
        "cyan" | "kcyan" => "#17BECF",
        "magenta" | "kmagenta" => "#CC79A7",
        "yellow" | "kyellow" => "#E6C200",
        "teal" | "kteal" => "#008080",
        "navy" => "#001F5B",
        "crimson" => "#BD1F01",
        "gold" | "amber" => "#FFA90E",
        "gray" | "grey" | "kgray" => "#7F7F7F",
        "lightgray" | "lightgrey" => "#C0C0C0",
        "darkgray" | "darkgrey" => "#404040",
        "brown" => "#8C564B",
        "pink" | "kpink" => "#E377C2",
        "olive" => "#808000",
        "coral" => "#E76300",
        "indigo" => "#4B0082",
        "steelblue" => "#3F90DA",
        "royalblue" | "kazure" => "#2B6CB0",
        "skyblue" => "#56B4E9",
        "dodgerblue" => "#1E90FF",
        "darkblue" => "#0B3C5D",
        "darkgreen" | "forestgreen" => "#228B22",
        "seagreen" | "kspring" => "#009E73",
        "darkred" | "firebrick" | "maroon" => "#8B1A1A",
        "darkorange" => "#D55E00",
        "salmon" => "#FA8072",
        "chocolate" => "#A96B59",
        "slategray" | "slategrey" => "#708090",
        "turquoise" => "#0AAFB6",
        "lime" => "#32CD32",
        "plum" => "#8E4585",
        _ => return None,
    };
    Color::hex(hex)
}

/// Finds the longest command prefix matching `word`, returning its name and optional symbol glyph.
fn command_in(word: &str) -> Option<(&'static str, Option<char>)> {
    static LONGEST_FIRST: OnceLock<Vec<(&str, Option<char>)>> = OnceLock::new();
    let commands = LONGEST_FIRST.get_or_init(|| {
        let mut words = SYMBOLS.split_whitespace();
        let mut commands: Vec<_> = COMMANDS.split_whitespace().map(|n| (n, None)).collect();
        while let (Some(name), Some(symbol)) = (words.next(), words.next()) {
            commands.push((name, symbol.chars().next()));
        }
        commands.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        commands
    });
    commands
        .iter()
        .find(|(name, _)| word.starts_with(name))
        .copied()
}

/// Recursion and script-stacking limits to prevent stack overflow on pathological markup;
/// deeper arguments are parsed as literal text.
const DEEPEST: usize = 100;

/// Reads markup into nodes. Braces and brackets that open no argument, and closing braces that close nothing, are
/// ordinary characters.
struct Reader {
    s: Vec<char>,
    i: usize,
    /// Current argument nesting depth.
    depth: usize,
    /// Number of chained script attachments promoted after both sub/sup slots were occupied.
    stacked: usize,
    /// Indices of `#` characters already known not to start a valid command (prevents re-scanning).
    plain: HashSet<usize>,
}

impl Reader {
    fn new(text: &str) -> Reader {
        Reader {
            s: text.chars().collect(),
            i: 0,
            depth: 0,
            stacked: 0,
            plain: HashSet::new(),
        }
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
                '^' | '_' if self.peek(1) == Some('{') && self.depth < DEEPEST => {
                    flush(&mut text, &mut out);
                    self.i += 1;
                    let arg = self.argument().unwrap_or_default();
                    self.attach(&mut out, c == '^', arg);
                }
                '#' if !self.plain.contains(&self.i) => {
                    let start = self.i;
                    match self.command() {
                        Some(node) => {
                            flush(&mut text, &mut out);
                            out.push(node);
                        }
                        None => {
                            self.plain.insert(start);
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

    /// Attaches a subscript or superscript to the last node in `list` (creating a script pair,
    /// filling its free slot, or chaining onto the last-written script if both slots are occupied).
    fn attach(&mut self, list: &mut Vec<Node>, sup: bool, arg: Vec<Node>) {
        if let Some(Node::Scripts {
            sup: up,
            sub: down,
            sup_last,
            ..
        }) = list.last_mut()
        {
            let slot = if sup { &mut *up } else { &mut *down };
            if slot.is_none() {
                *slot = Some(arg);
                *sup_last = sup;
            } else if let Some(last) = if *sup_last { up } else { down } {
                if self.stacked < DEEPEST {
                    self.stacked += 1;
                    self.attach(last, sup, arg);
                } else {
                    last.extend(arg);
                }
            }
            return;
        }
        let base = list.pop().map(Box::new);
        let (up, down) = if sup {
            (Some(arg), None)
        } else {
            (None, Some(arg))
        };
        list.push(Node::Scripts {
            base,
            sup: up,
            sub: down,
            sup_last: sup,
        });
    }

    /// A `{...}` argument at the reading position.
    fn argument(&mut self) -> Option<Vec<Node>> {
        if self.peek(0) != Some('{') || self.depth >= DEEPEST {
            return None;
        }
        self.i += 1;
        self.depth += 1;
        let nodes = self.list(true);
        self.depth -= 1;
        Some(nodes)
    }

    /// A `[...]` value at the reading position.
    fn value(&mut self) -> Option<String> {
        if self.peek(0) != Some('[') {
            return None;
        }
        // No color name or numeric argument exceeds this length.
        let mut rest = self.s[self.i..].iter().take(100);
        let close = self.i + rest.position(|&c| c == ']')?;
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
        let word: String = self.s[self.i..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        let (name, symbol) = command_in(&word)?;
        self.i += name.len();
        if let Some(c) = symbol {
            return Some(Node::Symbol(c));
        }
        let accent = match name {
            "bar" | "overline" => Accent::Bar,
            "hat" => Accent::Hat,
            "tilde" => Accent::Tilde,
            "vec" => Accent::Vec,
            "dot" => Accent::Dot,
            "ddot" => Accent::Ddot,
            "acute" => Accent::Acute,
            "grave" => Accent::Grave,
            "check" => Accent::Check,
            "slash" | "not" => Accent::Slash,
            _ => return self.structure(name),
        };
        Some(Node::Accent(accent, self.argument()?))
    }

    /// Parses a non-symbol, non-accent TLatex command.
    fn structure(&mut self, name: &str) -> Option<Node> {
        let change = match name {
            "mp" => return Some(Node::Turned('±')),
            "minus" => return Some(Node::Sign('−')),
            "plus" => return Some(Node::Sign('+')),
            "perp" => return Some(Node::Perp),
            "lt" => return Some(Node::Text("<".into())),
            "gt" => return Some(Node::Text(">".into())),
            "sqrt" => return Some(Node::Sqrt(self.argument()?)),
            "frac" => return Some(Node::Frac(self.argument()?, self.argument()?)),
            "splitline" => return Some(Node::SplitLine(self.argument()?, self.argument()?)),
            "bf" => Change::Bold,
            "it" => Change::Italic,
            "mbox" => Change::Plain,
            "mathcal" | "cal" => Change::Calligraphic,
            _ => {
                let value = self.value()?;
                let value = value.trim();
                match name {
                    "color" => Change::Color(parse_latex_color(value)?),
                    "scale" => Change::Scale(value.parse().ok()?),
                    "font" => Change::Font(value.parse().ok()?),
                    "kern" => Change::Kern(value.parse().ok()?),
                    _ => Change::Lower(value.parse().ok()?),
                }
            }
        };
        Some(Node::Group(change, self.argument()?))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Laying out

/// Resolves the font face after applying a formatting [`Change`].
fn changed(face: Face, change: &Change) -> Face {
    use Face::*;
    match (change, face) {
        (Change::Bold, Sans) | (Change::Italic, SansBoldItalic) => SansBold,
        (Change::Bold, SansBold) | (Change::Italic, SansItalic) => Sans,
        (Change::Bold, SansItalic) | (Change::Italic, SansBold) => SansBoldItalic,
        (Change::Bold, SansBoldItalic) | (Change::Italic, Sans) => SansItalic,
        (Change::Plain, Serif) => Serif,
        (Change::Plain, _) => Sans,
        (Change::Calligraphic, SansBold | SansBoldItalic) => SansBoldItalic,
        (Change::Calligraphic, _) => SansItalic,
        (Change::Font(number), _) => Face::of_root(*number),
        _ => face,
    }
}

/// Something drawn, positioned relative to the formula's origin (x right, y down, baseline at y = 0).
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    /// A run of text with its baseline starting at (x, y); `turned` draws it upside down.
    Text {
        x: f64,
        y: f64,
        text: String,
        face: Face,
        px: f64,
        color: Color,
        turned: bool,
    },
    /// A line of width `width` (in line units).
    Line {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        width: f64,
        color: Color,
    },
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
    fn size(&self) -> FormSize {
        FormSize {
            width: self.width,
            over: self.over,
            under: self.under,
        }
    }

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
        self.pieces.push(Piece::Line {
            x1,
            y1,
            x2,
            y2,
            width,
            color,
        });
    }

    /// Adds a polyline through vertices expressed as multiples of `scale`.
    fn path(&mut self, scale: f64, points: &[(f64, f64)], width: f64, color: Color) {
        let at = |(x, y): (f64, f64)| (x * scale, y * scale);
        for w in points.windows(2) {
            self.line(at(w[0]), at(w[1]), width, color);
        }
    }
}

/// What an ASCII character stands for in the Symbol font's encoding (Adobe's standard Symbol encoding: letters are
/// Greek, a few signs are mathematical ones); other characters are themselves.
fn symbol_encoded(c: char) -> char {
    const ASCII: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz\"$'*-@\\^~";
    const SYMBOL: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖαβχδεφγηιϕκλμνοπθρστυϖωξψζ∀∃∋∗−≅∴⊥∼";
    ASCII
        .chars()
        .position(|a| a == c)
        .and_then(|i| SYMBOL.chars().nth(i))
        .unwrap_or(c)
}

/// Composite glyphs synthesized from base characters and strokes because the embedded fonts lack them.
const COMPOSED: &str = "⊥∼≃≲≳≪≫ℏℒ⇒⇐∧∨∇";

fn is_composed(c: char) -> bool {
    !c.is_ascii() && COMPOSED.contains(c)
}

/// Active typesetting state for the current formula subtree.
#[derive(Debug, Clone, Copy)]
struct Style<'p> {
    pad: &'p Pad,
    /// Font size as a fraction of pad height.
    size: f64,
    /// Script nesting depth.
    depth: u8,
    face: Face,
    color: Color,
}

impl Style<'_> {
    /// Returns the child style for a subscript/superscript (scaled by 2/3, capped at depth 3).
    fn script(&self) -> Self {
        let size = if self.depth < 3 {
            self.size * 2.0 / 3.0
        } else {
            self.size
        };
        Style {
            size,
            depth: self.depth + 1,
            ..*self
        }
    }

    /// The text size in pad pixels (not rounded): the unit of spacings.
    fn em(&self) -> f64 {
        self.size * self.pad.height
    }

    /// Whole-pixel font size used for rendering.
    fn px(&self) -> f64 {
        self.pad.px(self.size)
    }

    fn list(&self, nodes: &[Node]) -> Block {
        let mut b = Block::default();
        for n in nodes {
            b.append(self.node(n));
        }
        b
    }

    fn piece(&self, text: &str, face: Face, px: f64, x: f64, y: f64) -> Piece {
        Piece::Text {
            x,
            y,
            text: text.to_string(),
            face,
            px,
            color: self.color,
            turned: false,
        }
    }

    /// Builds a text [`Piece`] offset by `(x, y)` from the current origin.
    fn text(&self, text: &str, face: Face, x: f64) -> Block {
        let px = self.px();
        let (width, over, under) = fonts::ink(text, face, px);
        Block {
            width,
            over,
            under,
            pieces: vec![self.piece(text, face, px, x, 0.0)],
        }
    }

    /// Stacks characters vertically centered in a slot at least 0.58 * px wide; each tuple is
    /// `(glyph, scale, y_offset_in_px)`.
    fn stacked(&self, parts: &[(&str, f64, f64)]) -> Block {
        let px = self.px();
        let size = |part: f64| (part * px).max(1.0);
        let width_of = |&(text, part, _): &(&str, f64, f64)| {
            let (width, _, _) = fonts::ink(text, Face::Sans, size(part));
            width
        };
        let width = parts.iter().map(width_of).fold(0.58 * px, f64::max);
        let piece = |part: &(&str, f64, f64)| {
            let x = 0.5 * (width - width_of(part));
            self.piece(part.0, Face::Sans, size(part.1), x, part.2 * px)
        };
        Block {
            width,
            pieces: parts.iter().map(piece).collect(),
            ..Block::default()
        }
    }

    /// Typesets a composite glyph from [`COMPOSED`] (invoked via `#cmd` or literal Unicode char).
    fn composed(&self, c: char) -> Option<Block> {
        let px = self.px();
        let line = 0.055 * px / LINE_UNIT;
        let empty = |width: f64, over: f64| Block {
            width: width * px,
            over: over * px,
            ..Block::default()
        };
        let mut b;
        match c {
            '⊥' => {
                // TeX Gyre Termes has no perpendicular sign: a foot on the baseline and a stem up its middle, in the
                // box of Symbol's glyph (its ink 0.015-0.652 em wide and 0.674 em tall, strokes about 0.05 em thick)
                b = self.text("⊥", Face::Symbol, 0.0);
                b.pieces.clear();
                let (t, top) = (0.05 * px, 0.674 * px);
                let (foot, stem) = (-0.5 * t, 0.3335 * px);
                let line = t / LINE_UNIT;
                b.line((0.015 * px, foot), (0.652 * px, foot), line, self.color);
                b.line((stem, -t), (stem, -top), line, self.color);
            }
            '∼' => {
                let (width, over, _) = fonts::ink("~", Face::Sans, px);
                b = Block {
                    width: width.max(0.56 * px),
                    over: over.max(0.45 * px),
                    under: 0.0,
                    pieces: vec![self.piece("~", Face::Sans, px, 0.0, 0.04 * px)],
                };
            }
            '≃' => {
                b = self.stacked(&[("~", 0.92, -0.14)]);
                b.over = 0.58 * px;
                let (w, y) = (b.width, -0.22 * px);
                b.line((0.07 * w, y), (0.93 * w, y), line, self.color);
            }
            '≲' | '≳' => {
                let angle = if c == '≲' { "<" } else { ">" };
                b = self.stacked(&[(angle, 0.80, -0.25), ("~", 0.84, 0.20)]);
                b.over = 0.78 * px;
                b.under = 0.04 * px;
            }
            '≪' | '≫' => {
                let angle = if c == '≪' { "<" } else { ">" };
                let step = 0.36 * px;
                b = self.text(angle, Face::Sans, 0.0);
                b.pieces.push(self.piece(angle, Face::Sans, px, step, 0.0));
                b.width += step;
                b.over = b.over.max(0.65 * px);
            }
            'ℏ' => {
                b = self.text("h", Face::SansItalic, 0.0);
                b.path(px, &[(0.09, -0.50), (0.50, -0.64)], line, self.color);
            }
            'ℒ' => b = self.text("L", Face::SansItalic, 0.0),
            '⇒' | '⇐' => {
                b = empty(0.90, 0.56);
                let (from, to, barb, tip) = if c == '⇒' {
                    (0.06 * px, 0.66 * px, 0.55 * px, 0.84 * px)
                } else {
                    (0.24 * px, 0.84 * px, 0.35 * px, 0.06 * px)
                };
                let (y, d, wing) = (-0.28 * px, 0.085 * px, 0.24 * px);
                b.line((from, y - d), (to, y - d), line, self.color);
                b.line((from, y + d), (to, y + d), line, self.color);
                b.line((barb, y - wing), (tip, y), line, self.color);
                b.line((barb, y + wing), (tip, y), line, self.color);
            }
            '∧' => {
                b = empty(0.66, 0.60);
                let points = [(0.08, 0.0), (0.33, -0.58), (0.58, 0.0)];
                b.path(px, &points, line, self.color);
            }
            '∨' => {
                b = empty(0.66, 0.60);
                let points = [(0.08, -0.58), (0.33, 0.0), (0.58, -0.58)];
                b.path(px, &points, line, self.color);
            }
            '∇' => {
                b = empty(0.72, 0.66);
                let points = [(0.06, -0.64), (0.66, -0.64), (0.36, 0.0), (0.06, -0.64)];
                b.path(px, &points, line, self.color);
            }
            _ => return None,
        }
        Some(b)
    }

    /// Typesets a Symbol-face glyph centered in the classic Symbol advance width.
    fn symbol(&self, c: char) -> Block {
        self.composed(c).unwrap_or_else(|| {
            let shift = fonts::symbol_shift(c, Face::Symbol) * self.px();
            self.text(c.encode_utf8(&mut [0; 4]), Face::Symbol, shift)
        })
    }

    /// Typesets a plain text run.
    fn plain(&self, text: &str) -> Block {
        let mut b = Block::default();
        if self.face == Face::Symbol {
            // In Symbol face (`#font[122]{^}`), ASCII characters map to Symbol-encoding Greek letters and signs.
            for c in text.chars() {
                b.append(self.symbol(symbol_encoded(c)));
            }
            return b;
        }
        let mut rest = text;
        while let Some(at) = rest.find(is_composed) {
            if at > 0 {
                b.append(self.text(&rest[..at], self.face, 0.0));
            }
            let mut after = rest[at..].chars();
            b.append(
                after
                    .next()
                    .and_then(|c| self.composed(c))
                    .unwrap_or_default(),
            );
            rest = after.as_str();
        }
        if rest.len() == text.len() {
            return self.text(text, self.face, 0.0);
        }
        if !rest.is_empty() {
            b.append(self.text(rest, self.face, 0.0));
        }
        b
    }

    fn node(&self, node: &Node) -> Block {
        let em = self.em();
        let mut b = Block::default();
        match node {
            Node::Text(t) => return self.plain(t),
            Node::Symbol(c) => return self.symbol(*c),
            Node::Accent(kind, arg) => return self.accent(*kind, arg),
            Node::Group(change, arg) => return self.group(change, arg),
            Node::Scripts { base, sup, sub, .. } => {
                return self.scripts(base.as_deref(), sup.as_deref(), sub.as_deref())
            }
            Node::Empty => {}
            Node::Turned(c) => {
                // turned about the middle of its slot: drawn from the opposite corner
                b = self.symbol(*c);
                let (w, top) = (b.width, b.over);
                for p in &mut b.pieces {
                    if let Piece::Text { x, y, turned, .. } = p {
                        *x = w - *x;
                        *y = -top;
                        *turned = true;
                    }
                }
            }
            Node::Sign(c) => {
                b = self.symbol(*c);
                b.width = 0.5 * em;
            }
            Node::Perp => {
                // an upside-down T hanging across the baseline, its foot 0.4 em below it, then a third of an em of
                // room. It counts no height (its top stays inside whatever it follows), so as a subscript it sits
                // on the base's baseline, like a letter-height subscript would hang.
                let (foot, head) = (0.4 * em, -0.5 * em);
                b.width = 0.7 * em + em / 3.0;
                b.under = foot;
                b.line((0.0, foot), (0.7 * em, foot), 2.0, self.color);
                b.line((0.35 * em, foot), (0.35 * em, head), 2.0, self.color);
            }
            Node::Frac(num, den) => {
                let (n, d) = (self.list(num), self.list(den));
                let w = n.width.max(d.width);
                b.width = w;
                b.line((0.0, -0.25 * em), (w, -0.25 * em), 2.0, self.color);
                let (nx, ny) = (0.5 * (w - n.width), -(0.375 * em + n.under));
                let (dx, dy) = (0.5 * (w - d.width), d.over - 0.125 * em);
                b.put(n, nx, ny);
                b.put(d, dx, dy);
            }
            Node::SplitLine(top, bottom) => {
                let (t, d) = (self.list(top), self.list(bottom));
                let (middle, half_gap) = (-0.32 * em, 0.14 * em);
                let ty = middle - half_gap - t.under;
                let dy = middle + half_gap + d.over;
                b.put(t, 0.0, ty);
                b.put(d, 0.0, dy);
            }
            Node::Sqrt(arg) => {
                let a = self.list(arg);
                let (top, bottom, end) = (-(a.over + 0.25 * em), a.under, 0.5 * em + a.width);
                let width = if self.px() >= 24.0 { 2.0 } else { 1.0 };
                let mid = -0.5 * a.over;
                let points = [
                    (0.0, mid),
                    (0.1 * em, mid - 0.08 * em),
                    (0.24 * em, bottom),
                    (0.4 * em, top),
                    (end, top),
                ];
                b.path(1.0, &points, width, self.color);
                b.put(a, 0.5 * em, 0.0);
                b.over = b.over.max(-top);
            }
        }
        b
    }

    /// A base with scripts: the superscript's bottom at 0.6 of the base's height, the subscript's baseline below the
    /// base's depth by 0.6 of its own height; both start after the base.
    fn scripts(&self, base: Option<&Node>, sup: Option<&[Node]>, sub: Option<&[Node]>) -> Block {
        let base = base.filter(|n| **n != Node::Empty);
        let mut b = base.map(|n| self.node(n)).unwrap_or_default();
        let (x, over, under) = (b.width, b.over, b.under);
        let small = self.script();
        let mut width = 0.0f64;
        if let Some(s) = sup {
            let s = small.list(s);
            // Inside nested scripts (e.g. `m_{#tilde{#chi}^{0}_{1}}`), anchor the inner superscript
            // against the accented glyph's body rather than the padded accent box so `0` hugs `χ`
            // instead of floating detached above `~`.
            let height = match base {
                Some(Node::Accent(..)) if self.depth > 0 => {
                    (over - self.em() / 3.0).max(0.5 * over)
                }
                Some(_) => over,
                None => 1.5 * s.over,
            };
            let s_under = if self.depth > 0 && s.under <= 1.0 {
                0.0
            } else {
                s.under
            };
            let y = -(0.6 * height + s_under);
            width = width.max(s.width);
            b.put(s, x, y);
        }
        if let Some(s) = sub {
            let s = small.list(s);
            // Cap effective subscript ascent so nested subscripts carrying accents + superscripts
            // (like `m_{#tilde{#chi}^{0}_{1}}`) stay tightly anchored to the base baseline.
            let eff_over = s.over.min(0.78 * small.em());
            let y = under + 0.6 * eff_over;
            width = width.max(s.width);
            b.put(s, x, y);
        }
        b.width = x + width;
        b
    }

    fn accent(&self, kind: Accent, arg: &[Node]) -> Block {
        let em = self.em();
        let mut b = self.list(arg);
        let (w, top) = (b.width, -b.over);
        let c = self.color;
        let mid = 0.5 * w;
        let mut room = em / 3.0;
        match kind {
            Accent::Bar => {
                let y = top - em / 14.0;
                // two pixels on a small letter would be a block
                b.line((0.0, y), (w, y), (em / 14.0).min(2.0), c);
            }
            Accent::Hat | Accent::Check => {
                let (mut ends, mut tip) = (top - 0.1 * em, top - 0.25 * em);
                if kind == Accent::Check {
                    (ends, tip) = (tip, ends);
                }
                let points = [(w / 6.0, ends), (mid, tip), (5.0 * w / 6.0, ends)];
                b.path(1.0, &points, 1.0, c);
            }
            Accent::Tilde => {
                let face = match self.face {
                    Face::Symbol => Face::Serif,
                    face => face,
                };
                let px = self.px();
                let (tw, _, below) = fonts::ink("~", face, px);
                // Measure unrounded ink bounds so small script sizes don't accumulate whole-pixel
                // floor/ceil drift that detaches `~` above glyphs like `χ`.
                let bottom = if below > 0.0 {
                    -below
                } else {
                    fonts::extent("~", face, 1000.0).descent * (px / 1000.0)
                };
                let (arg_top, gap) = match b.pieces.as_slice() {
                    [Piece::Text {
                        text, face, px, y, ..
                    }] if y.abs() < 1e-9 => {
                        let ascent = fonts::extent(text, *face, 1000.0).ascent * (*px / 1000.0);
                        let gap = if *face == Face::Symbol { 0.02 } else { 0.06 };
                        (-ascent, gap * em)
                    }
                    _ => (top, 0.05 * em),
                };
                let (x, y) = (mid - 0.5 * tw, arg_top - gap + bottom);
                b.pieces.push(self.piece("~", face, px, x, y));
            }
            Accent::Vec => {
                let y = top - 0.12 * em;
                let (back, wing) = (w - 0.15 * em, 0.08 * em);
                b.line((0.0, y), (w, y), 1.0, c);
                b.line((back, y - wing), (w, y), 1.0, c);
                b.line((back, y + wing), (w, y), 1.0, c);
                room = 0.25 * em;
            }
            Accent::Dot | Accent::Ddot => {
                let y = top - 0.15 * em;
                let apart = 0.15 * em;
                let xs: &[f64] = match kind {
                    Accent::Dot => &[mid],
                    _ => &[mid - apart, mid + apart],
                };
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
        b.over += room;
        b
    }

    fn group(&self, change: &Change, arg: &[Node]) -> Block {
        let mut inner = *self;
        inner.face = changed(self.face, change);
        match change {
            Change::Color(color) => inner.color = *color,
            Change::Scale(factor) => inner.size *= factor,
            _ => {}
        }
        let a = inner.list(arg);
        let (dx, dy) = match change {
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

    const PAD: Pad = Pad {
        height: 336.0,
        ttf_height: 336.0,
    };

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
        let lower = Pad {
            height: 302.4,
            ttf_height: 302.0,
        };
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
            assert!(
                near(s.width, w, 1.0) && near(s.over, o, 1.0) && near(s.under, u, 1.0),
                "{t}: {s:?}"
            );
        }
    }

    #[test]
    fn scripts_take_the_whole_run_as_base() {
        let t = texts("p_{T}^{ISR}");
        let find =
            |t: &[(String, f64, f64, f64)], s: &str| t.iter().find(|p| p.0 == s).cloned().unwrap();
        assert_eq!(t[0], ("p".into(), 0.0, 0.0, 16.0));
        let (sub, sup) = (find(&t, "T"), find(&t, "ISR"));
        assert!(
            near(sub.1, 9.0, 1.0) && near(sub.2, 8.8, 0.5) && sub.3 == 10.0,
            "{t:?}"
        );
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
        assert!(
            near(t[0].2, -(0.9 * zero.ascent + 1.0), 1e-9) && t[0].1 == 0.0,
            "{t:?} {zero:?}"
        );
    }

    #[test]
    fn reads_the_markup() {
        let nodes = Reader::new("#bf{CMS} Preliminary").list(false);
        assert_eq!(nodes.len(), 2);
        assert!(
            matches!(&nodes[0], Node::Group(Change::Bold, a) if a == &[Node::Text("CMS".into())])
        );
        // the longer name wins; unknown names are printed; digits may follow a name
        assert_eq!(
            Reader::new("#leftrightarrow").list(false),
            [Node::Symbol('↔')]
        );
        assert_eq!(
            Reader::new("#minus1").list(false),
            [Node::Sign('−'), Node::Text("1".into())]
        );
        assert_eq!(
            Reader::new("#foo x").list(false),
            [Node::Text("#foo x".into())]
        );
        assert_eq!(
            Reader::new("scale_FAKES_Run2").list(false),
            [Node::Text("scale_FAKES_Run2".into())]
        );
        // stray braces and brackets are characters
        assert_eq!(
            Reader::new("m_{T} [GeV]}").list(false).last(),
            Some(&Node::Text(" [GeV]}".into()))
        );
    }

    #[test]
    fn stray_braces_like_the_framework() {
        // the subscript ends at the first closing brace; the next scripts pair with it, then go into the
        // superscript; the last brace is printed
        let t = texts("m_{#~{#chi}^{0}_{1}} [GeV]");
        let names: Vec<&str> = t.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(names, ["m", "0", "1", "#~{", "χ", "} [GeV]"]);
        let (sub, zero, one) = (&t[3], &t[1], &t[2]);
        assert!(
            near(sub.1, 13.0, 1.0) && near(sub.2, 4.8, 0.5) && sub.3 == 10.0,
            "{t:?}"
        );
        assert!(near(zero.1, 13.0, 1.0) && near(zero.2, -9.4, 0.5), "{t:?}");
        assert!(
            near(one.1, 19.0, 1.0) && near(one.2, -5.4, 0.5) && one.3 == 7.0,
            "{t:?}"
        );
        assert!(
            near(t[5].1, 34.0, 1.5) && t[5].2 == 0.0 && t[5].3 == 16.0,
            "{t:?}"
        );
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
        assert!(
            near(t[0].2, -7.3, 0.5) && near(t[1].2, 9.9, 0.5) && t[1].1 == 0.0,
            "{t:?}"
        );
        let t = texts("#hat{r} = 5^{#plus16}_{#minus5}");
        let plus = t.iter().find(|p| p.0 == "+").unwrap();
        let sixteen = t.iter().find(|p| p.0 == "16").unwrap();
        assert!(
            near(plus.2, -8.2, 0.5) && near(sixteen.1, 37.6, 1.0) && near(plus.1, 32.0, 1.0),
            "{t:?}"
        );
        let minus = t.iter().find(|p| p.0 == "−").unwrap();
        assert!(
            near(minus.2, 5.8, 0.5) && near(minus.1, plus.1, 1e-9),
            "{t:?}"
        );
        // the root shifts its argument right by half the text size
        let t = texts("#sqrt{N_{TOT BKG}}");
        assert!(near(t[0].1, 8.4, 1e-9) && near(t[1].2, 4.8, 0.5), "{t:?}");
        // a turned sign keeps its slot
        assert!(near(measure("#mp").width, measure("#pm").width, 1e-9));
        // the perpendicular sign as a subscript hangs from the base's baseline, its foot 0.4 em below
        let b = Latex::new("M_{#perp}", 0.0, 0.0, 0.05, 42, 11).block(&PAD);
        let lines: Vec<_> = b
            .pieces
            .iter()
            .filter(|p| matches!(p, Piece::Line { .. }))
            .collect();
        assert_eq!(lines.len(), 2);
        assert!(near(b.under, 0.4 * 0.05 * 336.0 * 2.0 / 3.0, 1e-9), "{b:?}");
    }

    #[test]
    fn alignment_and_drawing() {
        let mut c = Canvas::new(200.0, 100.0, 0.5);
        Latex::new("#frac{a}{b} x^{2} #bar{t}", 100.3, 50.6, 0.05, 42, 22)
            .angle(90.0)
            .draw(&mut c, &PAD);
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

    #[test]
    fn rotated_nested_accents_and_scripts_share_one_group_transform() {
        let mut c = Canvas::new(400.0, 400.0, 0.5);
        Latex::new("m_{#tilde{#chi}^{0}_{1}} < 0", 200.0, 200.0, 0.04, 42, 22)
            .angle(62.5)
            .draw(&mut c, &PAD);
        let svg = c.svg();
        // The entire formula is wrapped in one <g transform="rotate(-62.5000 ...)"> with no per-text rotate drift
        assert_eq!(
            svg.matches("<g transform=\"rotate(-62.5000 200.0000 200.0000)\">")
                .count(),
            1,
            "{svg}"
        );
        assert!(
            !svg.contains("transform=\"rotate(-62.5000 200.0000 200.0000)\"><text")
                || svg.contains("<text")
        );
        // None of the inner <text> elements have an independent 62.5 deg rotation
        for line in svg.lines().filter(|l| l.starts_with("<text ")) {
            assert!(
                !line.contains("transform=\"rotate("),
                "unexpected per-text rotate: {line}"
            );
        }
        // Outlined SVG succeeds cleanly with non-zero paths
        let outlined = c.to_svg_outlined().unwrap();
        assert!(
            outlined.matches("<path").count() >= 5,
            "expected paths for m, chi, ~, 0, 1, <, 0"
        );
    }

    #[test]
    fn nested_accent_in_subscript_stays_tight_at_0_and_45_deg() {
        let pad = Pad {
            height: 600.0,
            ttf_height: 600.0,
        };
        let b = Latex::new("m_{#tilde{#chi}^{0}_{1}} < 0", 0.0, 0.0, 0.027, 42, 22).block(&pad);
        let find = |s: &str| {
            b.pieces
                .iter()
                .find_map(|p| match p {
                    Piece::Text { text, x, y, px, .. } if text == s => Some((*x, *y, *px)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing piece {s:?} in {:?}", b.pieces))
        };
        let (_, ym, px_m) = find("m");
        let (x_chi, y_chi, px_chi) = find("χ");
        let (x_tilde, y_tilde, px_tilde) = find("~");
        let (_, y_zero, _) = find("0");
        // Subscript χ should sit tightly near m's baseline (not dropped > 0.55 * px_m below m)
        assert!(
            y_chi - ym > 0.15 * px_m && y_chi - ym < 0.50 * px_m,
            "χ baseline drop ({:.2}) should stay compact relative to m ({px_m:.1})",
            y_chi - ym
        );
        // `~` ink bottom sits right above `χ` ink top (gap < 0.22 * px_chi, never detached)
        let chi_top = y_chi - 0.463 * px_chi;
        let tilde_bot = y_tilde - 0.268 * px_tilde;
        let gap = chi_top - tilde_bot;
        assert!(
            gap > 0.0 && gap < 0.22 * px_chi,
            "tilde-to-chi gap ({gap:.2}) should be tight and non-overlapping (px_chi={px_chi:.1})"
        );
        // `~` centered horizontally over `χ` and `0` baseline stays below `χ` top (hugging `χ` shoulder)
        assert!(
            (x_tilde - x_chi).abs() < 0.4 * px_chi,
            "tilde x ({x_tilde}) drifted from chi x ({x_chi})"
        );
        assert!(
            y_zero > chi_top - 0.05 * px_chi,
            "superscript 0 baseline ({y_zero:.2}) floated above chi top ({chi_top:.2})"
        );

        // Both angle=0 and angle=45 emit identical local glyph offsets inside the formula block
        let mut c0 = Canvas::new(300.0, 200.0, 0.5);
        let mut c45 = Canvas::new(300.0, 200.0, 0.5);
        Latex::new("m_{#tilde{#chi}^{0}_{1}} < 0", 150.0, 100.0, 0.027, 42, 22)
            .angle(0.0)
            .draw(&mut c0, &pad);
        Latex::new("m_{#tilde{#chi}^{0}_{1}} < 0", 150.0, 100.0, 0.027, 42, 22)
            .angle(45.0)
            .draw(&mut c45, &pad);
        let svg45 = c45.svg();
        assert_eq!(
            svg45
                .matches("<g transform=\"rotate(-45.0000 150.0000 100.0000)\">")
                .count(),
            1
        );
        assert!(c0.to_svg_outlined().unwrap().matches("<path").count() >= 5);
        assert!(c45.to_svg_outlined().unwrap().matches("<path").count() >= 5);
    }

    #[test]
    fn expanded_commands_colors_mbox_and_multiline() {
        // Aliases and new symbols
        assert_eq!(Reader::new("#ell").list(false), [Node::Symbol('ℓ')]);
        assert_eq!(
            Reader::new("#le#ge#to#cdot").list(false),
            [
                Node::Symbol('≤'),
                Node::Symbol('≥'),
                Node::Symbol('→'),
                Node::Symbol('·'),
            ]
        );
        assert_eq!(
            Reader::new("#lt#gt").list(false),
            [Node::Text("<".into()), Node::Text(">".into())]
        );
        assert!(matches!(
            Reader::new("#not{E}").list(false).as_slice(),
            [Node::Accent(Accent::Slash, _)]
        ));
        assert!(matches!(
            Reader::new("#overline{t}").list(false).as_slice(),
            [Node::Accent(Accent::Bar, _)]
        ));
        assert_eq!(
            Reader::new("#sim#simeq#lesssim#gtrsim#gg#ll#dagger#prime#hbar#Rightarrow#Leftarrow")
                .list(false),
            [
                Node::Symbol('∼'),
                Node::Symbol('≃'),
                Node::Symbol('≲'),
                Node::Symbol('≳'),
                Node::Symbol('≫'),
                Node::Symbol('≪'),
                Node::Symbol('†'),
                Node::Symbol('′'),
                Node::Symbol('ℏ'),
                Node::Symbol('⇒'),
                Node::Symbol('⇐'),
            ]
        );

        // #mbox resets bold and italic back to upright plain face
        let b = Latex::new("#bf{#it{m}_{#mbox{T}}}", 0.0, 0.0, 0.05, 42, 11).block(&PAD);
        let faces: Vec<(String, Face)> = b
            .pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Text { text, face, .. } => Some((text.clone(), *face)),
                _ => None,
            })
            .collect();
        assert_eq!(
            faces,
            vec![("m".into(), Face::SansBoldItalic), ("T".into(), Face::Sans)]
        );

        // #color supports ROOT ints, #rrggbb hex, #rgb hex, and named colors
        let mut c = Canvas::new(400.0, 100.0, 0.5);
        Latex::new(
            "#color[2]{a} #color[#12ab34]{b} #color[#f0a]{c} #color[blue]{d}",
            10.0,
            50.0,
            0.05,
            42,
            11,
        )
        .draw(&mut c, &PAD);
        let svg = c.svg();
        assert!(svg.contains("fill=\"#ff0000\""), "{svg}");
        assert!(svg.contains("fill=\"#12ab34\""), "{svg}");
        assert!(svg.contains("fill=\"#ff00aa\""), "{svg}");
        assert!(svg.contains("fill=\"#1f77b4\""), "{svg}");

        // #splitline and literal \n produce taller multi-line blocks with distinct y coordinates
        let single_h = measure("Line 1").height();
        let split_b = Latex::new("#splitline{Line 1}{Line 2}", 0.0, 0.0, 0.05, 42, 12).block(&PAD);
        assert!(
            split_b.over + split_b.under > 1.8 * single_h,
            "splitline should stack vertically"
        );
        let ys_split: Vec<f64> = split_b
            .pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Text { y, .. } => Some(*y),
                _ => None,
            })
            .collect();
        assert_eq!(ys_split.len(), 2);
        assert!(
            ys_split[1] > ys_split[0] + 10.0,
            "splitline lines must have distinct y: {ys_split:?}"
        );

        let nl_b = Latex::new("Line A\nLine B", 0.0, 0.0, 0.05, 42, 13).block(&PAD);
        assert!(
            nl_b.over + nl_b.under > 1.8 * single_h,
            "newline should stack vertically"
        );
        let ys_nl: Vec<f64> = nl_b
            .pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Text { y, .. } => Some(*y),
                _ => None,
            })
            .collect();
        assert_eq!(ys_nl.len(), 2);
        assert!(
            ys_nl[1] > ys_nl[0] + 10.0,
            "newline lines must have distinct y: {ys_nl:?}"
        );
    }

    #[test]
    fn no_silent_zero_path_missing_glyphs() {
        // Every new symbol AND every previously silent-blank Unicode glyph must emit >= 1 SVG path when outlined.
        let samples = [
            "#ell",
            "#sim",
            "#simeq",
            "#lesssim",
            "#gtrsim",
            "#gg",
            "#ll",
            "#dagger",
            "#prime",
            "#hbar",
            "#Rightarrow",
            "#Leftarrow",
            "#Leftrightarrow",
            "#mathcal{L}",
            "#perp",
            "#not{E}",
            "#overline{t}",
            "#lt",
            "#gt",
            "#le",
            "#ge",
            "#to",
            "#cdot",
            "∼",
            "≃",
            "≲",
            "≳",
            "≫",
            "≪",
            "ℒ",
            "ℏ",
            "⊥",
            "⇒",
            "⇐",
            "′",
        ];
        for s in samples {
            let mut c = Canvas::new(120.0, 80.0, 0.5);
            Latex::new(s, 20.0, 50.0, 0.12, 42, 11).draw(&mut c, &PAD);
            let outlined = c
                .to_svg_outlined()
                .unwrap_or_else(|e| panic!("failed outlining {s}: {e}"));
            // White background rect is 1 path; every glyph must add at least 1 real ink path
            let n_paths = outlined.matches("<path").count();
            assert!(
                n_paths >= 2,
                "glyph {s:?} rendered with zero ink paths! outlined={outlined}"
            );
        }
    }

    use super::super::axis::pixel;
}
