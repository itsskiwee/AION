# G6 UI — updated 12:02
Done: UI-01 merged (`9e9cb1d`). Started UI-02: bundled IBM Plex Sans OFL font, build-time 15/20/28/56 px coverage atlas generation via fontdue, and Canvas text blitting. `cargo test -p aion-ui` passes (2 tests).
Doing: UI-02 text layout and style weights; UI-03 PNG snapshots; UI-04 complete widgets.
Next: Add wrap/ellipsis/alignment and snapshot encoder/tests, finish scene labels/transcript/card content.
Blocked/Needs: UI-05 needs G1 `graphics::back_buffer() -> (&mut [u32], w, h, stride)` and UI service stub; as specified by TASKS.md G5 should publish `Event::UiCommand(..)` for UI-07. I will handle that event when available.
Merged to main: UI-01 `9e9cb1d`; in-progress changes not yet merged.
