# AION task board

The single source of truth for **what to do next**. `PLAN.md` explains *why* and the contracts; `prompts/G*.md` give each
agent its full brief. Only the main agent edits this file. Agents report progress **by task ID** in `status/<id>.md`
("Done: CORE-01, CORE-02. Doing: CORE-03").

Priorities: **P0** is needed for the demo, **P1** makes the demo strong, **P2** is stretch. Do P0 before P1 and P1 before P2, unless
you are blocked. Then take the next unblocked task.
Every task is done only when it is **merged to main, tested, and main still boots**.

## Snapshot: 2026-11-28 12:40

* **CORE-01..06 are merged (main agent, `bdfb94a`)**: physical map, 1 GiB heap, DMA (<4 GiB), uncached MMIO, PCI enumeration,
  `Hal`/`Pci` implementation, the services loop (1 kHz tick, `svc::wake()`), COM2, `graphics::back_buffer/flush/set_console_visible`,
  `Event::UiCommand`. Boot log with the Windows device set: `HEAP_READY`, `PCI` (virtio-net `1af4:1000` at 00:02.0, HDA `8086:2668`
  at 00:03.0), `HAL_SELFTEST dma=ok mmio_ioapic_ver=0x11 random=ok`, `COM2 present=1`, six `SVC_READY`, `TIMER_ALIVE`.
* **Unblocked now:** G3 (`svc/net.rs` + virtio-net/e1000), G4 (`svc/audio.rs` + HDA), G5 (`svc/mcp.rs` over COM2, `svc/agent.rs`),
  G6 (`svc/ui.rs` on `graphics::back_buffer()`). G1 continues with CORE-07 (`irq.rs`), CORE-08 (SIMD), CORE-10, CORE-12.
* QEMU's q35 virtio-net appears as **transitional `1af4:1000`** with modern capabilities: G3's driver must accept both IDs.
* Round 3 assignments: `prompts/round3/`.

## Demo milestones (integration targets)

| ID | Milestone | Needs | Proof |
|---|---|---|---|
| M1 | **Services boot** | CORE-01..04, BOOT-01..03 | `cargo xtask test` passes: `HEAP_READY`, every `SVC_READY`, `PCI` lines |
| M2 | **Face** | M1, UI-01..06, BOOT-06 | Boots straight into the orb UI at 1080p; F12 opens the dev console |
| M3 | **Online box** | M1, NET-01..09 | `NET_DHCP_LEASE`; host `curl localhost:7777/` answers from AION |
| M4 | **VoiceOS drives AION** | M3, AGENT-05..08, UI-07 | VoiceOS on Windows: "open notes on AION" → a card plus the Notes app on AION's screen |
| M5 | **Offline voice** | M1, VOICE-04..07, AGENT-04 | QEMU `--audio --offline`: say "open notes" → it opens, with no network |
| M6 | **Online brain** | M3, AGENT-09..10 | A free-form question is answered by the LLM, with tool calls; unplugging the network falls back to offline |
| M7 | **Ship** | all P0 | CI publishes `aion.img`; the Windows checklist is green; real-PC boot attempted |

---

## G1 CORE: kernel foundations (`status/g1-core.md`)

