# Aunivra milestone audit

19 November 2026. Scope covers milestones 0–12 in [the implementation plan](README.md), the user-process readiness gate, and the Windows tools needed by the current scripts. Builds used an isolated copy of the current source with an empty Cargo target directory. Physical hardware was outside this run.

## Milestone checklist

| Milestone | Implementation and remaining work |
|---|---|
| 0 · Repository foundation | Workspace, pinned toolchains, linker configs, Windows scripts, serial capture, and size output are present. Add Python to the documented requirements and record the QEMU/OVMF setup in the host instructions. |
| 1 · UEFI x86-64 | Rust loader, ELF validation, high-half kernel, guarded stack, memory-map handoff, and panic path are present. Update the original `HALT` acceptance text to reflect the current interrupt-driven idle loop. Full peak boot allocations and the planned TSC timing measurements still need evidence. |
| 2 · BIOS x86-64 | SeaBIOS boot at 32 MiB, E820 handoff, CPUID selection and BIOS read-error handling are present. BIOS uses flat payloads produced from ELF at build time, a documented change from the original runtime ELF-file design. |
| 3 · i686 | The custom soft-float target, two-level paging, shared handoff and CPUID-selected boot path are present. The emulator target is Pentium II. Physical machines remain untested. |
| 4 · Graphical console | Initial GOP/VBE text console, 8×16 font, bounds checking, scrolling and serial output are present. The broader graphics criteria still call for VGA text fallback. The current fallback is serial. |
| 5 · Hybrid boot image | The 15 MiB MBR disk image contains BIOS payloads and the FAT16 EFI partition with the fallback loader. Physical USB boot needs evidence. El Torito optical boot remains future scope under the revised milestone. |
| 6 · Handoff memory accounting | Handoff and post-teardown reporting are present. BIOS low-memory scratch and loader areas remain conservatively reserved. Reusable page accounting and the peak/steady-state RAM budget need the allocator and separate measurements. |
| 7 · Physical page allocation | Deferred. Add a physical allocator when it has a consumer, with validated ranges, explicit reservations, i686 addressability checks, and reclamation after the last reference. `check-page-allocator.py` refers to an old fixture and cannot establish current support. |
| 8 · Exceptions, interrupts and timer | IDT, legacy PIC, and 100 Hz PIT are present. Finish exception-frame and stack-fault validation, add a dedicated double-fault stack, detect and route through ACPI MADT Local APIC/IOAPIC with legacy fallback, and verify timer delivery, EOI and unexpected IRQs across boot targets. |
| 9 · Input and events | PS/2 IRQ1, a bounded keyboard queue, make/break decoding, Shift/Caps Lock and error/overflow reporting are present. Finish modifier, extended/malformed sequence and overflow/error verification on all paths. Add optional PS/2 mouse support and bounded pointer event delivery. Modern controller discovery and USB input remain open. |
| 10 · Framebuffer graphics | Bounded pixel, rectangle and bitmap writes render directly to the framebuffer without reading it. Add an allocator-backed back buffer and bounded dirty-region copies, count those pages, and verify clipping and all four supported 24/32-bit layouts. The broader hardware plan still calls for 16-bit VBE formats and write combining. |
| 11 · User processes and files | Blocked by the readiness gate. Besides milestones 7–10, the project needs checked address-space ownership and user copies, a TSS and privilege transition, syscall and user-fault handling, and a specified read-only boot-media block/file path with user ELF validation. Verify one isolated program through output, exit and fault recovery. |
| 12 · Graphical shell | Pending milestone 11. Run the shell in user mode, connect pointer and keyboard focus, support a movable window and controls, and demonstrate launch and exit of one user application. |

Later work includes USB keyboard and mouse, storage drivers beyond the boot device, and physical validation across the hardware matrix.

## Verification results

