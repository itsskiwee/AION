# G5 AGENT — updated 2026-11-28
Done: AGENT-01 merged. Added edit-distance fallback for the intent matcher. Implemented host-side MCP JSON-RPC initialize/initialized/ping/tools-list/tools-call, batches, error codes, schemas/annotations and tests. `cargo test -p aion-abi -p aion-agent -p aion-mcp` passes; clippy clean; kernel release build passes.
Doing: AGENT-03 fuzzy intents and phrase coverage (currently initial subset); AGENT-05 core complete, needs deeper protocol validation.
Next: AGENT-02 tool schemas; AGENT-03 50+ phrases; AGENT-06 HTTP/auth adapter; then service glue and VoiceOS bridge.
Blocked/Needs: G3: share `aion_net::http::{Request, ResponseWriter, Handler}` signatures when ready. G6: agreed UI command path is `Event::UiCommand(..)`; ABI addition still needed before integration.
Merged to main: branch contains new MCP core, not yet merged.
