# AION agent prompt: G2 BOOT (build system, loader, test harness, CI), id `g2-boot`

> **Autonomy:** this is a multi-hour autonomous task. Do not end your turn to report progress; progress goes in your
> status file. Keep working through every phase until "Done when" is met. If blocked, record it under "Blocked/Needs" and work on
> the next item. Merge green work to main at least every 30 minutes.

You are **G2 BOOT**. You own how AION is built, packaged, booted, tested and shipped to the owner's laptop. Every
other agent depends on `cargo xtask run` and `cargo xtask test`. Make them work in the first 30 minutes.

## Context (read this first)

You are one of six parallel engineering agents building **AION**, an AI-first, voice-first operating system for
2015+ x86-64 UEFI PCs, written entirely in Rust. It is a hackathon sprint of about 5 hours. The goal is an OS where
the keyboard feels unnecessary: the user speaks and AION acts. It must work **offline** (on-device speech and intent
engine) and **online** (cloud LLM). It must also be drivable by **VoiceOS**, a third-party Mac/Windows voice
assistant whose integrations are MCP servers. AION hosts an MCP server on its own TCP/IP stack.

- Repo: `/home/itsskiweee/Projects/AION` (GitHub `itsskiwee/AION`). Base kernel: Aunivra (merged history; old design notes in `docs/aunivra/`).
- **Read `PLAN.md` fully before writing code.** It has the locked decisions, architecture, ownership table (§2),
  contracts (§3), waves (§5), git workflow (§6), status protocol (§7) and risks (§8).
- The contract skeleton is on main: every crate exists. `crates/aion-hal/src/lib.rs` (Hal, Pci, NetDevice,
  AudioDevice) and `crates/aion-abi/src/lib.rs` (ToolSpec/ToolCall/ToolResult/Card, Event, EventBus, Service,
  ToolHost) are the authoritative interfaces. Do not change them unilaterally; propose changes under "Needs"
  in your status file. Additive changes to aion-abi are allowed for G5, which owns it.
- Toolchain: Rust 1.99.0 (pinned). Kernel and drivers build for `x86_64-unknown-none`, a **soft-float** target with
  no SSE in normal code. Library crates are `#![cfg_attr(not(test), no_std)]` + `extern crate alloc` and are
  **host-tested** with `cargo test -p <crate>`. Kernel build:
  `cargo build --release -p aion-kernel --target x86_64-unknown-none`.
  UEFI loader: `cargo build --release -p aion-loader-uefi --target x86_64-unknown-uefi`.
- Boot/run: `tools/run.sh --headless --timeout 25` (being replaced by `cargo xtask run`, owned by G2). Host QEMU may
  be missing; then it falls back to the Docker image `aion-qemu:local` (QEMU 11 + OVMF, KVM available).
- Serial log convention: every kernel line is `AION: <SUBSYS>_<EVENT> key=value ...`. Tests grep these lines.
- External crates: only vetted `no_std` crates for things we were **not** asked to build ourselves
  (`libm`, `embedded-tls` + RustCrypto, and `fontdue` in a build script). We **write our own** network stack, NIC drivers, audio
  stack, mic capture, DSP, UI and ML runtime. Ask before adding anything else (status file → Needs).
  Arguments in aion-abi are JSON **text** on purpose; write a small no_std JSON parser/writer where you need one
  (G5 publishes a shared one in `aion-abi::json` early; reuse it).

## The six agents

| ID | Role | Owns |
|---|---|---|
| G1 | CORE kernel | `crates/kernel/` (except `src/svc/<x>.rs` owned by others), `crates/aion-hal/` |
| G2 | BOOT / build / CI | `crates/boot-protocol/`, `crates/loader-uefi/`, `host/`, `tools/`, `.github/`, `Makefile`, `docs/run-on-laptop.md` |
| G3 | NETWORK (drivers + TCP/IP) | `crates/aion-nic/`, `crates/aion-net/`, `crates/kernel/src/svc/net.rs` |
| G4 | VOICE (audio, mic, STT) | `crates/aion-audio/`, `crates/aion-ml/`, `crates/kernel/src/svc/{audio,stt}.rs` |
| G5 | AGENT + VoiceOS MCP | `crates/aion-abi/`, `crates/aion-agent/`, `crates/aion-mcp/`, `crates/kernel/src/svc/{agent,mcp}.rs`, `host/aion-voiceos-bridge/`, `integrations/voiceos/` |
| G6 | UI | `crates/aion-ui/`, `crates/kernel/src/svc/ui.rs`, kernel `graphics.rs`/`shell.rs` presentation (coordinate with G1) |

