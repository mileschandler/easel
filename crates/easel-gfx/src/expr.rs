//! A small, safe formula language for describing values and pixels as text, e.g.
//! `200 + 50 * sin(t * tau)` or `smoothstep(0.4, 0.5, length2(u - 0.5, v - 0.5))`.
//!
//! Formulas are compiled once against a list of variable names and evaluated with a slice
//! of values in the same order, so evaluation allocates nothing. There are no loops and
//! no side effects: every formula finishes quickly.
//!
//! * numbers, variables, `pi`, `tau`, `e`
//! * `+ - * / %` (`%` is a floored modulo), `^` (power, right-associative)
//! * comparisons `< <= > >= == !=`, `&&`, `||`, `!` (true is 1, false is 0)
//! * `cond ? a : b`
//! * functions: see [`FUNCTIONS`]

use crate::math;

/// Every function, with its argument counts, for documentation and error messages.
pub const FUNCTIONS: &[(&str, &str)] = &[
    ("sin cos tan asin acos atan sqrt abs floor ceil round fract sign exp ln log10", "1"),
    ("atan2 pow mod step", "2: atan2(y, x), pow(x, p), mod(x, m), step(edge, x)"),
    ("min max", "2 or more"),
    ("clamp lerp smoothstep", "3: clamp(x, lo, hi), lerp(a, b, t), smoothstep(lo, hi, x)"),
    ("length2", "2: length2(x, y) = sqrt(x*x + y*y)"),
    ("rand", "1 or 2: a fixed random number in 0..1 for these inputs"),
    ("noise", "1 or 2: smooth noise in 0..1"),
    ("pingpong", "1: 0 to 1 and back every 2 units"),
    ("deg rad", "1: convert radians to degrees, degrees to radians"),
];

#[derive(Copy, Clone, Debug, PartialEq)]
enum F {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Fract,
    Sign,
    Exp,
    Ln,
    Log10,
    Atan2,
    Pow,
    Mod,
    Step,
    Min,
    Max,
    Clamp,
    Lerp,
    Smoothstep,
    Length2,
    Rand,
    Noise,
    PingPong,
    Deg,
    Rad,
}

fn func(name: &str) -> Option<(F, usize, usize)> {
    use F::*;
    Some(match name {
        "sin" => (Sin, 1, 1),
        "cos" => (Cos, 1, 1),
        "tan" => (Tan, 1, 1),
        "asin" => (Asin, 1, 1),
        "acos" => (Acos, 1, 1),
        "atan" => (Atan, 1, 1),
        "sqrt" => (Sqrt, 1, 1),
        "abs" => (Abs, 1, 1),
        "floor" => (Floor, 1, 1),
        "ceil" => (Ceil, 1, 1),
        "round" => (Round, 1, 1),
        "fract" => (Fract, 1, 1),
        "sign" => (Sign, 1, 1),
        "exp" => (Exp, 1, 1),
        "ln" => (Ln, 1, 1),
        "log10" => (Log10, 1, 1),
        "atan2" => (Atan2, 2, 2),
        "pow" => (Pow, 2, 2),
        "mod" => (Mod, 2, 2),
        "step" => (Step, 2, 2),
        "min" => (Min, 2, 64),
        "max" => (Max, 2, 64),
        "clamp" => (Clamp, 3, 3),
        "lerp" | "mix" => (Lerp, 3, 3),
        "smoothstep" => (Smoothstep, 3, 3),
        "length2" | "hypot" => (Length2, 2, 2),
        "rand" => (Rand, 1, 2),
        "noise" => (Noise, 1, 2),
        "pingpong" => (PingPong, 1, 1),
        "deg" => (Deg, 1, 1),
        "rad" => (Rad, 1, 1),
        _ => return None,
    })
}

#[derive(Copy, Clone, Debug, PartialEq)]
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
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Num(f64),
    Var(usize),
    Neg(Box<Node>),
    Not(Box<Node>),
    Bin(Op, Box<Node>, Box<Node>),
    Cond(Box<Node>, Box<Node>, Box<Node>),
    Call(F, Vec<Node>),
}

/// A compiled formula.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    root: Node,
    src: String,
    #[allow(dead_code)]
    vars: usize,
}

impl Expr {
    /// Compile `src`, where variables are the names in `vars` (looked up by position at
    /// evaluation). Errors say where and what went wrong.
    pub fn parse(src: &str, vars: &[&str]) -> Result<Expr, String> {
        let toks = lex(src)?;
        let mut p = Parser { toks, pos: 0, vars, src };
        let root = p.ternary()?;
        if p.pos < p.toks.len() {
            return Err(p.err(&format!("unexpected {}", p.toks[p.pos].0.describe())));
        }
        Ok(Expr { root: fold(root), src: src.to_string(), vars: vars.len() })
    }

