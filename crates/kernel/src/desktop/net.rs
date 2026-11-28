//! Poll-driven HTTP client for desktop apps. Owner: G3.

use aion_gui::{HttpPoll, HttpResponse, RequestId};
use aion_net::{
    Interface, Ipv4Addr, TcpId, TcpState,
    http::{ResponseDecoder, Url, https_request},
};
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::fmt::Write;
use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};

const REQUESTS: usize = 8;
const TIMEOUT_NS: u64 = 15_000_000_000;
const DNS_RETRY_NS: u64 = 2_000_000_000;
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
static NEXT_PORT: AtomicU16 = AtomicU16::new(49152);
static mut TABLE: [Option<Request>; REQUESTS] = [const { None }; REQUESTS];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Resolve,
    Connect,
    Send,
    Receive,
}

struct Request {
    id: RequestId,
    started_ns: u64,
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    redirects: u8,
    stage: Stage,
    dns_sent_ns: u64,
    tcp: Option<TcpId>,
    wire: Vec<u8>,
    sent: usize,
    decoder: ResponseDecoder,
    result: Option<HttpPoll>,
}

/// "offline", "connecting" or the leased IPv4 address.
pub fn status() -> String {
    crate::svc::net::status()
}

pub fn http_request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<RequestId, String> {
    if method.is_empty()
        || !method
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    {
        return Err(String::from("invalid HTTP method"));
    }
    Url::parse(url).map_err(|_| String::from("invalid URL"))?;
    if body.len() > 4 * 1024 * 1024 {
        return Err(String::from("request body is too large"));
    }
    if headers.iter().any(|(n, v)| {
        n.is_empty()
            || !n
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            || v.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f)
    }) {
        return Err(String::from("invalid HTTP header"));
    }
    // SAFETY: desktop Host calls and network service polls share the single foreground kernel path.
    let table = unsafe { &mut *core::ptr::addr_of_mut!(TABLE) };
    let Some(slot) = table.iter_mut().find(|entry| entry.is_none()) else {
        return Err(String::from("HTTP request table is full"));
    };
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed).max(1);
    *slot = Some(Request {
        id,
        started_ns: crate::hal::now_ns(),
        url: url.into(),
        method: method.into(),
        headers: headers.to_vec(),
        body: body.to_vec(),
        redirects: 0,
        stage: Stage::Resolve,
        dns_sent_ns: 0,
        tcp: None,
        wire: Vec::new(),
        sent: 0,
        decoder: ResponseDecoder::new(),
        result: None,
    });
    Ok(id)
}

pub fn http_poll(id: RequestId) -> HttpPoll {
    // SAFETY: desktop Host calls and network service polls share the single foreground kernel path.
    let table = unsafe { &mut *core::ptr::addr_of_mut!(TABLE) };
    let Some(slot) = table
        .iter_mut()
        .find(|entry| entry.as_ref().is_some_and(|r| r.id == id))
    else {
        return HttpPoll::Failed(String::from("unknown HTTP request"));
    };
    if let Some(request) = slot.as_mut() {
        if let Some(result) = request.result.take() {
            *slot = None;
            return result;
        }
    }
    HttpPoll::Pending
}

/// Progress queued requests from the network service after each NIC poll.
pub fn poll(interface: &mut Interface, now_ns: u64) {
    // SAFETY: the service loop is the sole writer while it calls this function.
    let table = unsafe { &mut *core::ptr::addr_of_mut!(TABLE) };
    for request in table.iter_mut().flatten() {
        if request.result.is_some() {
            continue;
        }
        if now_ns.saturating_sub(request.started_ns) >= TIMEOUT_NS {
            request.result = Some(HttpPoll::Failed(String::from("HTTP request timed out")));
            continue;
        }
        advance(interface, request, now_ns);
    }
}

