//! Canonical model-facing tool definitions shared by native agent and MCP.
use crate::ToolSpec;
const EMPTY: &str = r#"{"type":"object","properties":{},"additionalProperties":false}"#;
const APP: &str = r#"{"type":"object","properties":{"app":{"type":"string","enum":["calculator","terminal","browser","files","editor","settings","taskmgr","clock","about","notes","monitor"]}},"required":["app"],"additionalProperties":false}"#;
const PATH: &str = r#"{"type":"object","properties":{"path":{"type":"string","minLength":1}},"required":["path"],"additionalProperties":false}"#;
const TEXT: &str = r#"{"type":"object","properties":{"text":{"type":"string","minLength":1}},"required":["text"],"additionalProperties":false}"#;
const LEVEL: &str = r#"{"type":"object","properties":{"level":{"type":"integer","minimum":0,"maximum":100}},"required":["level"],"additionalProperties":false}"#;
const POWER: &str = r#"{"type":"object","properties":{"action":{"type":"string","enum":["reboot","shutdown"]}},"required":["action"],"additionalProperties":false}"#;
const QUERY: &str = r#"{"type":"object","properties":{"query":{"type":"string","minLength":1}},"required":["query"],"additionalProperties":false}"#;
const EXPRESSION: &str = r#"{"type":"object","properties":{"expression":{"type":"string","minLength":1,"maxLength":512}},"required":["expression"],"additionalProperties":false}"#;
pub static TOOL_SPECS: &[ToolSpec] = &[
    ToolSpec {
        name: "system_status",
        description: "Report AION uptime, memory, CPU and current operating state.",
        input_schema: EMPTY,
        confirm: false,
        read_only: true,
    },
    ToolSpec {
        name: "network_status",
        description: "Report AION network link, IP address, gateway and DNS state.",
        input_schema: EMPTY,
        confirm: false,
        read_only: true,
    },
    ToolSpec {
        name: "list_files",
        description: "List files on the AION virtual machine's own disk (not the host PC). Use / for the top level, or a folder such as /notes.",
        input_schema: PATH,
        confirm: false,
        read_only: true,
    },
    ToolSpec {
        name: "read_file",
        description: "Read a text file from the AION virtual machine's disk by absolute path, e.g. /notes/todo.txt.",
        input_schema: PATH,
        confirm: false,
        read_only: true,
    },
    ToolSpec {
        name: "search_files",
        description: "Find files on the AION virtual machine's disk whose names match a query.",
        input_schema: QUERY,
        confirm: false,
        read_only: true,
    },
    ToolSpec {
        name: "run_program",
        description: "Launch an installed AION program by its name.",
        input_schema: r#"{"type":"object","properties":{"program":{"type":"string"}},"required":["program"],"additionalProperties":false}"#,
        confirm: true,
        read_only: false,
    },
    ToolSpec {
        name: "open_app",
        description: "Open an app inside AION, the operating system running in the QEMU window. These AION tools are your controls for that virtual machine. Apps: calculator, terminal, browser, files (file manager), editor/notes (text editor), clock, monitor (task manager), settings, about. To visit a website, use browse instead.",
        input_schema: APP,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "browse",
        description: "Open AION's web browser (reusing an open browser window) and load a URL or search words, e.g. example.com or https://example.com/page.",
        input_schema: r#"{"type":"object","properties":{"url":{"type":"string","minLength":1}},"required":["url"],"additionalProperties":false}"#,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "calculate",
        description: "Evaluate a math expression and show its result in AION's Calculator app.",
        input_schema: EXPRESSION,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "close_app",
        description: "Close the named app's windows inside AION (for example close files closes only the file manager).",
        input_schema: APP,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "show_message",
        description: "Show a message card on the AION screen.",
        input_schema: TEXT,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "take_note",
        description: "Save a note in AION's Notes app.",
        input_schema: TEXT,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "list_notes",
        description: "List notes saved in AION's Notes app.",
        input_schema: EMPTY,
        confirm: false,
        read_only: true,
    },
    ToolSpec {
        name: "set_volume",
        description: "Set speaker volume from 0 (silent) to 100 (maximum).",
        input_schema: LEVEL,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "mute",
        description: "Mute AION's speaker output.",
        input_schema: EMPTY,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "speak",
        description: "Speak a short text response aloud through AION's speakers.",
        input_schema: TEXT,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "ui_scroll",
        description: "Scroll the currently open AION app up or down.",
        input_schema: r#"{"type":"object","properties":{"direction":{"type":"string","enum":["up","down"]},"amount":{"type":"integer","minimum":1,"maximum":20}},"required":["direction"],"additionalProperties":false}"#,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "type_text",
        description: "Type text into the app that has focus inside AION, e.g. the text editor, the terminal, or the browser address bar. End with a newline to press Enter. Open or focus the app first.",
        input_schema: TEXT,
        confirm: false,
        read_only: false,
    },
    ToolSpec {
        name: "power",
        description: "Restart or shut down AION. This action requires user confirmation.",
        input_schema: POWER,
        confirm: true,
        read_only: false,
    },
    ToolSpec {
        name: "get_screen",
        description: "Describe the apps, transcript and cards currently visible on AION's screen.",
        input_schema: EMPTY,
        confirm: false,
        read_only: true,
    },
];
