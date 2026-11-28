# g1-core — Round 4

1. **CORE-08/10/12 merged:** CPU feature setup, platform/RTC helpers, and panic-screen handler are in main. Release kernel build passed; `cargo xtask run` reached repeated `AION: TIMER_ALIVE`.
2. **BOOT-06 GOP:** loader now tries the 1024×768 fallback and logs selected dimensions and RGB/BGR format. Loader and kernel release builds pass. Runtime QEMU currently boots at GOP default; explicit vgamem config is pending G2's xtask update.
3. **CORE-14:** pending.
4. **Virtio tablet:** pending.
5. **Keyboard extras:** pending.
6. **Wall clock:** platform RTC reader exists; UI-facing `(h,m,s)` API/integration pending.
7. **CORE-13 SMP:** pending.

CORE-07 device IRQ routing is still the existing polling stub and needs implementation; this was lost during the initial main-checkout restore and is called out rather than marked complete.
