# Round 3: G6 UI (id g6-ui)

Goal: by 14:00, AION boots straight into your orb UI on the owner's Windows PC, and the screen **shows the health of the network,
audio and VoiceOS paths live**, because that is what the team is debugging this afternoon.

Hooks from the main agent (landing now; rebase often): the `svc/ui.rs` stub, heap, the event loop delivering `Event::Key/Pointer`,
`graphics::back_buffer() -> BackBuffer { pixels: &mut [u32], width, height, stride }` + `graphics::flush(x, y, w, h)` +
`graphics::set_console_visible(bool)`, and `Event::UiCommand(UiCommand)` in `aion-abi` (`OpenApp(String)`, `CloseApp`,
`ShowMessage{title, body}`, `Scroll(i32)`). Until they land, keep going in `aion-ui` with host snapshots.

Do these in order. Merge each one as soon as it's green:

1. **`svc/ui.rs`** (UI-05): render the `aion-ui` scene into the back buffer at its real size, flush only dirty rects, animate at
   ≤60 fps when something moves, and stop redrawing when idle. Make it the default screen; **F12** toggles the old text console
   (`graphics::set_console_visible`). Log `AION: UI_READY 1024x768` (or 1920x1080 once G2 lands 1080p).
2. **Live system panel** on the idle screen (new): NIC kind + MAC + IP/Offline (from `Event::Net`, plus logs G3 publishes as
   `Event::Notify` if needed), a mic meter from `Event::MicLevel`, audio device state, the VoiceOS channel (COM2 connected / HTTP
   :7777 + token from G5's `MCP_READY`), and the last tool call. Big, clean, readable from across a room.
3. **Input** (UI-06): a pointer cursor, click hit-testing, Confirm cards → `Event::ConfirmAnswer`; any printable key opens the
   **command palette** (suggestions from `aion_abi` tool names); Enter → `Event::PaletteText`.
4. **UI-07**: handle `Event::UiCommand` + `ToolStarted/ToolFinished` cards so VoiceOS calls visibly animate on screen
   (a card slides in within 100 ms).
5. **UI-08 apps**: Notes, Monitor (net counters, mic level, STT engine and latency, memory), Settings (volume slider → G5's
   `set_volume` tool via `PaletteText` or a direct tool call), Clock.
6. Performance on WHPX: 1080p full redraw should not happen per frame. Cache static layers and redraw only the orb's bounding box.

Status: `status/g6-ui.md` with task IDs after every merge.
