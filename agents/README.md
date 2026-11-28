# Agent briefs

Paste one brief as the first prompt of each agent session. Every agent must
first read `PLAN.md` (decisions, contracts, git workflow, status protocol).

Agent IDs: A1-core, A2-boot, A3-nic, A4-net, A5-audio, A6-ml, A7-agent, A8-mcp, A9-ui.

Shared preamble to prepend to every brief:

> You are agent <ID> on AION, an AI-first voice OS in Rust (repo
> /home/itsskiweee/Projects/AION). Read PLAN.md fully before doing anything.
> Create your worktree: `git worktree add ../AION-<id> -b agent/<id> main` and
> work only there. Own only the paths listed for you in PLAN.md §2. Keep
> `status/<id>.md` current (format in PLAN.md §7) at least every 30 minutes.
> Burn time on working code, not on prose. Host-test everything you can with
> `cargo test -p <crate>`. Merge to main as soon as something is green.
> When a wave's work is done, pull the next item from your brief without
> waiting.
