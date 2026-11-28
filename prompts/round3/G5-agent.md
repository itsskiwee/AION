# Round 3: G5 AGENT + VoiceOS (id g5-agent)

**The owner has VoiceOS installed on Windows right now** and is trying to connect it to AION. Your job: make that work today, in
three steps, each usable on its own.

VoiceOS facts: Mac/Windows app; integrations are MCP servers, added under Settings → Integrations → Custom Integrations → Add,
either as a **launch command (stdio)** or a **URL + Authorization header**. Tools follow standard MCP (`tools/list`, `tools/call`,
`inputSchema`, text content).

Do these in order. Merge each one as soon as it's green:

1. **`host/aion-voiceos-bridge` with `--mock` (ship within 30 minutes).** A std Rust binary (its own Cargo workspace under `host/`, or a
   member of G2's `host/` workspace; agree with G2) that speaks **MCP over stdio** (newline-delimited JSON-RPC) using your `aion-mcp`
   crate. `--mock` serves the real `TOOL_SPECS` and answers calls locally ("Opened notes (mock)"), so the owner can confirm the
   VoiceOS integration UX right away. It must build natively on Windows (`cargo build --release` gives `aion-voiceos-bridge.exe`).
   Write `integrations/voiceos/README.md`: a 5-step Windows setup with the exact launch command, e.g.
   `C:\path\AION\host\target\release\aion-voiceos-bridge.exe --mock`, and demo phrases.
2. **MCP over COM2 (works before TCP exists).** QEMU exposes AION's COM2 (0x2F8) as `tcp 127.0.0.1:7778` (G2 adds
   `-chardev socket,id=mcp,host=127.0.0.1,port=7778,server=on,wait=off -device isa-serial,chardev=mcp`; until then add it by hand).
   The main agent is adding `aion_x86_io::com2_init()`, `com2_read_byte() -> Option<u8>` and `com2_write(&[u8])`. Kernel
   `svc/mcp.rs`: read newline-delimited JSON-RPC from COM2, dispatch through `aion-mcp` and the tool registry, and write responses
   with a trailing `\n`. Bridge mode `--serial 127.0.0.1:7778` forwards stdio ↔ TCP. **This is the first real VoiceOS → AION path.**
   Every call publishes `ToolStarted/ToolFinished` so cards appear on AION's screen.
3. **`svc/agent.rs`** (AGENT-04): the tool registry with real handlers (`system_status`, `show_message`, `open_app`/`close_app` via
   `Event::UiCommand` (the main agent adds the variant to `aion-abi` now), `take_note`/`list_notes` (in-memory until BOOT-10),
   `set_volume`/`mute` via G4's `svc::audio::set_volume` (stub until it exists), `network_status` from the last `Event::Net`).
   Transcripts and palette text go through the offline intent engine; then the confirmation flow.
4. **AGENT-03**: fuzzy intents, 50+ test phrases, including the keyword-spotter style "open notes", "volume up", "aion status".
5. **HTTP transport** (AGENT-06/07) on G3's `aion_net::http` once it lands: `POST /mcp` (JSON, SSE when only SSE is accepted),
   `Mcp-Session-Id`, `Authorization: Bearer <token>` (token from `Hal::random_u64`, logged as `AION: MCP_READY port=7777 token=..`
   and shown by G6). Bridge mode `--http http://localhost:7777/mcp --token T`. Then try VoiceOS's **URL** integration directly against
   `http://localhost:7777/mcp`.
6. AGENT-09/10 online LLM only after 1–5.

Status: `status/g5-agent.md` with task IDs after every merge, and say **exactly** what the owner should type into VoiceOS.
