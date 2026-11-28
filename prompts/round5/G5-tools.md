# Round 5: G5 (id g5-agent). Command Prompt and Calculator

You own `crates/aion-apps-tools`: **Command Prompt** (`terminal`) and **Calculator** (`calculator`), plus the kernel bridge
`crates/kernel/src/desktop/tools.rs` (so the terminal can run the same AION tools VoiceOS uses).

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

1. **Expression engine** (`aion_apps_tools::expr`, host-tested): + - * / % ^, parentheses, unary minus, decimals, and
   `sqrt sin cos tan ln log abs round floor ceil pi e` (use `libm`), returning clear errors (divide by zero, syntax).
   Format results like a calculator (trim trailing zeros, scientific notation for huge or tiny numbers).
2. **Calculator app:** a classic standard calculator layout: display (right-aligned, with memory indicator), buttons
   `MC MR M+ M- / 7 8 9 * / 4 5 6 - / 1 2 3 + / +/- 0 . =` plus `C CE ← % √ 1/x`, using `aion_gui::widgets::Button`. Mouse and
   keyboard (digits, operators, Enter =, Esc C, Backspace ←). Chained operations behave like a normal calculator. Snapshot
   `calculator.png`.
3. **Command Prompt app:** a black window with light-grey 8x16 text and a `AION:/> ` prompt; scrollback (1000 lines, wheel/PgUp),
   line editing (left/right, Home/End, Backspace/Delete), history (up/down), Ctrl+C cancels the line, Ctrl+L clears. Commands:
   `help`, `clear`/`cls`, `echo`, `ver`, `date`/`time` (`Host::system_info().clock`), `uptime`, `mem`, `sysinfo`, `ls`/`dir`,
   `cd`, `pwd`, `cat`/`type`, `write <file> <text>` (via `Host::write_file`, under /DATA once G2 lands storage), `apps`,
   `open <app>`, `ps` (Host::windows), `kill <id>`, `calc <expr>` (your engine), `curl <url>` (Host::http_request + poll on Tick,
   print status and the first 2 KB of text), `volume <0-100>`, `tools` (list registry tools), `tool <name> [json]`,
   `reboot`/`shutdown` (ask `y/n` first), `exit` (close the window). Unknown command → `'x' is not recognized. Type help.`
   Snapshot `terminal.png`.
4. **`desktop/tools.rs`:** route `call_tool` into the same tool handlers your agent/MCP service uses (factor a shared
   function if needed, in files you own: `svc/agent.rs`, `svc/mcp.rs`). Make VoiceOS's `open_app` open desktop windows: add a
   desktop-visible path (e.g. publish `Event::UiCommand(OpenApp)` and ask G1 in status to have `svc/desktop.rs` open the
   matching app id), so voice commands still drive the new desktop.
5. Stretch: tab completion for commands, file names and app ids; a `calc` history pane in the calculator.

Status: `status/g5-agent.md`.
