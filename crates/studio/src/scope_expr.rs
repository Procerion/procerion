//! Expressions for the scope's math channels (Studio 0.999.148): a formula over the channels
//! before it, worked out sample by sample, e.g. `(MAIN.SUPPLY - MAIN.RETURN) * MAIN.FLOW * 4.19`
//! or `MAIN.SPEED > 50 and not MAIN.FAULT`.
//!
//! - Numbers, channel paths (`MAIN.A`, `MAIN.ARR[2]`, or anything in braces: `{2 · MAIN.A}`), `t`
//!   (seconds on the time axis), `pi`, `TRUE` and `FALSE`.
//! - `+ - * / % ^`, comparisons `< <= > >= = == <> !=` (1 or 0), `and or xor not` (also `&& || !`).
//! - Functions: `abs sqrt exp ln log sin cos tan round floor ceil sign`, `min max` (two or more),
//!   `pow(x, y)`, `clamp(x, lo, hi)`, `if(c, a, b)`; and with memory of the samples before:
//!   `der(x)` (per second), `delta(x)`, `prev(x)`, `integ(x)` (over seconds), `lowpass(x, tau)`
//!   (tau in seconds), `rising(x)` and `falling(x)`; over a sliding window of `s` seconds
//!   (0.999.149): `avg(x, s)`, `rms(x, s)`, `std(x, s)` (the RMS around the mean) and `freq(x, s)`
//!   (rising crossings of the window's mean per second, the one just before the window too; 0
//!   when none is in it); `median(x, s)` (0.999.205, the upper middle value of the window, so a
//!   quantised input stays on its steps).
//! - Power from a voltage `u` and a current `i` over a window of `s` seconds (0.999.151):
//!   `power(u, i, s)` (active, the mean of u·i), `apparent(u, i, s)` (RMS u · RMS i),
//!   `reactive(u, i, s)` (√(S² − P²), harmonics too) and `pf(u, i, s)` (P / S, negative when the
//!   power flows back). The window should hold whole periods. From 0.999.152 the reactive power
//!   has a sign, positive when the current lags (inductive), and `phase(u, i, s)` gives the
//!   displacement in degrees, from sin φ = −mean(u′·i) / (RMS u′ · RMS i), u′ the slope between two
//!   samples and i their mean (so both sit midway); for a sine voltage harmonics are left out.
//! - Harmonics over time (0.999.160): `harm(x, n)` (the RMS of x's n-th harmonic) and `thd(x)`
//!   (its total harmonic distortion in %, up to the 40th), each over blocks of 10 periods of x
//!   as IEC 61000-4-7 does at 50 Hz, held from one block to the next; none before the first.
//! - Flicker (0.999.165), IEC 61000-4-15 for the 230 V lamp, from a voltage's waveform (at
//!   least 8 samples a period; 50 or 60 Hz found from it): `pinst(u)` (the instantaneous flicker
//!   sensation, none for the first 2 s), `pst(u)` (over blocks of 10 minutes, or `pst(u, s)` of
//!   `s` seconds, held) and `plt(u)` (from the last 12 Pst, `plt(u, s)` likewise).
//! - A missing value gives none; a comparison or logic at the top makes a BOOL lane.

/// A formula ready to be worked out.
#[derive(Clone, Debug)]
pub struct Program {
    root: Node,
    /// The names used, as indices into the names the formula was compiled against.
    pub inputs: Vec<usize>,
    /// The memory the functions with state start from.
    initial: Vec<f64>,
    /// How many sliding windows its functions keep.
    windows: usize,
    /// How many blocks of periods its harmonic functions keep (0.999.160).
    blocks: usize,
    /// How many flickermeters its flicker functions keep (0.999.165).
    flickers: usize,
    /// The result is 1 or 0: drawn as a BOOL lane.
    pub boolean: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Xor,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Func {
    Abs,
    Sqrt,
    Exp,
    Ln,
    Log,
    Sin,
    Cos,
    Tan,
    Round,
    Floor,
    Ceil,
    Sign,
    Min,
    Max,
    Pow,
    Clamp,
    If,
    Der,
    Delta,
    Prev,
    Integ,
    Lowpass,
    Rising,
    Falling,
    Avg,
    Rms,
    Std,
    Freq,
    Median,
    Power,
    Apparent,
    Reactive,
    Pf,
    Phase,
    Harm,
    Thd,
    Pinst,
    Pst,
    Plt,
}

/// Name, least and most arguments, and the memory it starts from.
const FUNCTIONS: &[(&str, Func, usize, usize, &[f64])] = &[
    ("abs", Func::Abs, 1, 1, &[]),
    ("sqrt", Func::Sqrt, 1, 1, &[]),
    ("exp", Func::Exp, 1, 1, &[]),
    ("ln", Func::Ln, 1, 1, &[]),
    ("log", Func::Log, 1, 1, &[]),
    ("sin", Func::Sin, 1, 1, &[]),
    ("cos", Func::Cos, 1, 1, &[]),
    ("tan", Func::Tan, 1, 1, &[]),
    ("round", Func::Round, 1, 1, &[]),
    ("floor", Func::Floor, 1, 1, &[]),
    ("ceil", Func::Ceil, 1, 1, &[]),
    ("sign", Func::Sign, 1, 1, &[]),
    ("min", Func::Min, 2, 16, &[]),
    ("max", Func::Max, 2, 16, &[]),
    ("pow", Func::Pow, 2, 2, &[]),
    ("clamp", Func::Clamp, 3, 3, &[]),
    ("if", Func::If, 3, 3, &[]),
    // The value and time before.
    ("der", Func::Der, 1, 1, &[f64::NAN, f64::NAN]),
    ("delta", Func::Delta, 1, 1, &[f64::NAN]),
    ("prev", Func::Prev, 1, 1, &[f64::NAN]),
    // The sum, the value and time before.
    ("integ", Func::Integ, 1, 1, &[0., f64::NAN, f64::NAN]),
    // The output and the time before.
    ("lowpass", Func::Lowpass, 2, 2, &[f64::NAN, f64::NAN]),
    ("rising", Func::Rising, 1, 1, &[f64::NAN]),
    ("falling", Func::Falling, 1, 1, &[f64::NAN]),
    // Over a sliding window of seconds: a window of their own each.
    ("avg", Func::Avg, 2, 2, &[]),
    ("rms", Func::Rms, 2, 2, &[]),
    ("std", Func::Std, 2, 2, &[]),
    ("freq", Func::Freq, 2, 2, &[]),
    // The middle value of the window (0.999.205): short spikes and dips go, steps stay sharp.
    ("median", Func::Median, 2, 2, &[]),
    // Six windows each: u·i, u, i, u′·i, u′ and i midway.
    ("power", Func::Power, 3, 3, &[]),
    ("apparent", Func::Apparent, 3, 3, &[]),
    ("reactive", Func::Reactive, 3, 3, &[]),
    ("pf", Func::Pf, 3, 3, &[]),
    ("phase", Func::Phase, 3, 3, &[]),
    // Over blocks of 10 periods.
    ("harm", Func::Harm, 2, 2, &[]),
    ("thd", Func::Thd, 1, 1, &[]),
    // A flickermeter each.
    ("pinst", Func::Pinst, 1, 1, &[]),
    ("pst", Func::Pst, 1, 2, &[]),
    ("plt", Func::Plt, 1, 2, &[]),
];

/// The names of the functions, for the help text.
pub fn function_names() -> Vec<&'static str> {
    FUNCTIONS.iter().map(|f| f.0).collect()
}

