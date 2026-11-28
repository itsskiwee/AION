# G6 UI — updated 14:20
Done: Added ARGB canvas primitives (clipping, alpha blending, rounded rectangles, circles, radial glow, image blit), event-backed UI state and an initial animated orb/status/card scene. `cargo test -p aion-ui` passes (2 tests).
Doing: Phase 1 renderer and widgets.
Next: Font atlas/text rasterization and PNG snapshots, then finish transcript/cards/status rendering.
Blocked/Needs: No immediate contract change. Phase 2 needs G1's `svc/ui.rs` stub and coordination for `graphics.rs`/`shell.rs`; UI tool command API needs G5 agreement.
Merged to main:
