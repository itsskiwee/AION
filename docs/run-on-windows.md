# Run AION on Windows

## One-time setup
1. **Rust:** install rustup from https://rustup.rs. The repo pins Rust 1.99.0 and its targets install on first build.
   If the build fails with `link.exe not found`, either install the Visual Studio Build Tools (C++ workload) or run
   `rustup set default-host x86_64-pc-windows-gnu` (the Aunivra setup used the GNU host).
2. **QEMU for Windows:** https://qemu.weilnetz.de/w64/ (installs to `C:\Program Files\qemu`, and includes OVMF as
   `share\edk2-x86_64-code.fd`), or MSYS2: `pacman -S mingw-w64-ucrt-x86_64-qemu`.
4. **Hardware acceleration (recommended):** Windows Features → enable **Windows Hypervisor Platform**, then reboot.
   Without it, use `-Accel tcg` (slower, but fine for now).

## Run
```powershell
git clone https://github.com/itsskiwee/AION.git
cd AION
cargo xtask build
cargo xtask run                         # WHPX, selected automatically on Windows
cargo xtask run --accel tcg --headless --timeout 60
cargo xtask test --accel tcg --timeout 60
cargo xtask run --nic e1000 --no-audio --memory 4G
# tools/run-windows.ps1 is a PowerShell wrapper for cargo xtask run
powershell -ExecutionPolicy Bypass -File tools\run-windows.ps1
```
A QEMU window opens with AION's screen. The PowerShell console shows the serial log (also saved to
`build\serial.log`). Close the QEMU window to stop it. `--accel` accepts `whpx`, `kvm`, or `tcg`; on Windows WHPX
requires **Windows Hypervisor Platform** in Windows Features and a reboot. WHPX can conflict with other hypervisors;
if startup fails, use `--accel tcg`. QEMU is found on PATH or in `C:\Program Files\qemu`; set `AION_QEMU` or
`AION_OVMF_CODE` to override detection. No Python installation is needed.

For microphone capture, open **Settings → Privacy & security → Microphone** and enable **Let desktop apps access your
microphone**. Windows may also ask for microphone access the first time QEMU starts.

## Test checklist (report anything that differs as a GitHub issue)
Expected today (base kernel, before the agents' work lands):

| # | Check | Expected |
|---|---|---|
| 1 | Build | `cargo xtask build` finishes with no errors |
| 2 | Boot log | `AION: LOADER_START` … `KERNEL_ENTRY` … `PAGE_ALLOCATOR_READY` … `FRAMEBUFFER_READY` |
| 3 | User program | `AION: USER_OUTPUT AION: USER_HELLO`, then `USER_PROCESS_RETURNED`, `USER_MEMORY_RECLAIMED` |
| 4 | Interrupts | `INTERRUPT_CONTROLLER=APIC`, `KEYBOARD_READY`, `MOUSE_READY`, then repeating `TIMER_TICK`/`TIMER_ALIVE` |
| 5 | Screen | The framebuffer console shows boot text and the shell prompt |
| 6 | Keyboard | Typing in the QEMU window echoes; `help`, `ls`, `cat`, `run` work in the shell |
| 7 | Mouse | Moving inside the window logs `AION: POINTER dx=.. dy=..` |
| 8 | Accel | Note whether WHPX worked or you needed `-Accel tcg` |

| 9 | Network | `AION: NIC_READY` and `AION: NET_DHCP_LEASE` appear; run `curl.exe localhost:7777` |
| 10 | Audio | `AION: AUDIO_READY` appears and the boot chime is audible |
| 11 | Microphone | Speak near the microphone and confirm the input level changes |
| 12 | VoiceOS | Start `aion-voiceos-bridge.exe` and confirm VoiceOS connects over COM2 |

## Reporting an issue
Open https://github.com/itsskiwee/AION/issues/new?template=test-report.md and include: the check number, what you saw,
the last 40 lines of `build\serial.log`, a screenshot of the QEMU window if it's visual, and the commit
(`git log -1 --oneline`).
