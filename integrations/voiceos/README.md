# VoiceOS with AION

This first integration uses a local mock so you can check VoiceOS's MCP setup
before connecting it to a running AION machine. It serves AION's real tool
names and input schemas; tool calls return local demo results.

## Windows setup

1. Install Rust for Windows and clone the AION repository, or open the existing
   AION checkout in File Explorer.
2. Open PowerShell in the repository folder and build the bridge. On the
   Windows setup used for AION, run:

   ```powershell
   $env:PATH = "C:\msys64\ucrt64\bin;$env:PATH"
   $env:RUSTUP_TOOLCHAIN = '1.99.0-x86_64-pc-windows-gnu'
   cargo build --release --target x86_64-pc-windows-gnu --manifest-path host\aion-voiceos-bridge\Cargo.toml
   ```
3. In VoiceOS, open **Settings → Integrations → Custom Integrations → Add**.
4. Choose **Launch command (stdio)** and enter the full path to the executable
   followed by `--mock`, for example:
   `C:\path\AION\host\target\x86_64-pc-windows-gnu\release\aion-voiceos-bridge.exe --mock`
5. Save the integration. Type **“Open notes”** into VoiceOS and confirm it
   returns “Opened notes (mock)”. The bridge speaks newline-delimited MCP
   JSON-RPC on stdio.

## Demo phrases

- “Open notes” → `open_app` with `app: "notes"` → “Opened notes (mock)”
- “AION status” → `system_status` → “AION is ready (mock)”
- “Set volume to 40” → `set_volume` → “Set volume to 40 (mock)”

The mock does not modify an AION machine. To connect VoiceOS to a running AION
QEMU instance, expose COM2 as a local TCP socket by adding these QEMU arguments
if your launcher does not already include them:

```text
-chardev socket,id=mcp,host=127.0.0.1,port=7778,server=on,wait=off,nodelay=on
-device isa-serial,chardev=mcp
```

Then choose **Launch command (stdio)** for the VoiceOS integration and use:

```text
C:\path\AION\host\target\x86_64-pc-windows-gnu\release\aion-voiceos-bridge.exe --serial 127.0.0.1:7778
```

The bridge forwards tool calls between VoiceOS and the kernel's COM2 MCP
service. It answers `initialize` and `tools/list` itself (the guest serves the
same tool table), so VoiceOS connects even before AION boots; tool calls made
while AION is down return "AION is not running". It reconnects automatically
when the VM starts or restarts, and pings every 15 s to keep the VOICEOS
status indicator lit. Requests are written in 14-byte chunks because QEMU's
Windows socket backend otherwise feeds the guest UART at ~14 bytes/second. Use `--mock` for the local demo instead. HTTP integration is pending
the authenticated `/mcp` endpoint.

Routine AION tools such as opening apps, listing files, changing volume, and
saving notes are marked non-destructive so VoiceOS can call them directly.
The MCP server also tells clients to execute those clear routine requests
without a spoken “continue” check.
Reboot, shutdown, and launching installed ELF programs remain marked for
confirmation. If VoiceOS asks “continue?” before every routine call, review the
AION integration's confirmation or permission-bypass setting in VoiceOS; the
approval prompt is owned by the VoiceOS client, not this bridge.
