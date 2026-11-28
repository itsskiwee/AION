# AION UI spec: the hand-built text-cell interface

**Goal:** the bare minimum graphical interface that runs, looks like an early OS someone programmed by hand, and
shows what AION is doing when you talk to it. **Not** a modern "pretty" UI: no gradients, glows, blur, rounded
corners, anti-aliased TrueType fonts, animations or emoji. If it looks like a 1988 DOS shell or a Xerox/Oberon
tool screen, that's right.

## The model: a grid of character cells

* The screen is a grid of **cells**. Each cell is one CP437 character (the kernel's `font8x16.bin`, 8×16 px) with a
  foreground and background colour index.
* **Palette:** the 16 standard VGA colours only (0 black, 1 blue, 2 green, 3 cyan, 4 red, 5 magenta, 6 brown, 7 light
  grey, 8 dark grey, 9 light blue, 10 light green, 11 light cyan, 12 light red, 13 light magenta, 14 yellow, 15 white).
* **Scale:** an integer pixel scale, 1× below 1600 px wide and 2× at 1600 px and above. 1024×768 at 1× gives 128×48 cells;
  1920×1080 at 2× gives 120×33 cells. Centre the grid; the leftover border is black.
* **Lines and boxes** use CP437 box-drawing glyphs (`┌ ─ ┐ │ └ ┘ ├ ┤ ═ ║ ╔ ╗ ╚ ╝`, i.e. bytes 0xDA 0xC4 0xBF 0xB3 0xC0 0xD9 0xC3
  0xB4 0xCD 0xBA 0xC9 0xBB 0xC8 0xBC). Meters use `░ ▒ ▓ █` (0xB0 0xB1 0xB2 0xDB).
* **Mouse cursor:** the cell under the pointer is drawn with fg/bg swapped (classic DOS mouse). No sprite.
* **Rendering:** the UI keeps the current and the previous grid; only cells that changed are redrawn into the back buffer
  and flushed (`graphics::flush` per dirty row span). Redraw only on events or once a second for the clock. Idle means
  no drawing.

## Layout (1024×768 at 1×, 128×48 cells; other sizes stretch the middle)

```
 AION 0.1   12:47:05   NET: OFFLINE   MIC: [▓▓▓▓░░░░░░]   VOICEOS: COM2 OK   VOL: 50%          row 0, white on blue
╔═ NOTES ══════════════════════════════════════════════════════╗┌─ ACTIVITY ─────────────────────────┐
║ 1. buy milk                                                  ║│ 12:46 VoiceOS  take_note            │
║ 2. call the bank                                             ║│       Saved note #2.                │
║                                                              ║│ 12:46 VoiceOS  open_app notes       │
║                                                              ║│       Opened notes.                 │
║                                                              ║│ 12:45 Voice    "open notes"         │
║                                                              ║│ 12:45 Palette  status               │
╚══════════════════════════════════════════════════════════════╝└─────────────────────────────────────┘
 [ LISTENING ]  > open no_                                        F1 HELP   F2 APPS   F12 CONSOLE     last row, black on light grey
```

* **Row 0, the status bar** (white on blue): name and version, wall clock (G1 `platform` RTC), `NET:` (OFFLINE /
  CONNECTING / the IP), `MIC:` level meter (10 cells, from `Event::MicLevel`), `VOICEOS:` (COM2 OK / NO LINK / HTTP :7777), `VOL:`.
* **App window** (left, about 2/3 width, double-line border, title in the top border): the current app.
* **Activity log** (right, about 1/3 width, single-line border): the newest at the top, two lines per entry (source + tool/
  transcript, then the result), from `ToolStarted/ToolFinished`, `Transcript{is_final}` and `PaletteText`. This is how
  judges see VoiceOS driving AION.
* **Last row, the command line** (black on light grey): the listening state `[ IDLE ]` / `[ LISTENING ]` / `[ THINKING ]`
  (from `Event::Listening`, with LISTENING in light green and THINKING in yellow), then the palette input `> ` with a block
  cursor, and the function-key hints at the right.
* **Confirm dialog** (for `Card::Confirm`): a centred double-line box, white on red, the question text, and `[Y] Yes   [N] No`.
  Answer with Y/N, a click on `[Y]`/`[N]`, or voice yes/no → `Event::ConfirmAnswer`.
* **Toast** (`Event::Notify`): replaces the right part of the status bar for 5 seconds, black on yellow.

## Apps (each is just text in the app window)

| App | Content |
|---|---|
| HOME (default) | Big centred block letters "AION" drawn from `█` cells, then 3 lines: `Say "AION" or type a command below.`, the VoiceOS pairing line (`VoiceOS: aion-voiceos-bridge --serial 127.0.0.1:7778`), and the last transcript |
| NOTES | Numbered list from `take_note`; empty state "No notes. Say 'take a note ...'" |
| FILES | `list_dir` of the boot volume as `NAME.EXT   SIZE` columns |
| MONITOR | Fixed table: uptime, memory, heap, PCI device count, NIC + IP, RX/TX, audio device, mic level, STT engine + last latency, MCP channel |
| SETTINGS | `Volume: [▓▓▓▓▓░░░░░] 50%  (-/+)`, `Mode: Offline/Online`, `Voice templates: N recorded  (T to train)` |
| HELP | Function keys, the example voice phrases, and the list of tool names |

`F2` (or saying/typing "open <app>") cycles or opens apps; `Esc` returns HOME. Every app must also open by voice through
`UiCommand::OpenApp`.

## Non-goals for this sprint
Window dragging, overlapping windows, themes, proportional fonts, images, animation, transparency, sound visualisers.