- Formatting and release Clippy with warnings denied passed for the applicable x86-64 kernel and loaders and for the custom i686 kernel.
- Fresh release images booted under QEMU 11.1.3 using SeaBIOS on `pc` at 32 MiB with `max` and `pentium2`, and OVMF on `q35` at 128 MiB. Framebuffer captures passed glyph, editing, wrapping and scrolling checks. All three exception fixtures reported vector 6 after identity-map removal.
- The idle-edge regression has intermittent failures. The workspace run failed the expected `a` glyph on BIOS x86-64. The first isolated run passed the complete BIOS x86-64 and i686 cases, including the extended scancode sequence, then failed the UEFI assertion that the sampled instruction bytes were `sti; hlt`. An unchanged rerun passed the entire suite on all three targets. The cause remains open.
- The six checks after the per-target loop passed when run independently from the existing test body. They cover BIOS without 8042, timer heartbeat, BIOS without COM1, both E820 fixtures and both invalid BIOS disk reads.
- All 12 existing UEFI invalid-kernel fixtures passed. The deliberate UEFI kernel panic printed `AUNIVRA: PANIC` and QEMU exited with code 5.

| Release artifact | Bytes |
|---|---:|
| x86-64 kernel ELF | 26,176 |
| BIOS x86-64 and i686 flat kernel payloads, each | 39,591 |
| UEFI loader PE | 36,352 |
| BIOS loader ELF | 8,640 |
| BIOS stage 2 on disk | 4,260 |
| BIOS disk | 1,474,560 |
| Hybrid disk | 15,728,640 |

| Boot path | Tracked owned handoff | Image, stack and reachable page tables after teardown | Reclaimed |
|---|---:|---:|---:|
| BIOS x86-64 | 152 KiB | 116 KiB | 0 |
| BIOS i686 | 116 KiB | 96 KiB | 0 |
| UEFI x86-64 | 172 KiB | 108 KiB | 0 |

These figures cover the allocations identified by the serial accounting. Peak boot RAM, TSC timings and a steady-state budget with reclamation remain unverified.

## Windows setup

**This machine already has every tool used by the current build and test scripts.** The pinned Rust 1.99.0 GNU toolchain has both x86-64 targets, rustfmt and Clippy. The pinned i686 nightly has `rust-src` and Clippy. Python 3.13.9 runs from PATH. QEMU 11.1.3 and the matching OVMF code image are installed under `C:\msys64\ucrt64`. The scripts with an MSYS2 fallback can already find them. Set the following in PowerShell for the interactive UEFI runners.

```powershell
$env:AUNIVRA_OVMF_CODE = 'C:\msys64\ucrt64\share\qemu\edk2-x86_64-code.fd'
& 'C:\msys64\ucrt64\bin\qemu-system-x86_64.exe' --version
Get-FileHash -LiteralPath $env:AUNIVRA_OVMF_CODE
```

The firmware SHA-256 for this verification was `33090cc07675baa5190d9f1e84bf5176b33bcbfa9bacac522961150cdb6dbb2a`.

On a new Windows host, install [Rustup](https://rustup.rs/), [Python for Windows](https://www.python.org/downloads/windows/) with the `python` command on PATH, and [MSYS2](https://www.msys2.org/). Install QEMU from the MSYS2 UCRT64 shell with `pacman -S mingw-w64-ucrt-x86_64-qemu` after completing MSYS2's update steps. Then run from the repository root in PowerShell.

```powershell
rustup toolchain install 1.99.0-x86_64-pc-windows-gnu --profile minimal --target x86_64-unknown-none --target x86_64-unknown-uefi --component rustfmt --component clippy
rustup toolchain install nightly-2026-11-17-x86_64-pc-windows-gnu --profile minimal --component rust-src --component clippy
rustup target list --installed
python --version
```

## Verification process

From the repository root in PowerShell, configure OVMF as above and build the fixtures before the release image.

```powershell
cargo fmt --all -- --check
.\scripts\build-hybrid.ps1 -TestException
.\scripts\build-bios.ps1 -TestE820 exact
.\scripts\build-bios.ps1 -TestE820 overflow
.\scripts\build-hybrid.ps1
python scripts/check-boot.py
.\scripts\check-invalid-elf.ps1
```

Run the UEFI panic test separately. Expect `AUNIVRA: PANIC` and QEMU exit code 5. Rebuild the normal artifacts afterward if using the same build directory.

```powershell
.\scripts\build.ps1 -TestPanic
.\scripts\run-uefi.ps1 -Headless
$LASTEXITCODE
.\scripts\build.ps1
```

For each open milestone, record the source revision, commands, firmware/CPU/RAM settings, serial or framebuffer evidence, artifact sizes, memory measurements and exclusions in the implementation plan. Close the interrupt and input gaps and verify physical memory ownership before backing the framebuffer with allocated pages. Finish the remaining user-process readiness gates before starting milestone 11.
