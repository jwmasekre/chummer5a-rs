//! The part of XPath 1.0 that custom data files use to say what they change:
//! `name = 'Ares Predator V' and not(weight)`, `count(specs/spec[. = 'X']) = 0`.
//!
//! What is not understood is an error, never a quiet mismatch.

use crate::dom::{Element, Node};

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Text(String),
    Number(f64),
    Path(Vec<Step>),
    Call(Function, Vec<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Negative(Box<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Add,
    Subtract,
    Times,
    Divide,
    Modulo,
    Union,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Function {
    Not,
    Count,
    Contains,
    StartsWith,
    Substring,
    SubstringBefore,
    SubstringAfter,
    StringLength,
    NormalizeSpace,
    Translate,
    Concat,
    String,
    Number,
    Boolean,
    True,
    False,
    Name,
    Position,
    Last,
    Sum,
    Floor,
    Ceiling,
    Round,
}

const FUNCTIONS: [(&str, Function, usize, usize); 24] = [
    ("not", Function::Not, 1, 1),
    ("count", Function::Count, 1, 1),
    ("contains", Function::Contains, 2, 2),
    ("starts-with", Function::StartsWith, 2, 2),
    ("substring", Function::Substring, 2, 3),
    ("substring-before", Function::SubstringBefore, 2, 2),
    ("substring-after", Function::SubstringAfter, 2, 2),
    ("string-length", Function::StringLength, 0, 1),
    ("normalize-space", Function::NormalizeSpace, 0, 1),
    ("translate", Function::Translate, 3, 3),
    ("concat", Function::Concat, 2, usize::MAX),
    ("string", Function::String, 0, 1),
    ("number", Function::Number, 0, 1),
    ("boolean", Function::Boolean, 1, 1),
    ("true", Function::True, 0, 0),
    ("false", Function::False, 0, 0),
    ("name", Function::Name, 0, 0),
    ("local-name", Function::Name, 0, 0),
    ("position", Function::Position, 0, 0),
    ("last", Function::Last, 0, 0),
    ("sum", Function::Sum, 1, 1),
    ("floor", Function::Floor, 1, 1),
    ("ceiling", Function::Ceiling, 1, 1),
    ("round", Function::Round, 1, 1),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Axis {
    Child,
    Itself,
    Attribute,
    Descendant,
    DescendantOrSelf,
}

#[derive(Debug, Clone, PartialEq)]
struct Step {
    axis: Axis,
    /// `*` for any name, `text()` for the text.
    test: String,
    filters: Vec<Expr>,
}

/// A condition on an element, ready to be asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter(Expr);

impl Filter {
    pub fn parse(source: &str) -> Result<Filter, String> {
        let mut p = Parser { tokens: tokens(source)?, at: 0, depth: 0 };
        let e = p.or()?;
        match p.tokens.get(p.at) {
            None => Ok(Filter(e)),
            Some(t) => Err(format!("{} is not expected here", t.shown())),
        }
    }

    /// Whether the element, which is number `position` of `last`, matches.
    pub fn matches(&self, e: &Element, position: usize, last: usize) -> bool {
        keeps(&self.0, Item::Element(e), position, last)
    }
}

/// Writes a text the way XPath reads it, whichever quotes it contains.
pub fn quoted(text: &str) -> String {
    if !text.contains('\'') {
        return format!("'{text}'");
    }
    if !text.contains('"') {
        return format!("\"{text}\"");
    }
    let parts: Vec<String> = text.split('\'').map(|p| format!("'{p}'")).collect();
    format!("concat({})", parts.join(", \"'\", "))
}

// Reading an expression.

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Text(String),
    Number(f64),
    Name(String),
    Sign(&'static str),
}

impl Token {
    fn shown(&self) -> String {
        match self {
            Token::Text(t) => format!("'{t}'"),
            Token::Number(n) => n.to_string(),
            Token::Name(n) => n.clone(),
            Token::Sign(s) => s.to_string(),
        }
    }
}

const SIGNS: [&str; 23] = [
    "::", "//", "..", "!=", "<=", ">=", "(", ")", "[", "]", ",", "@", "/", ".", "=", "<", ">", "+", "-", "*",
    "|", "$", ":",
];

fn tokens(source: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut rest = source.trim_start();
    while let Some(c) = rest.chars().next() {
        let digits = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
        if c == '\'' || c == '"' {
            let (text, after) = rest[1..].split_once(c).ok_or("a text in quotes does not end")?;
            out.push(Token::Text(text.into()));
            rest = after;
        } else if digits(rest) || (c == '.' && digits(&rest[1..])) {
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
            let n = rest[..end].parse().map_err(|_| format!("{} is not a number", &rest[..end]))?;
            out.push(Token::Number(n));
            rest = &rest[end..];
        } else if c.is_alphabetic() || c == '_' {
            let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
            let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
            out.push(Token::Name(rest[..end].into()));
            rest = &rest[end..];
        } else {
            let s =
                SIGNS.iter().find(|s| rest.starts_with(**s)).ok_or(format!("{c} is not expected here"))?;
            out.push(Token::Sign(s));
            rest = &rest[s.len()..];
        }
        rest = rest.trim_start();
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

type Parsed = Result<Expr, String>;

impl Parser {
    fn sign(&mut self, s: &str) -> bool {
        let yes = matches!(self.tokens.get(self.at), Some(Token::Sign(t)) if *t == s);
        self.at += usize::from(yes);
        yes
    }

    fn need(&mut self, s: &str) -> Result<(), String> {
        if self.sign(s) {
            return Ok(());
        }
        Err(match self.tokens.get(self.at) {
            Some(t) => format!("{s} is missing before {}", t.shown()),
            None => format!("{s} is missing at the end"),
        })
    }

    /// A word such as `and`, where an operator is expected.
    fn word(&mut self, w: &str) -> bool {
        let yes = matches!(self.tokens.get(self.at), Some(Token::Name(t)) if t == w);
        self.at += usize::from(yes);
        yes
    }

    fn chain(
        &mut self,
        next: fn(&mut Parser) -> Parsed,
        operator: impl Fn(&mut Parser) -> Option<Op>,
    ) -> Parsed {
        let mut left = next(self)?;
        while let Some(op) = operator(self) {
            left = Expr::Binary(op, Box::new(left), Box::new(next(self)?));
        }
        Ok(left)
    }

    fn or(&mut self) -> Parsed {
        self.depth += 1;
        if self.depth > 60 {
            return Err("this is nested too deeply".into());
        }
        let out = self.chain(Parser::and, |p| p.word("or").then_some(Op::Or));
        self.depth -= 1;
        out
    }

    fn and(&mut self) -> Parsed {
        self.chain(Parser::equality, |p| p.word("and").then_some(Op::And))
    }

    fn equality(&mut self) -> Parsed {
        self.chain(Parser::relation, |p| {
            let all = [("=", Op::Equal), ("!=", Op::NotEqual)];
            all.into_iter().find(|(s, _)| p.sign(s)).map(|x| x.1)
        })
    }

    fn relation(&mut self) -> Parsed {
        self.chain(Parser::sum, |p| {
            let all = [("<=", Op::LessEqual), (">=", Op::GreaterEqual), ("<", Op::Less), (">", Op::Greater)];
            all.into_iter().find(|(s, _)| p.sign(s)).map(|x| x.1)
        })
    }

    fn sum(&mut self) -> Parsed {
        self.chain(Parser::product, |p| {
            let all = [("+", Op::Add), ("-", Op::Subtract)];
            all.into_iter().find(|(s, _)| p.sign(s)).map(|x| x.1)
        })
    }

    fn product(&mut self) -> Parsed {
        self.chain(Parser::negative, |p| {
            let word = |p: &mut Parser| p.word("mod").then_some(Op::Modulo);
            p.sign("*").then_some(Op::Times).or(p.word("div").then_some(Op::Divide)).or_else(|| word(p))
        })
    }

    fn negative(&mut self) -> Parsed {
        let mut times = 0;
        while self.sign("-") {
            times += 1;
        }
        let e = self.chain(Parser::primary, |p| p.sign("|").then_some(Op::Union))?;
        Ok(match times {
            0 => e,
            n if n % 2 == 1 => Expr::Negative(Box::new(e)),
            _ => Expr::Call(Function::Number, vec![e]),
        })
    }

    fn primary(&mut self) -> Parsed {
        match self.tokens.get(self.at).cloned() {
            Some(Token::Text(t)) => {
                self.at += 1;
                Ok(Expr::Text(t))
            }
            Some(Token::Number(n)) => {
                self.at += 1;
                Ok(Expr::Number(n))
            }
            Some(Token::Sign("(")) => {
                self.at += 1;
                let e = self.or()?;
                self.need(")")?;
                Ok(e)
            }
            Some(Token::Name(n))
                if n != "text" && self.tokens.get(self.at + 1) == Some(&Token::Sign("(")) =>
            {
                self.at += 2;
                self.call(&n)
            }
            Some(_) => self.path(),
            None => Err("the condition ends too early".into()),
        }
    }

    fn call(&mut self, name: &str) -> Parsed {
        let f = FUNCTIONS.iter().find(|f| f.0 == name);
        let (_, function, least, most) = f.ok_or(format!("{name}() is not supported"))?;
        let mut args = Vec::new();
        if !self.sign(")") {
            loop {
                args.push(self.or()?);
                if !self.sign(",") {
                    break;
                }
            }
            self.need(")")?;
        }
        if args.len() < *least || args.len() > *most {
            return Err(format!("{name}() has the wrong number of values"));
        }
        if matches!(function, Function::Count | Function::Sum) && !is_set(&args[0]) {
            return Err(format!("{name}() needs a path"));
        }
        Ok(Expr::Call(*function, args))
    }

    fn path(&mut self) -> Parsed {
        let mut steps = Vec::new();
        if matches!(self.tokens.get(self.at), Some(Token::Sign("/" | "//"))) {
            return Err("paths from the top of the file are not supported in a condition".into());
        }
        loop {
            steps.push(self.step()?);
            if self.sign("//") {
                steps.push(Step { axis: Axis::DescendantOrSelf, test: "*".into(), filters: Vec::new() });
            } else if !self.sign("/") {
                return Ok(Expr::Path(steps));
            }
        }
    }

    fn step(&mut self) -> Result<Step, String> {
        let mut axis = Axis::Child;
        let mut test = "*".to_string();
        if self.sign("..") {
            return Err("going up with .. is not supported".into());
        } else if self.sign(".") {
            axis = Axis::Itself;
        } else {
            if self.sign("@") {
                axis = Axis::Attribute;
            } else if self.tokens.get(self.at + 1) == Some(&Token::Sign("::")) {
                let name = self.tokens[self.at].shown();
                axis = match name.as_str() {
                    "child" => Axis::Child,
                    "self" => Axis::Itself,
                    "attribute" => Axis::Attribute,
                    "descendant" => Axis::Descendant,
                    "descendant-or-self" => Axis::DescendantOrSelf,
                    _ => return Err(format!("{name}:: is not supported")),
                };
                self.at += 2;
            }
            match self.tokens.get(self.at).cloned() {
                Some(Token::Sign("*")) => self.at += 1,
                Some(Token::Name(n)) => {
                    self.at += 1;
                    test = n;
                    if self.sign("(") {
                        self.need(")")?;
                        match test.as_str() {
                            "text" => test = "text()".into(),
                            "node" => test = "*".into(),
                            _ => return Err(format!("{test}() is not supported in a path")),
                        }
                    }
                }
                Some(t) => return Err(format!("{} is not expected here", t.shown())),
                None => return Err("the condition ends too early".into()),
            }
        }
        let mut filters = Vec::new();
        while self.sign("[") {
            filters.push(self.or()?);
            self.need("]")?;
        }
        Ok(Step { axis, test, filters })
    }
}

fn is_set(e: &Expr) -> bool {
    match e {
        Expr::Path(_) => true,
        Expr::Binary(Op::Union, a, b) => is_set(a) && is_set(b),
        _ => false,
    }
}

// Asking it.

#[derive(Debug, Clone, Copy)]
enum Item<'a> {
    Element(&'a Element),
    /// An attribute or a piece of text.
    Text(&'a str),
}

impl Item<'_> {
    fn text(&self) -> String {
        fn all(e: &Element, out: &mut String) {
            for n in &e.nodes {
                match n {
                    Node::Element(e) => all(e, out),
                    Node::Text(t) => out.push_str(t),
                }
            }
        }
        match self {
            Item::Text(t) => t.to_string(),
            Item::Element(e) => {
                let mut out = String::new();
                all(e, &mut out);
                out
            }
        }
    }
}

enum Value<'a> {
    Set(Vec<Item<'a>>),
    Text(String),
    Number(f64),
    Truth(bool),
}

fn number(s: &str) -> f64 {
    let s = s.trim();
    // Rust also reads "inf" and "1e5", which XPath does not.
    if s.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-')) {
        s.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

impl Value<'_> {
    fn truth(&self) -> bool {
        match self {
            Value::Set(s) => !s.is_empty(),
            Value::Text(t) => !t.is_empty(),
            Value::Number(n) => *n != 0.0 && !n.is_nan(),
            Value::Truth(b) => *b,
        }
    }

    fn text(&self) -> String {
        match self {
            Value::Set(s) => s.first().map(Item::text).unwrap_or_default(),
            Value::Text(t) => t.clone(),
            Value::Number(n) => n.to_string(),
            Value::Truth(b) => b.to_string(),
        }
    }

    fn number(&self) -> f64 {
        match self {
            Value::Number(n) => *n,
            Value::Truth(b) => f64::from(u8::from(*b)),
            other => number(&other.text()),
        }
    }
}

fn compare(op: Op, a: &Value, b: &Value) -> bool {
    // A set matches if anything in it does.
    let each = |v: &Value| match v {
        Value::Set(s) => s.iter().map(|i| Value::Text(i.text())).collect(),
        Value::Text(t) => vec![Value::Text(t.clone())],
        Value::Number(n) => vec![Value::Number(*n)],
        Value::Truth(t) => vec![Value::Truth(*t)],
    };
    if matches!(a, Value::Truth(_)) || matches!(b, Value::Truth(_)) {
        return match op {
            Op::Equal => a.truth() == b.truth(),
            Op::NotEqual => a.truth() != b.truth(),
            _ => ordered(op, a.number(), b.number()),
        };
    }
    let (left, right): (Vec<Value>, Vec<Value>) = (each(a), each(b));
    left.iter().any(|a| {
        right.iter().any(|b| match (op, a, b) {
            (Op::Equal, Value::Text(a), Value::Text(b)) => a == b,
            (Op::NotEqual, Value::Text(a), Value::Text(b)) => a != b,
            _ => ordered(op, a.number(), b.number()),
        })
    })
}

fn ordered(op: Op, a: f64, b: f64) -> bool {
    match op {
        Op::Equal => a == b,
        Op::NotEqual => a != b,
        Op::Less => a < b,
        Op::LessEqual => a <= b,
        Op::Greater => a > b,
        Op::GreaterEqual => a >= b,
        _ => false,
    }
}

fn select<'a>(steps: &[Step], from: Item<'a>) -> Vec<Item<'a>> {
    let mut now = vec![from];
    for s in steps {
        let mut next = Vec::new();
        for item in now {
            let mut found = Vec::new();
            let fits = |e: &Element| s.test == "*" || e.name == s.test;
            match (item, s.axis) {
                (Item::Text(_), Axis::Itself | Axis::DescendantOrSelf) if s.test == "*" => found.push(item),
                (Item::Text(_), _) => {}
                (Item::Element(e), Axis::Attribute) => {
                    let all = e.attrs.iter().filter(|(k, _)| s.test == "*" || *k == s.test);
                    found.extend(all.map(|(_, v)| Item::Text(v)));
                }
                (Item::Element(e), Axis::Child) if s.test == "text()" => {
                    let texts = e.nodes.iter().filter_map(|n| match n {
                        Node::Text(t) => Some(Item::Text(t)),
                        Node::Element(_) => None,
                    });
                    found.extend(texts);
                }
                (Item::Element(e), Axis::Child) => {
                    found.extend(e.children().filter(|e| fits(e)).map(Item::Element));
                }
                (Item::Element(e), Axis::Itself) => found.extend(fits(e).then_some(item)),
                (Item::Element(e), Axis::Descendant | Axis::DescendantOrSelf) => {
                    fn all<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
                        for c in e.children() {
                            out.push(c);
                            all(c, out);
                        }
                    }
                    let mut every = Vec::new();
                    if s.axis == Axis::DescendantOrSelf {
                        every.push(e);
                    }
                    all(e, &mut every);
                    found.extend(every.into_iter().filter(|e| fits(e)).map(Item::Element));
                }
            }
            for f in &s.filters {
                let last = found.len();
                let mut i = 0;
                found.retain(|x| {
                    i += 1;
                    keeps(f, *x, i, last)
                });
            }
            next.extend(found);
        }
        now = next;
    }
    now
}

fn keeps(filter: &Expr, item: Item, position: usize, last: usize) -> bool {
    match eval(filter, item, position, last) {
        Value::Number(n) => n == position as f64,
        v => v.truth(),
    }
}

fn eval<'a>(e: &Expr, item: Item<'a>, position: usize, last: usize) -> Value<'a> {
    let of = |e: &Expr| eval(e, item, position, last);
    match e {
        Expr::Text(t) => Value::Text(t.clone()),
        Expr::Number(n) => Value::Number(*n),
        Expr::Path(steps) => Value::Set(select(steps, item)),
        Expr::Negative(e) => Value::Number(-of(e).number()),
        Expr::Binary(op, a, b) => match op {
            Op::Or => Value::Truth(of(a).truth() || of(b).truth()),
            Op::And => Value::Truth(of(a).truth() && of(b).truth()),
            Op::Add => Value::Number(of(a).number() + of(b).number()),
            Op::Subtract => Value::Number(of(a).number() - of(b).number()),
            Op::Times => Value::Number(of(a).number() * of(b).number()),
            Op::Divide => Value::Number(of(a).number() / of(b).number()),
            Op::Modulo => Value::Number(of(a).number() % of(b).number()),
            Op::Union => match (of(a), of(b)) {
                (Value::Set(mut a), Value::Set(b)) => {
                    a.extend(b);
                    Value::Set(a)
                }
                (a, _) => a,
            },
            _ => Value::Truth(compare(*op, &of(a), &of(b))),
        },
        Expr::Call(f, args) => {
            let text = |i: usize| args.get(i).map_or_else(|| item.text(), |a| of(a).text());
            let num = |i: usize| of(&args[i]).number();
            match f {
                Function::Not => Value::Truth(!of(&args[0]).truth()),
                Function::Boolean => Value::Truth(of(&args[0]).truth()),
                Function::Count => match of(&args[0]) {
                    Value::Set(s) => Value::Number(s.len() as f64),
                    _ => Value::Number(f64::NAN),
                },
                Function::Sum => match of(&args[0]) {
                    Value::Set(s) => Value::Number(s.iter().map(|i| number(&i.text())).sum()),
                    _ => Value::Number(f64::NAN),
                },
                Function::Contains => Value::Truth(text(0).contains(&text(1))),
                Function::StartsWith => Value::Truth(text(0).starts_with(&text(1))),
                Function::Substring => {
                    // Counts from 1, and rounds.
                    let from = (num(1) + 0.5).floor();
                    let to = if args.len() > 2 { from + (num(2) + 0.5).floor() } else { f64::INFINITY };
                    let whole = text(0);
                    let kept = whole.chars().zip(1..).filter(|(_, i)| {
                        let i = f64::from(*i);
                        i >= from && i < to
                    });
                    Value::Text(kept.map(|(c, _)| c).collect())
                }
                Function::SubstringBefore => {
                    Value::Text(text(0).split_once(&text(1)).map_or(String::new(), |x| x.0.into()))
                }
                Function::SubstringAfter => {
                    Value::Text(text(0).split_once(&text(1)).map_or(String::new(), |x| x.1.into()))
                }
                Function::StringLength => Value::Number(text(0).chars().count() as f64),
                Function::NormalizeSpace => {
                    Value::Text(text(0).split_whitespace().collect::<Vec<_>>().join(" "))
                }
                Function::Translate => {
                    let (from, to): (Vec<char>, Vec<char>) =
                        (text(1).chars().collect(), text(2).chars().collect());
                    let one = |c: char| match from.iter().position(|f| *f == c) {
                        Some(i) => to.get(i).copied(),
                        None => Some(c),
                    };
                    Value::Text(text(0).chars().filter_map(one).collect())
                }
                Function::Concat => Value::Text((0..args.len()).map(text).collect()),
                Function::String => Value::Text(text(0)),
                Function::Number => Value::Number(match args.first() {
                    Some(a) => of(a).number(),
                    None => number(&item.text()),
                }),
                Function::True => Value::Truth(true),
                Function::False => Value::Truth(false),
                Function::Name => Value::Text(match item {
                    Item::Element(e) => e.name.clone(),
                    Item::Text(_) => String::new(),
                }),
                Function::Position => Value::Number(position as f64),
                Function::Last => Value::Number(last as f64),
                Function::Floor => Value::Number(num(0).floor()),
                Function::Ceiling => Value::Number(num(0).ceil()),
                Function::Round => Value::Number((num(0) + 0.5).floor()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(xml: &str, filter: &str) -> bool {
        Filter::parse(filter).unwrap().matches(&Element::parse(xml).unwrap(), 1, 3)
    }

    const GUN: &str = "<weapon><name>Ares Predator V</name><damage>8P(f)</damage><conceal>4</conceal>\
        <specs><spec>Semi</spec><spec rating='2'>Heavy</spec></specs><skill v='x'>Pistols</skill></weapon>";

    #[test]
    fn conditions() {
        let yes = [
            "name = 'Ares Predator V'",
            "name = \"Ares Predator V\" and not(weight)",
            "count(specs/spec[. = 'Semi']) > 0 and count(specs/spec[. = 'Auto']) = 0",
            "specs/spec = 'Heavy'",
            "specs/spec != 'Heavy'",
            "conceal > 3 and conceal <= 4",
            "contains(damage, '(f)') or false()",
            "starts-with(name, 'Ares')",
            "specs/spec[. = 'Heavy' and @rating]",
            "specs/spec[2] = 'Heavy'",
            "count(*/spec) = 2",
            ".//spec = 'Semi'",
            "skill[@v = 'x'] = 'Pistols'",
            "damage[substring(., string-length(.) - string-length('(f)') + 1) = '(f)']",
            "conceal * 2 - 1 = 7",
            "-1 < conceal",
            "1",
            "position() = 1 and last() = 3",
            "child::name and self::weapon",
            "name[text() = 'Ares Predator V']",
            "concat('a', 'b', 'c') = 'abc'",
            "translate(name, 'APV ', 'apv') = 'arespredatorv'",
        ];
        for f in yes {
            assert!(is(GUN, f), "{f}");
        }
        let no = [
            "weight",
            "weight = ''",
            "weight != 'x'",
            "name = 'ares predator v'",
            "conceal < 4",
            "name < 4",
            "2",
            "specs/spec[@rating = 3]",
            "not(name) or ''",
        ];
        for f in no {
            assert!(!is(GUN, f), "{f}");
        }
    }

    #[test]
    fn mistakes_are_reported() {
        for f in
            ["", "name =", "name = 'x", "(name", "../name", "foo(name)", "name name", "/chummer", "count(1)"]
        {
            assert!(Filter::parse(f).is_err(), "{f}");
        }
        assert!(Filter::parse(&"(".repeat(5000)).is_err());
    }

    #[test]
    fn any_text_can_be_quoted() {
        for t in ["plain", "it's", "6\" pipe", "both ' and \" and '"] {
            let mut e = Element::new("x");
            e.set("name", t);
            assert!(Filter::parse(&format!("name = {}", quoted(t))).unwrap().matches(&e, 1, 1), "{t}");
        }
    }
}