fn advance(interface: &mut Interface, request: &mut Request, now_ns: u64) {
    let parsed = match Url::parse(&request.url) {
        Ok(url) => url,
        Err(_) => {
            request.result = Some(HttpPoll::Failed(String::from("invalid URL")));
            return;
        }
    };
    match request.stage {
        Stage::Resolve => {
            if interface.ipv4().is_none() {
                return;
            }
            if let Some(ip) =
                parse_ipv4(&parsed.host).or_else(|| interface.dns_lookup(&parsed.host, now_ns))
            {
                let port = NEXT_PORT.fetch_add(1, Ordering::Relaxed).max(49152);
                match interface.tcp_connect(ip, port, parsed.port) {
                    Ok(tcp) => {
                        request.tcp = Some(tcp);
                        request.wire = build_request(request, &parsed);
                        request.sent = 0;
                        request.stage = Stage::Connect;
                    }
                    Err(err) => {
                        request.result =
                            Some(HttpPoll::Failed(format!("TCP connect failed: {err:?}")))
                    }
                }
            } else if now_ns.saturating_sub(request.dns_sent_ns) >= DNS_RETRY_NS {
                match interface.dns_query(&parsed.host, request.id as u16) {
                    Ok(()) => request.dns_sent_ns = now_ns,
                    Err(err) => {
                        request.result =
                            Some(HttpPoll::Failed(format!("DNS query failed: {err:?}")))
                    }
                }
            }
        }
        Stage::Connect => {
            let Some(tcp) = request.tcp else {
                request.result = Some(HttpPoll::Failed(String::from("missing TCP socket")));
                return;
            };
            match interface.tcp_state(tcp) {
                Some(TcpState::Established) => request.stage = Stage::Send,
                Some(TcpState::Closed) | None => {
                    request.result = Some(HttpPoll::Failed(String::from("TCP connection failed")))
                }
                _ => {}
            }
        }
        Stage::Send => {
            let Some(tcp) = request.tcp else {
                request.result = Some(HttpPoll::Failed(String::from("missing TCP socket")));
                return;
            };
            if parsed.secure {
                let deadline = request.started_ns.saturating_add(TIMEOUT_NS);
                match https_request(
                    interface,
                    tcp,
                    &parsed.host,
                    &request.wire,
                    crate::hal::get(),
                    deadline,
                ) {
                    Ok((status, headers, body)) => {
                        finish_response(interface, request, status, headers, body, now_ns)
                    }
                    Err(_) => {
                        request.result =
                            Some(HttpPoll::Failed(String::from("TLS/HTTPS request failed")))
                    }
                }
                return;
            }
            if request.sent < request.wire.len() {
                match interface.tcp_send(tcp, &request.wire[request.sent..], now_ns) {
                    Ok(n) => request.sent += n,
                    Err(err) => {
                        request.result = Some(HttpPoll::Failed(format!("TCP send failed: {err:?}")))
                    }
                }
            }
            if request.sent == request.wire.len() {
                request.stage = Stage::Receive;
            }
        }
        Stage::Receive => {
            let Some(tcp) = request.tcp else {
                request.result = Some(HttpPoll::Failed(String::from("missing TCP socket")));
                return;
            };
            let mut bytes = [0u8; 2048];
            let n = interface.tcp_receive(tcp, &mut bytes).unwrap_or(0);
            let eof = matches!(
                interface.tcp_state(tcp),
                Some(TcpState::RemoteClosed | TcpState::Closed)
            );
            match request.decoder.push(&bytes[..n], eof) {
                Ok(Some((status, headers, body))) => {
                    finish_response(interface, request, status, headers, body, now_ns)
                }
                Ok(None) => {}
                Err(_) => {
                    request.result = Some(HttpPoll::Failed(String::from(
                        "invalid or oversized HTTP response",
                    )))
                }
            }
        }
    }
}

fn build_request(request: &Request, url: &Url) -> Vec<u8> {
    let mut wire = format!("{} {} HTTP/1.1\r\nHost: {}{}\r\nUser-Agent: AION/0.1\r\nConnection: close\r\nAccept-Encoding: identity\r\n", request.method, url.path_and_query, url.host,
        if url.port == if url.secure { 443 } else { 80 } { String::new() } else { format!(":{}", url.port) }).into_bytes();
    for (name, value) in &request.headers {
        if name.eq_ignore_ascii_case("host")
            || name.eq_ignore_ascii_case("connection")
            || name.eq_ignore_ascii_case("user-agent")
            || name.eq_ignore_ascii_case("accept-encoding")
            || name.eq_ignore_ascii_case("content-length")
        {
            continue;
        }
        wire.extend_from_slice(name.as_bytes());
        wire.extend_from_slice(b": ");
        wire.extend_from_slice(value.as_bytes());
        wire.extend_from_slice(b"\r\n");
    }
    if !request.body.is_empty() {
        wire.extend_from_slice(format!("Content-Length: {}\r\n", request.body.len()).as_bytes());
    }
    wire.extend_from_slice(b"\r\n");
    wire.extend_from_slice(&request.body);
    wire
}

fn finish_response(
    interface: &mut Interface,
    request: &mut Request,
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    now_ns: u64,
) {
    if (300..400).contains(&status) {
        if let Some((_, location)) = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("location"))
        {
            if request.redirects >= 5 {
                request.result = Some(HttpPoll::Failed(String::from("too many redirects")));
                return;
            }
            let Some(url) = resolve_location(&request.url, location) else {
                request.result = Some(HttpPoll::Failed(String::from("invalid redirect URL")));
                return;
            };
            if Url::parse(&url).is_err() {
                request.result = Some(HttpPoll::Failed(String::from("invalid redirect URL")));
                return;
            }
            if matches!(status, 301 | 302 | 303) {
                request.method = String::from("GET");
                request.body.clear();
            }
            if let Some(tcp) = request.tcp {
                let _ = interface.tcp_close(tcp, now_ns);
            }
            request.url = url;
            request.redirects += 1;
            request.stage = Stage::Resolve;
            request.dns_sent_ns = 0;
            request.tcp = None;
            request.wire.clear();
            request.sent = 0;
            request.decoder = ResponseDecoder::new();
            return;
        }
    }
    if let Some(tcp) = request.tcp {
        let _ = interface.tcp_close(tcp, now_ns);
    }
    let _ = writeln!(
        crate::SerialWriter,
        "AION: HTTP_DONE status={status} bytes={} url={}",
        body.len(),
        request.url
    );
    request.result = Some(HttpPoll::Done(HttpResponse {
        status,
        headers,
        body,
        url: request.url.clone(),
    }));
}

fn resolve_location(base: &str, location: &str) -> Option<String> {
    if location.starts_with("http://") || location.starts_with("https://") {
        return Some(location.into());
    }
    let base_url = Url::parse(base).ok()?;
    let scheme = if base_url.secure { "https" } else { "http" };
    if location.starts_with("//") {
        return Some(format!("{scheme}:{location}"));
    }
    let authority = if base_url.port == 80 {
        base_url.host.clone()
    } else {
        format!("{}:{}", base_url.host, base_url.port)
    };
    let target = if location.starts_with('/') {
        location.to_string()
    } else {
        let parent = base_url
            .path_and_query
            .split('?')
            .next()
            .unwrap_or("/")
            .rsplit_once('/')
            .map(|(p, _)| p)
            .unwrap_or("");
        format!("{parent}/{location}")
    };
    let mut parts = Vec::new();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    Some(format!("{scheme}://{authority}/{}", parts.join("/")))
}

fn parse_ipv4(host: &str) -> Option<Ipv4Addr> {
    let mut octets = [0u8; 4];
    let mut parts = host.split('.');
    for octet in &mut octets {
        *octet = parts.next()?.parse().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(Ipv4Addr(octets))
}
