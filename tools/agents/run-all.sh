#!/usr/bin/env bash
# Start one loop per agent from tools/agents/sessions.local (gitignored), one
# "<agent-id> <codex-session-uuid>" pair per line. Close the interactive Codex
# windows for these sessions first, so two clients don't drive one session.
#   tools/agents/run-all.sh        start all loops in the background
#   touch build/agents/STOP        stop them after their current turn
#   tail -f build/agents/*.log     watch
set -euo pipefail
cd "$(dirname "$0")/../.."
rm -f build/agents/STOP
mkdir -p build/agents
while read -r id session; do
    [[ -z ${id:-} || $id == \#* ]] && continue
    nohup tools/agents/loop.sh "$id" "$session" > "build/agents/$id.loop" 2>&1 &
    echo "started $id (pid $!)"
done < tools/agents/sessions.local
