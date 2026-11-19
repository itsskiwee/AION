#![no_std]

//! Stable, pointer-free data exchanged between Aunivra loaders and kernels.

pub const BOOT_INFO_MAGIC: [u8; 8] = *b"AUNIVRA\0";
pub const BOOT_INFO_VERSION: u32 = 1;

/// Framebuffer pixel layouts understood by the kernel console.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FramebufferFormat {
    None = 0,
    Rgbx8888 = 1,
    Bgrx8888 = 2,
    Rgb888 = 3,
    Bgr888 = 4,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryType {
    Usable = 1,
    Reserved = 2,
    AcpiReclaimable = 3,
    AcpiNvs = 4,
    KernelImage = 5,
    KernelStack = 6,
    BootInfo = 7,
    LoaderReclaimable = 8,
    Framebuffer = 9,
    BadMemory = 10,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryRegion {
    pub physical_base: u64,
    pub length: u64,
    pub kind: u32,
    pub attributes: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BootInfo {
    pub magic: [u8; 8],
    pub version: u32,
    pub structure_size: u32,
    pub memory_map_physical: u64,
    pub memory_map_count: u64,
    pub kernel_physical_base: u64,
    pub kernel_virtual_base: u64,
    pub kernel_size: u64,
    pub stack_virtual_base: u64,
    pub stack_size: u64,
    /// Physical address of the firmware RSDP, or zero if unavailable.
    pub acpi_rsdp_physical: u64,
    pub framebuffer_physical: u64,
    pub framebuffer_size: u64,
    pub framebuffer_width: u32,
    pub framebuffer_height: u32,
    pub framebuffer_pitch: u32,
    pub framebuffer_format: u32,
    pub page_table_root_physical: u64,
    pub framebuffer_virtual_base: u64,
    /// Bytes allocated for the page tables that remain active at kernel entry.
    pub page_table_bytes: u64,
    /// Bytes reserved for the `BootInfo` object itself.
    pub boot_info_bytes: u64,
    /// Capacity in bytes of the memory-map backing allocation.
    pub memory_map_bytes: u64,
}

impl BootInfo {
    pub const fn new() -> Self {
        Self {
            magic: BOOT_INFO_MAGIC,
            version: BOOT_INFO_VERSION,
            structure_size: core::mem::size_of::<Self>() as u32,
            memory_map_physical: 0,
            memory_map_count: 0,
            kernel_physical_base: 0,
            kernel_virtual_base: 0,
            kernel_size: 0,
            stack_virtual_base: 0,
            stack_size: 0,
            acpi_rsdp_physical: 0,
            framebuffer_physical: 0,
            framebuffer_size: 0,
            framebuffer_width: 0,
            framebuffer_height: 0,
            framebuffer_pitch: 0,
            framebuffer_format: 0,
            page_table_root_physical: 0,
            framebuffer_virtual_base: 0,
            page_table_bytes: 0,
            boot_info_bytes: 0,
            memory_map_bytes: 0,
        }
    }
}

impl Default for BootInfo {
    fn default() -> Self {
        Self::new()
    }
}
