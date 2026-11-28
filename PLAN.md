# AION implementation plan

AION is an AI-first, voice-first x86-64 operating system written in Rust,
built on the Aunivra kernel (history merged; old design record in
`docs/aunivra/`). The keyboard should feel optional: you speak, AION acts.

Owner: itsskiwee. Main agent (integrator): Claude, which keeps this file and
`status/` current, merges and resolves conflicts, and re-plans between waves.

## 1. Decisions (locked)

| Topic | Decision |
|---|---|
| Hardware | 2015+ x86-64, **UEFI only**. BIOS loader and i686 removed. Assume SSE4.2/AVX2/RDRAND/x2APIC at runtime when CPUID confirms them; no hard requirement for AVX2. |
| Memory | ~2 GiB at idle is fine (models, audio rings, framebuffers). QEMU runs with `-m 4G`. The 32 MiB Aunivra budget is retired. |
| Language | Rust everywhere: kernel, drivers, host tools. Python/PowerShell removed (one legacy generator in `tools/legacy/` until xtask replaces it). |
| Own stacks | **We write**: network stack (Ethernet→TCP/HTTP), NIC drivers, audio stack (Intel HDA), microphone capture, DSP, UI. |
| Allowed crates | Vetted `no_std` crates for things we were *not* asked to own: `serde`/`serde_json` (alloc), `embedded-tls` + RustCrypto (TLS 1.3), `libm`. Anything else: ask the main agent. |
| AI | One OS **Tool Registry** drives everything. Three front-ends call it: (1) **VoiceOS** over MCP, (2) AION's native voice agent, (3) a keyboard/pointer command palette. |
| Offline | No link, no DHCP lease or no DNS means **offline mode**: on-device STT plus a local intent engine. Online adds a cloud LLM over TLS. The switch is automatic and shown in the UI. |
| Wi-Fi | **Out of scope for this sprint** (needs firmware blobs plus WPA2). Wired NICs only: virtio-net (QEMU) and Intel e1000e/I219 (real 2015+ PCs). "No Wi-Fi" means the offline mode above. |
| Kernel model | Single core. Subsystems run as **kernel-resident services** polled by one main loop (`Service::poll`), woken by IRQs. No preemptive scheduler this sprint. Ring-3 apps stay as Aunivra built them. |
| Demo platform | QEMU + KVM on the Linux box, plus VoiceOS on a Mac or Windows laptop on the same LAN. Real hardware is a stretch goal. |

### VoiceOS compatibility layer

VoiceOS (WakoAI) is a Mac/Windows voice assistant whose integrations are
**MCP servers**, local (stdio launch command) or remote (URL, with an
`Authorization` header). It cannot run on AION, so AION is built to be driven
by it:

```
 Mac/Windows laptop                         AION (QEMU or PC)
┌──────────────────┐   MCP over HTTP   ┌───────────────────────────────┐
│ VoiceOS app      │──────────────────▶│ aion-mcp server :7777/mcp     │
│  (cloud STT +    │  (remote URL      │   └─▶ Tool Registry ─▶ OS     │
│   agent mode)    │   integration)    │        services, UI cards     │
│        │ stdio   │                   │                               │
│ aion-voiceos-    │──── TCP :7777 ───▶│ (same server)                 │
│ bridge (Rust)    │  fallback path    └───────────────────────────────┘
└──────────────────┘
```

* **Primary**: VoiceOS, under Settings → Integrations → Custom → Add, uses
  URL `http://<aion-ip>:7777/mcp` with header `Authorization: Bearer <token>`.
  AION shows the token on screen at boot.
* **Fallback**: the `aion-voiceos-bridge` host binary is a stdio MCP server
  that forwards each JSON-RPC message to AION over TCP. VoiceOS launches it
  with `aion-voiceos-bridge --host <ip> --token <t>`. Use it if the URL
  transport turns out to be SSE-only or misbehaves.
* Every tool call also shows a confirmation or result **card** in AION's UI,
  so judges watch the OS react to voice.
* **Open risk:** VoiceOS has no Linux build. **We need a Mac or Windows laptop
  for the demo.** The URL transport flavour (streamable HTTP versus SSE) is
  unconfirmed, so aion-mcp implements streamable HTTP and the bridge covers
  the rest.

## 2. Architecture