    /// The source text.
    pub fn source(&self) -> &str {
        &self.src
    }

    /// Whether the formula uses no variables (it is a constant).
    pub fn is_const(&self) -> bool {
        matches!(self.root, Node::Num(_))
    }

    /// Evaluate with variable values in the order given to [`Expr::parse`]. Missing values
    /// count as 0. Never panics; may return NaN or infinity (e.g. `1/0`).
    pub fn eval(&self, vals: &[f64]) -> f64 {
        eval(&self.root, vals)
    }
}

fn truth(b: bool) -> f64 {
    if b {
        1.0
    } else {
        0.0
    }
}

fn eval(n: &Node, v: &[f64]) -> f64 {
    match n {
        Node::Num(x) => *x,
        Node::Var(i) => v.get(*i).copied().unwrap_or(0.0),
        Node::Neg(a) => -eval(a, v),
        Node::Not(a) => truth(eval(a, v) == 0.0),
        Node::Cond(c, a, b) => {
            if eval(c, v) != 0.0 {
                eval(a, v)
            } else {
                eval(b, v)
            }
        }
        Node::Bin(op, a, b) => {
            let x = eval(a, v);
            match op {
                Op::And => return truth(x != 0.0 && eval(b, v) != 0.0),
                Op::Or => return truth(x != 0.0 || eval(b, v) != 0.0),
                _ => {}
            }
            let y = eval(b, v);
            match op {
                Op::Add => x + y,
                Op::Sub => x - y,
                Op::Mul => x * y,
                Op::Div => x / y,
                Op::Rem => x - y * (x / y).floor(),
                Op::Pow => x.powf(y),
                Op::Lt => truth(x < y),
                Op::Le => truth(x <= y),
                Op::Gt => truth(x > y),
                Op::Ge => truth(x >= y),
                Op::Eq => truth(x == y),
                Op::Ne => truth(x != y),
                Op::And | Op::Or => unreachable!(),
            }
        }
        Node::Call(f, args) => {
            let a = |i: usize| eval(&args[i], v);
            match f {
                F::Sin => a(0).sin(),
                F::Cos => a(0).cos(),
                F::Tan => a(0).tan(),
                F::Asin => a(0).asin(),
                F::Acos => a(0).acos(),
                F::Atan => a(0).atan(),
                F::Sqrt => a(0).sqrt(),
                F::Abs => a(0).abs(),
                F::Floor => a(0).floor(),
                F::Ceil => a(0).ceil(),
                F::Round => a(0).round(),
                F::Fract => {
                    let x = a(0);
                    x - x.floor()
                }
                F::Sign => {
                    let x = a(0);
                    if x > 0.0 {
                        1.0
                    } else if x < 0.0 {
                        -1.0
                    } else {
                        0.0
                    }
                }
                F::Exp => a(0).exp(),
                F::Ln => a(0).ln(),
                F::Log10 => a(0).log10(),
                F::Atan2 => a(0).atan2(a(1)),
                F::Pow => a(0).powf(a(1)),
                F::Mod => {
                    let (x, m) = (a(0), a(1));
                    x - m * (x / m).floor()
                }
                F::Step => truth(a(1) >= a(0)),
                F::Min => args.iter().map(|n| eval(n, v)).fold(f64::INFINITY, f64::min),
                F::Max => args.iter().map(|n| eval(n, v)).fold(f64::NEG_INFINITY, f64::max),
                F::Clamp => a(0).max(a(1)).min(a(2)),
                F::Lerp => {
                    let (x, y) = (a(0), a(1));
                    x + (y - x) * a(2)
                }
                F::Smoothstep => math::smoothstep(a(0), a(1), a(2)),
                F::Length2 => a(0).hypot(a(1)),
                F::Rand => {
                    let y = if args.len() > 1 { a(1) } else { 0.0 };
                    math::rand01(0x5eed, a(0).to_bits(), y.to_bits())
                }
                F::Noise => {
                    if args.len() > 1 {
                        math::noise2(a(0), a(1), 0x5eed)
                    } else {
                        math::noise1(a(0), 0x5eed)
                    }
                }
                F::PingPong => {
                    let x = a(0).rem_euclid(2.0);
                    if x > 1.0 {
                        2.0 - x
                    } else {
                        x
                    }
                }
                F::Deg => a(0).to_degrees(),
                F::Rad => a(0).to_radians(),
            }
        }
    }
}

/// Precompute parts that use no variables.
fn fold(n: Node) -> Node {
    let n = match n {
        Node::Neg(a) => Node::Neg(Box::new(fold(*a))),
        Node::Not(a) => Node::Not(Box::new(fold(*a))),
        Node::Bin(op, a, b) => Node::Bin(op, Box::new(fold(*a)), Box::new(fold(*b))),
        Node::Cond(c, a, b) => Node::Cond(Box::new(fold(*c)), Box::new(fold(*a)), Box::new(fold(*b))),
        Node::Call(f, args) => Node::Call(f, args.into_iter().map(fold).collect()),
        other => other,
    };
    let constant = match &n {
        Node::Neg(a) | Node::Not(a) => matches!(**a, Node::Num(_)),
        Node::Bin(_, a, b) => matches!(**a, Node::Num(_)) && matches!(**b, Node::Num(_)),
        Node::Cond(c, a, b) => [c, a, b].iter().all(|x| matches!(***x, Node::Num(_))),
        Node::Call(_, args) => args.iter().all(|x| matches!(x, Node::Num(_))),
        _ => false,
    };
    if constant {
        Node::Num(eval(&n, &[]))
    } else {
        n
    }
}

// ------------------------------------------------------------------ lexing and parsing

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Sym(&'static str),
}

impl Tok {
    fn describe(&self) -> String {
        match self {
            Tok::Num(n) => format!("number {n}"),
            Tok::Ident(s) => format!("\"{s}\""),
            Tok::Sym(s) => format!("\"{s}\""),
        }
    }
}

const SYMS: [&str; 22] =
    ["<=", ">=", "==", "!=", "&&", "||", "+", "-", "*", "/", "%", "^", "<", ">", "!", "?", ":", "(", ")", ",", "=", "&"];

fn lex(src: &str) -> Result<Vec<(Tok, usize)>, String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                let mut j = i + 1;
                if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
                    j += 1;
                }
                if j < b.len() && b[j].is_ascii_digit() {
                    i = j;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let s = &src[start..i];
            let n = s.parse::<f64>().map_err(|_| format!("bad number \"{s}\" at {}", start + 1))?;
            out.push((Tok::Num(n), start));
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push((Tok::Ident(src[start..i].to_string()), start));
        } else if let Some(s) = SYMS.iter().find(|s| src[i..].starts_with(**s)) {
            if *s == "=" || *s == "&" {
                return Err(format!("\"{s}\" at {} is not an operator; did you mean \"{s}{s}\"?", i + 1));
            }
            out.push((Tok::Sym(s), i));
            i += s.len();
        } else {
            let ch = src[i..].chars().next().unwrap_or('?');
            return Err(format!("unexpected character '{ch}' at {}", i + 1));
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: Vec<(Tok, usize)>,
    pos: usize,
    vars: &'a [&'a str],
    src: &'a str,
}

