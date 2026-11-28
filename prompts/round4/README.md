# Round 4: the first graphical interface (G1, G4, G5, G6). G2 and G3 continue Round 3.

Spec: **`docs/ui-spec.md`**. A hand-built, text-cell interface: 8×16 bitmap font, 16 VGA colours, CP437 boxes, an
inverted-cell mouse cursor. Bare minimum that runs; nothing "pretty". The current orb/gradient/TrueType UI gets replaced.

Paste each file into its existing session; paste `NEXT.md` whenever a turn ends.

**Rule everyone broke in Round 3. Fix it now:** work **only** in your own worktree
`/home/itsskiweee/Projects/AION/.worktrees/<id>`. Never edit files in `/home/itsskiweee/Projects/AION` itself; that is the
integration checkout. Merge with `git -C /home/itsskiweee/Projects/AION merge --ff-only agent/<id>` after rebasing on main. If
you have uncommitted work sitting in the main checkout, move it into your worktree, commit it there, and restore the main
checkout's copy of those files (`git -C /home/itsskiweee/Projects/AION checkout -- <your files>`, and delete your untracked files
there). Touch only your own files.

| Agent | Round 4 job |
|---|---|
| G6 | Rebuild `aion-ui` as the text-cell UI in the spec, and `svc/ui.rs` to render it |
| G1 | Graphics plumbing: 1080p GOP (taken over from G2), write-combining framebuffer, a virtio-tablet absolute pointer, F-keys, panic screen hookup |
| G5 | Feed the UI: activity log, status-bar fields, confirm-dialog execution, app commands, `get_screen`, palette commands |
| G4 | Voice in the UI: listening states, mic meter feed, on-screen voice-template training, offline command loop |
