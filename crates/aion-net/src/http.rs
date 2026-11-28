//! A small HTTP/1.1 handler API for kernel services.
//!
//! A TCP service parses one complete request with [`Request::parse`], invokes
//! its registered handler, and gives the handler a [`ResponseWriter`] backed
//! by that socket. Bodies are capped at 1 MiB. Set `keep_alive` from the
//! request's Connection header; SSE responses remain open and use `send_event`
//! to stream MCP events.
use alloc::{string::String, vec::Vec};

pub const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_HEADER: usize = 64 * 1024;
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

/// Parsed cleartext HTTP URL. TLS is selected by the client when `secure` is set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
    pub secure: bool,
}

impl Url {
    pub fn parse(input: &str) -> Result<Self, HttpError> {
        let (secure, rest) = if let Some(rest) = input.strip_prefix("http://") {
            (false, rest)
        } else if let Some(rest) = input.strip_prefix("https://") {
            (true, rest)
        } else {
            return Err(HttpError::Invalid);
        };
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.is_empty() || authority.contains('@') || authority.contains('[') {
            return Err(HttpError::Invalid);
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
                let port = p.parse::<u16>().map_err(|_| HttpError::Invalid)?;
                if h.is_empty() || port == 0 {
                    return Err(HttpError::Invalid);
                }
                (h, port)
            }
            Some((_, "")) => return Err(HttpError::Invalid),
            _ => (authority, if secure { 443 } else { 80 }),
        };
        if host.len() > 253
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        {
            return Err(HttpError::Invalid);
        }
        let suffix = &rest[authority_end..];
        if suffix.contains('#') {
            return Err(HttpError::Invalid);
        }
        let path_and_query = if suffix.is_empty() {
            String::from("/")
        } else if suffix.starts_with('?') {
            alloc::format!("/{suffix}")
        } else {
            suffix.into()
        };
        Ok(Self {
            host: host.into(),
            port,
            path_and_query,
            secure,
        })
    }
}

/// Incremental HTTP/1.x response decoder for Content-Length, chunked, and EOF framing.
#[derive(Default)]
pub struct ResponseDecoder {
    bytes: Vec<u8>,
}

pub type DecodedResponse = (u16, Vec<(String, String)>, Vec<u8>);

impl ResponseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, input: &[u8], eof: bool) -> Result<Option<DecodedResponse>, HttpError> {
        let limit = MAX_BODY.saturating_add(MAX_HEADER);
        if self.bytes.len().saturating_add(input.len()) > limit {
            return Err(HttpError::BodyTooLarge);
        }
        self.bytes.extend_from_slice(input);
        let Some(head_end) = find(&self.bytes, b"\r\n\r\n") else {
            return if self.bytes.len() > MAX_HEADER {
                Err(HttpError::BodyTooLarge)
            } else {
                Ok(None)
            };
        };
        if head_end > MAX_HEADER {
            return Err(HttpError::BodyTooLarge);
        }
        let text = core::str::from_utf8(&self.bytes[..head_end]).map_err(|_| HttpError::Invalid)?;
        let mut lines = text.split("\r\n");
        let status_line = lines.next().ok_or(HttpError::Invalid)?;
        let mut words = status_line.split_ascii_whitespace();
        let version = words.next().ok_or(HttpError::Invalid)?;
        let status = words
            .next()
            .ok_or(HttpError::Invalid)?
            .parse::<u16>()
            .map_err(|_| HttpError::Invalid)?;
        if !(version == "HTTP/1.0" || version == "HTTP/1.1") || !(100..=599).contains(&status) {
            return Err(HttpError::Invalid);
        }
        let mut headers = Vec::new();
        let mut content_len = None;
        let mut chunked = false;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(HttpError::Invalid)?;
            if name.is_empty() || !name.bytes().all(is_token) {
                return Err(HttpError::Invalid);
            }
            let value = value.trim_matches([' ', '\t']);
            if name.eq_ignore_ascii_case("content-length") {
                let n = value.parse::<usize>().map_err(|_| HttpError::Invalid)?;
                if n > MAX_BODY {
                    return Err(HttpError::BodyTooLarge);
                }
                if content_len.is_some_and(|old| old != n) {
                    return Err(HttpError::Invalid);
                }
                content_len = Some(n);
            }
            if name.eq_ignore_ascii_case("transfer-encoding") {
                chunked = value
                    .split(',')
                    .any(|v| v.trim().eq_ignore_ascii_case("chunked"));
            }
            headers.push((name.into(), value.into()));
        }
        let start = head_end + 4;
        if chunked {
            let Some(body) = decode_chunks(&self.bytes[start..])? else {
                return if eof {
                    Err(HttpError::Invalid)
                } else {
                    Ok(None)
                };
            };
            return Ok(Some((status, headers, body)));
        }
        if let Some(len) = content_len {
            if self.bytes.len() < start + len {
                return if eof {
                    Err(HttpError::Invalid)
                } else {
                    Ok(None)
                };
            }
            return Ok(Some((
                status,
                headers,
                self.bytes[start..start + len].to_vec(),
            )));
        }
        if eof {
            return Ok(Some((status, headers, self.bytes[start..].to_vec())));
        }
        Ok(None)
    }
}