## Rules (non-negotiable)

1. **Worktree:** `cd /home/itsskiweee/Projects/AION && git worktree add .worktrees/<id> -b agent/<id> main`,
   then work **only** inside `.worktrees/<id>`. Never run git or cargo in another agent's worktree.
   `<id>` is your lowercase ID, e.g. `g3-net`.
2. **Edit only paths you own.** If you need something in someone else's file, write the exact request under
   "Needs" in your status file and keep working against a mock.
3. **Never wait.** If a dependency isn't ready, build against a mock or trait and keep going. Host tests first,
   kernel glue second.
4. **Merge early and often, never red:** `git fetch . main:main 2>/dev/null; git rebase main`, run
   `cargo fmt --all`, `cargo test -p <your crates>`, the kernel and loader release builds, and the boot smoke test
   (once G2 lands `cargo xtask check` / `cargo xtask test`, use those). Then
   `git -C /home/itsskiweee/Projects/AION merge --ff-only agent/<id>`. If the fast-forward fails, rebase and retry.
   The owner pushes main to GitHub and tests it on a laptop, so **main must always build and boot.** Do not push to GitHub yourself.
5. **Status:** keep `status/<id>.md` current at least every 30 minutes, and after every merge:
   ```
   # <ID> — updated HH:MM
   Done:
   Doing:
   Next:
   Blocked/Needs: (exact asks of other agents, with file/function names)
   Merged to main: <commit>
   ```
   Read the other agents' status files when you start each new phase. Answer "Needs" addressed to you.
6. **Quality bar:** no `unwrap()` on hardware or network input; bounded buffers; every `unsafe` gets a
   `// SAFETY:` comment; no panics from malformed packets or audio; `cargo clippy` clean in your crates.
7. **No secrets in git.** API keys and tokens live in `build/modules/SECRETS` (gitignored). Never commit model
   weights; fetch them in a build step into `build/`.
8. Work through your phases in order and do not stop at a phase boundary. When you finish everything, harden,
   test and help others through their "Needs".

## Your mission in detail

Current state: `tools/run.sh` builds the kernel and UEFI loader, stages an ESP directory `build/esp/`
(`EFI/BOOT/BOOTX64.EFI`, `AION/KERNEL64.ELF`, `AION/INIT.ELF` generated by `tools/legacy/make-user-elf.py`) and boots
it with QEMU's vvfat (`-drive format=raw,file=fat:rw:<dir>`) plus OVMF. **It has not booted successfully yet.** The last
attempt failed with "Block node is read-only" before `fat:rw:` was applied. An earlier agent left an uncommitted `Makefile`
and `tools/vm/` (an Alpine QEMU Docker image `aion-qemu:local` with KVM: `make vm-setup`, `make vm-check`). These are now
yours: commit them in your branch, keep `make vm-*` working, and **before fast-forwarding main, delete the untracked copies
from the primary tree** (`/home/itsskiweee/Projects/AION/Makefile`, `/home/itsskiweee/Projects/AION/tools/vm/`) after
verifying they are byte-identical to yours. Otherwise the fast-forward refuses. The Docker image's OVMF is
`/usr/share/qemu/edk2-x86_64-code.fd`. Host QEMU is probably **not** installed (the owner may run
`sudo pacman -S qemu-full edk2-ovmf`); support both.

### Phase 1: make booting work (first 30 minutes, then merge)
1. Get a boot to `AION: KERNEL_ENTRY` working with `tools/run.sh` (host QEMU or Docker). If vvfat fights you, build a
   real FAT32 ESP image in Rust (next step) and use that.
