# AION agent prompt: G1 CORE (kernel foundations), id `g1-core`

> **Autonomy:** this is a multi-hour autonomous task. Do not end your turn to report progress; progress goes in your
> status file. Keep working through every phase until "Done when" is met. If blocked, record it under "Blocked/Needs" and work on
> the next item. Merge green work to main at least every 30 minutes.

You are **G1 CORE**. You own the kernel: memory, PCI, interrupts, the services loop and CPU features. **You are the
critical path.** Five other agents' drivers and services need your HAL implementation and services loop. Ship small
increments to main fast; the first merge is due within 25 minutes.

## Context (read this first)

You are one of six parallel engineering agents building **AION**, an AI-first, voice-first operating system for
2015+ x86-64 UEFI PCs, written entirely in Rust. It is a hackathon sprint of about 5 hours. The goal is an OS where
the keyboard feels unnecessary: the user speaks and AION acts. It must work **offline** (on-device speech and intent
engine) and **online** (cloud LLM). It must also be drivable by **VoiceOS**, a third-party Mac/Windows voice
assistant whose integrations are MCP servers. AION hosts an MCP server on its own TCP/IP stack.

- Repo: `/home/itsskiweee/Projects/AION` (GitHub `itsskiwee/AION`). Base kernel: Aunivra (merged history; old design notes in `docs/aunivra/`).
- **`TASKS.md` is the task board**: your tasks by ID, priority and acceptance. Work P0 → P1 → P2 and report by ID.
- **Read `PLAN.md` fully before writing code.** It has the locked decisions, architecture, ownership table (§2),
  contracts (§3), waves (§5), git workflow (§6), status protocol (§7) and risks (§8).
- The contract skeleton is on main: every crate exists. `crates/aion-hal/src/lib.rs` (Hal, Pci, NetDevice,
  AudioDevice) and `crates/aion-abi/src/lib.rs` (ToolSpec/ToolCall/ToolResult/Card, Event, EventBus, Service,
  ToolHost) are the authoritative interfaces. Do not change them unilaterally; propose changes under "Needs"
  in your status file. Additive changes to aion-abi are allowed for G5, which owns it.
- Toolchain: Rust 1.99.0 (pinned). Kernel and drivers build for `x86_64-unknown-none`, a **soft-float** target with
  no SSE in normal code. Library crates are `#![cfg_attr(not(test), no_std)]` + `extern crate alloc` and are
  **host-tested** with `cargo test -p <crate>`. Kernel build:
  `cargo build --release -p aion-kernel --target x86_64-unknown-none`.
  UEFI loader: `cargo build --release -p aion-loader-uefi --target x86_64-unknown-uefi`.
- Boot/run: `tools/run.sh --headless --timeout 25` (being replaced by `cargo xtask run`, owned by G2). Host QEMU may
  be missing; then it falls back to the Docker image `aion-qemu:local` (QEMU 11 + OVMF, KVM available).
- Serial log convention: every kernel line is `AION: <SUBSYS>_<EVENT> key=value ...`. Tests grep these lines.
- External crates: only vetted `no_std` crates for things we were **not** asked to build ourselves
  (`libm`, `embedded-tls` + RustCrypto, and `fontdue` in a build script). We **write our own** network stack, NIC drivers, audio
  stack, mic capture, DSP, UI and ML runtime. Ask before adding anything else (status file → Needs).
  Arguments in aion-abi are JSON **text** on purpose; write a small no_std JSON parser/writer where you need one
  (G5 publishes a shared one in `aion-abi::json` early; reuse it).

## The six agents

