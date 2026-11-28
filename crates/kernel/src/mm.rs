//! Kernel memory services: the direct physical map, uncached MMIO mappings,
//! the kernel heap and contiguous DMA allocations.
//!
//! * Physical map: every physical address below the top of the boot memory
//!   map is mapped write-back at `PHYS_MAP_BASE + phys` with 2 MiB pages
//!   (PML4 slot 256). Installed before the loader's identity map is removed,
//!   so the page-table pages it creates come from the identity aperture.
//! * MMIO: `map_mmio` maps device registers uncached (PCD|PWT) at
//!   `MMIO_BASE + phys` (PML4 slot 288) with 4 KiB pages, on demand.
//! * Heap: one contiguous run of RAM handed to `linked_list_allocator`.
//!   Interrupt handlers must never allocate.

use crate::{firmware_mapping::Window, page_allocator::PageAllocator};
use core::{arch::asm, ptr};
use linked_list_allocator::LockedHeap;

pub const PHYS_MAP_BASE: u64 = 0xffff_8000_0000_0000;
const MMIO_BASE: u64 = 0xffff_9000_0000_0000;
const PAGE: u64 = 4096;
const HUGE: u64 = 2 * 1024 * 1024;
const GIB: u64 = 1024 * 1024 * 1024;
const ADDRESS_MASK: u64 = 0x000f_ffff_ffff_f000;
/// Page-table pages created before identity teardown must stay reachable
/// through the loader's low aperture.
const LOW_TABLE_LIMIT: u64 = 1 << 32;
/// The largest physical address the map covers (512 GiB, one PML4 slot).
const MAX_PHYS_MAP: u64 = 512 * GIB;

#[global_allocator]
static HEAP: LockedHeap = LockedHeap::empty();

static mut ROOT: u64 = 0;
static mut PHYS_MAP_END: u64 = 0;
static mut NO_EXECUTE: u64 = 0;
static mut HEAP_BYTES: u64 = 0;

pub fn allocator() -> &'static mut PageAllocator {
    // SAFETY: the page allocator is only used from the foreground kernel
    // context on the boot CPU; interrupt handlers never allocate.
    unsafe { &mut *ptr::addr_of_mut!(crate::PAGE_ALLOCATOR) }
}

/// Virtual address of a physical address inside the direct map.
pub fn phys_to_virt(physical: u64) -> *mut u8 {
    (PHYS_MAP_BASE + physical) as *mut u8
}

pub fn phys_map_end() -> u64 {
    // SAFETY: written once during boot.
    unsafe { ptr::addr_of!(PHYS_MAP_END).read() }
}

pub fn heap_bytes() -> u64 {
    // SAFETY: written once during boot.
    unsafe { ptr::addr_of!(HEAP_BYTES).read() }
}

/// Build the physical map (and the empty MMIO directory) in the kernel's
/// upper half. Must run while the loader identity map is active and before
/// any user address space copies the upper-half PML4 entries.
pub fn install_physical_map(root_physical: u64, top_of_memory: u64) -> Result<(), &'static str> {
    let allocator = allocator();
    let mut window = Window::install(root_physical).ok_or("no mapping window")?;
    let top = top_of_memory
        .max(4 * GIB)
        .checked_add(GIB - 1)
        .ok_or("memory map overflow")?
        & !(GIB - 1);
    let top = top.min(MAX_PHYS_MAP);
    let nx = no_execute_bit();
    // SAFETY: the root PML4 is identity mapped until teardown; slots 256 and
    // 288 are unused by the loader (it maps the kernel at the top 2 GiB).
    let root = root_physical as *mut u64;
    let result = (|| {
        let pdpt = new_table(allocator, &mut window)?;
        let pdpt_view = window.map_ram_page(1, pdpt).ok_or("window")? as *mut u64;
        for gib in 0..top / GIB {
            let pd = new_table(allocator, &mut window)?;
            let pd_view = window.map_ram_page(2, pd).ok_or("window")? as *mut u64;
            for entry in 0..512u64 {
                let physical = gib * GIB + entry * HUGE;
                // Present | writable | 2 MiB page | no-execute.
                // SAFETY: pd_view maps the freshly zeroed table page.
                unsafe {
                    pd_view
                        .add(entry as usize)
                        .write_volatile(physical | 0x83 | nx)
                };
            }
            // SAFETY: pdpt_view maps the freshly zeroed PDPT page.
            unsafe { pdpt_view.add(gib as usize).write_volatile(pd | 0x03) };
        }
        let mmio_pdpt = new_table(allocator, &mut window)?;
        // SAFETY: see above; the root is the identity-mapped kernel PML4.
        unsafe {
            if root.add(256).read_volatile() != 0 || root.add(288).read_volatile() != 0 {
                return Err("upper-half slot already in use");
            }
            root.add(256).write_volatile(pdpt | 0x03);
            root.add(288).write_volatile(mmio_pdpt | 0x03);
        }
        Ok(())
    })();
    window.clear_firmware_page();
    window.remove();
    result?;
    // SAFETY: single boot CPU during initialization.
    unsafe {
        ROOT = root_physical;
        PHYS_MAP_END = top;
        NO_EXECUTE = nx;
        asm!("mov {tmp}, cr3", "mov cr3, {tmp}", tmp = out(reg) _, options(nostack, preserves_flags));
    }
    Ok(())
}

fn new_table(allocator: &mut PageAllocator, window: &mut Window) -> Result<u64, &'static str> {
    let physical = allocator
        .allocate_page(LOW_TABLE_LIMIT)
        .ok_or("out of low memory for page tables")?;
    let view = window.map_ram_page(0, physical).ok_or("window")?;
    // SAFETY: the window maps this allocator-owned page writable.
    unsafe { ptr::write_bytes(view, 0, PAGE as usize) };
    Ok(physical)
}

