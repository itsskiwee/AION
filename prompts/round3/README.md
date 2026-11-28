# Round 3 (12:10 → 16:00): networking, audio, VoiceOS on Windows

Paste each file into its **existing** session. If an agent's turn ends, paste `NEXT.md` into it.

**Target platform: Windows.** AION runs in QEMU on the owner's Windows PC (WHPX, `tools/run-windows.ps1`, later
`cargo xtask run`), and VoiceOS runs on the same PC. So the devices that matter are QEMU's: **virtio-net / e1000 / e1000e**
behind user-mode networking with `hostfwd` (Windows reaches AION at `localhost:7777`), **intel-hda + hda-duplex** on the
`dsound` audiodev (Windows speakers and mic), and **COM2 as a TCP socket on `localhost:7778`** (the MCP fallback channel).

**The main agent (Claude) is doing G1's critical path right now:** CORE-01..03 (service registry and `svc/*.rs` stubs, kernel
heap, non-blocking event loop), COM2 serial, the `graphics::back_buffer()` hook and `Event::UiCommand`, then CORE-04..06
(physical map, PCI enumeration, the `Hal`/`Pci` implementation). It merges in small pieces; watch `git log main` and
`status/main.md`. Do not edit those files: `main.rs`, `svc/mod.rs`, `heap.rs`, `pci.rs`, `hal.rs`, `x86-io`.

| Agent | Round 3 focus |
|---|---|
| G1 | SIMD, MSI/MSI-X + IOAPIC IRQ routing for PCI devices, ACPI power, panic screen |
| G2 | `cargo xtask` on Windows + Linux, QEMU device profiles, 1080p GOP, boot modules, CI artifacts |
| G3 | The whole network path: virtio-net + e1000 + e1000e, ARP/DHCP/DNS/TCP/HTTP, `svc/net.rs` |
| G4 | The whole audio path: HDA driver, speaker + mic on Windows dsound, `svc/audio.rs`, keyword STT |
| G5 | VoiceOS on Windows **today**: bridge with mock / COM2 / HTTP modes, `svc/mcp.rs`, `svc/agent.rs` |
| G6 | `svc/ui.rs` as the boot screen, live net/audio/VoiceOS status, palette, apps |
