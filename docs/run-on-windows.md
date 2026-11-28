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
A QEMU window opens with AION's screen. `cargo xtask run` and `cargo xtask test` create `build/data.img`, a 64 MiB
FAT32 disk attached as a virtio block device; files saved under `/DATA` are kept in that image across reboots. The
PowerShell console shows the serial log (also saved to
`build\serial.log`). Close the QEMU window to stop it. `--accel` accepts `whpx`, `kvm`, or `tcg`; on Windows WHPX
requires **Windows Hypervisor Platform** in Windows Features and a reboot. WHPX can conflict with other hypervisors;
if startup fails, use `--accel tcg`. QEMU is found on PATH or in `C:\Program Files\qemu`; set `AION_QEMU` or
`AION_OVMF_CODE` to override detection. No Python installation is needed.

For microphone capture, open **Settings → Privacy & security → Microphone** and enable **Let desktop apps access your
microphone**. Windows may also ask for microphone access the first time QEMU starts.

To set up the VM's offline wake word, open **Settings → VoiceOS → Train voice commands** and say each word shown in
the prompts. Recordings are saved under `/DATA/VOICE`, so they survive VM restarts. Then say **“AION”** (or **“ion”**),
wait for the listening cue, and say one command such as **“files”**, **“clock”**, **“status”**, or **“mute”**. The VM
does not ship with a recording of your voice, so this enrollment is required once per data disk.

## VoiceOS bridge
See [integrations/voiceos/README.md](../integrations/voiceos/README.md): build `aion-voiceos-bridge.exe`, start AION, run
`aion-voiceos-bridge.exe --check 127.0.0.1:7778`, then add `aion-voiceos-bridge.exe --serial 127.0.0.1:7778` to VoiceOS as a
custom integration (launch command).

## Test checklist (report anything that differs as a GitHub issue)
Expected on `main` (validated on Linux/KVM at 13:40; Windows still to confirm):

| # | Check | Expected |
|---|---|---|
| 1 | Build | `cargo xtask build` finishes with no errors |
| 2 | Boot log | `LOADER_START`, `GOP_READY 1920x1080`, `KERNEL_ENTRY`, `SIMD ... selftest=ok`, `HEAP_READY ... selftest=ok` |
| 3 | Hardware | `PCI ...` lines, `PCI_READY`, `HAL_SELFTEST dma=ok ... random=ok`, `COM2 present=1`, `INTERRUPT_CONTROLLER=APIC` |
| 4 | Services | six `SVC_READY`, `UI_READY cols=120 rows=33 scale=2`, repeating `TIMER_ALIVE`, no `PANIC` |
| 5 | Screen | Text-mode UI: blue status bar (clock, NET, MIC, VOICEOS, VOL), the AION block logo, the activity log on the right, the command line at the bottom |
| 6 | Keyboard | Typing opens the command line; `help`, `status`, `open notes`, `note buy milk`, `volume 40` work; F2 cycles apps; F12 toggles the old console |
| 7 | Audio | `HDA codec=...` and `AUDIO_READY` appear. **Known issue:** the boot chime is currently silent (G4) |
| 8 | Network | **Known gap:** no NIC driver yet, so the status bar shows `NET: OFFLINE` (G3) |
| 9 | VoiceOS link | `host\target\release\aion-voiceos-bridge.exe --check 127.0.0.1:7778` prints three `OK:` lines |
| 10 | VoiceOS | "Ask AION for its status" / "Take a note on AION: buy milk" / "Open notes on AION" in VoiceOS appear in AION's activity log, and the Notes app shows the note |
| 11 | Accel | Note whether WHPX worked or you needed `--accel tcg` |
| 12 | Files | Open Files and browse the boot volume and `/DATA` |
| 13 | Editor save | Create or open a text file under `/DATA`, edit it, and save with Ctrl+S |
| 14 | Persistence | Reboot AION, reopen the file from `/DATA`, and confirm its saved contents remain |

## Reporting an issue
Open https://github.com/itsskiwee/AION/issues/new?template=test-report.md and include: the check number, what you saw,
the last 40 lines of `build\serial.log`, a screenshot of the QEMU window if it's visual, and the commit
(`git log -1 --oneline`).
