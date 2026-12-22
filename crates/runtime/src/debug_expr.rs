//! Conditions of breakpoints (v1.50): a small expression over the program's variables, as in ST:
//! `Count > 10 AND NOT Ready`, `Main_1.Mode = 3`, `Timer.ET >= T#2s`.
//!
//! Every value is a number: BOOL is 0 or 1, TIME is milliseconds. A condition holds when its
//! value is neither 0 nor NaN. Variables are paths of the program (`Instance.Name`, `G[3]`);
//! the runtime finds them in the program's symbols when the breakpoints are set.

/// The longest condition.
pub const MAX_TEXT: usize = 500;
/// The most variables one condition reads.
pub const MAX_PATHS: usize = 16;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unary {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binary {
    Or,
    Xor,
    And,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(f64),
    /// The variable with this index in [`Condition::paths`].
    Path(usize),
    Unary(Unary, Box<Expr>),
    Binary(Binary, Box<Expr>, Box<Expr>),
}

/// A parsed condition and the variables it reads (uppercase, as the symbols are compared).
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub expr: Expr,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Word(String),
    Op(&'static str),
}

fn time_ms(text: &str) -> Option<f64> {
    // 1d2h3m4s5ms, with fractions and underscores.
    let text = text.replace('_', "").to_ascii_lowercase();
    let (mut total, mut rest) = (0.0, text.as_str());
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        if digits == 0 {
            return None;
        }
        let value: f64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let (unit, factor) = if rest.starts_with("ms") {
            ("ms", 1.0)
        } else if rest.starts_with('d') {
            ("d", 86_400_000.0)
        } else if rest.starts_with('h') {
            ("h", 3_600_000.0)
        } else if rest.starts_with('m') {
            ("m", 60_000.0)
        } else if rest.starts_with('s') {
            ("s", 1000.0)
        } else {
            return None;
        };
        total += value * factor;
        rest = &rest[unit.len()..];
    }
    Some(total)
}

fn number(word: &str) -> Option<f64> {
    let word = word.replace('_', "");
    let upper = word.to_ascii_uppercase();
    for (prefix, radix) in [("16#", 16), ("8#", 8), ("2#", 2)] {
        if let Some(digits) = upper.strip_prefix(prefix) {
            return i64::from_str_radix(digits, radix).ok().map(|v| v as f64);
        }
    }
    for prefix in ["T#", "TIME#", "LT#", "LTIME#"] {
        if let Some(rest) = upper.strip_prefix(prefix) {
            return time_ms(rest.strip_prefix('-').unwrap_or(rest)).map(|ms| {
                if rest.starts_with('-') {
                    -ms
                } else {
                    ms
                }
            });
        }
    }
    word.parse().ok()
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let letters = chars[i..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .count();
        let prefix: String = chars[i..i + letters]
            .iter()
            .collect::<String>()
            .to_ascii_uppercase();
        let time = chars.get(i + letters) == Some(&'#')
            && matches!(prefix.as_str(), "T" | "TIME" | "LT" | "LTIME");
        if c.is_ascii_digit() || time {
            // A number, a based number or a TIME literal.
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '#' | '.' | '_'))
            {
                // A minus right after T# belongs to the literal.
                i += 1;
                if i < chars.len() && chars[i] == '-' && chars[i - 1] == '#' {
                    i += 1;
                }
            }
            let word: String = chars[start..i].iter().collect();
            let value = number(&word).ok_or_else(|| format!("{word} is not a number"))?;
            out.push(Token::Number(value));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '.'))
            {
                i += 1;
                // An index: [1] or [1,2].
                while i < chars.len() && chars[i] == '[' {
                    let close = chars[i..]
                        .iter()
                        .position(|c| *c == ']')
                        .ok_or("an index without ]")?;
                    let inside: String = chars[i + 1..i + close].iter().collect();
                    if inside.is_empty()
                        || !inside.split(',').all(|n| {
                            !n.trim().is_empty()
                                && n.trim()
                                    .trim_start_matches('-')
                                    .chars()
                                    .all(|c| c.is_ascii_digit())
                        })
                    {
                        return Err(format!("[{inside}]: only numbers as indexes"));
                    }
                    i += close + 1;
                }
            }
            let word: String = chars[start..i]
                .iter()
                .filter(|c| !c.is_whitespace())
                .collect();
            if word.ends_with('.') || word.contains("..") {
                return Err(format!("{word} is not a variable"));
            }
            out.push(Token::Word(word));
            continue;
        }
        let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
        let op = match two.as_str() {
            "<>" => Some("<>"),
            "<=" => Some("<="),
            ">=" => Some(">="),
            _ => None,
        };
        if let Some(op) = op {
            out.push(Token::Op(op));
            i += 2;
            continue;
        }
        let op = match c {
            '=' => "=",
            '<' => "<",
            '>' => ">",
            '+' => "+",
            '-' => "-",
            '*' => "*",
            '/' => "/",
            '(' => "(",
            ')' => ")",
            '&' => "&",
            _ => return Err(format!("unexpected {c}")),
        };
        out.push(Token::Op(op));
        i += 1;
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    paths: Vec<String>,
}

