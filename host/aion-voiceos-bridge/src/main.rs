use aion_abi::{
    ToolCall, ToolHost, ToolResult, ToolSpec,
    json::{self, Value},
};
use std::{
    env,
    io::{self, BufRead, Read, Write},
    net::TcpStream,
    process, thread,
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
    use std::{io::BufRead, time::Duration};
    let mut stream = match TcpStream::connect(target) {
        Ok(stream) => stream,
        Err(err) => {
            println!("FAIL: cannot connect to AION at {target}: {err}");
            println!("Is AION running with COM2 forwarded to port 7778?");
            return 1;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(clone) = stream.try_clone() else {
        return 1;
    };
    let mut reader = io::BufReader::new(clone);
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
                    println!("FAIL: no reply from AION (timeout)");
                    return 1;
                }
                Ok(_) if line.trim_start().starts_with('{') => break,
                Ok(_) => continue,
            }
        }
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

fn run_serial(address: &str) -> io::Result<()> {
    let stream = TcpStream::connect(address)?;
    let mut writer = stream.try_clone()?;
    thread::spawn(move || -> io::Result<()> {
        let stdin = io::stdin();
        let mut reader = io::BufReader::new(stdin.lock());
        let mut line = Vec::new();
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            writer.write_all(&line)?;
            if line.last() != Some(&b'\n') {
                writer.write_all(b"\n")?;
            }
            writer.flush()?;
        }
        Ok(())
    });

    let mut reader = io::BufReader::new(stream);
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let mut buffer = [0; 4096];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            return Ok(());
        }
        stdout.write_all(&buffer[..count])?;
        stdout.flush()?;
    }
}