| ID | P | Task | Acceptance |
|---|---|---|---|
| CORE-01 | ✅ | `svc/mod.rs` registry + `svc/{net,audio,stt,agent,mcp,ui}.rs` stubs (`pub fn create() -> Option<Box<dyn Service>>`); every subsystem crate as a kernel dependency | `AION: SVC_READY name=<x>` ×6; owners never need `main.rs` again |
| CORE-02 | ✅ | Kernel heap `#[global_allocator]` over the page allocator, growing in 2 MiB chunks | `AION: HEAP_READY`; a Vec/Box/String smoke test at boot |
| CORE-03 | ✅ | Non-blocking main loop: poll services → fan out `QueueBus` events → `sti; hlt` when idle; PS/2 FIFO → `Event::Key`/`Pointer` | Loop no longer blocks in `input::wait_event()`; idle CPU ≈0 |
| CORE-04 | ✅ | Direct physical map of all RAM (higher half) + `phys_to_virt`; >4 GiB OK | Boots at `-m 8G`; `AION: MEM total=` |
| CORE-05 | ✅ | PCI/PCIe enumeration: MCFG ECAM + 0xCF8 fallback, BAR sizing (64-bit), capability walk | `AION: PCI addr=.. vendor=.. device=.. class=..` for every device |
| CORE-06 | ✅ | `impl Hal` (DMA contiguous zeroed, UC MMIO, TSC `now_ns`, `delay_us`, RDRAND) + `impl Pci` + global accessors | G3/G4 drivers use them in-kernel |
| CORE-07 | P0 | Device interrupts: MSI-X → MSI → IOAPIC INTx; a vector → `fn()` handler table; EOI | A virtio-net RX IRQ fires (with G3) |
| CORE-08 | P0 | SSE/AVX enable (CR0/CR4/XCR0) + prove the `#[target_feature(enable="avx2,fma")]` dot product in-kernel; XSAVE around the user process | `AION: SIMD avx2=1 fma=1`; G4 confirms |
| CORE-09 | P0 | Boot-module accessor `boot_modules() -> &[(name, &[u8])]` (with BOOT-04) | G4 loads `WHISPER.BIN`, G5 reads `SECRETS` |
| CORE-10 | P1 | `platform` API: uptime, memory, CPU model, **ACPI shutdown/reboot** (`\_S5`), CMOS RTC wall clock | The `power` and `system_status` tools work; the UI clock shows real time |
| CORE-11 | P1 | Files API for tools: `list_dir`, `read_file` over the existing FAT reader (then BOOT-10's writable FS) | `list_files`/`read_file` tools work |
| CORE-12 | P1 | Graphical panic screen + `#PF`/`#GP` with the fault address | A deliberate panic shows on screen and in serial |
| CORE-13 | P1 | **SMP**: bring up APs (INIT-SIPI-SIPI via MADT), per-core stacks/GDT/IDT, a simple `parallel_for` work queue for G4's matmul | `AION: SMP cpus=4`; Whisper is ≥2.5× faster with 4 cores |
| CORE-14 | P1 | Write-combining framebuffer (PAT) for UI speed | Full-screen 1080p flush < 4 ms on KVM |
| CORE-15 | P2 | xHCI + USB HID keyboard/mouse (real 2015+ PCs often lack PS/2) | A USB mouse works in QEMU `-device qemu-xhci -device usb-mouse` |
| CORE-16 | P2 | Remove dead i686/BIOS cfg code; 30-minute soak; heap stats | Soak passes with no leaks |

## G2 BOOT: build, loader, storage, CI (`status/g2-boot.md`)

| ID | P | Task | Acceptance |
|---|---|---|---|
| BOOT-01 | P0 | `host/` workspace + `cargo xtask build/run/test/check` (host QEMU or the Docker `aion-qemu:local`); commit `Makefile` + `tools/vm/` from the primary tree | `cargo xtask test` asserts the boot markers and exits via isa-debug-exit |
| BOOT-02 | P0 | Port `tools/legacy/make-user-elf.py` → Rust; remove Python from the build | `tools/legacy/` deleted; Windows script updated to call xtask |
| BOOT-03 | P0 | `xtask check` = fmt + clippy + every lib crate's host tests + kernel/loader release builds | Agents use it before every merge |
| BOOT-04 | P0 | Boot modules: protocol version bump, `modules[16]`, loader loads `\AION\MOD\*` (≤1 GiB) before ExitBootServices | `AION: MODULE name=SECRETS len=..` |
| BOOT-05 | P0 | `xtask run` profiles: `--net` (virtio-net + hostfwd 7777), `--e1000e`, `--audio` (intel-hda + hda-duplex; pipewire→pa→wav), `--offline` | Each profile boots; documented |
| BOOT-06 | P0 | GOP: prefer 1920×1080 → 1600×900 → 1366×768 → 1280×720 | `AION: GOP_READY 1920x1080` |
| BOOT-07 | P0 | `xtask image` → `build/aion.img` (GPT + FAT32 ESP, own Rust writer) | Boots in QEMU from the image; `dd`-able to USB |
| BOOT-08 | P0 | GitHub Actions: `xtask check` + `xtask test` (TCG) + upload `aion.img` and `aion-voiceos-bridge` (Windows/macOS) artifacts | Green on push; artifacts downloadable |
| BOOT-09 | P0 | `tools/run-windows.ps1` → thin wrapper over xtask; keep `docs/run-on-windows.md` checklist current as features land | Owner's Windows run works from a fresh clone |
| BOOT-10 | P1 | **Persistent storage**: kernel block drivers (virtio-blk, then AHCI, then NVMe) + read/write FAT32 on a data partition | Notes and settings survive reboot (`take_note`, then reboot, then `list_notes`) |
| BOOT-11 | P1 | Regression suite in Rust (exceptions, user process, invalid ELF, boot markers per milestone) | `xtask test --all` < 3 min |
| BOOT-12 | P1 | `xtask fetch-models` (Whisper tiny.en into `build/`, converted by G4's tool into `build/modules/`) | Offline STT works from a fresh clone |
| BOOT-13 | P1 | Boot-time measurement (loader start → first UI frame) | < 3 s on KVM, recorded |
| BOOT-14 | P2 | Real 2015+ PC boot from USB (Secure Boot off); document the hardware results | Photo/log in `docs/hardware.md` |

## G3 NETWORK: drivers + own TCP/IP (`status/g3-net.md`)

| ID | P | Task | Acceptance |
|---|---|---|---|
| NET-01 | P0 | **Fix the uncommitted `aion-net` (2 borrow errors)**, add tests, merge | `cargo test -p aion-net` green |
| NET-02 | P0 | Ethernet, ARP (cache/timeout/pending queue), IPv4, ICMP echo, UDP | Host tests with fixture frames; malformed frames never panic |
| NET-03 | P0 | DHCP client (lease, renew, rebind; router/DNS/subnet options) | Host test vs. a slirp fixture; in QEMU `NET_DHCP_LEASE ip=10.0.2.15` |
| NET-04 | P0 | DNS client (A records, TTL cache, retry) | Resolves `api.anthropic.com` in QEMU |
| NET-05 | P0 | virtio-net driver (modern PCI caps, virtqueues, IRQ RX) implementing `NetDevice` | `AION: NIC_READY kind=virtio` |
| NET-06 | P0 | TCP (full state machine, RTO, window, ≥16 connections, listen/accept/connect) | Host loopback transfers 1 MiB with loss; `nc localhost 7777` echoes |
| NET-07 | P0 | `svc/net.rs`: NIC init, DHCP, `Event::Net` Online/Offline, auto-retry | Unplug (`--offline`) gives `NET_OFFLINE`; network back gives Online |
| NET-08 | P0 | HTTP/1.1 server (keep-alive, Content-Length, chunked, **SSE**) + client; `Handler` trait agreed with G5 | Host `curl localhost:7777/` answered |
| NET-09 | P0 | Blocking `TcpStream` adapter for `embedded-tls` (with G5) | G5's TLS handshake completes |
| NET-10 | P1 | e1000e driver (82574L, then I219 IDs) | `--e1000e` gets a lease |
| NET-11 | P1 | **mDNS responder** `aion.local` + DNS-SD `_mcp._tcp`, so VoiceOS pairs by name | `ping aion.local` / `curl aion.local:7777` from the LAN (bridged) |
| NET-12 | P1 | SNTP time sync (wall clock, online) | UI clock correct when online |
| NET-13 | P1 | `network_status` data (ip, gw, dns, link, counters) for G5's tool + G6's Monitor app | Tool returns real values |
| NET-14 | P2 | Fuzzing, RX flood, link flap; Realtek RTL8111 driver | No panics in 10 min of fuzzing |

## G4 VOICE: audio, mic, offline STT (`status/g4-voice.md`)

| ID | P | Task | Acceptance |
|---|---|---|---|
| VOICE-01 | P0 | **Commit and merge the current DSP/tensor/keyword work with tests; fix the 4 clippy warnings** | `cargo test -p aion-audio -p aion-ml` green |
| VOICE-02 | P0 | DSP: 48k↔16k resampler, stereo→mono, VAD (adaptive floor, 300 ms pre-roll, 500 ms hangover), earcons, mixer | Host tests on synthetic signals |
| VOICE-03 | P0 | Tensor runtime: matmul (AVX2/FMA + scalar), conv1d, layernorm, GELU, softmax, attention + KV cache; Whisper log-mel | Matches reference values in tests |
| VOICE-04 | P0 | Keyword spotter that **works without recorded templates** (built-in/synthesized templates or a template module) | `spot()` returns words in a host test |
| VOICE-05 | P0 | HDA driver: CORB/RIRB, codec walk, output + **input** paths, BDL streams (mock-tested, then real) | `AION: AUDIO_READY codec=..`; boot chime audible |
| VOICE-06 | P0 | `svc/audio.rs`: continuous mic capture → `MicLevel` + `Utterance`; `Listening` transitions; `AudioDevice` impl; `set_volume` | Live mic level in serial and UI |
| VOICE-07 | P0 | `svc/stt.rs`: keyword spotter on utterances → `Transcript{is_final}` (WAV test-module fallback if the mic is flaky) | "open notes" spoken gives the transcript `open notes` |
| VOICE-08 | P1 | Whisper tiny.en: converter tool + encoder + greedy decoder + tokenizer, in-kernel | WAV → reference text; < 2 s per 3 s utterance on KVM (with CORE-13) |
| VOICE-09 | P1 | Engine selection + `AION: STT engine=.. ms=.. text=".."`; auto fallback to keywords | Removing the module falls back cleanly |
| VOICE-10 | P1 | **Wake word "AION"** (keyword spotter) so no key or click is needed | Saying "AION" sets the orb to Listening |
| VOICE-11 | P1 | Barge-in: user speech stops playback | Verified in QEMU |
| VOICE-12 | P2 | Tiny offline TTS (formant/diphone) for short confirmations | "Done", "Opening notes" audible |
| VOICE-13 | P2 | Real-hardware HDA quirks (Realtek ALC pin defaults, EAPD) | Chime on a real PC |

## G5 AGENT + VoiceOS MCP (`status/g5-agent.md`)

| ID | P | Task | Acceptance |
|---|---|---|---|
| AGENT-01 | ✅ | `aion_abi::json`, `ToolRegistry`, initial intent matcher | Merged (`0336f2f`, `0d7bd63`) |
| AGENT-02 | P0 | All tool specs with full JSON Schemas + model-friendly descriptions + MCP annotations | `tools/list` output reviewed |
| AGENT-03 | P0 | Intent engine: fuzzy matching (edit distance), slots, synonyms, confidence + clarification; **50+ test phrases** incl. keyword-spotter style input | Host tests green |
| AGENT-04 | P0 | `svc/agent.rs`: transcripts/palette → online or offline router → tool execution → `ToolStarted/Finished` cards; confirmation flow | Typed "open notes" in the palette opens Notes |
| AGENT-05 | P0 | MCP JSON-RPC core: initialize (2025-06-18/2025-03-26), initialized, ping, tools/list, tools/call, batches, errors | Host tests replay an MCP Inspector session |
| AGENT-06 | P0 | Streamable HTTP transport (POST/GET `/mcp`, JSON + SSE, `Mcp-Session-Id`, Bearer auth) + REST `POST /tool/<name>` | Host tests against a mock HTTP layer |
| AGENT-07 | P0 | `svc/mcp.rs` on G3's :7777; token at boot (`AION: MCP_READY port=7777 token=..`) published to the UI | `curl` + MCP Inspector from the host work |
| AGENT-08 | P0 | `host/aion-voiceos-bridge` (stdio MCP ↔ HTTP), Windows build + `integrations/voiceos/README.md` (5-step setup, demo phrases) | **VoiceOS on the owner's Windows PC calls AION tools** |
| AGENT-09 | P1 | TLS 1.3 (`embedded-tls` + RustCrypto, RDRAND) over NET-09; document the cert-verification gap | Handshake with `api.anthropic.com` |
| AGENT-10 | P1 | Online LLM tool-use loop (`provider=anthropic` Messages API, model from `SECRETS`, default `claude-sonnet-5-5`; or `provider=openai`); 3 s fallback to offline | M6 |
| AGENT-11 | P1 | Conversation memory (last 10 turns, focused app), multi-step plans ("take a note and then open it") | Host tests |
| AGENT-12 | P1 | `get_screen` tool (text description of the UI) + MCP resources `aion://screen`, `aion://notes` | VoiceOS can answer "what's on AION's screen?" |
| AGENT-13 | P2 | Progress notifications for long tools; VoiceOS manifest/AGENTS.md if their SDK wants one | n/a |

## G6 UI: voice-first interface (`status/g6-ui.md`)

| ID | P | Task | Acceptance |
|---|---|---|---|
| UI-01 | ✅ | Canvas primitives, UI state, initial orb scene | Merged (`9e9cb1d`) |
| UI-02 | P0 | Font atlases at build time (OFL font + `fontdue` in `build.rs`) at 15/20/28/56 px + bold; text layout (wrap, ellipsis) | Snapshot PNG shows crisp text |
| UI-03 | P0 | PNG snapshot tests into `build/ui-snapshots/` for every state | The owner can review the look without booting |
| UI-04 | P0 | Widgets: Orb (Idle/Listening/Thinking/Speaking, reacts to `MicLevel`), Transcript, CardStack (Text/List/Confirm), Toasts, StatusBar | Snapshots per state |
| UI-05 | P0 | `svc/ui.rs`: render to the back buffer, dirty rects, 60 fps when animating, idle when not; **default boot screen**; old shell on **F12** | M2 |
| UI-06 | P0 | Pointer cursor + click hit-testing (Confirm Yes/No → `ConfirmAnswer`); any key opens the **command palette** → `PaletteText` | Click and typed paths work |
| UI-07 | P0 | UI command API for G5's tools (`open_app`, `close_app`, `show_message`, `ui_scroll`, `get_screen` text); agree the mechanism with G5 | VoiceOS "open notes" opens Notes |
| UI-08 | P1 | Apps: **Notes**, **Files**, **Monitor** (CPU/mem/net/audio/STT), **Clock**, **Settings** (volume, online/offline, VoiceOS pairing) | Each opens by voice, palette and click |
| UI-09 | P1 | Pairing card on idle: `aion.local` / IP + MCP token (from `MCP_READY`) | Visible at boot |
| UI-10 | P1 | Motion: cross-fade/scale transitions, orb shrinks to a corner in apps, boot animation < 3 s | Smooth on KVM |
| UI-11 | P2 | Theming/accessibility (large text mode), screenshot set for the pitch via QMP `screendump` | `docs/screenshots/` |

---

## Cross-agent agreements to settle in the first hour (write the answer in both status files)

| Between | Question | Default if nobody answers in 30 min |
|---|---|---|
| G3 ↔ G5 | HTTP types: `aion_net::http::{Request, ResponseWriter, Handler}` incl. SSE streaming | G3's design, documented in the `aion-net` crate docs; G5 adapts |
| G1 ↔ G2 | Boot-module accessor location | G2 adds `crates/kernel/src/modules.rs`, G1 wires it |
| G1 ↔ all | How `svc/*.rs` get `&'static dyn Hal` / `&dyn Pci` / platform API | `crate::hal::get()`, `crate::pci::get()`, `crate::platform::*` |
| G5 ↔ G6 | UI commands from tools | G5 publishes `Event::UiCommand(..)` (G5 adds the variant to `aion-abi`); G6 handles it |
| G5 ↔ G4 | `set_volume`/`speak` | G4 exposes `svc::audio::{set_volume, play}`; G5 registers the tool handlers |
| G1 ↔ G6 | `graphics.rs` back buffer access at native resolution | G1 exposes `graphics::back_buffer() -> (&mut [u32], w, h, stride)` + `flush(rect)` |
