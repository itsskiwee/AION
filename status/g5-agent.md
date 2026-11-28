# G5 AGENT — updated 2026-11-28
Done: Added shared `aion_abi::json` Value parser/stringifier and `ToolRegistry` with required/type/enum schema checks; added initial offline intent parser (notes, IP, volume, file, note, power, mute, built-in apps). `cargo test -p aion-abi -p aion-agent` passes (5 tests).
Doing: Phase 1 offline intent grammar; fuzzy matching and broader phrase coverage remain.
Next: Expand host phrase coverage, then MCP JSON-RPC lifecycle.
Blocked/Needs: Shared JSON is available at `aion_abi::json::{parse,stringify,Value}`. G3: please share intended HTTP handler/request interfaces when available; registry currently follows existing `ToolHost` signature.
Merged to main: not yet.