#[derive(Clone, Debug)]
enum Node {
    Number(f64),
    /// An index into the program's inputs.
    Input(usize),
    Time,
    Neg(Box<Node>),
    Not(Box<Node>),
    Binary(Op, Box<Node>, Box<Node>),
    /// The function, its arguments and where its memory starts.
    Call(Func, Vec<Node>, usize),
}

impl Node {
    fn boolean(&self) -> bool {
        match self {
            Node::Not(_) => true,
            Node::Binary(op, ..) => matches!(op, Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::Eq | Op::Ne | Op::And | Op::Or | Op::Xor),
            Node::Call(Func::Rising | Func::Falling, ..) => true,
            Node::Call(Func::If, args, _) => args[1].boolean() && args[2].boolean(),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Op(&'static str),
    Open,
    Close,
    Comma,
}

fn token_text(token: &Token) -> String {
    match token {
        Token::Number(n) => n.to_string(),
        Token::Name(n) => n.clone(),
        Token::Op(o) => (*o).to_owned(),
        Token::Open => "(".into(),
        Token::Close => ")".into(),
        Token::Comma => ",".into(),
    }
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == '_') {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let sign = matches!(chars.get(i + 1), Some('+' | '-'));
                if chars.get(i + 1 + usize::from(sign)).is_some_and(|d| d.is_ascii_digit()) {
                    i += 1 + usize::from(sign);
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let literal: String = chars[start..i].iter().filter(|c| **c != '_').collect();
            out.push(Token::Number(literal.parse().map_err(|_| crate::i18n::format("Not a number: {}", &[&literal]))?));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | '[')) {
                if chars[i] == '[' {
                    // An index belongs to the name: MAIN.ARR[2], MAIN.M[1, 2].
                    let close = chars[i..].iter().position(|c| *c == ']').ok_or_else(|| crate::i18n::tr("A [ is not closed").to_owned())?;
                    i += close;
                }
                i += 1;
            }
            out.push(Token::Name(chars[start..i].iter().collect()));
        } else if c == '{' {
            let close = chars[i..].iter().position(|c| *c == '}').ok_or_else(|| crate::i18n::tr("A { is not closed").to_owned())?;
            out.push(Token::Name(chars[i + 1..i + close].iter().collect::<String>().trim().to_owned()));
            i += close + 1;
        } else {
            let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
            let op = ["<=", ">=", "==", "<>", "!=", "&&", "||"].into_iter().find(|o| two == *o);
            if let Some(op) = op {
                out.push(Token::Op(op));
                i += 2;
                continue;
            }
            out.push(match c {
                '(' => Token::Open,
                ')' => Token::Close,
                ',' => Token::Comma,
                '+' => Token::Op("+"),
                '-' | '−' => Token::Op("-"),
                '*' | '×' | '·' => Token::Op("*"),
                '/' | '÷' => Token::Op("/"),
                '%' => Token::Op("%"),
                '^' => Token::Op("^"),
                '<' => Token::Op("<"),
                '>' => Token::Op(">"),
                '=' => Token::Op("="),
                '!' => Token::Op("!"),
                other => return Err(crate::i18n::format("Unexpected «{}»", &[&other.to_string()])),
            });
            i += 1;
        }
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    names: &'a [&'a str],
    inputs: Vec<usize>,
    initial: Vec<f64>,
    windows: usize,
    blocks: usize,
    flickers: usize,
}

/// A keyword operator, whatever its case.
fn word_op(token: &Token) -> Option<&'static str> {
    match token {
        Token::Op(o) => Some(o),
        Token::Name(n) => ["and", "or", "xor", "not", "mod"].into_iter().find(|w| n.eq_ignore_ascii_case(w)),
        _ => None,
    }
}

