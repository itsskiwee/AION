# Round 3: G2 BOOT (id g2-boot)

**The owner tests on Windows.** Everything you build must work from a fresh clone on Windows 11 (PowerShell, rustup, QEMU from
qemu.weilnetz.de at `C:\Program Files\qemu`, WHPX) **and** on this Linux box (host QEMU or the Docker `aion-qemu:local`). The
current Windows runner is `tools/run-windows.ps1`: read it, because it already encodes the working Windows QEMU flags.

Do these in order. Merge each one as soon as it's green.

1. **Commit your uncommitted `host/` xtask now** (BOOT-01), even if partial, as long as main still builds. Then finish
   `cargo xtask build | run | test | check`. `run` options: `--accel whpx|kvm|tcg` (auto-detect: Windows→whpx, Linux with
   /dev/kvm→kvm, else tcg), `--headless`, `--timeout N`, `--nic virtio|e1000|e1000e|none` (default virtio), `--no-audio`,
   `--memory 4G`. Find QEMU and OVMF on both OSes the same way `run-windows.ps1` and `run.sh` do. Use relative `fat:rw:build/esp`
   (a drive-letter colon breaks QEMU's `fat:` syntax on Windows).
2. **The standard QEMU device set** (BOOT-05), used by `run` and `test`, identical on both OSes:
   - net: `-netdev user,id=n0,hostfwd=tcp::7777-:7777 -device virtio-net-pci,netdev=n0` (or `e1000`/`e1000e`)
   - audio: `-audiodev dsound,id=a0` on Windows, `pipewire`→`pa`→`wav` on Linux; `-device intel-hda -device hda-duplex,audiodev=a0`
   - **MCP serial channel (new, G5 needs it):** `-chardev socket,id=mcp,host=127.0.0.1,port=7778,server=on,wait=off
     -device isa-serial,chardev=mcp` (this becomes COM2 at 0x2F8; the main agent is adding the kernel side)
   - `-serial stdio` (COM1 log), `-device isa-debug-exit,iobase=0xf4,iosize=0x04`, `-m 4G -smp 4`
   Make `tools/run-windows.ps1` a thin wrapper over `cargo xtask run`, and keep `tools/run.sh` a wrapper too.
3. **BOOT-02**: port `tools/legacy/make-user-elf.py` to Rust in xtask; delete `tools/legacy/`; no Python left in the build.
4. **`cargo xtask test`** (BOOT-03): boots headless, asserts the markers (`KERNEL_ENTRY`, `HEAP_READY`, all `SVC_READY`,
   `TIMER_ALIVE`; later `NIC_READY`, `NET_DHCP_LEASE`, `AUDIO_READY`), exits through isa-debug-exit, and prints a table. `check` =
   fmt + clippy + every lib crate's host tests + kernel/loader release builds.
5. **BOOT-06 GOP 1920×1080** (fallback 1600×900 → 1366×768 → 1280×720) in `crates/loader-uefi`. QEMU's std VGA needs
   `-device VGA,xres=1920,yres=1080` or OVMF settings for 1080p modes; make sure the mode actually appears in QEMU on Windows.
6. **BOOT-04 boot modules** (protocol bump; `\AION\MOD\*` loaded before ExitBootServices; kernel accessor
   `crate::modules::get(name) -> Option<&'static [u8]>` in a new `crates/kernel/src/modules.rs` you own).
7. **BOOT-08 CI**: GitHub Actions running `xtask check` + `xtask test` (TCG) and uploading `aion-esp.zip` + `aion.img` +
   `aion-voiceos-bridge.exe` (cross-built `x86_64-pc-windows-gnu`; coordinate with G5 on the path `host/aion-voiceos-bridge`).
8. Update `docs/run-on-windows.md`: the xtask commands, the Windows **microphone privacy** setting ("Let desktop apps access your
   microphone"), the WHPX/Hyper-V notes, and the new checklist items (`NIC_READY`, `NET_DHCP_LEASE`, `curl.exe localhost:7777`,
   `AUDIO_READY` + chime, mic level, VoiceOS).

Status: `status/g2-boot.md` with task IDs after every merge.
