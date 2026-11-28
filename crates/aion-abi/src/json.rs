//! Small bounded-by-input JSON parser and serializer for `no_std` callers.
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

pub fn parse(input: &str) -> Result<Value, Error> {
    let mut p = Parser {
        s: input.as_bytes(),
        i: 0,
    };
    let v = p.value(0)?;
    p.ws();
    if p.i != p.s.len() {
        return Err(Error::Trailing);
    }
    Ok(v)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Eof,
    Syntax,
    Trailing,
    Depth,
    Utf8,
}
struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}
impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn value(&mut self, d: u8) -> Result<Value, Error> {
        if d > 64 {
            return Err(Error::Depth);
        }
        self.ws();
        let b = *self.s.get(self.i).ok_or(Error::Eof)?;
        match b {
            b'n' => {
                self.lit(b"null")?;
                Ok(Value::Null)
            }
            b't' => {
                self.lit(b"true")?;
                Ok(Value::Bool(true))
            }
            b'f' => {
                self.lit(b"false")?;
                Ok(Value::Bool(false))
            }
            b'"' => Ok(Value::String(self.string()?)),
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.take(b']') {
                    return Ok(Value::Array(a));
                }
                loop {
                    a.push(self.value(d + 1)?);
                    self.ws();
                    if self.take(b']') {
                        break;
                    }
                    if !self.take(b',') {
                        return Err(Error::Syntax);
                    }
                }
                Ok(Value::Array(a))
            }
            b'{' => {
                self.i += 1;
                let mut o = Vec::new();
                self.ws();
                if self.take(b'}') {
                    return Ok(Value::Object(o));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return Err(Error::Syntax);
                    }
                    let k = self.string()?;
                    self.ws();
                    if !self.take(b':') {
                        return Err(Error::Syntax);
                    }
                    let v = self.value(d + 1)?;
                    o.push((k, v));
                    self.ws();
                    if self.take(b'}') {
                        break;
                    }
                    if !self.take(b',') {
                        return Err(Error::Syntax);
                    }
                }
                Ok(Value::Object(o))
            }
            b'-' | b'0'..=b'9' => {
                let st = self.i;
                while self.i < self.s.len()
                    && matches!(
                        self.s[self.i],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.i += 1
                }
                let n = core::str::from_utf8(&self.s[st..self.i])
                    .map_err(|_| Error::Utf8)?
                    .parse()
                    .map_err(|_| Error::Syntax)?;
                Ok(Value::Number(n))
            }
            _ => Err(Error::Syntax),
        }
    }
    fn take(&mut self, b: u8) -> bool {
        if self.s.get(self.i) == Some(&b) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn lit(&mut self, b: &[u8]) -> Result<(), Error> {
        if self.s.get(self.i..self.i + b.len()) == Some(b) {
            self.i += b.len();
            Ok(())
        } else {
            Err(Error::Syntax)
        }
    }
    fn string(&mut self) -> Result<String, Error> {
        self.i += 1;
        let mut out = String::new();
        while let Some(&b) = self.s.get(self.i) {
            self.i += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = *self.s.get(self.i).ok_or(Error::Eof)?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        _ => return Err(Error::Syntax),
                    }
                }
                0..=31 => return Err(Error::Syntax),
                _ => {
                    let st = self.i - 1;
                    let len = if b < 128 {
                        1
                    } else if b & 0xe0 == 0xc0 {
                        2
                    } else if b & 0xf0 == 0xe0 {
                        3
                    } else {
                        4
                    };
                    if len > 1 {
                        let end = st + len;
                        if end > self.s.len() {
                            return Err(Error::Utf8);
                        }
                        self.i = end;
                    }
                    let c = core::str::from_utf8(&self.s[st..self.i]).map_err(|_| Error::Utf8)?;
                    out.push_str(c)
                }
            }
        }
        Err(Error::Eof)
    }
}
pub fn stringify(v: &Value) -> String {
    let mut o = String::new();
    write(v, &mut o);
    o
}
fn write(v: &Value, o: &mut String) {
    match v {
        Value::Null => o.push_str("null"),
        Value::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => o.push_str(&n.to_string()),
        Value::String(s) => {
            o.push('"');
            for c in s.chars() {
                match c {
                    '"' => o.push_str("\\\""),
                    '\\' => o.push_str("\\\\"),
                    '\n' => o.push_str("\\n"),
                    '\r' => o.push_str("\\r"),
                    '\t' => o.push_str("\\t"),
                    c if c < ' ' => o.push(' '),
                    c => o.push(c),
                }
            }
            o.push('"')
        }
        Value::Array(a) => {
            o.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    o.push(',')
                }
                write(x, o)
            }
            o.push(']')
        }
        Value::Object(m) => {
            o.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    o.push(',')
                }
                write(&Value::String(k.clone()), o);
                o.push(':');
                write(x, o)
            }
            o.push('}')
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let v = parse(r#"{"s":"a\\n\"b","a":[1,true,null]}"#).unwrap();
        assert_eq!(parse(&stringify(&v)).unwrap(), v);
    }
    #[test]
    fn malformed() {
        assert!(parse("{]").is_err());
    }
}
