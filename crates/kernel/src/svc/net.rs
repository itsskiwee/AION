//! Poll-driven network service: virtio-net, DHCP and runtime status.
use aion_abi::{Event, EventBus, NetState, Service};
use aion_net::{DhcpState, Interface};
use aion_nic::VirtioNet;
use alloc::{boxed::Box, format, string::String};
use core::fmt::Write;
use core::sync::atomic::{AtomicU64, Ordering};

static STATUS: AtomicU64 = AtomicU64::new(0);
const OFFLINE: u64 = 0;
const CONNECTING: u64 = 1;

/// Current connection state used by Settings, Taskbar, and the HTTP host.
pub fn status() -> String {
    match STATUS.load(Ordering::Relaxed) {
        OFFLINE => String::from("offline"),
        CONNECTING => String::from("connecting"),
        encoded => {
            let ip = (encoded - 2) as u32;
            format!(
                "{}.{}.{}.{}",
                ip >> 24,
                (ip >> 16) & 255,
                (ip >> 8) & 255,
                ip & 255
            )
        }
    }
}

pub fn create() -> Option<Box<dyn Service>> {
    let device = VirtioNet::probe(crate::pci::get(), crate::hal::get());
    let mut interface = device.map(|dev| {
        let mut iface = Interface::new(Box::new(dev));
        iface.start_dhcp(crate::hal::get().random_u64() as u32, crate::hal::now_ns());
        iface
    });
    if let Some(iface) = interface.as_ref() {
        let mac = iface.mac();
        let mut log = crate::SerialWriter;
        let _ = writeln!(
            log,
            "AION: NIC_READY driver=virtio-net mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
        );
        STATUS.store(CONNECTING, Ordering::Relaxed);
    } else {
        let _ = writeln!(
            crate::SerialWriter,
            "AION: NIC_UNAVAILABLE reason=no_supported_pci_device"
        );
        STATUS.store(OFFLINE, Ordering::Relaxed);
    }
    Some(Box::new(NetService {
        interface: interface.take(),
        online_ip: None,
        offline_reported: false,
        connect_reported: false,
    }))
}

struct NetService {
    interface: Option<Interface>,
    online_ip: Option<[u8; 4]>,
    offline_reported: bool,
    connect_reported: bool,
}

impl Service for NetService {
    fn name(&self) -> &'static str {
        "net"
    }

    fn poll(&mut self, now_ns: u64, bus: &mut dyn EventBus) {
        let Some(interface) = self.interface.as_mut() else {
            if !self.offline_reported {
                bus.publish(Event::Net(NetState::Offline));
                bus.publish(Event::Status {
                    key: "net",
                    value: String::from("offline"),
                });
                self.offline_reported = true;
            }
            return;
        };
        interface.poll(now_ns);
        crate::desktop::net::poll(interface, now_ns);
        if !self.connect_reported && self.online_ip.is_none() {
            bus.publish(Event::Net(NetState::Connecting));
            bus.publish(Event::Status {
                key: "net",
                value: String::from("connecting"),
            });
            self.connect_reported = true;
        }
        if let Some(lease) = interface.dhcp_lease() {
            let ip = lease.address.0;
            if self.online_ip != Some(ip) {
                self.online_ip = Some(ip);
                STATUS.store(u64::from(u32::from_be_bytes(ip)) + 2, Ordering::Relaxed);
                let mut log = crate::SerialWriter;
                let _ = writeln!(
                    log,
                    "AION: NET_DHCP_LEASE ip={}.{}.{}.{} gateway={}.{}.{}.{} dns={}",
                    ip[0],
                    ip[1],
                    ip[2],
                    ip[3],
                    lease.gateway.map(|x| x.0[0]).unwrap_or(0),
                    lease.gateway.map(|x| x.0[1]).unwrap_or(0),
                    lease.gateway.map(|x| x.0[2]).unwrap_or(0),
                    lease.gateway.map(|x| x.0[3]).unwrap_or(0),
                    lease
                        .dns
                        .map(|x| format!("{}.{}.{}.{}", x.0[0], x.0[1], x.0[2], x.0[3]))
                        .unwrap_or_else(|| String::from("none"))
                );
                bus.publish(Event::Net(NetState::Online { ip }));
                bus.publish(Event::Status {
                    key: "net",
                    value: status(),
                });
            }
        } else if matches!(
            interface.dhcp_state(),
            DhcpState::Selecting | DhcpState::Requesting | DhcpState::Renewing
        ) {
            STATUS.store(CONNECTING, Ordering::Relaxed);
        } else if self.online_ip.take().is_some() {
            STATUS.store(CONNECTING, Ordering::Relaxed);
            bus.publish(Event::Net(NetState::Connecting));
            bus.publish(Event::Status {
                key: "net",
                value: String::from("connecting"),
            });
        }
    }
}
