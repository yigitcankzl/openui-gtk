//! Native TeX math (no GTK): a parser for the common LaTeX math subset and a box layout that
//! follows TeX's rules in simplified form (styles, atom spacing, scripts, fractions,
//! radicals, big operators with limits, stretchy delimiters, matrices and aligned
//! environments, accents). Glyph metrics come from a [`Measure`] (Pango in the widget, a
//! fixed-width stub in the tests), and the result is a flat list of [`Draw`] items that
//! `math.rs` paints with Cairo.
//!
//! Unsupported commands never fail the formula: they become [`Node::Unsupported`] (drawn as
//! red TeX source) and are listed, so the widget can say what it could not typeset.

/// Longest TeX source typeset; longer input falls back to plain source text.
pub const MAX_TEX: usize = 4_000;
/// Deepest nesting of groups.
pub const MAX_DEPTH: usize = 48;
/// Most nodes in one formula.
pub const MAX_NODES: usize = 4_000;

/// TeX atom classes (spacing between neighbours depends on them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
    Inner,
}

/// Fonts a symbol may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    /// Italic letters (math variables).
    Italic,
    /// Upright (digits, operators, function names, `\mathrm`, `\text`).
    Roman,
    Bold,
    Sans,
    Mono,
}

/// Accents above (or below) a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentKind {
    Hat,
    Bar,
    Vec,
    Dot,
    DDot,
    Tilde,
    Underline,
    Arrow,
    LeftArrow,
    LeftRightArrow,
    Acute,
    Grave,
    Breve,
    Check,
    Ring,
    DDDot,
    DDDDot,
    /// `\cancel`: a stroke up to the right through the body (`\bcancel` down, `\xcancel` both,
    /// `\sout` across); adds no height.
    Cancel,
    BCancel,
    XCancel,
    Strike,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Sym {
        text: String,
        class: Class,
        font: Font,
    },
    Group(Vec<Node>),
    Frac {
        num: Vec<Node>,
        den: Vec<Node>,
        bar: bool,
        style: Option<Style>,
        delims: Option<(String, String)>,
    },
    Sqrt {
        index: Option<Vec<Node>>,
        body: Vec<Node>,
    },
    Scripts {
        base: Box<Node>,
        sup: Option<Vec<Node>>,
        sub: Option<Vec<Node>>,
    },
    /// A big operator (`\sum`) or a function name (`\lim`, `\sin`); `limits` puts scripts
    /// above/below in display style.
    BigOp {
        text: String,
        symbol: bool,
        limits: bool,
    },
    Delimited {
        left: String,
        body: Vec<Node>,
        right: String,
    },
    /// A delimiter of fixed size (`\big(`): scale over the normal size.
    SizedDelim {
        text: String,
        scale: f64,
        class: Class,
    },
    Matrix {
        rows: Vec<Vec<Vec<Node>>>,
        align: MatrixAlign,
        left: String,
        right: String,
    },
    Accent {
        kind: AccentKind,
        body: Vec<Node>,
    },
    Boxed(Vec<Node>),
    Color {
        color: String,
        body: Vec<Node>,
    },
    StyleChange(Style),
    /// `\overset`, `\underset`, `\stackrel`, `\overbrace`, `\underbrace`: script-size rows
    /// stacked over and under a base; `brace` draws a horizontal brace between them.
    OverUnder {
        base: Vec<Node>,
        over: Option<Vec<Node>>,
        under: Option<Vec<Node>>,
        brace: Option<Brace>,
        class: Class,
    },
    /// `\xrightarrow[under]{over}` and friends: an arrow as wide as its labels.
    XArrow {
        heads: (bool, bool),
        double: bool,
        over: Vec<Node>,
        under: Option<Vec<Node>>,
    },
    /// `\phantom` (keeps width and height), `\hphantom` (width), `\vphantom` (height): not
    /// drawn; `\smash`: drawn, without height.
    Phantom {
        body: Vec<Node>,
        width: bool,
        height: bool,
        visible: bool,
    },
    /// `\mathrel{..}` and the other class commands: the body spaced as one atom of `class`.
    Atom {
        class: Class,
        body: Vec<Node>,
    },
    /// Horizontal space in em.
    Space(f64),
    Unsupported(String),
}

/// Where a brace of [`Node::OverUnder`] goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brace {
    Over,
    Under,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatrixAlign {
    Center,
    /// `cases`: left aligned columns.
    Left,
    /// `aligned`: right, left, right, left...
    Aligned,
}

/// TeX styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Style {
    Display,
    Text,
    Script,
    ScriptScript,
}

impl Style {
    pub fn scale(self) -> f64 {
        match self {
            Style::Display | Style::Text => 1.0,
            Style::Script => 0.7,
            Style::ScriptScript => 0.5,
        }
    }

    fn sup(self) -> Style {
        match self {
            Style::Display | Style::Text => Style::Script,
            _ => Style::ScriptScript,
        }
    }

    fn frac(self) -> Style {
        match self {
            Style::Display => Style::Text,
            Style::Text => Style::Script,
            _ => Style::ScriptScript,
        }
    }

    fn is_script(self) -> bool {
        self >= Style::Script
    }
}

/// What the parser produced.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub nodes: Vec<Node>,
    /// Commands and environments that are not typeset (shown as source).
    pub unsupported: Vec<String>,
    /// The input could not be typeset at all (too long, too deep); show it as text.
    pub fallback: bool,
}

fn greek(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "omicron" => "ο",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "varrho" => "ϱ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        _ => return None,
    })
}

fn symbol(name: &str) -> Option<(&'static str, Class)> {
    use Class::*;
    Some(match name {
        // Relations
        "le" | "leq" => ("≤", Rel),
        "ge" | "geq" => ("≥", Rel),
        "ne" | "neq" => ("≠", Rel),
        "approx" => ("≈", Rel),
        "equiv" => ("≡", Rel),
        "sim" => ("∼", Rel),
        "simeq" => ("≃", Rel),
        "cong" => ("≅", Rel),
        "propto" => ("∝", Rel),
        "in" => ("∈", Rel),
        "notin" => ("∉", Rel),
        "ni" => ("∋", Rel),
        "subset" => ("⊂", Rel),
        "subseteq" => ("⊆", Rel),
        "supset" => ("⊃", Rel),
        "supseteq" => ("⊇", Rel),
        "to" | "rightarrow" => ("→", Rel),
        "leftarrow" | "gets" => ("←", Rel),
        "leftrightarrow" => ("↔", Rel),
        "Rightarrow" | "implies" => ("⇒", Rel),
        "Leftarrow" => ("⇐", Rel),
        "Leftrightarrow" | "iff" => ("⇔", Rel),
        "mapsto" => ("↦", Rel),
        "longrightarrow" => ("⟶", Rel),
        "Longrightarrow" => ("⟹", Rel),
        "uparrow" => ("↑", Rel),
        "downarrow" => ("↓", Rel),
        "ll" => ("≪", Rel),
        "gg" => ("≫", Rel),
        "parallel" => ("∥", Rel),
        "perp" => ("⊥", Rel),
        "mid" => ("∣", Rel),
        "vdash" => ("⊢", Rel),
        "models" => ("⊨", Rel),
        "coloneqq" => ("≔", Rel),
        // Binary operators
        "pm" => ("±", Bin),
        "mp" => ("∓", Bin),
        "times" => ("×", Bin),
        "div" => ("÷", Bin),
        "cdot" => ("·", Bin),
        "ast" => ("∗", Bin),
        "star" => ("⋆", Bin),
        "circ" => ("∘", Bin),
        "bullet" => ("∙", Bin),
        "cup" => ("∪", Bin),
        "cap" => ("∩", Bin),
        "wedge" | "land" => ("∧", Bin),
        "vee" | "lor" => ("∨", Bin),
        "oplus" => ("⊕", Bin),
        "ominus" => ("⊖", Bin),
        "otimes" => ("⊗", Bin),
        "setminus" => ("∖", Bin),
        // Ordinary symbols
        "infty" => ("∞", Ord),
        "partial" => ("∂", Ord),
        "nabla" => ("∇", Ord),
        "forall" => ("∀", Ord),
        "exists" => ("∃", Ord),
        "nexists" => ("∄", Ord),
        "emptyset" | "varnothing" => ("∅", Ord),
        "hbar" => ("ℏ", Ord),
        "ell" => ("ℓ", Ord),
        "Re" => ("ℜ", Ord),
        "Im" => ("ℑ", Ord),
        "aleph" => ("ℵ", Ord),
        "angle" => ("∠", Ord),
        "triangle" => ("△", Ord),
        "degree" => ("°", Ord),
        "prime" => ("′", Ord),
        "neg" | "lnot" => ("¬", Ord),
        "therefore" => ("∴", Rel),
        "because" => ("∵", Rel),
        "dots" | "ldots" => ("…", Inner),
        "cdots" => ("⋯", Inner),
        "vdots" => ("⋮", Ord),
        "ddots" => ("⋱", Ord),
        "%" => ("%", Ord),
        "$" => ("$", Ord),
        "#" => ("#", Ord),
        "&" => ("&", Ord),
        "_" => ("_", Ord),
        "backslash" => ("∖", Ord),
        "checkmark" => ("✓", Ord),
        // Delimiters
        "{" | "lbrace" => ("{", Open),
        "}" | "rbrace" => ("}", Close),
        "langle" => ("⟨", Open),
        "rangle" => ("⟩", Close),
        "lfloor" => ("⌊", Open),
        "rfloor" => ("⌋", Close),
        "lceil" => ("⌈", Open),
        "rceil" => ("⌉", Close),
        "|" | "Vert" => ("‖", Ord),
        "vert" => ("|", Ord),
        "lvert" => ("|", Open),
        "rvert" => ("|", Close),
        "lVert" => ("‖", Open),
        "rVert" => ("‖", Close),
        _ => return None,
    })
}

/// `\sum`-like operators: (symbol, limits in display style).
fn big_op(name: &str) -> Option<(&'static str, bool)> {
    Some(match name {
        "sum" => ("∑", true),
        "prod" => ("∏", true),
        "coprod" => ("∐", true),
        "int" => ("∫", false),
        "iint" => ("∬", false),
        "iiint" => ("∭", false),
        "oint" => ("∮", false),
        "bigcup" => ("⋃", true),
        "bigcap" => ("⋂", true),
        "bigoplus" => ("⨁", true),
        "bigotimes" => ("⨂", true),
        "bigvee" => ("⋁", true),
        "bigwedge" => ("⋀", true),
        "bigodot" => ("⨀", true),
        "bigsqcup" => ("⨆", true),
        "biguplus" => ("⨄", true),
        "intop" => ("∫", false),
        "oiint" => ("∯", false),
        "oiiint" => ("∰", false),
        _ => return None,
    })
}

/// Function names set upright: (name, limits in display style).
fn function(name: &str) -> Option<bool> {
    Some(match name {
        "lim" | "limsup" | "liminf" | "max" | "min" | "sup" | "inf" | "det" | "gcd" | "Pr" | "argmax" | "argmin"
        | "plim" | "injlim" | "projlim" => true,
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan" | "sinh" | "cosh" | "tanh"
        | "coth" | "log" | "ln" | "lg" | "exp" | "deg" | "dim" | "ker" | "arg" | "hom" | "mod" | "bmod" | "arcctg"
        | "arctg" | "cosec" | "cotg" | "ctg" | "cth" | "sh" | "ch" | "th" | "tg" => false,
        _ => return None,
    })
}

/// The rest of KaTeX's math symbol table (generated, see `math_symbols.rs`).
fn katex_symbol(name: &str) -> Option<(&'static str, Class)> {
    let table = super::math_symbols::SYMBOLS;
    table.binary_search_by(|(n, _, _)| (*n).cmp(name)).ok().map(|i| (table[i].1, table[i].2))
}

