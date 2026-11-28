# Agent prompts

Six agents, one prompt each. Paste the **whole file** as the agent's first message, with the working directory
`/home/itsskiweee/Projects/AION`. Start G1 first: its first merge (services loop + heap) lands within ~25 minutes, but
nobody is blocked meanwhile, since every crate and contract already exists on main.

| File | Agent | Status file |
|---|---|---|
| `G1-core.md` | Kernel foundations (critical path) | `status/g1-core.md` |
| `G2-boot.md` | Build, loader, test harness, CI, laptop runs | `status/g2-boot.md` |
| `G3-net.md` | NIC drivers + own TCP/IP/HTTP | `status/g3-net.md` |
| `G4-voice.md` | HDA audio, mic, DSP, offline STT | `status/g4-voice.md` |
| `G5-agent.md` | Tool Registry, intents, online LLM, VoiceOS MCP | `status/g5-agent.md` |
| `G6-ui.md` | Voice-first compositor and apps | `status/g6-ui.md` |

If an agent stops early, paste `CONTINUE.md` into its existing session.
