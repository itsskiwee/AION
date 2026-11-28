# A8 MCP: VoiceOS compatibility layer

**Owns:** `crates/aion-mcp/`, `crates/kernel/src/svc/mcp.rs`, `host/aion-voiceos-bridge/`, `integrations/voiceos/`.
VoiceOS (voiceos.com, WakoAI) runs on Mac/Windows; its integrations are MCP servers over stdio or a URL with an
`Authorization` header. Docs: https://www.voiceos.com/llms-full.txt and
https://www.voiceos.com/guide/build-mcp-integration. Check docs.voiceos.com for the manifest schema.

## Wave 1
MCP server core in `no_std`: JSON-RPC 2.0, `initialize` (protocol version negotiation, capabilities.tools),
`notifications/initialized`, `tools/list` (from the registry specs), `tools/call` (→ `ToolHost`), `ping`, errors.
**Streamable HTTP** transport on top of A4's HTTP server trait (POST /mcp, JSON or SSE response, `Mcp-Session-Id`),
plus Bearer token auth (token generated with RDRAND at boot, shown on screen). Build `aion-voiceos-bridge` (std, host):
a stdio MCP server that forwards JSON-RPC over TCP to AION. Test both with MCP Inspector
(`npx @modelcontextprotocol/inspector`) against a host-side mock ToolHost.

## Wave 2
In-kernel on A4's TCP :7777; host `curl`/Inspector reaches it through QEMU hostfwd. Every call publishes
`ToolStarted/ToolFinished` so A9 shows cards. Tool annotations (readOnly/destructive) from `ToolSpec.confirm`.

## Wave 3
**Real VoiceOS end-to-end** on the Mac/Windows laptop: add a custom integration by URL, else via the bridge launch
command. Tune tool descriptions so VoiceOS's agent picks them reliably. Write `integrations/voiceos/README.md` (setup in 5 steps) and
any manifest/AGENTS.md the VoiceOS SDK expects.

## Wave 4
Demo script for the VoiceOS path; robustness (reconnects, AION reboot mid-session); stretch: MCP resources
(`aion://screen`, `aion://notes`) and progress notifications.
