# AION desktop spec (round 5)

Step two: from one full-screen text UI to a **desktop with overlapping windows** and real apps. Function over looks.
The style is the classic 1990s desktop (Windows 95 / Mac System 7 era): flat grey, navy title bars, 1-pixel bevels and
the 8×16 bitmap font. **No gradients, transparency, rounded corners, shadows, animation or custom fonts.** "An average
program" is the bar; it must work.

## Screen (1920×1080; everything scales by layout, not by pixel doubling)

```
┌──────────────────────────────────────────────────────────────────────────────────────────────┐
│ [▣] Files            ┌─ Calculator ─────────[_][□][X]┐                                        │ teal desktop
│ [▣] Text Editor      │ ┌──────────────────────── 42 ┐│      ┌─ Browser ────────────────[_][□][X]┐
│ [▣] Browser          │ │ 7 │ 8 │ 9 │ / │  C          ││      │ [<][>][R] http://example.com/  [Go]│
│ [▣] Command Prompt   │ │ 4 │ 5 │ 6 │ * │  CE         ││      │                                    │
│ [▣] Calculator       │ │ 1 │ 2 │ 3 │ - │  %          ││      │ Example Domain                      │
│ [▣] Settings         │ │ 0 │ . │ = │ + │  +/-        ││      │ This domain is for use in ...       │
│ [▣] Task Manager     │ └─────────────────────────────┘│      │ More information...                 │
│                      └───────────────────────────────┘      └────────────────────────────────────┘
├──────────────────────────────────────────────────────────────────────────────────────────────┤
│ [AION] │ [Calculator] [Browser]                                          │ NET 10.0.2.15 │ 14:05 │ taskbar, 28 px
└──────────────────────────────────────────────────────────────────────────────────────────────┘
```

* **Desktop:** a dark blue, deliberately pixelated light-beam wallpaper inspired by Windows 10, drawn from coarse
  square colour blocks with a four-pane mark. App icons are crisp pixel art in a left column with labels underneath.
  Double-click opens the app.
* **Taskbar** (bottom, 28 px, `FACE`, raised bevel): an `[AION]` start button that opens the **start menu**, a list of
  every `AppInfo.name` from all app crates plus "Shut down…" and "Restart…". Then one button per open window (pressed =
  focused; click = focus or restore). At the right: network status, VoiceOS COM2 link state, and the clock.
* **Windows:** a 2 px raised frame, a 20 px title bar (`TITLE` when focused, `TITLE_INACTIVE` otherwise) with white title
  text, and `[_]` minimize, `[□]` maximize/restore and `[X]` close buttons. The client area is below the title. Drag the title
  to move; drag the bottom-right 12×12 corner to resize (min 160×100). Click anywhere to focus and raise. Double-click the
  title to maximize. **Alt+Tab** cycles windows, **Alt+F4** closes, and **Win/Ctrl+Esc** opens the start menu.
* **Cursor:** a 1-bit arrow sprite (12×19, black outline, white fill) drawn by the WM last.
* **Keyboard focus:** keys go to the focused window's app as `AppEvent::Key`. The WM keeps only Alt+Tab, Alt+F4 and
  Ctrl+Esc. F12 still toggles the developer console.

## How it fits together

```
 kernel svc/desktop.rs (G1) ── owns ──▶ aion_wm::Desktop (G1)
        │  Event::Key / Pointer / PointerAbs            │ windows: Vec<Window { app: Box<dyn App>, rect, surface, z }>
        │  graphics::back_buffer() + flush()            │ composes desktop + windows + taskbar + cursor
        ▼                                                ▼
 desktop::KernelHost (Host impl; one file per owner)    apps: aion-apps-tools (G5), aion-browser (G4),
   mod.rs G1 · fs.rs G2 · net.rs G3 · tools.rs G5        aion-apps-files (G2), aion-apps-system (G6)
```

* The contract is **`crates/aion-gui`**: `App`, `AppEvent`, `Host`, `Painter`, `Surface`, `AppInfo`, `MockHost`,
  `png::encode` and `widgets`. Read it first.
* Every app crate exports `pub fn apps() -> Vec<AppInfo>`. The WM concatenates them for the start menu and desktop icons.
* Apps draw **only** into their own client surface via `Painter` (origin 0,0). The WM blits client surfaces into
  the frame and repaints an app only when its `event` returned true (or after a resize).
* Apps must never block. The network and other slow work go through `Host` and are polled on `AppEvent::Tick` (sent
  about every 100 ms).
* Every app has **host tests with PNG snapshots** written to `build/ui-snapshots/<app>.png`, so the owner and the main agent
  can see apps without booting.

## Apps and owners

| App (id) | Crate | Owner |
|---|---|---|
| Desktop, window manager, taskbar, start menu, absolute mouse | `aion-wm`, kernel `svc/desktop.rs`, `desktop/mod.rs` | G1 |
| Files (`files`), Text Editor (`editor`), writable disk | `aion-apps-files`, kernel `desktop/fs.rs` + block driver | G2 |
| Networking for apps (TCP, DNS, HTTP, HTTPS) | `aion-net`, `aion-nic`, kernel `svc/net.rs`, `desktop/net.rs` | G3 |
| Browser (`browser`), our own HTML/CSS engine | `aion-browser` | G4 |
| Command Prompt (`terminal`), Calculator (`calculator`) | `aion-apps-tools`, kernel `desktop/tools.rs` | G5 |
| Widget toolkit, Settings (`settings`), Task Manager (`taskmgr`), Clock (`clock`), About (`about`) | `aion-gui::widgets`, `aion-apps-system` | G6 |