/// `\not` before a relation: the negated character where Unicode has one, else a combining
/// long solidus (U+0338) over it.
fn negate(text: &str) -> String {
    match text {
        "=" => "≠",
        "∈" => "∉",
        "<" => "≮",
        ">" => "≯",
        "≤" => "≰",
        "≥" => "≱",
        "≡" => "≢",
        "∼" => "≁",
        "≈" => "≉",
        "≅" => "≇",
        "≃" => "≄",
        "⊂" => "⊄",
        "⊃" => "⊅",
        "⊆" => "⊈",
        "⊇" => "⊉",
        "∣" | "|" => "∤",
        "∥" => "∦",
        "∋" => "∌",
        "∃" => "∄",
        "≺" => "⊀",
        "≻" => "⊁",
        "⊢" => "⊬",
        "⊨" => "⊭",
        other => return format!("{other}\u{338}"),
    }
    .to_string()
}

fn fraktur(c: char) -> char {
    match c {
        'C' => 'ℭ',
        'H' => 'ℌ',
        'I' => 'ℑ',
        'R' => 'ℜ',
        'Z' => 'ℨ',
        'A'..='Z' => char::from_u32(0x1D504 + (c as u32 - 'A' as u32)).unwrap_or(c),
        'a'..='z' => char::from_u32(0x1D51E + (c as u32 - 'a' as u32)).unwrap_or(c),
        _ => c,
    }
}

/// Maps the characters of every symbol in `nodes` (for `\mathfrak`, `\cal`...).
fn remap(nodes: Vec<Node>, f: fn(char) -> char) -> Vec<Node> {
    nodes
        .into_iter()
        .map(|n| match n {
            Node::Sym { text, class, .. } => {
                Node::Sym { text: text.chars().map(f).collect(), class, font: Font::Roman }
            }
            Node::Group(v) => Node::Group(remap(v, f)),
            Node::Scripts { base, sup, sub } => {
                Node::Scripts { base: Box::new(remap(vec![*base], f).remove(0)), sup, sub }
            }
            other => other,
        })
        .collect()
}

fn delim_text(t: &str) -> Option<&'static str> {
    Some(match t {
        "(" => "(",
        ")" => ")",
        "[" => "[",
        "]" => "]",
        "|" | "\\vert" | "\\lvert" | "\\rvert" => "|",
        "\\|" | "\\Vert" | "\\lVert" | "\\rVert" => "‖",
        "\\{" | "\\lbrace" => "{",
        "\\}" | "\\rbrace" => "}",
        "\\langle" | "<" => "⟨",
        "\\rangle" | ">" => "⟩",
        "\\lparen" => "(",
        "\\rparen" => ")",
        "\\lbrack" => "[",
        "\\rbrack" => "]",
        "\\lang" => "⟨",
        "\\rang" => "⟩",
        "\\llbracket" => "⟦",
        "\\rrbracket" => "⟧",
        "\\lgroup" => "⟮",
        "\\rgroup" => "⟯",
        "\\uparrow" => "↑",
        "\\downarrow" => "↓",
        "\\updownarrow" => "↕",
        "\\Uparrow" => "⇑",
        "\\Downarrow" => "⇓",
        "\\Updownarrow" => "⇕",
        "\\backslash" => "\\",
        "\\lfloor" => "⌊",
        "\\rfloor" => "⌋",
        "\\lceil" => "⌈",
        "\\rceil" => "⌉",
        "." => "",
        "/" => "/",
        _ => return None,
    })
}

fn double_struck(c: char) -> char {
    match c {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        'A'..='Z' => char::from_u32(0x1D538 + (c as u32 - 'A' as u32)).unwrap_or(c),
        'a'..='z' => char::from_u32(0x1D552 + (c as u32 - 'a' as u32)).unwrap_or(c),
        _ => c,
    }
}

