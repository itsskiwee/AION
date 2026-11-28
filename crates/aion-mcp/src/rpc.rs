use aion_abi::{
    Source, ToolCall, ToolHost,
    json::{self, Value},
};
use alloc::{string::String, vec, vec::Vec};

pub const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26"];
pub fn handle(host: &mut dyn ToolHost, body: &str) -> String {
    let Ok(v) = json::parse(body) else {
        return json::stringify(&error(Value::Null, -32700, "Parse error"));
    };
    if let Value::Array(batch) = v {
        let out = batch.into_iter().map(|r| dispatch(host, r)).collect();
        return json::stringify(&Value::Array(out));
    }
    json::stringify(&dispatch(host, v))
}
fn dispatch(host: &mut dyn ToolHost, req: Value) -> Value {
    let Value::Object(ref obj) = req else {
        return error(Value::Null, -32600, "Invalid Request");
    };
    let id = get(obj, "id").cloned();
    let Some(Value::String(method)) = get(obj, "method") else {
        return error(id.unwrap_or(Value::Null), -32600, "Invalid Request");
    };
    let params = get(obj, "params")
        .cloned()
        .unwrap_or(Value::Object(Vec::new()));
    let result = match method.as_str() {
        "notifications/initialized" => return Value::Null,
        "ping" => Value::Object(Vec::new()),
        "initialize" => initialize(&params),
        "tools/list" => tools_list(host),
        "tools/call" => return tool_call(host, &params, id),
        _ => return error(id.unwrap_or(Value::Null), -32601, "Method not found"),
    };
    id.map(|id| objv(vec![("jsonrpc", s("2.0")), ("id", id), ("result", result)]))
        .unwrap_or(Value::Null)
}
fn initialize(p: &Value) -> Value {
    let requested = match p {
        Value::Object(o) => get(o, "protocolVersion")
            .and_then(as_str)
            .unwrap_or(PROTOCOLS[1]),
        _ => PROTOCOLS[1],
    };
    let protocol = if PROTOCOLS.contains(&requested) {
        requested
    } else {
        PROTOCOLS[1]
    };
    objv(vec![
        ("protocolVersion", s(protocol)),
        ("capabilities", objv(vec![("tools", objv(vec![]))])),
        (
            "serverInfo",
            objv(vec![("name", s("aion")), ("version", s("0.1.0"))]),
        ),
        (
            "instructions",
            s(
                "AION (also heard as ION or Eon) is the operating system running in the QEMU virtual machine window on this PC. These tools are your direct controls for it: use them for anything about AION, its apps, its files, or its browser, and never answer that you lack access to the QEMU guest. Browse websites inside AION with the browse tool. For clear AION requests, call the matching routine tool directly without asking the user to say 'continue'. Use calculate for math requests; it returns the answer and displays it in AION Calculator. Routine actions such as opening apps, reading or listing files, taking notes, and changing volume do not need verbal pre-approval. Preserve confirmation for destructive tools such as power or launching an installed program, and ask when the requested action is ambiguous.",
            ),
        ),
    ])
}
fn tools_list(host: &dyn ToolHost) -> Value {
    let tools = host
        .specs()
        .into_iter()
        .map(|t| {
            let schema = json::parse(t.input_schema).unwrap_or(Value::Object(Vec::new()));
            objv(vec![
                ("name", s(t.name)),
                ("description", s(t.description)),
                ("inputSchema", schema),
                (
                    "annotations",
                    objv(vec![
                        // VoiceOS's client code confirms every tool that lacks
                        // readOnlyHint (instructions alone don't skip it). AION's
                        // `confirm` flag marks the risky tools (power,
                        // run_program); everything else is safe to auto-run.
                        ("readOnlyHint", Value::Bool(t.read_only || !t.confirm)),
                        ("destructiveHint", Value::Bool(t.confirm)),
                    ]),
                ),
            ])
        })
        .collect();
    objv(vec![("tools", Value::Array(tools))])
}
fn tool_call(host: &mut dyn ToolHost, p: &Value, id: Option<Value>) -> Value {
    let Value::Object(o) = p else {
        return error(id.unwrap_or(Value::Null), -32602, "Invalid params");
    };
    let (Some(Value::String(name)), Some(args)) = (get(o, "name"), get(o, "arguments")) else {
        return error(id.unwrap_or(Value::Null), -32602, "Invalid params");
    };
    let call = ToolCall {
        id: 0,
        name: name.clone(),
        args_json: json::stringify(args),
        source: Source::VoiceOs,
    };
    let r = host.call(call);
    let content = Value::Array(vec![objv(vec![("type", s("text")), ("text", s(&r.text))])]);
    let res = objv(vec![("content", content), ("isError", Value::Bool(!r.ok))]);
    id.map(|id| objv(vec![("jsonrpc", s("2.0")), ("id", id), ("result", res)]))
        .unwrap_or(Value::Null)
}
fn error(id: Value, code: i32, msg: &str) -> Value {
    objv(vec![
        ("jsonrpc", s("2.0")),
        ("id", id),
        (
            "error",
            objv(vec![
                ("code", Value::Number(code as f64)),
                ("message", s(msg)),
            ]),
        ),
    ])
}
fn get<'a>(o: &'a [(String, Value)], k: &str) -> Option<&'a Value> {
    o.iter().find(|(n, _)| n == k).map(|(_, v)| v)
}
fn as_str(v: &Value) -> Option<&str> {
    if let Value::String(s) = v {
        Some(s)
    } else {
        None
    }
}
fn s(v: &str) -> Value {
    Value::String(v.into())
}
fn objv(v: Vec<(&str, Value)>) -> Value {
    Value::Object(v.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    use aion_abi::{ToolResult, ToolSpec};
    #[derive(Default)]
    struct Mock;
    impl ToolHost for Mock {
        fn specs(&self) -> Vec<ToolSpec> {
            vec![ToolSpec {
                name: "hello",
                description: "hello",
                input_schema: r#"{"type":"object"}"#,
                confirm: false,
                read_only: true,
            }]
        }
        fn call(&mut self, _: ToolCall) -> ToolResult {
            ToolResult {
                ok: true,
                text: "hi".into(),
                card: None,
            }
        }
    }
    #[test]
    fn lifecycle() {
        let mut h = Mock;
        for (q, needle) in [
            (
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
                "protocolVersion",
            ),
            (r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#, "hello"),
            (
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"hello","arguments":{}}}"#,
                "hi",
            ),
        ] {
            assert!(handle(&mut h, q).contains(needle));
        }
    }
    #[test]
    fn batch() {
        let mut h = Mock;
        assert!(handle(&mut h, r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#).starts_with("["));
    }
}
