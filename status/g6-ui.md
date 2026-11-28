# G6 UI — updated 12:02
Done: UI-01 merged (`9e9cb1d`); UI-02 font atlas generation and text draw; UI-03 PNG snapshots generated in `build/ui-snapshots/`; UI-04 orb/transcript/card/toast/status visuals; UI-08 app surface stubs and open/close/screen-description API.
Doing: UI-02 text wrap/alignment and UI-08 app content.
Next: UI-05/06 integration when G1's services/input/graphics hooks land; UI-07 when G5's `UiCommand` ABI event lands.
Blocked/Needs: UI-05 needs G1 `graphics::back_buffer() -> (&mut [u32], w, h, stride)` and UI service stub; as specified by TASKS.md G5 should publish `Event::UiCommand(..)` for UI-07. I will handle these when available.
Merged to main: UI-01 `9e9cb1d`; atlas/snapshot `ee26408`; UI scene text `3c7b446`; toast `fd8a21a`.
