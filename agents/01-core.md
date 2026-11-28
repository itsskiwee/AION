# A1 CORE: kernel foundations

**Owns:** `crates/kernel/` (except `src/svc/<x>.rs` owned by others), `crates/aion-hal/`; co-owns `crates/aion-abi/` with A7.
**You are the critical path. Ship tiny increments to main fast.**

## Wave 1
1. **First 20 minutes, push to main:** create the empty crates `aion-hal`, `aion-abi`, `aion-nic`, `aion-net`,
   `aion-audio`, `aion-ml`, `aion-agent`, `aion-mcp`, `aion-ui` (each `#![cfg_attr(not(test), no_std)]` + `extern crate alloc`),
   add them to the workspace, write the PLAN.md §3 traits into `aion-hal`/`aion-abi`, and create
   `crates/kernel/src/svc/{net,audio,stt,agent,ui,mcp}.rs` each with a `Service` stub that the main loop polls.
   After this, nobody else needs to touch workspace or `main.rs`.
2. Kernel heap: `#[global_allocator]` on the page allocator (linked-list or buddy over 2 MiB chunks), `alloc` usable.
3. Direct physical map of all RAM in the higher half (`phys_to_virt`). Raise usable memory: QEMU `-m 4G` must work.
4. PCI: ECAM via ACPI MCFG, legacy 0xCF8 fallback. Enumerate, decode BARs (64-bit too), print
   `AION: PCI dev=00:02.0 vendor=1af4 device=1041 class=02`.
5. `impl Hal` and `impl Pci` (DMA from the page allocator, UC MMIO mapping, TSC calibrated against PIT/HPET, RDRAND).
6. Enable SSE/AVX (CR0/CR4, XCR0 via XSETBV). **Prove** an `#[target_feature(enable="avx2,fma")]` f32 dot product runs
   in-kernel and tell A6. Save and restore XSAVE state around the user process.

## Wave 2
MSI/MSI-X for PCI devices (IOAPIC INTx fallback), with a `fn()` handler table. The services loop sleeps with
`hlt` when no events. 64 KiB caps from Aunivra raised where they block others (INIT.ELF, line buffers).

## Wave 3–4
Idle-power and latency pass; an on-screen panic screen; `AION: MEM` report (budget ≈2 GiB idle); ACPI shutdown/reboot for
the `power` tool; remove dead i686/BIOS cfg code; help others debug in-kernel.

**Done when:** every service runs in the loop, PCI devices are visible, DMA works for A3 and A5, and SIMD works for A6.