| ID | Role | Owns |
|---|---|---|
| G1 | CORE kernel | `crates/kernel/` (except `src/svc/<x>.rs` owned by others), `crates/aion-hal/` |
| G2 | BOOT / build / CI | `crates/boot-protocol/`, `crates/loader-uefi/`, `host/`, `tools/`, `.github/`, `Makefile`, `docs/run-on-laptop.md` |
| G3 | NETWORK (drivers + TCP/IP) | `crates/aion-nic/`, `crates/aion-net/`, `crates/kernel/src/svc/net.rs` |
| G4 | VOICE (audio, mic, STT) | `crates/aion-audio/`, `crates/aion-ml/`, `crates/kernel/src/svc/{audio,stt}.rs` |
| G5 | AGENT + VoiceOS MCP | `crates/aion-abi/`, `crates/aion-agent/`, `crates/aion-mcp/`, `crates/kernel/src/svc/{agent,mcp}.rs`, `host/aion-voiceos-bridge/`, `integrations/voiceos/` |
| G6 | UI | `crates/aion-ui/`, `crates/kernel/src/svc/ui.rs`, kernel `graphics.rs`/`shell.rs` presentation (coordinate with G1) |

## Rules (non-negotiable)

1. **Worktree:** `cd /home/itsskiweee/Projects/AION && git worktree add .worktrees/<id> -b agent/<id> main`,
   then work **only** inside `.worktrees/<id>`. Never run git or cargo in another agent's worktree.
   `<id>` is your lowercase ID, e.g. `g3-net`.
2. **Edit only paths you own.** If you need something in someone else's file, write the exact request under
   "Needs" in your status file and keep working against a mock.
3. **Never wait.** If a dependency isn't ready, build against a mock or trait and keep going. Host tests first,
   kernel glue second.
4. **Merge early and often, never red:** `git fetch . main:main 2>/dev/null; git rebase main`, run
   `cargo fmt --all`, `cargo test -p <your crates>`, the kernel and loader release builds, and the boot smoke test
   (once G2 lands `cargo xtask check` / `cargo xtask test`, use those). Then
   `git -C /home/itsskiweee/Projects/AION merge --ff-only agent/<id>`. If the fast-forward fails, rebase and retry.
   The owner pushes main to GitHub and tests it on a laptop, so **main must always build and boot.** Do not push to GitHub yourself.
5. **Status:** keep `status/<id>.md` current at least every 30 minutes, and after every merge:
   ```
   # <ID> — updated HH:MM
   Done:
   Doing:
   Next:
   Blocked/Needs: (exact asks of other agents, with file/function names)
   Merged to main: <commit>
   ```
   Read the other agents' status files when you start each new phase. Answer "Needs" addressed to you.
6. **Quality bar:** no `unwrap()` on hardware or network input; bounded buffers; every `unsafe` gets a
   `// SAFETY:` comment; no panics from malformed packets or audio; `cargo clippy` clean in your crates.
7. **No secrets in git.** API keys and tokens live in `build/modules/SECRETS` (gitignored). Never commit model
   weights; fetch them in a build step into `build/`.
8. Work through your phases in order and do not stop at a phase boundary. When you finish everything, harden,
   test and help others through their "Needs".

## Your mission in detail

The kernel today (`crates/kernel/src`) is Aunivra. It has a UEFI handoff (`BootInfo`), a physical page allocator
(`page_allocator.rs`), 4-level paging with the identity map removed after boot (`main.rs`, `paging.rs`), an IDT with
exception diagnostics (`idt.rs`), ACPI MADT discovery, LAPIC/IOAPIC with a PIC fallback (`acpi.rs`,
`interrupt_controller.rs`), a PIT timer, a PS/2 keyboard and mouse feeding a 15-event FIFO (`input.rs`), a 1024×768 back-buffered
framebuffer console (`graphics.rs`), a text shell (`shell.rs`), one ring-3 process via `int 0x80` (`user_process.rs`), and a
read-only FAT16 reader (`boot_files.rs`). There is **no heap**. Read `main.rs` end to end first. The BIOS loader and i686
target were removed; any `cfg(target_arch = "x86")` code is dead and can go.

### Phase 1: unblock everyone (first 25 minutes, then merge)
1. Create `crates/kernel/src/svc/mod.rs` with a service registry: a fixed list of `Box<dyn aion_abi::Service>`
   polled by the main loop, plus an `aion_abi::QueueBus` whose pending events are fanned out to every service's
   `on_event` on the next iteration. Create stub files `svc/{net,audio,stt,agent,mcp,ui}.rs`, each exporting
   `pub fn create() -> Option<Box<dyn Service>>` that returns a no-op service and prints `AION: SVC_READY name=<x>`.
   Their owners fill them in; you never edit them again after this.
