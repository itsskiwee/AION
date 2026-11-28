use core::{arch::asm, ptr};

#[cfg(target_arch = "x86_64")]
const BASE: usize = 0xffff_ffff_8020_0000;
#[cfg(target_arch = "x86")]
const BASE: usize = 0xc140_0000;

#[repr(align(4096))]
struct Table([usize; 4096 / size_of::<usize>()]);

// This table lives in the kernel image, which the allocator already reserves.
static mut TABLE: Table = Table([0; 4096 / size_of::<usize>()]);

pub struct Window {
    directory_entry: *mut usize,
    address_mask: u64,
    no_execute: usize,
}

impl Window {
    pub fn install(root_physical: u64) -> Option<Self> {
        let root = root_physical as *mut usize;
        let table_address = (&raw const TABLE).addr();
        // The boot CPU owns the page tables and their loader-allocated
        // levels are still identity mapped. Resolve the kernel's table page
        // through its actual mapping, including when ELF segments are split.
        let directory_entry = unsafe {
            let pde = directory_entry(root, table_address)?;
            let pt = child(pde)?;
            let pte = pt.add((table_address >> 12) & (4096 / size_of::<usize>() - 1));
            let mapping = pte.read_volatile();
            if mapping & 1 == 0 {
                return None;
            }
            let table = mapping & PAGE_ADDRESS_MASK;
            // The window follows the reserved kernel or framebuffer range.
            let entry = directory_entry(root, BASE)?;
            if table == 0 || entry.read_volatile() != 0 {
                return None;
            }
            entry.write_volatile(table | 3);
            entry
        };

        #[cfg(target_arch = "x86")]
        let (address_mask, no_execute) = (u32::MAX as u64, 0);
        #[cfg(target_arch = "x86_64")]
        let (address_mask, no_execute) = {
            use core::arch::x86_64::__cpuid;
            let extended = __cpuid(0x8000_0000).eax;
            let bits = if extended >= 0x8000_0008 {
                (__cpuid(0x8000_0008).eax & 0xff).clamp(32, 52)
            } else {
                36
            };
            let efer: u32;
            // Long mode requires EFER. NX PTE bits are valid only with NXE set.
            unsafe {
                asm!("rdmsr", in("ecx") 0xc000_0080u32, out("eax") efer, out("edx") _,
                     options(nomem, nostack, preserves_flags));
            }
            ((1u64 << bits) - 1, usize::from(efer & (1 << 11) != 0) << 63)
        };
        Some(Self {
            directory_entry,
            address_mask,
            no_execute,
        })
    }

    pub fn read(&mut self, mut physical: u64, mut output: &mut [u8]) -> Option<()> {
        while !output.is_empty() {
            let offset = physical as usize & 0xfff;
            let count = output.len().min(4096 - offset);
            let address = self.map(0, physical & !0xfff, 1)? + offset;
            for (index, byte) in output[..count].iter_mut().enumerate() {
                // A firmware address can be unaligned and outside Rust allocations.
                *byte = unsafe { ptr::without_provenance::<u8>(address + index).read_volatile() };
            }
            output = &mut output[count..];
            physical += count as u64;
        }
        Some(())
    }

    pub fn remove(self) {
        // Identity teardown reloads CR3 before interrupts are enabled.
        unsafe { self.directory_entry.write_volatile(0) };
    }

    pub fn clear_firmware_page(&mut self) {
        Self::write_entry(0, 0);
    }

    pub fn clear_mmio(&mut self, slots: usize) {
        for slot in 1..=slots {
            Self::write_entry(slot, 0);
        }
    }

    pub fn map_mmio(&mut self, slot: usize, physical: u64) -> Option<usize> {
        if physical == 0 {
            return None;
        }
        self.map(slot + 1, physical, 0x1b)
    }

    /// Temporarily map one writable RAM page in this window.
    pub fn map_ram_page(&mut self, slot: usize, physical: u64) -> Option<*mut u8> {
        self.map(slot, physical, 3)
            .map(|address| address as *mut u8)
    }

    fn map(&mut self, slot: usize, physical: u64, flags: usize) -> Option<usize> {
        if physical & (!self.address_mask | 0xfff) != 0 {
            return None;
        }
        Self::write_entry(slot, physical as usize | flags | self.no_execute);
        Some(BASE + slot * 4096)
    }

    fn write_entry(slot: usize, value: usize) {
        assert!(slot < 4096 / size_of::<usize>());
        let address = BASE + slot * 4096;
        // Only boot initialization modifies these entries. Invalidate any
        // previous mapping before touching the selected virtual page again.
        unsafe {
            (&raw mut TABLE.0)
                .cast::<usize>()
                .add(slot)
                .write_volatile(value);
            asm!("invlpg [{address}]", address = in(reg) address, options(nostack, preserves_flags));
        }
    }
}

#[cfg(target_arch = "x86_64")]
const PAGE_ADDRESS_MASK: usize = 0x000f_ffff_ffff_f000;
#[cfg(target_arch = "x86")]
const PAGE_ADDRESS_MASK: usize = 0xffff_f000;

unsafe fn directory_entry(root: *mut usize, address: usize) -> Option<*mut usize> {
    #[cfg(target_arch = "x86")]
    {
        Some(unsafe { root.add((address >> 22) & 1023) })
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let pdpt = child(root.add((address >> 39) & 511))?;
        let pd = child(pdpt.add((address >> 30) & 511))?;
        Some(pd.add((address >> 21) & 511))
    }
}

unsafe fn child(entry: *const usize) -> Option<*mut usize> {
    let entry = unsafe { entry.read_volatile() };
    let physical = entry & PAGE_ADDRESS_MASK;
    #[cfg(target_arch = "x86_64")]
    if physical > u32::MAX as usize {
        return None;
    }
    (entry & 0x81 == 1 && physical != 0).then_some(physical as *mut usize)
}
