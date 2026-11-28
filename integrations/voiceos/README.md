# VoiceOS ↔ AION

VoiceOS (Windows/Mac) talks MCP to integrations. AION exposes its tools over MCP on **COM2**, which QEMU publishes on
the host as `127.0.0.1:7778`. `aion-voiceos-bridge` is the stdio MCP server VoiceOS launches; it forwards every
message to AION.

```
VoiceOS ──stdio MCP──▶ aion-voiceos-bridge.exe ──TCP 127.0.0.1:7778──▶ QEMU COM2 ──▶ AION svc/mcp.rs ──▶ tools
```

## Windows setup (5 steps)

1. **Build the bridge** (once, from the repo folder in PowerShell):
   `cargo build --release --manifest-path host\Cargo.toml -p aion-voiceos-bridge`
   It produces `host\target\release\aion-voiceos-bridge.exe`.
2. **Start AION:** `powershell -ExecutionPolicy Bypass -File tools\run-windows.ps1`. Wait for `AION: TIMER_ALIVE` and
   the console line "VoiceOS link ready on COM2".
3. **Check the link** in a second PowerShell window:
   `host\target\release\aion-voiceos-bridge.exe --check 127.0.0.1:7778`
   It should print `OK: initialize`, `OK: tools/list returned 18 tools` and an `OK: system_status` line.
4. **Add it to VoiceOS:** Settings → Integrations → Custom Integrations → **Add** → launch command (stdio):
   `C:\full\path\to\AION\host\target\release\aion-voiceos-bridge.exe --serial 127.0.0.1:7778`
5. **Talk to it.** Each call shows up on AION's screen as `[VoiceOS] <tool> -> <result>`:
   - "Ask AION for its status" → `system_status`
   - "Take a note on AION: buy milk", then "What notes are on AION?" → `take_note`, `list_notes`
   - "Open notes on AION" → `open_app`
   - "Show 'hello judges' on AION" → `show_message`
   - "What's on AION's screen?" → `get_screen`
   - "Reboot AION" → `power` (VoiceOS asks for confirmation first)

No AION running? `aion-voiceos-bridge.exe --mock` answers locally with the same tool list, which is handy for testing
the VoiceOS side on its own.

## What works in this baseline

| Tool | State |
|---|---|
| system_status, take_note, list_notes, show_message, open_app, close_app, get_screen, mute | working (notes are in memory until persistent storage lands) |
| power reboot / shutdown | reboot works everywhere; shutdown works on QEMU q35 (real-PC ACPI pending) |
| set_volume, speak | accepted and shown on screen; audio output pending (G4) |
| network_status | reports "no network driver yet" (G3) |
| list_files, read_file, search_files, run_program, type_text, ui_scroll | return "not available yet" |

Next: the HTTP transport (`http://localhost:7777/mcp`, VoiceOS "URL" integrations) once AION's TCP stack lands (G3 + G5).
