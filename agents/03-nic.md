# A3 NIC: network interface drivers (our own)

**Owns:** `crates/aion-nic/`, `crates/kernel/src/svc/net.rs` (shared glue with A4; you own driver init, A4 owns stack polling).

## Wave 1
virtio-net (modern virtio 1.x over PCI capabilities, vendor 1af4 device 1041; legacy 1000 optional): feature negotiation,
RX/TX virtqueues on `Hal::dma_alloc`, MAC, link status. Implement `aion_hal::NetDevice`. Unit-test the virtqueue logic
with a mock HAL on the host.

## Wave 2
In-kernel bring-up with A1's PCI and MSI: interrupt-driven RX, a TX completion reclaim, `AION: NIC_READY kind=virtio mac=..`
and `AION: NIC_LINK up|down`. Publish link changes so the UI and agent switch online/offline.

## Wave 3
Intel e1000e (82574L in QEMU `-device e1000e`; I219 on real 2015+ desktops and laptops): reset, EEPROM/RAL MAC, RX/TX
descriptor rings, link detection. Driver selection by PCI ID.

## Wave 4
Robustness: ring exhaustion, link flap, an RX burst test (host `iperf`-style flood over hostfwd). Stretch: Realtek RTL8111.
