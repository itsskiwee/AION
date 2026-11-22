# Aunivra

A small x86 operating system written in Rust. The implementation plan and boot contract are in [implementation/README.md](implementation/README.md).

## Current stage

Milestones 0–11 are complete for their documented QEMU scope. Milestones 7–9 have the implementation and verification limits recorded in [the milestone audit](implementation/milestone-audit.md); physical-machine testing and the UEFI firmware's behavior below 64 MiB remain unverified. Milestone 11 runs one isolated x86-64 user program on BIOS and UEFI; its syscall, file and ELF contract is documented in [the readiness record](implementation/milestone-11-readiness.md). i686 continues to boot without a user process.

The current 15 MiB raw MBR disk image boots through BIOS or UEFI. BIOS selects x86-64 or i686 using CPUID; UEFI loads the fallback EFI application from the FAT16 EFI System Partition. The kernel routes the PIT timer and PS/2 input through the Local APIC and IOAPIC discovered via ACPI, with an 8259 PIC fallback. Keyboard events use IRQ1 and mouse events use IRQ12. A 15-event FIFO delivers key presses, releases, relative pointer movement and button state to the main loop. The CPU sleeps when the queue is empty.

The console renders through a 1024×768, 32-bit RAM back buffer allocated from tracked physical pages. It clips pixel, rectangle, and monochrome bitmap operations to the surface, then copies only the dirty bounding rectangle to the framebuffer. It supports the four 24-bit and 32-bit RGB/BGR layouts and redraws changed cells when scrolling. VGA text fallback, 16-bit pixel formats, and write combining remain future work.

## Memory so far

The 3 MiB graphics buffer uses 768 allocator-owned pages; its page-table pages are included in the live page-table total. `GRAPHICS_MEMORY` and `MEMORY_AFTER_TEARDOWN` report the buffer, live allocation, and total kernel-owned memory. QEMU verification covers BIOS x86-64, BIOS i686, and UEFI at their selected 24-bit and 32-bit modes.

The physical page allocator tracks live allocations and rejects double frees. Its QEMU fixtures cover range validation, exhaustion, fragmentation, reclamation, and i686 address limits. Kernel-owned memory measures about 3.2 MiB on BIOS x86-64, BIOS i686, and UEFI. UEFI testing used 64 MiB because this OVMF setup produced no kernel serial output at 32 MiB; its roughly 44 MiB of boot-services memory was reclaimed after handoff and is reported separately. Physical-machine testing remains open. See [the audit](implementation/milestone-audit.md) for details.

## Build

Requirements: pinned Rust GNU-host toolchain from `rust-toolchain.toml`; the pinned nightly toolchain and `rust-src` component for the custom i686 target; QEMU; and an OVMF code image for UEFI emulation. The GNU-host toolchain avoids a dependency on Visual Studio's linker for proc-macro build scripts.

```powershell
.\scripts\build.ps1
```

The script builds both release artifacts and prints their sizes. To boot the current UEFI application, set `AUNIVRA_OVMF_CODE` to an OVMF code firmware image, then run:

```powershell
.\scripts\run-uefi.ps1
```

Expected serial markers include `AUNIVRA: LOADER_START`, `AUNIVRA: GOP_READY`, `AUNIVRA: KERNEL_FILE_OK`, `AUNIVRA: EXIT_BOOT_SERVICES`, `AUNIVRA: KERNEL_ENTRY`, `AUNIVRA: BOOT_INFO_OK`, `AUNIVRA: FRAMEBUFFER_READY`, `AUNIVRA: IDENTITY_MAP_REMOVED`, and `AUNIVRA: KEYBOARD_READY`. The kernel reports availability for each PS/2 device and continues booting if either is absent. Mouse events appear on serial as `AUNIVRA: POINTER dx=-7 dy=-4 buttons=1`. Keyboard data errors and queue overflow have separate diagnostics, and input resumes after either condition.

After device initialization, x86-64 BIOS and UEFI builds load `AUNIVRA/INIT.ELF` from the boot volume and run the sample user process. It prints `AUNIVRA: USER_HELLO` through syscall `0x80`, exits, and reports `AUNIVRA: USER_MEMORY_RECLAIMED`. The BIOS path expects the boot disk as the primary ATA master; i686 does not start a user process.

To exercise the kernel panic path, run `.\scripts\build.ps1 -TestPanic` and then `.\scripts\run-uefi.ps1 -Headless`. The QEMU command includes `isa-debug-exit`; the panic message is written to COM1 before exit.

## BIOS boot

Build and boot the current BIOS disk image in a visible SeaBIOS VM:

```powershell
.\scripts\build-bios.ps1
.\scripts\run-bios.ps1
```

The VM writes serial output to `build/bios-serial.log`. A headless run is available with `.\scripts\run-bios.ps1 -Headless`.

The BIOS runner defaults to the 64-bit `max` CPU model. To exercise CPUID selection and the i686 kernel on a Pentium II model, run `.\scripts\run-bios.ps1 -Cpu pentium2`.
BIOS diagnostics use stable `B001`–`B007` runtime codes; the image packer uses `B100` for input I/O and `B101` for invalid image layout.

## Hybrid BIOS/UEFI disk

Build one disk image and boot it through either firmware path:

```powershell
.\scripts\build-hybrid.ps1
.\scripts\run-hybrid.ps1 -Firmware bios -MemoryMb 32
.\scripts\run-hybrid.ps1 -Firmware bios -Cpu pentium2 -MemoryMb 32
.\scripts\run-hybrid.ps1 -Firmware uefi -OvmfCode $env:AUNIVRA_OVMF_CODE
```

The UEFI path loads from the FAT16 EFI System Partition. The image targets disk and USB boot; it is not an optical El Torito ISO.
