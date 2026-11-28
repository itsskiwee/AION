# Round 4: G6 UI (id g6-ui). Rebuild the interface as the hand-built text-cell UI

Read `docs/ui-spec.md` first; it is the whole design. The owner explicitly does **not** want a polished or "vibe-coded"
look: it should look like an early OS programmed by hand. Bare minimum that runs reliably comes first.

Work only in `.worktrees/g6-ui`. Rebase on main first (your Round 3 UI is merged there).

Steps, in order. Merge each one as soon as it's green:

1. **Cell grid core** in `crates/aion-ui`: `Cell { ch: u8 /* CP437 */, fg: u8, bg: u8 }`, `Grid { cols, rows, cells }`,
   `put_str(x, y, &str, fg, bg)` (map ASCII directly; non-ASCII → `?`), `put_cp437(x, y, u8, fg, bg)`, `fill`, `hline`/`vline`,
   `frame(rect, double: bool, title: &str)`, `meter(x, y, width, 0..=100)`. The 16-colour VGA palette as `const PALETTE: [u32; 16]`
   (0x00RRGGBB). Embed the kernel's font with `include_bytes!("../../kernel/src/font8x16.bin")`. Host tests: frame
   corners and title, meter rounding, clipping at the grid edges.
2. **Renderer:** `fn render(grid: &Grid, prev: &mut Grid, scale: usize, out: &mut [u32], stride: usize, origin: (usize, usize))
   -> Vec<RowSpan>` draws **only changed cells** (integer scaling 1× or 2×) and returns the dirty spans. PNG snapshot test of a
   full screen at 1024×768 and 1920×1080 into `build/ui-snapshots/` (keep your tiny PNG writer).
3. **Delete the old look:** remove the orb, glow, gradients, rounded rects, the `fontdue` build step, `build.rs` font atlas
   and `assets/IBMPlexSans.ttf`/`OFL.txt` (and the build-dependency). Keep your state machine (apps, notes, palette, confirm
   hit-testing, `screen_description`) and port it onto the grid. `cargo tree -p aion-ui` should show no external crates.
4. **Layout exactly as the spec:** status bar (row 0), app window (double frame, left 2/3), activity log (single frame,
   right 1/3, newest first, 2 lines per entry, max 50 kept), command line (last row) with `[ IDLE ]`/`[ LISTENING ]`/
   `[ THINKING ]` + `> ` palette input + block cursor + function-key hints, confirm dialog (centred, white on red,
   `[Y] Yes   [N] No`), toast (status bar, 5 s). Mouse: an inverted cell; click `[Y]`/`[N]`; click an app name in HELP to open it.
5. **Apps:** HOME (block-letter "AION" from `█`, three hint lines, the VoiceOS pairing line), NOTES, FILES, MONITOR, SETTINGS, HELP
   per the spec. `F2` cycles apps, `Esc` → HOME. `UiCommand::OpenApp(name)` accepts `notes|files|clock|monitor|settings|help|home`
   (`clock` → MONITOR is fine).
6. **`svc/ui.rs`:** draw into `graphics::back_buffer()`, flush only dirty spans, hide the console at start
   (`graphics::set_console_visible(false)`, F12 toggles it, and on toggle back force a full redraw), redraw on events plus once per
   second for the clock (`crate::platform` wall clock from G1 if present, else uptime). Zero redraw work when idle. Log
   `AION: UI_READY cols=128 rows=48 scale=1`.
7. Performance check on WHPX/KVM: a keypress in the palette must update the screen within one frame; a full redraw at
   1920×1080 must stay under 30 ms.

Data you consume (all already on the bus): `Event::{Key, Pointer, Net, MicLevel, Listening, Transcript, PaletteText,
ToolStarted, ToolFinished, ConfirmAnswer, Notify, UiCommand}`. G5 is adding a few status `Notify` conventions and an
`Event::Status` (check `aion-abi` after rebasing), and G4 adds training prompts. Render whatever arrives; don't wait for them.

Status: `status/g6-ui.md` with step numbers after every merge, plus the snapshot file names so the owner can look.