fn binary(token: &Token) -> Option<(Binary, u8)> {
    Some(match token {
        Token::Word(w) => match w.to_ascii_uppercase().as_str() {
            "OR" => (Binary::Or, 1),
            "XOR" => (Binary::Xor, 2),
            "AND" => (Binary::And, 3),
            "MOD" => (Binary::Mod, 7),
            _ => return None,
        },
        Token::Op(op) => match *op {
            "&" => (Binary::And, 3),
            "=" => (Binary::Eq, 4),
            "<>" => (Binary::Ne, 4),
            "<" => (Binary::Lt, 5),
            ">" => (Binary::Gt, 5),
            "<=" => (Binary::Le, 5),
            ">=" => (Binary::Ge, 5),
            "+" => (Binary::Add, 6),
            "-" => (Binary::Sub, 6),
            "*" => (Binary::Mul, 7),
            "/" => (Binary::Div, 7),
            _ => return None,
        },
        Token::Number(_) => return None,
    })
}

impl Parser {
    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    fn primary(&mut self, depth: usize) -> Result<Expr, String> {
        if depth > MAX_DEPTH {
            return Err("the condition is nested too deeply".into());
        }
        match self.next() {
            Some(Token::Number(value)) => Ok(Expr::Number(value)),
            Some(Token::Op("(")) => {
                let inner = self.expression(0, depth + 1)?;
                match self.next() {
                    Some(Token::Op(")")) => Ok(inner),
                    _ => Err("a ( without )".into()),
                }
            }
            Some(Token::Op("-")) => Ok(Expr::Unary(Unary::Neg, Box::new(self.primary(depth + 1)?))),
            Some(Token::Op("+")) => self.primary(depth + 1),
            Some(Token::Word(word)) => match word.to_ascii_uppercase().as_str() {
                "TRUE" => Ok(Expr::Number(1.0)),
                "FALSE" => Ok(Expr::Number(0.0)),
                "NOT" => Ok(Expr::Unary(Unary::Not, Box::new(self.primary(depth + 1)?))),
                "AND" | "OR" | "XOR" | "MOD" => Err(format!("{word} needs a value before it")),
                upper => {
                    let index = match self.paths.iter().position(|p| p == upper) {
                        Some(index) => index,
                        None => {
                            if self.paths.len() >= MAX_PATHS {
                                return Err(format!(
                                    "at most {MAX_PATHS} variables in a condition"
                                ));
                            }
                            self.paths.push(upper.to_owned());
                            self.paths.len() - 1
                        }
                    };
                    Ok(Expr::Path(index))
                }
            },
            Some(Token::Op(op)) => Err(format!("unexpected {op}")),
            None => Err("the condition ends too early".into()),
        }
    }

