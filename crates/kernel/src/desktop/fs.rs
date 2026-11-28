//! Files for desktop apps. Owner: G2. Start read-only over the boot volume
//! (`crate::boot_files`), then add the writable data disk (virtio-blk +
//! FAT32) so Text Editor and Notes can save.

use aion_gui::DirEntry;
use alloc::string::String;
use alloc::vec::Vec;

pub fn list_dir(path: &str) -> Result<Vec<DirEntry>, String> {
    Err(alloc::format!("{path}: file system not available yet"))
}

pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    Err(alloc::format!("{path}: file system not available yet"))
}

pub fn write_file(path: &str, _data: &[u8]) -> Result<(), String> {
    Err(alloc::format!("{path}: storage is read-only for now"))
}
