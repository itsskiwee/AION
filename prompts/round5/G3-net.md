# Round 5: G3 (id g3-net). Networking for apps: the browser depends on you

The Browser (G4) and the terminal's `curl` (G5) call `Host::http_request` / `http_poll`, implemented in
`crates/kernel/src/desktop/net.rs`. **Today nothing below that exists in the kernel:** `svc/net.rs` is a stub, there's no NIC
driver and no TCP. Your host-tested ARP/DHCP/DNS/HTTP-parser groundwork is in `crates/aion-net`. Make the real thing work in QEMU on
Windows: user-mode networking, 10.0.2.15/24, gateway 10.0.2.2, DNS 10.0.2.3.

## Context (read before coding)

AION is our AI-first x86-64 OS in Rust (repo `/home/itsskiweee/Projects/AION`, GitHub `itsskiwee/AION`). It boots in
QEMU+OVMF (the owner runs it on Windows with WHPX). The base program is done and validated: kernel (heap, PCI, HAL,
services loop, IRQs, SIMD), HDA audio, the COM2 MCP link to VoiceOS, and a text-mode UI. **Round 5 builds a real desktop**:
overlapping movable windows, a taskbar and start menu, and apps: Command Prompt, Calculator, a Browser written from scratch
in Rust, Files, Text Editor, Settings, Task Manager and Clock. Function first, classic 1990s look; no polish work.

Read these first:
* `docs/desktop-spec.md`: the layout, look, architecture and owners.
* `crates/aion-gui/src/lib.rs`: **the contract** (`App`, `AppEvent`, `Host`, `Painter`, `Surface`, `AppInfo`, `MockHost`,
  `png::encode`, `widgets`). Don't change `App`/`AppEvent`/existing `Host` signatures; adding `Host` methods **with
  default bodies** is fine (tell everyone in your status file).
* `crates/kernel/src/desktop/mod.rs`: the kernel's `Host` implementation, one file per owner (`fs.rs` G2, `net.rs` G3,
  `tools.rs` G5, `mod.rs` G1).

Facts:
* Library crates are `#![cfg_attr(not(test), no_std)]` + `alloc` and **host-tested**: `cargo test -p <crate>`. Write PNG
  snapshots in tests: `std::fs::create_dir_all("../../build/ui-snapshots").ok();
  std::fs::write("../../build/ui-snapshots/<name>.png", aion_gui::png::encode(&surface))`.
* The kernel target is soft-float (`x86_64-unknown-none`): f64 math works (software float) but is slow in hot loops; fine
  for a calculator, avoid it in per-pixel loops.
* Build/boot: `cargo build --release -p aion-kernel --target x86_64-unknown-none`; `cargo xtask run` (GUI) or
  `cargo xtask test` (headless boot assertions); `cargo xtask check` before merging (fmt + clippy + tests + builds).
* Serial log lines are `AION: <SUBSYS>_<EVENT> key=value`.

## Rules (all six agents)

1. Work **only** in your worktree `/home/itsskiweee/Projects/AION/.worktrees/<id>` (create or refresh it:
   `git -C /home/itsskiweee/Projects/AION worktree add .worktrees/<id> -b agent/<id> main` if missing; otherwise
   `git rebase main`). **Never edit files in `/home/itsskiweee/Projects/AION` itself.**
2. Edit only the files you own (table in `docs/desktop-spec.md`). Need something elsewhere? Write the exact request under
   "Needs" in `status/<id>.md` and keep going with `MockHost`.
3. Merge small and often, never red: rebase on main, `cargo xtask check`, then
   `git -C /home/itsskiweee/Projects/AION merge --ff-only agent/<id>` (rebase and retry if it fails). The owner pushes.
4. Update `status/<id>.md` after every merge: done, doing, next, needs, and snapshot file names.
5. Don't end your turn after a summary; keep going to the next step until the whole prompt is done. If blocked, record it
   and take the next step.
6. No panics on bad input (malformed HTML, huge files, odd keys); `unsafe` only in kernel glue, each with a `// SAFETY:` comment.

## Your job, in order (merge after each)

1. **virtio-net driver** (`crates/aion-nic`): PCI 1af4:1000 (transitional, what QEMU q35 shows) and 1af4:1041 (modern). Use
   the modern capability path (common/notify/device cfg via PCI caps; transitional devices expose these too), negotiate
   VERSION_1 + MAC, set up RX/TX virtqueues in `Hal::dma_alloc` memory with 12-byte `virtio_net_hdr`, pre-post 128 RX buffers,
   reclaim TX. Implement `aion_hal::NetDevice`. Host-test ring logic with a mock HAL.
2. **`svc/net.rs`:** find the NIC, run DHCP, publish `Event::Net` and `Event::Status{key:"net"}`, log `AION: NIC_READY`
   and `AION: NET_DHCP_LEASE ip=..`. Poll the NIC every service pass (IRQs optional). `desktop/net.rs::status()` returns
   the IP.
3. **TCP** (client is what matters now): connect, send, receive, retransmit, FIN/RST, window, timers. Loopback host tests with
   loss.
4. **HTTP/1.1 client + `desktop/net.rs`:** `http_request(method, url, headers, body)` parses the URL, resolves DNS, opens
   TCP, and sends the request (Host, User-Agent `AION/0.1`, Connection: close, Accept-Encoding: identity). A request table
   is progressed from the network service's poll. `http_poll` returns Pending/Done/Failed. Handle Content-Length,
   chunked encoding and EOF-terminated bodies; follow up to 5 redirects (absolute and relative `Location`); cap bodies at 4 MiB;
   time out after 15 s. **Test now with plain http:// sites** (e.g. `http://example.com`, `http://neverssl.com`,
   `http://info.cern.ch`). Log `AION: HTTP_DONE status=.. bytes=.. url=..`.
5. **HTTPS:** TLS 1.3 client with `embedded-tls` (+ RustCrypto, RDRAND entropy via `hal.random_u64`) over your TCP stream
   (blocking-style adapter driven from poll, or its async API polled). SNI required. Certificate verification is limited
   in no_std; document the gap honestly in `status/g3-net.md`. Most of the web is HTTPS, so this is what makes the browser
   useful.
6. e1000 driver (8086:100e) as a second NIC for compatibility; mDNS/SNTP only after all of the above.

Status: `status/g3-net.md` (say clearly what works: http only, https, which sites tested).
