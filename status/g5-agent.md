# G5 AGENT — updated 2026-11-28
Done: Round 3 MCP JSON-RPC core, canonical tool schemas, VoiceOS bridge (`--serial`, `--mock`) and COM2 service are present. Round 4 step 1 committed as `TODO`: additive `Event::Status { key, value }`; MCP publishes `voiceos=COM2 OK` after a valid request and `NO LINK` until a request is seen or after 60 seconds idle, publishes `mode=Offline`, and the agent publishes the last tool name. `cargo check -p aion-abi -p aion-kernel --target x86_64-unknown-none` passes.
Doing: Round 4 step 2 activity feed; steps 3–6 tool execution and UI/file integrations.
Next: implement and commit steps in order. HTTP on :7777 and online LLM wait for G3 TCP.
Blocked/Needs: G6 UI should consume `Event::Status` keys `voiceos`, `mode`, and `agent` in the status bar and Monitor. Existing `UiCommand::{OpenApp, CloseApp, ShowMessage, Scroll}` is the shared UI action contract; I will add `Type(String)` and `ShowFiles(Vec<(String, usize)>)` for palette and FILES handoff, and expose the current screen description through shared state after G6 confirms the shape.
Merged to main: Round 4 step 1 is ready pending this status commit; shared main baseline merged into this worktree.