/// The binary operator, its strength and whether it binds to the right.
fn binary(op: &str) -> Option<(Op, u8, bool)> {
    Some(match op {
        "or" | "||" => (Op::Or, 1, false),
        "xor" => (Op::Xor, 2, false),
        "and" | "&&" => (Op::And, 3, false),
        "<" => (Op::Lt, 5, false),
        "<=" => (Op::Le, 5, false),
        ">" => (Op::Gt, 5, false),
        ">=" => (Op::Ge, 5, false),
        "=" | "==" => (Op::Eq, 5, false),
        "<>" | "!=" => (Op::Ne, 5, false),
        "+" => (Op::Add, 6, false),
        "-" => (Op::Sub, 6, false),
        "*" => (Op::Mul, 7, false),
        "/" => (Op::Div, 7, false),
        "%" | "mod" => (Op::Rem, 7, false),
        "^" => (Op::Pow, 9, true),
        _ => return None,
    })
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Result<Token, String> {
        let token = self.tokens.get(self.at).cloned().ok_or_else(|| crate::i18n::tr("The expression ends too soon").to_owned())?;
        self.at += 1;
        Ok(token)
    }

    fn expect(&mut self, want: Token) -> Result<(), String> {
        let token = self.next()?;
        if token == want { Ok(()) } else { Err(crate::i18n::format("Unexpected «{}»", &[&token_text(&token)])) }
    }

    fn expression(&mut self, strength: u8) -> Result<Node, String> {
        let mut left = self.prefix()?;
        while let Some((op, power, right)) = self.peek().and_then(word_op).and_then(binary) {
            if power < strength {
                break;
            }
            self.at += 1;
            let rhs = self.expression(if right { power } else { power + 1 })?;
            left = Node::Binary(op, Box::new(left), Box::new(rhs));
        }
        Ok(left)
    }

    fn prefix(&mut self) -> Result<Node, String> {
        let token = self.next()?;
        match word_op(&token) {
            Some("-") => return Ok(Node::Neg(Box::new(self.expression(8)?))),
            Some("+") => return self.expression(8),
            Some("not" | "!") => return Ok(Node::Not(Box::new(self.expression(4)?))),
            _ => {}
        }
        match token {
            Token::Number(n) => Ok(Node::Number(n)),
            Token::Open => {
                let inner = self.expression(0)?;
                self.expect(Token::Close)?;
                Ok(inner)
            }
            Token::Name(name) if self.peek() == Some(&Token::Open) => self.call(&name),
            Token::Name(name) => self.name(&name),
            other => Err(crate::i18n::format("Unexpected «{}»", &[&token_text(&other)])),
        }
    }

    fn call(&mut self, name: &str) -> Result<Node, String> {
        let &(fname, func, least, most, memory) = FUNCTIONS
            .iter()
            .find(|f| f.0.eq_ignore_ascii_case(name))
            .ok_or_else(|| crate::i18n::format("Unknown function: {}", &[name]))?;
        self.expect(Token::Open)?;
        let mut args = Vec::new();
        if self.peek() != Some(&Token::Close) {
            loop {
                args.push(self.expression(0)?);
                if self.peek() == Some(&Token::Comma) {
                    self.at += 1;
                } else {
                    break;
                }
            }
        }
        self.expect(Token::Close)?;
        if args.len() < least || args.len() > most {
            let count = if least == most { least.to_string() } else { format!("{least}–{most}") };
            return Err(crate::i18n::format("{}() takes {} values", &[fname, &count]));
        }
        if matches!(func, Func::Avg | Func::Rms | Func::Std | Func::Freq | Func::Median) {
            self.windows += 1;
            return Ok(Node::Call(func, args, self.windows - 1));
        }
        if matches!(func, Func::Pinst | Func::Pst | Func::Plt) {
            self.flickers += 1;
            return Ok(Node::Call(func, args, self.flickers - 1));
        }
        if matches!(func, Func::Harm | Func::Thd) {
            self.blocks += 1;
            return Ok(Node::Call(func, args, self.blocks - 1));
        }
        if is_power(func) {
            self.windows += POWER_WINDOWS;
            return Ok(Node::Call(func, args, self.windows - POWER_WINDOWS));
        }
        let slot = self.initial.len();
        self.initial.extend_from_slice(memory);
        Ok(Node::Call(func, args, slot))
    }

    fn name(&mut self, name: &str) -> Result<Node, String> {
        let found = self.names.iter().position(|n| *n == name).or_else(|| self.names.iter().position(|n| n.eq_ignore_ascii_case(name)));
        if let Some(index) = found {
            let input = self.inputs.iter().position(|i| *i == index).unwrap_or_else(|| {
                self.inputs.push(index);
                self.inputs.len() - 1
            });
            return Ok(Node::Input(input));
        }
        match name.to_ascii_lowercase().as_str() {
            "t" => Ok(Node::Time),
            "pi" => Ok(Node::Number(std::f64::consts::PI)),
            "true" => Ok(Node::Not(Box::new(Node::Number(0.)))),
            "false" => Ok(Node::Not(Box::new(Node::Number(1.)))),
            _ => Err(crate::i18n::format("Unknown channel: {}", &[name])),
        }
    }
}

/// Compiles `text` against the channels it may use.
pub fn compile(text: &str, names: &[&str]) -> Result<Program, String> {
    let tokens = tokens(text)?;
    if tokens.is_empty() {
        return Err(crate::i18n::tr("Write an expression").to_owned());
    }
    let mut parser = Parser { tokens, at: 0, names, inputs: Vec::new(), initial: Vec::new(), windows: 0, blocks: 0, flickers: 0 };
    let root = parser.expression(0)?;
    if let Some(token) = parser.peek() {
        return Err(crate::i18n::format("Unexpected «{}»", &[&token_text(token)]));
    }
    let boolean = root.boolean();
    Ok(Program { root, inputs: parser.inputs, initial: parser.initial, windows: parser.windows, blocks: parser.blocks, flickers: parser.flickers, boolean })
}

fn is_power(func: Func) -> bool {
    matches!(func, Func::Power | Func::Apparent | Func::Reactive | Func::Pf | Func::Phase)
}

/// The windows a power function keeps.
const POWER_WINDOWS: usize = 6;

fn truth(v: f64) -> f64 {
    if v.is_nan() { f64::NAN } else { f64::from(u8::from(v != 0.)) }
}

fn flag(b: bool) -> f64 {
    f64::from(u8::from(b))
}

impl Program {
    /// The memory a run starts with.
    pub fn start(&self) -> Memory {
        Memory { slots: self.initial.clone(), windows: vec![Window::default(); self.windows], blocks: vec![Block::default(); self.blocks], flickers: vec![Default::default(); self.flickers] }
    }

    /// The value at one sample: `inputs` in the order of [`Program::inputs`], `t` in seconds,
    /// `memory` from [`Program::start`] and carried from sample to sample. None (NaN) when a
    /// value it needs is missing or the answer is not a number.
    pub fn eval(&self, inputs: &[f64], t: f64, memory: &mut Memory) -> f64 {
        let value = eval(&self.root, inputs, t, memory);
        if value.is_finite() { value } else { f64::NAN }
    }
}