fn script_letter(c: char) -> char {
    match c {
        'B' => 'ℬ',
        'E' => 'ℰ',
        'F' => 'ℱ',
        'H' => 'ℋ',
        'I' => 'ℐ',
        'L' => 'ℒ',
        'M' => 'ℳ',
        'R' => 'ℛ',
        'A'..='Z' => char::from_u32(0x1D49C + (c as u32 - 'A' as u32)).unwrap_or(c),
        _ => c,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stop {
    Eof,
    Brace,
    Right,
    Cell,
    Bracket,
}

struct Parser {
    s: Vec<char>,
    i: usize,
    depth: usize,
    nodes: usize,
    unsupported: Vec<String>,
    too_big: bool,
}

/// Parses TeX math source.
pub fn parse(tex: &str) -> Parsed {
    if tex.len() > MAX_TEX {
        return Parsed { nodes: Vec::new(), unsupported: Vec::new(), fallback: true };
    }
    let mut p = Parser { s: tex.chars().collect(), i: 0, depth: 0, nodes: 0, unsupported: Vec::new(), too_big: false };
    let nodes = p.seq(Stop::Eof);
    let fallback = p.too_big;
    let mut unsupported = p.unsupported;
    unsupported.dedup();
    Parsed { nodes, unsupported, fallback }
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.i += 1;
            } else if c == '%' {
                while let Some(c) = self.peek() {
                    self.i += 1;
                    if c == '\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    /// Reads `\name` (letters) or `\x` (one symbol); the backslash is at `self.i`.
    fn command(&mut self) -> String {
        self.i += 1;
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        if self.i == start && self.peek().is_some() {
            self.i += 1;
        }
        self.s[start..self.i].iter().collect()
    }

    fn peek_command(&self) -> Option<String> {
        if self.peek() != Some('\\') {
            return None;
        }
        let mut j = self.i + 1;
        let start = j;
        while self.s.get(j).is_some_and(|c| c.is_ascii_alphabetic()) {
            j += 1;
        }
        if j == start && j < self.s.len() {
            j += 1;
        }
        Some(self.s[start..j].iter().collect())
    }

    fn count(&mut self) -> bool {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            self.too_big = true;
        }
        !self.too_big
    }

    /// A sequence of atoms with their scripts until `stop`.
    fn seq(&mut self, stop: Stop) -> Vec<Node> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.too_big = true;
            self.depth -= 1;
            return Vec::new();
        }
        let mut out: Vec<Node> = Vec::new();
        loop {
            self.skip_ws();
            if self.too_big {
                break;
            }
            let Some(c) = self.peek() else { break };
            match (c, stop) {
                ('}', Stop::Brace) => {
                    self.i += 1;
                    break;
                }
                ('}', _) => {
                    self.i += 1; // stray close brace: ignored
                    continue;
                }
                (']', Stop::Bracket) => {
                    self.i += 1;
                    break;
                }
                ('&', Stop::Cell) => break,
                ('&', _) => {
                    self.i += 1;
                    continue;
                }
                _ => {}
            }
            if let Some(cmd) = self.peek_command() {
                match (cmd.as_str(), stop) {
                    ("right", Stop::Right) | ("\\", Stop::Cell) | ("end", Stop::Cell) | ("cr", Stop::Cell) => break,
                    ("right", _) | ("end", _) => {
                        // Unbalanced: skip it and its argument.
                        self.command();
                        let _ = self.arg_text();
                        continue;
                    }
                    ("over" | "choose" | "atop", _) => {
                        self.command();
                        let num = std::mem::take(&mut out);
                        let den = self.seq(stop);
                        let bar = cmd != "choose" && cmd != "atop";
                        let delims = (cmd == "choose").then(|| ("(".to_string(), ")".to_string()));
                        out.push(Node::Frac { num, den, bar, style: None, delims });
                        if stop == Stop::Brace {
                            self.depth -= 1;
                            return out;
                        }
                        break;
                    }
                    _ => {}
                }
            }
            let Some(atom) = self.atom() else { continue };
            if !self.count() {
                break;
            }
            let atom = self.scripts(atom);
            out.push(atom);
        }
        self.depth -= 1;
        out
    }

    /// Attaches `^`, `_` and primes following `base`.
    fn scripts(&mut self, base: Node) -> Node {
        let mut sup: Option<Vec<Node>> = None;
        let mut sub: Option<Vec<Node>> = None;
        let mut base = base;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('^') if sup.is_none() => {
                    self.i += 1;
                    sup = Some(self.arg());
                }
                Some('_') if sub.is_none() => {
                    self.i += 1;
                    sub = Some(self.arg());
                }
                Some('\'') => {
                    self.i += 1;
                    let p = Node::Sym { text: "′".into(), class: Class::Ord, font: Font::Roman };
                    sup.get_or_insert_with(Vec::new).insert(0, p);
                }
                _ => {
                    if let Some(c) = self.peek_command()
                        && (c == "limits" || c == "nolimits")
                    {
                        self.command();
                        if let Node::BigOp { limits, .. } = &mut base {
                            *limits = c == "limits";
                        }
                        continue;
                    }
                    break;
                }
            }
        }
        if sup.is_none() && sub.is_none() { base } else { Node::Scripts { base: Box::new(base), sup, sub } }
    }

    /// One argument: a braced group or a single token.
    fn arg(&mut self) -> Vec<Node> {
        self.skip_ws();
        match self.peek() {
            Some('{') => {
                self.i += 1;
                self.seq(Stop::Brace)
            }
            Some(_) => self.atom().map(|a| vec![a]).unwrap_or_default(),
            None => Vec::new(),
        }
    }

    /// A raw braced argument as text (`\text{...}`, `\begin{name}`, `\color{red}`).
    fn arg_text(&mut self) -> String {
        self.skip_ws();
        if self.peek() != Some('{') {
            return match self.peek() {
                Some(c) => {
                    self.i += 1;
                    c.to_string()
                }
                None => String::new(),
            };
        }
        self.i += 1;
        let mut depth = 1;
        let mut out = String::new();
        while let Some(c) = self.peek() {
            self.i += 1;
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                '\\' => {
                    // Escaped characters inside text.
                    if let Some(n) = self.peek()
                        && "{}%$&#_ ".contains(n)
                    {
                        self.i += 1;
                        out.push(n);
                        continue;
                    }
                }
                _ => {}
            }
            out.push(c);
        }
        out
    }

    fn optional_arg(&mut self) -> Option<Vec<Node>> {
        self.skip_ws();
        if self.peek() == Some('[') {
            self.i += 1;
            Some(self.seq(Stop::Bracket))
        } else {
            None
        }
    }

    /// A delimiter token after `\left`, `\right`, `\big`...
    fn delimiter(&mut self) -> String {
        self.skip_ws();
        let tok = match self.peek() {
            Some('\\') => format!("\\{}", self.command()),
            Some(c) => {
                self.i += 1;
                c.to_string()
            }
            None => ".".into(),
        };
        match delim_text(&tok) {
            Some(t) => t.to_string(),
            None => {
                self.unsupported.push(tok);
                String::new()
            }
        }
    }

    fn atom(&mut self) -> Option<Node> {
        let c = self.peek()?;
        match c {
            '{' => {
                self.i += 1;
                Some(Node::Group(self.seq(Stop::Brace)))
            }
            '\\' => {
                let name = self.command();
                Some(self.command_node(&name))
            }
            '^' | '_' => {
                // A script with no base: attach to an empty group.
                Some(Node::Group(Vec::new()))
            }
            '~' => {
                self.i += 1;
                Some(Node::Space(0.33))
            }
            _ => {
                self.i += 1;
                Some(char_node(c))
            }
        }
    }

    fn command_node(&mut self, name: &str) -> Node {
        if let Some(g) = greek(name) {
            let upper = name.chars().next().is_some_and(|c| c.is_ascii_uppercase());
            return Node::Sym {
                text: g.into(),
                class: Class::Ord,
                font: if upper { Font::Roman } else { Font::Italic },
            };
        }
        if let Some((t, class)) = symbol(name).or_else(|| katex_symbol(name)) {
            return Node::Sym { text: t.into(), class, font: Font::Roman };
        }
        if let Some((t, limits)) = big_op(name) {
            return Node::BigOp { text: t.into(), symbol: true, limits };
        }
        if let Some(limits) = function(name) {
            let text = match name {
                "argmax" => "arg max",
                "argmin" => "arg min",
                "limsup" => "lim sup",
                "liminf" => "lim inf",
                "bmod" => "mod",
                "injlim" => "inj lim",
                "projlim" => "proj lim",
                n => n,
            };
            return Node::BigOp { text: text.into(), symbol: false, limits };
        }
        match name {
            "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "dbinom" | "tbinom" => {
                let num = self.arg();
                let den = self.arg();
                let style = match name {
                    "dfrac" | "cfrac" | "dbinom" => Some(Style::Display),
                    "tfrac" | "tbinom" => Some(Style::Text),
                    _ => None,
                };
                let binom = name.contains("binom");
                Node::Frac { num, den, bar: !binom, style, delims: binom.then(|| ("(".into(), ")".into())) }
            }
            "sqrt" => {
                let index = self.optional_arg();
                Node::Sqrt { index, body: self.arg() }
            }
            "left" => {
                let left = self.delimiter();
                let body = self.seq(Stop::Right);
                let right = if self.peek_command().as_deref() == Some("right") {
                    self.command();
                    self.delimiter()
                } else {
                    String::new()
                };
                Node::Delimited { left, body, right }
            }
            "middle" => {
                let d = self.delimiter();
                Node::Sym { text: d, class: Class::Rel, font: Font::Roman }
            }
            "big" | "Big" | "bigg" | "Bigg" | "bigl" | "Bigl" | "biggl" | "Biggl" | "bigr" | "Bigr" | "biggr"
            | "Biggr" | "bigm" | "Bigm" => {
                let scale = match name.trim_end_matches(['l', 'r', 'm']) {
                    "big" => 1.2,
                    "Big" => 1.6,
                    "bigg" => 2.0,
                    _ => 2.4,
                };
                let class = if name.ends_with('l') {
                    Class::Open
                } else if name.ends_with('r') {
                    Class::Close
                } else {
                    Class::Ord
                };
                Node::SizedDelim { text: self.delimiter(), scale, class }
            }
            "operatornamewithlimits" => Node::BigOp { text: self.arg_text(), symbol: false, limits: true },
            "text" | "textrm" | "mathrm" | "textup" | "operatorname" | "mbox" | "textnormal" | "hbox" => {
                let star = name == "operatorname" && self.peek() == Some('*');
                if star {
                    self.i += 1;
                }
                let mut t = self.arg_text();
                if name == "operatorname" {
                    // Spacing commands inside the name (`arg\,max`).
                    for (cmd, sp) in [("\\,", " "), ("\\;", " "), ("\\:", " "), ("\\!", ""), ("\\quad", " ")] {
                        t = t.replace(cmd, sp);
                    }
                    Node::BigOp { text: t, symbol: false, limits: star }
                } else if name == "mathrm" {
                    Node::Group(
                        t.chars()
                            .filter(|c| !c.is_whitespace())
                            .map(|c| Node::Sym { text: c.into(), class: Class::Ord, font: Font::Roman })
                            .collect(),
                    )
                } else {
                    Node::Sym { text: t, class: Class::Ord, font: Font::Roman }
                }
            }
            "textbf" | "mathbf" | "boldsymbol" | "bm" | "bold" | "pmb" => {
                let body = self.arg();
                Node::Group(restyle(body, Font::Bold))
            }
            "mathit" | "textit" | "emph" | "mathnormal" => Node::Group(restyle(self.arg(), Font::Italic)),
            "mathsf" | "textsf" | "mathsfit" => Node::Group(restyle(self.arg(), Font::Sans)),
            "mathfrak" | "frak" => Node::Group(remap(self.arg(), fraktur)),
            // Old-style switches: the rest of the group.
            "rm" => Node::Group(restyle(self.seq_rest(), Font::Roman)),
            "bf" => Node::Group(restyle(self.seq_rest(), Font::Bold)),
            "it" => Node::Group(restyle(self.seq_rest(), Font::Italic)),
            "sf" => Node::Group(restyle(self.seq_rest(), Font::Sans)),
            "tt" => Node::Group(restyle(self.seq_rest(), Font::Mono)),
            "cal" => Node::Group(remap(self.seq_rest(), script_letter)),
            "not" => {
                self.skip_ws();
                match self.atom() {
                    Some(Node::Sym { text, font, .. }) => Node::Sym { text: negate(&text), class: Class::Rel, font },
                    Some(other) => Node::Group(vec![
                        Node::Sym { text: "\u{338}".into(), class: Class::Ord, font: Font::Roman },
                        other,
                    ]),
                    None => Node::Sym { text: "/".into(), class: Class::Rel, font: Font::Roman },
                }
            }
            "mathbin" | "mathrel" | "mathop" | "mathord" | "mathopen" | "mathclose" | "mathpunct" | "mathinner" => {
                let class = match name {
                    "mathbin" => Class::Bin,
                    "mathrel" => Class::Rel,
                    "mathop" => Class::Op,
                    "mathopen" => Class::Open,
                    "mathclose" => Class::Close,
                    "mathpunct" => Class::Punct,
                    "mathinner" => Class::Inner,
                    _ => Class::Ord,
                };
                Node::Atom { class, body: self.arg() }
            }
            "overset" | "underset" | "stackrel" => {
                let script = self.arg();
                let base = self.arg();
                let class = if name == "stackrel" { Class::Rel } else { atom_class(&base) };
                let (over, under) = if name == "underset" { (None, Some(script)) } else { (Some(script), None) };
                Node::OverUnder { base, over, under, brace: None, class }
            }
            "overbrace" | "underbrace" => {
                let base = self.arg();
                let over = name == "overbrace";
                // KaTeX: the script on the brace's side is its label.
                self.skip_ws();
                let label = if self.peek() == Some(if over { '^' } else { '_' }) {
                    self.i += 1;
                    Some(self.arg())
                } else {
                    None
                };
                let (o, u) = if over { (label, None) } else { (None, label) };
                Node::OverUnder {
                    base,
                    over: o,
                    under: u,
                    brace: Some(if over { Brace::Over } else { Brace::Under }),
                    class: Class::Ord,
                }
            }
            "xrightarrow" | "xleftarrow" | "xleftrightarrow" | "xRightarrow" | "xLeftarrow" | "xLeftrightarrow"
            | "xlongequal" | "xmapsto" => {
                let under = self.optional_arg();
                let over = self.arg();
                let heads = match name {
                    "xleftarrow" | "xLeftarrow" => (true, false),
                    "xleftrightarrow" | "xLeftrightarrow" => (true, true),
                    "xlongequal" => (false, false),
                    _ => (false, true),
                };
                let double = name.starts_with("xL") || name.starts_with("xR") || name == "xlongequal";
                Node::XArrow { heads, double, over, under }
            }
            "phantom" | "hphantom" | "vphantom" => {
                let body = self.arg();
                Node::Phantom { body, width: name != "vphantom", height: name != "hphantom", visible: false }
            }
            "colon" => Node::Sym { text: ":".into(), class: Class::Punct, font: Font::Roman },
            "Alpha" | "Beta" | "Epsilon" | "Zeta" | "Eta" | "Iota" | "Kappa" | "Mu" | "Nu" | "Omicron" | "Rho"
            | "Tau" | "Chi" => {
                let latin = match name {
                    "Alpha" => "A",
                    "Beta" => "B",
                    "Epsilon" => "E",
                    "Zeta" => "Z",
                    "Eta" => "H",
                    "Iota" => "I",
                    "Kappa" => "K",
                    "Mu" => "M",
                    "Nu" => "N",
                    "Omicron" => "O",
                    "Rho" => "P",
                    "Tau" => "T",
                    _ => "X",
                };
                Node::Sym { text: latin.into(), class: Class::Ord, font: Font::Roman }
            }
            n if n.starts_with("var")
                && n[3..].starts_with(|c: char| c.is_ascii_uppercase())
                && greek(&n[3..]).is_some() =>
            {
                // \varGamma: the italic capital.
                Node::Sym { text: greek(&n[3..]).unwrap_or_default().into(), class: Class::Ord, font: Font::Italic }
            }
            "imath" | "jmath" => Node::Sym {
                text: if name == "imath" { "ı" } else { "ȷ" }.into(),
                class: Class::Ord,
                font: Font::Italic,
            },
            "N" | "natnums" | "R" | "Reals" | "reals" | "Z" | "Complex" | "cnums" => {
                let t = match name {
                    "N" | "natnums" => "ℕ",
                    "Z" => "ℤ",
                    "Complex" | "cnums" => "ℂ",
                    _ => "ℝ",
                };
                Node::Sym { text: t.into(), class: Class::Ord, font: Font::Roman }
            }
            "lparen" | "lbrack" | "lang" | "lBrace" | "llbracket" | "lgroup" | "lmoustache" | "ulcorner"
            | "llcorner" => {
                let t = match name {
                    "lparen" => "(",
                    "lbrack" => "[",
                    "lang" => "⟨",
                    "lBrace" => "⦃",
                    "llbracket" => "⟦",
                    "lgroup" => "⟮",
                    "lmoustache" => "⎰",
                    "ulcorner" => "┌",
                    _ => "└",
                };
                Node::Sym { text: t.into(), class: Class::Open, font: Font::Roman }
            }
            "rparen" | "rbrack" | "rang" | "rBrace" | "rrbracket" | "rgroup" | "rmoustache" | "urcorner"
            | "lrcorner" => {
                let t = match name {
                    "rparen" => ")",
                    "rbrack" => "]",
                    "rang" => "⟩",
                    "rBrace" => "⦄",
                    "rrbracket" => "⟧",
                    "rgroup" => "⟯",
                    "rmoustache" => "⎱",
                    "urcorner" => "┐",
                    _ => "┘",
                };
                Node::Sym { text: t.into(), class: Class::Close, font: Font::Roman }
            }
            "coloneqq" | "colonequals" => Node::Sym { text: "≔".into(), class: Class::Rel, font: Font::Roman },
            "eqqcolon" | "equalscolon" => Node::Sym { text: "≕".into(), class: Class::Rel, font: Font::Roman },
            "coloncolon" | "dblcolon" => Node::Sym { text: "∷".into(), class: Class::Rel, font: Font::Roman },
            "vcentcolon" | "ratio" | "ordinarycolon" => {
                Node::Sym { text: ":".into(), class: Class::Rel, font: Font::Roman }
            }
            "notni" => Node::Sym { text: "∌".into(), class: Class::Rel, font: Font::Roman },
            "copyright" | "textcopyright" => Node::Sym { text: "©".into(), class: Class::Ord, font: Font::Roman },
            "textregistered" => Node::Sym { text: "®".into(), class: Class::Ord, font: Font::Roman },
            "lq" | "rq" => {
                Node::Sym {
                    text: if name == "lq" { "‘" } else { "’" }.into(), class: Class::Ord, font: Font::Roman
                }
            }
            "TeX" | "LaTeX" | "KaTeX" => Node::Sym { text: name.into(), class: Class::Ord, font: Font::Roman },
            "smallint" => Node::Sym { text: "∫".into(), class: Class::Op, font: Font::Roman },
            "textcircled" => {
                let t = self.arg_text();
                Node::Sym { text: format!("{t}\u{20dd}"), class: Class::Ord, font: Font::Roman }
            }
            "textmd" => Node::Sym { text: self.arg_text(), class: Class::Ord, font: Font::Roman },
            "enspace" | "enskip" => Node::Space(0.5),
            "space" | "nobreakspace" => Node::Space(0.33),
            "negmedspace" => Node::Space(-4.0 / 18.0),
            "negthickspace" => Node::Space(-5.0 / 18.0),
            "relax" | "nobreak" | "allowbreak" => Node::Group(Vec::new()),
            "mathstrut" => Node::Phantom { body: vec![char_node('(')], width: false, height: true, visible: false },
            "smash" => Node::Phantom { body: self.arg(), width: true, height: false, visible: true },
            "red" | "blue" | "green" | "gray" | "orange" | "pink" | "purple" => {
                // KaTeX's color macros.
                let color = match name {
                    "red" => "#df0030",
                    "blue" => "#6495ed",
                    "green" => "#28ae7b",
                    "orange" => "#ffa500",
                    "pink" => "#ff00af",
                    "purple" => "#9d38bd",
                    _ => "gray",
                };
                Node::Color { color: color.into(), body: self.arg() }
            }
            "bra" | "ket" | "braket" | "set" | "Bra" | "Ket" | "Braket" | "Set" => {
                let body = self.arg();
                let (l, r) = match name.to_ascii_lowercase().as_str() {
                    "bra" => ("⟨", "|"),
                    "ket" => ("|", "⟩"),
                    "braket" => ("⟨", "⟩"),
                    _ => ("{", "}"),
                };
                if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                    Node::Delimited { left: l.into(), body, right: r.into() }
                } else {
                    let mut v = vec![Node::Sym { text: l.into(), class: Class::Open, font: Font::Roman }];
                    v.extend(body);
                    v.push(Node::Sym { text: r.into(), class: Class::Close, font: Font::Roman });
                    Node::Atom { class: Class::Inner, body: v }
                }
            }
            "substack" => {
                // Rows split at \\ (parsed as zero spaces), centered, for limits.
                let body = self.arg();
                let mut rows: Vec<Vec<Vec<Node>>> = vec![vec![Vec::new()]];
                for n in body {
                    if n == Node::Space(0.0) {
                        rows.push(vec![Vec::new()]);
                    } else if let Some(cell) = rows.last_mut().and_then(|r| r.last_mut()) {
                        cell.push(n);
                    }
                }
                Node::Matrix { rows, align: MatrixAlign::Center, left: String::new(), right: String::new() }
            }
            "cancel" | "bcancel" | "xcancel" | "sout" => {
                let kind = match name {
                    "cancel" => AccentKind::Cancel,
                    "bcancel" => AccentKind::BCancel,
                    "xcancel" => AccentKind::XCancel,
                    _ => AccentKind::Strike,
                };
                Node::Accent { kind, body: self.arg() }
            }
            "href" | "url" | "includegraphics" | "htmlClass" | "htmlId" | "htmlStyle" | "htmlData" => {
                // Upstream renders with trust: false, so KaTeX shows only the red command name and
                // drops its arguments; the same here (a link or image is never followed).
                let _ = self.optional_arg();
                let _ = self.arg_text();
                if !matches!(name, "url" | "includegraphics") {
                    let _ = self.arg_text();
                }
                self.unsupported.push(format!("\\{name}"));
                Node::Unsupported(format!("\\{name}"))
            }
            "dotsb" | "dotsm" | "dotsi" | "dotsx" => {
                Node::Sym { text: "⋯".into(), class: Class::Inner, font: Font::Roman }
            }
            "dotsc" | "dotso" | "mathellipsis" => {
                Node::Sym { text: "…".into(), class: Class::Inner, font: Font::Roman }
            }
            "lt" => Node::Sym { text: "<".into(), class: Class::Rel, font: Font::Roman },
            "gt" => Node::Sym { text: ">".into(), class: Class::Rel, font: Font::Roman },
            "ldotp" => Node::Sym { text: ".".into(), class: Class::Punct, font: Font::Roman },
            "cdotp" => Node::Sym { text: "·".into(), class: Class::Punct, font: Font::Roman },
            "mathtt" | "texttt" => Node::Group(restyle(self.arg(), Font::Mono)),
            "mathbb" | "Bbb" => {
                let t: String = self.arg_text().chars().map(double_struck).collect();
                Node::Sym { text: t, class: Class::Ord, font: Font::Roman }
            }
            "mathcal" | "mathscr" => {
                let t: String = self.arg_text().chars().map(script_letter).collect();
                Node::Sym { text: t, class: Class::Ord, font: Font::Roman }
            }
            "hat" | "widehat" => Node::Accent { kind: AccentKind::Hat, body: self.arg() },
            "bar" | "overline" => Node::Accent { kind: AccentKind::Bar, body: self.arg() },
            "vec" => Node::Accent { kind: AccentKind::Vec, body: self.arg() },
            "overrightarrow" => Node::Accent { kind: AccentKind::Arrow, body: self.arg() },
            "overleftarrow" => Node::Accent { kind: AccentKind::LeftArrow, body: self.arg() },
            "overleftrightarrow" => Node::Accent { kind: AccentKind::LeftRightArrow, body: self.arg() },
            "acute" => Node::Accent { kind: AccentKind::Acute, body: self.arg() },
            "grave" => Node::Accent { kind: AccentKind::Grave, body: self.arg() },
            "breve" => Node::Accent { kind: AccentKind::Breve, body: self.arg() },
            "check" | "widecheck" => Node::Accent { kind: AccentKind::Check, body: self.arg() },
            "mathring" => Node::Accent { kind: AccentKind::Ring, body: self.arg() },
            "dddot" => Node::Accent { kind: AccentKind::DDDot, body: self.arg() },
            "ddddot" => Node::Accent { kind: AccentKind::DDDDot, body: self.arg() },
            "dot" => Node::Accent { kind: AccentKind::Dot, body: self.arg() },
            "ddot" => Node::Accent { kind: AccentKind::DDot, body: self.arg() },
            "tilde" | "widetilde" => Node::Accent { kind: AccentKind::Tilde, body: self.arg() },
            "underline" | "underbar" => Node::Accent { kind: AccentKind::Underline, body: self.arg() },
            "boxed" | "fbox" => Node::Boxed(self.arg()),
            "color" => {
                let color = self.arg_text();
                // Colors the rest of the current group.
                let body = self.seq_rest();
                Node::Color { color, body }
            }
            "textcolor" => {
                let color = self.arg_text();
                Node::Color { color, body: self.arg() }
            }
            "displaystyle" => Node::StyleChange(Style::Display),
            "textstyle" => Node::StyleChange(Style::Text),
            "scriptstyle" => Node::StyleChange(Style::Script),
            "scriptscriptstyle" => Node::StyleChange(Style::ScriptScript),
            "," | "thinspace" => Node::Space(3.0 / 18.0),
            ":" | ">" | "medspace" => Node::Space(4.0 / 18.0),
            ";" | "thickspace" => Node::Space(5.0 / 18.0),
            "!" | "negthinspace" => Node::Space(-3.0 / 18.0),
            " " => Node::Space(0.33),
            "quad" => Node::Space(1.0),
            "qquad" => Node::Space(2.0),
            "\\" | "newline" | "cr" => Node::Space(0.0),
            "limits" | "nolimits" | "nonumber" | "notag" | "label" => {
                if name == "label" {
                    let _ = self.arg_text();
                }
                Node::Group(Vec::new())
            }
            "pmod" => {
                let body = self.arg();
                let mut v =
                    vec![Node::Space(0.5), Node::Sym { text: "(".into(), class: Class::Open, font: Font::Roman }];
                v.push(Node::BigOp { text: "mod".into(), symbol: false, limits: false });
                v.extend(body);
                v.push(Node::Sym { text: ")".into(), class: Class::Close, font: Font::Roman });
                Node::Group(v)
            }
            "begin" => self.environment(),
            other => {
                self.unsupported.push(format!("\\{other}"));
                Node::Unsupported(format!("\\{other}"))
            }
        }
    }

    /// The rest of the current group (for `\color`).
    fn seq_rest(&mut self) -> Vec<Node> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None | Some('}') | Some('&') => break,
                _ => {}
            }
            if matches!(self.peek_command().as_deref(), Some("right" | "\\" | "end")) {
                break;
            }
            let Some(a) = self.atom() else { break };
            if !self.count() {
                break;
            }
            out.push(self.scripts(a));
        }
        out
    }

    fn environment(&mut self) -> Node {
        let name = self.arg_text();
        if name == "array" {
            let _ = self.arg_text(); // column spec: columns are centered
        }
        let mut known = true;
        let (align, left, right) = match name.trim_end_matches('*') {
            "matrix" | "array" | "smallmatrix" | "gathered" => (MatrixAlign::Center, "", ""),
            "pmatrix" => (MatrixAlign::Center, "(", ")"),
            "bmatrix" => (MatrixAlign::Center, "[", "]"),
            "Bmatrix" => (MatrixAlign::Center, "{", "}"),
            "vmatrix" => (MatrixAlign::Center, "|", "|"),
            "Vmatrix" => (MatrixAlign::Center, "‖", "‖"),
            "cases" => (MatrixAlign::Left, "{", ""),
            "aligned" | "align" | "split" | "alignat" | "eqnarray" => (MatrixAlign::Aligned, "", ""),
            _ => {
                self.unsupported.push(format!("\\begin{{{name}}}"));
                known = false;
                (MatrixAlign::Center, "", "")
            }
        };
        let mut rows: Vec<Vec<Vec<Node>>> = vec![Vec::new()];
        loop {
            let cell = self.seq(Stop::Cell);
            rows.last_mut().expect("row").push(cell);
            self.skip_ws();
            match self.peek() {
                Some('&') => {
                    self.i += 1;
                }
                Some('\\') => match self.command().as_str() {
                    "\\" | "cr" => {
                        let _ = self.optional_arg(); // \\[2pt]
                        rows.push(Vec::new());
                    }
                    _ => {
                        let _ = self.arg_text(); // \end{name}
                        break;
                    }
                },
                _ => break,
            }
            if self.too_big {
                break;
            }
        }
        // A trailing \\ leaves an empty last row.
        if rows.len() > 1 && rows.last().is_some_and(|r| r.iter().all(Vec::is_empty)) {
            rows.pop();
        }
        if !known {
            return Node::Unsupported(format!("\\begin{{{name}}}"));
        }
        Node::Matrix { rows, align, left: left.into(), right: right.into() }
    }
}

