# Round 5: G2 (id g2-boot). Files, Text Editor, and a writable disk

You own the file side of the desktop: the **Files** app, the **Text Editor** app, and real storage so files can be saved.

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

1. **`desktop/fs.rs` read-only (quick win):** `list_dir`/`read_file` over the boot volume (the kernel's FAT reader in
   `crate::boot_files`; UEFI stages files, and G5's `list_files` tool already reads the boot volume, so reuse its code
   path). `/` lists the boot volume root. Merge early so G4 (browser `file://`) and G5 (terminal `ls`/`cat`) can use it.
2. **Files app (`files`, `crates/aion-apps-files`):** a toolbar (Up, Refresh, New Folder later), a path field, and a list
   view (name, size, type; directories first; click to select, double-click opens a directory or opens the file in
   the Text Editor via `Host::open_app("editor")`. Use a shared open-path convention: `Host::set_setting("editor.open",
   path)` before `open_app`, which the editor reads on start). Scroll with the wheel and arrow keys. Error text inside the
   window, never a panic. Snapshot `files.png` against `MockHost` files.
3. **Text Editor app (`editor`):** a multi-line buffer, cursor movement (arrows, Home/End, PgUp/PgDn), typing, Backspace/
   Delete, Enter, Tab, mouse click to place the cursor, vertical scrolling with a line-number gutter, a status line
   (`Ln 3, Col 12`, modified flag), Ctrl+S save (Save As prompt in a `TextField` if there's no path), Ctrl+O open (path prompt),
   Ctrl+N new, and Ctrl+C/Ctrl+V via `Host::clipboard` (whole line if there's no selection is fine). Shift+arrows selection is a
   stretch. Files up to 1 MiB. Snapshot `editor.png`.
4. **Writable storage:** `cargo xtask run/test` creates `build/data.img` (64 MiB, FAT32 formatted by your own Rust
   writer) and attaches it as `-drive file=build/data.img,if=none,id=data,format=raw -device virtio-blk-pci,drive=data`
   (and in `tools/run-windows.ps1` via xtask). Kernel: a **virtio-blk driver** (PCI 1af4:1001/1042, modern virtio, one
   request queue, 512-byte sectors, polled completion; use `crate::hal::get()`/`crate::pci::get()`) in
   `crates/kernel/src/virtio_blk.rs`, plus **FAT32 read/write** (read directory, read file, create/overwrite file, mkdir;
   update the FAT and directory entries; 8.3 names upper-cased, long names optional) in `crates/kernel/src/fat32.rs`. Mount
   it at `/DATA`; `write_file` works under `/DATA`, and the rest stays read-only. Log `AION: DISK_READY sectors=..`.
   Test FAT32 against an in-memory image in host tests (put the pure FAT logic in a testable module or crate).
5. Also asked of you by G1: add `-device virtio-tablet-pci` to `cargo xtask run`. Keep `docs/run-on-windows.md` current
   (data disk, new checklist items: open Files, edit and save a file under `/DATA`, reboot, file still there).

Status: `status/g2-boot.md`.
