#![no_std]
#![no_main]

use aunivra_boot_protocol::{BootInfo, MemoryRegion, MemoryType};
use aunivra_x86_io::{serial_byte, serial_init};
use core::{fmt::Write, panic::PanicInfo};

mod graphics;
mod idt;
mod keyboard;
mod pic;
mod timer;

#[unsafe(no_mangle)]
extern "C" fn _start(boot_info: *const BootInfo) -> ! {
    serial_init();
    serial_line("AUNIVRA: KERNEL_ENTRY");
    idt::install();
    // SAFETY: the loader passes a pointer to a live, initialized BootInfo page.
    let info = unsafe { &*boot_info };
    if info.magic == aunivra_boot_protocol::BOOT_INFO_MAGIC
        && info.version == aunivra_boot_protocol::BOOT_INFO_VERSION
        && info.structure_size as usize == core::mem::size_of::<BootInfo>()
    {
        serial_line("AUNIVRA: BOOT_INFO_OK");
    } else {
        serial_line("AUNIVRA: BOOT_INFO_INVALID");
        halt();
    }
    if cfg!(feature = "test-panic") {
        panic!("deliberate test panic");
    }
    if !report_memory_map(info) {
        halt();
    }
    if graphics::initialize(info) {
        serial_line("AUNIVRA: FRAMEBUFFER_READY");
    } else {
        serial_line("AUNIVRA: FRAMEBUFFER_UNAVAILABLE");
    }
    let info_size_before_teardown = info.kernel_size.div_ceil(4096) * 4096 + info.stack_size;
    let active_tables = remove_identity_map(info.page_table_root_physical);
    serial_write("AUNIVRA: MEMORY_AFTER_TEARDOWN page_tables=0x");
    serial_hex(active_tables);
    serial_write(" image_stack_tables=0x");
    serial_hex(info_size_before_teardown + active_tables);
    serial_line(" reclaimed=0x0000000000000000");
    serial_line("AUNIVRA: IDENTITY_MAP_REMOVED");
    if cfg!(feature = "test-exception") {
        // SAFETY: UD2 deliberately raises #UD after the new IDT is installed.
        unsafe { core::arch::asm!("ud2", options(noreturn, nomem, nostack)) };
    }
    pic::initialize();
    timer::initialize();
    let mut keyboard = keyboard::Keyboard::initialize();
    if keyboard.is_some() {
        serial_line("AUNIVRA: KEYBOARD_READY");
        graphics::print(format_args!("Keyboard: PS/2, US layout. Type to test.\n> "));
    } else {
        serial_line("AUNIVRA: KEYBOARD_UNAVAILABLE");
        graphics::print(format_args!("Keyboard: PS/2 unavailable.\n"));
        serial_line("AUNIVRA: IDLE");
    }
    let mut input_length = 0usize;
    let mut reported_ticks = timer::ticks();
    loop {
        if let Some(keyboard) = keyboard.as_mut() {
            match keyboard.wait_event() {
                Ok(Some(event)) if event.pressed && !event.extended => match event.scan_code {
                    0x1c => {
                        graphics::print(format_args!("\n> "));
                        input_length = 0;
                    }
                    0x0e if input_length != 0 => {
                        graphics::backspace();
                        input_length -= 1;
                    }
                    _ => {
                        if let Some(byte) = event.character {
                            graphics::print(format_args!("{}", byte as char));
                            input_length = input_length.saturating_add(1);
                        }
                    }
                },
                Ok(_) => {}
                Err(keyboard::PollError::ControllerUnavailable) => {
                    serial_line("AUNIVRA: KEYBOARD_CONTROLLER_LOST");
                    graphics::print(format_args!("Keyboard: controller unavailable.\n"));
                    halt();
                }
                Err(keyboard::PollError::DataError) => {
                    serial_line("AUNIVRA: KEYBOARD_DATA_ERROR");
                    graphics::print(format_args!("Keyboard: controller data error.\n"));
                    halt();
                }
                Err(keyboard::PollError::QueueOverflow) => {
                    serial_line("AUNIVRA: KEYBOARD_QUEUE_OVERFLOW");
                    graphics::print(format_args!("Keyboard: input queue overflow.\n"));
                    halt();
                }
            }
        }
        let ticks = timer::ticks();
        if ticks != reported_ticks {
            if reported_ticks == 0 && ticks != 0 {
                serial_line("AUNIVRA: TIMER_TICK");
            }
            if ticks / timer::TICKS_PER_SECOND > reported_ticks / timer::TICKS_PER_SECOND {
                serial_line("AUNIVRA: TIMER_ALIVE");
            }
            reported_ticks = ticks;
        }
        if keyboard.is_none() {
            // No input queue exists on this path; IRQ0 is the wake source.
            unsafe { core::arch::asm!("sti; hlt", options(nostack)) };
        }
    }
}

