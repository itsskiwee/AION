# main (Claude, integrator) — validation 13:40

Integrated: G4 (4 commits), G5 (5), G6 (text-cell UI), G3's uncommitted ARP/DHCP/DNS/HTTP groundwork; main-agent fixes below.

## Validation on Linux (QEMU 11 + OVMF, KVM, 4 GiB, Docker image)
- rustfmt clean; 33 host tests pass (abi 3, net 9, audio 6, ml 5, agent 3, mcp 2, ui 5); kernel, UEFI loader, xtask and aion-voiceos-bridge build.
- `cargo xtask test`: KERNEL_ENTRY, HEAP_READY, TIMER_ALIVE, all SVC_READY, isa-debug-exit PASS (NIC/DHCP/AUDIO pending by design: no driver / no audio device in that profile).
- Full Windows device set (VGA 32 MiB, virtio-net, intel-hda + hda-duplex, virtio-tablet, COM2 socket): GOP 1920x1080, SIMD ok, HEAP 1 GiB, 8 PCI devices, HAL self-test ok, write-combining flush, HDA codec + routes found, AUDIO_READY, UI_READY 120x33, no panic.
- VoiceOS path: `aion-voiceos-bridge --check 127.0.0.1:7778` OK; take_note, open_app, get_screen, set_volume, show_message, system_status all return results and appear in the UI activity log (QMP screenshots verified).

## Fixed during integration
- HDA (G4): reset cleared STATESTS between reset edges (QEMU codecs lost → no audio); RIRB responses never acknowledged (controller stalls after the first verb, 2 s timeout per verb); output stream started on an *input* descriptor (GCAP OSS/ISS misread); input route walked pin→ADC instead of ADC→pin; amp unmute payloads missing direction/channel bits; converter format never set; ring-size select used capability bits.
- UI (G6 + G5 merge): G6's text-cell UI kept; restored ShowFiles/ShowMessage/Type/Scroll, Event::Status, PointerAbs, `svc::ui::screen_description()`; removed duplicate `Event::Status` variant (G4 + G5); fixed double UiCommand handling, F12 double toggle, garbled AION logo, boot text left in the screen border, clock now from RTC, VOL follows set_volume.
- Audio service now logs `AUDIO_UNAVAILABLE reason=...` instead of failing silently.

## Known issues (owners)
- G3: no NIC driver, no TCP; `svc/net.rs` is a stub → NET: OFFLINE, no HTTP MCP on :7777 yet.
- G4: output stream runs but QEMU receives silence (chime not audible) — check SDnCTL/stream-tag handshake and BDL fetch; mic capture path untested.
- G1: virtio-tablet (1af4:1052) is enumerated but has no driver; PS/2 relative mouse needs click-to-grab in QEMU on Windows. ACPI `\_S5` not found on q35 (`acpi_s5=0`); shutdown falls back to QEMU ports.
- G6: activity log shows "Tool N" instead of tool names on results; get_screen can lag one event pass behind a UI command.

# Round 5 integration — 14:55

Validated on Linux/QEMU+KVM with the full device set and real internet: desktop with draggable windows, taskbar
(NET 10.0.2.15 + clock), start menu, 9 apps; Command Prompt (`calc 6*7+sqrt(16)` = 46, `curl`), Calculator, Files,
Settings, Browser loading `http://example.com` (HTTP 200 via AION's own DNS + TCP + HTTP), VoiceOS `open_app` opening
desktop windows. `cargo xtask check` and `cargo xtask test` (all markers incl. NIC_READY and NET_DHCP_LEASE) pass.

Fixed during integration:
- Boot double fault: aion-net `Interface` was 39 KB built on the 32 KiB kernel stack → tables moved to the heap; kernel
  stack raised to 512 KiB (loader `KERNEL_STACK_PAGES`).
- virtio-net never probed: capability walk stopped at the first non-vendor capability and read the cap length as 0.
- `mm::map_mmio` rejected 64-bit BARs above 512 GiB (OVMF places them high) → MMIO window allocator.
- DNS replies were never accepted (matched dst port 53 instead of src 53 → our query port).
- VoiceOS/palette `open_app`/`close_app` now open and close desktop windows; tool schema lists the desktop apps.
- Browser address bar selects all on Ctrl+L / first click, so typing replaces the URL.
- xtask test expects the `desktop` service (not the retired `ui`).

Known issues:
- Browser: some elements are dropped (example.com's `<h1>` and the link paragraph didn't render); HTTPS status unverified
  in-OS (G3 merged a TLS path).
- Desktop icons are placeholder `?` boxes; taskbar shows no per-window buttons yet.
- Audio output is still silent (G4's stream handshake); the mic is untested.
- DNS needs a working host resolver (fine on Windows; this Docker sandbox needed an explicit resolver).
