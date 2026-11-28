//! A small, poll-driven Ethernet interface for AION.
//!
//! The public socket API is intentionally non-blocking: create an [`Interface`]
//! around a [`NetDevice`], call `poll(now_ns)` regularly, then use `send_udp` and
//! `receive_udp` to exchange datagrams. Socket storage and packet buffers are
//! bounded; packets larger than the interface MTU are dropped.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use aion_hal::NetDevice;
use alloc::boxed::Box;

pub const MTU: usize = 1500;
const ETH_HEADER: usize = 14;
const RX_BUDGET: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoLink,
    InvalidPacket,
    TooLarge,
    NoRoute,
    WouldBlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ipv4Addr(pub [u8; 4]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UdpDatagram {
    pub source: Ipv4Addr,
    pub source_port: u16,
    pub destination_port: u16,
    pub len: usize,
    pub data: [u8; MTU - 28],
}

/// Poll-driven network interface. All packet queues are fixed capacity.
pub struct Interface {
    device: Box<dyn NetDevice>,
    ip: Option<Ipv4Addr>,
    gateway: Option<Ipv4Addr>,
    netmask: Ipv4Addr,
    rx: [u8; MTU + ETH_HEADER],
    udp: [Option<UdpDatagram>; 8],
}

impl Interface {
    pub fn new(device: Box<dyn NetDevice>) -> Self {
        Self {
            device,
            ip: None,
            gateway: None,
            netmask: Ipv4Addr([255, 255, 255, 0]),
            rx: [0; MTU + ETH_HEADER],
            udp: [None; 8],
        }
    }
    pub fn mac(&self) -> [u8; 6] {
        self.device.mac()
    }
    pub fn link_up(&self) -> bool {
        self.device.link_up()
    }
    pub fn set_ipv4(&mut self, ip: Ipv4Addr, netmask: Ipv4Addr, gateway: Option<Ipv4Addr>) {
        self.ip = Some(ip);
        self.netmask = netmask;
        self.gateway = gateway;
    }
    pub fn ipv4(&self) -> Option<Ipv4Addr> {
        self.ip
    }

    /// Process up to 32 received frames. `now_ns` is reserved for protocol timers.
    pub fn poll(&mut self, _now_ns: u64) {
        for _ in 0..RX_BUDGET {
            let Some(n) = self.device.receive(&mut self.rx) else {
                break;
            };
            if n <= self.rx.len() {
                self.process_frame(n);
            }
        }
    }

    fn process_frame(&mut self, n: usize) {
        if n < ETH_HEADER || n > self.rx.len() {
            return;
        }
        let ethertype = u16::from_be_bytes([self.rx[12], self.rx[13]]);
        if ethertype != 0x0800 || n < ETH_HEADER + 20 {
            return;
        }
        let ip = &self.rx[ETH_HEADER..n];
        let ihl = ((ip[0] & 15) as usize) * 4;
        let total = u16::from_be_bytes([ip[2], ip[3]]) as usize;
        if ip[0] >> 4 != 4
            || ihl < 20
            || total < ihl
            || total > ip.len()
            || checksum(&ip[..ihl]) != 0
        {
            return;
        }
        if u16::from_be_bytes([ip[6], ip[7]]) & 0x3fff != 0 {
            return;
        }
        let src = Ipv4Addr([ip[12], ip[13], ip[14], ip[15]]);
        let dst = Ipv4Addr([ip[16], ip[17], ip[18], ip[19]]);
        if self.ip != Some(dst) && dst != Ipv4Addr([255; 4]) {
            return;
        }
        let protocol = ip[9];
        let payload_len = total - ihl;
        let mut payload = [0u8; MTU];
        payload[..payload_len].copy_from_slice(&ip[ihl..total]);
        if protocol == 1 {
            self.icmp_reply(src, &payload[..payload_len]);
        }
        if protocol == 17 {
            self.queue_udp(src, &payload[..payload_len]);
        }
    }
    fn queue_udp(&mut self, src: Ipv4Addr, p: &[u8]) {
        if p.len() < 8 {
            return;
        }
        let len = u16::from_be_bytes([p[4], p[5]]) as usize;
        if len < 8 || len > p.len() || len - 8 > MTU - 28 {
            return;
        }
        let mut d = UdpDatagram {
            source: src,
            source_port: u16::from_be_bytes([p[0], p[1]]),
            destination_port: u16::from_be_bytes([p[2], p[3]]),
            len: len - 8,
            data: [0; MTU - 28],
        };
        d.data[..d.len].copy_from_slice(&p[8..len]);
        if let Some(slot) = self.udp.iter_mut().find(|x| x.is_none()) {
            *slot = Some(d);
        }
    }
    pub fn receive_udp(&mut self, port: u16) -> Option<UdpDatagram> {
        let slot = self
            .udp
            .iter_mut()
            .find(|x| x.as_ref().is_some_and(|d| d.destination_port == port))?;
        slot.take()
    }
    pub fn send_udp(
        &mut self,
        dst: Ipv4Addr,
        src_port: u16,
        dst_port: u16,
        payload: &[u8],
    ) -> Result<(), Error> {
        if !self.device.link_up() {
            return Err(Error::NoLink);
        }
        let src = self.ip.ok_or(Error::NoRoute)?;
        if payload.len() > MTU - 28 {
            return Err(Error::TooLarge);
        }
        let mut f = [0u8; MTU + 14];
        let mac = self.device.mac();
        f[..6].fill(0xff);
        f[6..12].copy_from_slice(&mac);
        f[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
        let p = &mut f[14..];
        p[0] = 0x45;
        p[1] = 0;
        p[2..4].copy_from_slice(&((28 + payload.len()) as u16).to_be_bytes());
        p[4..6].fill(0);
        p[6..8].copy_from_slice(&0x4000u16.to_be_bytes());
        p[8] = 64;
        p[9] = 17;
        p[10..12].fill(0);
        p[12..16].copy_from_slice(&src.0);
        p[16..20].copy_from_slice(&dst.0);
        let c = checksum(&p[..20]);
        p[10..12].copy_from_slice(&c.to_be_bytes());
        p[20..22].copy_from_slice(&src_port.to_be_bytes());
        p[22..24].copy_from_slice(&dst_port.to_be_bytes());
        p[24..26].copy_from_slice(&((8 + payload.len()) as u16).to_be_bytes());
        p[26..28].fill(0);
        p[28..28 + payload.len()].copy_from_slice(payload);
        if self.device.transmit(&f[..42 + payload.len()]) {
            Ok(())
        } else {
            Err(Error::WouldBlock)
        }
    }
    fn icmp_reply(&mut self, src: Ipv4Addr, p: &[u8]) {
        if p.len() < 8 || p[0] != 8 {
            return;
        }
        let Some(ip) = self.ip else { return };
        let mut f = [0u8; 14 + 20 + MTU - 20];
        let mac = self.device.mac();
        f[..6].fill(0xff);
        f[6..12].copy_from_slice(&mac);
        f[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
        let h = &mut f[14..34];
        h[0] = 0x45;
        h[2..4].copy_from_slice(&((20 + p.len()) as u16).to_be_bytes());
        h[6..8].copy_from_slice(&0x4000u16.to_be_bytes());
        h[8] = 64;
        h[9] = 1;
        h[12..16].copy_from_slice(&ip.0);
        h[16..20].copy_from_slice(&src.0);
        let c = checksum(h);
        h[10..12].copy_from_slice(&c.to_be_bytes());
        let body = &mut f[34..34 + p.len()];
        body.copy_from_slice(p);
        body[0] = 0;
        body[2..4].fill(0);
        let c = checksum(body);
        body[2..4].copy_from_slice(&c.to_be_bytes());
        let _ = self.device.transmit(&f[..34 + p.len()]);
    }
}

pub fn checksum(bytes: &[u8]) -> u16 {
    let mut sum = 0u32;
    let (chunks, remainder) = bytes.as_chunks::<2>();
    for c in chunks {
        sum += u16::from_be_bytes(*c) as u32;
    }
    if let Some(&b) = remainder.first() {
        sum += (b as u32) << 8;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use std::collections::VecDeque;

    struct Mock {
        rx: VecDeque<Vec<u8>>,
        tx: Vec<Vec<u8>>,
    }
    impl NetDevice for Mock {
        fn mac(&self) -> [u8; 6] {
            [2, 0, 0, 0, 0, 1]
        }
        fn link_up(&self) -> bool {
            true
        }
        fn transmit(&mut self, frame: &[u8]) -> bool {
            self.tx.push(frame.to_vec());
            true
        }
        fn receive(&mut self, out: &mut [u8]) -> Option<usize> {
            let p = self.rx.pop_front()?;
            if p.len() > out.len() {
                return None;
            }
            out[..p.len()].copy_from_slice(&p);
            Some(p.len())
        }
    }
    fn udp_frame() -> Vec<u8> {
        let mut f = vec![0u8; 42 + 3];
        f[..6].fill(0xff);
        f[6..12].copy_from_slice(&[2, 0, 0, 0, 0, 2]);
        f[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
        let p = &mut f[14..];
        p[0] = 0x45;
        p[2..4].copy_from_slice(&31u16.to_be_bytes());
        p[8] = 64;
        p[9] = 17;
        p[12..16].copy_from_slice(&[10, 0, 2, 2]);
        p[16..20].copy_from_slice(&[10, 0, 2, 15]);
        let c = checksum(&p[..20]);
        p[10..12].copy_from_slice(&c.to_be_bytes());
        p[20..22].copy_from_slice(&53u16.to_be_bytes());
        p[22..24].copy_from_slice(&9000u16.to_be_bytes());
        p[24..26].copy_from_slice(&11u16.to_be_bytes());
        p[28..].copy_from_slice(b"dns");
        f
    }
    #[test]
    fn checksum_validates_header() {
        let mut h = [0u8; 20];
        h[0] = 0x45;
        h[8] = 64;
        h[9] = 17;
        let c = checksum(&h);
        h[10..12].copy_from_slice(&c.to_be_bytes());
        assert_eq!(checksum(&h), 0);
    }
    #[test]
    fn receives_udp() {
        let mut i = Interface::new(Box::new(Mock {
            rx: [udp_frame()].into(),
            tx: vec![],
        }));
        i.set_ipv4(Ipv4Addr([10, 0, 2, 15]), Ipv4Addr([255, 255, 255, 0]), None);
        i.poll(0);
        let d = i.receive_udp(9000).unwrap();
        assert_eq!(&d.data[..d.len], b"dns");
        assert_eq!(d.source_port, 53);
    }
    #[test]
    fn sends_udp() {
        let m = Mock {
            rx: VecDeque::new(),
            tx: vec![],
        };
        let mut i = Interface::new(Box::new(m));
        i.set_ipv4(Ipv4Addr([10, 0, 2, 15]), Ipv4Addr([255, 255, 255, 0]), None);
        assert_eq!(i.send_udp(Ipv4Addr([10, 0, 2, 3]), 1000, 53, b"x"), Ok(()));
    }
    #[test]
    fn rejects_malformed_without_panicking() {
        let mut i = Interface::new(Box::new(Mock {
            rx: [vec![0; 14], vec![0xff; 40]].into(),
            tx: vec![],
        }));
        i.set_ipv4(Ipv4Addr([1, 2, 3, 4]), Ipv4Addr([255; 4]), None);
        i.poll(0);
        assert!(i.receive_udp(1).is_none());
    }
}
