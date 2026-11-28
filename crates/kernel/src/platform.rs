//! Platform status, RTC, and power control helpers used by system services.

use aion_boot_protocol::BootInfo;
use alloc::vec::Vec;
use core::{arch::x86_64::__cpuid, ptr};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WallClock {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Clone, Copy, Default)]
struct PowerInfo {
    pm1a: Gas,
    pm1b: Gas,
    pm1_len: u8,
    sleep_a: u16,
    sleep_b: u16,
    reset: Gas,
    reset_value: u8,
}

#[derive(Clone, Copy, Default)]
struct Gas {
    space: u8,
    width: u8,
    address: u64,
}

static mut POWER: PowerInfo = PowerInfo {
    pm1a: Gas {
        space: 0,
        width: 0,
        address: 0,
    },
    pm1b: Gas {
        space: 0,
        width: 0,
        address: 0,
    },
    pm1_len: 0,
    sleep_a: 0,
    sleep_b: 0,
    reset: Gas {
        space: 0,
        width: 0,
        address: 0,
    },
    reset_value: 0,
};
static mut CLOCK_BASE: Option<WallClock> = None;
static mut CLOCK_BASE_NS: u64 = 0;

pub fn init(info: &BootInfo) {
    let power = discover_power(info.acpi_rsdp_physical).unwrap_or_default();
    // SAFETY: single-threaded boot initialization before system services start.
    unsafe {
        ptr::addr_of_mut!(POWER).write(power);
    }
    let mut writer = crate::SerialWriter;
    let _ = core::fmt::Write::write_fmt(
        &mut writer,
        format_args!(
            "AION: PLATFORM_READY acpi_s5={} rtc={}\n",
            u8::from(power.pm1a.address != 0),
            u8::from(read_wall_clock().is_some())
        ),
    );
}

pub fn uptime_ns() -> u64 {
    crate::hal::now_ns()
}

/// Return total managed RAM, allocated RAM, and free RAM in bytes.
pub fn memory() -> (u64, u64, u64) {
    let allocator = crate::mm::allocator();
    let total = allocator.managed_bytes();
    let free = allocator.free_bytes();
    (total, total.saturating_sub(free), free)
}

pub fn cpu_brand() -> [u8; 48] {
    let mut brand = [0u8; 48];
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return brand;
    }
    for leaf in 0x8000_0002..=0x8000_0004 {
        let value = __cpuid(leaf);
        let words = [value.eax, value.ebx, value.ecx, value.edx];
        let start = (leaf - 0x8000_0002) as usize * 16;
        for (word_index, word) in words.into_iter().enumerate() {
            brand[start + word_index * 4..start + word_index * 4 + 4]
                .copy_from_slice(&word.to_le_bytes());
        }
    }
    brand
}

/// Read the CMOS real-time clock, returning its current local wall time.
pub fn read_wall_clock() -> Option<WallClock> {
    for _ in 0..100_000 {
        if cmos_read(0x0a) & 0x80 == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    let before = rtc_sample()?;
    for _ in 0..100_000 {
        if cmos_read(0x0a) & 0x80 == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    let after = rtc_sample()?;
    if before != after {
        return None;
    }
    let status_b = cmos_read(0x0b);
    let mut second = after[0];
    let mut minute = after[1];
    let mut hour = after[2];
    let mut day = after[3];
    let mut month = after[4];
    let mut year = after[5];
    let mut century = after[6];
    let pm = hour & 0x80 != 0;
    hour &= 0x7f;
    if status_b & 0x04 == 0 {
        second = bcd(second);
        minute = bcd(minute);
        hour = bcd(hour);
        day = bcd(day);
        month = bcd(month);
        year = bcd(year);
        century = bcd(century);
    }
    if status_b & 0x02 == 0 {
        hour %= 12;
        if pm {
            hour += 12;
        }
    }
    if century == 0 {
        century = 20;
    }
    Some(WallClock {
        year: u16::from(century) * 100 + u16::from(year),
        month,
        day,
        hour,
        minute,
        second,
    })
}

/// Snapshot the RTC after the monotonic TSC clock has been initialized.
pub fn init_wall_clock() {
    let clock = read_wall_clock();
    unsafe {
        CLOCK_BASE = clock;
        CLOCK_BASE_NS = crate::hal::now_ns();
    }
}

/// Wall time as (hour, minute, second), advanced from the boot RTC snapshot.
pub fn wall_clock() -> (u8, u8, u8) {
    let (base, base_ns) = unsafe { (CLOCK_BASE, CLOCK_BASE_NS) };
    let Some(base) = base else {
        return (0, 0, 0);
    };
    let elapsed = crate::hal::now_ns().saturating_sub(base_ns) / 1_000_000_000;
    let seconds = (u64::from(base.hour) * 3600
        + u64::from(base.minute) * 60
        + u64::from(base.second)
        + elapsed)
        % 86_400;
    (
        (seconds / 3600) as u8,
        ((seconds / 60) % 60) as u8,
        (seconds % 60) as u8,
    )
}

/// Request ACPI S5 and halt if firmware does not power the machine off.
pub fn shutdown() -> ! {
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
    }
    // SAFETY: POWER is immutable after boot initialization.
    let power = unsafe { ptr::addr_of!(POWER).read() };
    if power.pm1a.address != 0 {
        if power.pm1b.address != 0 {
            write_gas(power.pm1b, power.pm1_len, power.sleep_b | (1 << 13));
        }
        write_gas(power.pm1a, power.pm1_len, power.sleep_a | (1 << 13));
    }
    halt_forever()
}

/// Reboot using the ACPI reset register, chipset reset port, then 8042.
pub fn reboot() -> ! {
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
    }
    // SAFETY: POWER is immutable after boot initialization.
    let power = unsafe { ptr::addr_of!(POWER).read() };
    if power.reset.address != 0 {
        write_gas(power.reset, 1, u16::from(power.reset_value));
    }
    unsafe {
        aion_x86_io::outb(0xcf9, 0x02);
        aion_x86_io::outb(0xcf9, 0x06);
        aion_x86_io::outb(0x64, 0xfe);
    }
    halt_forever()
}

