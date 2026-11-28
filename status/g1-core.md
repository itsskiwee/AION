# g1-core — Round 4

1. **CORE-08/10/12 merged:** CPU feature setup, platform/RTC helpers, and panic-screen handler are in main. Release kernel build passed; QEMU reached repeated `AION: TIMER_ALIVE`.
2. **BOOT-06 GOP merged:** loader now tries 1920×1080, 1600×900, 1366×768, 1280×720, then 1024×768 in RGB/BGR 32-bit formats, and logs dimensions/format. QEMU boot confirmed `GOP_READY 1920x1080 format=Bgrx8888`. G2 has a status request to add 32 MiB VGA VRAM and virtio-tablet to xtask.
3. **CORE-14 in progress:** framebuffer PTEs use PAT index 4; kernel programs PAT entry 4 to WC. QEMU reported `FB_FLUSH_US full=2073600 before=1136 after=1126 wc=1` (little change under TCG). Release kernel/loader builds and boot to `TIMER_ALIVE` passed.
4. **Virtio tablet:** pending; G2 asked to add the QEMU device to xtask. G6 has been asked by status to add `PointerAbs` to the ABI.
5. **Keyboard extras:** pending.
6. **Wall clock:** CMOS RTC read and platform details exist; requested public `(h,m,s)` accessor/UI hookup is pending. G6 status updated.
7. **CORE-13 SMP:** pending.

**CORE-07 remains pending:** the current `irq.rs` is still the polling stub. The initial restore reset the uncommitted IRQ/controller diffs before transfer; no IRQ implementation is claimed merged.
