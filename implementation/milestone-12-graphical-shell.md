# Milestone 12: interactive command shell

## Goal

Boot to a small interactive text shell using the existing framebuffer console.
Accept keyboard commands and run one user application on x86-64 BIOS and UEFI.
Keep the console presentation, one active user process, and cooperative process
lifetime; do not add preemption or a general-purpose scheduler.

The initial command surface is `help`, `ls`, `cd`, `pwd`, `cat`, `run`, `echo`,
and `clear`, backed by bounded read-only boot-media access. The existing FAT16
code only finds the fixed `AUNIVRA/INIT.ELF` file; general directory and file
access are part of this milestone.

## Ordered TODO

### 1. Set the first-release contract

- [x] Keep the existing framebuffer console as the shell presentation.
- [x] Set the initial commands: `help`, `ls`, `cd`, `pwd`, `cat`, `run`,
  `echo`, and `clear`.
- [x] Use the existing `AUNIVRA/INIT.ELF` as the first demo app; return to the
  text prompt after it exits.
- [x] Keep the initial target x86-64 BIOS and UEFI; keep i686 boot working
  without ring-3 shell support.
- [x] Bound the command line to 127 bytes, file display to 2 KiB per command,
  and keep the existing 3 MiB framebuffer back buffer.

### 2. Define user/kernel interfaces

- [ ] Keep syscall `write` bounded and user-pointer checked; route shell output
  to a user-visible text surface instead of serial-only output.
- [ ] Add an input/event syscall that safely returns key and pointer events to
  the active user process, including key release, modifiers and button state.
- [ ] Define process lifetime for an interactive shell and one launched app:
  the shell must remain available after the app exits, without requiring
  preemption or multiple simultaneously running processes.
- [ ] Define error reporting for unsupported operations, bad pointers, missing
  programs and input-device absence.

### 3. Build the command loop

- [ ] Keep bounded line editing, backspace, command dispatch, and a working
  prompt in the existing console.
- [ ] Keep console output clipped and scrolling on BIOS VBE and UEFI GOP.
- [ ] Handle missing keyboards and malformed input without hanging boot.

### 4. Add the read-only command/file layer

- [x] Refactor the fixed-path FAT16 reader into bounded helpers for directory
  lookup, directory listing and regular-file reads.
- [x] Validate every path component, directory entry, cluster chain, file size,
  partition bound and arithmetic operation; cap memory and output sizes.
- [x] Implement `help`, `ls`, and `cat` over that read-only API.
- [x] Implement `run` for one validated user ELF and return to the shell after
  normal exit, fault, or Ctrl+C. Keep ELF validation shared with Milestone 11.
- [ ] Verify foreground storage I/O outside interrupt handlers on BIOS primary-
  master ATA and on the UEFI boot-volume path.

### 5. Verify the vertical slice

- [ ] Boot to the shell on BIOS x86-64 and UEFI; confirm command input and
  visible output.
- [ ] Verify `ls`, `cat`, missing paths, directories, malformed FAT chains,
  oversized files and output truncation.
- [ ] Launch the demo app, observe its output, exit it, and return to a usable
  shell; verify process pages are reclaimed.
- [ ] Re-run boot, allocator, graphics, user-process, and ELF validation
  regressions. Check the 32 MiB BIOS boot and retained-memory budget.
- [ ] Record QEMU firmware/CPU/RAM settings, serial and screenshot evidence,
  artifact sizes, memory use and exclusions in the milestone audit.

## Product direction

The shell uses the existing framebuffer console without a graphical window or
pointer cursor. `run` uses the existing `AUNIVRA/INIT.ELF` demo application.
Ctrl+C during a user process returns through the saved kernel context after
acknowledging the keyboard IRQ, then uses the normal process-page cleanup path.
The first implementation adds a 127-byte command line, `help`, `ls`, `cd`,
`pwd`, `cat`, `run`, `echo`, and `clear`; directory and file buffers are capped
at 2 KiB for display and 64 KiB for program images. It also displays syscall
output from the demo in the console. The BIOS x86-64, BIOS i686, and UEFI
artifacts compile and the hybrid image packages successfully. Interactive
commands have not yet been exercised; runtime ATA access under UEFI is also
unverified. The UEFI loader continues to stage `INIT.ELF` before handoff.

