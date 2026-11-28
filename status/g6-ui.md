# G6 UI status — Round 4

Rebased `agent/g6-ui` onto `main` (`b8c77cb`) before implementation.

1. **Cell grid core — complete.** Added CP437 `Cell`/`Grid`, VGA palette, font embedding, clipped writes, box frames and fractional meters. Host tests cover frame corners/title, meter rounding and edge clipping.
2. **Renderer — complete.** Added changed-cell renderer with 1×/2× integer scaling and per-row dirty spans. Snapshot PNGs: `build/ui-snapshots/g6-1024x768.png` and `build/ui-snapshots/g6-1920x1080.png`.
3. **Old look removal — complete.** Removed the pixel canvas, `fontdue` build step, atlas builder, IBM Plex assets and dependency. `cargo tree -p aion-ui` contains only local `aion-abi`.
4. **Spec layout and interactions — complete.** Status bar, app/activity panes, command row, mouse inversion, confirm answers, 5-second toast and HELP app links are rendered from the grid.
5. **Apps and commands — complete.** HOME, NOTES, FILES, MONITOR, SETTINGS and HELP are present. F2 cycles; Esc returns HOME; `UiCommand::OpenApp` supports all requested names (`clock` opens MONITOR).
6. **Kernel service — complete.** Draws into the graphics back buffer and flushes dirty row spans. Console hides on startup; F12 toggles it and forces redraw after hiding. Rendering is event-driven plus one clock update per second. Startup logs columns, rows and scale.
7. **Performance/runtime — complete.** KVM boot reached `UI_READY cols=120 rows=33 scale=2`. Optimized full redraw at 1920×1080 measured 5.29 ms (33 dirty spans), below the 30 ms target. Key events set the UI dirty and are rendered in the next service poll; idle polling draws only when the one-second clock deadline arrives.

Validation so far: `cargo test -p aion-ui` (5 passed), `cargo tree -p aion-ui`, `cargo check -p aion-kernel` (pass); `cargo xtask run --accel kvm --headless --timeout 12 --no-audio --nic none` (booted and ran through timeout); optimized 1920×1080 redraw benchmark (5.29 ms). Snapshot files are valid RGB PNGs at the requested resolutions.
