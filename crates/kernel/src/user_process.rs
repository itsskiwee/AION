//! One cooperative x86-64 user process and its small `int 0x80` ABI.
//!
//! The address space shares only the kernel's upper-half PML4 entries. User
//! pages are allocated from validated usable RAM, carry U/S at every paging
//! level, and are tracked with their page tables for complete teardown.

use crate::{
    emergency_stack, firmware_mapping::Window, page_allocator::PHYSICAL_ADDRESS_LIMIT, serial_hex,
    serial_line, serial_write,
};
use aion_x86_io::serial_byte;
use core::{
    arch::{asm, global_asm},
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

const PAGE: u64 = 4096;
const USER_STACK: usize = 0x0000_7fff_fffe_f000;
const USER_STACK_TOP: usize = USER_STACK + PAGE as usize;
const MAX_OWNED_PAGES: usize = 256;
const MAX_SEGMENTS: usize = 8;
const PF_X: u32 = 1;
const PF_W: u32 = 2;
const PF_R: u32 = 4;
const PTE_PRESENT: usize = 1;
const PTE_WRITE: usize = 2;
const PTE_USER: usize = 4;
const PTE_NX: usize = 1usize << 63;

#[derive(Clone, Copy, Default)]
struct Segment {
    start: u64,
    end: u64,
    readable: bool,
}

#[derive(Clone, Copy, Default)]
struct ElfSegment {
    offset: u64,
    address: u64,
    file_size: u64,
    memory_size: u64,
    flags: u32,
}

#[repr(C, align(16))]
struct KernelStack([u8; 8192]);
static mut PROCESS_KERNEL_STACK: KernelStack = KernelStack([0; 8192]);
#[unsafe(no_mangle)]
static mut USER_KERNEL_ROOT: u64 = 0;
#[unsafe(no_mangle)]
static mut USER_RETURN_RSP: u64 = 0;
#[unsafe(no_mangle)]
static mut USER_KERNEL_RBX: u64 = 0;
#[unsafe(no_mangle)]
static mut USER_KERNEL_RBP: u64 = 0;
#[unsafe(no_mangle)]
static mut USER_KERNEL_R12: u64 = 0;
#[unsafe(no_mangle)]
static mut USER_KERNEL_R13: u64 = 0;
#[unsafe(no_mangle)]
static mut USER_KERNEL_R14: u64 = 0;
#[unsafe(no_mangle)]
static mut USER_KERNEL_R15: u64 = 0;
static mut PROCESS_SEGMENTS: [Segment; MAX_SEGMENTS] = [Segment {
    start: 0,
    end: 0,
    readable: false,
}; MAX_SEGMENTS];
static mut PROCESS_SEGMENT_COUNT: usize = 0;
static mut PROCESS_OWNED: [u64; MAX_OWNED_PAGES] = [0; MAX_OWNED_PAGES];
static mut PROCESS_OWNED_COUNT: usize = 0;
static mut PROCESS_USER_ROOT: u64 = 0;
static mut PROCESS_ENTRY: u64 = 0;
static mut PROCESS_NX: bool = false;
static mut PROCESS_BASELINE_ALLOCATED: u64 = 0;
static mut KERNEL_ROOT_PHYSICAL: u64 = 0;
static PROCESS_RUNNING: AtomicBool = AtomicBool::new(false);
static PROCESS_INTERRUPTED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn user_enter(root: u64, instruction: u64, user_stack: u64, kernel_root: u64);
    fn user_return_to_kernel() -> !;
    fn syscall_interrupt();
}

pub fn syscall_interrupt_address() -> usize {
    syscall_interrupt as *const () as usize
}

pub fn prepare_init(image: &[u8], kernel_root: u64) -> bool {
    let Some((entry, all_segments, segment_count)) = parse_elf(image) else {
        serial_line("AION: USER_ELF_INVALID");
        return false;
    };
    let segments = &all_segments[..segment_count];
    let Some(mut window) = Window::install(kernel_root) else {
        serial_line("AION: USER_SPACE_WINDOW_FAILED");
        return false;
    };
    unsafe {
        KERNEL_ROOT_PHYSICAL = kernel_root;
        PROCESS_OWNED_COUNT = 0;
        PROCESS_BASELINE_ALLOCATED = (&*ptr::addr_of!(super::PAGE_ALLOCATOR)).allocated_bytes();
        PROCESS_SEGMENT_COUNT = segments.len();
        for (index, source) in segments.iter().enumerate() {
            (&raw mut PROCESS_SEGMENTS)
                .cast::<Segment>()
                .add(index)
                .write(Segment {
                    start: source.address,
                    end: source.address + source.memory_size,
                    readable: source.flags & PF_R != 0,
                });
        }
        PROCESS_NX = nx_enabled();
    }
    let Some(user_root) = make_address_space(kernel_root, segments, image, &mut window) else {
        rollback(kernel_root, &mut window);
        window.remove();
        serial_line("AION: USER_SPACE_CREATE_FAILED");
        return false;
    };
    unsafe {
        PROCESS_USER_ROOT = user_root;
    }
    unsafe {
        PROCESS_ENTRY = entry;
    }
    window.remove();
    serial_line("AION: USER_ADDRESS_SPACE_READY");
    true
}

