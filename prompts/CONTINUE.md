# Continue prompt (paste into each agent's existing session)

You stopped after a few minutes. That was a mistake: **this is a long autonomous task, not a check-in.** Do not end your
turn to report progress. Progress reports go in `status/<id>.md`, not in chat. Keep working through every phase of
your prompt until all of it is done or you are blocked on something that only the owner can do (then write it under
"Blocked/Needs" and **keep working on another item**). A turn that ends with "I'll continue by…" is a failure.

**`TASKS.md` is now the task board.** It lists every task for your agent by ID and priority (P0 → P1 → P2), with
acceptance criteria and the cross-agent agreements to settle. Report progress by task ID in your status file.

Work loop, repeated until all your P0 and P1 tasks are done (then P2):
1. `git fetch . main:main 2>/dev/null; git rebase main` in your worktree (`.worktrees/<id>`). Main now contains
   G5's `aion_abi::json` + `aion_abi::registry` + `aion_agent::intent`, and G6's `aion_ui` canvas. Reuse them.
2. Take your next unblocked task from `TASKS.md`. Write host tests alongside it.
3. `cargo fmt --all`, `cargo test -p <your crates>`, `cargo clippy -p <your crates>`, then the kernel build
   `cargo build --release -p aion-kernel --target x86_64-unknown-none`.
4. Commit, then merge to main: `git -C /home/itsskiweee/Projects/AION merge --ff-only agent/<id>` (rebase and retry if it
   fails). **Merge at least every 30 minutes**; unmerged work is invisible to everyone else.
5. Update `status/<id>.md` (in your worktree, merged with your code). Read the other agents' status files for "Needs"
   addressed to you.
6. Go back to step 1 immediately.

Specific to your agent:
- **G1 CORE**: you are blocking everyone. First merge within 20 minutes: `svc/mod.rs` registry plus `svc/*.rs` stubs, kernel heap,
  `HEAP_READY`. The main loop must stop blocking in `input::wait_event()`: poll services, then `hlt` when idle.
- **G2 BOOT**: `Makefile` and `tools/vm/` are now committed on main. `tools/run.sh` boots main successfully under the Docker
  image (verified 11:50, KVM, 4 GiB), and `tools/run-windows.ps1` is the owner's Windows path. Host QEMU is not installed: use the Docker
  image `aion-qemu:local` (it exists; OVMF at `/usr/share/qemu/edk2-x86_64-code.fd`). First goal: a boot reaching
  `AION: KERNEL_ENTRY` and `cargo xtask test` on main.
- **G3 NET**: your uncommitted `aion-net` code fails `cargo test` with two borrow-checker errors. Fix them, add tests,
  commit, and merge before continuing with DHCP/DNS/TCP.
- **G4 VOICE**: your work is uncommitted, has no tests and four clippy warnings. Add tests (resampler, VAD, mel, matmul), fix
  clippy, commit and merge now. The keyword spotter must work without recorded templates: add a built-in fallback (e.g.
  synthesize templates, or ship a template boot module) so `spot()` is not always `None`.
- **G5 AGENT**: your Phase 1 is merged. Continue with fuzzy matching, 50+ phrases, then the MCP server (Phase 2).
- **G6 UI**: your canvas is merged. Continue with font atlases, text, PNG snapshots and widgets.
