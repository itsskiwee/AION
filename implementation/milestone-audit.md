# Aunivra milestone audit

19 November 2026. This batch audited the working tree based on source revision `641cff8` plus the uncommitted changes present at run time. Builds and QEMU tests used the repository's `target` and `build` directories. Physical hardware was outside this run.

## Milestone checklist

| Milestone | Status and evidence boundary |
|---|---|
| 0 · Repository foundation | **Complete.** Workspace, pinned toolchains, linker/target configuration, Windows build and run scripts, serial capture, size reporting, and host prerequisites are documented. Python, QEMU and OVMF setup is recorded below. |
| 1 · UEFI x86-64 | **Complete for QEMU bring-up.** Rust loader, ELF validation, high-half kernel, guarded stack, memory-map handoff, panic path, and invalid-image fixtures are present and verified. The kernel now enters an interrupt-driven idle loop rather than emitting the original `HALT` marker. Peak boot allocation and TSC timing measurements were not taken. |
| 2 · BIOS x86-64 | **Complete for QEMU bring-up.** SeaBIOS boot at 32 MiB, E820 handoff, CPUID selection and BIOS read-error handling are verified. The BIOS image uses flat payloads produced from ELF at build time. |
| 3 · i686 | **Complete for QEMU bring-up.** The custom soft-float target, two-level paging, shared handoff and CPUID-selected path are verified with the Pentium II model. Physical machines remain untested. |
| 4 · Initial framebuffer console | **Complete for GOP/VBE initial console scope.** 8×16 font, framebuffer bounds checks, scrolling and serial output are verified. VGA text fallback, 16-bit pixel formats, back buffer, dirty-region copies and write combining remain outside this milestone's delivered scope. |
| 5 · Hybrid boot image | **Complete for raw disk/USB image scope.** The 15 MiB MBR disk image contains BIOS payloads and a FAT16 EFI partition with the fallback loader and has booted in both QEMU firmware paths. Physical USB boot is unverified. El Torito optical boot is a separate future format. |
| 6 · Handoff memory accounting | **Complete for tracked handoff allocations.** Handoff and post-teardown live-allocation reporting are measured. BIOS low-memory scratch and loader areas remain conservatively reserved. The current UEFI path reclaims 36 KiB of boot metadata; BIOS reclaimed zero bytes in this run. Peak RAM and steady-state budget acceptance remain unverified. |
| 7 · Physical page allocation | **Initial implementation, smoke-verified; acceptance remains open.** The kernel builds free ranges from usable memory, reclaims UEFI boot metadata after teardown, allocates and frees a page on all three boot paths, and limits i686 pages to 4 GiB. Dedicated tests for overflow, overlap, exhaustion, and addressability boundaries, plus broader reservation/reclamation review, remain. |
| 8 · Exceptions, interrupts and timer | **Verified in QEMU for single-CPU xAPIC routing and BIOS PIC fallback.** ACPI MADT routing survives identity-map teardown. #UD, #GP error-code, and stack-induced #DF frames are checked on BIOS x86-64, BIOS i686, and UEFI. Timer delivery/EOI, unexpected vector 0x23, and spurious interrupt returns are exercised on those paths. Both BIOS CPU paths also pass with ACPI disabled and the 8259 PIC selected. Physical hardware and UEFI PIC fallback remain unverified. |
| 9 · Input and events | **Verified for standard PS/2 devices in QEMU.** IRQ1 keyboard and IRQ12 relative pointer events share a bounded FIFO. The suite checks idle wakeup, keyboard errors, overflow and recovery, mouse movement and button changes on all three boot paths, plus boot without an 8042. USB and physical hardware remain untested. |
| 10 · Framebuffer graphics | **Complete for the specified 24/32-bit GOP/VBE scope.** The kernel allocates 768 tracked pages for a 1024×768 RGB back buffer, maps it before identity teardown, and flushes a clipped dirty bounding rectangle without reading video memory. QEMU fixture checks cover pixels, fills, bitmaps, edge clipping, all four RGB/BGR layouts, scrolling, BIOS VBE x86-64/i686 and UEFI GOP. 16-bit VBE, VGA text fallback, write combining and physical-machine coverage remain deferred. |
| 11 · User processes and files | Blocked by the readiness gate. Besides milestones 7–10, the project needs checked address-space ownership and user copies, a TSS and privilege transition, syscall and user-fault handling, and a specified read-only boot-media block/file path with user ELF validation. Verify one isolated program through output, exit and fault recovery. |
| 12 · Graphical shell | Pending milestone 11. Run the shell in user mode, connect pointer and keyboard focus, support a movable window and controls, and demonstrate launch and exit of one user application. |

Milestones 0–6 and 10 are complete within these stated boundaries. Milestone 7 has the limited status described above, and Milestones 8–9 are verified within the QEMU limits above. Later work includes USB keyboard and mouse, storage drivers beyond the boot device, and physical validation across the hardware matrix.

## Verification results

