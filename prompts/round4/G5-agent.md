# Round 4: G5 AGENT (id g5-agent). Feed the first UI and make its actions real

Spec: `docs/ui-spec.md`. G6 is rebuilding the UI as a text-cell screen with a status bar, app window, **activity log**,
command line and confirm dialog. Your job: everything the screen shows about agent/MCP activity is true and arrives as
events, and every on-screen action actually does something.

Work only in `.worktrees/g5-agent`. Note: the `baseline` branch (commit `4160b3b`, made by the main agent) has an equivalent
COM2 MCP service plus a bridge with `--serial`, **`--check`** (a one-shot link test that prints OK lines) and `--mock`. Main
has your version. **Port `--check` from `baseline` into your bridge** (`git show 4160b3b:host/aion-voiceos-bridge/src/main.rs`),
keep your kernel service, and make sure `host/Cargo.toml` lists both `xtask` and `aion-voiceos-bridge` and `host/target` is
not tracked.

Steps, in order. Merge each one as soon as it's green:

1. **Status events:** add `Event::Status { key: &'static str, value: String }` to `aion-abi` (additive; announce it to G6). Publish
   `("voiceos", "COM2 OK" | "NO LINK")` (link is "OK" once a valid JSON-RPC request has arrived in the last 60 s), `("mode",
   "Offline" | "Online")`, and `("agent", "<last intent or tool>")`. G6 shows them in the status bar and MONITOR.
2. **Activity log feed:** every MCP call, palette command and final transcript produces `ToolStarted` then `ToolFinished` with
   `call.source` set correctly (VoiceOs / Palette / NativeVoice) and a short one-line `result.text` (≤ 60 chars on the first line;
   the detail can follow on later lines). Check this against G6's log rendering.
3. **Confirm dialog execution:** `confirm: true` tools (`power`, `run_program`) publish `Card::Confirm{call_id}`, wait for
   `Event::ConfirmAnswer{call_id, yes}` (from the Y/N keys, a click, or a voice "yes"/"no" transcript), then actually execute
   (reboot via G1's `platform` reset, shutdown via ACPI `\_S5`) or cancel. Over MCP, VoiceOS already confirmed, so execute directly but
   still log it.
4. **App and UI tools for real:** `open_app`/`close_app` → `UiCommand`; `ui_scroll` → `UiCommand::Scroll`; `show_message` →
   `UiCommand::ShowMessage`; `type_text` → feeds text into the palette (`Event::PaletteText` or a new `UiCommand::Type(String)`,
   agreed with G6); `get_screen` → returns G6's `screen_description()` text (expose it via a small shared state or a `UiCommand`
   round trip; agree with G6). `speak` → shows the text in the activity log and plays an earcon via G4's
   `svc::audio::play_earcon`.
5. **Palette commands without the LLM:** typed `help`, `status`, `notes`, `open <app>`, `note <text>`, `volume <0-100>`,
   `mute`, `reboot` → intent engine → tools, with the result in the activity log. Unknown input gives "I didn't understand.
   Type help."
6. **Files:** `list_files`/`read_file` use G1's/your boot-volume reader; FILES app content (`Vec<(name, size)>`) delivered to G6
   (via `UiCommand::ShowFiles(..)` or shared state; agree with G6).
7. After that: HTTP MCP on :7777 when G3's TCP lands (Round 3 step 5), then online LLM.

Status: `status/g5-agent.md` with step numbers after every merge.