/// The class a stacked base keeps (`\overset{!}{=}` is still a relation).
fn atom_class(base: &[Node]) -> Class {
    match base {
        [Node::Sym { class, .. }] => *class,
        _ => Class::Ord,
    }
}

fn restyle(nodes: Vec<Node>, font: Font) -> Vec<Node> {
    nodes
        .into_iter()
        .map(|n| match n {
            Node::Sym { text, class, .. } => Node::Sym { text, class, font },
            Node::Group(v) => Node::Group(restyle(v, font)),
            Node::Scripts { base, sup, sub } => {
                Node::Scripts { base: Box::new(restyle(vec![*base], font).remove(0)), sup, sub }
            }
            other => other,
        })
        .collect()
}

fn char_node(c: char) -> Node {
    use Class::*;
    let (class, font) = match c {
        'a'..='z' | 'A'..='Z' => (Ord, Font::Italic),
        '0'..='9' | '.' => (Ord, Font::Roman),
        '+' | '*' => (Bin, Font::Roman),
        '-' => (Bin, Font::Roman),
        '=' | '<' | '>' | ':' => (Rel, Font::Roman),
        '(' | '[' => (Open, Font::Roman),
        ')' | ']' => (Close, Font::Roman),
        ',' | ';' => (Punct, Font::Roman),
        '!' | '?' => (Close, Font::Roman),
        '|' => (Ord, Font::Roman),
        _ => (Ord, Font::Roman),
    };
    let text = match c {
        '-' => "−".to_string(),
        '*' => "∗".to_string(),
        c => c.to_string(),
    };
    Node::Sym { text, class, font }
}

// ------------------------------------------------------------------- layout

/// Glyph metrics in px for a text run.
pub trait Measure {
    /// (advance width, ascent above baseline, descent below baseline) of `text`.
    fn measure(&self, text: &str, size: f64, font: Font) -> (f64, f64, f64);
}

/// A paint operation, in px, relative to the formula's origin (left end of the baseline;
/// y grows downward).
#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    Text {
        x: f64,
        y: f64,
        text: String,
        size: f64,
        font: Font,
        color: Option<String>,
    },
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: Option<String>,
    },
    /// A stroked polyline or bezier path (pairs of points; `curve` makes cubic segments).
    Stroke {
        points: Vec<(f64, f64)>,
        width: f64,
        curve: bool,
        color: Option<String>,
    },
    /// Unsupported source text.
    Error {
        x: f64,
        y: f64,
        text: String,
        size: f64,
    },
}

/// A laid-out box: width, height above and depth below the baseline, and its paint list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MBox {
    pub w: f64,
    pub asc: f64,
    pub desc: f64,
    pub draws: Vec<Draw>,
    /// Class for spacing with neighbours.
    pub(crate) class: Option<Class>,
    /// Italic correction-ish gap after slanted letters (for superscripts).
    pub(crate) italic: bool,
}

impl MBox {
    fn shift(mut self, dx: f64, dy: f64) -> Vec<Draw> {
        for d in &mut self.draws {
            match d {
                Draw::Text { x, y, .. } | Draw::Rect { x, y, .. } | Draw::Error { x, y, .. } => {
                    *x += dx;
                    *y += dy;
                }
                Draw::Stroke { points, .. } => {
                    for p in points.iter_mut() {
                        p.0 += dx;
                        p.1 += dy;
                    }
                }
            }
        }
        self.draws
    }