/// Load and run a boot-volume module ELF, returning when the process exits.
pub fn run_image(image: &[u8]) -> bool {
    let kernel_root = unsafe { KERNEL_ROOT_PHYSICAL };
    kernel_root != 0 && prepare_init(image, kernel_root) && enter_init(kernel_root)
}

pub fn enter_init(kernel_root: u64) -> bool {
    let user_root = unsafe { PROCESS_USER_ROOT };
    let entry = unsafe { PROCESS_ENTRY };
    if user_root == 0 || entry == 0 {
        return false;
    }
    serial_line("AION: USER_PROCESS_ENTER");
    let kernel_stack_top = unsafe {
        (&raw mut PROCESS_KERNEL_STACK)
            .cast::<u8>()
            .add(8192)
            .addr()
    };
    emergency_stack::set_kernel_stack(kernel_stack_top);
    // Keep the entry setup atomic with respect to IRQs. user_enter restores
    // IF as part of the ring-3 iret frame after saving the return context.
    unsafe { asm!("cli", options(nostack)) };
    PROCESS_INTERRUPTED.store(false, Ordering::Release);
    PROCESS_RUNNING.store(true, Ordering::Release);
    // SAFETY: the root contains validated user mappings and supervisor-only
    // kernel mappings; the TSS points at the dedicated mapped kernel stack.
    unsafe { user_enter(user_root, entry, USER_STACK_TOP as u64 - 16, kernel_root) };
    PROCESS_RUNNING.store(false, Ordering::Release);
    serial_line("AION: USER_PROCESS_RETURNED");
    cleanup(kernel_root);
    true
}

/// Called by the keyboard IRQ after its controller EOI. It abandons the user
/// interrupt frame and returns through the saved kernel process entry frame.
pub fn cancel_from_keyboard() {
    if PROCESS_RUNNING.load(Ordering::Acquire) {
        PROCESS_INTERRUPTED.store(true, Ordering::Release);
        serial_line("AION: USER_PROCESS_SIGINT");
        return_to_kernel();
    }
}

pub fn take_interrupted() -> bool {
    PROCESS_INTERRUPTED.swap(false, Ordering::AcqRel)
}

fn make_address_space(
    kernel_root: u64,
    segments: &[ElfSegment],
    image: &[u8],
    window: &mut Window,
) -> Option<u64> {
    let root = alloc_owned(window)?;
    let new_root = window.map_ram_page(0, root)? as *mut u64;
    let source_root = window.map_ram_page(1, kernel_root)? as *const u64;
    unsafe {
        ptr::write_bytes(new_root, 0, 512);
        // Preserve the same supervisor kernel mappings, including the mapping
        // window and interrupt/exception tables. The lower half remains empty.
        for index in 256..512 {
            new_root
                .add(index)
                .write_volatile(source_root.add(index).read_volatile());
        }
    }
    for segment in segments {
        let first = segment.address & !(PAGE - 1);
        let end = segment
            .address
            .checked_add(segment.memory_size)?
            .checked_add(PAGE - 1)?
            & !(PAGE - 1);
        if end <= first || end - first > 64 * 1024 {
            return None;
        }
        let mut page = first;
        while page < end {
            let physical = alloc_owned(window).or_else(|| {
                serial_line("AION: USER_DATA_PAGE_ALLOC_FAILED");
                None
            })?;
            map_user_page(root, page as usize, physical, segment.flags, window).or_else(|| {
                serial_line("AION: USER_DATA_PAGE_MAP_FAILED");
                None
            })?;
            let target = window.map_ram_page(1, physical).or_else(|| {
                serial_line("AION: USER_DATA_PAGE_ACCESS_FAILED");
                None
            })?;
            unsafe {
                ptr::write_bytes(target, 0, PAGE as usize);
            }
            let copy_start = segment.address.max(page);
            let copy_end = (segment.address + segment.file_size).min(page + PAGE);
            if copy_start < copy_end {
                let from = segment.offset.checked_add(copy_start - segment.address)? as usize;
                let count = (copy_end - copy_start) as usize;
                let to = (copy_start - page) as usize;
                let target = window.map_ram_page(1, physical)?;
                unsafe {
                    ptr::copy_nonoverlapping(image.as_ptr().add(from), target.add(to), count);
                }
            }
            page += PAGE;
        }
    }
    let stack_page = alloc_owned(window)?;
    map_user_page(root, USER_STACK, stack_page, PF_R | PF_W, window)?;
    let stack_memory = window.map_ram_page(1, stack_page)?;
    unsafe {
        ptr::write_bytes(stack_memory, 0, PAGE as usize);
    }
    Some(root)
}

