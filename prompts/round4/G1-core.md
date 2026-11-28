# Round 4: G1 CORE (id g1-core). Graphics and input plumbing for the first UI

First: **your CORE-07/08/10/12 work (cpu.rs, platform.rs, panic_screen.rs, irq.rs, idt.rs, interrupt_controller.rs,
main.rs edits) is uncommitted in the main checkout** `/home/itsskiweee/Projects/AION`. Move it into `.worktrees/g1-core`,
commit, rebase on main, boot-test, merge, then restore the main checkout's copies (`git -C /home/itsskiweee/Projects/AION
checkout -- <files>` and delete your untracked files there). From now on, work only in your worktree. You may now edit
`main.rs` and the `#[panic_handler]` (finish CORE-12).

Spec for context: `docs/ui-spec.md` (G6 renders a text-cell UI through `graphics::back_buffer()`/`flush`).

Steps, in order. Merge each one as soon as it's green (`cargo build --release -p aion-kernel --target x86_64-unknown-none` and
a boot reaching `TIMER_ALIVE`):

1. **Commit and merge your Round 3 work** as above, and finish CORE-12: the panic handler calls your panic screen.
2. **1080p GOP** (BOOT-06, taken over from the busy G2): in `crates/loader-uefi`, choose the GOP mode closest to 1920×1080
   (then 1600×900, 1366×768, 1280×720, 1024×768) with a 32-bit format. QEMU's default `-vga std` on OVMF offers up to 1920×1080
   when the VGA device has enough VRAM: add `-device VGA,vgamem_mb=32` (or `-vga std -global VGA.vgamem_mb=32`) to
   `tools/run-windows.ps1` and `tools/run.sh`, and tell G2 in your status so `xtask run` matches. Log
   `AION: GOP_READY 1920x1080 format=..`. G2 is busy; coordinate only via status files, and touch only the GOP-selection code in the loader.
3. **Write-combining framebuffer** (CORE-14): program PAT entry (e.g. PA4=WC via IA32_PAT MSR 0x277), and remap the framebuffer's
   pages with the PAT bit selecting WC (or set an MTRR if PAT is unavailable). Measure a full 1080p `flush` before and after:
   `AION: FB_FLUSH_US full=..`.
4. **Absolute pointer (virtio-tablet).** QEMU's PS/2 mouse needs click-to-grab in a Windows window, which is awful for a demo. Add
   `-device virtio-tablet-pci` to both run scripts and write a virtio-input driver (PCI 1af4:1052, modern virtio; event virtqueue of
   8-byte `virtio_input_event {type, code, value}`; EV_ABS ABS_X/ABS_Y scaled from 0..0x7fff to the screen, EV_KEY BTN_LEFT/RIGHT,
   EV_SYN). Put it in `crates/kernel/src/virtio_input.rs` using `crate::hal::get()`/`crate::pci::get()`, poll from the main loop
   (or IRQ via your CORE-07). Publish a new **`Event::PointerAbs { x: u32, y: u32, buttons: u8 }`** (add the variant to
   `aion-abi`, an additive change; tell G6 in your status). Keep the PS/2 relative path working.
5. **Keyboard extras:** make sure F1–F12, Esc, arrows, Backspace, Enter and Tab come through `Event::Key` with stable codes
   (document the set-1 codes in `aion-abi` as `pub mod keys { pub const F1: u8 = 0x3b; ... }`), and that the old shell only receives
   keys while the console is visible.
6. **Wall clock for the status bar:** `crate::platform::wall_clock() -> (h, m, s)` from the CMOS RTC (read once at boot, then
   advance with `hal::now_ns`). Tell G6.
7. Stretch: CORE-13 SMP for G4's ML.

Status: `status/g1-core.md` with step numbers after every merge.
