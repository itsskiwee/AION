use aunivra_boot_protocol::{MemoryRegion, MemoryType};

use crate::firmware_mapping::Window;

const SDT_HEADER: u64 = 36;
pub const MAX_IO_APICS: usize = 8;

#[derive(Clone, Copy, Default)]
pub struct IoApic {
    pub physical: u64,
    pub first_gsi: u32,
}

#[derive(Clone, Copy)]
pub struct Route {
    pub gsi: u32,
    pub flags: u32,
}

pub const ISA_IRQS: [u8; 3] = [0, 1, 12];

pub struct Madt {
    pub local_apic: u64,
    pub io_apics: [IoApic; MAX_IO_APICS],
    pub io_count: usize,
    pub routes: [Route; ISA_IRQS.len()],
    pub legacy_pic: bool,
}

pub fn discover(window: &mut Window, regions: &[MemoryRegion], rsdp: u64) -> Option<Madt> {
    let mut reader = Reader { window, regions };
    let madt = reader
        .find_madt(rsdp)
        .and_then(|(base, size)| reader.madt(base, size));
    reader.window.clear_firmware_page();
    madt
}

struct Reader<'a> {
    window: &'a mut Window,
    regions: &'a [MemoryRegion],
}

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self, base: u64) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        self.window.read(base, &mut bytes)?;
        Some(bytes)
    }

    fn firmware_range(&self, base: u64, size: u64) -> bool {
        let Some(end) = base.checked_add(size) else {
            return false;
        };
        if base == 0 || size == 0 {
            return false;
        }
        let mut cursor = base;
        for region in self.regions {
            let region_end = region.physical_base + region.length;
            if region_end <= cursor {
                continue;
            }
            if region.physical_base > cursor
                || !matches!(region.kind, k if k == MemoryType::AcpiReclaimable as u32
                    || k == MemoryType::AcpiNvs as u32 || k == MemoryType::Reserved as u32)
            {
                break;
            }
            cursor = region_end;
            if cursor >= end {
                return true;
            }
        }
        false
    }

    fn checksum(&mut self, mut base: u64, mut size: u64) -> Option<()> {
        let mut bytes = [0; 128];
        let mut sum = 0u8;
        while size != 0 {
            let count = size.min(bytes.len() as u64) as usize;
            self.window.read(base, &mut bytes[..count])?;
            for &byte in &bytes[..count] {
                sum = sum.wrapping_add(byte);
            }
            base += count as u64;
            size -= count as u64;
        }
        (sum == 0).then_some(())
    }

    fn find_madt(&mut self, rsdp: u64) -> Option<(u64, u64)> {
        // The BIOS search validates the legacy checksum before handing over
        // an RSDP in the ROM or EBDA, which may be absent from the memory map.
        let bios_area = (0x80000..=0x9ffdc).contains(&rsdp) || (0xe0000..=0xfffdc).contains(&rsdp);
        if !bios_area && !self.firmware_range(rsdp, 20) {
            return None;
        }
        let legacy = self.bytes::<20>(rsdp)?;
        if &legacy[..8] != b"RSD PTR " {
            return None;
        }
        self.checksum(rsdp, 20)?;
        let rsdt = u64::from(dword(&legacy[16..]));
        if legacy[15] >= 2 && (bios_area || self.firmware_range(rsdp, 36)) {
            let extended = self.bytes::<16>(rsdp + 20)?;
            let size = u64::from(dword(&extended));
            if size == 36 || ((37..=4096).contains(&size) && self.firmware_range(rsdp, size)) {
                self.checksum(rsdp, size)?;
                let xsdt = qword(&extended[4..]);
                if let Some(madt) = self.search_root(xsdt, *b"XSDT", 8) {
                    return Some(madt);
                }
            }
        }
        self.search_root(rsdt, *b"RSDT", 4)
    }

    fn table_size(&mut self, base: u64, signature: [u8; 4]) -> Option<u64> {
        if !self.firmware_range(base, SDT_HEADER) {
            return None;
        }
        let header = self.bytes::<8>(base)?;
        let size = u64::from(dword(&header[4..]));
        if header[..4] != signature
            || !(SDT_HEADER..=1024 * 1024).contains(&size)
            || !self.firmware_range(base, size)
        {
            return None;
        }
        self.checksum(base, size)?;
        Some(size)
    }

    fn search_root(&mut self, root: u64, signature: [u8; 4], stride: u64) -> Option<(u64, u64)> {
        let size = self.table_size(root, signature)?;
        if !(size - SDT_HEADER).is_multiple_of(stride) {
            return None;
        }
        for offset in (SDT_HEADER..size).step_by(stride as usize) {
            let address = if stride == 8 {
                qword(&self.bytes::<8>(root + offset)?)
            } else {
                u64::from(dword(&self.bytes::<4>(root + offset)?))
            };
            if let Some(size) = self.table_size(address, *b"APIC") {
                return Some((address, size));
            }
        }
        None
    }

    fn madt(&mut self, base: u64, size: u64) -> Option<Madt> {
        if size < 44 {
            return None;
        }
        let header = self.bytes::<8>(base + SDT_HEADER)?;
        let mut madt = Madt {
            local_apic: u64::from(dword(&header)),
            io_apics: [IoApic::default(); MAX_IO_APICS],
            io_count: 0,
            routes: ISA_IRQS.map(|irq| Route {
                gsi: u32::from(irq),
                flags: 0,
            }),
            legacy_pic: dword(&header[4..]) & 1 != 0,
        };
        let mut overrides = [false; ISA_IRQS.len()];
        let mut local_override = false;
        let mut offset = 44;
        while offset < size {
            if size - offset < 2 {
                return None;
            }
            let [kind, length] = self.bytes::<2>(base + offset)?;
            let length = u64::from(length);
            if length < 2 || length > size - offset {
                return None;
            }
            match kind {
                1 => {
                    if length < 12 || madt.io_count == MAX_IO_APICS {
                        return None;
                    }
                    let bytes = self.bytes::<8>(base + offset + 4)?;
                    madt.io_apics[madt.io_count] = IoApic {
                        physical: u64::from(dword(&bytes)),
                        first_gsi: dword(&bytes[4..]),
                    };
                    madt.io_count += 1;
                }
                2 => {
                    if length < 10 {
                        return None;
                    }
                    let bytes = self.bytes::<8>(base + offset + 2)?;
                    if bytes[0] == 0
                        && let Some(index) = ISA_IRQS.iter().position(|&irq| irq == bytes[1])
                    {
                        let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
                        let polarity = flags & 3;
                        let trigger = (flags >> 2) & 3;
                        if overrides[index] || polarity == 2 || trigger == 2 || flags >> 4 != 0 {
                            return None;
                        }
                        overrides[index] = true;
                        madt.routes[index] = Route {
                            gsi: dword(&bytes[2..]),
                            flags: (u32::from(polarity == 3) << 13)
                                | (u32::from(trigger == 3) << 15),
                        };
                    }
                }
                5 => {
                    if length < 12 || local_override {
                        return None;
                    }
                    local_override = true;
                    madt.local_apic = qword(&self.bytes::<8>(base + offset + 4)?);
                }
                _ => {}
            }
            offset += length;
        }
        (madt.io_count != 0).then_some(madt)
    }
}

fn dword(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn qword(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[..8].try_into().unwrap())
}
