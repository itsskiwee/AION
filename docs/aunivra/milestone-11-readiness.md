# Milestone 11: user processes and files

Status: implemented and verified for x86-64 BIOS and UEFI QEMU. The i686 BIOS
kernel continues to boot, but does not launch user processes. Physical hardware
and OVMF operation below the tested 64 MiB are unverified.

## Dependencies

- No new Cargo dependencies were added. The kernel uses the existing boot
  protocol and x86 I/O crates; the `uefi` crate remains confined to the UEFI
  loader.
- The process uses the existing physical page allocator, paging root, IDT,
  emergency stack/TSS, serial output and framebuffer console.
- BIOS storage support is limited to synchronous primary-master ATA LBA28 PIO
  reads and the FAT16 partition marked `0xEF` in the MBR. UEFI uses its
  firmware filesystem before `ExitBootServices` and hands a copied image to the
  kernel. Both select the regular file `AUNIVRA/INIT.ELF`.
- The user ELF file is capped at 64 KiB. UEFI copies it into pages tagged for
  reclamation; BIOS reads it into a bounded kernel buffer. Disk access occurs
  before interrupts are enabled. There is no writable filesystem, general
  block API, scheduler, preemption, or multiple-process support.

## Process and syscall contract

- The x86-64 process gets a distinct page-table root. Only supervisor kernel
  mappings are shared. User load segments and one user stack are separately
  mapped and tracked along with all owned page-table pages; failed setup rolls
  back, and exit/fault frees process memory.
- ELF64 ET_EXEC is accepted only for x86-64 little-endian images with valid
  bounded headers, non-overlapping load segments, checked sizes/arithmetic,
  valid alignment and user-range addresses, readable segments, no W+X
  segments, and an entry point inside an executable segment.
- Ring 3 uses dedicated GDT selectors, a TSS kernel stack, and an interrupt
  gate at vector `0x80`. Syscall number is in `rax`: `0` exits with status in
  `rdi`; `1` writes `rsi` bytes at the user address in `rdi` (maximum 1024
  bytes). Unknown syscall numbers return `u64::MAX`. User pointers are checked
  against mapped process ranges before reading.
- User exceptions, including divide and supervisor-page access faults, report
  the fault and terminate only the process. The kernel resumes its main loop.
  Kernel exceptions remain fatal. With NX supported, non-executable user
  mappings are marked NX; if the CPU lacks NX, hardware cannot enforce that
  property, though ELF W^X and read-only code are still enforced.

## Verification

`python scripts/check-user-process.py` passed with QEMU TCG on SeaBIOS x86-64
(`max`, 32 MiB) and OVMF UEFI (128 MiB). It verifies syscall output and exit,
fault recovery, attempted supervisor access, writes to read-only code, invalid
and truncated ELF files, oversized files, and the missing BIOS file case. The
suite also confirms that all process-owned pages are reclaimed after exit or
fault. UEFI missing-file behavior follows its firmware handoff and kernel
fallback; the negative missing-file fixture is BIOS-only.

At the post-boot allocation checkpoint, the process owns 36 KiB on BIOS
x86-64 and 40 KiB on UEFI, including its image, user/kernel stacks, and page
tables. `USER_MEMORY_RECLAIMED` confirms that this allocation returns to the
pre-process baseline after every tested exit/fault path.

The current release artifacts are 171,488 bytes for the x86-64 kernel ELF,
166,672 bytes for its BIOS flat payload, 40,448 bytes for the UEFI loader,
4,180 bytes for `INIT.ELF`, and 15,728,640 bytes for the hybrid disk image.

The M8–M10 regressions are run with `python scripts/check-boot.py`,
`python scripts/check-allocator.py`, and `python scripts/check-graphics.py`,
plus the build fixtures documented in `implementation/README.md`. `cargo fmt
--all -- --check`, `cargo check --workspace --release`, and the release build
passed during implementation. See [the milestone audit](milestone-audit.md)
for the final test results and artifact details.

## Limits

This is one cooperative process, started after kernel device initialization;
there is no process scheduler or user-level shell. BIOS file reads assume the
primary master is the boot disk, as in the tested image configuration. The
FAT16 parser is scoped to this image layout. Physical machines, unusual FAT16
media, alternate ATA devices, UEFI missing-file diagnostics, and CPUs without
NX have not been exercised on hardware.
