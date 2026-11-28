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
            "aion-voiceos-bridge --mock | --serial HOST:PORT\nMCP over newline-delimited JSON-RPC on stdin/stdout."
        );
        return;
    }
    if args.iter().any(|arg| arg == "--mock") {
        run_mock();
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
