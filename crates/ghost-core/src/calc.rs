//! Arithmetic evaluator for the `calc` tool. No I/O, bounded input, bounded depth.
//!
//! Grammar:
//! ```text
//! expr   = term (("+" | "-") term)*
//! term   = unary (("*" | "/" | "%") unary)*
//! unary  = "-" unary | atom
//! atom   = number | "(" expr ")"
//! ```

use crate::error::CalcError;

pub const MAX_EXPR_BYTES: usize = 1024;
pub const MAX_DEPTH: usize = 64;

pub fn eval(expr: &str) -> Result<f64, CalcError> {
    if expr.trim().is_empty() {
        return Err(CalcError::Empty);
    }
    if expr.len() > MAX_EXPR_BYTES {
        return Err(CalcError::TooLong(MAX_EXPR_BYTES));
    }
    let mut p = Parser { src: expr.as_bytes(), pos: 0, depth: 0 };
    let v = p.expr()?;
    p.skip_ws();
    if p.pos != p.src.len() {
        return Err(CalcError::UnexpectedToken(p.pos));
    }
    if v.is_finite() {
        Ok(v)
    } else {
        Err(CalcError::NotFinite)
    }
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    depth: usize,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while self.src.get(self.pos).is_some_and(u8::is_ascii_whitespace) {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.src.get(self.pos).copied()
    }

    fn enter(&mut self) -> Result<(), CalcError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            Err(CalcError::TooDeep(MAX_DEPTH))
        } else {
            Ok(())
        }
    }

    fn expr(&mut self) -> Result<f64, CalcError> {
        let mut acc = self.term()?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.pos += 1;
            let rhs = self.term()?;
            acc = if op == b'+' { acc + rhs } else { acc - rhs };
        }
        Ok(acc)
    }

    fn term(&mut self) -> Result<f64, CalcError> {
        let mut acc = self.unary()?;
        while let Some(op @ (b'*' | b'/' | b'%')) = self.peek() {
            self.pos += 1;
            let rhs = self.unary()?;
            acc = match op {
                b'*' => acc * rhs,
                b'/' => acc / rhs,
                _ => acc % rhs,
            };
        }
        Ok(acc)
    }

    fn unary(&mut self) -> Result<f64, CalcError> {
        self.enter()?;
        let r = if self.peek() == Some(b'-') {
            self.pos += 1;
            self.unary().map(|v| -v)
        } else {
            self.atom()
        };
        self.depth -= 1;
        r
    }

    fn atom(&mut self) -> Result<f64, CalcError> {
        match self.peek() {
            None => Err(CalcError::UnexpectedEnd),
            Some(b'(') => {
                self.pos += 1;
                self.enter()?;
                let v = self.expr()?;
                self.depth -= 1;
                if self.peek() == Some(b')') {
                    self.pos += 1;
                    Ok(v)
                } else if self.peek().is_none() {
                    Err(CalcError::UnexpectedEnd)
                } else {
                    Err(CalcError::UnexpectedToken(self.pos))
                }
            }
            Some(c) if c.is_ascii_digit() || c == b'.' => self.number(),
            Some(c) => Err(CalcError::UnexpectedChar(c as char)),
        }
    }

    fn number(&mut self) -> Result<f64, CalcError> {
        let start = self.pos;
        while self.src.get(self.pos).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
            self.pos += 1;
        }
        std::str::from_utf8(&self.src[start..self.pos])
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .ok_or(CalcError::UnexpectedToken(start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence_and_parens() {
        assert_eq!(eval("1 + 2 * 3").unwrap(), 7.0);
        assert_eq!(eval("(1 + 2) * 3").unwrap(), 9.0);
        assert_eq!(eval("-(2 + 3) * 2").unwrap(), -10.0);
        assert_eq!(eval("7 % 4").unwrap(), 3.0);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(matches!(eval(""), Err(CalcError::Empty)));
        assert!(matches!(eval("1 / 0"), Err(CalcError::NotFinite)));
        assert!(matches!(eval("2 +"), Err(CalcError::UnexpectedEnd)));
        assert!(matches!(eval("2 $ 3"), Err(CalcError::UnexpectedToken(_))));
        assert!(matches!(eval("abc"), Err(CalcError::UnexpectedChar('a'))));
        assert!(eval(&"(".repeat(200)).is_err());
        assert!(matches!(eval(&"1+".repeat(600)), Err(CalcError::TooLong(_))));
    }
}
