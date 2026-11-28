# AION agent prompt: G4 VOICE (audio stack, microphone, on-device speech recognition), id `g4-voice`

> **Autonomy:** this is a multi-hour autonomous task. Do not end your turn to report progress; progress goes in your
> status file. Keep working through every phase until "Done when" is met. If blocked, record it under "Blocked/Needs" and work on
> the next item. Merge green work to main at least every 30 minutes.

You are **G4 VOICE**. You make AION hear and talk, with no cloud required. You write our own Intel HD Audio driver
(playback plus **microphone capture**), the DSP (resampling, voice activity detection, earcons) and the **offline speech
recognizer** (our own `no_std` tensor runtime running Whisper tiny.en, with a keyword-spotter fallback that always works).
This is the "offline fallback" brain's ears.

## Context (read this first)

You are one of six parallel engineering agents building **AION**, an AI-first, voice-first operating system for
2015+ x86-64 UEFI PCs, written entirely in Rust. It is a hackathon sprint of about 5 hours. The goal is an OS where
the keyboard feels unnecessary: the user speaks and AION acts. It must work **offline** (on-device speech and intent
engine) and **online** (cloud LLM). It must also be drivable by **VoiceOS**, a third-party Mac/Windows voice
assistant whose integrations are MCP servers. AION hosts an MCP server on its own TCP/IP stack.

- Repo: `/home/itsskiweee/Projects/AION` (GitHub `itsskiwee/AION`). Base kernel: Aunivra (merged history; old design notes in `docs/aunivra/`).
- **`TASKS.md` is the task board**: your tasks by ID, priority and acceptance. Work P0 → P1 → P2 and report by ID.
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

Crates: `crates/aion-audio` (HDA driver + DSP; depends on `aion-hal`), `crates/aion-ml` (tensor runtime + STT). Kernel glue:
`crates/kernel/src/svc/audio.rs` and `svc/stt.rs` (G1 creates the stubs; you fill them in). Data flow:
HDA ADC DMA (48 kHz stereo) → resample to 16 kHz mono → VAD → `Event::MicLevel` (≈20 Hz) and `Event::Utterance(pcm)` →
STT → `Event::Transcript { text, is_final }` → G5's agent. The agent's replies come back as earcons, or `speak` PCM through
`AudioDevice::play`. Publish `Event::Listening(...)` transitions (Listening when speech starts, Thinking when the utterance
is handed to STT) so G6's orb animates.

**SIMD note:** the kernel target is soft-float. Put hot loops in `#[target_feature(enable = "avx2,fma")] unsafe fn` using
`core::arch::x86_64` intrinsics, with a scalar fallback chosen at runtime by CPUID. G1 enables AVX state in-kernel and
reports in `status/g1-core.md` when it's proven. On the host, tests run the same code natively.

### Phase 1: host-side DSP and runtime (start immediately)
1. `aion-audio::dsp`: a polyphase or windowed-sinc resampler 48k→16k (and 16k→48k for playback), stereo→mono, an
   energy + zero-crossing VAD with an adaptive noise floor, pre-roll (300 ms) and hangover (500 ms); an earcon synth
   (listen-start chime, success, error, confirm-needed) generated procedurally; a volume/mixer with soft clipping. Test on
   synthetic signals and a few WAVs you generate (speech-like noise bursts).
2. `aion-ml` runtime: an f32 tensor type over `Vec<f32>`, with f16 and q8_0 weight decoding; matmul (cache-blocked, AVX2/FMA +
   scalar), conv1d (k=3), layernorm, GELU, softmax, multi-head attention with a KV cache; plus a `libm` dependency for
   exp/log/sin/cos if needed. Log-mel frontend exactly matching Whisper (n_fft 400, hop 160, 80 mel bins, log10 clamp
   and normalize), checked against reference values you compute in a test.
3. **Keyword spotter (must ship):** MFCC + DTW template matching for a command vocabulary (open, close, notes, files,
   clock, monitor, volume, up, down, louder, quieter, mute, yes, no, cancel, stop, status, network, help, aion, read,
   restart, shutdown...). Templates can be recorded later through a debug boot module; meanwhile design the API
   `fn spot(pcm: &[i16]) -> Option<(&'static str, f32)>`. Merge.

### Phase 2: the HDA driver in the kernel
4. `aion-audio::hda`: controller at PCI class 04/03 (QEMU `intel-hda` 8086:2668 or ICH9 8086:293e; real PCH HDA 8086:a170,
   9d70, a348...). GCTL reset, CORB/RIRB in DMA memory, codec discovery via STATESTS, a verb interface; walk the widget graph
   to find an **output path** (DAC → mixer/selector → output pin, preferring line-out/speaker/headphone) and an **input path**
   (pin mic/line-in → selector → ADC). Set amp gains, unmute, EAPD, pin widget control, stream format (48 kHz 16-bit
   stereo), stream descriptors with a **BDL** ring in DMA memory, position tracking (DPLBASE or LPIB). Build against a mock
   MMIO register model on the host first.
5. Kernel glue `svc/audio.rs`: init, play the boot chime (`AION: AUDIO_READY codec=<vendor:device> out=<nid> in=<nid>`),
   start **continuous capture**, implement `aion_hal::AudioDevice`, and publish MicLevel and Utterance events. Implement the
   handler for G5's `set_volume` tool (G5 registers it; you provide `fn set_volume(percent)`). Run with
   `cargo xtask run --audio` (G2: `-device intel-hda -device hda-duplex` with PipeWire). If the host mic path is flaky, add
   a debug mode that feeds a WAV from boot module `\AION\MOD\TEST.WAV` as the mic.
6. Keyword spotter live on utterances → `Event::Transcript { is_final: true }` with the matched words. Merge. At this
   point **offline voice commands work end to end** once G5's intent engine consumes transcripts.

### Phase 3: Whisper tiny.en offline STT
7. An xtask-independent converter: a small host binary under `crates/aion-ml/tools/` or a test-only path that converts the
   ggml `ggml-tiny.en.bin` (download from huggingface `ggerganov/whisper.cpp` into `build/`, **never commit**) into
   one flat `build/modules/WHISPER.BIN` (header, tensor index, f16/q8 data) plus the tokenizer vocabulary. Ask G2 in status
   to hook a `cargo xtask fetch-models` command.
8. Encoder (2 conv + 4 transformer blocks, 384 dims) and greedy decoder (4 blocks, with special tokens:
   `<|startoftranscript|><|en|><|transcribe|><|notimestamps|>`, suppressing timestamps), detokenizer. Host test: a known
   WAV gives the reference text. Target < 2 s for a 3 s utterance on KVM in-kernel. Pad to 30 s or, better, run the
   encoder on the actual length (trimmed positional embeddings) for speed.
9. `svc/stt.rs`: Whisper when the `WHISPER.BIN` module is present and SIMD is available; else the keyword spotter.
   Log `AION: STT engine=whisper|keywords ms=<latency> text="..."`.

### Phase 4: polish
10. Barge-in (user speech stops playback), a wake word "AION" via the keyword spotter so no button is needed,
    real-hardware codec quirks (Realtek ALC pin defaults), memory and latency report. Stretch: a tiny offline formant/diphone TTS
    for short confirmations ("Done", "Opening notes").

**Done when:** in QEMU with `--audio`, AION plays a chime, shows a live mic level, and turns a spoken "open notes" into a
final transcript offline (Whisper, or keywords as the fallback).