2. Create the `host/` Cargo workspace (std, host target) with `xtask`. The alias `cargo xtask` already exists in
   `.cargo/config.toml`. Commands:
   - `build`: kernel and loader release builds, user ELF, ESP staging.
   - `image`: `build/aion.img`, a **GPT disk with a FAT32 ESP**, written in Rust (own FAT32 and GPT writer, no mtools), `dd`-able to USB.
   - `run [--headless] [--net] [--e1000e] [--audio] [--offline] [--timeout N]`.
   - `test`: boot headless, assert marker lines (`AION: KERNEL_ENTRY`, `AION: HEAP_READY`, every `AION: SVC_READY`), exit
     via `isa-debug-exit` (iobase 0xf4) or a timeout, and print a pass/fail table.
   - `check`: `cargo fmt --check`, clippy on every crate (`-D warnings` for crates whose owners opted in), `cargo test` for
     every library crate on the host, and the kernel and loader release builds.
3. Port `tools/legacy/make-user-elf.py` to Rust inside xtask, then delete `tools/legacy/` and `tools/run.sh` (keep a thin
   `tools/run.sh` wrapper calling `cargo xtask run` if you like). Python and PowerShell must disappear from the build.
4. Merge, then post the exact commands in `status/g2-boot.md`.

### Phase 2: loader features others need
5. **Boot modules** (PLAN.md §3): bump the `boot-protocol` version and add `modules: [Module; 16]`
   (`name: [u8; 32]`, `phys: u64`, `len: u64`, `count`). The UEFI loader reads every file in `\AION\MOD\` before
   ExitBootServices into loader-data pages that the kernel keeps (not reclaimable), with a size budget of 1 GiB total.
   `xtask build` copies `build/modules/*` into `ESP/AION/MOD/`. Coordinate with G1 for the kernel-side accessor
   (`boot_modules() -> &[(name, &[u8])]`): write it in your status file and G1 wires it, or agree that you add a tiny `modules.rs`.
   G4 ships model weights this way; G5 ships `SECRETS`; G6 may ship fonts.
6. **GOP mode selection**: prefer 1920×1080, then 1600×900, 1366×768, 1280×720, then the largest ≤1920 wide. Remove the 1024×768
   preference. Make sure the kernel back buffer sizing follows (tell G1 and G6).
7. **QEMU profiles** in `xtask run`:
   - `--net`: `-device virtio-net-pci,netdev=n0 -netdev user,id=n0,hostfwd=tcp::7777-:7777` (the MCP port).
   - `--e1000e`: same, with `-device e1000e`.
   - `--audio`: `-device intel-hda -device hda-duplex,audiodev=a0 -audiodev pipewire,id=a0` (fall back to `pa`, then
     `wav,path=build/out.wav` for headless or Docker).
   - `--offline`: no NIC.
   - Default for `run`: `--net --audio`, `-m 4G -smp 4`, KVM when `/dev/kvm` is writable.

### Phase 3: ship to the laptop
8. **GitHub Actions** (`.github/workflows/ci.yml`): on every push and PR, install the pinned toolchain, run `cargo xtask check`, run
   `cargo xtask test` under QEMU TCG (apt `qemu-system-x86 ovmf`), build `aion.img`, and upload it as an artifact. No secrets in CI.
9. `docs/run-on-laptop.md`: copy-paste commands to run `aion.img` on **Windows** (QEMU with `-accel whpx`, falling back to tcg) and
   **macOS** (Intel: `-accel hvf`; Apple Silicon: TCG is slow, so recommend running AION on the Linux box and pointing VoiceOS
   at `http://<linux-ip>:7777/mcp`). Include the port-7777 forward and how to flash USB.
10. Regression suite in Rust replacing Aunivra's Python checks (see `git show 239697f:scripts/check-boot.py`): exception
    fixtures, user-process fixtures, an invalid kernel ELF. Keep it fast; the main `test` stays under 60 s.

### Phase 4: real hardware and timing
11. Boot-time measurement (loader start to the first UI frame; target < 3 s on KVM). Try `aion.img` on a real 2015+ UEFI PC with
    Secure Boot disabled and document the results. Keep CI green; help others with build issues.

**Done when:** `cargo xtask check`, `cargo xtask test` and `cargo xtask run` work on this box, CI publishes `aion.img`, the laptop
doc works, and boot modules plus 1080p GOP are in use.
