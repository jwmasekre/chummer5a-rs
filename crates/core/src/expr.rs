//! The arithmetic in the data files: `Rating * 500`, `FixedValues(2,3,5)`,
//! `number(Body = 0) * 500 + Body * 1000`, `{STR} div 2`.
//!
//! This is the subset of XPath 1.0 those formulas use, with names looked up
//! through a function.

use rust_decimal::prelude::FromPrimitive;
use rust_decimal::Decimal;

/// Evaluates a formula. `None` if it is not a formula, or uses a name that
/// `lookup` does not know.
pub fn eval(source: &str, lookup: &dyn Fn(&str) -> Option<f64>) -> Option<Decimal> {
    let source = source.trim();
    if source.is_empty() {
        return None;
    }
    if source == "-" {
        return Some(Decimal::ZERO);
    }
    let mut p = Parser { s: source.chars().collect(), at: 0, lookup, depth: 0 };
    let v = p.or()?;
    p.space();
    if p.at != p.s.len() || !v.is_finite() {
        return None;
    }
    // Formulas are evaluated as doubles; drop the noise that leaves behind.
    Decimal::from_f64(v).map(|d| d.round_dp(10).normalize())
}

/// Evaluates a formula whose only name is `Rating`. `FixedValues(a,b,c)`
/// picks the entry for the rating.
pub fn eval_rating(source: &str, rating: i32) -> Option<Decimal> {
    eval(fixed_value(source, rating), &|n| (n == "Rating").then_some(rating as f64))
}

/// `FixedValues(a,b,c)` -> the entry for this rating (the last one if the
/// rating is higher). Anything else is returned unchanged.
pub fn fixed_value(source: &str, rating: i32) -> &str {
    let s = source.trim();
    let Some(inner) = s.strip_prefix("FixedValues(").and_then(|s| s.strip_suffix(')')) else {
        return s;
    };
    let mut depth = 0;
    let parts: Vec<&str> = inner
        .split(|c| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            c == ',' && depth == 0
        })
        .collect();
    let at = (rating.max(1) as usize - 1).min(parts.len() - 1);
    parts[at].trim()
}