fn alloc_owned(window: &mut Window) -> Option<u64> {
    let count = unsafe { PROCESS_OWNED_COUNT };
    if count == MAX_OWNED_PAGES {
        return None;
    }
    let allocator = unsafe { &mut *ptr::addr_of_mut!(super::PAGE_ALLOCATOR) };
    let page = allocator.allocate_page(PHYSICAL_ADDRESS_LIMIT)?;
    let mapped = window.map_ram_page(1, page);
    if mapped.is_none() {
        let _ = allocator.free_page(page);
        return None;
    }
    unsafe {
        PROCESS_OWNED[count] = page;
        PROCESS_OWNED_COUNT = count + 1;
        ptr::write_bytes(mapped.unwrap(), 0, PAGE as usize);
    }
    Some(page)
}

fn map_user_page(
    root: u64,
    address: usize,
    physical: u64,
    flags: u32,
    window: &mut Window,
) -> Option<()> {
    if address & (PAGE as usize - 1) != 0 || address >= 0x0000_8000_0000_0000 {
        return None;
    }
    let indices = [
        (address >> 39) & 511,
        (address >> 30) & 511,
        (address >> 21) & 511,
    ];
    let mut table_physical = root;
    for index in indices {
        let table = window.map_ram_page(0, table_physical)? as *mut u64;
        let slot = unsafe { table.add(index) };
        let mut value = unsafe { slot.read_volatile() };
        if value & 1 == 0 {
            let child = alloc_owned(window)?;
            value = child | 7;
            unsafe {
                slot.write_volatile(value);
            }
        } else if value & 4 == 0 || value & 0x80 != 0 {
            return None;
        }
        table_physical = value & 0x000f_ffff_ffff_f000;
    }
    let pt = window.map_ram_page(0, table_physical)? as *mut u64;
    let leaf = unsafe { pt.add((address >> 12) & 511) };
    if unsafe { leaf.read_volatile() } & 1 != 0 {
        return None;
    }
    let mut entry = physical as usize | PTE_PRESENT | PTE_USER;
    if flags & PF_W != 0 {
        entry |= PTE_WRITE;
    }
    if flags & PF_X == 0 && unsafe { PROCESS_NX } {
        entry |= PTE_NX;
    }
    unsafe {
        leaf.write_volatile(entry as u64);
    }
    Some(())
}