    fn colored(mut self, color: &str) -> MBox {
        for d in &mut self.draws {
            match d {
                Draw::Text { color: c, .. } | Draw::Rect { color: c, .. } | Draw::Stroke { color: c, .. } => {
                    if c.is_none() {
                        *c = Some(color.to_string());
                    }
                }
                Draw::Error { .. } => {}
            }
        }
        self
    }
}

/// Lays out `nodes` at `size` px in `style`.
pub struct Layout<'a> {
    pub m: &'a dyn Measure,
    pub size: f64,
}

/// Space between two atom classes in mu (1/18 em), TeX's table (text/display styles).
fn spacing(left: Class, right: Class, style: Style) -> f64 {
    use Class::*;
    let script = style.is_script();
    let v = match (left, right) {
        (Ord, Op) | (Op, Ord) | (Op, Op) | (Close, Op) | (Inner, Op) => 3.0,
        (Ord, Bin) | (Bin, Ord) | (Bin, Op) | (Bin, Open) | (Close, Bin) | (Inner, Bin) | (Bin, Inner) | (Op, Bin) => {
            if script {
                0.0
            } else {
                4.0
            }
        }
        (Ord, Rel) | (Rel, Ord) | (Rel, Op) | (Op, Rel) | (Rel, Open) | (Close, Rel) | (Inner, Rel) | (Rel, Inner) => {
            if script {
                0.0
            } else {
                5.0
            }
        }
        (Punct, _) => {
            if script {
                0.0
            } else {
                3.0
            }
        }
        (Ord, Inner) | (Inner, Ord) | (Inner, Inner) | (Inner, Open) | (Close, Inner) | (Inner, Punct) => {
            if script {
                0.0
            } else {
                3.0
            }
        }
        _ => 0.0,
    };
    v / 18.0
}