```
            ┌──────────── front-ends ─────────────┐
 VoiceOS ─MCP─▶ aion-mcp     native voice      command palette (kbd/mouse)
                    │        mic→STT→agent            │
                    └──────────┬──────────────────────┘
                               ▼
                     aion-abi: Tool Registry + EventBus
                               ▼
 ┌─────────── kernel services (poll loop) ──────────────────────────┐
 │ net (aion-net + aion-nic)  audio (aion-audio)  ui (aion-ui)       │
 │ agent (aion-agent)  stt (aion-ml)  fs/apps (kernel)  power/ACPI   │
 └───────────────────────────────────────────────────────────────────┘
                               ▼
     aion-hal: PCI, MMIO, DMA, IRQ/MSI, time, RNG  (kernel implements)
                               ▼
       UEFI loader → BootInfo (+ boot modules: model weights, assets)
```

### Workspace layout and ownership

Each agent owns its paths. Edit outside them only by agreement (post in your
status file, and the main agent arbitrates).

| Path | Crate | Owner |
|---|---|---|
| `crates/kernel/` (core: mm, pci, irq, services loop, `main.rs`) | `aion-kernel` | G1 CORE |
| `crates/aion-hal/` | HAL traits | G1 CORE |
| `crates/aion-abi/` | Tool Registry, EventBus, Service trait | G5 AGENT (G1 reviews) |
| `crates/boot-protocol/`, `crates/loader-uefi/` | boot | G2 BOOT |
| `host/xtask/`, `tools/`, `.github/` | build, run, test | G2 BOOT |
| `crates/aion-nic/` + `crates/kernel/src/svc/net.rs` | NIC drivers | G3 NIC |
| `crates/aion-net/` | TCP/IP, DHCP, DNS, HTTP | G3 NET |
| `crates/aion-audio/` + `crates/kernel/src/svc/audio.rs` | HDA, mic, DSP | G4 AUDIO |
| `crates/aion-ml/` + `crates/kernel/src/svc/stt.rs` | tensor runtime, STT | G4 ML |
| `crates/aion-agent/` + `crates/kernel/src/svc/agent.rs` | intents, LLM client | G5 AGENT |
| `crates/aion-mcp/`, `host/aion-voiceos-bridge/`, `integrations/voiceos/` | MCP / VoiceOS | G5 MCP |
| `crates/aion-ui/` + `crates/kernel/src/svc/ui.rs` | compositor, voice UI | G6 UI |
| `PLAN.md`, `status/`, `prompts/` | coordination | main agent |

Rules for library crates: `#![cfg_attr(not(test), no_std)]` plus `alloc`; all
logic is **host-testable** with `cargo test -p <crate>` on Linux. Only the
`svc/*.rs` glue touches real hardware. This is how nine agents work in
parallel before the kernel can run their code.

## 3. Shared contracts (already in `crates/aion-hal` and `crates/aion-abi` on main; the code is authoritative where it differs from this sketch)

Signatures, not final code. Changing a contract goes through the main agent.

