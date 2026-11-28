# Round 5: G6 (id g6-ui). Widget toolkit and system apps

You own `aion_gui::widgets` (shared by every app; others will use what you add, so ship early and keep the APIs simple)
and `crates/aion-apps-system`: **Settings**, **Task Manager**, **Clock** and **About**.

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

## Your job, in order (merge after each, with snapshot tests)

1. **Widgets** in `crates/aion-gui/src/widgets.rs` (there's already a `Button` and a `TextField`; keep their APIs): `Label`,
   `Checkbox`, `RadioGroup`, `Slider` (horizontal, 0..=100, drag + arrow keys), `ListView` (rows of columns, selection,
   wheel/keyboard scrolling, double-click callback via return value), `ScrollBar` (vertical, with arrows + thumb drag),
   `TabBar`, `GroupBox` (etched frame with title), `MenuBar` + dropdown menu, and `MessageBox` (modal-looking panel
   inside a window: text plus OK/Cancel or Yes/No). Each widget: `paint(&self, &mut Painter)` and an input method returning
   what happened (an enum). Classic look per `docs/desktop-spec.md`. Snapshot `widgets.png` showing every widget. **Merge
   this first, within 40 minutes**: G2, G4 and G5 will use it.
2. **Settings (`settings`):** tabs **Display** (desktop colour: 8 preset swatches → `Host::set_setting("desktop.color",
   "008080")`), **Sound** (volume slider → `Host::set_volume`, plus a test-chime button via `call_tool("speak")` or similar),
   **Network** (status from `system_info().network`), **Date & Time** (shows the clock, read-only), **VoiceOS** (bridge command and
   COM2 status), **System** (CPU, memory, screen, PCI devices, uptime) and **Power** (Restart / Shut down with a MessageBox
   confirm → `Host::power`). Snapshot `settings.png`.
3. **Task Manager (`taskmgr`):** an Applications tab (ListView of `Host::windows()`: title, id; **End Task** → `close_window`,
   Switch To → `open_app`) and a Performance tab (memory used/free bars, heap, uptime, and a 60-sample history graph of memory use
   drawn with `Painter::line`, updated on Tick). Snapshot `taskmgr.png`.
4. **Clock (`clock`):** an analog clock (circle and hands with `Painter::line`, using integer trig tables; no per-pixel float)
   plus a digital time and date line. Redraw once per second on Tick. **About (`about`):** AION name and version, the tagline,
   system summary, credits.
5. Stretch: an "Activity" app (`activity`) that ports your round-4 text UI's activity log (VoiceOS calls, transcripts) into a
   window, so the VoiceOS demo still shows what's happening.

Status: `status/g6-ui.md`.
