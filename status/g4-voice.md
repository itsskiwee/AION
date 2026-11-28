# G4 VOICE — updated 12:20
Done: VOICE-01: host tests added for DSP, tensor decode/matmul/layer norm, and template matching; clippy clean. VOICE-02: initial stereo downmix, windowed-sinc 48k/16k resampler, energy/ZCR VAD with 300 ms pre-roll and 500 ms hangover, procedural earcons, soft clip mixer. Partial VOICE-03: scalar matmul, layer norm, GELU, f16 and q8_0 decode. Partial VOICE-04: MFCC-style features and DTW; basic no-template fallback included (currently maps voiced input to `open`, not a useful command recognizer).
Doing: VOICE-03/04 improvements; prioritize hardware and service integration after merge.
Next: HDA register model/driver and Whisper log-mel + tensor ops.
Blocked/Needs: G1: `crates/kernel/src/svc/audio.rs` and `svc/stt.rs` stubs, service constructor signatures/access to HAL/event bus; requested scope is owned by G1 but files are not present in this checkout. G1: HAL DMA/MMIO/PCI access contract ready for HDA integration. G2: boot module model fetching/converter hook for Whisper weights.
Merged to main: pending.
