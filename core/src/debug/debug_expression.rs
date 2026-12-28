//! Expressions for breakpoint conditions, log points, watches and addresses.
//!
//!   A == $20 && [&70] != 0       registers, flags, memory
//!   {&FFFE}                      a little-endian word
//!   PC >= &8000 && X < 3
//!   OSWRCH                       a symbol, if the context knows it
//!
//! Numbers: &FF or $FF or 0xFF (hex), %1010 (binary), 42 (decimal). Names: A X Y S P PC, the flags C Z I D V N, CYCLES;
//! anything else is looked up as a symbol. Operators, loosest first: || && == != < > <= >= | ^ & << >> + - * / % and the
//! unary ! - ~. Values are integers; true is non-zero.

use std::fmt;

/// What an expression can see.
pub trait Context {
    /// By its name in upper case.
    fn register(&self, name: &str) -> Option<i64>;
    fn read_byte(&self, address: u16) -> u8;
    fn symbol(&self, _name: &str) -> Option<i64> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for EvaluationError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct DebugExpression {
    source: String,
    root: Node,
}

#[derive(Clone, Debug)]
enum Node {
    Number(i64),
    Name(String),
    Byte(Box<Node>),
    Word(Box<Node>),
    Unary(&'static str, Box<Node>),
    Binary(&'static str, Box<Node>, Box<Node>),
}

impl fmt::Display for DebugExpression {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.source)
    }
}

impl DebugExpression {
    pub fn parse(source: &str) -> Result<Self, ParseError> {
        let mut parser = Parser { tokens: tokenise(source)?, index: 0, depth: 0 };
        let root = parser.binary(0)?;
        match parser.peek() {
            Some(token) => Err(ParseError(format!("unexpected {} in \"{source}\"", token.text()))),
            None => Ok(DebugExpression { source: source.to_string(), root }),
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn evaluate(&self, context: &impl Context) -> Result<i64, EvaluationError> {
        evaluate(&self.root, context)
    }

    /// True if the expression is non-zero.
    pub fn is_true(&self, context: &impl Context) -> Result<bool, EvaluationError> {
        Ok(self.evaluate(context)? != 0)
    }
}

fn evaluate(node: &Node, c: &impl Context) -> Result<i64, EvaluationError> {
    Ok(match node {
        Node::Number(n) => *n,
        Node::Name(name) => c
            .register(&name.to_uppercase())
            .or_else(|| c.symbol(name))
            .ok_or_else(|| EvaluationError(format!("unknown name {name}")))?,
        Node::Byte(address) => c.read_byte(evaluate(address, c)? as u16) as i64,
        Node::Word(address) => {
            let a = evaluate(address, c)? as u16;
            u16::from_le_bytes([c.read_byte(a), c.read_byte(a.wrapping_add(1))]) as i64
        }
        Node::Unary(op, operand) => {
            let v = evaluate(operand, c)?;
            match *op {
                "!" => (v == 0) as i64,
                "-" => v.wrapping_neg(),
                _ => !v,
            }
        }
        Node::Binary(op, lhs, rhs) => {
            let l = evaluate(lhs, c)?;
            // Short circuit.
            match *op {
                "&&" if l == 0 => return Ok(0),
                "||" if l != 0 => return Ok(1),
                _ => {}
            }
            let r = evaluate(rhs, c)?;
            let shift = u32::try_from(r).ok().filter(|&r| r < 63);
            match *op {
                "&&" | "||" => (r != 0) as i64,
                "==" => (l == r) as i64,
                "!=" => (l != r) as i64,
                "<" => (l < r) as i64,
                ">" => (l > r) as i64,
                "<=" => (l <= r) as i64,
                ">=" => (l >= r) as i64,
                "|" => l | r,
                "^" => l ^ r,
                "&" => l & r,
                "<<" => shift.map_or(0, |r| l << r),
                ">>" => shift.map_or(0, |r| l >> r),
                "+" => l.wrapping_add(r),
                "-" => l.wrapping_sub(r),
                "*" => l.wrapping_mul(r),
                _ if r == 0 => return Err(EvaluationError("division by zero".to_string())),
                "/" => l.wrapping_div(r),
                _ => l.wrapping_rem(r),
            }
        }
    })
}

// Lexing

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number { text: String, value: i64 },
    Name(String),
    Op(&'static str),
}

impl Token {
    fn text(&self) -> &str {
        match self {
            Token::Number { text, .. } | Token::Name(text) => text,
            Token::Op(op) => op,
        }
    }
}

const OPERATORS: [&str; 26] = [
    "||", "&&", "==", "!=", "<=", ">=", "<<", ">>", "<", ">", "|", "^", "&", "+", "-", "*", "/", "%", "!", "~", "(",
    ")", "[", "]", "{", "}",
];

fn tokenise(source: &str) -> Result<Vec<Token>, ParseError> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut rest = source;
    while let Some(ch) = rest.chars().next() {
        if ch.is_whitespace() {
            rest = &rest[ch.len_utf8()..];
            continue;
        }
        // After an operand, & is AND; otherwise it starts a hex number.
        let after_operand = match tokens.last() {
            None => false,
            Some(Token::Op(op)) => matches!(*op, ")" | "]" | "}"),
            Some(_) => true,
        };
        let next = rest[ch.len_utf8()..].chars().next();
        // A number's prefix length and base.
        let number = match ch {
            '$' => Some((1, 16)),
            '&' if !after_operand && next.is_some_and(|c| c.is_ascii_hexdigit()) => Some((1, 16)),
            '%' if !after_operand => Some((1, 2)),
            '0' if matches!(next, Some('x' | 'X')) => Some((2, 16)),
            _ if ch.is_numeric() => Some((0, 10)),
            _ => None,
        };
        let length = if let Some((prefix, radix)) = number {
            let digits = rest[prefix..].chars().map_while(|c| c.to_digit(radix));
            let (count, value) =
                digits.fold((0, 0i64), |(n, v), d| (n + 1, v.wrapping_mul(radix as i64).wrapping_add(d as i64)));
            if count == 0 {
                return Err(ParseError(format!("bad number in \"{source}\"")));
            }
            tokens.push(Token::Number { text: rest[..prefix + count].to_string(), value });
            prefix + count
        } else if ch.is_alphabetic() || matches!(ch, '_' | '.' | '@') {
            let end = rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '@')));
            let name = &rest[..end.unwrap_or(rest.len())];
            tokens.push(Token::Name(name.to_string()));
            name.len()
        } else if let Some(op) = OPERATORS.iter().find(|op| rest.starts_with(**op)) {
            tokens.push(Token::Op(op));
            op.len()
        } else {
            return Err(ParseError(format!("unexpected \"{ch}\" in \"{source}\"")));
        };
        rest = &rest[length..];
    }
    Ok(tokens)
}

