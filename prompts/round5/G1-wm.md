# Round 5: G1 (id g1-core). Desktop and window manager: the critical path

You build the desktop everything else lives in. **Ship a minimal working desktop to main within 40 minutes** (windows you
can open, move and close, plus a start menu listing the placeholder apps), then iterate. The other five agents build apps
against `MockHost` meanwhile; your WM is what makes them visible.

## Context (read before coding)

AION is our AI-first x86-64 OS in Rust (repo `/home/itsskiweee/Projects/AION`, GitHub `itsskiwee/AION`). It boots in
QEMU+OVMF (the owner runs it on Windows with WHPX). The base program is done and validated: kernel (heap, PCI, HAL,
services loop, IRQs, SIMD), HDA audio, the COM2 MCP link to VoiceOS, and a text-mode UI. **Round 5 builds a real desktop**:
overlapping movable windows, a taskbar and start menu, and apps: Command Prompt, Calculator, a Browser written from scratch
in Rust, Files, Text Editor, Settings, Task Manager and Clock. Function first, classic 1990s look; no polish work.

Read these first:
* `docs/desktop-spec.md`: the layout, look, architecture and owners.
* `crates/aion-gui/src/lib.rs`: **the contract** (`App`, `AppEvent`, `Host`, `Painter`, `Surface`, `AppInfo`, `MockHost`,
  `png::encode`, `widgets`). Don't change `App`/`AppEvent`/existing `Host` signatures; adding `Host` methods **with
  default bodies** is fine (tell everyone in your status file).
* `crates/kernel/src/desktop/mod.rs`: the kernel's `Host` implementation, one file per owner (`fs.rs` G2, `net.rs` G3,
  `tools.rs` G5, `mod.rs` G1).

Facts:
* Library crates are `#![cfg_attr(not(test), no_std)]` + `alloc` and **host-tested**: `cargo test -p <crate>`. Write PNG
  snapshots in tests: `std::fs::create_dir_all("../../build/ui-snapshots").ok();
  std::fs::write("../../build/ui-snapshots/<name>.png", aion_gui::png::encode(&surface))`.
* The kernel target is soft-float (`x86_64-unknown-none`): f64 math works (software float) but is slow in hot loops; fine
  for a calculator, avoid it in per-pixel loops.
* Build/boot: `cargo build --release -p aion-kernel --target x86_64-unknown-none`; `cargo xtask run` (GUI) or
  `cargo xtask test` (headless boot assertions); `cargo xtask check` before merging (fmt + clippy + tests + builds).
* Serial log lines are `AION: <SUBSYS>_<EVENT> key=value`.

## Rules (all six agents)

1. Work **only** in your worktree `/home/itsskiweee/Projects/AION/.worktrees/<id>` (create or refresh it:
   `git -C /home/itsskiweee/Projects/AION worktree add .worktrees/<id> -b agent/<id> main` if missing; otherwise
   `git rebase main`). **Never edit files in `/home/itsskiweee/Projects/AION` itself.**
2. Edit only the files you own (table in `docs/desktop-spec.md`). Need something elsewhere? Write the exact request under
   "Needs" in `status/<id>.md` and keep going with `MockHost`.
3. Merge small and often, never red: rebase on main, `cargo xtask check`, then
   `git -C /home/itsskiweee/Projects/AION merge --ff-only agent/<id>` (rebase and retry if it fails). The owner pushes.
4. Update `status/<id>.md` after every merge: done, doing, next, needs, and snapshot file names.
5. Don't end your turn after a summary; keep going to the next step until the whole prompt is done. If blocked, record it
   and take the next step.
6. No panics on bad input (malformed HTML, huge files, odd keys); `unsafe` only in kernel glue, each with a `// SAFETY:` comment.

## Your job, in order

1. **`aion-wm` core (host-tested):** `Desktop::new(w, h, apps: Vec<AppInfo>)`; `Window { id, app: Box<dyn App>, rect, surface,
   z, minimized, maximized, restore_rect, dirty }`; `open(app_id)` (cascade new windows at +24,+24; focus an existing
   singleton for settings/taskmgr/about), `close(id)`, focus/raise, and `handle_input(...)` for mouse (absolute x,y + buttons)
   and keys. Hit-test title bar, buttons and resize corner; drag to move or resize (send `AppEvent::Resize`, resize the
   surface). Route mouse events inside a client area to the app with **client-relative** coordinates. Keys go to the focused
   app, except Alt+Tab, Alt+F4 and Ctrl+Esc. Track Shift/Ctrl/Alt from scan codes (0x2A/0x36, 0x1D, 0x38; releases have
   `pressed=false`). Send `Tick{now}` every 100 ms.
2. **Compositor:** `render(&mut self, screen: &mut Surface) -> Vec<Rect>` returns damaged rects. Draw the desktop background
   (`Host::setting("desktop.color")` hex, else `color::DESKTOP`), desktop icons, windows back to front (frame, title,
   buttons, then blit the client surface; repaint the client only when dirty), the taskbar, the start menu if open, and the
   cursor last. Only redraw damaged areas: moving a window damages its old and new rects plus the cursor. Snapshot test
   `build/ui-snapshots/desktop.png` with 3 placeholder windows open.
3. **Kernel glue `crates/kernel/src/svc/desktop.rs`:** create the `Desktop` with
   `aion_apps_tools::apps()`, `aion_browser::apps()`, `aion_apps_files::apps()` and `aion_apps_system::apps()`. Each
   frame, build a `desktop::KernelHost` (fill `windows`), pass it to app calls, then apply `open_requests`/`close_self`/
   `close_windows`. Render into `graphics::back_buffer()` (wrap it as a `Surface` view or copy the damaged rects) and
   `graphics::flush` the damage. **Replace `ui::create` with `desktop::create` in `svc/mod.rs`** (the text-cell UI stays in
   the tree, unused). Keep F12 → developer console. Log `AION: DESKTOP_READY 1920x1080 apps=N`.
4. **Absolute mouse (essential on Windows):** QEMU's PS/2 mouse needs click-to-grab and is relative. Add a **virtio-input
   tablet driver** (PCI 1af4:1052, modern virtio; one event virtqueue of 8-byte `{u16 type, u16 code, u32 value}`: EV_ABS
   ABS_X=0/ABS_Y=1 in 0..=32767 scaled to the screen, EV_KEY BTN_LEFT=0x110/BTN_RIGHT=0x111, EV_SYN=0 commits) in
   `crates/kernel/src/virtio_input.rs`. Publish `Event::PointerAbs{x,y,buttons}`. Ask G2 (status "Needs") to add
   `-device virtio-tablet-pci` to `cargo xtask run`, and add it to `tools/run.sh` yourself. Keep PS/2 relative motion
   working as a fallback (accumulate onto the absolute position).
5. **Host core in `desktop/mod.rs`:** `system_info` (already started), `windows`/`close_window`, clipboard,
   settings, `power` (confirm dialogs are the apps' job).
6. Then polish the behaviour: maximize/restore, minimize to the taskbar, double-click title, Alt+Tab order, keep windows on
   screen, the start-menu Shut down/Restart (call `Host::power`), and a desktop right-click menu ("Settings", "About").
   Performance: dragging a window at 1080p should stay above 30 fps on WHPX (copy only damaged rects).

Status: `status/g1-core.md`.
