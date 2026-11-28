# G3 network status

Updated 2026-11-28.

Networking foundation merged into main as `81a000c`; this worktree has since continued with TCP and HTTP client implementation.

## Done

- NET-02/03/04/08 groundwork on main: Ethernet/IPv4/UDP, ARP, DHCP client, DNS A cache, and HTTP request/response parser APIs. Existing host protocol tests cover slirp DHCP values `10.0.2.15`, `10.0.2.2`, and `10.0.2.3`.
- NET-05: Added modern virtio PCI capability discovery for transitional `1af4:1000` and modern `1af4:1041`; negotiates `VERSION_1` and MAC; configures split RX/TX queues with 12-byte virtio-net headers and DMA buffers; RX pre-posts 128 entries when offered, TX reclaims used entries. Host ring tests cover available and used index wrap/reclaim.
- NET-07: Replaced `svc/net.rs` stub with virtio NIC discovery, DHCP polling, `Net` and `Status{key:"net"}` events, `NIC_READY`, and `NET_DHCP_LEASE` logs. `desktop/net.rs::status()` reports offline, connecting, or the leased IP.
- NET-06: Added a poll-driven TCP client with handshake, acknowledged sends, bounded receive buffer, FIN/RST, peer window handling, retransmission, and timeout. Host loopback test simulates a dropped segment and verifies retry.
- NET-08: Added a poll-driven HTTP/1.1 client over TCP, URL/DNS resolution, request headers, Content-Length/chunked/EOF response framing, redirects (up to five), a 4 MiB body cap, a 15 second timeout, and `HTTP_DONE` logging.
- NET-09: Added TLS 1.3 via `embedded-tls` with RustCrypto-backed AES-128-GCM/SHA-256 and a `CryptoRng` adapter over `hal.random_u64`; SNI is set for HTTPS requests.
- NET-10: Added QEMU e1000 (`8086:100e`) fallback with DMA RX/TX rings; virtio-net is preferred when both devices exist.

## Doing

- NET-06/08/09: TCP, plain HTTP, and TLS client flow compile; only TCP and response framing have host tests. Live network interoperability is unverified.

## Next

- Test live plain HTTP and HTTPS sites (`example.com`, `neverssl.com`, `info.cern.ch`) in QEMU slirp on Windows.
- Add a CA trust store and trusted clock before relying on HTTPS for authenticated browsing.
- Consider mDNS and SNTP after live HTTP/HTTPS validation.

## Blocked / Needs

- No external changes are required at this point. Kernel PCI, DMA, timer, and random APIs were sufficient for the initial transport and DHCP service glue.
- TLS encryption is implemented, but certificate chains and hostnames are not verified: `embedded-tls`'s `UnsecureProvider` is used because AION has no CA root store or trusted clock. HTTPS is vulnerable to man-in-the-middle attacks until verification is added. `Hal::random_u64` is used as requested; its implementation may fall back to a TSC mix when RDRAND is unavailable.
- No QEMU/Windows guest lease or site request was run in this environment. Certificate verification, e1000, mDNS, and SNTP do not work yet.

## Validation

- `cargo test -p aion-nic`: 2 passed (virtqueue ring wrap/reclaim).
- `cargo clippy -p aion-nic -- -D warnings`: passed.
- `cargo test -p aion-net`: 13 passed; `cargo clippy -p aion-net -- -D warnings`: passed.
- TCP loopback/loss test: passed.
- Plain HTTP client service glue compiles for `x86_64-unknown-none`; no live site test was performed.
- TLS client and kernel integration compile for `x86_64-unknown-none`; no live HTTPS handshake was performed.
- `cargo check -p aion-kernel --target x86_64-unknown-none`: passed with existing dead-code warnings.
- `cargo xtask check`: passed (workspace checks/tests and release kernel build).
- `cargo fmt --check` and `git diff --check`: passed.
- No snapshots.
