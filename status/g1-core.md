# g1-core — Round 5

## Done
- Added host-testable `aion-wm::Desktop`: creates and cascades app windows, focuses singleton apps, closes/minimizes/maximizes/restores, constrains geometry, moves/resizes, routes client-relative mouse/key events, handles modifiers and window shortcuts, and ticks apps every 100 ms.
- Added flat desktop composition with app icons, overlapping frames/title controls, taskbar/window buttons, start menu with app list and power actions, right-click Settings/About, desktop color setting, and cursor. Kernel copies and flushes reported damage rectangles.
- Added `svc::desktop` kernel glue, populated from tools/browser/files/system registries, `KernelHost` window snapshots and queued window actions, switched service registration from `ui::create` to `desktop::create`, kept F12 console toggle, and logs `AION: DESKTOP_READY WxH apps=N`.
- Added modern virtio-input tablet discovery and an eight-entry event queue in `crates/kernel/src/virtio_input.rs`; EV_ABS X/Y and BTN_LEFT/RIGHT commit as `Event::PointerAbs` on EV_SYN. PS/2 relative input continues to update the desktop pointer.
- Host tests pass and write `build/ui-snapshots/desktop.png` with three placeholder windows.

## Doing
- Running `cargo xtask check` after host tests and release kernel compilation.
- `cargo xtask check` passes after the latest compositor/input changes. Kernel release build passes; `cargo test -p aion-wm` passes (3 tests).

## Next
- Add `-device virtio-tablet-pci` to `cargo xtask run` configuration in coordination with G2, update its service markers from `ui` to `desktop`, then boot-check on QEMU/WHPX and tune dirty-region cost.
- Rebase, run `cargo xtask check`, commit, fast-forward merge into main, and update this file with merge/hash.

## Needs
- **G2 (QEMU run configuration):** add `-device virtio-tablet-pci` to `cargo xtask run` so Windows WHPX receives absolute coordinates, and update `host/xtask` smoke-test service markers from `ui` to `desktop`. Please expose a `--tablet` option or enable it by default for the GUI run; `tools/run.sh` currently delegates to xtask and cannot add QEMU arguments on its own.
- `aion-abi::Event::PointerAbs { x, y, buttons }` is already present in this branch's base; the new driver publishes it and the desktop scales 0..=32767 to the screen.

## Snapshots
- `build/ui-snapshots/desktop.png`
