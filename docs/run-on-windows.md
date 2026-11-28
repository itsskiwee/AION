# Run AION on Windows

## One-time setup
1. **Rust:** install rustup from https://rustup.rs. The repo pins Rust 1.99.0 and its targets install on first build.
   If the build fails with `link.exe not found`, either install the Visual Studio Build Tools (C++ workload) or run
   `rustup set default-host x86_64-pc-windows-gnu` (the Aunivra setup used the GNU host).
2. **Python 3** on PATH (temporary, for generating `INIT.ELF`; xtask replaces it soon).
3. **QEMU for Windows:** https://qemu.weilnetz.de/w64/ (installs to `C:\Program Files\qemu`, and includes OVMF as
   `share\edk2-x86_64-code.fd`), or MSYS2: `pacman -S mingw-w64-ucrt-x86_64-qemu`.
4. **Hardware acceleration (recommended):** Windows Features → enable **Windows Hypervisor Platform**, then reboot.
   Without it, use `-Accel tcg` (slower, but fine for now).

## Run
```powershell
git clone -b baseline https://github.com/itsskiwee/AION.git
cd AION
powershell -ExecutionPolicy Bypass -File tools\run-windows.ps1            # WHPX
powershell -ExecutionPolicy Bypass -File tools\run-windows.ps1 -Accel tcg # if WHPX fails
```
A QEMU window opens with AION's screen. The PowerShell console shows the serial log (also saved to
`build\serial.log`). Close the QEMU window to stop it. Options: `-NoAudio`, `-NoNet`, `-Memory 2G`, `-Qemu <path>`.
After `git pull`, just rerun the script; it rebuilds.

## VoiceOS bridge
See [integrations/voiceos/README.md](../integrations/voiceos/README.md): build `aion-voiceos-bridge.exe`, start AION, run
`aion-voiceos-bridge.exe --check 127.0.0.1:7778`, then add `aion-voiceos-bridge.exe --serial 127.0.0.1:7778` to VoiceOS as a
custom integration (launch command).

## Test checklist (report anything that differs as a GitHub issue)
Expected on the `baseline` branch:

| # | Check | Expected |
|---|---|---|
| 1 | Build | Both `cargo build` steps finish with no errors |
| 2 | Boot log | `AION: LOADER_START` … `KERNEL_ENTRY` … `PAGE_ALLOCATOR_READY` … `FRAMEBUFFER_READY` |
| 3 | User program | `AION: USER_OUTPUT AION: USER_HELLO`, then `USER_PROCESS_RETURNED`, `USER_MEMORY_RECLAIMED` |
| 4 | Interrupts | `INTERRUPT_CONTROLLER=APIC`, `KEYBOARD_READY`, `MOUSE_READY`, then repeating `TIMER_TICK`/`TIMER_ALIVE` |
| 5 | Screen | The framebuffer console shows boot text and the shell prompt |
| 6 | Keyboard | Typing in the QEMU window echoes; `help`, `ls`, `cat`, `run` work in the shell |
| 7 | Mouse | Moving inside the window logs `AION: POINTER dx=.. dy=..` |
| 8 | Accel | Note whether WHPX worked or you needed `-Accel tcg` |
| 9 | Kernel services | `HEAP_READY ... selftest=ok`, `PCI ...` lines, `HAL_SELFTEST dma=ok ...`, `COM2 present=1`, six `SVC_READY` |
| 10 | VoiceOS link | `aion-voiceos-bridge.exe --check 127.0.0.1:7778` prints three `OK:` lines |
| 11 | VoiceOS | "Ask AION for its status" in VoiceOS gives a `[VoiceOS] system_status -> ...` line on AION's screen |

As the agents land work, new checks appear here (owned by G2): heap/services markers, the orb UI at 1080p,
`NET_DHCP_LEASE`, `curl http://localhost:7777/mcp`, `AUDIO_READY` with a chime, mic level, voice commands, and VoiceOS.

## Reporting an issue
Open https://github.com/itsskiwee/AION/issues/new?template=test-report.md and include: the check number, what you saw,
the last 40 lines of `build\serial.log`, a screenshot of the QEMU window if it's visual, and the commit
(`git log -1 --oneline`).
