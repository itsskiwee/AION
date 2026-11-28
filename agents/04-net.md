# A4 NET: our own TCP/IP stack

**Owns:** `crates/aion-net/`; polling half of `crates/kernel/src/svc/net.rs`.
Everything is `no_std` + alloc and runs over a `NetDevice` trait object, so all of it is testable on the host with
loopback/mock devices and pcap fixtures.

## Wave 1
Ethernet II, ARP (cache + timeouts), IPv4 (checksums, no fragmentation needed), ICMP echo, UDP, **DHCP client**
(DISCOVER→ACK, lease/renew), **DNS client** (A records, cache). The socket API is your design; document it in the crate
docs for A7 and A8.

## Wave 2
**TCP**: active and passive open, retransmission with RTO, sliding window, FIN/RST, ≥8 concurrent connections, listen
on :7777. A minimal **HTTP/1.1** server (request parsing, Content-Length, chunked responses for streaming) and client.
Emit `AION: NET_DHCP_LEASE ip=..`, `NET_ONLINE`, `NET_OFFLINE` (no lease within 5 s, link down, or DNS failure), and publish `Event::Net`.

## Wave 3
Help A7 run `embedded-tls` over your TCP socket (implement its blocking read/write traits). Keepalive and idle
connection cleanup. Throughput check.

## Wave 4
Fuzz the parsers on the host (malformed frames must never panic). Soak test.
