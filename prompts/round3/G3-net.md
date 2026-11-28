# Round 3: G3 NETWORK (id g3-net). Highest priority with G4.

Goal by 14:00: **AION boots on the owner's Windows PC, gets a DHCP lease from QEMU user networking, and answers HTTP on port
7777, so `curl.exe http://localhost:7777/` on Windows reaches AION.** Then make it fast and robust. Build everything ourselves.

Devices that matter (QEMU on Windows): **virtio-net-pci** (1af4:1041 modern; 1af4:1000 transitional, the QEMU default
"virtio-net-pci" on q35 is modern+transitional), **e1000** (8086:100e, 82540EM, the most compatible), **e1000e**
(8086:10d3, 82574L). On real 2015+ PCs: Intel I219 (e1000e family). Slirp gives you 10.0.2.15/24, gateway 10.0.2.2,
DNS 10.0.2.3, and forwards host `localhost:7777` → guest `:7777`.

Hooks from the main agent (landing now, in pieces; rebase often): `crates/kernel/src/svc/net.rs` stub with
`pub fn create() -> Option<Box<dyn Service>>`, heap, the event loop, then `crate::hal::get() -> &'static dyn Hal` and
`crate::pci::get() -> &'static dyn Pci` (CORE-05/06). G1 adds MSI/IOAPIC IRQs via `Pci::alloc_irq` (CORE-07). **Until IRQs
land, poll the NIC from `Service::poll`.** The loop calls poll every iteration and after every timer tick, so it works at
first and gets faster with IRQs.

Do these in order. Merge each one as soon as it's green:

1. **Stack core, host-tested** (NET-02/03/04): ARP (cache + timeout + queue the packet that triggered the request), DHCP client
   (DISCOVER/OFFER/REQUEST/ACK, options 1/3/6/51/53/54, renew), DNS A-record client + cache. Fixtures: real slirp DHCP
   OFFER/ACK bytes (write them out from the RFC layout if you can't capture them). Malformed frames never panic.
2. **virtio-net driver** (NET-05) in `crates/aion-nic/src/virtio.rs` against `aion_hal::{Hal, Pci}`: PCI capability walk
   (common/notify/isr/device cfg, `cfg_type` 1..4), feature negotiation (VERSION_1, MAC, STATUS; **no** offloads at first),
   RX/TX split virtqueues (size from `queue_size`, capped at 256) in `Hal::dma_alloc` memory, `virtio_net_hdr_v1` (12 bytes),
   256 pre-posted 2 KiB RX buffers, TX reclaim on used ring. Host-test the ring logic with a mock Hal backed by Vec memory.
   Implement `aion_hal::NetDevice`.
3. **`svc/net.rs`** (NET-07): find class 0x02 devices via `pci::get().devices()`, pick a driver by ID (virtio → e1000e → e1000),
   run DHCP, publish `Event::Net(Connecting → Online{ip} / Offline)`. Logs:
   `AION: NIC_READY kind=virtio mac=52:54:00:12:34:56`, `AION: NET_DHCP_LEASE ip=10.0.2.15 gw=10.0.2.2 dns=10.0.2.3`,
   `AION: NET_ONLINE`, `AION: NET_OFFLINE reason=no_nic|link_down|dhcp_timeout`. Offline if there's no lease in 5 s; keep retrying.
4. **TCP** (NET-06): passive and active open, retransmission (RTO 200 ms–3 s, backoff), receive window, FIN/RST, 16 sockets,
   `listen(7777)`. Host loopback test: 1 MiB with 5% induced loss. Then a **guest HTTP smoke server** on :7777 answering
   `GET /` with `{"name":"aion","status":"ok"}`. On Windows: `curl.exe http://localhost:7777/`. Log `AION: HTTP_READY port=7777`.
5. **HTTP/1.1 server API for G5** (NET-08) in `aion_net::http`: `Request { method, path, headers, body }`, a `ResponseWriter` with
   `status/header/body` and `start_sse()` → `send_event(data)` for MCP streaming, keep-alive, Content-Length bodies ≤1 MiB.
   Document it at the top of `http.rs` and tell G5 in your status file. G5 registers a handler for `/mcp` and `/tool/*`.
6. **e1000 + e1000e** (NET-10) in `aion-nic/src/e1000.rs`: one driver covering 82540EM (100e) and 82574L (10d3); CTRL.RST, MAC from
   RAL0/RAH0 (or EEPROM read), 256-entry RX/TX descriptor rings, RCTL/TCTL, IMS for RX interrupts, link status from STATUS.LU. Test
   with `-device e1000` and `-device e1000e`.
7. **Optimize** (after 1–6 work in QEMU on Windows): IRQ-driven RX (Pci::alloc_irq) with polling fallback; batch RX processing (up to
   64 frames per poll); avoid per-packet heap allocation (preallocated buffers); a DHCP lease in < 1 s; HTTP round trip
   localhost→AION < 5 ms on KVM/WHPX; `AION: NET_STATS rx= tx= drops= retrans=` every 10 s. Then NET-11 mDNS `aion.local` and
   NET-12 SNTP.

Use `cargo xtask run --nic virtio|e1000|e1000e` (G2) or `tools/run.sh` (Linux; add the flags with `--`). Status:
`status/g3-net.md` with task IDs after every merge.
