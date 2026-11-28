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

Done:
- Boot-volume `desktop::fs::{list_dir,read_file}` uses `crate::boot_files::Volume` and validates absolute ASCII 8.3 paths. Files and Text Editor app implementations plus `files.png`/`editor.png` snapshots are in progress.
- xtask writes an empty 64 MiB MBR-partitioned FAT32 image at `build/data.img`, attaches it as virtio-blk, and adds the requested 32 MiB VGA memory and virtio tablet devices.
- Windows run guide documents the data image and file-save/reboot checklist.

Doing:
- Files app, editor behavior, writable virtio/FAT32 implementation.

Next:
- Add the modern virtio-blk driver and writable FAT32 support, then connect `/DATA` through `desktop/fs.rs`.
- Finish editor interaction details and review snapshots.

Needs:
- G1: wire the new desktop app registry and `KernelHost` into the running desktop service so Files and Text Editor can be opened; `desktop/mod.rs` and service integration are G1-owned.
- G1: expose an init hook after PCI enumeration for G2's virtio-blk initialization, or call `virtio_blk::init()` from the kernel boot path when adding it.

Snapshots: `build/ui-snapshots/files.png`, `build/ui-snapshots/editor.png`.
