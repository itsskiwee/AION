use crate::{
    ToolCall, ToolHost, ToolResult, ToolSpec,
    json::{self, Value},
};
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

pub type Handler = Box<dyn FnMut(&Value) -> ToolResult>;
#[derive(Default)]
pub struct ToolRegistry {
    entries: Vec<(ToolSpec, Handler)>,
}
impl ToolRegistry {
    pub fn register(&mut self, spec: ToolSpec, handler: Handler) {
        self.entries.push((spec, handler));
    }
    pub fn specs_ref(&self) -> &[(ToolSpec, Handler)] {
        &self.entries
    }
}
impl ToolHost for ToolRegistry {
    fn specs(&self) -> Vec<ToolSpec> {
        self.entries.iter().map(|(s, _)| s.clone()).collect()
    }
    fn call(&mut self, c: ToolCall) -> ToolResult {
        let Some((spec, handler)) = self.entries.iter_mut().find(|(s, _)| s.name == c.name) else {
            return err(format!("unknown tool: {}", c.name));
        };
        let args = match json::parse(&c.args_json) {
            Ok(v @ Value::Object(_)) => v,
            Ok(_) => return err("arguments must be a JSON object".to_string()),
            Err(_) => return err("invalid JSON arguments".to_string()),
        };
        if !validate(spec.input_schema, &args) {
            return err("arguments do not match tool schema".to_string());
        }
        handler(&args)
    }
}
fn err(text: String) -> ToolResult {
    ToolResult {
        ok: false,
        text,
        card: None,
    }
}
// Supports the schema subset used by tool contracts: required/properties/type/enum.
fn validate(schema: &str, args: &Value) -> bool {
    let Ok(Value::Object(root)) = json::parse(schema) else {
        return false;
    };
    let Value::Object(values) = args else {
        return false;
    };
    if let Some(Value::Array(req)) = get(&root, "required") {
        for r in req {
            if let Value::String(k) = r {
                if !values.iter().any(|(n, _)| n == k) {
                    return false;
                }
            }
        }
    }
    if let Some(Value::Object(props)) = get(&root, "properties") {
        for (k, v) in values {
            if let Some(rule) = props.iter().find(|(n, _)| n == k).map(|(_, v)| v) {
                if !matches_rule(rule, v) {
                    return false;
                }
            }
        }
    }
    true
}
fn get<'a>(o: &'a [(String, Value)], k: &str) -> Option<&'a Value> {
    o.iter().find(|(n, _)| n == k).map(|(_, v)| v)
}
fn matches_rule(rule: &Value, v: &Value) -> bool {
    let Value::Object(r) = rule else { return true };
    let ty = match v {
        Value::String(_) => "string",
        Value::Number(_) => "number",
        Value::Bool(_) => "boolean",
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        Value::Null => "null",
    };
    if let Some(Value::String(want)) = get(r, "type") {
        if want != ty {
            return false;
        }
    }
    if let Some(Value::Array(enums)) = get(r, "enum") {
        if !enums.contains(v) {
            return false;
        }
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;
    #[test]
    fn validates_and_dispatches() {
        let mut r = ToolRegistry::default();
        r.register(ToolSpec{name:"echo",description:"",input_schema:r#"{"type":"object","required":["x"],"properties":{"x":{"type":"string","enum":["ok"]}}}"#,confirm:false,read_only:true},Box::new(|_|ToolResult{ok:true,text:"yes".into(),card:None}));
        let call = |s: &str| ToolCall {
            id: 1,
            name: "echo".into(),
            args_json: s.into(),
            source: Source::Palette,
        };
        assert!(r.call(call(r#"{"x":"ok"}"#)).ok);
        assert!(!r.call(call(r#"{"x":3}"#)).ok);
        assert!(!r.call(call("{}")).ok);
    }
}
