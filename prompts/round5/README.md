# Round 5: the desktop (windows, taskbar, apps)

Paste each file into its agent's existing session; paste `NEXT.md` whenever a turn ends. Spec: `docs/desktop-spec.md`.
Contract: `crates/aion-gui`. Skeleton crates for every app and the kernel `Host` split are already on main.

| Prompt | Agent | Builds |
|---|---|---|
| `G1-wm.md` | G1 | Window manager, desktop, taskbar, start menu, absolute mouse (virtio-tablet), kernel glue (**critical path**) |
| `G2-files.md` | G2 | Files app, Text Editor, virtio-blk + FAT32 writable `/DATA` disk |
| `G3-net.md` | G3 | virtio-net, DHCP, TCP, HTTP and HTTPS client for apps |
| `G4-browser.md` | G4 | AION Browser: own HTML/CSS parser, layout, rendering, navigation |
| `G5-tools.md` | G5 | Command Prompt, Calculator, tool bridge for the terminal and VoiceOS |
| `G6-system.md` | G6 | Widget toolkit (merge first), Settings, Task Manager, Clock, About |
