# G3 network status

Updated 2026-11-28.

## Done

- NET-02/03/04: Host-side Ethernet/IPv4/UDP core now includes ARP request/reply and an expiring cache, one queued IPv4 packet while ARP resolves, DHCP DISCOVER/OFFER/REQUEST/ACK plus half-life renewal and expiry, and DNS A lookup/cache support. DHCP fixture tests use the slirp values `10.0.2.15`, `10.0.2.2`, and `10.0.2.3`; malformed packet paths are bounds-checked.
- NET-08: Added documented `aion_net::http` request parser and response writer API with Content-Length bodies capped at 1 MiB, keep-alive control, and SSE event streaming. This is API groundwork; it is not connected to a TCP socket yet.

## Doing

- None.

## Next

- NET-05: Implement modern virtio-net PCI transport and DMA split queues; mock-HAL ring tests.
- NET-07: Replace kernel `svc/net.rs` stub with NIC discovery, DHCP orchestration, and network events/logs.
- NET-06: TCP sockets/retransmission and the :7777 HTTP smoke server.
- NET-10: e1000/e1000e driver.
- NET-11/12: mDNS and SNTP.
- Optimization and Windows QEMU validation after driver/TCP path works.

## Blocked / Needs

- No virtio-net, e1000, or e1000e implementation is present yet, so AION cannot acquire a guest lease or serve Windows loopback HTTP in this state. The G1 HAL and PCI hooks are available in the current checkout.
- TCP is absent; HTTP API is currently transport-independent and not yet wired into a listener.

## Validation

- `cargo test -p aion-net`: 9 passed.
- `cargo check -p aion-kernel`: passed with existing dead-code warnings.
- No QEMU guest networking or Windows `curl.exe` validation has been performed.

## G5 handoff

- Import `aion_net::http::{Request, ResponseWriter, HttpIo}`. A handler can parse requests with `Request::parse`, call `ResponseWriter::status`, `header`, and `body`, or call `start_sse` then `send_event` for MCP streaming. Register `/mcp` and `/tool/*` when the TCP listener and routing layer land. The response API is implemented, but the TCP adapter is pending NET-06.
