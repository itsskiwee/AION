//! Files for desktop apps. Owner: G2. Start read-only over the boot volume
//! (`crate::boot_files`), then add the writable data disk (virtio-blk +
//! FAT32) so Text Editor and Notes can save.

use aion_apps_files::fat32::{BlockDevice, Error as FatError, SECTOR_SIZE, Volume as FatVolume};
use aion_gui::DirEntry;
use alloc::{string::String, vec, vec::Vec};

#[path = "../virtio_blk.rs"]
mod virtio_blk;

struct DataDisk;
impl BlockDevice for DataDisk {
    fn sectors(&self) -> u64 {
        virtio_blk::sectors().unwrap_or(0)
    }
    fn read_sector(&mut self, lba: u64, out: &mut [u8; SECTOR_SIZE]) -> Result<(), FatError> {
        virtio_blk::read_sector(lba, out).map_err(|_| FatError::Io)
    }
    fn write_sector(&mut self, lba: u64, data: &[u8; SECTOR_SIZE]) -> Result<(), FatError> {
        virtio_blk::write_sector(lba, data).map_err(|_| FatError::Io)
    }
}

static mut DATA_VOLUME: Option<FatVolume> = None;

/// Initialize and mount the writable disk. G1 may call this during desktop
/// startup; first access to `/DATA` also initializes it lazily.
pub fn init() -> bool {
    data_volume("/DATA").is_ok()
}

pub fn list_dir(path: &str) -> Result<Vec<DirEntry>, String> {
    let path = normalize_path(path)?;
    if let Some(data_path) = data_path(path.as_str()) {
        let volume = data_volume(path.as_str())?;
        return volume
            .list_dir(&mut DataDisk, data_path)
            .map_err(|e| fat_error(path.as_str(), e));
    }
    let volume = crate::boot_files::Volume::open().map_err(|e| format_error(path.as_str(), e))?;
    let entries = volume
        .list_entries(path.as_bytes())
        .map_err(|e| format_error(path.as_str(), e))?;
    let mut entries: Vec<DirEntry> = entries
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
        .collect();
    if path == "/" && virtio_blk::init() {
        entries.push(DirEntry {
            name: "DATA".into(),
            is_dir: true,
            size: 0,
        });
    }
    Ok(entries)
}

pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    let path = normalize_path(path)?;
    if let Some(data_path) = data_path(path.as_str()) {
        let volume = data_volume(path.as_str())?;
        let mut output = vec![0; aion_apps_files::fat32::MAX_FILE_SIZE];
        let length = volume
            .read_file(&mut DataDisk, data_path, &mut output)
            .map_err(|e| fat_error(path.as_str(), e))?;
        output.truncate(length);
        return Ok(output);
    }
    let volume = crate::boot_files::Volume::open().map_err(|e| format_error(path.as_str(), e))?;
    let mut output = vec![0; crate::boot_files::MAX_FILE_BYTES];
    let length = volume
        .read_file(path.as_bytes(), &mut output)
        .map_err(|e| format_error(path.as_str(), e))?;
    output.truncate(length);
    Ok(output)
}

pub fn write_file(path: &str, _data: &[u8]) -> Result<(), String> {
    let path = normalize_path(path)?;
    let Some(data_path) = data_path(path.as_str()) else {
        return Err(alloc::format!("{path}: boot volume is read-only"));
    };
    let volume = data_volume(path.as_str())?;
    volume
        .write_file(&mut DataDisk, data_path, _data)
        .map_err(|e| fat_error(path.as_str(), e))
}

pub fn mkdir(path: &str) -> Result<(), String> {
    let path = normalize_path(path)?;
    let Some(data_path) = data_path(path.as_str()) else {
        return Err(alloc::format!("{path}: boot volume is read-only"));
    };
    let volume = data_volume(path.as_str())?;
    volume
        .mkdir(&mut DataDisk, data_path)
        .map_err(|e| fat_error(path.as_str(), e))
}

fn data_path(path: &str) -> Option<&str> {
    if path.eq_ignore_ascii_case("/DATA") {
        Some("/")
    } else if path
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("/DATA/"))
    {
        Some(&path[5..])
    } else {
        None
    }
}

fn data_volume(path: &str) -> Result<FatVolume, String> {
    if !virtio_blk::init() {
        return Err(alloc::format!("{path}: data disk not available"));
    }
    // SAFETY: desktop Host calls run serially on the foreground kernel path.
    let current = unsafe { (*core::ptr::addr_of!(DATA_VOLUME)).as_ref().copied() };
    if let Some(volume) = current {
        return Ok(volume);
    }
    let volume = FatVolume::mount(&mut DataDisk).map_err(|e| fat_error(path, e))?;
    // SAFETY: same single foreground path; mount completes before publishing.
    unsafe {
        *core::ptr::addr_of_mut!(DATA_VOLUME) = Some(volume);
    }
    Ok(volume)
}

fn fat_error(path: &str, error: FatError) -> String {
    let reason = match error {
        FatError::Io => "disk I/O error",
        FatError::InvalidVolume => "invalid FAT32 volume",
        FatError::InvalidPath => "invalid 8.3 path",
        FatError::NotFound => "not found",
        FatError::NotDirectory => "not a directory",
        FatError::IsDirectory => "is a directory",
        FatError::AlreadyExists => "already exists",
        FatError::TooLarge => "directory too large or file exceeds 1 MiB",
        FatError::NoSpace => "disk is full",
        FatError::Corrupt => "corrupt FAT32 volume",
    };
    alloc::format!("{path}: {reason}")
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
