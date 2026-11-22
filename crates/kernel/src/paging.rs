//! Add writable, supervisor-only kernel mappings while the loader's identity
//! aperture is still active.

use crate::{
    firmware_mapping::Window,
    page_allocator::{PHYSICAL_ADDRESS_LIMIT, PageAllocator},
};
use core::{arch::asm, ptr};

const PAGE_SIZE: u64 = 4096;
#[cfg(target_arch = "x86_64")]
const ADDRESS_MASK: usize = 0x000f_ffff_ffff_f000;
#[cfg(target_arch = "x86")]
const ADDRESS_MASK: usize = 0xffff_f000;

pub fn map_writable_page(
    root_physical: u64,
    virtual_address: usize,
    physical_address: u64,
    allocator: &mut PageAllocator,
    window: &mut Window,
) -> Result<(), ()> {
    if virtual_address as u64 & (PAGE_SIZE - 1) != 0
        || physical_address & (PAGE_SIZE - 1) != 0
        || root_physical & (PAGE_SIZE - 1) != 0
    {
        return Err(());
    }
    #[cfg(target_arch = "x86_64")]
    let (leaf_table_physical, leaf_index) = unsafe {
        let root = root_physical as *mut usize;
        let pdpt = child_table(root.add((virtual_address >> 39) & 0x1ff), allocator, window)?;
        let pd = child_table(pdpt.add((virtual_address >> 30) & 0x1ff), allocator, window)?;
        let pt = child_table(pd.add((virtual_address >> 21) & 0x1ff), allocator, window)?;
        (pt as u64, (virtual_address >> 12) & 0x1ff)
    };
    #[cfg(target_arch = "x86")]
    let (leaf_table_physical, leaf_index) = unsafe {
        let directory = (root_physical as *mut usize).add((virtual_address >> 22) & 0x3ff);
        let entry = directory.read_volatile();
        let table = if entry & 1 == 0 {
            let physical = allocator.allocate_page(PHYSICAL_ADDRESS_LIMIT).ok_or(())?;
            let page = window.map_ram_page(0, physical).ok_or(())?;
            ptr::write_bytes(page, 0, PAGE_SIZE as usize);
            directory.write_volatile(physical as usize | 3);
            physical as usize
        } else {
            if entry & 0x80 != 0 {
                return Err(());
            }
            entry & ADDRESS_MASK
        };
        (table as u64, (virtual_address >> 12) & 0x3ff)
    };

    // The window provides the virtual access needed for RAM page-table pages
    // outside the low identity map. A leaf must be empty before it is claimed.
    let leaf_page = window.map_ram_page(0, leaf_table_physical).ok_or(())?;
    let leaf_entry = unsafe { leaf_page.cast::<usize>().add(leaf_index) };
    if unsafe { leaf_entry.read_volatile() } & 1 != 0 {
        return Err(());
    }
    unsafe { leaf_entry.write_volatile(physical_address as usize | 3) };
    let target = virtual_address as *mut u8;
    // SAFETY: the new writable mapping points at an allocator-owned page.
    unsafe {
        asm!("invlpg [{address}]", address = in(reg) target, options(nostack, preserves_flags));
        ptr::write_bytes(target, 0, PAGE_SIZE as usize);
    }
    Ok(())
}

pub fn unmap_page(root_physical: u64, virtual_address: usize, window: &mut Window) -> bool {
    if virtual_address as u64 & (PAGE_SIZE - 1) != 0 || root_physical & (PAGE_SIZE - 1) != 0 {
        return false;
    }
    #[cfg(target_arch = "x86_64")]
    let leaf_table_physical = unsafe {
        let root = root_physical as *mut usize;
        let mut entry = root.add((virtual_address >> 39) & 0x1ff).read_volatile();
        if entry & 1 == 0 || entry & 0x80 != 0 {
            return false;
        }
        entry = ((entry & ADDRESS_MASK) as *mut usize)
            .add((virtual_address >> 30) & 0x1ff)
            .read_volatile();
        if entry & 1 == 0 || entry & 0x80 != 0 {
            return false;
        }
        entry = ((entry & ADDRESS_MASK) as *mut usize)
            .add((virtual_address >> 21) & 0x1ff)
            .read_volatile();
        if entry & 1 == 0 || entry & 0x80 != 0 {
            return false;
        }
        entry & ADDRESS_MASK
    };
    #[cfg(target_arch = "x86")]
    let leaf_table_physical = unsafe {
        let entry =
            ((root_physical as *mut usize).add((virtual_address >> 22) & 0x3ff)).read_volatile();
        if entry & 1 == 0 || entry & 0x80 != 0 {
            return false;
        }
        entry & ADDRESS_MASK
    };
    let Some(leaf_table) = window.map_ram_page(0, leaf_table_physical as u64) else {
        return false;
    };
    let index = (virtual_address >> 12)
        & if cfg!(target_arch = "x86_64") {
            0x1ff
        } else {
            0x3ff
        };
    let leaf = unsafe { leaf_table.cast::<usize>().add(index) };
    if unsafe { leaf.read_volatile() } & 1 == 0 {
        return false;
    }
    unsafe {
        leaf.write_volatile(0);
        asm!("invlpg [{address}]", address = in(reg) virtual_address as *const u8, options(nostack, preserves_flags));
    }
    true
}

#[cfg(target_arch = "x86_64")]
unsafe fn child_table(
    entry: *mut usize,
    allocator: &mut PageAllocator,
    window: &mut Window,
) -> Result<*mut usize, ()> {
    let value = unsafe { entry.read_volatile() };
    if value & 1 != 0 {
        if value & 0x80 != 0 {
            return Err(());
        }
        return Ok((value & ADDRESS_MASK) as *mut usize);
    }
    let physical = allocator.allocate_page(PHYSICAL_ADDRESS_LIMIT).ok_or(())?;
    let page = window.map_ram_page(0, physical).ok_or(())?;
    unsafe { ptr::write_bytes(page, 0, PAGE_SIZE as usize) };
    unsafe { entry.write_volatile(physical as usize | 3) };
    Ok(physical as *mut usize)
}
