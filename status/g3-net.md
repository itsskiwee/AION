# G3 network status

Updated 2026-11-28.

Merged into main as `81a000c` after `cargo xtask check` passed.

## Done

- NET-02/03/04/08 groundwork on main: Ethernet/IPv4/UDP, ARP, DHCP client, DNS A cache, and HTTP request/response parser APIs. Existing host protocol tests cover slirp DHCP values `10.0.2.15`, `10.0.2.2`, and `10.0.2.3`.
- NET-05: Added modern virtio PCI capability discovery for transitional `1af4:1000` and modern `1af4:1041`; negotiates `VERSION_1` and MAC; configures split RX/TX queues with 12-byte virtio-net headers and DMA buffers; RX pre-posts 128 entries when offered, TX reclaims used entries. Host ring tests cover available and used index wrap/reclaim.
- NET-07: Replaced `svc/net.rs` stub with virtio NIC discovery, DHCP polling, `Net` and `Status{key:"net"}` events, `NIC_READY`, and `NET_DHCP_LEASE` logs. `desktop/net.rs::status()` reports offline, connecting, or the leased IP.
- NET-08 groundwork: Added bounded HTTP URL parsing and an incremental response decoder for Content-Length, chunked, and EOF-delimited responses; response bodies cap at 4 MiB.

## Doing

- NET-06: TCP and socket-backed HTTP are still pending. The request parser/decoder is not connected to transport.

## Next

- Implement a poll-driven TCP client, then connect DNS and the HTTP request table to it.
- Add HTTP response body framing, redirect handling, and timeout limits.
- Add TLS 1.3, document certificate verification limits, then test QEMU slirp networking on Windows.
- Consider e1000, mDNS, and SNTP after Browser networking works.

## Blocked / Needs

- No external changes are required at this point. Kernel PCI, DMA, timer, and random APIs were sufficient for the initial transport and DHCP service glue.
- No QEMU/Windows guest lease or site request was run in this environment. HTTPS, TCP, HTTP-over-TCP, e1000, mDNS, and SNTP do not work yet.

## Validation

- `cargo test -p aion-nic`: 2 passed (virtqueue ring wrap/reclaim).
- `cargo clippy -p aion-nic -- -D warnings`: passed.
- `cargo test -p aion-net`: 11 passed; `cargo clippy -p aion-net -- -D warnings`: passed.
- `cargo check -p aion-kernel --target x86_64-unknown-none`: passed with existing dead-code warnings.
- `cargo xtask check`: passed (workspace checks/tests and release kernel build).
- No snapshots.
