use aion_abi::{
    ToolCall, ToolHost, ToolResult, ToolSpec,
    json::{self, Value},
};
use std::{
    env,
    io::{self, BufRead, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    process,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Bridge diagnostics go to stderr and to %TEMP%\aion-voiceos-bridge.log,
/// because VoiceOS does not surface an integration's stderr.
macro_rules! blog {
    ($($arg:tt)*) => { log_line(&format!($($arg)*)) };
}

fn log_line(message: &str) {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let (secs, millis) = ((ms / 1000) % 86_400, ms % 1000);
    let stamp = format!(
        "{:02}:{:02}:{:02}.{millis:03}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    );
    eprintln!("aion-bridge: {message}");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(env::temp_dir().join("aion-voiceos-bridge.log"))
    {
        let _ = writeln!(file, "{stamp} [{}] {message}", process::id());
    }
}

struct MockHost;

impl ToolHost for MockHost {
    fn specs(&self) -> Vec<ToolSpec> {
        aion_abi::tools::TOOL_SPECS.to_vec()
    }

    fn call(&mut self, call: ToolCall) -> ToolResult {
        let args = json::parse(&call.args_json).unwrap_or(Value::Null);
        let text = match call.name.as_str() {
            "system_status" => "AION is ready (mock)".to_owned(),
            "network_status" => "Network is offline (mock)".to_owned(),
            "open_app" => format!(
                "Opened {} (mock)",
                string_arg(&args, "app").unwrap_or("app")
            ),
            "close_app" => format!(
                "Closed {} (mock)",
                string_arg(&args, "app").unwrap_or("app")
            ),
            "show_message" => format!(
                "Displayed message (mock): {}",
                string_arg(&args, "text").unwrap_or("")
            ),
            "take_note" => format!(
                "Saved note (mock): {}",
                string_arg(&args, "text").unwrap_or("")
            ),
            "list_notes" => "No notes yet (mock)".to_owned(),
            "set_volume" => format!(
                "Set volume to {} (mock)",
                number_arg(&args, "level").unwrap_or(0)
            ),
            "mute" => "Muted (mock)".to_owned(),
            "speak" => format!("Spoke (mock): {}", string_arg(&args, "text").unwrap_or("")),
            other => format!("{} completed (mock)", other),
        };
        ToolResult {
            ok: true,
            text,
            card: None,
        }
    }
}

fn string_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    let Value::Object(fields) = args else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, v)| {
            if let Value::String(s) = v {
                Some(s.as_str())
            } else {
                None
            }
        })
}

fn number_arg(args: &Value, key: &str) -> Option<u64> {
    let Value::Object(fields) = args else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, v)| {
            if let Value::Number(n) = v {
                Some(*n as u64)
            } else {
                None
            }
        })
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "aion-voiceos-bridge --mock | --serial HOST:PORT | --check [HOST:PORT]\nMCP over newline-delimited JSON-RPC on stdin/stdout."
        );
        return;
    }
    if args.iter().any(|arg| arg == "--mock") {
        run_mock();
    } else if let Some(index) = args.iter().position(|arg| arg == "--check") {
        let address = args
            .get(index + 1)
            .map(String::as_str)
            .unwrap_or("127.0.0.1:7778");
        process::exit(run_check(address));
    } else if let Some(index) = args.iter().position(|arg| arg == "--serial") {
        let Some(address) = args.get(index + 1) else {
            eprintln!("--serial requires HOST:PORT, for example 127.0.0.1:7778");
            process::exit(2);
        };
        if let Err(err) = run_serial(address) {
            eprintln!("serial bridge: {err}");
            process::exit(1);
        }
    } else {
        eprintln!(
            "No transport selected. Start with --mock or --serial HOST:PORT.\nRun with --help for usage."
        );
        process::exit(2);
    }
}

/// One-shot COM2 link check: initialize, enumerate tools, and call system_status.
fn run_check(target: &str) -> i32 {
    let mut link = match Link::connect(target) {
        Ok(link) => link,
        Err(err) => {
            println!("FAIL: cannot connect to AION at {target}: {err}");
            println!("Is AION running (cargo xtask run) with COM2 forwarded to port 7778?");
            return 1;
        }
    };
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"aion-bridge-check","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"system_status","arguments":{}}}"#,
    ];
    for request in requests {
        let line = match link.request(request, Duration::from_secs(10)) {
            Ok(Some(line)) => line,
            Ok(None) => continue,
            Err(err) => {
                println!("FAIL: no reply from AION: {err}");
                return 1;
            }
        };
        match json::parse(line.trim()) {
            Ok(Value::Object(fields)) => {
                if let Some((_, Value::Object(result))) =
                    fields.iter().find(|(key, _)| key == "result")
                {
                    if let Some((_, Value::Array(tools))) =
                        result.iter().find(|(key, _)| key == "tools")
                    {
                        println!("OK: tools/list returned {} tools", tools.len());
                    } else if let Some((_, info)) =
                        result.iter().find(|(key, _)| key == "serverInfo")
                    {
                        println!("OK: initialize, server {}", json::stringify(info));
                    } else if let Some((_, Value::Array(content))) =
                        result.iter().find(|(key, _)| key == "content")
                    {
                        for item in content {
                            if let Value::Object(fields) = item
                                && let Some((_, Value::String(text))) =
                                    fields.iter().find(|(key, _)| key == "text")
                            {
                                println!("OK: system_status: {text}");
                            }
                        }
                    }
                } else if let Some((_, error)) = fields.iter().find(|(key, _)| key == "error") {
                    println!("FAIL: {}", json::stringify(error));
                    return 1;
                }
            }
            _ => {
                println!("FAIL: invalid response: {}", line.trim());
                return 1;
            }
        }
    }
    println!("AION link works. VoiceOS launch command:");
    println!("  aion-voiceos-bridge --serial {target}");
    0
}