    fn expression(&mut self, min: u8, depth: usize) -> Result<Expr, String> {
        let mut left = self.primary(depth)?;
        // Operators that bind tighter than `min`; equal levels go left to right.
        while let Some((op, level)) = self.tokens.get(self.at).and_then(binary) {
            if level <= min {
                break;
            }
            self.at += 1;
            let right = self.expression(level, depth + 1)?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }
}

/// Parses a condition.
pub fn parse(text: &str) -> Result<Condition, String> {
    if text.chars().count() > MAX_TEXT {
        return Err(format!("a condition has at most {MAX_TEXT} characters"));
    }
    if text.trim().is_empty() {
        return Err("the condition is empty".into());
    }
    let mut parser = Parser {
        tokens: tokens(text)?,
        at: 0,
        paths: Vec::new(),
    };
    let expr = parser.expression(0, 0)?;
    if let Some(token) = parser.tokens.get(parser.at) {
        return Err(format!(
            "unexpected {}",
            match token {
                Token::Number(n) => n.to_string(),
                Token::Word(w) => w.clone(),
                Token::Op(o) => (*o).to_owned(),
            }
        ));
    }
    Ok(Condition {
        expr,
        paths: parser.paths,
    })
}

fn truth(value: f64) -> bool {
    value != 0.0 && !value.is_nan()
}

impl Expr {
    pub fn eval(&self, values: &[f64]) -> f64 {
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        match self {
            Expr::Number(value) => *value,
            Expr::Path(index) => values.get(*index).copied().unwrap_or(f64::NAN),
            Expr::Unary(Unary::Neg, inner) => -inner.eval(values),
            Expr::Unary(Unary::Not, inner) => flag(!truth(inner.eval(values))),
            Expr::Binary(op, a, b) => {
                let (a, b) = (a.eval(values), b.eval(values));
                match op {
                    Binary::Or => flag(truth(a) || truth(b)),
                    Binary::Xor => flag(truth(a) != truth(b)),
                    Binary::And => flag(truth(a) && truth(b)),
                    Binary::Eq => flag(a == b),
                    Binary::Ne => flag(a != b),
                    Binary::Lt => flag(a < b),
                    Binary::Gt => flag(a > b),
                    Binary::Le => flag(a <= b),
                    Binary::Ge => flag(a >= b),
                    Binary::Add => a + b,
                    Binary::Sub => a - b,
                    Binary::Mul => a * b,
                    Binary::Div => a / b,
                    Binary::Mod => a % b,
                }
            }
        }
    }
}

impl Condition {
    /// The condition holds for these values of its paths.
    pub fn holds(&self, values: &[f64]) -> bool {
        truth(self.expr.eval(values))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str, values: &[f64]) -> f64 {
        parse(text).unwrap().expr.eval(values)
    }

    #[test]
    fn conditions_read_as_st() {
        let c = parse("Count > 10 AND NOT Main_1.Ready").unwrap();
        assert_eq!(c.paths, ["COUNT", "MAIN_1.READY"]);
        assert!(c.holds(&[11.0, 0.0]));
        assert!(!c.holds(&[11.0, 1.0]));
        assert!(!c.holds(&[10.0, 0.0]));
        // AND binds before OR, comparisons before AND, * before +.
        assert_eq!(value("1 OR 0 AND 0", &[]), 1.0);
        assert_eq!(value("2 + 3 * 4 = 14", &[]), 1.0);
        assert_eq!(value("(2 + 3) * 4", &[]), 20.0);
        assert_eq!(value("10 - 4 - 3", &[]), 3.0);
        assert_eq!(value("7 MOD 4", &[]), 3.0);
        assert_eq!(value("-2 * 3", &[]), -6.0);
        assert_eq!(value("16#FF", &[]), 255.0);
        assert_eq!(value("T#1m30s", &[]), 90_000.0);
        assert_eq!(value("T#250ms < T#1s", &[]), 1.0);
        assert_eq!(value("TRUE XOR TRUE", &[]), 0.0);
        assert_eq!(value("A[2].X <> 3", &[4.0]), 1.0);
        assert_eq!(parse("A[2].X = a[2].x").unwrap().paths, ["A[2].X"]);
        // NaN (a variable that could not be read) does not hold.
        assert!(!parse("X").unwrap().holds(&[f64::NAN]));
    }

    #[test]
    fn mistakes_are_named() {
        for text in [
            "", "X >", "(X", "X Y", "X ? 1", "A[i]", "AND X", "16#ZZ", "A..B",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
        let many: Vec<String> = (0..=MAX_PATHS).map(|n| format!("V{n}")).collect();
        assert!(parse(&many.join(" + ")).is_err());
        assert!(parse(&"(".repeat(40)).is_err());
    }
}
