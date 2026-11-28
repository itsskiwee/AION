//! Read-only boot modules copied from `\\AION\\MOD` by the UEFI loader.

use aion_boot_protocol::{BootInfo, MAX_BOOT_MODULES, ModuleRecord};
use core::{
    slice,
    sync::atomic::{AtomicU64, Ordering},
};

static TABLE_PHYSICAL: AtomicU64 = AtomicU64::new(0);
static COUNT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn initialize(info: &BootInfo) {
    let count = info.modules_count.min(MAX_BOOT_MODULES as u64);
    if count == 0 || info.modules_physical == 0 {
        return;
    }
    TABLE_PHYSICAL.store(info.modules_physical, Ordering::Release);
    COUNT.store(count, Ordering::Release);
}

/// Return a loaded module by its case-sensitive filename.
pub fn get(name: &str) -> Option<&'static [u8]> {
    if name.is_empty() || name.len() > 32 {
        return None;
    }
    let count = COUNT.load(Ordering::Acquire) as usize;
    let physical = TABLE_PHYSICAL.load(Ordering::Acquire);
    if count == 0 || physical == 0 {
        return None;
    }
    let table = crate::mm::phys_to_virt(physical).cast::<ModuleRecord>();
    // SAFETY: the loader validates and retains this bounded record table for
    // the lifetime of the kernel, and physical mapping is installed first.
    let records = unsafe { slice::from_raw_parts(table, count) };
    let module = records.iter().find(|record| {
        let end = record
            .name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(record.name.len());
        &record.name[..end] == name.as_bytes()
    })?;
    let size = usize::try_from(module.size).ok()?;
    if size == 0 {
        return None;
    }
    let bytes = crate::mm::phys_to_virt(module.physical_address);
    // SAFETY: each range was allocated and populated by the loader before
    // ExitBootServices and remains reserved in the boot memory map.
    Some(unsafe { slice::from_raw_parts(bytes, size) })
}
