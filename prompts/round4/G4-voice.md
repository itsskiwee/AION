# Round 4: G4 VOICE (id g4-voice). Make voice visible and usable in the first UI

Spec: `docs/ui-spec.md`. G6 is rebuilding the UI as a text-cell screen whose status bar shows `MIC: [▓▓▓░░░]` and whose
command line shows `[ IDLE ]` / `[ LISTENING ]` / `[ THINKING ]`. Your job: those are driven by real audio, and the offline
voice loop works without the serial-hex template workflow.

Work only in `.worktrees/g4-voice`. Rebase on main first.

Steps, in order. Merge each one as soon as it's green:

1. **Clean event stream:** `Event::MicLevel` at about 10 Hz, only when the value changes by ≥ 3 (so the UI redraws rarely), with 0 when
   capture isn't running. `Event::Listening(Listening)` when VAD opens, `Thinking` when the utterance goes to STT, `Idle` when the
   transcript (or nothing) comes back. Publish `Event::Status { key: "audio", value: "HDA 8086:2668 out+in" | "no device" }` once
   at start (G5 is adding `Event::Status` to `aion-abi`; if it isn't merged yet, add it yourself as specified in
   `prompts/round4/G5-agent.md` step 1), and `("stt", "keywords 12 templates, last 180 ms")` after each recognition.
2. **On-screen voice training** (replaces the serial-hex workflow for the owner on Windows): a palette command `train` (handled in
   `svc/stt.rs` via `Event::PaletteText`) walks through the demo vocabulary one word at a time. For each word, publish
   `Event::Notify { title: "Training", body: "Say: OPEN (1/12)" }`, capture the next utterance, store it as a template, publish
   "Saved OPEN". `train <word>` records just one word. Keep templates in memory, **and** print the serial hex (as now) so they can be
   baked in later. Publish `Status("stt", "keywords N templates")`.
3. **Offline command loop end to end:** utterance → keywords → `Transcript{is_final:true}` with a phrase, e.g. "open notes",
   "volume up", "aion status", "yes"/"no" (for the confirm dialog). G5's intent engine turns it into a tool call, and the
   activity log shows it. Wake word: when "aion" is spotted, publish `Listening` and treat the next utterance as the command.
4. **Earcons on UI events:** a short tick on `Listening`, a success tone on `ToolFinished{ok:true}`, an error tone on
   `ok:false`, and a two-tone on `Card::Confirm`. Expose `pub fn play_earcon(Earcon)` for G5's `speak`.
5. **Windows readiness:** document in `status/g4-voice.md` the exact checks the owner does on Windows (`AUDIO_READY`, the chime heard,
   the MIC meter moving, `train`, then saying "open notes"). Add `-audiodev dsound,id=a0,in.voices=1,out.voices=1` tuning notes if
   needed. Then continue VOICE-08 (Whisper) only if steps 1–4 are merged.

Status: `status/g4-voice.md` with step numbers after every merge.