fn report_memory_map(info: &BootInfo) -> bool {
    const MAX_REGIONS: u64 = 4096;
    if info.memory_map_count == 0 || info.memory_map_count > MAX_REGIONS {
        serial_line("AUNIVRA: MMAP_INVALID");
        return false;
    }
    #[cfg(target_arch = "x86")]
    {
        const IDENTITY_LIMIT: u64 = 0x0040_0000;
        let map_bytes = info
            .memory_map_count
            .saturating_mul(core::mem::size_of::<MemoryRegion>() as u64);
        if info.memory_map_physical >= IDENTITY_LIMIT
            || map_bytes > IDENTITY_LIMIT - info.memory_map_physical
        {
            serial_line("AUNIVRA: MMAP_ADDRESS_UNSUPPORTED");
            return false;
        }
    }
    let minimum_map_bytes = info
        .memory_map_count
        .checked_mul(core::mem::size_of::<MemoryRegion>() as u64);
    if info.page_table_bytes == 0
        || info.page_table_bytes & 0xfff != 0
        || info.boot_info_bytes == 0
        || minimum_map_bytes.is_none_or(|minimum| info.memory_map_bytes < minimum)
    {
        serial_line("AUNIVRA: MEMORY_ACCOUNTING_INVALID");
        return false;
    }
    let regions = info.memory_map_physical as *const MemoryRegion;
    serial_write("AUNIVRA: MMAP_COUNT=0x");
    serial_hex(info.memory_map_count);
    serial_write("\n");

    let mut usable = 0u64;
    let mut reserved = 0u64;
    let mut kernel_image = 0u64;
    let mut kernel_stack = 0u64;
    let mut boot_info = 0u64;
    let mut loader_reclaimable = 0u64;
    let mut previous: Option<(u64, u32, u32)> = None;
    for index in 0..info.memory_map_count as usize {
        // SAFETY: loader supplies an identity-mapped array with this count.
        let region = unsafe { &*regions.add(index) };
        let Some(region_end) = region.physical_base.checked_add(region.length) else {
            serial_line("AUNIVRA: MMAP_INVALID_RANGE");
            return false;
        };
        if region.length == 0 {
            serial_line("AUNIVRA: MMAP_INVALID_RANGE");
            return false;
        }
        if let Some((previous_end, previous_kind, previous_attributes)) = previous {
            if region.physical_base < previous_end {
                serial_line("AUNIVRA: MMAP_OVERLAP");
                return false;
            }
            if region.physical_base == previous_end
                && region.kind == previous_kind
                && region.attributes == previous_attributes
            {
                serial_line("AUNIVRA: MMAP_NOT_COALESCED");
                return false;
            }
        }
        previous = Some((region_end, region.kind, region.attributes));
        let total = match region.kind {
            kind if kind == MemoryType::Usable as u32 => Some(&mut usable),
            kind if kind == MemoryType::Reserved as u32 => Some(&mut reserved),
            kind if kind == MemoryType::KernelImage as u32 => Some(&mut kernel_image),
            kind if kind == MemoryType::KernelStack as u32 => Some(&mut kernel_stack),
            kind if kind == MemoryType::BootInfo as u32 => Some(&mut boot_info),
            kind if kind == MemoryType::LoaderReclaimable as u32 => Some(&mut loader_reclaimable),
            kind if kind == MemoryType::AcpiReclaimable as u32
                || kind == MemoryType::AcpiNvs as u32
                || kind == MemoryType::Framebuffer as u32
                || kind == MemoryType::BadMemory as u32 =>
            {
                None
            }
            _ => {
                serial_line("AUNIVRA: MMAP_UNKNOWN_TYPE");
                return false;
            }
        };
        if let Some(total) = total {
            let Some(sum) = total.checked_add(region.length) else {
                serial_line("AUNIVRA: MMAP_TOTAL_OVERFLOW");
                return false;
            };
            *total = sum;
        }
        serial_write("AUNIVRA: MMAP base=0x");
        serial_hex(region.physical_base);
        serial_write(" len=0x");
        serial_hex(region.length);
        serial_write(" type=0x");
        serial_hex(region.kind as u64);
        serial_write("\n");
    }
    serial_write("AUNIVRA: MMAP_TOTAL usable=0x");
    serial_hex(usable);
    serial_write(" reserved=0x");
    serial_hex(reserved);
    serial_write(" kernel_image=0x");
    serial_hex(kernel_image);
    serial_write(" kernel_stack=0x");
    serial_hex(kernel_stack);
    serial_write(" page_tables=0x");
    serial_hex(info.page_table_bytes);
    serial_write(" boot_info=0x");
    serial_hex(info.boot_info_bytes);
    serial_write(" memory_map=0x");
    serial_hex(info.memory_map_bytes);
    serial_write(" loader_reclaimable_classified=0x");
    serial_hex(loader_reclaimable);
    serial_write(" owned_tracked=0x");
    let Some(owned) = kernel_image
        .checked_add(kernel_stack)
        .and_then(|total| total.checked_add(info.page_table_bytes))
        .and_then(|total| total.checked_add(info.boot_info_bytes))
        .and_then(|total| total.checked_add(info.memory_map_bytes))
    else {
        serial_line("AUNIVRA: MMAP_TOTAL_OVERFLOW");
        return false;
    };
    serial_hex(owned);
    serial_write("\n");
    true
}

