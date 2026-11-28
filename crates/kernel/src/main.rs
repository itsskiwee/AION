#![no_std]
#![no_main]

extern crate alloc;

use aion_boot_protocol::{BootInfo, MemoryRegion, MemoryType};
use aion_x86_io::{serial_byte, serial_init};
use core::{fmt::Write, panic::PanicInfo};

mod acpi;
mod boot_files;
pub mod cpu;
mod emergency_stack;
mod firmware_mapping;
pub mod graphics;
mod hal;
mod idt;
mod input;
mod interrupt_controller;
mod irq;
mod keyboard;
mod mm;
pub mod modules;
mod mouse;
mod page_allocator;
mod paging;
mod panic_screen;
mod pci;
mod pic;
pub mod platform;
mod shell;
mod svc;
mod timer;
#[cfg(target_arch = "x86_64")]
mod user_process;

pub(crate) static mut PAGE_ALLOCATOR: page_allocator::PageAllocator =
    page_allocator::PageAllocator::new();

#[unsafe(no_mangle)]
extern "C" fn _start(boot_info: *const BootInfo) -> ! {
    serial_init();
    serial_line("AION: KERNEL_ENTRY");
    idt::install();
    serial_line("AION: IDT_READY");
    cpu::init();
    // SAFETY: the loader passes a pointer to a live, initialized BootInfo page.
    let info = unsafe { &*boot_info };
    if info.magic == aion_boot_protocol::BOOT_INFO_MAGIC
        && info.version == aion_boot_protocol::BOOT_INFO_VERSION
        && info.structure_size as usize == core::mem::size_of::<BootInfo>()
    {
        serial_line("AION: BOOT_INFO_OK");
    } else {
        serial_line("AION: BOOT_INFO_INVALID");
        halt();
    }
    platform::init(info);
    if cfg!(feature = "test-panic") {
        panic!("deliberate test panic");
    }
    if !report_memory_map(info) {
        halt();
    }
    #[cfg(feature = "test-allocator")]
    {
        if let Err(stage) = page_allocator::self_test() {
            serial_write("AION: PAGE_ALLOCATOR_TEST_FAILED stage=0x");
            serial_hex(stage as u64);
            serial_write("\n");
            panic!("physical page allocator fixture failed");
        }
        serial_line("AION: PAGE_ALLOCATOR_TESTS_OK");
    }
    let memory_map = info.memory_map_physical as *const MemoryRegion;
    // SAFETY: the map was validated and is identity mapped until the kernel
    // removes the low mapping below. The allocator is initialized before IRQs
    // and is only accessed by the kernel main path.
    let allocator = unsafe { &mut *core::ptr::addr_of_mut!(PAGE_ALLOCATOR) };
    // SAFETY: report_memory_map validated the map bounds and region ordering.
    let regions =
        unsafe { core::slice::from_raw_parts(memory_map, info.memory_map_count as usize) };
    if allocator.initialize(regions).is_err() {
        panic!("physical page allocator initialization failed");
    }
    serial_write("AION: PAGE_ALLOCATOR_READY usable=0x");
    serial_hex(allocator.free_bytes());
    serial_write(" reclaimable=0x");
    serial_hex(allocator.reclaimable_bytes());
    serial_write(" managed=0x");
    serial_hex(allocator.managed_bytes());
    serial_write("\n");
    let root_physical = info.page_table_root_physical;
    validate_paging_root(root_physical);
    // Direct physical map + heap, before graphics (which allocates its back
    // buffer from the heap) and before user address spaces copy the upper half.
    let top_of_memory = regions
        .iter()
        .map(|region| region.physical_base.saturating_add(region.length))
        .max()
        .unwrap_or(0);
    if let Err(reason) = mm::install_physical_map(root_physical, top_of_memory) {
        serial_write("AION: PHYS_MAP_FAILED reason=");
        serial_line(reason);
        halt();
    }
    modules::initialize(info);
    let heap_target = (allocator.free_bytes() / 2).clamp(64 << 20, 1 << 30);
    match mm::init_heap(heap_target) {
        Ok(bytes) => {
            let mut check = alloc::vec::Vec::with_capacity(1024);
            check.extend(0u32..1024);
            let text = alloc::format!("{}", check.iter().sum::<u32>());
            let boxed = alloc::boxed::Box::new(text.len());
            let _ = writeln!(
                SerialWriter,
                "AION: HEAP_READY bytes={} phys_map_end=0x{:x} selftest={}",
                bytes,
                mm::phys_map_end(),
                if text == "523776" && *boxed == 6 {
                    "ok"
                } else {
                    "FAIL"
                }
            );
        }
        Err(reason) => {
            serial_write("AION: HEAP_FAILED reason=");
            serial_line(reason);
            halt();
        }
    }
    let kernel_bytes = info.kernel_size.div_ceil(4096) * 4096;
    let stack_bytes = info.stack_size;
    let framebuffer_format = info.framebuffer_format;
    let graphics_enabled = graphics::initialize(info, root_physical, allocator);
    if graphics_enabled {
        serial_line("AION: FRAMEBUFFER_READY");
        if !graphics::pixel_format_self_check() {
            panic!("framebuffer pixel-format self-check failed");
        }
        serial_line("AION: GRAPHICS_FORMATS_OK");
        #[cfg(feature = "test-graphics")]
        if !graphics::draw_graphics_fixture() {
            panic!("framebuffer primitive fixture failed");
        }
        #[cfg(feature = "test-graphics")]
        serial_line("AION: GRAPHICS_PRIMITIVES_OK");
        serial_write("AION: GRAPHICS_MEMORY buffer=0x");
        serial_hex(graphics::back_buffer_bytes());
        serial_write(" pages=0x");
        serial_hex(graphics::back_buffer_bytes() / 4096);
        serial_write(" format=0x");
        serial_hex(framebuffer_format as u64);
        serial_write(" bpp=0x");
        serial_hex(
            (match info.framebuffer_format {
                1 | 2 => 4,
                3 | 4 => 3,
                _ => 0,
            } * 8) as u64,
        );
        serial_write(" allocator_live=0x");
        serial_hex(allocator.allocated_bytes());
        serial_write("\n");
    } else {
        serial_line("AION: FRAMEBUFFER_UNAVAILABLE");
    }
    #[cfg(target_arch = "x86_64")]
    let user_image = boot_files::load_init(info);
    #[cfg(target_arch = "x86_64")]
    let user_ready = if let Some(user_image) = user_image {
        serial_line("AION: USER_FILE_LOADED");
        user_process::prepare_init(user_image, root_physical)
    } else {
        serial_line("AION: USER_FILE_UNAVAILABLE");
        false
    };
    let apic = if info.acpi_rsdp_physical != 0 {
        firmware_mapping::Window::install(root_physical).and_then(|mut window| {
            if let Some(madt) = acpi::discover(&mut window, regions, info.acpi_rsdp_physical) {
                Some((window, madt))
            } else {
                window.remove();
                None
            }
        })
    } else {
        None
    };
    // The retained APIC page table is already counted in the kernel image.
    let active_tables = remove_identity_map(root_physical) - u64::from(apic.is_some()) * 4096;
    let reclaimed = match allocator.reclaim_boot_memory() {
        Ok(bytes) => bytes,
        Err(_) => panic!("physical page reclamation failed"),
    };
    let Some(page) = allocator.allocate_page(u64::MAX) else {
        panic!("physical page allocation exhausted");
    };
    if allocator.free_page(page).is_err() {
        panic!("physical page release failed");
    }
    if allocator.free_page(page) != Err(page_allocator::Error::InvalidPage) {
        panic!("physical page double-free was accepted");
    }
    serial_write("AION: MEMORY_AFTER_TEARDOWN page_tables=0x");
    serial_hex(active_tables);
    serial_write(" image_stack_tables=0x");
    serial_hex(kernel_bytes + stack_bytes + active_tables);
    let graphics_bytes = graphics::back_buffer_bytes();
    serial_write(" graphics_buffer=0x");
    serial_hex(graphics_bytes);
    serial_write(" owned_total=0x");
    serial_hex(kernel_bytes + stack_bytes + active_tables + graphics_bytes);
    serial_write(" allocator_live=0x");
    serial_hex(allocator.allocated_bytes());
    serial_write(" reclaimed=0x");
    serial_hex(reclaimed);
    serial_write(" free=0x");
    serial_hex(allocator.free_bytes());
    serial_write("\n");
    serial_line("AION: IDENTITY_MAP_REMOVED");
    if cfg!(feature = "test-double-fault") {
        // The first push faults below 0x1000, where the low mapping has been
        // removed. Delivering #PF then faults while stacking its frame.
        // SAFETY: this test deliberately corrupts the active stack to exercise
        // the double-fault handler; it never returns.
        #[cfg(target_arch = "x86_64")]
        unsafe {
            core::arch::asm!("mov rsp, 0x1000", "push 0", "ud2", options(noreturn));
        }
        #[cfg(target_arch = "x86")]
        unsafe {
            core::arch::asm!("mov esp, 0x1000", "push 0", "ud2", options(noreturn));
        }
    }
    if cfg!(feature = "test-exception-error") {
        // Selector 0x38 is beyond the installed GDT and #GP pushes its
        // selector error code. This checks the error-code frame layout.
        // SAFETY: this test deliberately loads an invalid selector to raise #GP.
        unsafe {
            core::arch::asm!("mov ax, 0x38", "mov ds, ax", options(noreturn));
        }
    }
    if cfg!(feature = "test-exception") {
        // SAFETY: UD2 deliberately raises #UD after the new IDT is installed.
        unsafe { core::arch::asm!("ud2", options(noreturn, nomem, nostack)) };
    }
    // Access APIC MMIO only after removing the low aliases.
    let use_apic =
        apic.is_some_and(|(mut window, madt)| interrupt_controller::initialize(&mut window, &madt));
    if use_apic {
        serial_line("AION: INTERRUPT_CONTROLLER=APIC");
    } else {
        pic::initialize();
        serial_line("AION: INTERRUPT_CONTROLLER=PIC");
    }
    if cfg!(feature = "test-unexpected-irq") {
        // Vector 0x23 is deliberately not assigned to a device. Exercise the
        // fatal path used for an unexpected IRQ after controller setup.
        // SAFETY: the interrupt gate and fatal handler are installed before
        // this deliberate software interrupt.
        unsafe {
            core::arch::asm!("int 0x23", options(noreturn));
        }
    }
    #[cfg(feature = "test-input")]
    {
        // Exercise the spurious-vector return paths before unmasking IRQs.
        // SAFETY: the vectors match the installed controller's spurious IRQ
        // handlers and are invoked synchronously on the boot CPU.
        unsafe {
            if use_apic {
                core::arch::asm!("int 0xff");
            } else {
                core::arch::asm!("int 0x27", "int 0x2f");
            }
        }
        serial_line("AION: SPURIOUS_IRQ_RETURNED");
    }
    hal::init();
    platform::init_wall_clock();
    pci::init();
    hal::self_test();
    let com2 = aion_x86_io::com2_init();
    let _ = writeln!(SerialWriter, "AION: COM2 present={}", u8::from(com2));
    timer::initialize();
    if graphics_enabled {
        if let Some((width, height)) = graphics::size() {
            graphics::flush(0, 0, width, height);
            let start = hal::now_ns();
            graphics::flush(0, 0, width, height);
            let before_us = (hal::now_ns().saturating_sub(start)) / 1000;
            let wc = cpu::enable_framebuffer_wc();
            graphics::flush(0, 0, width, height);
            let start = hal::now_ns();
            graphics::flush(0, 0, width, height);
            let after_us = (hal::now_ns().saturating_sub(start)) / 1000;
            let _ = writeln!(
                SerialWriter,
                "AION: FB_FLUSH_US full={} before={} after={} wc={}",
                width * height,
                before_us,
                after_us,
                u8::from(wc)
            );
        }
    }
    let devices = input::initialize();
    serial_line(if devices.mouse {
        "AION: MOUSE_READY"
    } else {
        "AION: MOUSE_UNAVAILABLE"
    });
    if devices.keyboard {
        serial_line("AION: KEYBOARD_READY");
        graphics::print(format_args!(
            "Keyboard: PS/2, US layout. Type help for commands.\n"
        ));
    } else {
        serial_line("AION: KEYBOARD_UNAVAILABLE");
        graphics::print(format_args!("Keyboard: PS/2 unavailable.\n"));
    }
    if !devices.mouse && !devices.keyboard {
        serial_line("AION: IDLE");
    }
    #[cfg(target_arch = "x86_64")]
    if user_ready {
        if !user_process::enter_init(root_physical) {
            serial_line("AION: USER_PROCESS_FAILED");
        }
        if user_process::take_interrupted() {
            graphics::print(format_args!("^C: process interrupted\n"));
        }
    }
    let mut shell = shell::Shell::new();
    shell.start();
    #[cfg(feature = "test-input")]
    input::inject_test_samples();
    let mut services = svc::Services::start();
    let (heap_used, heap_free) = mm::heap_usage();
    let _ = writeln!(
        SerialWriter,
        "AION: MEM managed={} free={} heap_used={} heap_free={}",
        mm::allocator().managed_bytes(),
        mm::allocator().free_bytes(),
        heap_used,
        heap_free
    );
    let mut reported_ticks = timer::ticks();
    loop {
        let mut busy = false;
        loop {
            match input::poll_event() {
                Ok(Some(event)) => {
                    busy = true;
                    match event {
                        input::Event::Key(key) => {
                            // F12 toggles the developer text console.
                            if key.pressed && !key.extended && key.scan_code == 0x58 {
                                let visible = !graphics::console_visible();
                                graphics::set_console_visible(visible);
                                if visible {
                                    shell.start();
                                }
                            } else if graphics::console_visible() {
                                shell.handle(event, root_physical);
                            }
                            services.publish(aion_abi::Event::Key {
                                code: key.scan_code,
                                pressed: key.pressed,
                                extended: key.extended,
                                character: key.character,
                            });
                        }
                        input::Event::Pointer(pointer) => {
                            let _ = writeln!(
                                SerialWriter,
                                "AION: POINTER dx={} dy={} buttons={}",
                                pointer.dx, pointer.dy, pointer.buttons
                            );
                            services.publish(aion_abi::Event::Pointer {
                                dx: i32::from(pointer.dx),
                                dy: i32::from(pointer.dy),
                                buttons: pointer.buttons,
                            });
                        }
                    }
                }
                Ok(None) => break,
                Err(error) => serial_line(match error {
                    input::Error::ControllerLost => {
                        serial_line("AION: KEYBOARD_CONTROLLER_LOST");
                        graphics::print(format_args!("Keyboard: controller unavailable.\n"));
                        "AION: INPUT_DEGRADED"
                    }
                    input::Error::KeyboardData => "AION: KEYBOARD_DATA_ERROR",
                    input::Error::MouseData => "AION: MOUSE_DATA_ERROR",
                    input::Error::KeyboardOverflow => "AION: KEYBOARD_QUEUE_OVERFLOW",
                    input::Error::MouseOverflow => "AION: MOUSE_QUEUE_OVERFLOW",
                }),
            }
        }
        busy |= services.run_once(hal::now_ns());
        let ticks = timer::ticks();
        if ticks != reported_ticks {
            if reported_ticks == 0 && ticks != 0 {
                serial_line("AION: TIMER_TICK");
            }
            if ticks / timer::TICKS_PER_SECOND > reported_ticks / timer::TICKS_PER_SECOND {
                serial_line("AION: TIMER_ALIVE");
                #[cfg(feature = "test-boot")]
                unsafe {
                    aion_x86_io::outb(0xf4, 0x10);
                }
            }
            reported_ticks = ticks;
        }
        if !busy {
            input::idle_wait(svc::take_wake);
        }
    }
}