fn discover_power(rsdp: u64) -> Option<PowerInfo> {
    if rsdp == 0 {
        return None;
    }
    let rsdp_bytes = bytes(rsdp, 36)?;
    if &rsdp_bytes[..8] != b"RSD PTR " || checksum(&rsdp_bytes[..20]) != 0 {
        return None;
    }
    let revision = rsdp_bytes[15];
    let root = if revision >= 2 {
        let length = u32::from_le_bytes(rsdp_bytes[20..24].try_into().ok()?) as usize;
        if !(36..=4096).contains(&length) {
            return None;
        }
        let extended = bytes(rsdp, length)?;
        if checksum(&extended) != 0 {
            return None;
        }
        u64::from_le_bytes(rsdp_bytes[24..32].try_into().ok()?)
    } else {
        u64::from(u32::from_le_bytes(rsdp_bytes[16..20].try_into().ok()?))
    };
    let is_xsdt = revision >= 2;
    let root_header = bytes(root, 36)?;
    let root_len = u32::from_le_bytes(root_header[4..8].try_into().ok()?) as usize;
    if !(36..=1_048_576).contains(&root_len) {
        return None;
    }
    let root_table = bytes(root, root_len)?;
    if checksum(&root_table) != 0
        || (is_xsdt && &root_table[..4] != b"XSDT")
        || (!is_xsdt && &root_table[..4] != b"RSDT")
        || !(root_table.len() - 36).is_multiple_of(if is_xsdt { 8 } else { 4 })
    {
        return None;
    }
    let stride = if is_xsdt { 8 } else { 4 };
    for entry in root_table[36..].chunks_exact(stride) {
        let address = if is_xsdt {
            u64::from_le_bytes(entry.try_into().ok()?)
        } else {
            u64::from(u32::from_le_bytes(entry.try_into().ok()?))
        };
        let header = bytes(address, 36)?;
        if &header[..4] != b"FACP" {
            continue;
        }
        let length = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
        if !(116..=1_048_576).contains(&length) {
            continue;
        }
        let fadt = bytes(address, length)?;
        if checksum(&fadt) != 0 {
            continue;
        }
        return parse_fadt(&fadt);
    }
    None
}

fn parse_fadt(fadt: &[u8]) -> Option<PowerInfo> {
    let dsdt = if fadt.len() >= 148 {
        let extended = u64::from_le_bytes(fadt[140..148].try_into().ok()?);
        if extended != 0 {
            extended
        } else {
            u64::from(u32::from_le_bytes(fadt[40..44].try_into().ok()?))
        }
    } else {
        u64::from(u32::from_le_bytes(fadt[40..44].try_into().ok()?))
    };
    let length = u32::from_le_bytes(bytes(dsdt + 4, 4)?.try_into().ok()?) as usize;
    if !(36..=1_048_576).contains(&length) {
        return None;
    }
    let dsdt_table = bytes(dsdt, length)?;
    if &dsdt_table[..4] != b"DSDT" || checksum(&dsdt_table) != 0 {
        return None;
    }
    let (typ_a, typ_b) = find_s5(&dsdt_table[36..])?;

    let legacy_a = u64::from(u32::from_le_bytes(fadt[64..68].try_into().ok()?));
    let legacy_b = u64::from(u32::from_le_bytes(fadt[68..72].try_into().ok()?));
    let mut pm1a = Gas {
        space: 1,
        width: 16,
        address: legacy_a,
    };
    let mut pm1b = Gas {
        space: 1,
        width: 16,
        address: legacy_b,
    };
    if fadt.len() >= 196 {
        let ext_a = parse_gas(&fadt[172..184])?;
        let ext_b = parse_gas(&fadt[184..196])?;
        if ext_a.address != 0 {
            pm1a = ext_a;
        }
        if ext_b.address != 0 {
            pm1b = ext_b;
        }
    }
    let mut reset = Gas::default();
    let mut reset_value = 0;
    if fadt.len() >= 129 {
        reset = parse_gas(&fadt[116..128])?;
        reset_value = fadt[128];
    }
    Some(PowerInfo {
        pm1a,
        pm1b,
        pm1_len: if fadt.len() > 89 { fadt[89] } else { 2 },
        sleep_a: u16::from(typ_a) << 10,
        sleep_b: u16::from(typ_b) << 10,
        reset,
        reset_value,
    })
}

