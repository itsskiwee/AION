//! A small HTTP/1.1 handler API for kernel services.
//!
//! A TCP service parses one complete request with [`Request::parse`], invokes
//! its registered handler, and gives the handler a [`ResponseWriter`] backed
//! by that socket. Bodies are capped at 1 MiB. Set `keep_alive` from the
//! request's Connection header; SSE responses remain open and use `send_event`
//! to stream MCP events.
use alloc::{string::String, vec::Vec};

pub const MAX_BODY: usize = 1024 * 1024;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    Incomplete,
    Invalid,
    BodyTooLarge,
    Io,
}

impl Request {
    /// Parse one complete request. Returns `Incomplete` when more TCP bytes
    /// are needed; transfer encoding other than Content-Length is rejected.
    pub fn parse(input: &[u8]) -> Result<(Self, usize), HttpError> {
        let end = find(input, b"\r\n\r\n").ok_or(HttpError::Incomplete)?;
        let head = core::str::from_utf8(&input[..end]).map_err(|_| HttpError::Invalid)?;
        let mut lines = head.split("\r\n");
        let mut first = lines
            .next()
            .ok_or(HttpError::Invalid)?
            .split_ascii_whitespace();
        let method = first.next().ok_or(HttpError::Invalid)?;
        let path = first.next().ok_or(HttpError::Invalid)?;
        let version = first.next().ok_or(HttpError::Invalid)?;
        if first.next().is_some()
            || !(version == "HTTP/1.1" || version == "HTTP/1.0")
            || !path.starts_with('/')
        {
            return Err(HttpError::Invalid);
        }
        let mut headers = Vec::new();
        let mut content_len = 0usize;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(HttpError::Invalid)?;
            if name.is_empty() || !name.bytes().all(is_token) {
                return Err(HttpError::Invalid);
            }
            let value = value.trim_matches([' ', '\t']);
            if name.eq_ignore_ascii_case("content-length") {
                content_len = value.parse().map_err(|_| HttpError::Invalid)?;
            }
            if name.eq_ignore_ascii_case("transfer-encoding") {
                return Err(HttpError::Invalid);
            }
            headers.push((name.into(), value.into()));
        }
        if content_len > MAX_BODY {
            return Err(HttpError::BodyTooLarge);
        }
        let body_start = end + 4;
        if input.len() < body_start + content_len {
            return Err(HttpError::Incomplete);
        }
        Ok((
            Self {
                method: method.into(),
                path: path.into(),
                headers,
                body: input[body_start..body_start + content_len].into(),
            },
            body_start + content_len,
        ))
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn keep_alive(&self) -> bool {
        match self.header("connection") {
            Some(v) if v.eq_ignore_ascii_case("close") => false,
            Some(v) if v.eq_ignore_ascii_case("keep-alive") => true,
            _ => true,
        }
    }
}
fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}
fn is_token(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

/// Non-blocking sink implemented by a TCP socket adapter.
pub trait HttpIo {
    fn write(&mut self, bytes: &[u8]) -> Result<(), HttpError>;
}
/// Response builder/stream. Calling `body` sends headers and a fixed-length
/// response. SSE switches to an open `text/event-stream` response.
pub struct ResponseWriter<'a> {
    io: &'a mut dyn HttpIo,
    status: u16,
    headers: Vec<(String, String)>,
    sent: bool,
    sse: bool,
    keep_alive: bool,
}
impl<'a> ResponseWriter<'a> {
    pub fn new(io: &'a mut dyn HttpIo) -> Self {
        Self {
            io,
            status: 200,
            headers: Vec::new(),
            sent: false,
            sse: false,
            keep_alive: true,
        }
    }
    pub fn keep_alive(&mut self, enabled: bool) {
        self.keep_alive = enabled;
    }
    pub fn status(&mut self, status: u16) {
        self.status = status;
    }
    pub fn header(&mut self, name: &str, value: &str) {
        self.headers.push((name.into(), value.into()));
    }
    pub fn body(&mut self, body: &[u8]) -> Result<(), HttpError> {
        if body.len() > MAX_BODY {
            return Err(HttpError::BodyTooLarge);
        }
        let mut head = alloc::format!(
            "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: {}\r\n",
            self.status,
            reason(self.status),
            body.len(),
            if self.keep_alive {
                "keep-alive"
            } else {
                "close"
            }
        );
        for (n, v) in &self.headers {
            head.push_str(n);
            head.push_str(": ");
            head.push_str(v);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        self.io.write(head.as_bytes())?;
        self.io.write(body)?;
        self.sent = true;
        Ok(())
    }
    pub fn start_sse(&mut self) -> Result<(), HttpError> {
        if self.sent {
            return Err(HttpError::Invalid);
        }
        let mut head = alloc::format!(
            "HTTP/1.1 {} {}\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n",
            self.status,
            reason(self.status)
        );
        for (n, v) in &self.headers {
            head.push_str(n);
            head.push_str(": ");
            head.push_str(v);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        self.io.write(head.as_bytes())?;
        self.sent = true;
        self.sse = true;
        Ok(())
    }
    pub fn send_event(&mut self, data: &str) -> Result<(), HttpError> {
        if !self.sse {
            return Err(HttpError::Invalid);
        }
        for line in data.split('\n') {
            self.io.write(b"data: ")?;
            self.io.write(line.as_bytes())?;
            self.io.write(b"\n")?;
        }
        self.io.write(b"\n")
    }
}
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        _ => "Response",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_keepalive_request() {
        let (b, n) = Request::parse(b"POST /mcp HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}").unwrap();
        assert_eq!(b.method, "POST");
        assert_eq!(b.path, "/mcp");
        assert!(b.keep_alive());
        assert_eq!(&b.body, b"{}");
        assert_eq!(n, 43);
    }
    #[test]
    fn rejects_oversized_body() {
        assert_eq!(
            Request::parse(b"POST / HTTP/1.1\r\nContent-Length: 1048577\r\n\r\n"),
            Err(HttpError::BodyTooLarge)
        );
    }
}
