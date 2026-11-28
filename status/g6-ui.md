# G6 UI status — Round 5

## Done
- Rebased `agent/g6-ui` onto current `main` before starting.
- Added shared `Label`, `Checkbox`, `RadioGroup`, `Slider`, `ListView`, `ScrollBar`, `TabBar`, `GroupBox`, `MenuBar`, and `MessageBox` controls while preserving `Button` and `TextField` constructors and behavior.
- Added widget input result enums and a combined UI snapshot/interactions test.
- Merged shared widgets into `main` as `983c817` after `cargo xtask check` passed.
- Implemented Settings tabs for display color, sound, network, time, VoiceOS, system information and confirmed power actions.
- Implemented Task Manager applications and performance views, Clock hands/digital time and About system summary.
- Added snapshots for all apps and a separate Task Manager performance view.
- Merged system apps and widget refinements into `main` as `9198890` after the rebased `cargo xtask check` passed.
- Follow-up visual review clipped ListView cells to their columns and added a representative Task Manager applications snapshot.
- Merged the final ListView spacing refinement into `main` as `899169b` after focused snapshot tests and `cargo xtask check` passed.

## Doing
- Nothing.

## Next
- Activity remains a stretch item and is not implemented in this pass.

## Needs
- G1: provide VoiceOS/COM2 bridge status through `Host::setting("voiceos.status")`; Settings reads this key but the current kernel host does not populate it.
- G1: expose the current date (or a date string) through `SystemInfo`; Clock can currently show time but only displays “Date unavailable”.
- G5: wire `desktop::tools::call_tool` to the shared tool registry; Settings calls `speak` for the test chime, but the current kernel stub returns “tools are not wired”.

## Snapshots
- `build/ui-snapshots/widgets.png`
- `build/ui-snapshots/settings.png`
- `build/ui-snapshots/taskmgr.png`
- `build/ui-snapshots/clock.png`
- `build/ui-snapshots/about.png`
- `build/ui-snapshots/taskmgr-performance.png`