impl Layout<'_> {
    fn em(&self, style: Style) -> f64 {
        self.size * style.scale()
    }

    /// The math axis (center line of fractions and operators) above the baseline.
    fn axis(&self, style: Style) -> f64 {
        0.25 * self.em(style)
    }

    fn rule(&self, style: Style) -> f64 {
        (0.05 * self.em(style)).max(1.0)
    }

    pub fn layout(&self, nodes: &[Node], style: Style) -> MBox {
        self.list(nodes, style, None)
    }

    fn list(&self, nodes: &[Node], style: Style, color: Option<&str>) -> MBox {
        let mut style = style;
        let mut out = MBox::default();
        let mut prev: Option<Class> = None;
        let mut boxes: Vec<MBox> = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            if let Node::StyleChange(s) = n {
                style = *s;
                continue;
            }
            let mut b = self.node(n, style);
            // A binary operator with nothing to its left (or after an operator/relation/open)
            // is unary: ordinary spacing.
            if b.class == Some(Class::Bin)
                && (prev.is_none()
                    || matches!(prev, Some(Class::Bin | Class::Rel | Class::Open | Class::Punct | Class::Op)))
            {
                b.class = Some(Class::Ord);
            }
            if b.class == Some(Class::Bin) && nodes[i + 1..].iter().all(|n| matches!(n, Node::StyleChange(_))) {
                b.class = Some(Class::Ord);
            }
            if let (Some(p), Some(c)) = (prev, b.class) {
                out.w += spacing(p, c, style) * self.em(style);
            }
            if b.class.is_some() {
                prev = b.class;
            }
            let x = out.w;
            out.asc = out.asc.max(b.asc);
            out.desc = out.desc.max(b.desc);
            out.w += b.w;
            out.italic = b.italic;
            boxes.push(MBox { draws: b.shift(x, 0.0), ..MBox::default() });
        }
        for b in boxes {
            out.draws.extend(b.draws);
        }
        out.class = if nodes.len() == 1 { None } else { Some(Class::Ord) };
        if let Some(c) = color {
            out = out.colored(c);
        }
        out
    }

    fn text(&self, text: &str, style: Style, font: Font, class: Class) -> MBox {
        let size = self.em(style);
        let (w, asc, desc) = self.m.measure(text, size, font);
        MBox {
            w,
            asc,
            desc,
            draws: vec![Draw::Text { x: 0.0, y: 0.0, text: text.to_string(), size, font, color: None }],
            class: Some(class),
            italic: font == Font::Italic,
        }
    }

    fn node(&self, n: &Node, style: Style) -> MBox {
        match n {
            Node::Sym { text, class, font } => self.text(text, style, *font, *class),
            Node::Group(v) => {
                let mut b = self.list(v, style, None);
                b.class = Some(Class::Ord);
                b
            }
            Node::Space(em) => MBox { w: em * self.em(style), ..MBox::default() },
            Node::StyleChange(_) => MBox::default(),
            Node::Unsupported(t) => {
                let size = self.em(style) * 0.85;
                let (w, asc, desc) = self.m.measure(t, size, Font::Mono);
                MBox {
                    w,
                    asc,
                    desc,
                    draws: vec![Draw::Error { x: 0.0, y: 0.0, text: t.clone(), size }],
                    class: Some(Class::Ord),
                    italic: false,
                }
            }
            Node::Color { color, body } => {
                let mut b = self.list(body, style, Some(color));
                b.class = Some(Class::Ord);
                b
            }
            Node::Frac { num, den, bar, style: fs, delims } => {
                let outer = fs.unwrap_or(style);
                let inner = outer.frac();
                let nb = self.list(num, inner, None);
                let db = self.list(den, inner, None);
                let em = self.em(outer);
                let pad = 0.12 * em;
                let w = nb.w.max(db.w) + 2.0 * pad;
                let axis = self.axis(outer);
                let t = if *bar { self.rule(outer) } else { 0.0 };
                let gap = if outer == Style::Display { 0.2 * em } else { 0.12 * em };
                // Numerator baseline: its bottom clears the bar by `gap`.
                let num_shift =
                    (axis + t / 2.0 + gap + nb.desc).max(if outer == Style::Display { 0.68 * em } else { 0.4 * em });
                let den_shift =
                    (db.asc + gap + t / 2.0 - axis).max(if outer == Style::Display { 0.68 * em } else { 0.35 * em });
                let mut draws = Vec::new();
                let (nw, dw) = (nb.w, db.w);
                let (nasc, ddesc) = (nb.asc, db.desc);
                draws.extend(nb.shift((w - nw) / 2.0, -num_shift));
                draws.extend(db.shift((w - dw) / 2.0, den_shift));
                if *bar {
                    draws.push(Draw::Rect { x: pad * 0.5, y: -axis - t / 2.0, w: w - pad, h: t, color: None });
                }
                let mut b = MBox {
                    w,
                    asc: num_shift + nasc,
                    desc: den_shift + ddesc,
                    draws,
                    class: Some(Class::Inner),
                    italic: false,
                };
                if let Some((l, r)) = delims {
                    b = self.wrap_delims(b, l, r, outer);
                }
                b
            }
            Node::Sqrt { index, body } => {
                let bb = self.list(body, style, None);
                let em = self.em(style);
                let t = self.rule(style);
                let gap = 0.12 * em;
                let asc = bb.asc.max(0.7 * em) + gap + t;
                let desc = bb.desc.max(0.2 * em);
                let h = asc + desc;
                let sign_w = (0.45 * em).max(h * 0.28).min(1.1 * em);
                let mut draws = Vec::new();
                let mut x0 = 0.0;
                let mut top = asc;
                if let Some(ix) = index {
                    let ib = self.list(ix, Style::ScriptScript, None);
                    let iw = ib.w;
                    let lift = h * 0.55 - desc;
                    top = top.max(lift + ib.asc + ib.desc);
                    let ix_x = (sign_w * 0.55 - iw).max(0.0);
                    let idesc = ib.desc;
                    draws.extend(ib.shift(ix_x, -lift - idesc));
                    x0 = (iw - sign_w * 0.55).max(0.0);
                }
                // The radical sign: a short tick, a long down stroke, the long up stroke and
                // the vinculum over the body.
                let base_y = desc;
                draws.push(Draw::Stroke {
                    points: vec![
                        (x0, base_y - h * 0.42),
                        (x0 + sign_w * 0.22, base_y - h * 0.5),
                        (x0 + sign_w * 0.5, base_y - 0.02 * em),
                        (x0 + sign_w, -asc + t / 2.0),
                        (x0 + sign_w + bb.w + 0.1 * em, -asc + t / 2.0),
                    ],
                    width: t,
                    curve: false,
                    color: None,
                });
                let bw = bb.w;
                draws.extend(bb.shift(x0 + sign_w + 0.05 * em, 0.0));
                MBox { w: x0 + sign_w + bw + 0.15 * em, asc: top, desc, draws, class: Some(Class::Ord), italic: false }
            }
            Node::BigOp { text, symbol, limits: _ } => {
                if *symbol {
                    let scale = if style == Style::Display {
                        if text == "∫" || text.contains('∬') || text.contains('∭') || text == "∮" {
                            2.0
                        } else {
                            1.55
                        }
                    } else {
                        1.15
                    };
                    let size = self.em(style) * scale;
                    let (w, asc, desc) = self.m.measure(text, size, Font::Roman);
                    // Center the glyph on the math axis.
                    let axis = self.axis(style);
                    let mid = (asc - desc) / 2.0;
                    let dy = mid - axis;
                    MBox {
                        w,
                        asc: asc - dy,
                        desc: desc + dy,
                        draws: vec![Draw::Text {
                            x: 0.0,
                            y: dy,
                            text: text.clone(),
                            size,
                            font: Font::Roman,
                            color: None,
                        }],
                        class: Some(Class::Op),
                        italic: text == "∫",
                    }
                } else {
                    let mut b = self.text(text, style, Font::Roman, Class::Op);
                    b.italic = false;
                    b
                }
            }
            Node::Scripts { base, sup, sub } => {
                let limits_style = matches!(**base, Node::BigOp { limits: true, .. }) && style == Style::Display;
                let bb = self.node(base, style);
                if limits_style {
                    return self.limits(bb, sup.as_deref(), sub.as_deref(), style);
                }
                let em = self.em(style);
                let ss = style.sup();
                let class = bb.class;
                let (bw, basc, bdesc, italic) = (bb.w, bb.asc, bb.desc, bb.italic);
                let mut draws = bb.shift(0.0, 0.0);
                let mut w = bw;
                let mut asc = basc;
                let mut desc = bdesc;
                let sup_box = sup.as_ref().map(|s| self.list(s, ss, None));
                let sub_box = sub.as_ref().map(|s| self.list(s, ss, None));
                let mut u = 0.0;
                let mut v = 0.0;
                if let Some(sb) = &sup_box {
                    let min = if style == Style::Display { 0.42 * em } else { 0.36 * em };
                    u = (basc - 0.25 * em).max(min).max(sb.desc + 0.22 * em);
                }
                if let Some(sb) = &sub_box {
                    v = (bdesc + 0.05 * em).max(0.18 * em).max(sb.asc - 0.5 * em);
                }
                if let (Some(a), Some(b)) = (&sup_box, &sub_box) {
                    // Keep 0.2 em between superscript bottom and subscript top.
                    let gap = (u - a.desc) - (b.asc - v);
                    if gap < 0.2 * em {
                        v += 0.2 * em - gap;
                    }
                }
                let kern = if italic { 0.06 * em } else { 0.03 * em };
                let mut end = bw;
                if let Some(sb) = sup_box {
                    asc = asc.max(u + sb.asc);
                    let sw = sb.w;
                    draws.extend(sb.shift(bw + kern, -u));
                    end = end.max(bw + kern + sw);
                }
                if let Some(sb) = sub_box {
                    desc = desc.max(v + sb.desc);
                    let sw = sb.w;
                    draws.extend(sb.shift(bw + 0.02 * em, v));
                    end = end.max(bw + 0.02 * em + sw);
                }
                w = w.max(end + 0.04 * em);
                MBox { w, asc, desc, draws, class, italic: false }
            }
            Node::Delimited { left, body, right } => {
                let bb = self.list(body, style, None);
                let mut b = self.wrap_delims(bb, left, right, style);
                b.class = Some(Class::Inner);
                b
            }
            Node::SizedDelim { text, scale, class } => {
                let em = self.em(style);
                let h = em * scale;
                let axis = self.axis(style);
                let mut b = self.delim(text, axis + h / 2.0, h / 2.0 - axis, style);
                b.class = Some(*class);
                b
            }
            Node::Matrix { rows, align, left, right } => {
                let em = self.em(style);
                let cell_style = if style == Style::Display { Style::Text } else { style };
                let cells: Vec<Vec<MBox>> =
                    rows.iter().map(|r| r.iter().map(|c| self.list(c, cell_style, None)).collect()).collect();
                let cols = cells.iter().map(Vec::len).max().unwrap_or(0);
                let col_w: Vec<f64> =
                    (0..cols).map(|c| cells.iter().filter_map(|r| r.get(c)).map(|b| b.w).fold(0.0, f64::max)).collect();
                let gap = match align {
                    MatrixAlign::Aligned => 0.0,
                    MatrixAlign::Left => 1.0 * em,
                    MatrixAlign::Center => 0.9 * em,
                };
                let row_h: Vec<(f64, f64)> = cells
                    .iter()
                    .map(|r| {
                        (
                            r.iter().map(|b| b.asc).fold(0.7 * em, f64::max),
                            r.iter().map(|b| b.desc).fold(0.25 * em, f64::max),
                        )
                    })
                    .collect();
                let row_gap = 0.3 * em;
                let total_h: f64 =
                    row_h.iter().map(|(a, d)| a + d).sum::<f64>() + row_gap * row_h.len().saturating_sub(1) as f64;
                let axis = self.axis(style);
                let top = -(total_h / 2.0 + axis);
                let mut draws = Vec::new();
                let mut y = top;
                let width: f64 = col_w.iter().sum::<f64>() + gap * cols.saturating_sub(1) as f64;
                for (r, row) in cells.into_iter().enumerate() {
                    let (ra, rd) = row_h[r];
                    let baseline = y + ra;
                    let mut x = 0.0;
                    for (c, b) in row.into_iter().enumerate() {
                        let cw = col_w[c];
                        let bw = b.w;
                        let dx = match align {
                            MatrixAlign::Center => (cw - bw) / 2.0,
                            MatrixAlign::Left => 0.0,
                            MatrixAlign::Aligned => {
                                if c % 2 == 0 {
                                    cw - bw
                                } else {
                                    0.0
                                }
                            }
                        };
                        // `aligned` columns: the relation after & gets its usual space.
                        let extra = if *align == MatrixAlign::Aligned && c % 2 == 1 { 5.0 / 18.0 * em } else { 0.0 };
                        draws.extend(b.shift(x + dx + extra, baseline));
                        x += cw + gap + extra;
                    }
                    y += ra + rd + row_gap;
                }
                let aligned_extra =
                    if *align == MatrixAlign::Aligned { (cols / 2) as f64 * 5.0 / 18.0 * em } else { 0.0 };
                let b = MBox {
                    w: width + aligned_extra,
                    asc: -top,
                    desc: total_h + top,
                    draws,
                    class: Some(Class::Inner),
                    italic: false,
                };
                if left.is_empty() && right.is_empty() {
                    b
                } else {
                    let pad = 0.15 * em;
                    let inner = MBox {
                        w: b.w + 2.0 * pad,
                        asc: b.asc,
                        desc: b.desc,
                        draws: b.shift(pad, 0.0),
                        class: Some(Class::Inner),
                        italic: false,
                    };
                    self.wrap_delims(inner, left, right, style)
                }
            }
            Node::Accent { kind, body } => {
                let bb = self.list(body, style, None);
                let em = self.em(style);
                let t = self.rule(style);
                let (w, asc, desc) = (bb.w.max(0.4 * em), bb.asc.max(0.45 * em), bb.desc);
                let mut draws = bb.shift(0.0, 0.0);
                let y = -asc - 0.12 * em;
                let mid = w / 2.0
                    + if matches!(
                        kind,
                        AccentKind::Bar | AccentKind::Arrow | AccentKind::LeftArrow | AccentKind::LeftRightArrow
                    ) {
                        0.0
                    } else {
                        0.06 * em
                    };
                let mut top = asc + 0.12 * em;
                let mut bottom = desc;
                match kind {
                    AccentKind::Bar => {
                        draws.push(Draw::Rect { x: 0.0, y: y - t, w, h: t, color: None });
                        top += t + 0.04 * em;
                    }
                    AccentKind::Underline => {
                        draws.push(Draw::Rect { x: 0.0, y: desc + 0.1 * em, w, h: t, color: None });
                        bottom += 0.1 * em + t;
                        top -= 0.12 * em;
                    }
                    AccentKind::Hat => {
                        let hw = (0.25 * em).max(w * 0.35).min(w / 2.0 + 0.05 * em);
                        draws.push(Draw::Stroke {
                            points: vec![(mid - hw, y), (mid, y - 0.18 * em), (mid + hw, y)],
                            width: t,
                            curve: false,
                            color: None,
                        });
                        top += 0.2 * em;
                    }
                    AccentKind::LeftArrow | AccentKind::LeftRightArrow => {
                        let yy = y - 0.08 * em;
                        let h = 0.12 * em;
                        draws.push(Draw::Stroke {
                            points: vec![(0.0, yy), (w, yy)],
                            width: t,
                            curve: false,
                            color: None,
                        });
                        draws.push(Draw::Stroke {
                            points: vec![(h, yy - 0.08 * em), (0.0, yy), (h, yy + 0.08 * em)],
                            width: t,
                            curve: false,
                            color: None,
                        });
                        if *kind == AccentKind::LeftRightArrow {
                            draws.push(Draw::Stroke {
                                points: vec![(w - h, yy - 0.08 * em), (w, yy), (w - h, yy + 0.08 * em)],
                                width: t,
                                curve: false,
                                color: None,
                            });
                        }
                        top += 0.2 * em;
                    }
                    AccentKind::Acute | AccentKind::Grave => {
                        let s = if *kind == AccentKind::Acute { 1.0 } else { -1.0 };
                        draws.push(Draw::Stroke {
                            points: vec![(mid - s * 0.05 * em, y), (mid + s * 0.1 * em, y - 0.16 * em)],
                            width: t * 1.2,
                            curve: false,
                            color: None,
                        });
                        top += 0.18 * em;
                    }
                    AccentKind::Check => {
                        let hw = (0.18 * em).max(w * 0.3).min(w / 2.0 + 0.05 * em);
                        draws.push(Draw::Stroke {
                            points: vec![(mid - hw, y - 0.18 * em), (mid, y), (mid + hw, y - 0.18 * em)],
                            width: t,
                            curve: false,
                            color: None,
                        });
                        top += 0.2 * em;
                    }
                    AccentKind::Breve => {
                        draws.push(Draw::Stroke {
                            points: vec![
                                (mid - 0.16 * em, y - 0.16 * em),
                                (mid - 0.12 * em, y + 0.02 * em),
                                (mid + 0.12 * em, y + 0.02 * em),
                                (mid + 0.16 * em, y - 0.16 * em),
                            ],
                            width: t,
                            curve: true,
                            color: None,
                        });
                        top += 0.18 * em;
                    }
                    AccentKind::Ring => {
                        let (r, yc) = (0.07 * em, y - 0.1 * em);
                        let k = 1.33 * r;
                        draws.push(Draw::Stroke {
                            points: vec![
                                (mid - r, yc),
                                (mid - r, yc - k),
                                (mid + r, yc - k),
                                (mid + r, yc),
                                (mid + r, yc + k),
                                (mid - r, yc + k),
                                (mid - r, yc),
                            ],
                            width: t,
                            curve: true,
                            color: None,
                        });
                        top += 0.2 * em;
                    }
                    AccentKind::Cancel | AccentKind::BCancel | AccentKind::XCancel | AccentKind::Strike => {
                        let (top_y, bot_y) = (-asc, desc.max(0.05 * em));
                        let mut lines = Vec::new();
                        if matches!(kind, AccentKind::Cancel | AccentKind::XCancel) {
                            lines.push(vec![(0.0, bot_y), (w, top_y)]);
                        }
                        if matches!(kind, AccentKind::BCancel | AccentKind::XCancel) {
                            lines.push(vec![(0.0, top_y), (w, bot_y)]);
                        }
                        if *kind == AccentKind::Strike {
                            let yy = -self.axis(style);
                            lines.push(vec![(0.0, yy), (w, yy)]);
                        }
                        for points in lines {
                            draws.push(Draw::Stroke { points, width: t, curve: false, color: None });
                        }
                        top = asc;
                    }
                    AccentKind::DDDDot => {
                        let r = 0.05 * em;
                        for x in [mid - 0.27 * em, mid - 0.09 * em, mid + 0.09 * em, mid + 0.27 * em] {
                            draws.push(Draw::Rect { x: x - r, y: y - 2.0 * r, w: 2.0 * r, h: 2.0 * r, color: None });
                        }
                        top += 0.12 * em;
                    }
                    AccentKind::DDDot => {
                        let r = 0.05 * em;
                        for x in [mid - 0.18 * em, mid, mid + 0.18 * em] {
                            draws.push(Draw::Rect { x: x - r, y: y - 2.0 * r, w: 2.0 * r, h: 2.0 * r, color: None });
                        }
                        top += 0.12 * em;
                    }
                    AccentKind::Vec | AccentKind::Arrow => {
                        let (x0, x1) =
                            if *kind == AccentKind::Vec { (mid - 0.22 * em, mid + 0.22 * em) } else { (0.0, w) };
                        let yy = y - 0.08 * em;
                        draws.push(Draw::Stroke {
                            points: vec![(x0, yy), (x1, yy)],
                            width: t,
                            curve: false,
                            color: None,
                        });
                        draws.push(Draw::Stroke {
                            points: vec![(x1 - 0.12 * em, yy - 0.08 * em), (x1, yy), (x1 - 0.12 * em, yy + 0.08 * em)],
                            width: t,
                            curve: false,
                            color: None,
                        });
                        top += 0.2 * em;
                    }
                    AccentKind::Dot | AccentKind::DDot => {
                        let r = 0.05 * em;
                        let xs: Vec<f64> =
                            if *kind == AccentKind::Dot { vec![mid] } else { vec![mid - 0.12 * em, mid + 0.12 * em] };
                        for x in xs {
                            draws.push(Draw::Rect { x: x - r, y: y - 2.0 * r, w: 2.0 * r, h: 2.0 * r, color: None });
                        }
                        top += 0.12 * em;
                    }
                    AccentKind::Tilde => {
                        let hw = (0.22 * em).max(w * 0.35);
                        let yy = y - 0.06 * em;
                        draws.push(Draw::Stroke {
                            points: vec![
                                (mid - hw, yy + 0.04 * em),
                                (mid - hw / 2.0, yy - 0.12 * em),
                                (mid, yy + 0.08 * em),
                                (mid + hw / 2.0, yy + 0.08 * em),
                                (mid + hw, yy - 0.08 * em),
                                (mid + hw, yy - 0.08 * em),
                                (mid + hw, yy - 0.08 * em),
                            ],
                            width: t,
                            curve: true,
                            color: None,
                        });
                        top += 0.16 * em;
                    }
                }
                MBox { w, asc: top, desc: bottom, draws, class: Some(Class::Ord), italic: false }
            }
            Node::OverUnder { base, over, under, brace, class } => {
                let em = self.em(style);
                let t = self.rule(style);
                let mut b = self.list(base, style, None);
                if let Some(side) = brace {
                    // A horizontal brace: hooked ends, two arms meeting in a point at the middle.
                    let (w, h, gap) = (b.w, 0.26 * em, 0.08 * em);
                    let (edge, tip) = match side {
                        Brace::Over => (-(b.asc + gap), -(b.asc + gap + h)),
                        Brace::Under => (b.desc + gap, b.desc + gap + h),
                    };
                    let arm = edge + (tip - edge) * 0.45;
                    let r = (0.14 * em).min(w / 4.0);
                    let points = vec![
                        (0.0, edge),
                        (r, arm),
                        (w / 2.0 - r, arm),
                        (w / 2.0, tip),
                        (w / 2.0 + r, arm),
                        (w - r, arm),
                        (w, edge),
                    ];
                    b.draws.push(Draw::Stroke { points, width: t, curve: false, color: None });
                    match side {
                        Brace::Over => b.asc += gap + h,
                        Brace::Under => b.desc += gap + h,
                    }
                }
                let mut out = self.limits(b, over.as_deref(), under.as_deref(), style);
                out.class = Some(*class);
                out
            }
            Node::XArrow { heads, double, over, under } => {
                let em = self.em(style);
                let t = self.rule(style);
                let ss = style.sup();
                let ob = self.list(over, ss, None);
                let ub = under.as_ref().map(|u| self.list(u, ss, None));
                let w = (ob.w.max(ub.as_ref().map_or(0.0, |b| b.w)) + 0.8 * em).max(1.6 * em);
                let y = -self.axis(style);
                let mut draws = Vec::new();
                let lines: &[f64] = if *double { &[-0.09, 0.09] } else { &[0.0] };
                for dy in lines {
                    let yy = y + dy * em;
                    draws.push(Draw::Stroke { points: vec![(0.0, yy), (w, yy)], width: t, curve: false, color: None });
                }
                let head = 0.16 * em;
                if heads.1 {
                    draws.push(Draw::Stroke {
                        points: vec![(w - head, y - head), (w, y), (w - head, y + head)],
                        width: t,
                        curve: false,
                        color: None,
                    });
                }
                if heads.0 {
                    draws.push(Draw::Stroke {
                        points: vec![(head, y - head), (0.0, y), (head, y + head)],
                        width: t,
                        curve: false,
                        color: None,
                    });
                }
                let gap = 0.18 * em;
                let (obw, obasc, obdesc) = (ob.w, ob.asc, ob.desc);
                draws.extend(ob.shift((w - obw) / 2.0, y - gap - obdesc));
                let asc = -y + gap + obdesc + obasc;
                let mut desc = (y + head).max(0.0);
                if let Some(b) = ub {
                    let (bw, basc, bdesc) = (b.w, b.asc, b.desc);
                    draws.extend(b.shift((w - bw) / 2.0, y + gap + basc));
                    desc = desc.max(y + gap + basc + bdesc);
                }
                MBox { w, asc, desc, draws, class: Some(Class::Rel), italic: false }
            }
            Node::Phantom { body, width, height, visible } => {
                let b = self.list(body, style, None);
                MBox {
                    w: if *width { b.w } else { 0.0 },
                    asc: if *height { b.asc } else { 0.0 },
                    desc: if *height { b.desc } else { 0.0 },
                    draws: if *visible { b.draws } else { Vec::new() },
                    class: Some(Class::Ord),
                    italic: false,
                }
            }
            Node::Atom { class, body } => {
                let mut b = self.list(body, style, None);
                b.class = Some(*class);
                b
            }
            Node::Boxed(body) => {
                let bb = self.list(body, style, None);
                let em = self.em(style);
                let pad = 0.25 * em;
                let t = self.rule(style);
                let (w, asc, desc) = (bb.w + 2.0 * pad, bb.asc + pad, bb.desc + pad);
                let mut draws = bb.shift(pad, 0.0);
                draws.push(Draw::Stroke {
                    points: vec![(0.0, -asc), (w, -asc), (w, desc), (0.0, desc), (0.0, -asc)],
                    width: t,
                    curve: false,
                    color: None,
                });
                MBox { w, asc: asc + t, desc: desc + t, draws, class: Some(Class::Ord), italic: false }
            }
        }
    }

    /// Big operator limits stacked above and below (display style).
    fn limits(&self, op: MBox, sup: Option<&[Node]>, sub: Option<&[Node]>, style: Style) -> MBox {
        let em = self.em(style);
        let ss = style.sup();
        let sup_b = sup.map(|s| self.list(s, ss, None));
        let sub_b = sub.map(|s| self.list(s, ss, None));
        let w = op.w.max(sup_b.as_ref().map_or(0.0, |b| b.w)).max(sub_b.as_ref().map_or(0.0, |b| b.w));
        let (ow, oasc, odesc) = (op.w, op.asc, op.desc);
        let mut draws = op.shift((w - ow) / 2.0, 0.0);
        let mut asc = oasc;
        let mut desc = odesc;
        let gap = 0.12 * em;
        if let Some(b) = sup_b {
            let y = -(oasc + gap + b.desc);
            asc = oasc + gap + b.desc + b.asc;
            let bw = b.w;
            draws.extend(b.shift((w - bw) / 2.0, y));
        }
        if let Some(b) = sub_b {
            let y = odesc + gap + b.asc;
            desc = y + b.desc;
            let bw = b.w;
            draws.extend(b.shift((w - bw) / 2.0, y));
        }
        MBox { w, asc, desc, draws, class: Some(Class::Op), italic: false }
    }

    /// Wraps a box in left/right delimiters tall enough to cover it around the axis.
    fn wrap_delims(&self, b: MBox, left: &str, right: &str, style: Style) -> MBox {
        let axis = self.axis(style);
        let em = self.em(style);
        let half = (b.asc - axis).max(b.desc + axis).max(0.5 * em) + 0.08 * em;
        let (asc, desc) = (axis + half, half - axis);
        let l = self.delim(left, asc, desc, style);
        let r = self.delim(right, asc, desc, style);
        let (lw, bw, rw) = (l.w, b.w, r.w);
        let (basc, bdesc) = (b.asc, b.desc);
        let mut draws = l.shift(0.0, 0.0);
        draws.extend(b.shift(lw, 0.0));
        draws.extend(r.shift(lw + bw, 0.0));
        MBox {
            w: lw + bw + rw,
            asc: asc.max(basc),
            desc: desc.max(bdesc),
            draws,
            class: Some(Class::Inner),
            italic: false,
        }
    }

    /// A delimiter covering `asc` above and `desc` below the baseline. Normal heights use the
    /// font glyph; taller ones are drawn as strokes.
    pub fn delim(&self, d: &str, asc: f64, desc: f64, style: Style) -> MBox {
        if d.is_empty() {
            return MBox {
                w: 0.1 * self.em(style),
                asc: 0.0,
                desc: 0.0,
                draws: Vec::new(),
                class: None,
                italic: false,
            };
        }
        let em = self.em(style);
        let h = asc + desc;
        if h <= 1.25 * em {
            let class = if "([{⟨⌊⌈".contains(d) { Class::Open } else { Class::Close };
            let mut b = self.text(d, style, Font::Roman, class);
            b.asc = b.asc.max(asc);
            b.desc = b.desc.max(desc);
            return b;
        }
        let t = (self.rule(style) * 1.3).max(1.2);
        let w = match d {
            "(" | ")" => (0.28 * em).max(h * 0.12).min(0.6 * em),
            "{" | "}" => (0.4 * em).min(0.7 * em),
            "|" | "‖" => 0.3 * em,
            _ => 0.35 * em,
        };
        let (top, bot) = (-asc, desc);
        let mid = (top + bot) / 2.0;
        let pad = 0.08 * em;
        let strokes: Vec<(Vec<(f64, f64)>, bool)> = match d {
            "(" => vec![(
                vec![
                    (w - pad, top),
                    (pad - w * 0.15, top + h * 0.25),
                    (pad - w * 0.15, bot - h * 0.25),
                    (w - pad, bot),
                ],
                true,
            )],
            ")" => vec![(
                vec![
                    (pad, top),
                    (w - pad + w * 0.15, top + h * 0.25),
                    (w - pad + w * 0.15, bot - h * 0.25),
                    (pad, bot),
                ],
                true,
            )],
            "[" => vec![(vec![(w - pad, top), (pad, top), (pad, bot), (w - pad, bot)], false)],
            "]" => vec![(vec![(pad, top), (w - pad, top), (w - pad, bot), (pad, bot)], false)],
            "⌊" => vec![(vec![(pad, top), (pad, bot), (w - pad, bot)], false)],
            "⌋" => vec![(vec![(w - pad, top), (w - pad, bot), (pad, bot)], false)],
            "⌈" => vec![(vec![(w - pad, top), (pad, top), (pad, bot)], false)],
            "⌉" => vec![(vec![(pad, top), (w - pad, top), (w - pad, bot)], false)],
            "|" => vec![(vec![(w / 2.0, top), (w / 2.0, bot)], false)],
            "‖" => vec![
                (vec![(w / 2.0 - 0.06 * em, top), (w / 2.0 - 0.06 * em, bot)], false),
                (vec![(w / 2.0 + 0.06 * em, top), (w / 2.0 + 0.06 * em, bot)], false),
            ],
            "⟨" => vec![(vec![(w - pad, top), (pad, mid), (w - pad, bot)], false)],
            "⟩" => vec![(vec![(pad, top), (w - pad, mid), (pad, bot)], false)],
            "{" => {
                let x = w / 2.0;
                vec![
                    (vec![(w - pad, top), (x, top), (x, top), (x, mid - 0.15 * em)], true),
                    (vec![(x, mid - 0.15 * em), (x, mid), (x, mid), (pad, mid)], true),
                    (vec![(pad, mid), (x, mid), (x, mid), (x, mid + 0.15 * em)], true),
                    (vec![(x, mid + 0.15 * em), (x, bot), (x, bot), (w - pad, bot)], true),
                ]
            }
            "}" => {
                let x = w / 2.0;
                vec![
                    (vec![(pad, top), (x, top), (x, top), (x, mid - 0.15 * em)], true),
                    (vec![(x, mid - 0.15 * em), (x, mid), (x, mid), (w - pad, mid)], true),
                    (vec![(w - pad, mid), (x, mid), (x, mid), (x, mid + 0.15 * em)], true),
                    (vec![(x, mid + 0.15 * em), (x, bot), (x, bot), (pad, bot)], true),
                ]
            }
            "/" => vec![(vec![(w - pad, top), (pad, bot)], false)],
            other => return self.text(other, style, Font::Roman, Class::Ord),
        };
        let draws =
            strokes.into_iter().map(|(points, curve)| Draw::Stroke { points, width: t, curve, color: None }).collect();
        let class = if "([{⟨⌊⌈".contains(d) { Class::Open } else { Class::Close };
        MBox { w, asc, desc, draws, class: Some(class), italic: false }
    }
}

