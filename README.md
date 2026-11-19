# Aunivra

A small x86 operating system written in Rust. The implementation plan and boot contract are in [implementation/README.md](implementation/README.md).

## Current stage

One 15 MiB raw MBR disk image boots through BIOS or UEFI. BIOS selects x86-64 or i686 using CPUID. UEFI loads the fallback EFI application from the FAT16 EFI System Partition. All three paths install kernel exception handlers and use IRQ1 for 8042-compatible PS/2 input on legacy PIC hardware. IRQ1 decodes key press and release bytes into a bounded event queue; the kernel halts while that queue is empty.

The console uses bounded pixel, rectangle, and 8x16 bitmap drawing operations. It supports 24-bit and 32-bit RGB and BGR layouts, and redraws changed cells when scrolling. Rendering still writes directly to the framebuffer; a back buffer and dirty-region copies are pending because the BIOS loader's kernel transfer buffer is limited to 61,440 bytes.

## Memory so far

The release kernel is 26,176 bytes as the x86-64 ELF and 39,583 bytes as either BIOS flat payload after adding queued key events. The image, stack and paging structures reachable after teardown total 116 KiB on BIOS x86-64, 96 KiB on BIOS i686 and 108 KiB on UEFI x86-64 in QEMU. Both BIOS paths boot at 32 MiB. MMAP_TOTAL reports handoff allocations and MEMORY_AFTER_TEARDOWN reports the live subset. The kernel currently returns zero pages for reuse. See [measurements and limitations](implementation/README.md#boot-handoff-and-console-verification-2026-11-18).

## Build

Requirements: pinned Rust GNU-host toolchain from `rust-toolchain.toml`; the pinned nightly toolchain and `rust-src` component for the custom i686 target; QEMU; and an OVMF code image for UEFI emulation. The GNU-host toolchain avoids a dependency on Visual Studio's linker for proc-macro build scripts.

```powershell
.\scripts\build.ps1
```

The script builds both release artifacts and prints their sizes. To boot the current UEFI application, set `AUNIVRA_OVMF_CODE` to an OVMF code firmware image, then run:

```powershell
.\scripts\run-uefi.ps1
```

Expected serial markers include `AUNIVRA: LOADER_START`, `AUNIVRA: GOP_READY`, `AUNIVRA: KERNEL_FILE_OK`, `AUNIVRA: EXIT_BOOT_SERVICES`, `AUNIVRA: KERNEL_ENTRY`, `AUNIVRA: BOOT_INFO_OK`, `AUNIVRA: FRAMEBUFFER_READY`, `AUNIVRA: IDENTITY_MAP_REMOVED`, and `AUNIVRA: KEYBOARD_READY`. If no PS/2 keyboard responds, the kernel reports `AUNIVRA: KEYBOARD_UNAVAILABLE` and halts; controller loss and data errors have separate markers.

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
