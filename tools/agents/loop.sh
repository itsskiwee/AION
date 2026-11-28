#!/usr/bin/env bash
# Keep one Codex agent session working: resume it with a continue prompt every
# time its turn ends, until STOP exists or the iteration cap is reached.
#
#   tools/agents/loop.sh <agent-id> <codex-session-uuid> [max-iterations]
#
# Env: AION_AGENT_SANDBOX=workspace-write (default) | bypass
#      (bypass = --dangerously-bypass-approvals-and-sandbox, needed if the
#      sandbox blocks Docker/QEMU; only on a machine you trust)
# Logs: build/agents/<id>.log (full), build/agents/<id>.last (last message).
# Stop all loops: touch build/agents/STOP
set -uo pipefail
cd "$(dirname "$0")/../.."
id=$1 session=$2 max=${3:-200}
mkdir -p build/agents
log=build/agents/$id.log last=build/agents/$id.last

if [[ ${AION_AGENT_SANDBOX:-workspace-write} == bypass ]]; then
    mode=(--dangerously-bypass-approvals-and-sandbox)
else
    mode=(-s workspace-write -c sandbox_workspace_write.network_access=true)
fi

prompt="Continue as agent $id. This is an automatic continuation: your previous turn ended, and you will be resumed again \
as soon as this one ends, so spend the whole turn on real work. Work in .worktrees/$id. Rebase on main, read TASKS.md \
and status/$id.md, take your next unblocked task (P0 first), implement it with host tests, run fmt/test/clippy plus the \
kernel release build, commit, and merge to main with git -C $PWD merge --ff-only agent/$id (rebase and retry if it fails). \
Then update status/$id.md (task IDs done/doing/next/needs), commit and merge it too. Do not end this turn until you have \
merged at least one completed task or a real fix. If you are blocked on another agent, build against a mock and do your \
next task instead. If every P0, P1 and P2 task you own is merged, write ALL_TASKS_DONE on the first line of status/$id.md."

for ((i = 1; i <= max; i++)); do
    [[ -e build/agents/STOP ]] && { echo "[$id] STOP file found" | tee -a "$log"; exit 0; }
    if head -1 ".worktrees/$id/status/$id.md" 2>/dev/null | grep -q ALL_TASKS_DONE; then
        echo "[$id] all tasks done" | tee -a "$log"; exit 0
    fi
    echo "===== [$id] iteration $i $(date +%H:%M:%S)" | tee -a "$log"
    if codex exec resume "${mode[@]}" -o "$last" "$session" "$prompt" >>"$log" 2>&1; then
        sleep 5
    else
        echo "[$id] codex exited $? (rate limit or error), backing off 90s" | tee -a "$log"
        sleep 90
    fi
    echo "[$id] $(tr '\n' ' ' < "$last" 2>/dev/null | cut -c1-200)"
done
