# G5 AGENT — updated 2026-11-28
Done: Added shared `aion_abi::json` Value parser/stringifier and `ToolRegistry` with required/type/enum schema checks; `cargo test -p aion-abi` passes (3 tests).
Doing: Phase 1 contracts; expanding offline intent engine next.
Next: Implement intent grammar and host tests, then MCP JSON-RPC lifecycle.
Blocked/Needs: Shared JSON is available at `aion_abi::json::{parse,stringify,Value}`. G3: please share intended HTTP handler/request interfaces when available; registry currently follows existing `ToolHost` signature.
Merged to main: not yet.
