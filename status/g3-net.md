# G3 network status

Updated 2026-11-28.

Networking foundation merged into main as `81a000c`; this worktree has since continued with TCP and HTTP client implementation.

## Done

- NET-02/03/04/08 groundwork on main: Ethernet/IPv4/UDP, ARP, DHCP client, DNS A cache, and HTTP request/response parser APIs. Existing host protocol tests cover slirp DHCP values `10.0.2.15`, `10.0.2.2`, and `10.0.2.3`.
- NET-05: Added modern virtio PCI capability discovery for transitional `1af4:1000` and modern `1af4:1041`; negotiates `VERSION_1` and MAC; configures split RX/TX queues with 12-byte virtio-net headers and DMA buffers; RX pre-posts 128 entries when offered, TX reclaims used entries. Host ring tests cover available and used index wrap/reclaim.
- NET-07: Replaced `svc/net.rs` stub with virtio NIC discovery, DHCP polling, `Net` and `Status{key:"net"}` events, `NIC_READY`, and `NET_DHCP_LEASE` logs. `desktop/net.rs::status()` reports offline, connecting, or the leased IP.
- NET-06: Added a poll-driven TCP client with handshake, acknowledged sends, bounded receive buffer, FIN/RST, peer window handling, retransmission, and timeout. Host loopback test simulates a dropped segment and verifies retry.
- NET-08: Added a poll-driven HTTP/1.1 client over TCP, URL/DNS resolution, request headers, Content-Length/chunked/EOF response framing, redirects (up to five), a 4 MiB body cap, a 15 second timeout, and `HTTP_DONE` logging.

## Doing

- NET-06/08: TCP and plain HTTP client flow are implemented. Retransmission and response framing have host tests.

## Next

- Test live plain HTTP sites (`example.com`, `neverssl.com`, `info.cern.ch`) in QEMU slirp on Windows and fix any integration issues.
- Add TLS 1.3. There is currently no HTTPS support, certificate validation path, or trust root store; HTTPS requests fail clearly instead of sending plaintext.
- Consider e1000, mDNS, and SNTP after Browser networking works.

## Blocked / Needs

- No external changes are required at this point. Kernel PCI, DMA, timer, and random APIs were sufficient for the initial transport and DHCP service glue.
- No QEMU/Windows guest lease or site request was run in this environment. HTTPS/TLS, certificate verification, e1000, mDNS, and SNTP do not work yet.

## Validation

- `cargo test -p aion-nic`: 2 passed (virtqueue ring wrap/reclaim).
- `cargo clippy -p aion-nic -- -D warnings`: passed.
- `cargo test -p aion-net`: 13 passed; `cargo clippy -p aion-net -- -D warnings`: passed.
- TCP loopback/loss test: passed.
- Plain HTTP client service glue compiles for `x86_64-unknown-none`; no live site test was performed.
- `cargo check -p aion-kernel --target x86_64-unknown-none`: passed with existing dead-code warnings.
- `cargo xtask check`: passed (workspace checks/tests and release kernel build).
- No snapshots.