/// A plain-text reading of a formula (accessible label and copy text).
pub fn spoken(tex: &str) -> String {
    format!("Formula: {}", tex.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every glyph 0.5 em wide, 0.7 em ascent, 0.2 em descent.
    struct Fixed;
    impl Measure for Fixed {
        fn measure(&self, text: &str, size: f64, _font: Font) -> (f64, f64, f64) {
            (text.chars().count() as f64 * 0.5 * size, 0.7 * size, 0.2 * size)
        }
    }

    fn lay(tex: &str) -> MBox {
        let p = parse(tex);
        Layout { m: &Fixed, size: 20.0 }.layout(&p.nodes, Style::Display)
    }

    fn texts(b: &MBox) -> Vec<(String, f64, f64)> {
        b.draws
            .iter()
            .filter_map(|d| match d {
                Draw::Text { text, x, y, .. } => Some((text.clone(), *x, *y)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn parses_common_constructs() {
        let p = parse(r"E = mc^2");
        assert!(p.unsupported.is_empty() && !p.fallback);
        assert_eq!(p.nodes.len(), 4);
        assert!(matches!(&p.nodes[3], Node::Scripts { sup: Some(s), sub: None, .. } if s.len() == 1));
        let p = parse(r"\frac{a+b}{\sqrt[3]{x}} \sum_{i=1}^{n} \alpha_i \le \infty");
        assert!(p.unsupported.is_empty(), "{:?}", p.unsupported);
        assert!(matches!(&p.nodes[0], Node::Frac { bar: true, .. }));
        assert!(
            matches!(&p.nodes[1], Node::Scripts { base, .. } if matches!(**base, Node::BigOp { limits: true, .. }))
        );
        let p = parse(r"\left( \begin{pmatrix} 1 & 0 \\ 0 & 1 \end{pmatrix} \right)");
        let Node::Delimited { left, body, right } = &p.nodes[0] else { panic!("{:?}", p.nodes) };
        assert_eq!((left.as_str(), right.as_str()), ("(", ")"));
        assert!(matches!(&body[0], Node::Matrix { rows, .. } if rows.len() == 2 && rows[0].len() == 2));
        let p = parse(r"f(x) = \begin{cases} x & x > 0 \\ -x & \text{otherwise} \end{cases}");
        assert!(p.unsupported.is_empty());
        assert!(p.nodes.iter().any(|n| matches!(n, Node::Matrix { align: MatrixAlign::Left, .. })));
        let p = parse(
            r"\mathbb{R}^n \to \mathcal{L}, \hat{x}, \vec{v}, \binom{n}{k}, \lim_{x \to 0} \sin x, \color{red}{y}",
        );
        assert!(p.unsupported.is_empty(), "{:?}", p.unsupported);
        assert!(format!("{:?}", p.nodes).contains("ℝ"));
    }

    #[test]
    fn greek_and_symbols() {
        let p = parse(r"\alpha \Omega \pm \cdot \neq \partial \nabla");
        let t: Vec<String> = p
            .nodes
            .iter()
            .filter_map(|n| if let Node::Sym { text, .. } = n { Some(text.clone()) } else { None })
            .collect();
        assert_eq!(t, vec!["α", "Ω", "±", "·", "≠", "∂", "∇"]);
        // Lowercase Greek is italic, uppercase upright, like TeX.
        assert!(matches!(&p.nodes[0], Node::Sym { font: Font::Italic, .. }));
        assert!(matches!(&p.nodes[1], Node::Sym { font: Font::Roman, .. }));
    }

    #[test]
    fn katex_symbol_table_and_common_commands_are_typeset() {
        let table = crate::widgets::data::math_symbols::SYMBOLS;
        assert!(table.len() > 400 && table.windows(2).all(|w| w[0].0 < w[1].0), "sorted for binary search");
        // Symbols from KaTeX's table (not in the hand-written list) and renamed macros.
        for (tex, text) in [(r"\leftrightarrows", "⇆"), (r"\Rarr", "⇒"), (r"\nleq", "≰"), (r"\blacksquare", "■")]
        {
            let p = parse(tex);
            assert!(p.unsupported.is_empty(), "{tex}: {:?}", p.unsupported);
            assert!(matches!(&p.nodes[0], Node::Sym { text: t, .. } if t == text), "{tex}: {:?}", p.nodes);
        }
        let common = [
            r"\overset{!}{=}",
            r"\underset{x \to 0}{\lim}",
            r"a \stackrel{\text{def}}{=} b",
            r"\overbrace{a + b}^{n}",
            r"\underbrace{1 + \cdots + 1}_{k}",
            r"A \xrightarrow[\text{below}]{f} B \xleftarrow{g} C \xRightarrow{h} D",
            r"\phantom{x} \hphantom{y} \vphantom{\frac{1}{2}} \smash{q}",
            r"\mathrel{\#} \mathbin{\star} \mathop{T}",
            r"\not= \not\in \not\subset",
            r"\mathfrak{g} \bold{v} \pmb{w} {\rm d}x {\bf B} {\cal L}",
            r"\operatorname*{arg\,max}_x f",
            r"\acute{a} \grave{e} \breve{u} \check{c} \mathring{A} \dddot{x} \overleftarrow{AB}",
            r"\cancel{x} \bcancel{y} \xcancel{z} \sout{w}",
            r"\sum_{\substack{0 < i < m \\ 0 < j < n}} P(i, j)",
            r"\bra{\psi} \ket{\phi} \Braket{\psi} \Set{x}",
            r"\N \R \Z \lparen x \rparen \lang y \rang",
            r"\red{a} \blue{b} \colon \dotsc \lt \gt \coloneqq",
            r"\Alpha \varGamma \imath \oiint \bigodot",
        ];
        for tex in common {
            let p = parse(tex);
            assert!(p.unsupported.is_empty() && !p.fallback, "{tex}: {:?}", p.unsupported);
            let _ = lay(tex);
        }
        // \not with no single character for the negation: a combining long solidus.
        assert!(matches!(&parse(r"\not\prec").nodes[0], Node::Sym { text, .. } if text == "⊀"));
        assert!(matches!(&parse(r"\not\perp").nodes[0], Node::Sym { text, .. } if text == "⊥\u{338}"));
    }

    /// How much of KaTeX's command set (tests/fixtures/local/katex/commands.json, generated by
    /// scripts/gen-katex-commands.cjs) is typeset; the rest draws as red source. The count is
    /// pinned so the docs' number stays true.
    #[test]
    fn katex_commands_typeset_natively() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/local/katex/commands.json");
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let commands = doc["commands"].as_array().unwrap();
        let shown_as_source: Vec<&str> = commands
            .iter()
            .filter(|c| {
                let p = parse(c[1].as_str().unwrap());
                !p.unsupported.is_empty() || p.fallback
            })
            .map(|c| c[0].as_str().unwrap())
            .collect();
        assert_eq!(commands.len(), 925);
        assert_eq!(shown_as_source.len(), 171, "{shown_as_source:?}");
    }

    #[test]
    fn stacked_arrows_and_phantoms_lay_out() {
        // \overset puts its script above the base, keeps the relation class.
        let b = lay(r"\overset{!}{=}");
        let t = texts(&b);
        let (bang, eq) = (t.iter().find(|x| x.0 == "!").unwrap(), t.iter().find(|x| x.0 == "=").unwrap());
        assert!(bang.2 < eq.2, "{t:?}");
        assert!(matches!(parse(r"\overset{!}{=}").nodes[0], Node::OverUnder { class: Class::Rel, .. }));
        // An extensible arrow is as wide as its label.
        assert!(lay(r"\xrightarrow{a\ long\ label}").w > lay(r"\xrightarrow{a}").w + 40.0);
        // A phantom takes room but draws nothing; \smash draws without height.
        let ph = lay(r"\phantom{xyz}");
        assert!(ph.draws.is_empty() && (ph.w - lay("xyz").w).abs() < 1e-9);
        let sm = lay(r"\smash{\frac{a}{b}}");
        assert!(!sm.draws.is_empty() && sm.asc == 0.0 && sm.desc == 0.0);
        // \cancel strokes across the body without making it taller.
        let c = lay(r"\cancel{x}");
        assert!(c.draws.iter().any(|d| matches!(d, Draw::Stroke { .. })));
        assert!((c.asc - lay("x").asc.max(0.45 * 20.0)).abs() < 1e-9);
        // \overbrace adds a brace and its label above.
        let ob = lay(r"\overbrace{a+b}^{n}");
        assert!(
            ob.asc > lay("a+b").asc + 8.0
                && ob.draws.iter().any(|d| matches!(d, Draw::Stroke { points, .. } if points.len() == 7))
        );
        assert!(
            matches!(&parse(r"\operatorname*{arg\,max}").nodes[0], Node::BigOp { text, limits: true, .. } if text == "arg max")
        );
        // \href and the other untrusted commands show only their red name, as KaTeX with
        // trust: false; the URL is consumed, never drawn.
        let p = parse(r"\href{https://example.com}{click} + 1");
        assert_eq!(p.unsupported, vec![r"\href".to_string()]);
        assert!(!texts(&lay(r"\href{https://example.com}{click}")).iter().any(|x| x.0.contains("example")));
    }

    #[test]
    fn unsupported_input_is_reported_not_fatal() {
        let p = parse(r"x = \foo{y} + \begin{tikzpicture} a \end{tikzpicture}");
        assert_eq!(p.unsupported, vec!["\\foo".to_string(), "\\begin{tikzpicture}".to_string()]);
        assert!(!p.fallback);
        assert!(lay(r"\foo").draws.iter().any(|d| matches!(d, Draw::Error { .. })));
        // Unbalanced input still parses.
        for bad in
            [r"\frac{a}{", r"{{{x", r"x}}}", r"\left( x", r"x^", r"\sqrt[", r"\begin{matrix} a & b", r"\right)", r"\\"]
        {
            let _ = lay(bad);
        }
        assert!(parse(&"x".repeat(MAX_TEX + 1)).fallback);
        assert!(parse(&"{".repeat(200)).fallback, "too deep");
    }

    #[test]
    fn scripts_raise_and_lower() {
        let b = lay("x^2_i");
        let t = texts(&b);
        let (x, two, i) = (&t[0], &t[1], &t[2]);
        assert_eq!(x.0, "x");
        assert!(two.2 < 0.0 && i.2 > 0.0, "sup up, sub down: {t:?}");
        assert!(two.1 > x.1 && i.1 > x.1);
        // Scripts are smaller (script style 0.7).
        assert!(
            b.draws
                .iter()
                .any(|d| matches!(d, Draw::Text { text, size, .. } if text == "2" && (*size - 14.0).abs() < 1e-9))
        );
    }

    #[test]
    fn fractions_stack_around_the_axis() {
        let b = lay(r"\frac{1}{2}");
        let t = texts(&b);
        assert!(t[0].2 < 0.0 && t[1].2 > 0.0, "numerator above, denominator below: {t:?}");
        let bar =
            b.draws.iter().find_map(|d| if let Draw::Rect { y, w, .. } = d { Some((*y, *w)) } else { None }).unwrap();
        assert!(bar.0 < 0.0, "bar on the axis above the baseline");
        assert!(bar.1 >= 10.0, "bar spans the wider part");
        // Text-style fractions use script-size parts.
        let p = parse(r"\tfrac{1}{2}");
        let tb = Layout { m: &Fixed, size: 20.0 }.layout(&p.nodes, Style::Text);
        assert!(tb.asc < b.asc);
        // Binomials add tall parentheses (drawn as strokes) and no bar.
        let binom = lay(r"\binom{n}{k}");
        assert!(binom.w > b.w && !binom.draws.iter().any(|d| matches!(d, Draw::Rect { .. })));
    }

    #[test]
    fn limits_sit_above_and_below_in_display_only() {
        let b = lay(r"\sum_{i=1}^{n} i");
        let t = texts(&b);
        let sum = t.iter().find(|t| t.0 == "∑").unwrap();
        let n = t.iter().find(|t| t.0 == "n").unwrap();
        assert!(n.2 < sum.2 - 10.0, "n above the sigma: {t:?}");
        let p = parse(r"\sum_{i=1}^{n} i");
        let inline = Layout { m: &Fixed, size: 20.0 }.layout(&p.nodes, Style::Text);
        let t = texts(&inline);
        let sum = t.iter().find(|t| t.0 == "∑").unwrap();
        let n = t.iter().find(|t| t.0 == "n").unwrap();
        assert!(n.1 > sum.1, "inline: scripts to the right");
        // Integrals keep side scripts even in display.
        let t = texts(&lay(r"\int_0^1 x"));
        let int = t.iter().find(|t| t.0 == "∫").unwrap();
        let one = t.iter().find(|t| t.0 == "1").unwrap();
        assert!(one.1 > int.1);
    }

    #[test]
    fn radicals_delimiters_and_matrices_grow() {
        let small = lay(r"\sqrt{x}");
        let tall = lay(r"\sqrt{\frac{a}{b}}");
        assert!(tall.asc > small.asc);
        assert!(small.draws.iter().any(|d| matches!(d, Draw::Stroke { points, .. } if points.len() == 5)));
        let d = lay(r"\left[\frac{a}{b}\right]");
        assert!(d.draws.iter().filter(|x| matches!(x, Draw::Stroke { .. })).count() >= 2, "tall brackets are drawn");
        let m = lay(r"\begin{bmatrix} 1 & 2 & 3 \\ 4 & 5 & 6 \\ 7 & 8 & 9 \end{bmatrix}");
        let t = texts(&m);
        assert_eq!(t.len(), 9);
        // Rows go down, columns go right.
        assert!(t[3].2 > t[0].2 && t[1].1 > t[0].1);
        assert!(m.asc + m.desc > 3.0 * 0.9 * 20.0 * 0.9);
    }

    #[test]
    fn spacing_follows_atom_classes() {
        // a + b: binary spacing (4mu each side) → wider than "a+" alone suggests.
        let w_bin = lay("a+b").w;
        let w_ord = lay("a{+}b").w;
        assert!(w_bin > w_ord, "{w_bin} vs {w_ord}");
        // Unary minus gets no binary space.
        assert!(lay("-b").w < lay("a-b").w - 10.0 + 1e-9);
        // Relations get thick space.
        assert!(lay("a=b").w > lay("a{=}b").w);
    }
}