struct Parser<'a> {
    s: Vec<char>,
    at: usize,
    lookup: &'a dyn Fn(&str) -> Option<f64>,
    depth: u32,
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.s.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    fn eat(&mut self, token: &str) -> bool {
        self.space();
        let t: Vec<char> = token.chars().collect();
        if !self.s[self.at..].starts_with(&t) {
            return false;
        }
        // "div" must not match the start of a longer name
        let after = self.s.get(self.at + t.len());
        if t[0].is_alphabetic() && after.is_some_and(|c| c.is_alphanumeric()) {
            return false;
        }
        self.at += t.len();
        true
    }

    fn or(&mut self) -> Option<f64> {
        let mut v = self.and()?;
        while self.eat("or") {
            let r = self.and()?;
            v = truth(v != 0.0 || r != 0.0);
        }
        Some(v)
    }

    fn and(&mut self) -> Option<f64> {
        let mut v = self.compare()?;
        while self.eat("and") {
            let r = self.compare()?;
            v = truth(v != 0.0 && r != 0.0);
        }
        Some(v)
    }

    fn compare(&mut self) -> Option<f64> {
        let mut v = self.sum()?;
        loop {
            v = if self.eat("<=") {
                truth(v <= self.sum()?)
            } else if self.eat(">=") {
                truth(v >= self.sum()?)
            } else if self.eat("!=") {
                truth(v != self.sum()?)
            } else if self.eat("<") {
                truth(v < self.sum()?)
            } else if self.eat(">") {
                truth(v > self.sum()?)
            } else if self.eat("=") {
                truth(v == self.sum()?)
            } else {
                return Some(v);
            }
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        loop {
            if self.eat("+") {
                v += self.product()?;
            } else if self.eat("-") {
                v -= self.product()?;
            } else {
                return Some(v);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat("*") || self.eat("×") {
                v *= self.unary()?;
            } else if self.eat("div") || self.eat("/") || self.eat("÷") {
                v /= self.unary()?;
            } else if self.eat("mod") {
                v %= self.unary()?;
            } else {
                return Some(v);
            }
        }
    }

    fn unary(&mut self) -> Option<f64> {
        // Data files are not trusted to be sane: bound the recursion.
        self.depth += 1;
        if self.depth > 200 {
            return None;
        }
        let v = if self.eat("-") {
            self.unary().map(|v| -v)
        } else if self.eat("+") {
            self.unary()
        } else {
            self.atom()
        };
        self.depth -= 1;
        v
    }

    fn atom(&mut self) -> Option<f64> {
        for (open, close) in [("(", ")"), ("[", "]")] {
            if self.eat(open) {
                let v = self.or()?;
                return self.eat(close).then_some(v);
            }
        }
        self.space();
        let start = self.at;
        let c = *self.s.get(self.at)?;
        if c == '{' {
            let end = self.s[start..].iter().position(|c| *c == '}')? + start;
            self.at = end + 1;
            let name: String = self.s[start + 1..end].iter().collect();
            return (self.lookup)(&name);
        }
        if c.is_ascii_digit() || c == '.' {
            while self.s.get(self.at).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                self.at += 1;
            }
            return self.s[start..self.at].iter().collect::<String>().parse().ok();
        }
        if !c.is_alphabetic() {
            return None;
        }
        while self.s.get(self.at).is_some_and(|c| c.is_alphanumeric()) {
            self.at += 1;
        }
        let name: String = self.s[start..self.at].iter().collect();
        if self.eat("(") {
            let v = if name == "true" || name == "false" { truth(name == "true") } else { self.or()? };
            if !self.eat(")") {
                return None;
            }
            return match name.as_str() {
                "number" | "true" | "false" => Some(v),
                "not" => Some(truth(v == 0.0)),
                "ceiling" => Some(v.ceil()),
                "floor" => Some(v.floor()),
                "round" => Some((v + 0.5).floor()),
                _ => None,
            };
        }
        // Names of two words: "Parent Cost", "Gear Cost"
        if let Some(v) = (self.lookup)(&name) {
            return Some(v);
        }
        self.space();
        let second = self.at;
        while self.s.get(self.at).is_some_and(|c| c.is_alphabetic()) {
            self.at += 1;
        }
        let second: String = self.s[second..self.at].iter().collect();
        (self.lookup)(&format!("{name} {second}"))
    }
}

fn truth(b: bool) -> f64 {
    b as u8 as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str, rating: i32) -> Option<String> {
        eval_rating(s, rating).map(|d| d.to_string())
    }

    #[test]
    fn formulas_from_the_data_files() {
        assert_eq!(at("0.25", 1).as_deref(), Some("0.25"));
        assert_eq!(at("(Rating * 0.1) + 0.1", 3).as_deref(), Some("0.4"));
        assert_eq!(at("{Rating}*50", 2).as_deref(), Some("100"));
        assert_eq!(at("FixedValues(2,3,5)", 3).as_deref(), Some("5"));
        assert_eq!(at("FixedValues(2,3,5)", 9).as_deref(), Some("5"));
        assert_eq!(at("FixedValues(number(Rating = 1) * 3 + 1,7)", 1).as_deref(), Some("4"));
        assert_eq!(at("500 * Rating - 100 * number(Rating > 2)", 3).as_deref(), Some("1400"));
        assert_eq!(at("[Rating]", 4).as_deref(), Some("4"));
        assert_eq!(at("7 div 2", 0).as_deref(), Some("3.5"));
        assert_eq!(at("+2", 0).as_deref(), Some("2"));
        assert_eq!(at("-", 0).as_deref(), Some("0"));
    }

    #[test]
    fn names_and_failures() {
        let look = |n: &str| (n == "Parent Cost").then_some(200.0);
        assert_eq!(eval("Parent Cost * 2", &look), Some(Decimal::from(400)));
        assert_eq!(at("Variable(20-100)", 1), None);
        assert_eq!(at("1 +", 1), None);
        assert_eq!(at("1 div 0", 1), None);
        assert_eq!(at(&"(".repeat(100_000), 1), None);
    }
}