```rust
// aion-hal
pub struct DmaBuf { pub virt: *mut u8, pub phys: u64, pub len: usize }
pub trait Hal {
    fn dma_alloc(&self, len: usize, align: usize) -> Option<DmaBuf>; // zeroed, uncached-safe
    fn dma_free(&self, buf: DmaBuf);
    fn map_mmio(&self, phys: u64, len: usize) -> *mut u8;            // UC mapping
    fn now_ns(&self) -> u64;                                         // monotonic (TSC-calibrated)
    fn delay_us(&self, us: u64);
    fn random_u64(&self) -> u64;                                     // RDRAND, else TSC mix
}
pub struct PciAddr { pub bus: u8, pub dev: u8, pub func: u8 }
pub struct PciDevice { pub addr: PciAddr, pub vendor: u16, pub device: u16,
    pub class: u8, pub subclass: u8, pub prog_if: u8, pub bars: [Bar; 6] }
pub enum Bar { None, Mem { phys: u64, len: u64, prefetch: bool }, Io { port: u16, len: u16 } }
pub trait Pci {
    fn devices(&self) -> &[PciDevice];
    fn read32(&self, a: PciAddr, off: u16) -> u32;
    fn write32(&self, a: PciAddr, off: u16, v: u32);
    fn enable_bus_master(&self, a: PciAddr);
    fn alloc_msi(&self, a: PciAddr, handler: fn()) -> Option<u8>;   // MSI/MSI-X, else IOAPIC INTx
}
pub trait NetDevice {
    fn mac(&self) -> [u8; 6];
    fn link_up(&self) -> bool;
    fn transmit(&mut self, frame: &[u8]) -> bool;
    fn receive(&mut self, out: &mut [u8]) -> Option<usize>;          // non-blocking
}
pub trait AudioDevice {
    // Capture is always delivered as 16 kHz mono i16 (driver resamples).
    fn start_capture(&mut self) -> bool;
    fn read_capture(&mut self, out: &mut [i16]) -> usize;
    fn play(&mut self, pcm_16k_mono: &[i16]) -> usize;               // queued, non-blocking
    fn set_volume(&mut self, percent: u8);
}

// aion-abi
pub struct ToolSpec { pub name: &'static str, pub description: &'static str,
                      pub input_schema: &'static str /* JSON Schema */, pub confirm: bool }
pub struct ToolCall { pub id: u64, pub name: String, pub args: serde_json::Value, pub source: Source }
pub enum Source { VoiceOs, NativeVoice, Palette }
pub struct ToolResult { pub ok: bool, pub text: String, pub card: Option<Card> }
pub enum Card { Text { title: String, body: String }, List { title: String, items: Vec<String> },
                Confirm { title: String, body: String, call_id: u64 } }
pub enum Event {
    Listening(ListenState),              // Idle | Listening | Thinking | Speaking
    Transcript { text: String, final_: bool },
    ToolStarted(ToolCall), ToolFinished { id: u64, result: ToolResult },
    Net(NetState),                       // Offline | Connecting | Online { ip: [u8;4] }
    Notify { title: String, body: String },
    Pointer { .. }, Key { .. },          // from existing input FIFO
}
pub trait EventBus { fn publish(&mut self, e: Event); fn drain(&mut self, out: &mut Vec<Event>); }
pub trait Service { fn name(&self) -> &'static str; fn poll(&mut self, now_ns: u64, bus: &mut dyn EventBus); }
pub trait ToolHost { fn specs(&self) -> &[ToolSpec]; fn call(&mut self, c: ToolCall) -> ToolResult; }
```

**Initial tools** (G5 defines the schemas, each owner implements its tool):
`system_status`, `network_status`, `list_files`, `read_file`, `run_program`,
`open_app` (built-in apps: notes, files, clock, monitor), `show_message`,
`take_note`, `set_volume`, `speak`, `ui_focus`, `ui_close`, `type_text`,
`search_files`, `power` (reboot/shutdown via ACPI; `confirm: true`).

