# A5 AUDIO: audio + microphone stack (our own)

**Owns:** `crates/aion-audio/`, `crates/kernel/src/svc/audio.rs`.
Target: Intel HD Audio (class 04/03). In QEMU, `intel-hda` + `hda-duplex` (output + line-in/mic); on real 2015+ PCs, Intel PCH HDA with Realtek codecs.

## Wave 1
HDA controller: reset, CORB/RIRB, codec discovery, widget graph walk (find DAC→pin output path, ADC←pin input path),
stream descriptors with BDL in DMA memory. Build against a mock MMIO HAL on the host. DSP on the host: 48 kHz stereo →
16 kHz mono resampler, energy+ZCR VAD with hangover, a simple earcon synth (listen-start, done, error tones), a volume
mixer. Unit tests on WAV files.

## Wave 2
In-kernel: play an earcon at boot (`AION: AUDIO_READY codec=..`), start continuous mic capture into a ring buffer,
implement `aion_hal::AudioDevice`, report mic RMS level as an event (A9 draws the meter). Implement the `set_volume` tool.

## Wave 3
VAD-segmented utterances handed to A6 (`Utterance { pcm: Vec<i16> }`), with barge-in (stop playback when the user
speaks). The `speak` tool plays TTS PCM if A7 obtains it online; offline plays earcons and the UI shows text.

## Wave 4
Real-hardware codec quirks (pin config defaults, EAPD/amp enable). Stretch: a tiny offline formant TTS for short
confirmations.
