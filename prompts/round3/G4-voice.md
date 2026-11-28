# Round 3: G4 VOICE (id g4-voice). Highest priority with G3.

Goal by 14:00: **on the owner's Windows PC, AION plays a chime through the Windows speakers and shows a live microphone level from the
Windows mic.** By 15:00: **saying "open notes" produces a final transcript offline.** All our own code: HDA driver, DSP and recognizer.

Devices: QEMU `-device intel-hda` (ICH6 HDA 8086:2668; `ich9-intel-hda` is 8086:293e) + `-device hda-duplex,audiodev=a0`
(a QEMU codec with one output and one input pin) on `-audiodev dsound,id=a0` on Windows (pipewire/pa on Linux). On real 2015+
PCs: Intel PCH HDA (8086:a170/9d70/a348/...) with Realtek ALC codecs. Windows needs Settings → Privacy → Microphone → "Let desktop
apps access your microphone" on, or capture is silent.

Hooks from the main agent (landing now; rebase often): `svc/audio.rs` and `svc/stt.rs` stubs (`pub fn create() -> Option<Box<dyn Service>>`),
heap, the event loop, then `crate::hal::get()` / `crate::pci::get()` (CORE-05/06). G1: IRQs (CORE-07) and `cpu::has_avx2()` (CORE-08).
**Until IRQs land, poll stream position (LPIB) from `Service::poll`.** Use a 4-entry BDL of 10 ms buffers.

Do these in order. Merge each one as soon as it's green:

1. **HDA controller + codec** (VOICE-05) in `crates/aion-audio/src/hda.rs` against `aion_hal::{Hal, Pci}` and an MMIO register mock
   for host tests: GCTL.CRST reset, wait for STATESTS codec bits, CORB/RIRB (256 entries, DMA), the immediate-command fallback (ICOI/ICII)
   if CORB stalls, verbs: GetParameter (vendor, node count, function group, widget caps, pin caps, conn list), a widget graph walk
   → **output path** (DAC → [mixer] → pin with output caps; prefer line-out/speaker/HP) and **input path** (pin with input caps
   (mic/line-in) → [selector] → ADC). Power states D0, amp gain/unmute (SetAmpGainMute), pin widget control, EAPD, connection
   select. Print `AION: HDA codec=1af4:0022 afg=1 out=dac:2,pin:3 in=adc:4,pin:5` (the IDs are examples).
2. **Streams**: output and input stream descriptors, 48 kHz 16-bit stereo format (0x0011), BDL in DMA memory with IOC, cyclic buffer
   length, stream tags, run bit, LPIB/DPLBASE position tracking. **Boot chime** through the output. Log `AION: AUDIO_READY`.
3. **`svc/audio.rs`** (VOICE-06): continuous capture → `aion_audio::dsp` resample 48k stereo → 16k mono → VAD →
   `Event::MicLevel(0..100)` at ~20 Hz and `Event::Utterance(pcm)`; `Event::Listening(Listening/Idle)` transitions; implement
   `aion_hal::AudioDevice` (play queue, volume through codec amp gain + software gain). Expose `pub fn set_volume(u8)` and
   `pub fn play_earcon(Earcon)` for G5's tools. Log `AION: MIC_LEVEL rms=..` once a second while sound is detected.
4. **Keyword STT that really works** (VOICE-04/07): for the demo vocabulary (aion, open, close, notes, files, clock, monitor,
   settings, volume, up, down, louder, quieter, mute, yes, no, cancel, stop, status, network, help), implement robust features
   (MFCC + deltas, CMN) and DTW against templates. **Templates:** add a recording mode. Say a word, then the template is written to
   serial as hex, and a `cargo test`-time tool turns those into `crates/aion-ml/src/templates.rs`, so the owner can record their
   own voice once on Windows. A fallback ships synthetic templates. `svc/stt.rs` publishes `Event::Transcript{is_final:true}`
   and logs `AION: STT engine=keywords text="open notes" score=..`.
5. **Optimize audio**: latency from end of speech to transcript < 400 ms; no glitches in playback (keep 3 buffers queued); CPU use
   when idle ≈0 (VAD gate); capture survives QEMU/dsound underruns (resync on LPIB jumps). Handle WHPX timing jitter.
6. **Whisper tiny.en** (VOICE-08) only after 1–5 are merged: converter + encoder/decoder, as in your original prompt, using
   `cpu::has_avx2()` and G1's SMP `parallel_for` if it exists.

Use `cargo xtask run` (G2; audio is on by default) or `tools/run.sh -- -audiodev pa,id=a0 -device intel-hda -device hda-duplex,audiodev=a0`
on Linux. Status: `status/g4-voice.md` with task IDs after every merge.
