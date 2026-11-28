//! Small no_std calculator expression parser.
use alloc::string::{String, ToString};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Syntax,
    UnknownName(String),
    DivideByZero,
    Domain,
    TooLong,
}

impl Error {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Syntax => "Syntax error",
            Self::UnknownName(_) => "Unknown name",
            Self::DivideByZero => "Divide by zero",
            Self::Domain => "Math domain error",
            Self::TooLong => "Expression too long",
        }
    }
}

pub fn eval(input: &str) -> Result<f64, Error> {
    if input.len() > 512 {
        return Err(Error::TooLong);
    }
    let mut p = Parser {
        s: input.as_bytes(),
        i: 0,
    };
    let value = p.expression(0)?;
    p.ws();
    if p.i != p.s.len() {
        return Err(Error::Syntax);
    }
    if !value.is_finite() {
        return Err(Error::Domain);
    }
    Ok(value)
}

pub fn format(value: f64) -> String {
    if !value.is_finite() {
        return String::from("Error");
    }
    if value == 0.0 {
        return String::from("0");
    }
    let a = libm::fabs(value);
    if a >= 1.0e12 || a < 1.0e-8 {
        let mut s = alloc::format!("{value:.8e}");
        if let Some(e) = s.find('e') {
            let mut mantissa = s[..e].to_string();
            trim_decimal(&mut mantissa);
            let exp = s[e + 1..].parse::<i32>().unwrap_or(0);
            s = alloc::format!("{mantissa}e{exp}");
        }
        return s;
    }
    let mut s = alloc::format!("{value:.10}");
    trim_decimal(&mut s);
    s
}
fn trim_decimal(s: &mut String) {
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}
impl Parser<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }
    fn expression(&mut self, min_bp: u8) -> Result<f64, Error> {
        self.ws();
        let mut lhs = match self.s.get(self.i).copied() {
            Some(b'+') => {
                self.i += 1;
                self.expression(25)?
            }
            Some(b'-') => {
                self.i += 1;
                -self.expression(25)?
            }
            Some(b'(') => {
                self.i += 1;
                let v = self.expression(0)?;
                self.ws();
                if self.take(b')') {
                    v
                } else {
                    return Err(Error::Syntax);
                }
            }
            Some(c) if c.is_ascii_digit() || c == b'.' => self.number()?,
            Some(c) if c.is_ascii_alphabetic() => self.name()?,
            _ => return Err(Error::Syntax),
        };
        loop {
            self.ws();
            let (op, lbp, rbp) = match self.s.get(self.i).copied() {
                Some(b'+') => (b'+', 10, 11),
                Some(b'-') => (b'-', 10, 11),
                Some(b'*') => (b'*', 20, 21),
                Some(b'/') => (b'/', 20, 21),
                Some(b'%') => (b'%', 20, 21),
                Some(b'^') => (b'^', 30, 30),
                _ => break,
            };
            if lbp < min_bp {
                break;
            }
            self.i += 1;
            let rhs = self.expression(rbp)?;
            lhs = match op {
                b'+' => lhs + rhs,
                b'-' => lhs - rhs,
                b'*' => lhs * rhs,
                b'/' => {
                    if rhs == 0.0 {
                        return Err(Error::DivideByZero);
                    }
                    lhs / rhs
                }
                b'%' => {
                    if rhs == 0.0 {
                        return Err(Error::DivideByZero);
                    }
                    lhs % rhs
                }
                b'^' => libm::pow(lhs, rhs),
                _ => return Err(Error::Syntax),
            };
            if !lhs.is_finite() {
                return Err(Error::Domain);
            }
        }
        Ok(lhs)
    }
    fn take(&mut self, b: u8) -> bool {
        if self.s.get(self.i) == Some(&b) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn number(&mut self) -> Result<f64, Error> {
        let start = self.i;
        let mut dot = false;
        while let Some(&b) = self.s.get(self.i) {
            if b.is_ascii_digit() {
                self.i += 1;
            } else if b == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        if self.i == start || (self.i == start + 1 && self.s[start] == b'.') {
            return Err(Error::Syntax);
        }
        core::str::from_utf8(&self.s[start..self.i])
            .map_err(|_| Error::Syntax)?
            .parse()
            .map_err(|_| Error::Syntax)
    }
    fn name(&mut self) -> Result<f64, Error> {
        let start = self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_alphabetic) {
            self.i += 1;
        }
        let name = core::str::from_utf8(&self.s[start..self.i])
            .map_err(|_| Error::Syntax)?
            .to_ascii_lowercase();
        self.ws();
        let arg = if self.take(b'(') {
            let x = self.expression(0)?;
            self.ws();
            if !self.take(b')') {
                return Err(Error::Syntax);
            }
            Some(x)
        } else {
            None
        };
        let v = match name.as_str() {
            "pi" if arg.is_none() => core::f64::consts::PI,
            "e" if arg.is_none() => core::f64::consts::E,
            "sqrt" => unary(arg, libm::sqrt)?,
            "sin" => unary(arg, libm::sin)?,
            "cos" => unary(arg, libm::cos)?,
            "tan" => unary(arg, libm::tan)?,
            "ln" => unary(arg, libm::log)?,
            "log" => unary(arg, libm::log10)?,
            "abs" => unary(arg, libm::fabs)?,
            "round" => unary(arg, libm::round)?,
            "floor" => unary(arg, libm::floor)?,
            "ceil" => unary(arg, libm::ceil)?,
            _ => return Err(Error::UnknownName(name)),
        };
        if !v.is_finite() {
            return Err(Error::Domain);
        }
        Ok(v)
    }
}
fn unary(arg: Option<f64>, f: fn(f64) -> f64) -> Result<f64, Error> {
    arg.map(f).ok_or(Error::Syntax)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn precedence_and_functions() {
        assert_eq!(eval("2+3*4").unwrap(), 14.0);
        assert_eq!(eval("2^3^2").unwrap(), 512.0);
        assert_eq!(eval("-2^2").unwrap(), -4.0);
        assert!((eval("sin(pi/2)").unwrap() - 1.0).abs() < 1e-10);
    }
    #[test]
    fn errors() {
        assert_eq!(eval("1/0"), Err(Error::DivideByZero));
        assert!(eval("(2+").is_err());
        assert!(eval("sqrt(-1)").is_err());
    }
    #[test]
    fn formatting() {
        assert_eq!(format(42.5000), "42.5");
        assert!(format(1e20).contains('e'));
    }
}