**Boot modules** (G2, a protocol version bump): `BootInfo.modules[16]` =
`{ name: [u8; 32], phys: u64, len: u64 }`. The loader reads every file in
`\AION\MOD\` into memory before ExitBootServices. Model weights and fonts ship
this way, so **no storage driver is needed this sprint**.

## 4. Agents

The sprint runs **six agents (G1–G6)**. Each has a full, self-contained prompt in `prompts/G<n>-*.md`,
pasted as its first message. Rows that share an ID are one agent doing both jobs, in the order listed.
The **contract skeleton is already on main** (all crates exist; `aion-hal` and `aion-abi` contain the §3 traits).

| # | Agent | Mission (one line) | Critical-path dependency |
|---|---|---|---|
| G1 | CORE | Heap, full physical map, PCI/PCIe enumeration, MSI + IOAPIC, HAL impl, services loop, SSE/AVX enable, RDRAND, 4 GiB memory | Everyone needs this; it lands in small increments from the first hour |
| G2 | BOOT | `cargo xtask build/run/test/image`, boot modules, 1080p GOP, USB-bootable GPT image, QEMU profiles (net, HDA, mic), Rust test harness | Everyone needs `xtask run` |
| G3 | NIC | virtio-net (modern PCI), then e1000e; link state, IRQ-driven RX/TX rings | G1 PCI/DMA |
| G3 | NET | Own TCP/IP: Ethernet, ARP, IPv4, ICMP, UDP, DHCP, DNS, TCP (client + server), sockets, HTTP/1.1 | none (host-tested), then G3 |
| G4 | AUDIO | Intel HDA controller and codec, output plus **mic capture**, 48k→16k resampler, VAD, earcons, volume | G1 PCI/DMA |
| G4 | ML | `no_std` f32 tensor runtime (AVX2/SSE kernels), log-mel, keyword spotter, then Whisper-tiny.en offline STT | G1 SSE enable, G2 modules |
| G5 | AGENT | `aion-abi` contracts, Tool Registry, offline intent engine, online LLM tool-use loop over TLS, confirmation policy | G3 TCP for online |
| G5 | MCP | MCP server (JSON-RPC, streamable HTTP, auth), `aion-voiceos-bridge`, VoiceOS integration setup, end-to-end with real VoiceOS | G3 TCP/HTTP, G5 registry |
| G6 | UI | Voice-first compositor: 1080p, anti-aliased font atlases, listening orb, live transcript, tool cards, notifications, built-in apps, command palette | G1 heap, G2 GOP mode |

## 5. Waves (≈5 h, one wave per usage window)

Each wave ends with a **sync**: every agent updates `status/<agent>.md` and
merges green work to main. The main agent then runs the integration check,
updates this plan and adjusts the next wave's priorities.

### Wave 1: foundations, host-tested (T+0:00 → 1:15)
* G1: contracts compiled (aion-hal, aion-abi skeletons, empty crates for
  everyone, `svc/` stubs registered in the loop) **pushed within 20 minutes**;
  then heap, physical map, PCI enumeration printed over serial, services loop.
* G2: `cargo xtask run` (host QEMU or Docker), `xtask test` (boot, look for
  `AION: KERNEL_ENTRY`), boot modules, 1920×1080 GOP.
* G3: virtio-net driver against the `Hal`/`Pci` traits, tested with a mock HAL.
* G3: Ethernet/ARP/IPv4/ICMP/UDP/DHCP/DNS with host unit tests (pcap fixtures).
* G4: HDA register model plus CORB/RIRB/codec walk against a mock; DSP
  (resampler, VAD) with host tests on WAV files.
* G4: tensor runtime plus log-mel, verified on the host against reference
  values; keyword spotter on recorded WAVs.
* G5: aion-abi (with G1), Tool Registry, offline intent grammar
  ("open notes", "what's my IP", "turn it up"…) with tests.
* G5: JSON-RPC plus the MCP lifecycle (`initialize`, `tools/list`,
  `tools/call`) over an abstract transport; bridge binary; tested with MCP
  Inspector against a host mock of AION.
* G6: renderer, font atlas (rasterized at build time), orb and card widgets,
  rendering to PNG on the host for review.

**Gate 1:** AION boots in QEMU via `xtask run`, lists PCI devices, and has a
working heap. Every crate has green host tests.

### Wave 2: in-kernel bring-up (T+1:15 → 2:30)
* G3: DHCP lease in QEMU; `ping` from host to AION; TCP echo on :7777.
* G4: HDA beep plays; mic capture produces a live level meter on serial and
  in the UI.
* G4: runtime in kernel with SIMD; keyword spotter on live mic.
* G5: registry wired to real services; intent engine drives tools from typed
  text in the palette.
* G5: MCP server answers `curl` on :7777/mcp from the host (hostfwd).
* G6: compositor is the default boot screen at 1080p; orb follows
  `Listening` state; old text shell moves to a dev console (F12).
* G2: QEMU profiles for `-device virtio-net` + hostfwd, `intel-hda` +
  `hda-duplex` on PipeWire; regression test suite in Rust.

**Gate 2:** host `curl` → AION MCP → tool runs → card appears. Mic level is
visible.

### Wave 3: end-to-end voice (T+2:30 → 3:45)
* G5: **real VoiceOS** on Mac/Windows drives AION (URL transport, else the
  bridge).
* G4 + G5: native offline loop: mic → VAD → STT/keywords → intent →
  tool → card + earcon.
* G5 + G3: online mode: TLS 1.3 → LLM tool-use loop; automatic offline
  fallback when the network drops.
* G3: e1000e driver (QEMU `-device e1000e`, then a real Intel NIC).
* G6: transcript streaming, confirmation cards (voice "yes/no" or click),
  notes/files/monitor apps.
* G1: performance pass (idle CPU, IRQ latency), memory report, panic screen.

**Gate 3:** one voice demo works offline and via VoiceOS.

### Wave 4: demo hardening (T+3:45 → 5:00)
* Bug bash across all paths, 30-minute soak, cold-boot timing (<3 s to orb).
* G2: USB-bootable image; try one real 2015+ PC with a wired Intel NIC.
* G5: VoiceOS integration manifest/README, demo script; G6: polish, transitions.
* Main agent: final README, architecture doc, demo checklist, tag `v0.1-demo`.

## 6. Git workflow (everyone)

* Work in your own worktree **inside the repo** (sandbox-friendly, gitignored):
  `git worktree add .worktrees/<id> -b agent/<id> main`.
  **Never run cargo or git in another agent's tree.** Separate trees mean
  separate `target/` dirs, so no build-lock fights.
* Commit small and often. Before merging, run
  `git fetch && git rebase main`, then `cargo xtask check` (fmt + clippy +
  host tests + kernel build). Then
  `git -C /home/itsskiweee/Projects/AION merge --ff-only agent/<id>` (main stays checked out in the
  primary tree; if the fast-forward fails, rebase again and retry).
* Only touch files you own. Need a contract change or a hook in someone
  else's file? Write it under **Needs** in your status file.
* Serial log lines start with `AION: <SUBSYS>_<EVENT> key=value`, for example
  `AION: NET_DHCP_LEASE ip=10.0.2.15`. Tests grep these.

## 7. Status protocol

`status/<agent>.md`, updated at least every 30 minutes and at every wave sync:

```
# G3 NET — updated 13:05
Done: ARP, IPv4, ICMP echo, UDP (host tests 41 passing)
Doing: DHCP client state machine
Next: DNS, then TCP
Blocked/Needs: G3 NetDevice impl to test in kernel
Merged to main: 3f2a1c0
```

The main agent reads every status file at each sync and rewrites section 5
when priorities shift.

## 8. Risks and fallbacks

| Risk | Fallback |
|---|---|
| Whisper-tiny doesn't land in time | Keyword spotter (about 30 command words) plus typed palette; VoiceOS still gives full natural speech. |
| SIMD in the soft-float kernel target misbehaves | G1 proves `#[target_feature(enable="avx2,fma")]` kernels in Wave 1; else scalar plus a smaller model. |
| VoiceOS URL transport is incompatible | stdio bridge (G5); last resort is a VoiceOS-generated integration calling AION's plain REST `/tool/<name>`. |
| No Mac/Windows laptop available | Demo native voice only and show the MCP path with MCP Inspector. **The owner must confirm a laptop.** |
| TLS/cloud fails at the venue | Offline mode is the default design; online is a bonus. |
| HDA mic in QEMU (PipeWire) is flaky | `-audiodev pipewire` or `pa`; worst case, feed WAV files through a debug boot module. |
| Real hardware lacks PS/2 input (USB only) | Voice plus VoiceOS keep working; xHCI is post-sprint. |