fn eval(node: &Node, inputs: &[f64], t: f64, mem: &mut Memory) -> f64 {
    match node {
        Node::Number(n) => *n,
        Node::Input(i) => inputs.get(*i).copied().unwrap_or(f64::NAN),
        Node::Time => t,
        Node::Neg(a) => -eval(a, inputs, t, mem),
        Node::Not(a) => {
            let v = eval(a, inputs, t, mem);
            if v.is_nan() { f64::NAN } else { flag(v == 0.) }
        }
        Node::Binary(op, a, b) => {
            let (a, b) = (eval(a, inputs, t, mem), eval(b, inputs, t, mem));
            if a.is_nan() || b.is_nan() {
                return f64::NAN;
            }
            match op {
                Op::Add => a + b,
                Op::Sub => a - b,
                Op::Mul => a * b,
                Op::Div => a / b,
                Op::Rem => a % b,
                Op::Pow => a.powf(b),
                Op::Lt => flag(a < b),
                Op::Le => flag(a <= b),
                Op::Gt => flag(a > b),
                Op::Ge => flag(a >= b),
                Op::Eq => flag(a == b),
                Op::Ne => flag(a != b),
                Op::And => flag(a != 0. && b != 0.),
                Op::Or => flag(a != 0. || b != 0.),
                Op::Xor => flag((a != 0.) != (b != 0.)),
            }
        }
        Node::Call(func, args, slot) => {
            // Every argument is worked out, so the memory in each stays right.
            let v: Vec<f64> = args.iter().map(|a| eval(a, inputs, t, mem)).collect();
            let s = *slot;
            if matches!(func, Func::Avg | Func::Rms | Func::Std | Func::Freq | Func::Median) {
                return mem.windows[s].next(*func, t, v[0], v[1]);
            }
            if let Some(measure) = match func {
                Func::Pinst => Some(crate::scope_flicker::Measure::Pinst),
                Func::Pst => Some(crate::scope_flicker::Measure::Pst),
                Func::Plt => Some(crate::scope_flicker::Measure::Plt),
                _ => None,
            } {
                return mem.flickers[s].next(measure, t, v[0], v.get(1).copied().unwrap_or(600.));
            }
            if matches!(func, Func::Harm | Func::Thd) {
                return mem.blocks[s].next(*func, t, v[0], v.get(1).copied().unwrap_or(1.));
            }
            if is_power(*func) {
                let (u, i, span) = (v[0], v[1], v[2]);
                if u.is_nan() || i.is_nan() {
                    return f64::NAN;
                }
                // The voltage's slope from the sample before (the u window's newest) and the
                // current midway, so both belong to the same moment.
                let (slope, midway) = match (mem.windows[s + 1].samples.back(), mem.windows[s + 2].samples.back()) {
                    (Some(&(t0, u0)), Some(&(_, i0))) if t > t0 => ((u - u0) / (t - t0), (i + i0) / 2.),
                    _ => (f64::NAN, f64::NAN),
                };
                let p = mem.windows[s].next(Func::Avg, t, u * i, span);
                let (u_rms, i_rms) = (mem.windows[s + 1].next(Func::Rms, t, u, span), mem.windows[s + 2].next(Func::Rms, t, i, span));
                let apparent = u_rms * i_rms;
                // sin φ from the slope and the current midway, scaled to the apparent power.
                let crossed = mem.windows[s + 3].next(Func::Avg, t, slope * midway, span);
                let scale = mem.windows[s + 4].next(Func::Rms, t, slope, span) * mem.windows[s + 5].next(Func::Rms, t, midway, span);
                let quadrature = if scale > 0. { (-crossed / scale).clamp(-1., 1.) * apparent } else { 0. };
                let quadrature = if quadrature.is_nan() { 0. } else { quadrature };
                return match func {
                    Func::Power => p,
                    Func::Apparent => apparent,
                    // Capacitive only when the quadrature power clearly says so; distortion alone
                    // counts as positive.
                    Func::Reactive => {
                        let q = (apparent * apparent - p * p).max(0.).sqrt();
                        if quadrature < -0.01 * apparent { -q } else { q }
                    }
                    Func::Phase => quadrature.atan2(p).to_degrees(),
                    _ if apparent > 0. => (p / apparent).clamp(-1., 1.),
                    _ => f64::NAN,
                };
            }
            let m = &mut mem.slots;
            let x = v[0];
            match func {
                Func::Abs => x.abs(),
                Func::Sqrt => x.sqrt(),
                Func::Exp => x.exp(),
                Func::Ln => x.ln(),
                Func::Log => x.log10(),
                Func::Sin => x.sin(),
                Func::Cos => x.cos(),
                Func::Tan => x.tan(),
                Func::Round => x.round(),
                Func::Floor => x.floor(),
                Func::Ceil => x.ceil(),
                Func::Sign => if x.is_nan() || x == 0. { x } else { x.signum() },
                Func::Min => if v.iter().any(|v| v.is_nan()) { f64::NAN } else { v.iter().copied().fold(f64::INFINITY, f64::min) },
                Func::Max => if v.iter().any(|v| v.is_nan()) { f64::NAN } else { v.iter().copied().fold(f64::NEG_INFINITY, f64::max) },
                Func::Pow => x.powf(v[1]),
                Func::Clamp => if v[1] > v[2] { f64::NAN } else { x.clamp(v[1], v[2]) },
                Func::If => match truth(x) {
                    c if c.is_nan() => f64::NAN,
                    c if c != 0. => v[1],
                    _ => v[2],
                },
                Func::Der => {
                    let (before, then) = (m[s], m[s + 1]);
                    if x.is_nan() {
                        return f64::NAN;
                    }
                    (m[s], m[s + 1]) = (x, t);
                    if t > then { (x - before) / (t - then) } else { f64::NAN }
                }
                Func::Delta => {
                    let before = std::mem::replace(&mut m[s], x);
                    x - before
                }
                Func::Prev => std::mem::replace(&mut m[s], x),
                Func::Integ => {
                    if x.is_nan() {
                        // A gap: the sum waits for the next value.
                        m[s + 1] = f64::NAN;
                        return f64::NAN;
                    }
                    let (before, then) = (m[s + 1], m[s + 2]);
                    if before.is_finite() && t > then {
                        m[s] += (x + before) / 2. * (t - then);
                    }
                    (m[s + 1], m[s + 2]) = (x, t);
                    m[s]
                }
                Func::Lowpass => {
                    let tau = v[1];
                    if x.is_nan() {
                        return f64::NAN;
                    }
                    let (y, then) = (m[s], m[s + 1]);
                    let filtering = tau > 0. && t > then;
                    let y = if y.is_nan() || !filtering { x } else { y + (x - y) * (t - then) / (tau + t - then) };
                    (m[s], m[s + 1]) = (y, t);
                    y
                }
                // Worked out by their window above.
                Func::Avg | Func::Rms | Func::Std | Func::Freq | Func::Median | Func::Power | Func::Apparent | Func::Reactive | Func::Pf | Func::Phase | Func::Harm | Func::Thd | Func::Pinst | Func::Pst | Func::Plt => f64::NAN,
                Func::Rising | Func::Falling => {
                    let before = std::mem::replace(&mut m[s], x);
                    if x.is_nan() {
                        return f64::NAN;
                    }
                    let edge = if *func == Func::Rising { before == 0. && x != 0. } else { before.is_finite() && before != 0. && x == 0. };
                    flag(edge)
                }
            }
        }
    }
}

/// What a program remembers from sample to sample: the functions' values and the sliding
/// windows.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    slots: Vec<f64>,
    windows: Vec<Window>,
    blocks: Vec<Block>,
    flickers: Vec<crate::scope_flicker::FlickerState>,
}

impl Memory {
    /// Whether it belongs to `program` (a program changed starts again).
    pub fn fits(&self, program: &Program) -> bool {
        self.slots.len() == program.initial.len() && self.windows.len() == program.windows && self.blocks.len() == program.blocks && self.flickers.len() == program.flickers
    }
}

