# Round 5: G4 (id g4-voice → now the browser). Browser written from scratch in Rust

Voice is paused. You build **AION Browser** (app id `browser`, crate `crates/aion-browser`): our own HTML parser,
a small CSS subset, layout and painting, as efficient as possible (no external crates). Networking comes through
`Host::http_request`/`http_poll` (G3 is building it; until then use `MockHost.http` and built-in pages). Target:
real simple sites render readably (`http://example.com`, `http://info.cern.ch`, `http://neverssl.com`, Wikipedia-style
article text once HTTPS works).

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

1. **Browser chrome:** a toolbar with Back, Forward, Reload and Home buttons, an address `TextField` (Enter navigates; plain words
   become `about:search?q=` with a message that search needs HTTPS for now), a status line ("Loading…", "Done", errors), and the
   page title as the window title. History stack. `about:home` start page (AION logo text, links to the test sites and
   `about:help`). `file:///path` via `Host::read_file`.
2. **HTML tokenizer + tree builder** (lenient; never panics on bad HTML): start/end/self-closing tags, attributes (quoted
   and unquoted), text, comments, doctype, `<script>`/`<style>` raw text (scripts ignored, style kept for CSS), and the
   entities `&amp; &lt; &gt; &quot; &#39; &nbsp; &#NNN; &#xHH;` plus common named ones. Implicit closes for `p`, `li`, `td`,
   `tr`, `option`. A DOM arena (`Vec<Node>` with indices). Host tests with tricky HTML.
3. **Styles:** a default UA stylesheet (block elements, h1–h6, p margins, lists with bullets and numbers, `a` blue and
   underlined, `b/strong` bold via double-drawn glyphs, `i/em` drawn normally (bitmap font), `pre/code` no wrap, `hr`,
   `blockquote` indent, `center`). A minimal CSS parser for `<style>` and `style=`: `display` (block, inline, none), `color`,
   `background-color`, `text-align` (left/center), `margin`/`padding` (px), `font-weight`, `text-decoration`. Tag, class,
   id and descendant selectors; ignore everything else safely.
4. **Layout:** block flow + inline line breaking with word wrap at the window width (8 px per char; headings drawn at 2×
   glyph scale for h1/h2), lists, `<br>`, `<pre>`, and simple tables (equal-width columns is fine). Images: show a
   `[image: alt]` box (decoding later). Forms: render inputs/buttons as boxes (non-functional is OK). Relayout only on resize
   or new content; cache the display list.
5. **Paint + interaction:** paint the display list with vertical scrolling (wheel, arrows, PgUp/PgDn, Space, Home/End, and a
   scroll bar); a link hover underline and status-bar URL; click a link to navigate (resolve relative URLs against the base
   URL); Ctrl+L focuses the address bar; F5 reloads.
6. **Performance:** a 200 KB page parses and lays out in well under 100 ms on the host (test it); painting only the visible
   lines.
7. Stretch: text/plain pages, `<title>`, `<meta charset>` (UTF-8 → ASCII fallback mapping for common characters), PNG
   decoding (inflate) if time allows.

Snapshots: `browser-home.png`, `browser-example.png` (example.com HTML embedded as a test fixture), `browser-wiki.png`
(a saved article-like page). Status: `status/g4-voice.md`.