impl Parser<'_> {
    fn err(&self, msg: &str) -> String {
        let at = self.toks.get(self.pos).map(|t| t.1 + 1).unwrap_or(self.src.len() + 1);
        format!("{msg} at {at} in \"{}\"", self.src)
    }

    fn peek_sym(&self) -> Option<&'static str> {
        match self.toks.get(self.pos) {
            Some((Tok::Sym(s), _)) => Some(s),
            _ => None,
        }
    }

    fn eat(&mut self, s: &str) -> bool {
        if self.peek_sym() == Some(s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, s: &str) -> Result<(), String> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(self.err(&format!("expected \"{s}\"")))
        }
    }

    fn ternary(&mut self) -> Result<Node, String> {
        let c = self.binary(0)?;
        if self.eat("?") {
            let a = self.ternary()?;
            self.expect(":")?;
            let b = self.ternary()?;
            return Ok(Node::Cond(Box::new(c), Box::new(a), Box::new(b)));
        }
        Ok(c)
    }

    fn binary(&mut self, min: u8) -> Result<Node, String> {
        let mut lhs = self.unary()?;
        loop {
            let Some(s) = self.peek_sym() else { break };
            let (op, prec) = match s {
                "||" => (Op::Or, 1),
                "&&" => (Op::And, 2),
                "==" => (Op::Eq, 3),
                "!=" => (Op::Ne, 3),
                "<" => (Op::Lt, 4),
                "<=" => (Op::Le, 4),
                ">" => (Op::Gt, 4),
                ">=" => (Op::Ge, 4),
                "+" => (Op::Add, 5),
                "-" => (Op::Sub, 5),
                "*" => (Op::Mul, 6),
                "/" => (Op::Div, 6),
                "%" => (Op::Rem, 6),
                _ => break,
            };
            if prec < min {
                break;
            }
            self.pos += 1;
            let rhs = self.binary(prec + 1)?;
            lhs = Node::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Node, String> {
        if self.eat("-") {
            return Ok(Node::Neg(Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.eat("!") {
            return Ok(Node::Not(Box::new(self.unary()?)));
        }
        self.power()
    }

    fn power(&mut self) -> Result<Node, String> {
        let base = self.atom()?;
        if self.eat("^") {
            let exp = self.unary()?; // right-associative; allows 2^-1
            return Ok(Node::Bin(Op::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Node, String> {
        let Some((tok, _)) = self.toks.get(self.pos).cloned() else {
            return Err(self.err("formula ends too soon"));
        };
        self.pos += 1;
        match tok {
            Tok::Num(n) => Ok(Node::Num(n)),
            Tok::Sym("(") => {
                let e = self.ternary()?;
                self.expect(")")?;
                Ok(e)
            }
            Tok::Ident(name) => {
                if self.peek_sym() == Some("(") {
                    self.pos += 1;
                    let Some((f, lo, hi)) = func(&name) else {
                        self.pos -= 2;
                        return Err(self.err(&format!("unknown function \"{name}\"; functions: {}", all_functions())));
                    };
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.ternary()?);
                            if self.eat(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    if args.len() < lo || args.len() > hi {
                        let want = if lo == hi { lo.to_string() } else if hi > 3 { format!("{lo} or more") } else { format!("{lo} or {hi}") };
                        self.pos -= 1;
                        return Err(self.err(&format!("{name} takes {want} arguments, got {}", args.len())));
                    }
                    return Ok(Node::Call(f, args));
                }
                if let Some(i) = self.vars.iter().position(|v| *v == name) {
                    return Ok(Node::Var(i));
                }
                match name.as_str() {
                    "pi" => Ok(Node::Num(std::f64::consts::PI)),
                    "tau" => Ok(Node::Num(std::f64::consts::TAU)),
                    "e" => Ok(Node::Num(std::f64::consts::E)),
                    "true" => Ok(Node::Num(1.0)),
                    "false" => Ok(Node::Num(0.0)),
                    _ => {
                        self.pos -= 1;
                        let vars = if self.vars.is_empty() { "none".to_string() } else { self.vars.join(", ") };
                        Err(self.err(&format!("unknown name \"{name}\"; variables here: {vars}; constants: pi, tau, e")))
                    }
                }
            }
            other => {
                self.pos -= 1;
                Err(self.err(&format!("unexpected {}", other.describe())))
            }
        }
    }
}

fn all_functions() -> String {
    FUNCTIONS.iter().flat_map(|(names, _)| names.split(' ')).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(s: &str) -> f64 {
        Expr::parse(s, &["t", "x"]).unwrap().eval(&[2.0, 3.0])
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(ev("1 + 2 * 3"), 7.0);
        assert_eq!(ev("(1 + 2) * 3"), 9.0);
        assert_eq!(ev("-2 ^ 2"), -4.0);
        assert_eq!(ev("2 ^ 3 ^ 2"), 512.0);
        assert_eq!(ev("2 ^ -1"), 0.5);
        assert_eq!(ev("-7 % 3"), 2.0);
        assert_eq!(ev("t * x + 1e1"), 16.0);
        assert_eq!(ev("t > 1 && x < 3 ? 10 : 20"), 20.0);
        assert_eq!(ev("t == 2 || 0 ? 1 : 0"), 1.0);
        assert_eq!(ev("!0 + !5"), 1.0);
        assert_eq!(ev("max(1, x, t, -4)"), 3.0);
        assert_eq!(ev("clamp(x, 0, 1) + lerp(0, 10, .5)"), 6.0);
        assert!((ev("sin(pi / 2)") - 1.0).abs() < 1e-12);
        assert_eq!(ev("pingpong(1.25)"), 0.75);
        assert_eq!(ev("rand(t)"), ev("rand(2)"));
    }

    #[test]
    fn folds_constants() {
        assert!(Expr::parse("2 * pi + sin(0)", &[]).unwrap().is_const());
        assert!(!Expr::parse("2 * t", &["t"]).unwrap().is_const());
    }

    #[test]
    fn errors_are_helpful() {
        let e = Expr::parse("t + y", &["t"]).unwrap_err();
        assert!(e.contains("unknown name \"y\"") && e.contains("at 5") && e.contains("variables here: t"), "{e}");
        assert!(Expr::parse("sinn(t)", &["t"]).unwrap_err().contains("unknown function \"sinn\""));
        assert!(Expr::parse("clamp(t, 1)", &["t"]).unwrap_err().contains("takes 3 arguments, got 2"));
        assert!(Expr::parse("t = 1", &["t"]).unwrap_err().contains("did you mean \"==\""));
        assert!(Expr::parse("(t + 1", &["t"]).unwrap_err().contains("expected \")\""));
        assert!(Expr::parse("t +", &["t"]).unwrap_err().contains("ends too soon"));
        assert!(Expr::parse("t 2", &["t"]).unwrap_err().contains("unexpected number 2"));
    }
}