fn report_memory_map(info: &BootInfo) -> bool {
    const MAX_REGIONS: u64 = 4096;
    if info.memory_map_count == 0 || info.memory_map_count > MAX_REGIONS {
        serial_line("AION: MMAP_INVALID");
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
            serial_line("AION: MMAP_ADDRESS_UNSUPPORTED");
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
        serial_line("AION: MEMORY_ACCOUNTING_INVALID");
        return false;
    }
    let regions = info.memory_map_physical as *const MemoryRegion;
    serial_write("AION: MMAP_COUNT=0x");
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
            serial_line("AION: MMAP_INVALID_RANGE");
            return false;
        };
        if region.length == 0 {
            serial_line("AION: MMAP_INVALID_RANGE");
            return false;
        }
        if let Some((previous_end, previous_kind, previous_attributes)) = previous {
            if region.physical_base < previous_end {
                serial_line("AION: MMAP_OVERLAP");
                return false;
            }
            if region.physical_base == previous_end
                && region.kind == previous_kind
                && region.attributes == previous_attributes
            {
                serial_line("AION: MMAP_NOT_COALESCED");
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
                serial_line("AION: MMAP_UNKNOWN_TYPE");
                return false;
            }
        };
        if let Some(total) = total {
            let Some(sum) = total.checked_add(region.length) else {
                serial_line("AION: MMAP_TOTAL_OVERFLOW");
                return false;
            };
            *total = sum;
        }
        serial_write("AION: MMAP base=0x");
        serial_hex(region.physical_base);
        serial_write(" len=0x");
        serial_hex(region.length);
        serial_write(" type=0x");
        serial_hex(region.kind as u64);
        serial_write("\n");
    }
    serial_write("AION: MMAP_TOTAL usable=0x");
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
        serial_line("AION: MMAP_TOTAL_OVERFLOW");
        return false;
    };
    serial_hex(owned);
    serial_write("\n");
    true
}

fn validate_paging_root(root_physical: u64) {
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
        serial_line("AION: PAGING_ROOT_INVALID");
        halt();
    }
}

fn remove_identity_map(root_physical: u64) -> u64 {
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
    serial_line("AION: PANIC");
    let _ = write!(SerialWriter, "{}", info.message());
    if let Some(location) = info.location() {
        let _ = write!(SerialWriter, " at {}:{}", location.file(), location.line());
    }
    serial_write("\n");
    let location = info.location();
    panic_screen::fatal(
        "Kernel panic",
        location.map_or("(unknown)", |value| value.file()),
        location.map_or(0, |value| value.line()),
        &[],
    );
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
