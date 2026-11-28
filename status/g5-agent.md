# G5 AGENT — updated 2026-11-28
Done: AGENT-01 merged. MCP JSON-RPC initialize/initialized/ping/tools-list/tools-call, batches, error codes and host tests implemented. Added canonical `TOOL_SPECS` for the 18 requested tools with descriptions, schemas, and read-only/destructive metadata. `cargo test -p aion-abi -p aion-agent -p aion-mcp` passes; clippy clean; kernel release build passes.
Doing: AGENT-03 fuzzy intents and phrase coverage (currently initial subset); AGENT-05 core complete, needs deeper protocol validation.
Next: AGENT-03 50+ phrases; AGENT-06 HTTP/auth adapter; then service glue and VoiceOS bridge.
Blocked/Needs: G3 has not started; HTTP handler signatures unavailable, so MCP transport is waiting on their crate API while JSON-RPC work proceeds. G6: add `Event::UiCommand(..)` contract before tool integration.
Merged to main: `ad50845` MCP JSON-RPC core. Tool specs commit pending.
