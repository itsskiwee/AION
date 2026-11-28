# VoiceOS with AION

This first integration uses a local mock so you can check VoiceOS's MCP setup
before connecting it to a running AION machine. It serves AION's real tool
names and input schemas; tool calls return local demo results.

## Windows setup

1. Install Rust for Windows and clone the AION repository, or open the existing
   AION checkout in File Explorer.
2. Open PowerShell in the repository folder and build the bridge:
   `cargo build --release --manifest-path host\Cargo.toml`
3. In VoiceOS, open **Settings → Integrations → Custom Integrations → Add**.
4. Choose **Launch command (stdio)** and enter the full path to the executable
   followed by `--mock`, for example:
   `C:\path\AION\host\target\release\aion-voiceos-bridge.exe --mock`
5. Save the integration. Type **“Open notes”** into VoiceOS and confirm it
   returns “Opened notes (mock)”. The bridge speaks newline-delimited MCP
   JSON-RPC on stdio.

## Demo phrases

- “Open notes” → `open_app` with `app: "notes"` → “Opened notes (mock)”
- “AION status” → `system_status` → “AION is ready (mock)”
- “Set volume to 40” → `set_volume` → “Set volume to 40 (mock)”

The mock does not modify an AION machine. Use the serial transport when the
COM2-backed MCP service is available; HTTP integration will be documented once
the authenticated `/mcp` endpoint is implemented.

The serial forwarding mode is also available in the bridge for the COM2
endpoint: `aion-voiceos-bridge.exe --serial 127.0.0.1:7778`. It connects the
VoiceOS stdio process to QEMU's TCP socket. The kernel MCP service still needs
to be implemented before this command can reach AION tools.