fn parse_elf(image: &[u8]) -> Option<(u64, [ElfSegment; MAX_SEGMENTS], usize)> {
    if image.len() < 64 || &image[..4] != b"\x7fELF" || image[4..7] != [2, 1, 1] {
        return None;
    }
    if read_u16(image, 16)? != 2 || read_u16(image, 18)? != 62 || read_u32(image, 20)? != 1 {
        return None;
    }
    let entry = read_u64(image, 24)?;
    let phoff = usize::try_from(read_u64(image, 32)?).ok()?;
    if read_u16(image, 52)? != 64 || read_u16(image, 54)? != 56 {
        return None;
    }
    let count = read_u16(image, 56)? as usize;
    if count == 0 || count > 64 || phoff.checked_add(count.checked_mul(56)?)? > image.len() {
        return None;
    }
    let mut segments = [ElfSegment {
        offset: 0,
        address: 0,
        file_size: 0,
        memory_size: 0,
        flags: 0,
    }; MAX_SEGMENTS];
    let mut found = 0;
    let mut entry_ok = false;
    for index in 0..count {
        let at = phoff + index * 56;
        if read_u32(image, at)? != 1 {
            continue;
        }
        if found == MAX_SEGMENTS {
            return None;
        }
        let flags = read_u32(image, at + 4)?;
        let offset = read_u64(image, at + 8)?;
        let address = read_u64(image, at + 16)?;
        let file_size = read_u64(image, at + 32)?;
        let memory_size = read_u64(image, at + 40)?;
        let align = read_u64(image, at + 48)?;
        let end = address.checked_add(memory_size)?;
        if flags & !7 != 0
            || flags & PF_R == 0
            || flags & (PF_W | PF_X) == (PF_W | PF_X)
            || file_size > memory_size
            || memory_size == 0
            || memory_size > 64 * 1024
            || offset.checked_add(file_size)? > image.len() as u64
            || address < 0x10000
            || end > 0x0000_8000_0000_0000
            || (align != 0 && (align != PAGE || address % PAGE != offset % PAGE))
        {
            return None;
        }
        let page_start = address & !(PAGE - 1);
        let page_end = end.checked_add(PAGE - 1)? & !(PAGE - 1);
        for previous in &segments[..found] {
            let previous_end = previous
                .address
                .checked_add(previous.memory_size)?
                .checked_add(PAGE - 1)?
                & !(PAGE - 1);
            if page_start < previous_end && page_end > (previous.address & !(PAGE - 1)) {
                return None;
            }
        }
        if flags & PF_X != 0 && entry >= address && entry < end {
            entry_ok = true;
        }
        segments[found] = ElfSegment {
            offset,
            address,
            file_size,
            memory_size,
            flags,
        };
        found += 1;
    }
    if found == 0 || !entry_ok {
        return None;
    }
    Some((entry, segments, found))
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        bytes.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

fn nx_enabled() -> bool {
    use core::arch::x86_64::__cpuid;
    if __cpuid(0x8000_0000).eax < 0x8000_0001 || __cpuid(0x8000_0001).edx & (1 << 20) == 0 {
        return false;
    }
    let efer: u32;
    unsafe {
        asm!("rdmsr", in("ecx") 0xc000_0080u32, out("eax") efer, out("edx") _, options(nomem, nostack, preserves_flags));
    }
    efer & (1 << 11) != 0
}

pub fn syscall_dispatch(frame: *mut u64) {
    // Saved-register order is defined by the `syscall_interrupt` assembly stub.
    let number = unsafe { frame.add(14).read() };
    let result = match number {
        0 => {
            let status = unsafe { frame.add(10).read() };
            serial_write("AION: USER_EXIT status=0x");
            serial_hex(status);
            serial_write("\n");
            return_to_kernel();
        }
        1 => {
            let address = unsafe { frame.add(10).read() };
            let length = unsafe { frame.add(11).read() } as usize;
            if length > 1024 || !valid_user_read(address, length) {
                u64::MAX
            } else {
                serial_write("AION: USER_OUTPUT ");
                for offset in 0..length {
                    let byte = unsafe { ptr::read_volatile((address as *const u8).add(offset)) };
                    serial_byte(byte);
                    let character = if byte == b'\n'
                        || byte == b'\r'
                        || byte == b'\t'
                        || byte.is_ascii_graphic()
                        || byte == b' '
                    {
                        byte as char
                    } else {
                        '.'
                    };
                    crate::graphics::print(format_args!("{}", character));
                }
                0
            }
        }
        _ => u64::MAX,
    };
    unsafe {
        frame.add(14).write(result);
    }
}

fn valid_user_read(address: u64, length: usize) -> bool {
    let Some(end) = address.checked_add(length as u64) else {
        return false;
    };
    if length == 0 {
        return true;
    }
    let count = unsafe { PROCESS_SEGMENT_COUNT };
    let segments = unsafe { &*ptr::addr_of!(PROCESS_SEGMENTS) };
    segments[..count]
        .iter()
        .any(|segment| segment.readable && address >= segment.start && end <= segment.end)
}

pub fn user_exception(vector: u8, error: u64, ip: u64) -> ! {
    serial_write("AION: USER_FAULT vector=0x");
    serial_hex(vector as u64);
    serial_write(" error=0x");
    serial_hex(error);
    serial_write(" ip=0x");
    serial_hex(ip);
    serial_write("\n");
    return_to_kernel()
}

fn return_to_kernel() -> ! {
    // SAFETY: this assembly abandons the user interrupt frame, restores the
    // original kernel CR3 and stack, and returns from user_enter to its caller.
    unsafe { user_return_to_kernel() }
}

fn cleanup(kernel_root: u64) {
    let count = unsafe { PROCESS_OWNED_COUNT };
    let owned = unsafe { &*ptr::addr_of!(PROCESS_OWNED) };
    let allocator = unsafe { &mut *ptr::addr_of_mut!(super::PAGE_ALLOCATOR) };
    // Kernel allocations made while the process existed (MMIO page tables,
    // DMA buffers) are not the process's; check only that every page it
    // owned came back.
    let before_free = allocator.allocated_bytes();
    for &page in owned.iter().take(count) {
        if allocator.free_page(page).is_err() {
            serial_line("AION: USER_PAGE_FREE_FAILED");
        }
    }
    unsafe {
        PROCESS_OWNED_COUNT = 0;
        PROCESS_USER_ROOT = 0;
        PROCESS_ENTRY = 0;
        PROCESS_SEGMENT_COUNT = 0;
        asm!("mov cr3, {root}", root = in(reg) kernel_root, options(nostack, preserves_flags));
    }
    let restored = before_free.checked_sub(allocator.allocated_bytes())
        == Some(count as u64 * 4096)
        && allocator.allocated_bytes() >= unsafe { PROCESS_BASELINE_ALLOCATED };
    serial_line(if restored {
        "AION: USER_MEMORY_RECLAIMED"
    } else {
        "AION: USER_MEMORY_LEAK"
    });
}

fn rollback(kernel_root: u64, window: &mut Window) {
    let count = unsafe { PROCESS_OWNED_COUNT };
    let owned = unsafe { &*ptr::addr_of!(PROCESS_OWNED) };
    let allocator = unsafe { &mut *ptr::addr_of_mut!(super::PAGE_ALLOCATOR) };
    for &page in owned.iter().take(count) {
        let _ = allocator.free_page(page);
    }
    unsafe {
        PROCESS_OWNED_COUNT = 0;
        PROCESS_USER_ROOT = 0;
        PROCESS_ENTRY = 0;
        PROCESS_SEGMENT_COUNT = 0;
        asm!("mov cr3, {root}", root = in(reg) kernel_root, options(nostack, preserves_flags));
    }
    let _ = window;
}

#[unsafe(no_mangle)]
extern "C" fn syscall_dispatch_entry(frame: *mut u64) {
    syscall_dispatch(frame);
}

global_asm!(
    ".global user_enter",
    "user_enter:",
    "mov qword ptr [rip + USER_RETURN_RSP], rsp",
    "mov qword ptr [rip + USER_KERNEL_RBX], rbx",
    "mov qword ptr [rip + USER_KERNEL_RBP], rbp",
    "mov qword ptr [rip + USER_KERNEL_R12], r12",
    "mov qword ptr [rip + USER_KERNEL_R13], r13",
    "mov qword ptr [rip + USER_KERNEL_R14], r14",
    "mov qword ptr [rip + USER_KERNEL_R15], r15",
    "mov qword ptr [rip + USER_KERNEL_ROOT], rcx",
    "mov cr3, rdi",
    "mov ax, 0x33",
    "mov ds, ax",
    "mov es, ax",
    "push 0x33",
    "push rdx",
    "push 0x202",
    "push 0x2b",
    "push rsi",
    "iretq",
    ".global user_return_to_kernel",
    "user_return_to_kernel:",
    "mov rax, qword ptr [rip + USER_KERNEL_ROOT]",
    "mov cr3, rax",
    "mov rsp, qword ptr [rip + USER_RETURN_RSP]",
    "mov rbx, qword ptr [rip + USER_KERNEL_RBX]",
    "mov rbp, qword ptr [rip + USER_KERNEL_RBP]",
    "mov r12, qword ptr [rip + USER_KERNEL_R12]",
    "mov r13, qword ptr [rip + USER_KERNEL_R13]",
    "mov r14, qword ptr [rip + USER_KERNEL_R14]",
    "mov r15, qword ptr [rip + USER_KERNEL_R15]",
    "ret",
    ".global syscall_interrupt",
    "syscall_interrupt:",
    "push rax",
    "push rcx",
    "push rdx",
    "push rsi",
    "push rdi",
    "push r8",
    "push r9",
    "push r10",
    "push r11",
    "push rbx",
    "push rbp",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "mov r12, rsp",
    "mov rdi, rsp",
    "and rsp, -16",
    "cld",
    "call syscall_dispatch_entry",
    "mov rsp, r12",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbp",
    "pop rbx",
    "pop r11",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rdi",
    "pop rsi",
    "pop rdx",
    "pop rcx",
    "pop rax",
    "iretq",
);