// Parsing

struct Parser {
    tokens: Vec<Token>,
    index: usize,
    /// How deep in brackets and unary operators.
    depth: usize,
}

const LEVELS: [&[&str]; 9] = [
    &["||"],
    &["&&"],
    &["==", "!=", "<", ">", "<=", ">="],
    &["|"],
    &["^"],
    &["&"],
    &["<<", ">>"],
    &["+", "-"],
    &["*", "/", "%"],
];

const MAX_DEPTH: usize = 200;

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.index)
    }

    fn take(&mut self, ops: &[&str]) -> Option<&'static str> {
        match self.peek() {
            Some(&Token::Op(op)) if ops.contains(&op) => {
                self.index += 1;
                Some(op)
            }
            _ => None,
        }
    }

    fn binary(&mut self, level: usize) -> Result<Node, ParseError> {
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut lhs = self.binary(level + 1)?;
        while let Some(op) = self.take(LEVELS[level]) {
            lhs = Node::Binary(op, Box::new(lhs), Box::new(self.binary(level + 1)?));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Node, ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(ParseError("too many brackets".to_string()));
        }
        let node = match self.take(&["!", "-", "~"]) {
            Some(op) => Node::Unary(op, Box::new(self.unary()?)),
            None => self.primary()?,
        };
        self.depth -= 1;
        Ok(node)
    }

    fn primary(&mut self) -> Result<Node, ParseError> {
        let token = self.peek().cloned().ok_or_else(|| ParseError("expression ends early".to_string()))?;
        self.index += 1;
        match token {
            Token::Number { value, .. } => Ok(Node::Number(value)),
            Token::Name(name) => Ok(Node::Name(name)),
            Token::Op("(") => self.bracketed(")"),
            Token::Op("[") => Ok(Node::Byte(Box::new(self.bracketed("]")?))),
            Token::Op("{") => Ok(Node::Word(Box::new(self.bracketed("}")?))),
            Token::Op(op) => Err(ParseError(format!("unexpected {op}"))),
        }
    }

    fn bracketed(&mut self, close: &str) -> Result<Node, ParseError> {
        let inner = self.binary(0)?;
        self.take(&[close]).ok_or_else(|| ParseError(format!("missing {close}")))?;
        Ok(inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Machine;
    impl Context for Machine {
        fn register(&self, name: &str) -> Option<i64> {
            match name {
                "A" => Some(0x20),
                "PC" => Some(0x8000),
                _ => None,
            }
        }
        fn read_byte(&self, address: u16) -> u8 {
            address as u8
        }
        fn symbol(&self, name: &str) -> Option<i64> {
            (name == "oswrch").then_some(0xFFEE)
        }
    }

    fn value(source: &str) -> Result<i64, String> {
        let expression = DebugExpression::parse(source).map_err(|e| e.0)?;
        expression.evaluate(&Machine).map_err(|e| e.0)
    }

    #[test]
    fn expressions_evaluate() {
        for (source, expected) in [
            ("A == $20 && [&70] == &70", 1),
            ("{&1234}", 0x3534),
            ("A&&20", 1),
            ("A & &F0", 0x20),
            ("1 + 2 * 3 - 4 / 2", 5),
            ("%101 << 2 | 1", 21),
            ("-1 >> 4", -1),
            ("!0 + ~0", 0),
            ("oswrch", 0xFFEE),
            ("0x10 % 7", 2),
            ("1 || nothing", 1),
            ("(1 < 2) == (PC >= &8000)", 1),
        ] {
            assert_eq!(value(source), Ok(expected), "{source}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        assert_eq!(value("1 +"), Err("expression ends early".to_string()));
        assert_eq!(value("(1"), Err("missing )".to_string()));
        assert_eq!(value("1 2"), Err("unexpected 2 in \"1 2\"".to_string()));
        assert_eq!(value("$"), Err("bad number in \"$\"".to_string()));
        assert_eq!(value("1 / 0"), Err("division by zero".to_string()));
        assert_eq!(value("nothing"), Err("unknown name nothing".to_string()));
        assert_eq!(value("1 ? 2"), Err("unexpected \"?\" in \"1 ? 2\"".to_string()));
        assert_eq!(value(&"(".repeat(100_000)), Err("too many brackets".to_string()));
    }
}