fn remove_identity_map(root_physical: u64) -> u64 {
    let root_out_of_range = {
        #[cfg(target_arch = "x86_64")]
        {
            root_physical >= 0x1_0000_0000
        }
        #[cfg(target_arch = "x86")]
        {
            root_physical >= 0x0040_0000
        }
    };
    if root_physical == 0 || root_physical & 0xfff != 0 || root_out_of_range {
        serial_line("AUNIVRA: PAGING_ROOT_INVALID");
        halt();
    }
    // The loaders create trees without shared table pages. Count the root
    // and the hierarchy reachable through retained entries while physical
    // table pointers are still accessible.
    #[cfg(target_arch = "x86_64")]
    let pages = count_tables64(root_physical, 4, 256);
    #[cfg(target_arch = "x86")]
    // SAFETY: the loader owns the aligned, identity-mapped directory.
    let pages = unsafe {
        let directory = core::slice::from_raw_parts(root_physical as *const u32, 1024);
        1 + directory[1..]
            .iter()
            .filter(|&&entry| entry & 0x81 == 1)
            .count() as u64
    };
    #[cfg(target_arch = "x86_64")]
    // SAFETY: root is the physical PML4 page the loader handed to the kernel.
    unsafe {
        core::ptr::write_bytes(root_physical as *mut u64, 0, 256);
        core::arch::asm!("mov cr3, {root}", root = in(reg) root_physical, options(nostack, preserves_flags));
    }
    #[cfg(target_arch = "x86")]
    // SAFETY: root is the physical page directory supplied by the BIOS loader.
    unsafe {
        (root_physical as *mut u32).write(0);
        core::arch::asm!("mov cr3, eax", in("eax") root_physical as u32, options(nostack, preserves_flags));
    }
    pages * 4096
}

#[cfg(target_arch = "x86_64")]
fn count_tables64(physical: u64, level: usize, first_entry: usize) -> u64 {
    if level == 1 {
        return 1;
    }
    // SAFETY: trusted loaders allocate all paging structures in the low
    // identity aperture, outside the excluded image and stack aliases.
    let entries = unsafe { core::slice::from_raw_parts(physical as *const u64, 512) };
    let mut pages = 1;
    for &entry in &entries[first_entry..] {
        // Intel SDM Vol. 3A, 4.5: PS marks leaves in the PD and PDPT.
        if entry & 0x81 == 1 {
            pages += count_tables64(entry & 0x000f_ffff_ffff_f000, level - 1, 0);
        }
    }
    pages
}

fn halt() -> ! {
    loop {
        // SAFETY: terminal kernel path with interrupts disabled.
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack));
        }
    }
}

fn serial_line(text: &str) {
    serial_write(text);
    serial_byte(b'\n');
}

fn serial_write(text: &str) {
    for byte in text.bytes() {
        serial_byte(byte);
    }
}

fn serial_hex(value: u64) {
    for shift in (0..16).rev() {
        let digit = ((value >> (shift * 4)) & 0xf) as u8;
        let byte = if digit < 10 {
            b'0' + digit
        } else {
            b'a' + digit - 10
        };
        serial_byte(byte);
    }
}

struct SerialWriter;
impl core::fmt::Write for SerialWriter {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        serial_write(text);
        Ok(())
    }
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    serial_line("AUNIVRA: PANIC");
    let _ = write!(SerialWriter, "{}", info.message());
    if let Some(location) = info.location() {
        let _ = write!(SerialWriter, " at {}:{}", location.file(), location.line());
    }
    serial_write("\n");
    #[cfg(feature = "test-panic")]
    {
        // SAFETY: QEMU's isa-debug-exit device is installed by the run script.
        unsafe {
            core::arch::asm!(
                "out dx, eax",
                in("dx") 0xf4u16,
                in("eax") 2u32,
                options(nomem, nostack, preserves_flags)
            );
        }
    }
    loop {
        // SAFETY: same ring-0 halt path as the normal stop condition.
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack));
        }
    }
}
