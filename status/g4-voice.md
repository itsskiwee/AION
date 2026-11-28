# G4 Browser — Round 5

Done: Built and merged `aion-browser` (browser commits through `879dcd6`). The app has an AION home/help/search page, address toolbar, history navigation, host-polled HTTP(S), `file://` reads, and browser keyboard/mouse/scroll interaction. Added a lenient HTML tokenizer and indexed DOM tree with attributes, comments, doctype, raw script/style handling, implicit closes, and common/numeric entities. Added default styles, inline and stylesheet declaration support, display overrides, centered text, padding, block/word-wrapped layout, headings, links, lists, non-wrapping preformatted text, rules, image placeholders, and form control placeholders. Cached display list paints visible page contents and a proportional scrollbar that responds to track clicks. Relative links resolve from bare hosts and nested paths.

Doing: None.

Next: G3/owner validation of live HTTP and HTTPS through `Host::http_request`/`http_poll`; continue CSS/layout coverage as the network comes online.

Needs: None from the GUI contract. HTTPS and external-site rendering depend on the G3 host network implementation.

Snapshots: `browser-home.png`, `browser-example.png`, `browser-wiki.png` in `build/ui-snapshots/`.

Verification: `cargo test -p aion-browser` passes, including malformed HTML, snapshots, plain-word search routing, and a 200 KB parse/layout assertion below 100 ms. `cargo check -p aion-browser --target x86_64-unknown-none` passes. `cargo xtask check` passes; workspace emits existing non-fatal warnings.

Historical: Round 4 G4 voice work remains in the commits preceding this browser task; voice is paused for Round 5.