fn run_mock() {
    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let mut host = MockHost;
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(err) => {
                eprintln!("stdin: {err}");
                process::exit(1);
            }
        };
        let line = line.trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            continue;
        }
        let notification = line.contains("\"method\":\"notifications/initialized\"");
        let response = aion_mcp::rpc::handle(&mut host, line);
        // MCP notifications do not receive a JSON-RPC response.
        if notification || response == "null" {
            continue;
        }
        if let Err(err) = writeln!(stdout, "{response}").and_then(|_| stdout.flush()) {
            eprintln!("stdout: {err}");
            process::exit(1);
        }
    }
}

/// Host side of the COM2 link. QEMU's Windows socket chardev only refills the
/// guest UART (14-byte FIFO trigger) when new data reaches the socket, so a
/// request written in one burst trickles in at about 14 bytes per second.
/// Writing FIFO-sized chunks keeps a round trip well under a second. Nothing
/// may be written while a reply is in flight (see `request`).
struct Link {
    stream: TcpStream,
    pending: Vec<u8>,
}

const CHUNK: usize = 14;
const CHUNK_GAP: Duration = Duration::from_millis(8);
const POLL: Duration = Duration::from_millis(150);

impl Link {
    fn connect(address: &str) -> io::Result<Link> {
        let addr = address
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bad address"))?;
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(POLL))?;
        Ok(Link {
            stream,
            pending: Vec::new(),
        })
    }

    fn send(&mut self, line: &str) -> io::Result<()> {
        let mut bytes = line.trim_end().as_bytes().to_vec();
        bytes.push(b'\n');
        for (i, chunk) in bytes.chunks(CHUNK).enumerate() {
            if i > 0 {
                thread::sleep(CHUNK_GAP);
            }
            self.stream.write_all(chunk)?;
        }
        self.stream.flush()
    }

    /// Send one JSON-RPC message. For a request, wait for the reply with the
    /// same id; stale replies from earlier timed-out requests are discarded.
    fn request(&mut self, line: &str, timeout: Duration) -> io::Result<Option<String>> {
        let id = message_id(line);
        self.send(line)?;
        let Some(id) = id else {
            return Ok(None);
        };
        let deadline = Instant::now() + timeout;
        let mut buffer = [0u8; 4096];
        loop {
            while let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
                let raw: Vec<u8> = self.pending.drain(..=end).collect();
                let text = String::from_utf8_lossy(&raw).trim().to_owned();
                if message_id(&text).as_deref() == Some(id.as_str()) {
                    return Ok(Some(text));
                }
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "AION did not answer in time",
                ));
            }
            match self.stream.read(&mut buffer) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::ConnectionAborted,
                        "AION closed the link",
                    ));
                }
                Ok(n) => self.pending.extend_from_slice(&buffer[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    // Just keep waiting. Writing anything while the guest is
                    // replying (e.g. "\n" nudges) stalls QEMU's Windows socket
                    // output: measured 19-22 s per reply with nudges, 0.3 s
                    // without.
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Detect a dead socket (e.g. the VM restarted) before sending a request.
    fn probe(&mut self) -> io::Result<()> {
        // Read-only: a closed or reset socket shows up as EOF or an error.
        self.stream.set_nonblocking(true)?;
        let mut buffer = [0u8; 1024];
        let result = self.stream.read(&mut buffer);
        self.stream.set_nonblocking(false)?;
        match result {
            Ok(0) => Err(io::Error::new(io::ErrorKind::ConnectionAborted, "closed")),
            Ok(n) => {
                self.pending.extend_from_slice(&buffer[..n]);
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// The JSON-RPC id of a request or response (first element of a batch).
fn message_id(line: &str) -> Option<String> {
    let value = json::parse(line.trim()).ok()?;
    let fields = match value {
        Value::Object(fields) => fields,
        Value::Array(mut items) if !items.is_empty() => match items.swap_remove(0) {
            Value::Object(fields) => fields,
            _ => return None,
        },
        _ => return None,
    };
    fields
        .iter()
        .find(|(k, _)| k == "id")
        .map(|(_, v)| json::stringify(v))
}

fn method_of(line: &str) -> Option<String> {
    match json::parse(line.trim()) {
        Ok(Value::Object(fields)) => fields.into_iter().find_map(|(k, v)| match (k.as_str(), v) {
            ("method", Value::String(m)) => Some(m),
            _ => None,
        }),
        _ => None,
    }
}

/// The guest serves the same tool table and MCP handler, so the handshake is
/// answered locally: VoiceOS connects instantly even before AION has booted.
struct LocalHost;

impl ToolHost for LocalHost {
    fn specs(&self) -> Vec<ToolSpec> {
        aion_abi::tools::TOOL_SPECS.to_vec()
    }
    fn call(&mut self, _call: ToolCall) -> ToolResult {
        ToolResult {
            ok: false,
            text: "AION is not connected".to_owned(),
            card: None,
        }
    }
}

fn tool_error(id: &str, message: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"result":{{"content":[{{"type":"text","text":{}}}],"isError":true}}}}"#,
        json::stringify(&Value::String(message.to_owned()))
    )
}

fn run_serial(address: &str) -> io::Result<()> {
    let link: Arc<Mutex<Option<Link>>> = Arc::new(Mutex::new(None));
    let target = address.to_owned();

    // Heartbeat: connect when AION starts, notice when it stops, and keep the
    // guest's VOICEOS status indicator lit (it expires after 60 s of silence).
    {
        let link = Arc::clone(&link);
        let target = target.clone();
        thread::spawn(move || {
            let mut beat = 0u64;
            loop {
                // Never make a tool call wait behind a heartbeat: skip this
                // beat if a request currently holds the link.
                if let Ok(mut guard) = link.try_lock() {
                    if guard.is_none()
                        && let Ok(fresh) = Link::connect(&target)
                    {
                        blog!("connected to AION at {target}");
                        *guard = Some(fresh);
                    }
                    if let Some(active) = guard.as_mut() {
                        beat += 1;
                        let ping =
                            format!(r#"{{"jsonrpc":"2.0","id":"hb-{beat}","method":"ping"}}"#);
                        match active.request(&ping, Duration::from_secs(2)) {
                            // A slow reply is not a dead link. Reconnecting is what
                            // is slow: QEMU on Windows takes seconds to notice the
                            // old client is gone before it serves the new one.
                            Err(err) if err.kind() != io::ErrorKind::TimedOut => {
                                blog!("link lost ({err}); will retry");
                                *guard = None;
                            }
                            _ => {}
                        }
                    }
                }
                thread::sleep(Duration::from_secs(15));
            }
        });
    }

    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let mut local = LocalHost;
    for line in stdin.lock().lines() {
        let line = line?;
        // PowerShell 5 prefixes piped text with a UTF-8 BOM.
        let line = line.trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            continue;
        }
        let received = Instant::now();
        let method = method_of(line);
        let handled_here = method.as_deref().is_some_and(|m| {
            matches!(m, "initialize" | "ping" | "tools/list") || m.starts_with("notifications/")
        });
        blog!(
            "<- {} id={} ({} bytes){}",
            method.as_deref().unwrap_or("?"),
            message_id(line).as_deref().unwrap_or("-"),
            line.len(),
            if handled_here { " local" } else { "" }
        );
        let response = if handled_here {
            let response = aion_mcp::rpc::handle(&mut local, line);
            (response != "null").then_some(response)
        } else {
            forward(&link, &target, line)
        };
        if let Some(response) = response {
            writeln!(stdout, "{response}")?;
            stdout.flush()?;
            blog!("-> replied in {} ms total", received.elapsed().as_millis());
        }
    }
    Ok(())
}

fn forward(link: &Mutex<Option<Link>>, target: &str, line: &str) -> Option<String> {
    let id = message_id(line);
    let waited = Instant::now();
    let mut guard = link.lock().unwrap_or_else(|e| e.into_inner());
    if waited.elapsed() > Duration::from_millis(50) {
        blog!("waited {} ms for the link", waited.elapsed().as_millis());
    }
    // One retry covers a stale socket from a restarted VM: a failed connect or
    // probe means the request never reached the guest, so resending is safe.
    for _ in 0..2 {
        if guard.is_none() {
            match Link::connect(target) {
                Ok(fresh) => *guard = Some(fresh),
                Err(err) => {
                    blog!("cannot reach AION at {target}: {err}");
                    return id.map(|id| {
                        tool_error(
                            &id,
                            "AION is not running. Start it with `cargo xtask run`, then try again.",
                        )
                    });
                }
            }
        }
        let active = guard.as_mut()?;
        if let Err(err) = active.probe() {
            blog!("stale link ({err}); reconnecting");
            *guard = None;
            continue;
        }
        // Long timeout: some tools wait for an on-screen confirmation.
        let started = Instant::now();
        return match active.request(line, Duration::from_secs(120)) {
            Ok(reply) => {
                blog!(
                    "call id={} answered by AION in {} ms",
                    id.as_deref().unwrap_or("-"),
                    started.elapsed().as_millis()
                );
                reply
            }
            Err(err) => {
                blog!("{err}");
                if err.kind() != io::ErrorKind::TimedOut {
                    *guard = None;
                }
                id.map(|id| tool_error(&id, &format!("AION link error: {err}")))
            }
        };
    }
    id.map(|id| tool_error(&id, "Lost the connection to AION."))
}
