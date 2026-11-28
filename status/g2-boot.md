# G2 BOOT — in progress

Merged to main:
- `1f9a736` — BOOT-01..06 and BOOT-08 implementation pass.
- `8025b13` — Linux audio backend fallback selection.
- `6e33fb5` — Exposed Rust `user-elf` generator and legacy test modes.
- `00839ee` — Docker QEMU defaults to headless mode and timed run verified.
- `755354e` — Auto KVM selection mapped through Docker and boot verified.
- `0319002` — `--timeout 0` retains the no-timeout behavior.
- `8a080ec` — CI cross-build adds the Windows GNU target to the pinned Rust toolchain.
- `4fb3645` — Timed Docker cleanup no longer writes container IDs to serial output.

Done:
- **BOOT-01:** Rust `cargo xtask build|run|test|check` is implemented; release builds and `cargo xtask check` pass.
- **BOOT-02:** INIT.ELF is generated in Rust; `tools/legacy/` has been removed.
- **BOOT-03:** Headless Linux Docker/TCG boot passed `KERNEL_ENTRY`, `HEAP_READY`, all currently active service markers, `TIMER_ALIVE`, and isa-debug-exit. Network/audio readiness rows remain pending for G3/G4 integration.
- **BOOT-04:** Protocol v3 carries module records; UEFI loads `\\AION\\MOD` before ExitBootServices; kernel exports `crate::modules::get`.
- BOOT-04 smoke check: a temporary non-empty module file booted successfully under Linux Docker/TCG.
- **BOOT-05:** Standard devices and timed serial logging are implemented; Linux Docker/TCG boot passed. Windows QEMU validation remains for the owner.
- **BOOT-06:** GOP selected 1920×1080 in Linux QEMU; the kernel reported `UI_READY 1920x1080`. Windows QEMU validation remains for the owner.
- **BOOT-08:** GitHub Actions check/test and artifact packaging workflow is added.
- Windows instructions cover xtask commands, WHPX, microphone privacy, and the updated NIC/network/audio/VoiceOS checklist.

Doing:
- Wire the G3/G4 readiness markers into the test's required set once their runtime services land.
- Validate the boot path on Windows 11 with QEMU/OVMF and WHPX.

Next:
- Confirm the CI workflow artifacts and cross-built bridge path on GitHub Actions.

G1 Round 4 request (2026-11-28): please add `-device VGA,vgamem_mb=32` to xtask's QEMU invocation so the GOP preference can reach 1920x1080 reliably, and add `-device virtio-tablet-pci`. The G1 worktree updated only the loader GOP selection code; the current xtask invocation still specifies `VGA,xres=1920,yres=1080` without extra VRAM.

G1 Round 4 follow-up: G1's loader boot now logs `GOP_READY 1920x1080 format=Bgrx8888`; please add the requested 32 MiB VRAM setting and `virtio-tablet-pci` to xtask QEMU args. G1 did not change xtask or either runner script.

## Round 5 G2 (2026-11-28)

Merged to main:
- `580cf91` — Boot-volume filesystem reads.
- `e1dfdfb` — Files, Text Editor, FAT32/virtio storage, xtask data disk, tablet, and Windows guide.
- `b89a256` — Rebased integration status and current boot-test dependency.

Done:
- Boot-volume `desktop::fs::{list_dir,read_file}` uses `crate::boot_files::Volume` and validates absolute ASCII 8.3 paths.
- FAT32 8.3 list/read/write/overwrite/mkdir logic is implemented in the host-tested `aion-apps-files::fat32` module. `desktop/fs.rs` routes `/DATA` to the modern polled virtio-blk driver in `crates/kernel/src/virtio_blk.rs` and exports `fs::init()` for desktop startup.
- xtask writes (and preserves) an empty 64 MiB MBR-partitioned FAT32 image at `build/data.img`, attaches it as virtio-blk, and adds the requested 32 MiB VGA memory and virtio tablet devices.
- Windows run guide documents the data image and file-save/reboot checklist.
- Files and Text Editor apps, path navigation, keyboard editing, 1 MiB bounds, and `files.png`/`editor.png` snapshots are implemented.
- `cargo test -p aion-apps-files` passes 6 tests, including in-memory FAT32 create/read/overwrite, app open/save prompts, double-click editor handoff, and both PNG snapshots.
- `cargo xtask test --accel tcg --headless --timeout 60 --no-audio --nic none` passes all active boot markers and isa-debug-exit. QEMU enumerates the attached virtio block device (`1af4:1001`).
- `cargo xtask build` creates `build/data.img` as a 64 MiB MBR image; repeated builds preserve a correctly sized image.

Doing:
- Runtime virtio/FAT32 write and reboot-persistence smoke test awaits a successful headless boot on the rebased main.

Next:
- Run Files → `/DATA` → edit/save → reboot/persistence on QEMU after G1's desktop service can open apps.
- Review any integration fixes and update the snapshots if the UI changes.

Needs:
- G3: `cargo xtask test --accel tcg --headless --timeout 60 --no-audio --nic none` currently double-faults at `aion_kernel::svc::net::create` (fault IP `0xffffffff8000b018`) before the first `SVC_READY net`. The symbolized frame probes 0x13000 bytes of stack; reduce `net::create()` stack usage so boot reaches service startup.
- G1: optionally call `desktop::fs::init()` during desktop startup to mount `/DATA` and emit `AION: DISK_READY sectors=...` before the user opens Files. Lazy initialization already occurs on Files' first root listing.

Integration update: the rebased main includes G1's `svc/desktop.rs` app registry and `KernelHost` path, so Files and Text Editor are registered with the WM.

Snapshots: `build/ui-snapshots/files.png`, `build/ui-snapshots/editor.png`.