fn no_execute_bit() -> u64 {
    let efer: u32;
    // SAFETY: EFER exists in long mode; NX PTE bits are valid only with NXE.
    unsafe {
        asm!("rdmsr", in("ecx") 0xc000_0080u32, out("eax") efer, out("edx") _,
             options(nomem, nostack, preserves_flags));
    }
    if efer & (1 << 11) != 0 { 1 << 63 } else { 0 }
}

/// Reserve the kernel heap: `target` bytes of contiguous RAM, halving on
/// failure down to 16 MiB. Requires the physical map.
pub fn init_heap(target: u64) -> Result<u64, &'static str> {
    let mut size = target & !(HUGE - 1);
    let end = phys_map_end();
    while size >= 16 * 1024 * 1024 {
        if let Some(physical) = allocator().allocate_contiguous(size / PAGE, HUGE, end) {
            // SAFETY: the run is allocator-owned, mapped by the physical map,
            // and handed to the heap exactly once.
            unsafe {
                HEAP.lock().init(phys_to_virt(physical), size as usize);
                HEAP_BYTES = size;
            }
            return Ok(size);
        }
        size /= 2;
    }
    Err("no contiguous RAM for the heap")
}

/// Heap statistics: (used, free) bytes.
pub fn heap_usage() -> (u64, u64) {
    let heap = HEAP.lock();
    (heap.used() as u64, heap.free() as u64)
}

/// Physically contiguous, zeroed memory below `max_address`.
pub fn alloc_contiguous(bytes: usize, align: usize, max_address: u64) -> Option<(u64, *mut u8)> {
    let pages = (bytes as u64).div_ceil(PAGE).max(1);
    let physical =
        allocator().allocate_contiguous(pages, align as u64, max_address.min(phys_map_end()))?;
    let virt = phys_to_virt(physical);
    // SAFETY: freshly allocated pages inside the physical map.
    unsafe { ptr::write_bytes(virt, 0, (pages * PAGE) as usize) };
    Some((physical, virt))
}

pub fn free_contiguous(physical: u64, bytes: usize) {
    let pages = (bytes as u64).div_ceil(PAGE).max(1);
    let _ = allocator().free_contiguous(physical, pages);
}

/// Map `length` bytes of device registers at `physical` uncached and return
/// the virtual address of `physical`. Idempotent for already-mapped pages.
pub fn map_mmio(physical: u64, length: usize) -> Option<*mut u8> {
    // Any physical address (64-bit BARs can sit far above RAM) is mapped at
    // a virtual address handed out from the 512 GiB MMIO window. Ranges
    // already mapped are reused, so repeated calls stay idempotent.
    if length == 0 {
        return None;
    }
    let first = physical & !(PAGE - 1);
    let end = physical.checked_add(length as u64)?.checked_add(PAGE - 1)? & !(PAGE - 1);
    let pages = (end - first) / PAGE;
    // SAFETY: foreground-only bookkeeping on the boot CPU.
    let mappings = unsafe { &mut *ptr::addr_of_mut!(MMIO_MAPPINGS) };
    if let Some(&(phys, _len, virt)) = mappings
        .iter()
        .find(|&&(phys, len, _)| first >= phys && end <= phys + len)
    {
        return Some((virt + (physical - phys)) as *mut u8);
    }
    // SAFETY: as above.
    let next = unsafe { &mut *ptr::addr_of_mut!(MMIO_NEXT) };
    let virt = MMIO_BASE + *next;
    if (*next).checked_add(pages * PAGE)? > MAX_PHYS_MAP {
        return None;
    }
    for index in 0..pages {
        let leaf = leaf_entry(virt + index * PAGE)?;
        // SAFETY: leaf points into a page-table page reached via the physical map.
        unsafe {
            // Present | writable | PWT | PCD (uncached) | no-execute.
            leaf.write_volatile((first + index * PAGE) | 0x1b | ptr::addr_of!(NO_EXECUTE).read());
            asm!("invlpg [{a}]", a = in(reg) (virt + index * PAGE) as usize, options(nostack, preserves_flags));
        }
    }
    *next += pages * PAGE;
    mappings.push((first, end - first, virt));
    Some((virt + (physical - first)) as *mut u8)
}

/// (physical start, length, virtual start) of every MMIO mapping.
static mut MMIO_MAPPINGS: alloc::vec::Vec<(u64, u64, u64)> = alloc::vec::Vec::new();
/// Next free offset inside the MMIO window.
static mut MMIO_NEXT: u64 = 0;

/// Walk (and create) the 4 KiB leaf entry for `virt` in the kernel tables.
fn leaf_entry(virt: u64) -> Option<*mut u64> {
    // SAFETY: ROOT is the kernel PML4; every table is reachable through the
    // physical map, and only the foreground kernel edits these tables.
    unsafe {
        let mut table = phys_to_virt(ptr::addr_of!(ROOT).read()) as *mut u64;
        for shift in [39u64, 30, 21] {
            let entry = table.add(((virt >> shift) & 0x1ff) as usize);
            let mut value = entry.read_volatile();
            if value & 1 == 0 {
                let (physical, _) = alloc_contiguous(PAGE as usize, PAGE as usize, u64::MAX)?;
                value = physical | 0x03;
                entry.write_volatile(value);
            } else if value & 0x80 != 0 {
                return None;
            }
            table = phys_to_virt(value & ADDRESS_MASK) as *mut u64;
        }
        Some(table.add(((virt >> 12) & 0x1ff) as usize))
    }
}