fn find_s5(aml: &[u8]) -> Option<(u8, u8)> {
    for index in 0..=aml.len().saturating_sub(6) {
        let name_len = if aml[index..].starts_with(&[0x08, b'\\', b'_', b'S', b'5', b'_']) {
            6
        } else if aml[index..].starts_with(&[0x08, b'_', b'S', b'5', b'_']) {
            5
        } else {
            continue;
        };
        let mut cursor = index + name_len;
        if aml.get(cursor).copied()? != 0x12 {
            continue;
        }
        cursor += 1;
        let (pkg_len, used) = decode_pkg_length(&aml[cursor..])?;
        cursor += used;
        let end = cursor.checked_add(pkg_len)?.min(aml.len());
        let count = *aml.get(cursor)?;
        cursor += 1;
        if count < 2 || cursor >= end {
            continue;
        }
        let (a, used_a) = decode_integer(&aml[cursor..end])?;
        cursor += used_a;
        let (b, _) = decode_integer(&aml[cursor..end])?;
        if a <= 7 && b <= 7 {
            return Some((a as u8, b as u8));
        }
    }
    None
}

fn decode_pkg_length(bytes: &[u8]) -> Option<(usize, usize)> {
    let lead = *bytes.first()?;
    let following = usize::from(lead >> 6);
    if following == 0 {
        Some((usize::from(lead & 0x3f), 1))
    } else {
        if following > 3 || bytes.len() <= following {
            return None;
        }
        let mut length = usize::from(lead & 0x0f);
        for index in 0..following {
            length |= usize::from(bytes[index + 1]) << (4 + index * 8);
        }
        Some((length, following + 1))
    }
}

fn decode_integer(bytes: &[u8]) -> Option<(u64, usize)> {
    match *bytes.first()? {
        0x00 => Some((0, 1)),
        0x01 => Some((1, 1)),
        0x0a => Some((u64::from(*bytes.get(1)?), 2)),
        0x0b => Some((
            u64::from(u16::from_le_bytes(bytes.get(1..3)?.try_into().ok()?)),
            3,
        )),
        0x0c => Some((
            u64::from(u32::from_le_bytes(bytes.get(1..5)?.try_into().ok()?)),
            5,
        )),
        0x0e => Some((u64::from_le_bytes(bytes.get(1..9)?.try_into().ok()?), 9)),
        _ => None,
    }
}

fn parse_gas(bytes: &[u8]) -> Option<Gas> {
    Some(Gas {
        space: *bytes.first()?,
        width: *bytes.get(1)?,
        address: u64::from_le_bytes(bytes.get(4..12)?.try_into().ok()?),
    })
}

fn write_gas(gas: Gas, fallback_width: u8, value: u16) {
    if gas.address == 0 {
        return;
    }
    let width = gas.width.max(fallback_width).div_ceil(8) as usize;
    if gas.space == 1 {
        // SAFETY: ACPI described this as a system I/O port.
        unsafe {
            if width <= 1 {
                aion_x86_io::outb(gas.address as u16, value as u8);
            } else {
                aion_x86_io::outw(gas.address as u16, value);
            }
        }
    } else if gas.space == 0 {
        if let Some(mapped) = crate::mm::map_mmio(gas.address, width.max(1)) {
            // SAFETY: ACPI described this as a writable system-memory register.
            unsafe {
                if width >= 2 {
                    mapped.cast::<u16>().write_volatile(value);
                } else {
                    mapped.write_volatile(value as u8);
                }
            }
        }
    }
}

fn bytes(address: u64, length: usize) -> Option<Vec<u8>> {
    if address == 0 || length == 0 || length > 1_048_576 {
        return None;
    }
    if address.checked_add(length as u64)? > crate::mm::phys_map_end() {
        return None;
    }
    let pointer = crate::mm::phys_to_virt(address);
    // SAFETY: firmware addresses are within the installed direct physical map;
    // callers validate table lengths before reading complete ACPI structures.
    Some(unsafe { core::slice::from_raw_parts(pointer, length) }.to_vec())
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte))
}
fn bcd(value: u8) -> u8 {
    (value & 0x0f) + ((value >> 4) * 10)
}

fn cmos_read(register: u8) -> u8 {
    unsafe {
        aion_x86_io::outb(0x70, register);
        aion_x86_io::inb(0x71)
    }
}

fn rtc_sample() -> Option<[u8; 7]> {
    for _ in 0..100_000 {
        if cmos_read(0x0a) & 0x80 == 0 {
            return Some([
                cmos_read(0),
                cmos_read(2),
                cmos_read(4),
                cmos_read(7),
                cmos_read(8),
                cmos_read(9),
                cmos_read(0x32),
            ]);
        }
        core::hint::spin_loop();
    }
    None
}

fn halt_forever() -> ! {
    loop {
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack));
        }
    }
}