/// The periods in a block of the harmonic functions.
const BLOCK_PERIODS: usize = 10;

/// The samples since the last block of periods ended, and what that block gave (0.999.160).
#[derive(Clone, Debug, Default)]
struct Block {
    times: Vec<f64>,
    values: Vec<f64>,
    held: Option<f64>,
}

impl Block {
    fn next(&mut self, func: Func, t: f64, x: f64, order: f64) -> f64 {
        // A gap starts the block again; what the last one gave is not this signal's any more.
        if x.is_nan() || t.is_nan() {
            self.times.clear();
            self.values.clear();
            self.held = None;
            return f64::NAN;
        }
        self.times.push(t);
        self.values.push(x);
        let len = self.values.len();
        // Now and then: enough crossings for the periods (and the one after)? Less often as the
        // block grows, so a signal without periods costs no more per sample.
        if len >= 32 && len.is_multiple_of(16.max(len.next_power_of_two() / 32)) {
            let dt = (t - self.times[0]) / (len - 1) as f64;
            if crate::scope_math::crossings(&self.values, dt).len() > BLOCK_PERIODS {
                let found = crate::scope_math::harmonics(&self.values, &self.values, dt, 40);
                self.held = Some(found.map_or(f64::NAN, |h| match func {
                    Func::Thd => h.thd_u * 100.,
                    _ => {
                        let n = order.round();
                        if n >= 1. { h.list.get(n as usize - 1).map_or(f64::NAN, |x| x.u) } else { f64::NAN }
                    }
                }));
                self.times.clear();
                self.values.clear();
            } else if len >= crate::scope_math::MAX_FFT {
                // No periods to be found: keep the newer half.
                self.times.drain(..len / 2);
                self.values.drain(..len / 2);
            }
        }
        self.held.unwrap_or(f64::NAN)
    }
}

/// The samples of the last seconds, with running sums from a shift (so a large offset loses
/// no precision), the extremes as monotonic queues, and the rising crossings of the mean.
#[derive(Clone, Debug, Default)]
struct Window {
    samples: std::collections::VecDeque<(f64, f64)>,
    shift: f64,
    sum: f64,
    squares: f64,
    /// Samples gone since the sums were last added up afresh.
    gone: usize,
    low: std::collections::VecDeque<(f64, f64)>,
    high: std::collections::VecDeque<(f64, f64)>,
    crossings: std::collections::VecDeque<f64>,
    armed: bool,
    /// The newest sample under the mean and the one after it, where a crossing is placed.
    below: Option<(f64, f64)>,
    after: Option<(f64, f64)>,
    /// The window's values in order, kept only for `median`.
    sorted: Vec<f64>,
}

impl Window {
    fn next(&mut self, func: Func, t: f64, x: f64, span: f64) -> f64 {
        if x.is_nan() || span.is_nan() || span <= 0. || t.is_nan() {
            return f64::NAN;
        }
        if self.samples.is_empty() {
            (self.shift, self.sum, self.squares) = (x, 0., 0.);
        }
        self.samples.push_back((t, x));
        if func == Func::Median {
            let at = self.sorted.partition_point(|&v| v < x);
            self.sorted.insert(at, x);
        }
        let d = x - self.shift;
        self.sum += d;
        self.squares += d * d;
        while self.low.back().is_some_and(|b| b.1 >= x) {
            self.low.pop_back();
        }
        self.low.push_back((t, x));
        while self.high.back().is_some_and(|b| b.1 <= x) {
            self.high.pop_back();
        }
        self.high.push_back((t, x));
        let edge = t - span;
        while self.samples.front().is_some_and(|f| f.0 <= edge) {
            let (_, old) = self.samples.pop_front().unwrap();
            if func == Func::Median {
                let at = self.sorted.partition_point(|&v| v < old);
                if self.sorted.get(at) == Some(&old) {
                    self.sorted.remove(at);
                }
            }
            let d = old - self.shift;
            self.sum -= d;
            self.squares -= d * d;
            self.gone += 1;
        }
        while self.low.front().is_some_and(|f| f.0 <= edge) {
            self.low.pop_front();
        }
        while self.high.front().is_some_and(|f| f.0 <= edge) {
            self.high.pop_front();
        }
        // The crossing just before the window stays, so a window of one period still has two.
        while self.crossings.get(1).is_some_and(|c| *c <= edge) {
            self.crossings.pop_front();
        }
        // Subtracting adds up rounding; once a window's worth is gone, the sums start afresh.
        if self.gone > self.samples.len() {
            self.shift = self.samples[0].1;
            (self.sum, self.squares) = self.samples.iter().fold((0., 0.), |(s, q), (_, v)| (s + v - self.shift, q + (v - self.shift) * (v - self.shift)));
            self.gone = 0;
        }
        let n = self.samples.len() as f64;
        let (mean_d, square_d) = (self.sum / n, self.squares / n);
        let mean = self.shift + mean_d;
        match func {
            Func::Avg => mean,
            Func::Median => self.sorted.get(self.sorted.len() / 2).copied().unwrap_or(f64::NAN),
            Func::Rms => (square_d + 2. * self.shift * mean_d + self.shift * self.shift).max(0.).sqrt(),
            Func::Std => (square_d - mean_d * mean_d).max(0.).sqrt(),
            _ => {
                // As the cursors' frequency: rising crossings of the mean with a hysteresis of a
                // tenth of the span, each placed between its two samples.
                let (lo, hi) = (self.low[0].1, self.high[0].1);
                let band = (hi - lo) * 0.1;
                if x < mean {
                    (self.below, self.after) = (Some((t, x)), None);
                } else if self.below.is_some() && self.after.is_none() {
                    self.after = Some((t, x));
                }
                if hi > lo && x < mean - band {
                    self.armed = true;
                } else if self.armed && hi > lo && x > mean + band {
                    self.armed = false;
                    let at = match (self.below, self.after) {
                        (Some((t0, v0)), Some((t1, v1))) if v1 != v0 => t0 + (t1 - t0) * ((mean - v0) / (v1 - v0)).clamp(0., 1.),
                        _ => t,
                    };
                    self.crossings.push_back(at);
                }
                match (self.crossings.front(), self.crossings.back()) {
                    // None in the window: it has stopped.
                    (_, Some(last)) if *last <= edge => 0.,
                    (Some(first), Some(last)) if self.crossings.len() >= 2 && last > first => (self.crossings.len() - 1) as f64 / (last - first),
                    _ => 0.,
                }
            }
        }
    }
}

