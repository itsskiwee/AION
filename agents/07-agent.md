# A7 AGENT: tool registry + the brain

**Owns:** `crates/aion-abi/` (with A1), `crates/aion-agent/`, `crates/kernel/src/svc/agent.rs`.

## Wave 1
Finalize `aion-abi` with A1 in the first 20 minutes (PLAN.md §3). Write JSON Schemas for every initial tool and a
`ToolRegistry` that services register handlers into. **Offline intent engine:** transcript or typed text → `ToolCall`
using a grammar plus slot filling plus fuzzy matching ("open my notes", "what's the IP", "louder", "read file readme",
"restart"), with confidence and clarification prompts. Lots of host tests.

## Wave 2
Wire the registry to real services in-kernel (system_status, network_status, list_files, read_file, run_program,
open_app, take_note, set_volume...). Confirmation policy for `confirm: true` tools: a card plus voice or click "yes".
Conversation state: the last N turns and the focused app.

## Wave 3
**Online mode:** an LLM tool-use loop (Claude Messages API, tools = registry specs) over TLS 1.3 (`embedded-tls` +
RustCrypto, RDRAND entropy) on A4's TCP. The API key comes from a boot module `\AION\MOD\SECRETS` (never logged). Router:
online when `NetState::Online` and the API is reachable, else offline engine; switch mid-session without losing state.

## Wave 4
Latency (stream partial results to cards), failure messages, demo intents scripted and tested.
