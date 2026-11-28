# Round 3: G1 CORE (id g1-core)

Main agent (Claude) takes CORE-01..06 off your plate and is landing them now: the service registry and stubs, heap, event loop,
COM2, physical map, PCI enumeration, and the Hal/Pci implementation. **Do not edit** `main.rs` (beyond one-line `init` calls you
add at the end of an existing init sequence), `svc/mod.rs`, `heap.rs`, `pci.rs`, `hal.rs` or `crates/x86-io`. Your work
goes in new files. Rebase often; the main agent merges every ~15 minutes.

Do these in order. Merge each one as soon as it's green (`cargo build --release -p aion-kernel --target x86_64-unknown-none`
+ `tools/run.sh --headless --timeout 25` boots to `TIMER_ALIVE`).

1. **CORE-08 SIMD** (`crates/kernel/src/cpu.rs`): CPUID feature probe; enable SSE/AVX (CR0.EM=0/MP=1; CR4 OSFXSR,
   OSXMMEXCPT, OSXSAVE; XCR0 x87|SSE|AVX via XSETBV); a self-test calling a
   `#[target_feature(enable="avx2,fma")] unsafe fn dot(&[f32], &[f32]) -> f32` with `core::arch::x86_64` intrinsics, plus a scalar
   fallback. Print `AION: SIMD sse42=1 avx2=1 fma=1 xsave=1 selftest=ok`. Export `cpu::has_avx2()` for G4. QEMU on Windows with
   WHPX and `-cpu max` may not expose AVX2: the scalar path must work, and print what's missing.
2. **CORE-07 device IRQs** (`crates/kernel/src/irq.rs`): a vector allocator (0x40–0xEF), a `fn()` handler table, a common stub
   that calls the handler and sends LAPIC EOI, **MSI-X** (table BAR mapping), **MSI** (32/64-bit address, per-vector masking),
   and an **IOAPIC INTx** fallback using the PCI interrupt line. API (main agent's `hal.rs` wires `Pci::alloc_irq` to it):
   `pub fn alloc_device_irq(dev: &aion_hal::PciDevice, cfg: &dyn aion_hal::Pci, handler: fn()) -> Option<u8>`. Until
   `pci.rs` lands, develop against the `aion_hal::Pci` trait. Prove it with a test vector (self-IPI) at boot:
   `AION: IRQ_SELFTEST ok`.
3. **CORE-10 platform** (`crates/kernel/src/platform.rs`): `uptime_ns()`, `memory() -> (total, used, free)`, a CPU brand string,
   a CMOS RTC wall clock, **ACPI shutdown** (FADT PM1a/PM1b control, `\_S5_` package scan in the DSDT) and **reboot** (FADT reset
   register, then 0xCF9, then the 8042 fallback). G5's `power` and `system_status` tools call these.
4. **CORE-12 panic screen**: on kernel panic or fatal exception, paint a full-screen red panel with the message, file:line and
   registers (directly to the framebuffer through `graphics`), and keep the serial output.
5. **CORE-13 SMP** (stretch, after 1–4 are merged): bring up APs via INIT-SIPI-SIPI (MADT LAPIC list), each AP parks in `hlt`, and
   `smp::parallel_for(n, fn(usize))` runs work on all cores (G4's matmul). Print `AION: SMP cpus=N`.

Status: `status/g1-core.md` with task IDs after every merge.