fn decode_chunks(input: &[u8]) -> Result<Option<Vec<u8>>, HttpError> {
    let mut pos = 0usize;
    let mut out = Vec::new();
    loop {
        let Some(line_end) = find(&input[pos..], b"\r\n") else {
            return Ok(None);
        };
        let size_text =
            core::str::from_utf8(&input[pos..pos + line_end]).map_err(|_| HttpError::Invalid)?;
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        if size_text.is_empty() || !size_text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(HttpError::Invalid);
        }
        let size = usize::from_str_radix(size_text, 16).map_err(|_| HttpError::Invalid)?;
        pos += line_end + 2;
        if size == 0 {
            let Some(_trailer_end) = find(&input[pos..], b"\r\n\r\n") else {
                if input.get(pos..pos + 2) == Some(b"\r\n") {
                    return Ok(Some(out));
                }
                return Ok(None);
            };
            return Ok(Some(out));
        }
        if out.len().saturating_add(size) > MAX_BODY {
            return Err(HttpError::BodyTooLarge);
        }
        if pos.saturating_add(size).saturating_add(2) > input.len() {
            return Ok(None);
        }
        if &input[pos + size..pos + size + 2] != b"\r\n" {
            return Err(HttpError::Invalid);
        }
        out.extend_from_slice(&input[pos..pos + size]);
        pos += size + 2;
    }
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
    fn parses_http_urls_and_rejects_unsafe_authorities() {
        assert_eq!(
            Url::parse("http://example.com/a?q=1").unwrap(),
            Url {
                host: "example.com".into(),
                port: 80,
                path_and_query: "/a?q=1".into(),
                secure: false,
            }
        );
        assert_eq!(Url::parse("https://example.com:8443").unwrap().port, 8443);
        assert_eq!(
            Url::parse("http://user@example.com/").err(),
            Some(HttpError::Invalid)
        );
    }

    #[test]
    fn decodes_content_length_chunked_and_eof_responses() {
        let mut parser = ResponseDecoder::new();
        assert!(
            parser
                .push(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nte", false)
                .unwrap()
                .is_none()
        );
        let response = parser.push(b"st", false).unwrap().unwrap();
        assert_eq!(response.0, 200);
        assert_eq!(&response.2, b"test");

        let mut parser = ResponseDecoder::new();
        let response = parser
            .push(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ntest\r\n0\r\n\r\n",
                false,
            )
            .unwrap()
            .unwrap();
        assert_eq!(&response.2, b"test");

        let mut parser = ResponseDecoder::new();
        let response = parser
            .push(b"HTTP/1.0 200 OK\r\n\r\nend", true)
            .unwrap()
            .unwrap();
        assert_eq!(&response.2, b"end");
    }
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
            Request::parse(b"POST / HTTP/1.1\r\nContent-Length: 4194305\r\n\r\n"),
            Err(HttpError::BodyTooLarge)
        );
    }
}