/// How a channel's path is written in an expression: as it is, or in braces when it is not a
/// plain name.
pub fn quoted(path: &str) -> String {
    let plain = path.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && tokens(path).is_ok_and(|t| t.len() == 1 && matches!(&t[0], Token::Name(n) if n == path));
    if plain { path.to_owned() } else { format!("{{{path}}}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, names: &[&str], rows: &[(&[f64], f64)]) -> Vec<f64> {
        let program = compile(text, names).unwrap();
        let mut memory = program.start();
        rows.iter()
            .map(|(values, t)| {
                let inputs: Vec<f64> = program.inputs.iter().map(|i| values[*i]).collect();
                program.eval(&inputs, *t, &mut memory)
            })
            .collect()
    }

    #[test]
    fn expressions_work_out_with_the_usual_order() {
        let names = ["MAIN.A", "MAIN.B", "MAIN.ARR[2]", "2 · MAIN.A"];
        let row: &[f64] = &[6., 2., 10., 12.];
        let one = |text: &str| run(text, &names, &[(row, 0.5)])[0];
        assert_eq!(one("MAIN.A - MAIN.B * 2"), 2.);
        assert_eq!(one("(MAIN.A - MAIN.B) * 2"), 8.);
        assert_eq!(one("2 ^ 3 ^ 2"), 512., "^ binds to the right");
        assert_eq!(one("-MAIN.B ^ 2"), -4.);
        assert_eq!(one("MAIN.ARR[2] / 4 + {2 · MAIN.A}"), 14.5);
        assert_eq!(one("main.a % 4"), 2., "names whatever their case");
        assert_eq!(one("1.5e1 + 1_000"), 1015.);
        assert_eq!(one("t * 2"), 1.);
        assert_eq!(one("max(MAIN.A, MAIN.B, 7) + min(1, 2) + abs(-3) + sqrt(16)"), 15.);
        assert_eq!(one("clamp(MAIN.ARR[2], 0, 8) + if(MAIN.A > 5, 100, 200)"), 108.);
        assert_eq!(one("MAIN.A − MAIN.B × 2 ÷ 4"), 5., "the scope's own symbols");
        assert!(one("MAIN.A / 0").is_nan(), "no answer gives none");
        assert!(one("sqrt(-1)").is_nan());
        // Comparisons and logic give 1 or 0 and make a BOOL lane.
        assert_eq!(one("MAIN.A > 5 and not MAIN.B = 3"), 1.);
        assert_eq!(one("MAIN.A < 5 or MAIN.B <> 2 xor TRUE"), 1.);
        assert_eq!(one("!(MAIN.A >= 6) || MAIN.B != 2"), 0.);
        assert!(compile("MAIN.A > 5", &names).unwrap().boolean);
        assert!(compile("if(MAIN.A > 5, TRUE, MAIN.B = 2)", &names).unwrap().boolean);
        assert!(!compile("MAIN.A * (MAIN.B > 1)", &names).unwrap().boolean);
        // Only the names it uses, each once.
        assert_eq!(compile("MAIN.B + MAIN.B * MAIN.A", &names).unwrap().inputs, [1, 0]);
        // A missing value gives none.
        assert!(run("MAIN.A + 1", &names, &[(&[f64::NAN, 0., 0., 0.], 0.)])[0].is_nan());
    }

    #[test]
    fn mistakes_are_named() {
        let names = ["MAIN.A"];
        let error = |text: &str| compile(text, &names).unwrap_err();
        assert!(error("MAIN.X + 1").contains("MAIN.X"));
        assert!(error("foo(MAIN.A)").contains("foo"));
        assert!(error("max(1)").contains("max"));
        assert!(error("(MAIN.A + 1").contains("ends"), "{}", error("(MAIN.A + 1"));
        assert!(error("MAIN.A 2").contains('2'));
        assert!(error("MAIN.A # 2").contains('#'));
        assert!(error("{MAIN.A").contains('{'));
        assert!(!error("").is_empty());
    }

    #[test]
    fn functions_with_memory_follow_the_samples() {
        let names = ["X"];
        // Every 0.5 s: 0, 1, 3, missing, 4.
        let values = [0., 1., 3., f64::NAN, 4.];
        let rows: Vec<(&[f64], f64)> = values.iter().enumerate().map(|(i, v)| (std::slice::from_ref(v), i as f64 * 0.5)).collect();
        let show = |text: &str| run(text, &names, &rows).iter().map(|v| if v.is_nan() { -99. } else { *v }).collect::<Vec<_>>();
        assert_eq!(show("der(X)"), [-99., 2., 4., -99., 1.], "after a gap from the last value");
        assert_eq!(show("delta(X)"), [-99., 1., 2., -99., -99.]);
        assert_eq!(show("prev(X)"), [-99., 0., 1., 3., -99.]);
        assert_eq!(show("integ(X)"), [0., 0.25, 1.25, -99., 1.25], "the gap is left out");
        assert_eq!(show("rising(X > 2)"), [0., 0., 1., -99., 0.]);
        assert_eq!(show("falling(X < 2)"), [0., 0., 1., -99., 0.]);
        assert!(compile("rising(X)", &names).unwrap().boolean);
        // A first-order filter: half-way after tau = dt.
        let steps: Vec<(&[f64], f64)> = [0., 10., 10.].iter().enumerate().map(|(i, v)| (std::slice::from_ref(v), i as f64)).collect();
        assert_eq!(run("lowpass(X, 1)", &names, &steps), [0., 5., 7.5]);
        // Two of the same function keep their own memory.
        assert_eq!(show("der(X) - der(2 * X)"), [-99., -2., -4., -99., -1.]);
    }

    #[test]
    fn sliding_windows_give_mean_rms_and_frequency_over_time() {
        // 2.5 Hz of amplitude 4 on an offset of 1000, every 1 ms, for 3 s, with a little noise.
        let times: Vec<f64> = (0..3000).map(|i| i as f64 * 1e-3).collect();
        let noise = |i: usize| if i.is_multiple_of(2) { 0.05 } else { -0.05 };
        let values: Vec<f64> = times.iter().enumerate().map(|(i, t)| 1000. + 4. * (std::f64::consts::TAU * 2.5 * t).sin() + noise(i)).collect();
        let rows: Vec<(&[f64], f64)> = values.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        let names = ["X"];
        let last = |text: &str| *run(text, &names, &rows).last().unwrap();
        assert!((last("avg(X, 0.8)") - 1000.).abs() < 0.01, "{}", last("avg(X, 0.8)"));
        assert!((last("std(X, 0.8)") - 4. / 2_f64.sqrt()).abs() < 0.01, "no precision lost to the offset: {}", last("std(X, 0.8)"));
        assert!((last("rms(X, 0.8)") - (1000_f64 * 1000. + 8.).sqrt()).abs() < 0.01);
        assert!((last("freq(X, 1)") - 2.5).abs() < 0.01, "the noise does not count: {}", last("freq(X, 1)"));
        // It follows a change: 5 Hz after the first second and a half.
        let faster: Vec<f64> = times.iter().map(|t| if *t < 1.5 { (std::f64::consts::TAU * 2.5 * t).sin() } else { (std::f64::consts::TAU * 5. * t).sin() }).collect();
        let rows: Vec<(&[f64], f64)> = faster.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        let f = run("freq(X, 1)", &names, &rows);
        // A window of 2.5 periods: its mean moves a little, and the crossings with it.
        assert!((f[1400] - 2.5).abs() < 0.05 && (f[2999] - 5.).abs() < 0.05, "{} {}", f[1400], f[2999]);
        // A pulse train as a BOOL: every 100 ms, 30 high.
        let pulses: Vec<f64> = (0..1000).map(|i| if i % 100 < 30 { 1. } else { 0. }).collect();
        let rows: Vec<(&[f64], f64)> = pulses.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        assert!((run("freq(X, 0.5)", &names, &rows)[999] - 10.).abs() < 0.01);
        assert!((run("avg(X, 1)", &names, &rows)[999] - 0.3).abs() < 1e-9, "the share of TRUE");
        // A window of one period has the crossing before it; once the pulses stop, 0.
        assert!((run("freq(X, 0.1)", &names, &rows)[999] - 10.).abs() < 0.01);
        let stopped: Vec<f64> = (0..1000).map(|i| if i < 500 && i % 100 < 30 { 1. } else { 0. }).collect();
        let rows: Vec<(&[f64], f64)> = stopped.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        assert_eq!(run("freq(X, 0.3)", &names, &rows)[999], 0.);
        // A missing value gives none and is left out; no window gives none.
        let gaps: Vec<(&[f64], f64)> = vec![(&[1.], 0.), (&[f64::NAN], 0.1), (&[3.], 0.2)];
        let out = run("avg(X, 1)", &names, &gaps);
        assert!(out[0] == 1. && out[1].is_nan() && out[2] == 2.);
        assert!(run("avg(X, 0)", &names, &gaps)[0].is_nan());
        // The median of the last seconds (0.999.205): a dip of three samples goes, a step stays a
        // step, half a window later (the window looks back).
        let mut dipped: Vec<f64> = (0..400).map(|i| if i < 200 { 14296. } else { 14256. }).collect();
        for v in &mut dipped[100..103] {
            *v = 14256.;
        }
        let rows: Vec<(&[f64], f64)> = dipped.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        let median = run("median(X, 0.1)", &names, &rows);
        assert!(median[95..200].iter().all(|&v| v == 14296.), "{:?}", &median[95..110]);
        assert!(median[240] == 14296. && median[255..].iter().all(|&v| v == 14256.), "{:?}", &median[240..260]);
        assert!(run("median(X, 0)", &names, &rows)[0].is_nan());
        // Each window its own, and long runs keep their sums right.
        assert_eq!(compile("avg(X, 1) - avg(X, 2)", &names).unwrap().windows, 2);
        let flat: Vec<(&[f64], f64)> = (0..200_000).map(|i| (std::slice::from_ref(&values[i % 400]), i as f64 * 1e-3)).collect();
        let end = flat[199_999].1;
        let window: Vec<f64> = flat.iter().filter(|(_, t)| *t > end - 0.4).map(|(v, _)| v[0]).collect();
        let expected = window.iter().sum::<f64>() / window.len() as f64;
        let got = run("avg(X, 0.4)", &names, &flat)[199_999];
        assert!((got - expected).abs() < 1e-9, "{got} {expected}");
    }

    /// Studio 0.999.151: power and power factor from a voltage and a current.
    #[test]
    fn power_and_power_factor_come_from_voltage_and_current() {
        // 230 V and 10 A at 50 Hz, the current 60° behind, every 0.1 ms for half a second.
        let times: Vec<f64> = (0..5000).map(|i| i as f64 * 1e-4).collect();
        let wave = |rms: f64, f: f64, lag: f64| -> Vec<f64> { times.iter().map(|t| rms * 2_f64.sqrt() * (std::f64::consts::TAU * f * t - lag.to_radians()).sin()).collect() };
        let last_of = |u: &[f64], i: &[f64], text: &str| -> f64 {
            let pairs: Vec<[f64; 2]> = u.iter().zip(i).map(|(u, i)| [*u, *i]).collect();
            let rows: Vec<(&[f64], f64)> = pairs.iter().zip(&times).map(|(p, t)| (&p[..], *t)).collect();
            *run(text, &["U", "I"], &rows).last().unwrap()
        };
        let (u, i) = (wave(230., 50., 0.), wave(10., 50., 60.));
        let near = |got: f64, want: f64, tolerance: f64| assert!((got - want).abs() < tolerance, "{got} {want}");
        near(last_of(&u, &i, "power(U, I, 0.1)"), 1150., 0.5);
        near(last_of(&u, &i, "apparent(U, I, 0.1)"), 2300., 0.5);
        near(last_of(&u, &i, "reactive(U, I, 0.1)"), 2300. * 60_f64.to_radians().sin(), 0.5);
        near(last_of(&u, &i, "pf(U, I, 0.1)"), 0.5, 1e-3);
        // The same as with the windows by hand.
        near(last_of(&u, &i, "avg(U * I, 0.1) / (rms(U, 0.1) * rms(I, 0.1))"), 0.5, 1e-3);
        assert_eq!(compile("pf(U, I, 0.1) + power(U, I, 1)", &["U", "I"]).unwrap().windows, 2 * POWER_WINDOWS);
        // 0.999.152: the phase, and a sign on the reactive power: positive inductive, negative
        // capacitive (the current ahead).
        near(last_of(&u, &i, "phase(U, I, 0.1)"), 60., 0.2);
        let ahead = wave(10., 50., -30.);
        near(last_of(&u, &ahead, "phase(U, I, 0.1)"), -30., 0.2);
        near(last_of(&u, &ahead, "reactive(U, I, 0.1)"), -1150., 0.5);
        near(last_of(&u, &wave(10., 50., 180.), "phase(U, I, 0.1)").abs(), 180., 0.2);
        // Coarser samples, every 1 ms (20 per period), still near.
        let coarse = |v: &[f64]| -> Vec<f64> { v.iter().enumerate().map(|(n, x)| if n % 10 == 9 { *x } else { f64::NAN }).collect() };
        near(last_of(&coarse(&u), &coarse(&i), "phase(U, I, 0.1)"), 60., 0.2);
        // Flowing back: negative.
        near(last_of(&u, &wave(10., 50., 180.), "pf(U, I, 0.1)"), -1., 1e-3);
        near(last_of(&u, &wave(10., 50., 180.), "power(U, I, 0.1)"), -2300., 0.5);
        // In phase but with a third harmonic in the current: less than 1, and reactive power.
        let distorted: Vec<f64> = wave(10., 50., 0.).iter().zip(wave(5., 150., 0.)).map(|(a, b)| a + b).collect();
        near(last_of(&u, &distorted, "pf(U, I, 0.1)"), 10. / 125_f64.sqrt(), 1e-3);
        near(last_of(&u, &distorted, "reactive(U, I, 0.1)"), 230. * 5., 0.5);
        near(last_of(&u, &distorted, "phase(U, I, 0.1)"), 0., 0.2);
        // Direct current: the product, factor 1; nothing flowing: no factor.
        near(last_of(&vec![24.; 5000], &vec![2.; 5000], "power(U, I, 0.1)"), 48., 1e-9);
        near(last_of(&vec![24.; 5000], &vec![2.; 5000], "pf(U, I, 0.1)"), 1., 1e-9);
        near(last_of(&vec![24.; 5000], &vec![2.; 5000], "phase(U, I, 0.1)"), 0., 1e-9);
        near(last_of(&vec![24.; 5000], &vec![2.; 5000], "reactive(U, I, 0.1)"), 0., 1e-6);
        assert!(last_of(&vec![24.; 5000], &vec![0.; 5000], "pf(U, I, 0.1)").is_nan());
        assert!(compile("pf(U, I)", &["U", "I"]).is_err());
    }

    /// Studio 0.999.160: harmonics over time, in blocks of 10 periods.
    #[test]
    fn harmonics_follow_the_signal_in_blocks_of_periods() {
        // 230 V at 50 Hz every 1 ms for a second: 5 % fifth harmonic, 10 % after half a second.
        let times: Vec<f64> = (0..1000).map(|n| n as f64 * 1e-3).collect();
        let wave = |t: f64, rms: f64, h: f64| rms * 2_f64.sqrt() * (std::f64::consts::TAU * 50. * h * t).sin();
        let values: Vec<f64> = times.iter().map(|t| wave(*t, 230., 1.) + wave(*t, if *t < 0.5 { 11.5 } else { 23. }, 5.)).collect();
        let rows: Vec<(&[f64], f64)> = values.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        let thd = run("thd(X)", &["X"], &rows);
        let fifth = run("harm(X, 5)", &["X"], &rows);
        let first = run("harm(X, 1)", &["X"], &rows);
        // Nothing before the first block of 10 periods (200 ms); then held.
        assert!(thd[150].is_nan() && thd[260].is_finite(), "{} {}", thd[150], thd[260]);
        assert!((thd[400] - 5.).abs() < 0.05 && (thd[999] - 10.).abs() < 0.05, "{} {}", thd[400], thd[999]);
        assert!((fifth[400] - 11.5).abs() < 0.05 && (fifth[999] - 23.).abs() < 0.1 && (first[999] - 230.).abs() < 0.3);
        let changes = thd.windows(2).filter(|w| w[0].to_bits() != w[1].to_bits()).count();
        assert!((3..=6).contains(&changes), "a step per block: {changes}");
        // A gap starts again; an order past half the sample rate gives none.
        let mut gap = values.clone();
        gap[600] = f64::NAN;
        let rows: Vec<(&[f64], f64)> = gap.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        let out = run("thd(X)", &["X"], &rows);
        assert!(out[600].is_nan() && out[700].is_nan() && out[999].is_finite());
        assert!(run("harm(X, 12)", &["X"], &rows)[999].is_nan());
        assert_eq!(compile("thd(X) + harm(X, 3)", &["X"]).unwrap().blocks, 2);
    }

    /// Studio 0.999.165: flicker from a voltage's waveform.
    #[test]
    fn flicker_follows_the_voltage() {
        // 230 V at 50 Hz every 1 ms for 30 s, modulated at 8.8 Hz by 0.25 %: Pinst 1.
        let times: Vec<f64> = (0..30_000).map(|n| n as f64 * 1e-3).collect();
        let tau = std::f64::consts::TAU;
        let values: Vec<f64> = times.iter().map(|t| 325. * (1. + 0.00125 * (tau * 8.8 * t).sin()) * (tau * 50. * t).sin()).collect();
        let rows: Vec<(&[f64], f64)> = values.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        let pinst = run("pinst(X)", &["X"], &rows);
        assert!(pinst[1500].is_nan(), "settling");
        let tail = &pinst[10_000..];
        let mean = tail.iter().sum::<f64>() / tail.len() as f64;
        assert!((mean - 1.).abs() < 0.03, "{mean}");
        // Pst over blocks of 10 s: none before the first, then held; Plt waits for 12.
        let pst = run("pst(X, 10)", &["X"], &rows);
        assert!(pst[11_000].is_nan() && pst[13_000].is_finite() && pst[13_000] > 0.3, "{} {}", pst[11_000], pst[13_000]);
        assert!(run("plt(X, 10)", &["X"], &rows)[29_999].is_nan());
        // Too few samples a period (5 ms on 50 Hz), and a gap starting again.
        let coarse: Vec<(&[f64], f64)> = rows.iter().step_by(5).copied().collect();
        assert!(run("pinst(X)", &["X"], &coarse).iter().all(|v| v.is_nan()));
        let mut gap = values.clone();
        gap[20_000] = f64::NAN;
        let rows: Vec<(&[f64], f64)> = gap.iter().zip(&times).map(|(v, t)| (std::slice::from_ref(v), *t)).collect();
        let out = run("pinst(X)", &["X"], &rows);
        assert!(out[21_000].is_nan() && out[29_999].is_finite());
        assert_eq!(compile("pinst(X) + pst(X)", &["X"]).unwrap().flickers, 2);
    }

    #[test]
    fn a_path_is_quoted_when_it_is_not_a_plain_name() {
        assert_eq!(quoted("MAIN.SPEED"), "MAIN.SPEED");
        assert_eq!(quoted("MAIN.ARR[2]"), "MAIN.ARR[2]");
        assert_eq!(quoted("2 · MAIN.A"), "{2 · MAIN.A}");
        assert_eq!(quoted("MAIN.A > 5"), "{MAIN.A > 5}");
    }
}