- `cargo fmt --all -- --check` passed. Release Clippy with `-D warnings` passed for the x86-64 kernel, UEFI loader, BIOS loader, and custom i686 kernel.
- `python scripts/check-boot.py` passed on QEMU TCG with a 64 MiB translation cache: SeaBIOS `pc`, 32 MiB, `max` and `pentium2`; OVMF `q35`, 128 MiB. The suite confirmed `INTERRUPT_CONTROLLER=APIC`, timer ticks and repeated heartbeats (confirming continued delivery after EOI), keyboard/mouse delivery, and idle wakeup on all three paths.
- The suite's exception fixtures reported #UD vector 6 with a zero error slot, #GP vector 13 with selector error code `0x28`, and #DF vector 8 after inducing a fault while stacking #PF. The double-fault frame's IP was reported on both x64 and i686. The unexpected vector 0x23 fixture reported its actual vector and error slot on all three paths. APIC spurious-vector return was exercised on the APIC paths; PIC IRQ7/IRQ15 spurious returns were exercised in fallback mode.
- With ACPI disabled, both BIOS CPU paths selected `INTERRUPT_CONTROLLER=PIC`; each passed timer heartbeat and the same input/spurious-interrupt fixture. UEFI PIC fallback and physical hardware were not tested.
- The page allocator initialized from each handoff map and passed one allocate/free smoke cycle on BIOS x86-64, BIOS i686, and UEFI. UEFI also returned 36 KiB of boot metadata to its free ranges. This does not verify allocator edge cases or full RAM ownership.
- The remaining `check-boot.py` cases passed: BIOS without an 8042, BIOS without COM1, E820 exact/overflow, and invalid BIOS stage-2/kernel reads.
- The earlier `build/check-scancodes-before.log` failure was the lowercase `c` framebuffer assertion after the idle-edge sequence. The idle/STI handoff itself completed; the failure came from Print Screen's extended fake Shift bytes changing decoder Shift state. The updated decoder ignores those bytes. The full suite passed, and the idle-edge plus scan-code path passed once more on each of the three boot paths.
- The first suite launch could not start QEMU because its default 1 GiB TCG cache exceeded this Windows host's paging-file limit. The test runner now requests `-accel tcg,tb-size=64`; the complete suite then passed.
- `scripts/check-invalid-elf.ps1` passed all 12 missing, malformed, truncated, oversized, and invalid-kernel fixtures. The UEFI panic fixture printed `AUNIVRA: PANIC` and exited QEMU with code 5. The normal release build was restored afterward.

| Release artifact | Bytes |
|---|---:|
| x86-64 kernel ELF | 41,888 |
| i686 kernel ELF | 39,624 |
| BIOS x86-64 flat kernel payload | 80,633 |
| BIOS i686 flat kernel payload | 76,505 |
| UEFI loader PE | 36,864 |
| BIOS loader ELF | 8,800 |
| BIOS stage 2 on disk | 4,420 |
| BIOS disk | 1,474,560 |
| Hybrid disk | 15,728,640 |

| Boot path | Tracked owned handoff | Image, stack and reachable page tables after teardown | Reclaimed |
|---|---:|---:|---:|
| BIOS x86-64 (`max`) | 192 KiB | 156 KiB | 0 |
| BIOS i686 (`pentium2`) | 152 KiB | 132 KiB | 0 |
| UEFI x86-64 | 212 KiB | 148 KiB | 36 KiB |

These figures cover the allocations identified by the serial accounting. The APIC mapping adds live page-table space, and UEFI reclaimed 36 KiB of boot metadata in this run. Peak boot RAM, TSC timings and a steady-state budget with reclamation remain unverified.
The table above predates Milestone 10's 3 MiB runtime buffer; the current
`GRAPHICS_MEMORY` and `MEMORY_AFTER_TEARDOWN` lines below include it.

## Milestone 10 · Framebuffer graphics (2026-11-19)

- The renderer allocates 768 pages (3,145,728 bytes) through the kernel page
  allocator, maps them into a fixed writable kernel range before identity-map
  teardown, and stores packed RGB pixels there. Allocation tracking now records
  live runs and rejects a page that is freed twice.
- Pixel, clipped rectangle, and row-major MSB-first monochrome bitmap APIs draw
  into the RAM surface. A bounding dirty rectangle is copied with volatile
  writes using validated pitch and the selected RGB/BGR 24/32-bit layout. The
  renderer never reads framebuffer memory. Graphics buffer bytes, page count,
  allocator live bytes and total live kernel ownership are printed over serial.
- `cargo fmt --all -- --check` and release Clippy with `-D warnings` passed for
  x86-64 and i686. `scripts/build-hybrid.ps1 -TestGraphics` built the fixture.
  `python scripts/check-graphics.py` passed on SeaBIOS x86-64 (`max`, 32 MiB),
  SeaBIOS i686 (`pentium2`, 32 MiB), and OVMF UEFI (128 MiB). The fixture checks
  exact red/green/blue/white/black/yellow screenshot pixels for pixel, rectangle,
  bitmap, and clipped-edge writes; it also checks rejection of a short bitmap.
  Startup checks the RGBX, BGRX, RGB888 and BGR888 conversion paths. The normal
  image also passed console echo, wrapping, backspace and scrolling on all three
  boot paths. This is QEMU coverage; physical displays remain untested.
- The tested modes were BIOS VBE 1024×768×24 and UEFI GOP 1024×768×32. VGA text
  fallback, 16-bit VBE modes, write combining and other physical modes remain
  outside this milestone.

| Release artifact | Bytes |
|---|---:|
| x86-64 kernel ELF | 46,032 |
| i686 kernel ELF | 43,744 |
| BIOS x86-64 flat payload | 88,825 |
| BIOS i686 flat payload | 84,697 |
| UEFI loader PE | 36,864 |
| Normal hybrid disk image | 15,728,640 |

The post-teardown `owned_total` includes the kernel image, stack, active page
tables and graphics buffer. QEMU reported 3,321,856 bytes for BIOS x86-64,
3,289,088 bytes for BIOS i686, and 3,317,760 bytes for UEFI. These are steady
live allocations, not peak boot RAM; loader scratch/reservations and physical
machine behavior remain outside these measurements.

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
.\scripts\build-hybrid.ps1 -TestInput
.\scripts\build-hybrid.ps1 -TestException
.\scripts\build-hybrid.ps1 -TestExceptionError
.\scripts\build-hybrid.ps1 -TestDoubleFault
.\scripts\build-hybrid.ps1 -TestUnexpectedIrq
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
