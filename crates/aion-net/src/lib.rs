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
use alloc::{boxed::Box, vec, vec::Vec};

pub const MTU: usize = 1500;
const ETH_HEADER: usize = 14;
const RX_BUDGET: usize = 32;
const ARP_CACHE_SIZE: usize = 8;
const DNS_CACHE_SIZE: usize = 8;
const DHCP_CLIENT_PORT: u16 = 68;
const DHCP_SERVER_PORT: u16 = 67;
const TCP_CONNECTIONS: usize = 4;
const TCP_RTO_NS: u64 = 500_000_000;
const TCP_MAX_RETRIES: u8 = 5;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcpState {
    SynSent,
    Established,
    RemoteClosed,
    FinWait,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TcpId(pub u8);

struct TcpConnection {
    local_port: u16,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    state: TcpState,
    send_next: u32,
    recv_next: u32,
    pending_seq: u32,
    pending_flags: u8,
    pending: [u8; MTU],
    pending_len: usize,
    deadline_ns: u64,
    retries: u8,
    rx: [u8; 4096],
    rx_len: usize,
    peer_window: u16,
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
/// Source port of AION's DNS queries; replies arrive on it.
const DNS_QUERY_PORT: u16 = 49152;

pub struct Interface {
    device: Box<dyn NetDevice>,
    ip: Option<Ipv4Addr>,
    gateway: Option<Ipv4Addr>,
    netmask: Ipv4Addr,
    rx: Vec<u8>,
    udp: Vec<Option<UdpDatagram>>,
    arp: Vec<Option<ArpEntry>>,
    pending: Option<PendingFrame>,
    dhcp_state: DhcpState,
    dhcp_xid: u32,
    dhcp_deadline_ns: u64,
    dhcp_expiry_ns: u64,
    dhcp_lease: Option<DhcpLease>,
    dns: Vec<Option<DnsEntry>>,
    tcp: Vec<Option<TcpConnection>>,
    now_ns: u64,
}

impl Interface {
    pub fn new(device: Box<dyn NetDevice>) -> Self {
        Self {
            device,
            ip: None,
            gateway: None,
            netmask: Ipv4Addr([255, 255, 255, 0]),
            rx: vec![0; MTU + ETH_HEADER],
            udp: vec![None; 8],
            arp: vec![None; ARP_CACHE_SIZE],
            pending: None,
            dhcp_state: DhcpState::Init,
            dhcp_xid: 0,
            dhcp_deadline_ns: 0,
            dhcp_expiry_ns: 0,
            dhcp_lease: None,
            dns: vec![None; DNS_CACHE_SIZE],
            tcp: (0..TCP_CONNECTIONS).map(|_| None).collect(),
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
        self.poll_tcp(now_ns);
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
        } else if protocol == 6 {
            self.process_tcp(src, dst, &payload[..payload_len]);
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
        } else if src_port == 53 && dst_port == DNS_QUERY_PORT {
            // DNS replies come *from* port 53 *to* our query port.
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
        if let Some(pending) = self.pending
            && pending.ip == ip
        {
            self.pending = None;
            self.transmit_ip_frame(&pending.bytes[..pending.len], mac);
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
        self.send_udp(dns, DNS_QUERY_PORT, 53, &p[..i])
    }

    /// Start a client TCP connection. The returned id is polled through this interface.
    pub fn tcp_connect(
        &mut self,
        dst: Ipv4Addr,
        local_port: u16,
        dst_port: u16,
    ) -> Result<TcpId, Error> {
        if !self.device.link_up() {
            return Err(Error::NoLink);
        }
        if self.ip.is_none() || self.gateway.is_none() {
            return Err(Error::NoRoute);
        }
        if self.tcp.iter().flatten().any(|c| {
            c.local_port == local_port
                && c.remote_ip == dst
                && c.remote_port == dst_port
                && c.state != TcpState::Closed
        }) {
            return Err(Error::WouldBlock);
        }
        let slot = self
            .tcp
            .iter()
            .position(|c| c.is_none() || c.as_ref().is_some_and(|v| v.state == TcpState::Closed))
            .ok_or(Error::WouldBlock)?;
        let initial = (self.now_ns as u32).rotate_left(7)
            ^ u32::from(local_port)
            ^ u32::from(dst_port)
            ^ u32::from_be_bytes(dst.0);
        let mut c = TcpConnection {
            local_port,
            remote_ip: dst,
            remote_port: dst_port,
            state: TcpState::SynSent,
            send_next: initial.wrapping_add(1),
            recv_next: 0,
            pending_seq: initial,
            pending_flags: 0x02,
            pending: [0; MTU],
            pending_len: 0,
            deadline_ns: self.now_ns.saturating_add(TCP_RTO_NS),
            retries: 0,
            rx: [0; 4096],
            rx_len: 0,
            peer_window: u16::MAX,
        };
        self.send_tcp_segment(local_port, dst, dst_port, initial, 0, 0x02, &[]);
        c.pending_len = 0;
        self.tcp[slot] = Some(c);
        Ok(TcpId(slot as u8))
    }

    pub fn tcp_state(&self, id: TcpId) -> Option<TcpState> {
        self.tcp.get(id.0 as usize)?.as_ref().map(|c| c.state)
    }

    /// Queue at most one segment. Returns bytes accepted; zero means wait for ACK/window.
    pub fn tcp_send(&mut self, id: TcpId, bytes: &[u8], now_ns: u64) -> Result<usize, Error> {
        let slot = id.0 as usize;
        let Some(c) = self.tcp.get_mut(slot).and_then(Option::as_mut) else {
            return Err(Error::InvalidPacket);
        };
        if c.state != TcpState::Established {
            return Err(Error::NoRoute);
        }
        if c.pending_flags != 0 || c.peer_window == 0 || bytes.is_empty() {
            return Ok(0);
        }
        let n = bytes.len().min(MTU - 40).min(c.peer_window as usize);
        c.pending_seq = c.send_next;
        c.pending_flags = 0x18;
        c.pending[..n].copy_from_slice(&bytes[..n]);
        c.pending_len = n;
        c.send_next = c.send_next.wrapping_add(n as u32);
        c.deadline_ns = now_ns.saturating_add(TCP_RTO_NS);
        c.retries = 0;
        let (port, ip, remote_port, seq, ack, flags) = (
            c.local_port,
            c.remote_ip,
            c.remote_port,
            c.pending_seq,
            c.recv_next,
            c.pending_flags,
        );
        let payload = c.pending[..n].to_vec();
        self.send_tcp_segment(port, ip, remote_port, seq, ack, flags, &payload);
        Ok(n)
    }

    pub fn tcp_receive(&mut self, id: TcpId, out: &mut [u8]) -> Result<usize, Error> {
        let Some(c) = self.tcp.get_mut(id.0 as usize).and_then(Option::as_mut) else {
            return Err(Error::InvalidPacket);
        };
        let n = c.rx_len.min(out.len());
        out[..n].copy_from_slice(&c.rx[..n]);
        c.rx.copy_within(n..c.rx_len, 0);
        c.rx_len -= n;
        Ok(n)
    }

    pub fn tcp_close(&mut self, id: TcpId, now_ns: u64) -> Result<(), Error> {
        let Some(c) = self.tcp.get_mut(id.0 as usize).and_then(Option::as_mut) else {
            return Err(Error::InvalidPacket);
        };
        if c.state != TcpState::Established && c.state != TcpState::RemoteClosed {
            return Err(Error::WouldBlock);
        }
        c.pending_seq = c.send_next;
        c.pending_flags = 0x11;
        c.pending_len = 0;
        c.send_next = c.send_next.wrapping_add(1);
        c.state = TcpState::FinWait;
        c.deadline_ns = now_ns.saturating_add(TCP_RTO_NS);
        c.retries = 0;
        let (port, ip, remote_port, seq, ack) = (
            c.local_port,
            c.remote_ip,
            c.remote_port,
            c.pending_seq,
            c.recv_next,
        );
        self.send_tcp_segment(port, ip, remote_port, seq, ack, 0x11, &[]);
        Ok(())
    }

    fn process_tcp(&mut self, src: Ipv4Addr, _dst: Ipv4Addr, p: &[u8]) {
        if p.len() < 20 {
            return;
        }
        let header_len = usize::from(p[12] >> 4) * 4;
        if header_len < 20 || header_len > p.len() || tcp_checksum(src, _dst, p) != 0 {
            return;
        }
        let source_port = u16::from_be_bytes([p[0], p[1]]);
        let dest_port = u16::from_be_bytes([p[2], p[3]]);
        let seq = u32::from_be_bytes([p[4], p[5], p[6], p[7]]);
        let ack = u32::from_be_bytes([p[8], p[9], p[10], p[11]]);
        let flags = p[13];
        let window = u16::from_be_bytes([p[14], p[15]]);
        let payload = &p[header_len..];
        let Some(index) = self.tcp.iter().position(|c| {
            c.as_ref().is_some_and(|v| {
                v.local_port == dest_port
                    && v.remote_ip == src
                    && v.remote_port == source_port
                    && v.state != TcpState::Closed
            })
        }) else {
            return;
        };
        let mut send_ack = false;
        type AckReply = (u16, Ipv4Addr, u16, u32, u32, u8, Vec<u8>);
        let mut reply: Option<AckReply> = None;
        if let Some(c) = self.tcp[index].as_mut() {
            if flags & 0x04 != 0 {
                c.state = TcpState::Closed;
                c.pending_flags = 0;
                return;
            }
            c.peer_window = window;
            if flags & 0x10 != 0 && c.pending_flags != 0 {
                let expected = c
                    .pending_seq
                    .wrapping_add(c.pending_len as u32)
                    .wrapping_add(u32::from(c.pending_flags & 0x03 != 0));
                if ack == expected {
                    let closing = c.pending_flags & 0x01 != 0;
                    c.pending_flags = 0;
                    c.pending_len = 0;
                    c.retries = 0;
                    if closing {
                        c.state = TcpState::Closed;
                    }
                }
            }
            if c.state == TcpState::SynSent && flags & 0x12 == 0x12 {
                if ack != c.send_next {
                    return;
                }
                c.recv_next = seq.wrapping_add(1);
                c.state = TcpState::Established;
                c.pending_flags = 0;
                send_ack = true;
            } else if c.state == TcpState::Established || c.state == TcpState::FinWait {
                if !payload.is_empty() {
                    if seq == c.recv_next {
                        let n = payload.len().min(c.rx.len().saturating_sub(c.rx_len));
                        c.rx[c.rx_len..c.rx_len + n].copy_from_slice(&payload[..n]);
                        c.rx_len += n;
                        c.recv_next = c.recv_next.wrapping_add(n as u32);
                    }
                    send_ack = true;
                }
                if flags & 0x01 != 0 && seq.wrapping_add(payload.len() as u32) == c.recv_next {
                    c.recv_next = c.recv_next.wrapping_add(1);
                    c.state = TcpState::RemoteClosed;
                    send_ack = true;
                }
            }
            if send_ack {
                reply = Some((
                    c.local_port,
                    c.remote_ip,
                    c.remote_port,
                    c.send_next,
                    c.recv_next,
                    0x10,
                    Vec::new(),
                ));
            }
        }
        if let Some((lp, ip, rp, s, a, f, bytes)) = reply {
            self.send_tcp_segment(lp, ip, rp, s, a, f, &bytes);
        }
    }

    fn poll_tcp(&mut self, now_ns: u64) {
        let mut resend = Vec::new();
        for c in self.tcp.iter_mut().flatten() {
            if c.pending_flags == 0 || now_ns < c.deadline_ns {
                continue;
            }
            if c.retries >= TCP_MAX_RETRIES {
                c.state = TcpState::Closed;
                c.pending_flags = 0;
                continue;
            }
            c.retries += 1;
            c.deadline_ns =
                now_ns.saturating_add(TCP_RTO_NS.saturating_mul(1u64 << c.retries.min(4)));
            resend.push((
                c.local_port,
                c.remote_ip,
                c.remote_port,
                c.pending_seq,
                c.recv_next,
                c.pending_flags,
                c.pending[..c.pending_len].to_vec(),
            ));
        }
        for (lp, ip, rp, seq, ack, flags, payload) in resend {
            self.send_tcp_segment(lp, ip, rp, seq, ack, flags, &payload);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn send_tcp_segment(
        &mut self,
        src_port: u16,
        dst: Ipv4Addr,
        dst_port: u16,
        seq: u32,
        ack: u32,
        flags: u8,
        payload: &[u8],
    ) {
        let Some(src) = self.ip else { return };
        if payload.len() > MTU - 40 {
            return;
        }
        let mut packet = [0u8; MTU];
        let total = 40 + payload.len();
        packet[0] = 0x45;
        packet[2..4].copy_from_slice(&(total as u16).to_be_bytes());
        packet[6..8].copy_from_slice(&0x4000u16.to_be_bytes());
        packet[8] = 64;
        packet[9] = 6;
        packet[12..16].copy_from_slice(&src.0);
        packet[16..20].copy_from_slice(&dst.0);
        let ip_sum = checksum(&packet[..20]);
        packet[10..12].copy_from_slice(&ip_sum.to_be_bytes());
        let tcp = &mut packet[20..total];
        tcp[0..2].copy_from_slice(&src_port.to_be_bytes());
        tcp[2..4].copy_from_slice(&dst_port.to_be_bytes());
        tcp[4..8].copy_from_slice(&seq.to_be_bytes());
        tcp[8..12].copy_from_slice(&ack.to_be_bytes());
        tcp[12] = 5 << 4;
        tcp[13] = flags;
        tcp[14..16].copy_from_slice(&4096u16.to_be_bytes());
        tcp[20..].copy_from_slice(payload);
        let sum = tcp_checksum(src, dst, tcp);
        tcp[16..18].copy_from_slice(&sum.to_be_bytes());
        self.route_ip(dst, &packet[..total]);
    }

    fn route_ip(&mut self, dst: Ipv4Addr, packet: &[u8]) {
        let Some(src) = self.ip else { return };
        let next = if (u32::from_be_bytes(dst.0) & u32::from_be_bytes(self.netmask.0))
            == (u32::from_be_bytes(src.0) & u32::from_be_bytes(self.netmask.0))
        {
            dst
        } else {
            self.gateway.unwrap_or(dst)
        };
        if let Some(entry) = self.arp.iter().flatten().find(|e| e.ip == next) {
            self.transmit_ip_frame(packet, entry.mac);
        } else if packet.len() <= MTU {
            let mut pending = PendingFrame {
                ip: next,
                len: packet.len(),
                bytes: [0; MTU + ETH_HEADER],
            };
            pending.bytes[..packet.len()].copy_from_slice(packet);
            self.pending = Some(pending);
            self.send_arp_request(next);
        }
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

fn tcp_checksum(src: Ipv4Addr, dst: Ipv4Addr, segment: &[u8]) -> u16 {
    if segment.len() > MTU {
        return 0;
    }
    let mut pseudo = [0u8; MTU + 12];
    pseudo[..4].copy_from_slice(&src.0);
    pseudo[4..8].copy_from_slice(&dst.0);
    pseudo[9] = 6;
    pseudo[10..12].copy_from_slice(&(segment.len() as u16).to_be_bytes());
    pseudo[12..12 + segment.len()].copy_from_slice(segment);
    checksum(&pseudo[..12 + segment.len()])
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

    struct SharedMock {
        rx: std::rc::Rc<std::cell::RefCell<VecDeque<Vec<u8>>>>,
        tx: std::rc::Rc<std::cell::RefCell<Vec<Vec<u8>>>>,
    }
    impl NetDevice for SharedMock {
        fn mac(&self) -> [u8; 6] {
            [2, 0, 0, 0, 0, 1]
        }
        fn link_up(&self) -> bool {
            true
        }
        fn transmit(&mut self, frame: &[u8]) -> bool {
            self.tx.borrow_mut().push(frame.to_vec());
            true
        }
        fn receive(&mut self, out: &mut [u8]) -> Option<usize> {
            let frame = self.rx.borrow_mut().pop_front()?;
            if frame.len() > out.len() {
                return None;
            }
            out[..frame.len()].copy_from_slice(&frame);
            Some(frame.len())
        }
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

    fn tcp_segment(
        src: Ipv4Addr,
        dst: Ipv4Addr,
        src_port: u16,
        dst_port: u16,
        seq: u32,
        ack: u32,
        flags: u8,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut p = vec![0u8; 20 + payload.len()];
        p[0..2].copy_from_slice(&src_port.to_be_bytes());
        p[2..4].copy_from_slice(&dst_port.to_be_bytes());
        p[4..8].copy_from_slice(&seq.to_be_bytes());
        p[8..12].copy_from_slice(&ack.to_be_bytes());
        p[12] = 5 << 4;
        p[13] = flags;
        p[14..16].copy_from_slice(&4096u16.to_be_bytes());
        p[20..].copy_from_slice(payload);
        let sum = tcp_checksum(src, dst, &p);
        p[16..18].copy_from_slice(&sum.to_be_bytes());
        p
    }

    fn tcp_frame(src: Ipv4Addr, dst: Ipv4Addr, segment: &[u8]) -> Vec<u8> {
        let mut frame = vec![0u8; 14 + 20 + segment.len()];
        frame[..6].copy_from_slice(&[2, 0, 0, 0, 0, 1]);
        frame[6..12].copy_from_slice(&[2, 0, 0, 0, 0, 2]);
        frame[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
        let ip = &mut frame[14..34];
        ip[0] = 0x45;
        ip[2..4].copy_from_slice(&((20 + segment.len()) as u16).to_be_bytes());
        ip[8] = 64;
        ip[9] = 6;
        ip[12..16].copy_from_slice(&src.0);
        ip[16..20].copy_from_slice(&dst.0);
        let sum = checksum(ip);
        ip[10..12].copy_from_slice(&sum.to_be_bytes());
        frame[34..].copy_from_slice(segment);
        frame
    }

    #[test]
    fn tcp_loopback_client_survives_a_dropped_segment() {
        let local = Ipv4Addr([10, 0, 2, 15]);
        let remote = Ipv4Addr([10, 0, 2, 2]);
        let rx = std::rc::Rc::new(std::cell::RefCell::new(VecDeque::new()));
        let tx = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut i = Interface::new(Box::new(SharedMock {
            rx: rx.clone(),
            tx: tx.clone(),
        }));
        i.set_ipv4(local, Ipv4Addr([255, 255, 255, 0]), Some(remote));
        i.learn_arp(remote, [2, 0, 0, 0, 0, 2], 0);
        let id = i.tcp_connect(remote, 40000, 80).unwrap();
        let client_next = i.tcp[id.0 as usize].as_ref().unwrap().send_next;
        let synack = tcp_segment(remote, local, 80, 40000, 700, client_next, 0x12, &[]);
        rx.borrow_mut().push_back(tcp_frame(remote, local, &synack));
        i.poll(1);
        assert_eq!(i.tcp_state(id), Some(TcpState::Established));
        tx.borrow_mut().clear();

        assert_eq!(i.tcp_send(id, b"GET / HTTP/1.1\r\n\r\n", 2), Ok(18));
        let first_tx = tx.borrow_mut().pop().unwrap();
        let first_segment = &first_tx[34..];
        let first_seq = u32::from_be_bytes(first_segment[4..8].try_into().unwrap());
        assert_eq!(&first_segment[20..], b"GET / HTTP/1.1\r\n\r\n");
        // Drop the first segment. The poll timer retransmits the same sequence number.
        i.poll_tcp(2 + TCP_RTO_NS);
        let retry = tx.borrow_mut().pop().unwrap();
        assert_eq!(
            u32::from_be_bytes(retry[38..42].try_into().unwrap()),
            first_seq
        );

        let peer_next = i.tcp[id.0 as usize].as_ref().unwrap().recv_next;
        let client_after = i.tcp[id.0 as usize].as_ref().unwrap().send_next;
        let response = tcp_segment(
            remote,
            local,
            80,
            40000,
            peer_next,
            client_after,
            0x18,
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
        );
        rx.borrow_mut()
            .push_back(tcp_frame(remote, local, &response));
        i.poll(3 + TCP_RTO_NS);
        let mut out = [0u8; 128];
        let n = i.tcp_receive(id, &mut out).unwrap();
        assert_eq!(&out[..n], b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    }

    #[test]
    fn tcp_connect_send_ack_and_retransmit_after_loss() {
        let local = Ipv4Addr([10, 0, 2, 15]);
        let remote = Ipv4Addr([10, 0, 2, 2]);
        let mut i = Interface::new(Box::new(Mock {
            rx: VecDeque::new(),
            tx: vec![],
        }));
        i.set_ipv4(local, Ipv4Addr([255, 255, 255, 0]), Some(remote));
        i.learn_arp(remote, [2, 0, 0, 0, 0, 2], 0);
        let id = i.tcp_connect(remote, 40000, 80).unwrap();
        let client_next = i.tcp[id.0 as usize].as_ref().unwrap().send_next;
        i.process_tcp(
            remote,
            local,
            &tcp_segment(remote, local, 80, 40000, 900, client_next, 0x12, &[]),
        );
        assert_eq!(i.tcp_state(id), Some(TcpState::Established));
        assert_eq!(i.tcp_send(id, b"ok", 1), Ok(2));
        let conn = i.tcp[id.0 as usize].as_ref().unwrap();
        let expected = conn.send_next;
        let peer_next = conn.recv_next;
        i.process_tcp(
            remote,
            local,
            &tcp_segment(remote, local, 80, 40000, peer_next, expected, 0x10, &[]),
        );
        assert_eq!(i.tcp[id.0 as usize].as_ref().unwrap().pending_flags, 0);

        assert_eq!(i.tcp_send(id, b"lost", 10), Ok(4));
        i.poll_tcp(10 + TCP_RTO_NS);
        assert_eq!(i.tcp[id.0 as usize].as_ref().unwrap().retries, 1);
        for attempt in 1..=TCP_MAX_RETRIES {
            let deadline = i.tcp[id.0 as usize].as_ref().unwrap().deadline_ns;
            i.poll_tcp(deadline);
            if attempt == TCP_MAX_RETRIES {
                break;
            }
        }
        assert_eq!(i.tcp_state(id), Some(TcpState::Closed));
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
