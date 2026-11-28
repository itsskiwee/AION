# g1-core — Round 4

1. **CORE-08/10/12 merged:** CPU feature setup, platform/RTC helpers, and panic-screen handler are in main. Release kernel build passed; QEMU reached repeated `AION: TIMER_ALIVE`.
2. **BOOT-06 GOP merged:** loader now tries 1920×1080, 1600×900, 1366×768, 1280×720, then 1024×768 in RGB/BGR 32-bit formats, and logs dimensions/format. QEMU boot confirmed `GOP_READY 1920x1080 format=Bgrx8888`. G2 has a status request to add 32 MiB VGA VRAM and virtio-tablet to xtask.
3. **CORE-14 in progress:** framebuffer PTEs use PAT index 4; kernel programs PAT entry 4 to WC. QEMU reported `FB_FLUSH_US full=2073600 before=1137 after=1297 wc=1` (WC was slower under TCG on this run). Release kernel/loader builds and boot to `TIMER_ALIVE` passed.
4. **Virtio tablet:** ABI `Event::PointerAbs { x, y, buttons }` is added; the driver and QEMU device remain pending. G2 asked to add the QEMU device to xtask.
5. **Keyboard extras:** `aion_abi::keys` now documents set-1 codes for F1–F12, Esc, arrows, Backspace, Enter, and Tab; the existing decoder emits raw scan codes with the extended flag. Shell visibility gating is already in the main loop.
6. **Wall clock:** `platform::wall_clock() -> (h,m,s)` now snapshots CMOS after TSC init and advances from `hal::now_ns()`. G6 status updated.
7. **CORE-13 SMP:** pending.

**CORE-07 remains pending:** the current `irq.rs` is still the polling stub. The initial restore reset the uncommitted IRQ/controller diffs before transfer; no IRQ implementation is claimed merged.