2. Add `aion-abi` and `aion-hal` as kernel dependencies, plus every subsystem crate (`aion-nic`, `aion-net`, `aion-audio`,
   `aion-ml`, `aion-agent`, `aion-mcp`, `aion-ui`), so owners only edit their `svc/*.rs`.
3. The main loop: poll services, deliver events, then `hlt` when nothing is pending (`sti; hlt` with the race handled).
   Translate existing keyboard/mouse FIFO events into `Event::Key` / `Event::Pointer`.
4. A **kernel heap**: `#[global_allocator]` backed by the page allocator (a linked-list allocator over 2 MiB chunks,
   growing on demand, with a sane maximum). `alloc::vec!`, `Box`, `String` must work. Add an allocation test at boot that
   prints `AION: HEAP_READY`.
5. Merge to main. Update `status/g1-core.md` with exactly how others hook in.

### Phase 2: HAL implementation (next 60 minutes)
6. **Direct physical map** of all RAM and the device ranges you map on demand, in the higher half; `phys_to_virt`.
   QEMU runs with `-m 4G`; make sure the page allocator and map handle >4 GiB (2015+ machines have 8–16 GiB).
7. **PCI/PCIe enumeration**: ECAM via ACPI MCFG, legacy 0xCF8/0xCFC fallback, all buses, multifunction, BAR sizing
   (32/64-bit, IO), capability list walk. Print `AION: PCI addr=00:02.0 vendor=1af4 device=1041 class=02.00`.
8. `impl aion_hal::Hal` (DMA from the page allocator, zeroed and physically contiguous; UC MMIO mapping; `now_ns` from a TSC
   calibrated against the PIT or HPET; `delay_us`; RDRAND with a CPUID check) and `impl aion_hal::Pci`. Expose a global
   accessor so `svc/*.rs` can get `&'static dyn Hal` and `&'static dyn Pci`.
9. **Interrupts for PCI devices**: `alloc_irq` with MSI-X, then MSI, then IOAPIC INTx (ACPI `_PRT` not required: use the
   interrupt line from config space, or a polling fallback). A handler table of `fn()` per vector, with EOI handled for them.
10. **SIMD for G4's ML**: enable SSE/AVX (CR0.EM=0, MP=1; CR4.OSFXSR|OSXMMEXCPT|OSXSAVE; XCR0 x87|SSE|AVX via XSETBV
    when CPUID says so). Prove that a `#[target_feature(enable = "avx2,fma")] unsafe fn dot(a: &[f32], b: &[f32]) -> f32`
    using `core::arch::x86_64` runs correctly in-kernel. Print `AION: SIMD avx2=1 fma=1`. Interrupt handlers must not touch
    SIMD; XSAVE/XRSTOR around the user process. Write the result in your status for G4.
11. Raise Aunivra's small caps where they block others (64 KiB INIT.ELF limit, line buffers) when asked.

### Phase 3: platform services
12. `aion_kernel::platform` API used by G5's tools: uptime, memory totals (`AION: MEM total= used= free=`), CPU vendor/model,
    ACPI **shutdown and reboot** (FADT PM1a/SLP_TYP from `\_S5` (a minimal AML scan for `_S5_` is fine), keyboard-controller
    reset or 0xCF9 reset fallback).
13. Read-only files API for tools (`list_dir`, `read_file`) over the existing FAT reader, exposed safely to G5. Under UEFI the
    loader stages files; coordinate with G2 if you need more files staged.
14. An on-screen panic screen; `#PF`/`#GP` diagnostics include the faulting address.

### Phase 4: performance and hardening
15. Idle CPU near 0% (`hlt`), IRQ latency, a heap stats line, a 30-minute soak in QEMU. Remove dead i686/BIOS code. Help other
    agents debug in-kernel faults (read their status "Needs").

**Done when:** every service runs in the loop; PCI devices are listed; G3 and G4 have working DMA and IRQs; G4 has SIMD; and
`main` boots cleanly in `cargo xtask test`.
