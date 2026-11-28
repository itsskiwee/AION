//! A small, poll-driven Ethernet interface for AION.
//!
//! The public socket API is intentionally non-blocking: create an [`Interface`]
//! around a [`NetDevice`], call `poll(now_ns)` regularly, then use `send_udp` and
//! `receive_udp` to exchange datagrams. Socket storage and packet buffers are
//! bounded; packets larger than the interface MTU are dropped.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod http;

use aion_hal::NetDevice;
use alloc::boxed::Box;

pub const MTU: usize = 1500;
const ETH_HEADER: usize = 14;
const RX_BUDGET: usize = 32;
const ARP_CACHE_SIZE: usize = 8;
const DNS_CACHE_SIZE: usize = 8;
const DHCP_CLIENT_PORT: u16 = 68;
const DHCP_SERVER_PORT: u16 = 67;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoLink,
    InvalidPacket,
    TooLarge,
    NoRoute,
    WouldBlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DhcpLease {
    pub address: Ipv4Addr,
    pub netmask: Ipv4Addr,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Option<Ipv4Addr>,
    pub server: Ipv4Addr,
    pub lease_seconds: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DhcpState {
    Init,
    Selecting,
    Requesting,
    Bound,
    Renewing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DhcpAction {
    Discover,
    Request,
    Renew,
}

#[derive(Clone, Copy)]
struct ArpEntry {
    ip: Ipv4Addr,
    mac: [u8; 6],
    learned_ns: u64,
}

#[derive(Clone, Copy)]
struct PendingFrame {
    ip: Ipv4Addr,
    len: usize,
    bytes: [u8; MTU + ETH_HEADER],
}

#[derive(Clone, Copy)]
struct DnsEntry {
    name: [u8; 128],
    name_len: u8,
    ip: Ipv4Addr,
    expires_ns: u64,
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
    arp: [Option<ArpEntry>; ARP_CACHE_SIZE],
    pending: Option<PendingFrame>,
    dhcp_state: DhcpState,
    dhcp_xid: u32,
    dhcp_deadline_ns: u64,
    dhcp_expiry_ns: u64,
    dhcp_lease: Option<DhcpLease>,
    dns: [Option<DnsEntry>; DNS_CACHE_SIZE],
    now_ns: u64,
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
            arp: [None; ARP_CACHE_SIZE],
            pending: None,
            dhcp_state: DhcpState::Init,
            dhcp_xid: 0,
            dhcp_deadline_ns: 0,
            dhcp_expiry_ns: 0,
            dhcp_lease: None,
            dns: [None; DNS_CACHE_SIZE],
            now_ns: 0,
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
    pub fn poll(&mut self, now_ns: u64) {
        self.now_ns = now_ns;
        for _ in 0..RX_BUDGET {
            let Some(n) = self.device.receive(&mut self.rx) else {
                break;
            };
            if n <= self.rx.len() {
                self.process_frame(n);
            }
        }
        self.expire_caches(now_ns);
        self.poll_dhcp(now_ns);
    }

    fn process_frame(&mut self, n: usize) {
        if n < ETH_HEADER || n > self.rx.len() {
            return;
        }
        let ethertype = u16::from_be_bytes([self.rx[12], self.rx[13]]);
        if ethertype == 0x0806 {
            self.process_arp(n);
            return;
        }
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
            self.process_udp(src, dst, &payload[..payload_len]);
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

    fn process_udp(&mut self, src: Ipv4Addr, dst: Ipv4Addr, p: &[u8]) {
        if p.len() < 8 {
            return;
        }
        let len = u16::from_be_bytes([p[4], p[5]]) as usize;
        if len < 8 || len > p.len() {
            return;
        }
        let src_port = u16::from_be_bytes([p[0], p[1]]);
        let dst_port = u16::from_be_bytes([p[2], p[3]]);
        let body = &p[8..len];
        if src_port == DHCP_SERVER_PORT && dst_port == DHCP_CLIENT_PORT {
            self.process_dhcp(body);
        } else if u16::from_be_bytes([p[2], p[3]]) == 53 && src_port == 53 {
            self.process_dns(body);
        } else {
            let _ = dst;
            self.queue_udp(src, p);
        }
    }

    fn process_arp(&mut self, n: usize) {
        if n < 42 {
            return;
        }
        let p = &self.rx[14..42];
        if u16::from_be_bytes([p[0], p[1]]) != 1
            || u16::from_be_bytes([p[2], p[3]]) != 0x0800
            || p[4] != 6
            || p[5] != 4
        {
            return;
        }
        let op = u16::from_be_bytes([p[6], p[7]]);
        if op != 1 && op != 2 {
            return;
        }
        let mac: [u8; 6] = p[8..14].try_into().unwrap();
        let ip = Ipv4Addr(p[14..18].try_into().unwrap());
        let sender_ip = Ipv4Addr(p[14..18].try_into().unwrap());
        let target_ip = Ipv4Addr(p[24..28].try_into().unwrap());
        self.learn_arp(ip, mac, self.now_ns);
        if let Some(pending) = self.pending {
            if pending.ip == ip {
                self.pending = None;
                self.transmit_ip_frame(&pending.bytes[..pending.len], mac);
            }
        }
        if op == 1 && self.ip == Some(target_ip) {
            self.send_arp_reply(mac, sender_ip);
        }
    }

    fn learn_arp(&mut self, ip: Ipv4Addr, mac: [u8; 6], now_ns: u64) {
        let index = self
            .arp
            .iter()
            .position(|e| e.is_some_and(|x| x.ip == ip))
            .or_else(|| self.arp.iter().position(Option::is_none));
        let slot = index.and_then(|i| self.arp.get_mut(i));
        if let Some(slot) = slot {
            *slot = Some(ArpEntry {
                ip,
                mac,
                learned_ns: now_ns,
            });
        }
    }

    fn send_arp_request(&mut self, target: Ipv4Addr) {
        let mut f = [0u8; 42];
        f[..6].fill(0xff);
        f[6..12].copy_from_slice(&self.device.mac());
        f[12..14].copy_from_slice(&0x0806u16.to_be_bytes());
        f[14..16].copy_from_slice(&1u16.to_be_bytes());
        f[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
        f[18] = 6;
        f[19] = 4;
        f[20..22].copy_from_slice(&1u16.to_be_bytes());
        f[22..28].copy_from_slice(&self.device.mac());
        if let Some(ip) = self.ip {
            f[28..32].copy_from_slice(&ip.0);
        }
        f[38..42].copy_from_slice(&target.0);
        let _ = self.device.transmit(&f);
    }

    fn send_arp_reply(&mut self, target_mac: [u8; 6], target_ip: Ipv4Addr) {
        let Some(ip) = self.ip else { return };
        let mut f = [0u8; 42];
        f[..6].copy_from_slice(&target_mac);
        f[6..12].copy_from_slice(&self.device.mac());
        f[12..14].copy_from_slice(&0x0806u16.to_be_bytes());
        f[14..16].copy_from_slice(&1u16.to_be_bytes());
        f[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
        f[18] = 6;
        f[19] = 4;
        f[20..22].copy_from_slice(&2u16.to_be_bytes());
        f[22..28].copy_from_slice(&self.device.mac());
        f[28..32].copy_from_slice(&ip.0);
        f[32..38].copy_from_slice(&target_mac);
        f[38..42].copy_from_slice(&target_ip.0);
        let _ = self.device.transmit(&f);
    }

    fn transmit_ip_frame(&mut self, ip_frame: &[u8], mac: [u8; 6]) {
        let mut frame = [0u8; MTU + ETH_HEADER];
        if ip_frame.len() + ETH_HEADER > frame.len() {
            return;
        }
        frame[..6].copy_from_slice(&mac);
        frame[6..12].copy_from_slice(&self.device.mac());
        frame[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
        frame[14..14 + ip_frame.len()].copy_from_slice(ip_frame);
        let _ = self.device.transmit(&frame[..14 + ip_frame.len()]);
    }

    fn expire_caches(&mut self, now_ns: u64) {
        for entry in &mut self.arp {
            if entry.is_some_and(|e| now_ns.saturating_sub(e.learned_ns) > 60_000_000_000) {
                *entry = None;
            }
        }
        for entry in &mut self.dns {
            if entry.is_some_and(|e| now_ns >= e.expires_ns) {
                *entry = None;
            }
        }
    }
    pub fn receive_udp(&mut self, port: u16) -> Option<UdpDatagram> {
        let slot = self
            .udp
            .iter_mut()
            .find(|x| x.as_ref().is_some_and(|d| d.destination_port == port))?;
        slot.take()
    }

    pub fn dhcp_state(&self) -> DhcpState {
        self.dhcp_state
    }
    pub fn dhcp_lease(&self) -> Option<DhcpLease> {
        self.dhcp_lease
    }

    /// Start or restart DHCP discovery. The client retransmits with exponential backoff.
    pub fn start_dhcp(&mut self, xid: u32, now_ns: u64) {
        self.dhcp_xid = xid;
        self.dhcp_state = DhcpState::Init;
        self.dhcp_lease = None;
        self.dhcp_expiry_ns = 0;
        self.ip = None;
        self.dhcp_deadline_ns = now_ns;
    }

    fn poll_dhcp(&mut self, now_ns: u64) {
        if now_ns < self.dhcp_deadline_ns {
            return;
        }
        match self.dhcp_state {
            DhcpState::Init => {
                self.send_dhcp(1, None);
                self.dhcp_state = DhcpState::Selecting;
                self.dhcp_deadline_ns = now_ns + 1_000_000_000;
            }
            DhcpState::Selecting => {
                self.send_dhcp(1, None);
                self.dhcp_deadline_ns = now_ns + 2_000_000_000;
            }
            DhcpState::Requesting => {
                self.send_dhcp(3, self.dhcp_lease);
                self.dhcp_deadline_ns = now_ns + 2_000_000_000;
            }
            DhcpState::Bound => {
                if let Some(lease) = self.dhcp_lease {
                    self.send_dhcp(3, Some(lease));
                    self.dhcp_state = DhcpState::Renewing;
                    self.dhcp_deadline_ns = now_ns + 2_000_000_000;
                }
            }
            DhcpState::Renewing => {
                if now_ns >= self.dhcp_expiry_ns {
                    self.dhcp_state = DhcpState::Init;
                    self.dhcp_lease = None;
                    self.ip = None;
                    self.dhcp_deadline_ns = now_ns;
                } else {
                    self.send_dhcp(3, self.dhcp_lease);
                    self.dhcp_deadline_ns = now_ns + 2_000_000_000;
                }
            }
        }
    }

    fn send_dhcp(&mut self, kind: u8, lease: Option<DhcpLease>) {
        let mut p = [0u8; 300];
        p[0] = 1;
        p[1] = 1;
        p[2] = 6;
        p[4..8].copy_from_slice(&self.dhcp_xid.to_be_bytes());
        p[10..12].copy_from_slice(&0x8000u16.to_be_bytes());
        p[28..34].copy_from_slice(&self.device.mac());
        p[236..240].copy_from_slice(&[99, 130, 83, 99]);
        let mut i = 240;
        p[i..i + 3].copy_from_slice(&[53, 1, kind]);
        i += 3;
        p[i..i + 2].copy_from_slice(&[61, 7]);
        i += 2;
        p[i] = 1;
        i += 1;
        p[i..i + 6].copy_from_slice(&self.device.mac());
        i += 6;
        if let Some(lease) = lease {
            p[i..i + 3].copy_from_slice(&[50, 4, lease.address.0[0]]);
            p[i + 3..i + 6].copy_from_slice(&lease.address.0[1..]);
            i += 7;
            p[i..i + 2].copy_from_slice(&[54, 4]);
            p[i + 2..i + 6].copy_from_slice(&lease.server.0);
            i += 6;
            p[12..16].copy_from_slice(&lease.address.0);
        }
        p[i] = 55;
        p[i + 1] = 6;
        p[i + 2..i + 8].copy_from_slice(&[1, 3, 6, 51, 53, 54]);
        i += 8;
        p[i] = 255;
        i += 1;
        let _ = self.send_udp_from(
            Ipv4Addr([0; 4]),
            Ipv4Addr([255; 4]),
            DHCP_CLIENT_PORT,
            DHCP_SERVER_PORT,
            &p[..i],
            true,
        );
    }

    fn process_dhcp(&mut self, p: &[u8]) {
        if p.len() < 240
            || p[0] != 2
            || p[1] != 1
            || p[2] != 6
            || u32::from_be_bytes([p[4], p[5], p[6], p[7]]) != self.dhcp_xid
            || p[236..240] != [99, 130, 83, 99]
        {
            return;
        }
        let yi = Ipv4Addr(p[16..20].try_into().unwrap());
        let mut kind = 0;
        let mut server = None;
        let mut mask = None;
        let mut router = None;
        let mut dns = None;
        let mut lease_seconds = 3600;
        let mut i = 240;
        while i < p.len() {
            let code = p[i];
            i += 1;
            if code == 255 {
                break;
            }
            if code == 0 {
                continue;
            }
            if i >= p.len() {
                return;
            }
            let n = p[i] as usize;
            i += 1;
            if i + n > p.len() {
                return;
            }
            let v = &p[i..i + n];
            match code {
                53 if n == 1 => kind = v[0],
                54 if n == 4 => server = Some(Ipv4Addr(v.try_into().unwrap())),
                1 if n == 4 => mask = Some(Ipv4Addr(v.try_into().unwrap())),
                3 if n >= 4 => router = Some(Ipv4Addr(v[..4].try_into().unwrap())),
                6 if n >= 4 => dns = Some(Ipv4Addr(v[..4].try_into().unwrap())),
                51 if n == 4 => lease_seconds = u32::from_be_bytes(v.try_into().unwrap()),
                _ => {}
            }
            i += n;
        }
        match kind {
            2 if self.dhcp_state == DhcpState::Selecting => {
                let offer = DhcpLease {
                    address: yi,
                    netmask: mask.unwrap_or(Ipv4Addr([255, 255, 255, 0])),
                    gateway: router,
                    dns,
                    server: server.unwrap_or(Ipv4Addr([0; 4])),
                    lease_seconds,
                };
                self.dhcp_lease = Some(offer);
                self.dhcp_state = DhcpState::Requesting;
                self.dhcp_deadline_ns = self.now_ns;
            }
            5 if matches!(self.dhcp_state, DhcpState::Requesting | DhcpState::Renewing)
                && yi != Ipv4Addr([0; 4]) =>
            {
                let l = DhcpLease {
                    address: yi,
                    netmask: mask.unwrap_or(Ipv4Addr([255, 255, 255, 0])),
                    gateway: router,
                    dns,
                    server: server
                        .or_else(|| self.dhcp_lease.map(|x| x.server))
                        .unwrap_or(Ipv4Addr([0; 4])),
                    lease_seconds,
                };
                self.dhcp_lease = Some(l);
                self.set_ipv4(l.address, l.netmask, l.gateway);
                self.dhcp_state = DhcpState::Bound;
                let lease_ns = u64::from(l.lease_seconds.max(4)) * 1_000_000_000;
                self.dhcp_expiry_ns = self.now_ns + lease_ns;
                self.dhcp_deadline_ns = self.now_ns + lease_ns / 2;
            }
            6 => {
                self.dhcp_state = DhcpState::Init;
                self.dhcp_lease = None;
                self.ip = None;
                self.dhcp_deadline_ns = self.now_ns + 1_000_000_000;
            }
            _ => {}
        }
    }

    /// Return a cached IPv4 address. Use `dns_query` on a miss.
    pub fn dns_lookup(&self, name: &str, now_ns: u64) -> Option<Ipv4Addr> {
        let mut normalized = [0u8; 128];
        if name.len() > normalized.len() {
            return None;
        }
        for (dst, src) in normalized.iter_mut().zip(name.bytes()) {
            *dst = src.to_ascii_lowercase();
        }
        self.dns
            .iter()
            .flatten()
            .find(|e| {
                now_ns < e.expires_ns
                    && e.name_len as usize == name.len()
                    && e.name[..name.len()] == normalized[..name.len()]
            })
            .map(|e| e.ip)
    }

    pub fn dns_query(&mut self, name: &str, id: u16) -> Result<(), Error> {
        if name.is_empty()
            || name.len() > 120
            || name.split('.').any(|x| x.is_empty() || x.len() > 63)
        {
            return Err(Error::InvalidPacket);
        }
        let dns = self.dhcp_lease.and_then(|l| l.dns).ok_or(Error::NoRoute)?;
        let mut p = [0u8; 256];
        p[..2].copy_from_slice(&id.to_be_bytes());
        p[2..4].copy_from_slice(&0x0100u16.to_be_bytes());
        p[4..6].copy_from_slice(&1u16.to_be_bytes());
        let mut i = 12;
        for label in name.split('.') {
            p[i] = label.len() as u8;
            i += 1;
            p[i..i + label.len()].copy_from_slice(label.as_bytes());
            i += label.len();
        }
        p[i] = 0;
        i += 1;
        p[i..i + 4].copy_from_slice(&[0, 1, 0, 1]);
        i += 4;
        self.send_udp(dns, 49152, 53, &p[..i])
    }

    fn process_dns(&mut self, p: &[u8]) {
        if p.len() < 12 || u16::from_be_bytes([p[2], p[3]]) & 0x8000 == 0 {
            return;
        }
        let qd = u16::from_be_bytes([p[4], p[5]]) as usize;
        let an = u16::from_be_bytes([p[6], p[7]]) as usize;
        if qd == 0 || an == 0 {
            return;
        }
        let mut i = 12;
        let mut name = [0u8; 128];
        let mut used = 0;
        while i < p.len() && p[i] != 0 {
            let n = p[i] as usize;
            i += 1;
            if n == 0 || n > 63 || i + n > p.len() || used + n + 1 >= name.len() {
                return;
            }
            if used != 0 {
                name[used] = b'.';
                used += 1;
            }
            name[used..used + n].copy_from_slice(&p[i..i + n]);
            used += n;
            i += n;
        }
        if i + 5 > p.len() {
            return;
        }
        i += 5;
        for _ in 0..an {
            if i + 12 > p.len() {
                return;
            }
            if p[i] & 0xc0 == 0xc0 {
                i += 2;
            } else {
                while i < p.len() && p[i] != 0 {
                    let n = p[i] as usize;
                    i += 1 + n;
                    if i > p.len() {
                        return;
                    }
                }
                i += 1;
            }
            if i + 10 > p.len() {
                return;
            }
            let typ = u16::from_be_bytes([p[i], p[i + 1]]);
            let class = u16::from_be_bytes([p[i + 2], p[i + 3]]);
            let ttl = u32::from_be_bytes(p[i + 4..i + 8].try_into().unwrap());
            let rd = u16::from_be_bytes([p[i + 8], p[i + 9]]) as usize;
            i += 10;
            if i + rd > p.len() {
                return;
            }
            if typ == 1 && class == 1 && rd == 4 {
                let ip = Ipv4Addr(p[i..i + 4].try_into().unwrap());
                let mut n = [0; 128];
                n[..used].copy_from_slice(&name[..used]);
                let idx = self
                    .dns
                    .iter()
                    .position(Option::is_none)
                    .or_else(|| {
                        self.dns
                            .iter()
                            .position(|e| e.is_some_and(|x| x.expires_ns <= self.now_ns))
                    })
                    .unwrap_or(0);
                self.dns[idx] = Some(DnsEntry {
                    name: n,
                    name_len: used as u8,
                    ip,
                    expires_ns: self.now_ns + u64::from(ttl.max(1)) * 1_000_000_000,
                });
                return;
            }
            i += rd;
        }
    }
    pub fn send_udp(
        &mut self,
        dst: Ipv4Addr,
        src_port: u16,
        dst_port: u16,
        payload: &[u8],
    ) -> Result<(), Error> {
        let src = self.ip.ok_or(Error::NoRoute)?;
        self.send_udp_from(src, dst, src_port, dst_port, payload, false)
    }

    fn send_udp_from(
        &mut self,
        src: Ipv4Addr,
        dst: Ipv4Addr,
        src_port: u16,
        dst_port: u16,
        payload: &[u8],
        broadcast: bool,
    ) -> Result<(), Error> {
        if !self.device.link_up() {
            return Err(Error::NoLink);
        }
        if payload.len() > MTU - 28 {
            return Err(Error::TooLarge);
        }
        let mut f = [0u8; MTU];
        let p = &mut f[..20 + 8 + payload.len()];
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
        if broadcast {
            self.transmit_ip_frame(p, [0xff; 6]);
            return Ok(());
        }
        let next_hop = if (u32::from_be_bytes(dst.0) & u32::from_be_bytes(self.netmask.0))
            == (u32::from_be_bytes(src.0) & u32::from_be_bytes(self.netmask.0))
        {
            dst
        } else {
            self.gateway.ok_or(Error::NoRoute)?
        };
        if let Some(entry) = self.arp.iter().flatten().find(|e| e.ip == next_hop) {
            self.transmit_ip_frame(p, entry.mac);
            Ok(())
        } else {
            let mut pending = PendingFrame {
                ip: next_hop,
                len: p.len(),
                bytes: [0; MTU + 14],
            };
            pending.bytes[..p.len()].copy_from_slice(p);
            self.pending = Some(pending);
            self.send_arp_request(next_hop);
            Ok(())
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
    fn dhcp_reply(xid: u32, message_type: u8) -> Vec<u8> {
        // BOOTP fixed fields plus RFC 2132 options as emitted by QEMU slirp.
        let mut p = vec![0u8; 240];
        p[0] = 2;
        p[1] = 1;
        p[2] = 6;
        p[4..8].copy_from_slice(&xid.to_be_bytes());
        p[16..20].copy_from_slice(&[10, 0, 2, 15]);
        p[236..240].copy_from_slice(&[99, 130, 83, 99]);
        p.extend_from_slice(&[
            53,
            1,
            message_type,
            54,
            4,
            10,
            0,
            2,
            2,
            1,
            4,
            255,
            255,
            255,
            0,
            3,
            4,
            10,
            0,
            2,
            2,
            6,
            4,
            10,
            0,
            2,
            3,
            51,
            4,
            0,
            0,
            0,
            120,
            255,
        ]);
        p
    }
    #[test]
    fn dhcp_offer_then_ack_installs_slirp_lease() {
        let mut i = Interface::new(Box::new(Mock {
            rx: VecDeque::new(),
            tx: vec![],
        }));
        i.start_dhcp(0x12345678, 0);
        i.poll(1);
        i.process_dhcp(&dhcp_reply(0x12345678, 2));
        assert_eq!(i.dhcp_state(), DhcpState::Requesting);
        i.process_dhcp(&dhcp_reply(0x12345678, 5));
        assert_eq!(i.dhcp_state(), DhcpState::Bound);
        let lease = i.dhcp_lease().unwrap();
        assert_eq!(lease.address, Ipv4Addr([10, 0, 2, 15]));
        assert_eq!(lease.gateway, Some(Ipv4Addr([10, 0, 2, 2])));
        assert_eq!(lease.dns, Some(Ipv4Addr([10, 0, 2, 3])));
        assert_eq!(lease.lease_seconds, 120);
    }
    #[test]
    fn malformed_dhcp_options_are_ignored() {
        let mut i = Interface::new(Box::new(Mock {
            rx: VecDeque::new(),
            tx: vec![],
        }));
        i.start_dhcp(1, 0);
        let mut p = dhcp_reply(1, 2);
        p.truncate(243);
        p[241] = 250;
        i.process_dhcp(&p);
        assert_eq!(i.dhcp_state(), DhcpState::Init);
    }
    #[test]
    fn dns_a_answer_is_cached_case_insensitively() {
        let mut i = Interface::new(Box::new(Mock {
            rx: VecDeque::new(),
            tx: vec![],
        }));
        i.now_ns = 10;
        let mut p = vec![0x12, 0x34, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0];
        p.extend_from_slice(&[7]);
        p.extend_from_slice(b"example");
        p.extend_from_slice(&[3]);
        p.extend_from_slice(b"com");
        p.extend_from_slice(&[
            0, 0, 1, 0, 1, 0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 1, 2, 3, 4,
        ]);
        i.process_dns(&p);
        assert_eq!(
            i.dns_lookup("Example.COM", 11),
            Some(Ipv4Addr([1, 2, 3, 4]))
        );
        assert_eq!(i.dns_lookup("example.com", 60_000_000_011), None);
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
