//! Files for desktop apps. Owner: G2. Start read-only over the boot volume
//! (`crate::boot_files`), then add the writable data disk (virtio-blk +
//! FAT32) so Text Editor and Notes can save.

use aion_gui::DirEntry;
use alloc::{string::String, vec, vec::Vec};

pub fn list_dir(path: &str) -> Result<Vec<DirEntry>, String> {
    let path = normalize_path(path)?;
    let volume = crate::boot_files::Volume::open().map_err(|e| format_error(path.as_str(), e))?;
    let entries = volume
        .list_entries(path.as_bytes())
        .map_err(|e| format_error(path.as_str(), e))?;
    Ok(entries
        .into_iter()
        .map(|(name, size)| {
            let is_dir = name.ends_with('/');
            DirEntry {
                name: if is_dir {
                    name[..name.len() - 1].into()
                } else {
                    name
                },
                is_dir,
                size: size as u64,
            }
        })
        .collect())
}

pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    let path = normalize_path(path)?;
    let volume = crate::boot_files::Volume::open().map_err(|e| format_error(path.as_str(), e))?;
    let mut output = vec![0; crate::boot_files::MAX_FILE_BYTES];
    let length = volume
        .read_file(path.as_bytes(), &mut output)
        .map_err(|e| format_error(path.as_str(), e))?;
    output.truncate(length);
    Ok(output)
}

pub fn write_file(path: &str, _data: &[u8]) -> Result<(), String> {
    Err(alloc::format!("{path}: storage is read-only for now"))
}

fn normalize_path(path: &str) -> Result<String, String> {
    if path.is_empty() || !path.starts_with('/') || !path.is_ascii() {
        return Err(alloc::format!("{path}: invalid path"));
    }
    let mut normalized = String::from("/");
    for (index, part) in path.split('/').filter(|part| !part.is_empty()).enumerate() {
        if part == "." || part == ".." || part.len() > 12 {
            return Err(alloc::format!("{path}: unsupported path component"));
        }
        if index != 0 {
            normalized.push('/');
        }
        normalized.push_str(part);
    }
    Ok(normalized)
}

fn format_error(path: &str, error: crate::boot_files::Error) -> String {
    let reason = match error {
        crate::boot_files::Error::Io => "disk I/O error",
        crate::boot_files::Error::InvalidVolume => "invalid boot volume",
        crate::boot_files::Error::InvalidPath => "invalid 8.3 path",
        crate::boot_files::Error::NotFound => "not found",
        crate::boot_files::Error::NotDirectory => "not a directory",
        crate::boot_files::Error::IsDirectory => "is a directory",
        crate::boot_files::Error::TooLarge => "file exceeds boot reader limit",
        crate::boot_files::Error::Corrupt => "corrupt volume",
    };
    alloc::format!("{path}: {reason}")
}