## 9. Test loop: dev box → GitHub → laptop

Development happens on the Linux box (`/home/itsskiweee/Projects/AION`). The owner pushes `main` to
`github.com/itsskiwee/AION` and tests on their main laptop, which also runs VoiceOS. So:

* **main must always boot.** Merge only after `cargo xtask check` and `cargo xtask test` pass.
  A red main wastes a laptop test cycle.
* **CI builds the image** (G2, Wave 1, moved up from Wave 3): GitHub Actions runs `xtask check`
  and uploads `aion.img` (GPT + ESP, bootable in QEMU and from USB) as an artifact on every
  push to main. The laptop never needs Rust.
* **Laptop run commands** live in `docs/run-on-laptop.md` (G2): QEMU on Windows (WHPX) or
  macOS (HVF on Intel; TCG on Apple Silicon is slow, so prefer running AION on the Linux
  box and pointing VoiceOS at it over the LAN), with `hostfwd=tcp::7777-:7777` so VoiceOS
  reaches `http://localhost:7777/mcp`.
* **Secrets never go to GitHub.** The API key and VoiceOS token live in `build/modules/SECRETS`
  (gitignored) and are injected locally, never in CI.
* Agents don't push. The owner pushes; the main agent tells the owner when main is worth
  pushing (after each wave gate).

## 10. Host setup (owner, once)

```
sudo pacman -S --needed qemu-full edk2-ovmf   # host QEMU with PipeWire audio + OVMF
make vm-setup                                 # Docker QEMU (headless tests), already built
```
Rust 1.99.0 is pinned in `rust-toolchain.toml`; the targets install on first
build.
