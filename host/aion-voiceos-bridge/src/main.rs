use aion_abi::{
    ToolCall, ToolHost, ToolResult, ToolSpec,
    json::{self, Value},
};
use std::{
    env,
    io::{self, BufRead, Write},
    process,
};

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

const USAGE: &str = "\
aion-voiceos-bridge: MCP (newline-delimited JSON-RPC on stdin/stdout) for VoiceOS.

  --serial HOST:PORT   forward to a running AION over its COM2 channel
                       (QEMU: -chardev socket,...,port=7778; default 127.0.0.1:7778)
  --mock               answer locally with AION's real tool list (no AION needed)
  --check [HOST:PORT]  connect to AION, run initialize + tools/list + system_status, print the result

VoiceOS: Settings > Integrations > Custom Integrations > Add > launch command:
  C:\\path\\to\\aion-voiceos-bridge.exe --serial 127.0.0.1:7778";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return;
    }
    if args.iter().any(|a| a == "--mock") {
        run_mock();
        return;
    }
    if let Some(index) = args.iter().position(|a| a == "--check") {
        let target = args
            .get(index + 1)
            .map(String::as_str)
            .unwrap_or("127.0.0.1:7778");
        process::exit(run_check(target));
    }
    if let Some(index) = args.iter().position(|a| a == "--serial") {
        let target = args
            .get(index + 1)
            .map(String::as_str)
            .unwrap_or("127.0.0.1:7778");
        run_serial(target);
        return;
    }
    eprintln!("Unknown arguments. Run with --help.");
    process::exit(2);
}

/// Forward stdin lines to AION's COM2 socket and AION's lines to stdout.
/// Reconnects if AION restarts; requests sent while AION is down get a
/// JSON-RPC error so VoiceOS doesn't hang.
fn run_serial(target: &str) {
    use std::io::BufReader;
    use std::net::TcpStream;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    let connect = |quiet: bool| -> Option<TcpStream> {
        match TcpStream::connect(target) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                eprintln!("aion-voiceos-bridge: connected to AION at {target}");
                Some(stream)
            }
            Err(err) => {
                if !quiet {
                    eprintln!("aion-voiceos-bridge: AION not reachable at {target}: {err}");
                }
                None
            }
        }
    };
    let link: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(connect(false)));
    let stdout = Arc::new(Mutex::new(io::stdout()));

    // AION -> VoiceOS: one reader thread per connection.
    let spawn_reader =
        |stream: &TcpStream, out: Arc<Mutex<io::Stdout>>, link: Arc<Mutex<Option<TcpStream>>>| {
            let Ok(reader) = stream.try_clone() else {
                return;
            };
            std::thread::spawn(move || {
                for line in BufReader::new(reader).lines() {
                    let Ok(line) = line else { break };
                    let line = line.trim();
                    // AION only sends JSON-RPC responses on COM2; ignore noise.
                    if !line.starts_with('{') && !line.starts_with('[') {
                        continue;
                    }
                    let mut out = out.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = writeln!(out, "{line}").and_then(|_| out.flush());
                }
                eprintln!("aion-voiceos-bridge: AION disconnected");
                *link.lock().unwrap_or_else(|e| e.into_inner()) = None;
            });
        };
    if let Some(stream) = link.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        spawn_reader(stream, stdout.clone(), link.clone());
    }

    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let mut guard = link.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            if let Some(stream) = connect(true) {
                spawn_reader(&stream, stdout.clone(), link.clone());
                *guard = Some(stream);
            }
        }
        let sent = guard
            .as_mut()
            .map(|s| {
                writeln!(s, "{}", line.trim())
                    .and_then(|_| s.flush())
                    .is_ok()
            })
            .unwrap_or(false);
        drop(guard);
        if !sent {
            *link.lock().unwrap_or_else(|e| e.into_inner()) = None;
            // Answer requests (not notifications) with an error.
            if let Ok(value) = json::parse(&line) {
                if let Value::Object(fields) = value {
                    if let Some((_, id)) = fields.iter().find(|(k, _)| k == "id") {
                        let reply = format!(
                            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32000,\"message\":\"AION is not running or not reachable at {target}\"}}}}",
                            json::stringify(id)
                        );
                        let mut out = stdout.lock().unwrap_or_else(|e| e.into_inner());
                        let _ = writeln!(out, "{reply}").and_then(|_| out.flush());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// One-shot link test for the owner: prints what VoiceOS would see.
fn run_check(target: &str) -> i32 {
    use std::io::BufReader;
    use std::net::TcpStream;
    use std::time::Duration;
    let mut stream = match TcpStream::connect(target) {
        Ok(s) => s,
        Err(err) => {
            println!("FAIL: cannot connect to AION at {target}: {err}");
            println!("Is AION running in QEMU with COM2 on port 7778 (tools\\run-windows.ps1)?");
            return 1;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(clone) = stream.try_clone() else {
        return 1;
    };
    let mut reader = BufReader::new(clone);
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"aion-bridge-check","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"system_status","arguments":{}}}"#,
    ];
    for request in requests {
        if writeln!(stream, "{request}")
            .and_then(|_| stream.flush())
            .is_err()
        {
            println!("FAIL: AION closed the connection");
            return 1;
        }
        if request.contains("notifications/") {
            continue;
        }
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => {
                    println!(
                        "FAIL: no reply from AION (timeout). Is the kernel booted to TIMER_ALIVE?"
                    );
                    return 1;
                }
                Ok(_) if line.trim_start().starts_with('{') => break,
                Ok(_) => continue,
            }
        }
        let summary = match json::parse(line.trim()) {
            Ok(Value::Object(fields)) => fields
                .iter()
                .find(|(k, _)| k == "result" || k == "error")
                .map(|(k, v)| (k.clone(), v.clone())),
            _ => None,
        };
        match summary {
            Some((kind, value)) if kind == "error" => {
                println!("FAIL: {}", json::stringify(&value));
                return 1;
            }
            Some((_, Value::Object(result))) => {
                if let Some((_, Value::Array(tools))) = result.iter().find(|(k, _)| k == "tools") {
                    println!("OK: tools/list returned {} tools", tools.len());
                } else if let Some((_, info)) = result.iter().find(|(k, _)| k == "serverInfo") {
                    println!("OK: initialize, server {}", json::stringify(info));
                } else if let Some((_, Value::Array(content))) =
                    result.iter().find(|(k, _)| k == "content")
                {
                    for item in content {
                        if let Value::Object(f) = item {
                            if let Some((_, Value::String(t))) = f.iter().find(|(k, _)| k == "text")
                            {
                                println!("OK: system_status: {t}");
                            }
                        }
                    }
                }
            }
            _ => println!("? {}", line.trim()),
        }
    }
    println!("AION link works. Add this to VoiceOS as a launch command:");
    println!("  <path>\\aion-voiceos-bridge.exe --serial {target}");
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
        if line.trim().is_empty() {
            continue;
        }
        let notification = line.contains("\"method\":\"notifications/initialized\"");
        let response = aion_mcp::rpc::handle(&mut host, &line);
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
