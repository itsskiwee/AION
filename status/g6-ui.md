# G6 UI — updated 12:02
Done: UI-01 merged (`9e9cb1d`); UI-02 font atlas generation and text draw; UI-03 PNG snapshots generated in `build/ui-snapshots/`; partial UI-04 orb/transcript/card/toast/status visuals.
Doing: UI-02 text wrap/alignment and UI-04 widget polish.
Next: Complete pointer/palette UI-06 and UI-07 when ABI event variant lands; then integrate UI service.
Blocked/Needs: UI-05 needs G1 `graphics::back_buffer() -> (&mut [u32], w, h, stride)` and UI service stub; as specified by TASKS.md G5 should publish `Event::UiCommand(..)` for UI-07. I will handle that event when available.
Merged to main: UI-01 `9e9cb1d`; atlas/snapshot `ee26408`; UI scene text `3c7b446`.
