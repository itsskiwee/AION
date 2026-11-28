//! Small, bounded FAT32 implementation shared with the kernel. It supports
//! MBR FAT32 volumes, 8.3 names, directories and files up to 1 MiB.
extern crate alloc;

use aion_gui::DirEntry;
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

pub const SECTOR_SIZE: usize = 512;
pub const MAX_FILE_SIZE: usize = 1024 * 1024;
const EOC: u32 = 0x0fff_ffff;
const EOC_MIN: u32 = 0x0fff_fff8;
const MAX_PATH_BYTES: usize = 260;
const MAX_DIRECTORY_CLUSTERS: u32 = 256;
const MAX_DIRECTORY_ENTRIES: usize = 8192;

pub trait BlockDevice {
    fn sectors(&self) -> u64;
    fn read_sector(&mut self, lba: u64, out: &mut [u8; SECTOR_SIZE]) -> Result<(), Error>;
    fn write_sector(&mut self, lba: u64, data: &[u8; SECTOR_SIZE]) -> Result<(), Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Io,
    InvalidVolume,
    InvalidPath,
    NotFound,
    NotDirectory,
    IsDirectory,
    AlreadyExists,
    TooLarge,
    NoSpace,
    Corrupt,
}

#[derive(Clone, Copy)]
struct Entry {
    name: [u8; 11],
    directory: bool,
    cluster: u32,
    size: u32,
    sector: u64,
    offset: usize,
}

#[derive(Clone, Copy)]
struct Location {
    sector: u64,
    offset: usize,
}

#[derive(Clone, Copy)]
pub struct Volume {
    start: u64,
    sectors: u64,
    fat_start: u64,
    fat_sectors: u32,
    fat_count: u8,
    data_start: u64,
    cluster_count: u32,
    sectors_per_cluster: u8,
    root_cluster: u32,
}

impl Volume {
    pub fn mount<D: BlockDevice>(device: &mut D) -> Result<Self, Error> {
        let mut mbr = [0u8; SECTOR_SIZE];
        device.read_sector(0, &mut mbr)?;
        if mbr[510..512] != [0x55, 0xaa] {
            return Err(Error::InvalidVolume);
        }
        let mut partition = None;
        for i in 0..4 {
            let at = 446 + i * 16;
            if matches!(mbr[at + 4], 0x0b | 0x0c) {
                let start = u32::from_le_bytes(
                    mbr[at + 8..at + 12]
                        .try_into()
                        .map_err(|_| Error::InvalidVolume)?,
                ) as u64;
                let sectors = u32::from_le_bytes(
                    mbr[at + 12..at + 16]
                        .try_into()
                        .map_err(|_| Error::InvalidVolume)?,
                ) as u64;
                if start == 0
                    || sectors == 0
                    || start
                        .checked_add(sectors)
                        .is_none_or(|end| end > device.sectors())
                {
                    return Err(Error::InvalidVolume);
                }
                partition = Some((start, sectors));
                break;
            }
        }
        let (start, partition_sectors) = partition.ok_or(Error::InvalidVolume)?;
        let mut boot = [0u8; SECTOR_SIZE];
        device.read_sector(start, &mut boot)?;
        if boot[510..512] != [0x55, 0xaa] || u16at(&boot, 11)? as usize != SECTOR_SIZE {
            return Err(Error::InvalidVolume);
        }
        let spc = boot[13];
        let reserved = u16at(&boot, 14)? as u32;
        let fats = boot[16];
        let fat_sectors = u32at(&boot, 36)?;
        let total = if u16at(&boot, 19)? != 0 {
            u16at(&boot, 19)? as u32
        } else {
            u32at(&boot, 32)?
        };
        let root_cluster = u32at(&boot, 44)? & 0x0fff_ffff;
        if spc == 0
            || !spc.is_power_of_two()
            || reserved == 0
            || !(1..=2).contains(&fats)
            || fat_sectors == 0
            || total == 0
            || u16at(&boot, 17)? != 0
            || u16at(&boot, 22)? != 0
            || u32at(&boot, 36)? == 0
            || total as u64 > partition_sectors
        {
            return Err(Error::InvalidVolume);
        }
        let metadata = reserved
            .checked_add(
                (fats as u32)
                    .checked_mul(fat_sectors)
                    .ok_or(Error::InvalidVolume)?,
            )
            .ok_or(Error::InvalidVolume)?;
        if metadata >= total {
            return Err(Error::InvalidVolume);
        }
        let clusters = (total - metadata) / spc as u32;
        if !(65_525..=2_000_000).contains(&clusters)
            || root_cluster < 2
            || root_cluster >= clusters.saturating_add(2)
            || (clusters as u64 + 2) * 4 > fat_sectors as u64 * SECTOR_SIZE as u64
        {
            return Err(Error::InvalidVolume);
        }
        Ok(Self {
            start,
            sectors: total as u64,
            fat_start: start + reserved as u64,
            fat_sectors,
            fat_count: fats,
            data_start: start + metadata as u64,
            cluster_count: clusters,
            sectors_per_cluster: spc,
            root_cluster,
        })
    }

    pub fn list_dir<D: BlockDevice>(
        &self,
        device: &mut D,
        path: &str,
    ) -> Result<Vec<DirEntry>, Error> {
        let (cluster, dir) = self.resolve(device, path)?;
        if !dir {
            return Err(Error::NotDirectory);
        }
        let entries = self.entries(device, cluster)?;
        Ok(entries
            .into_iter()
            .map(|e| {
                let name = display_name(&e.name);
                DirEntry {
                    name,
                    is_dir: e.directory,
                    size: e.size as u64,
                }
            })
            .collect())
    }

    pub fn read_file<D: BlockDevice>(
        &self,
        device: &mut D,
        path: &str,
        output: &mut [u8],
    ) -> Result<usize, Error> {
        let entry = self.lookup(device, path)?.ok_or(Error::NotFound)?;
        if entry.directory {
            return Err(Error::IsDirectory);
        }
        let size = entry.size as usize;
        if size > MAX_FILE_SIZE || size > output.len() {
            return Err(Error::TooLarge);
        }
        let mut cluster = entry.cluster;
        let mut copied = 0usize;
        let mut seen = 0u32;
        while copied < size {
            if cluster < 2 || cluster >= self.cluster_count + 2 || seen >= self.cluster_count {
                return Err(Error::Corrupt);
            }
            seen += 1;
            for sector_offset in 0..self.sectors_per_cluster as u64 {
                if copied == size {
                    break;
                }
                let mut sector = [0u8; SECTOR_SIZE];
                device.read_sector(self.cluster_lba(cluster)? + sector_offset, &mut sector)?;
                let n = (size - copied).min(SECTOR_SIZE);
                output[copied..copied + n].copy_from_slice(&sector[..n]);
                copied += n;
            }
            if copied < size {
                cluster = self.next_cluster(device, cluster)?;
            }
        }
        Ok(copied)
    }

    pub fn write_file<D: BlockDevice>(
        &self,
        device: &mut D,
        path: &str,
        data: &[u8],
    ) -> Result<(), Error> {
        if data.len() > MAX_FILE_SIZE {
            return Err(Error::TooLarge);
        }
        let (parent_path, name) = split_parent(path)?;
        let short = short_name(name)?;
        let parent = self.resolve(device, parent_path)?;
        if !parent.1 {
            return Err(Error::NotDirectory);
        }
        if let Some(old) = self.lookup_child(device, parent.0, &short)? {
            if old.directory {
                return Err(Error::IsDirectory);
            }
            self.free_chain(device, old.cluster)?;
            let mut raw = [0u8; SECTOR_SIZE];
            device.read_sector(old.sector, &mut raw)?;
            raw[old.offset..old.offset + 32].fill(0);
            device.write_sector(old.sector, &raw)?;
        }
        let clusters_needed = data.len().div_ceil(self.cluster_bytes());
        let clusters = self.allocate_chain(device, clusters_needed)?;
        let mut written = 0usize;
        for cluster in &clusters {
            for offset in 0..self.sectors_per_cluster as u64 {
                let mut sector = [0u8; SECTOR_SIZE];
                let count = (data.len() - written).min(SECTOR_SIZE);
                if count != 0 {
                    sector[..count].copy_from_slice(&data[written..written + count]);
                    written += count;
                }
                device.write_sector(self.cluster_lba(*cluster)? + offset, &sector)?;
            }
        }
        let slot = self.free_slot(device, parent.0)?;
        self.write_entry(
            device,
            slot,
            &short,
            false,
            clusters.first().copied().unwrap_or(0),
            data.len() as u32,
        )
    }

    pub fn mkdir<D: BlockDevice>(&self, device: &mut D, path: &str) -> Result<(), Error> {
        let (parent_path, name) = split_parent(path)?;
        let short = short_name(name)?;
        let parent = self.resolve(device, parent_path)?;
        if !parent.1 {
            return Err(Error::NotDirectory);
        }
        if self.lookup_child(device, parent.0, &short)?.is_some() {
            return Err(Error::AlreadyExists);
        }
        let cluster = self.allocate_chain(device, 1)?[0];
        for offset in 0..self.sectors_per_cluster as u64 {
            let mut data = [0u8; SECTOR_SIZE];
            if offset == 0 {
                let dot = [
                    b'.', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ',
                ];
                make_entry(&mut data[0..32], &dot, true, cluster, 0)?;
                make_entry(
                    &mut data[32..64],
                    &[
                        b'.', b'.', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ',
                    ],
                    true,
                    parent.0,
                    0,
                )?;
            }
            device.write_sector(self.cluster_lba(cluster)? + offset, &data)?;
        }
        let slot = self.free_slot(device, parent.0)?;
        self.write_entry(device, slot, &short, true, cluster, 0)
    }

    fn resolve<D: BlockDevice>(&self, device: &mut D, path: &str) -> Result<(u32, bool), Error> {
        let parts = path_parts(path)?;
        let mut cluster = self.root_cluster;
        for (index, part) in parts.iter().enumerate() {
            let name = short_name(part)?;
            let entry = self
                .lookup_child(device, cluster, &name)?
                .ok_or(Error::NotFound)?;
            if index + 1 < parts.len() {
                if !entry.directory {
                    return Err(Error::NotDirectory);
                }
                cluster = entry.cluster;
            } else {
                return Ok((entry.cluster, entry.directory));
            }
        }
        Ok((cluster, true))
    }
    fn lookup<D: BlockDevice>(&self, device: &mut D, path: &str) -> Result<Option<Entry>, Error> {
        let (parent, name) = split_parent(path)?;
        let dir = self.resolve(device, parent)?;
        if !dir.1 {
            return Err(Error::NotDirectory);
        }
        self.lookup_child(device, dir.0, &short_name(name)?)
    }
    fn lookup_child<D: BlockDevice>(
        &self,
        device: &mut D,
        cluster: u32,
        name: &[u8; 11],
    ) -> Result<Option<Entry>, Error> {
        Ok(self
            .entries_with_location(device, cluster)?
            .into_iter()
            .find(|entry| &entry.name == name))
    }
    fn entries<D: BlockDevice>(&self, device: &mut D, cluster: u32) -> Result<Vec<Entry>, Error> {
        self.entries_with_location(device, cluster)
    }
    fn entries_with_location<D: BlockDevice>(
        &self,
        device: &mut D,
        mut cluster: u32,
    ) -> Result<Vec<Entry>, Error> {
        let mut out = Vec::new();
        let mut traversed = 0;
        loop {
            if cluster < 2
                || cluster >= self.cluster_count + 2
                || traversed >= MAX_DIRECTORY_CLUSTERS
            {
                return Err(Error::Corrupt);
            }
            traversed += 1;
            for offset in 0..self.sectors_per_cluster as u64 {
                let lba = self.cluster_lba(cluster)? + offset;
                let mut sector = [0u8; SECTOR_SIZE];
                device.read_sector(lba, &mut sector)?;
                for (slot, raw) in sector.chunks_exact(32).enumerate() {
                    if raw[0] == 0 {
                        return Ok(out);
                    }
                    if raw[0] == 0xe5 || raw[11] == 0x0f || raw[11] & 0x08 != 0 || raw[0] == b'.' {
                        continue;
                    }
                    let lo = u16::from_le_bytes([raw[26], raw[27]]) as u32;
                    let hi = u16::from_le_bytes([raw[20], raw[21]]) as u32;
                    out.push(Entry {
                        name: raw[..11].try_into().map_err(|_| Error::Corrupt)?,
                        directory: raw[11] & 0x10 != 0,
                        cluster: (hi << 16) | lo,
                        size: u32::from_le_bytes(
                            raw[28..32].try_into().map_err(|_| Error::Corrupt)?,
                        ),
                        sector: lba,
                        offset: slot * 32,
                    });
                    if out.len() >= MAX_DIRECTORY_ENTRIES {
                        return Err(Error::TooLarge);
                    }
                }
            }
            let next = self.next_cluster(device, cluster)?;
            if next >= EOC_MIN {
                return Ok(out);
            }
            cluster = next;
        }
    }
    fn cluster_bytes(&self) -> usize {
        self.sectors_per_cluster as usize * SECTOR_SIZE
    }
    fn cluster_lba(&self, cluster: u32) -> Result<u64, Error> {
        if cluster < 2 || cluster >= self.cluster_count + 2 {
            return Err(Error::Corrupt);
        }
        let lba = self
            .data_start
            .checked_add(
                (cluster as u64 - 2)
                    .checked_mul(self.sectors_per_cluster as u64)
                    .ok_or(Error::Corrupt)?,
            )
            .ok_or(Error::Corrupt)?;
        if lba + self.sectors_per_cluster as u64 > self.start + self.sectors {
            Err(Error::Corrupt)
        } else {
            Ok(lba)
        }
    }
    fn next_cluster<D: BlockDevice>(&self, device: &mut D, cluster: u32) -> Result<u32, Error> {
        let byte = cluster.checked_mul(4).ok_or(Error::Corrupt)? as u64;
        let sector = self.fat_start + byte / 512;
        if byte / 512 >= self.fat_sectors as u64 {
            return Err(Error::Corrupt);
        }
        let mut raw = [0u8; 512];
        device.read_sector(sector, &mut raw)?;
        let i = (byte % 512) as usize;
        Ok(u32::from_le_bytes(raw[i..i + 4].try_into().map_err(|_| Error::Corrupt)?) & 0x0fff_ffff)
    }
    fn set_fat<D: BlockDevice>(
        &self,
        device: &mut D,
        cluster: u32,
        value: u32,
    ) -> Result<(), Error> {
        let byte = cluster.checked_mul(4).ok_or(Error::Corrupt)? as u64;
        let offset = (byte % 512) as usize;
        for copy in 0..self.fat_count {
            let lba = self.fat_start + copy as u64 * self.fat_sectors as u64 + byte / 512;
            let mut raw = [0u8; 512];
            device.read_sector(lba, &mut raw)?;
            let current = u32::from_le_bytes(
                raw[offset..offset + 4]
                    .try_into()
                    .map_err(|_| Error::Corrupt)?,
            );
            raw[offset..offset + 4]
                .copy_from_slice(&((current & 0xf000_0000) | (value & 0x0fff_ffff)).to_le_bytes());
            device.write_sector(lba, &raw)?;
        }
        Ok(())
    }
    fn allocate_chain<D: BlockDevice>(
        &self,
        device: &mut D,
        count: usize,
    ) -> Result<Vec<u32>, Error> {
        if count == 0 {
            return Ok(Vec::new());
        }
        if count > self.cluster_count as usize {
            return Err(Error::TooLarge);
        }
        let mut selected = Vec::with_capacity(count);
        let mut cluster = 2u32;
        while cluster < self.cluster_count + 2 && selected.len() < count {
            if self.next_cluster(device, cluster)? == 0 {
                selected.push(cluster);
            }
            cluster += 1;
        }
        if selected.len() != count {
            return Err(Error::NoSpace);
        }
        for (i, c) in selected.iter().copied().enumerate() {
            self.set_fat(device, c, selected.get(i + 1).copied().unwrap_or(EOC))?;
        }
        Ok(selected)
    }
    fn free_chain<D: BlockDevice>(&self, device: &mut D, mut cluster: u32) -> Result<(), Error> {
        let mut count = 0;
        let max_clusters = MAX_FILE_SIZE.div_ceil(self.cluster_bytes()) + 1;
        while cluster >= 2 && cluster < self.cluster_count + 2 && count < max_clusters {
            let next = self.next_cluster(device, cluster)?;
            self.set_fat(device, cluster, 0)?;
            count += 1;
            if next >= EOC_MIN {
                return Ok(());
            }
            cluster = next;
        }
        if count == 0 {
            Ok(())
        } else {
            Err(Error::Corrupt)
        }
    }
    fn free_slot<D: BlockDevice>(
        &self,
        device: &mut D,
        mut cluster: u32,
    ) -> Result<Location, Error> {
        for _ in 0..MAX_DIRECTORY_CLUSTERS {
            for off in 0..self.sectors_per_cluster as u64 {
                let lba = self.cluster_lba(cluster)? + off;
                let mut sector = [0u8; 512];
                device.read_sector(lba, &mut sector)?;
                if let Some(slot) = sector
                    .chunks_exact(32)
                    .position(|e| e[0] == 0 || e[0] == 0xe5)
                {
                    return Ok(Location {
                        sector: lba,
                        offset: slot * 32,
                    });
                }
            }
            let next = self.next_cluster(device, cluster)?;
            if next >= EOC_MIN {
                let fresh = self.allocate_chain(device, 1)?[0];
                self.set_fat(device, cluster, fresh)?;
                let lba = self.cluster_lba(fresh)?;
                for sector_offset in 0..self.sectors_per_cluster as u64 {
                    device.write_sector(lba + sector_offset, &[0; 512])?;
                }
                return Ok(Location {
                    sector: lba,
                    offset: 0,
                });
            }
            cluster = next;
        }
        Err(Error::Corrupt)
    }
    fn write_entry<D: BlockDevice>(
        &self,
        device: &mut D,
        loc: Location,
        name: &[u8; 11],
        directory: bool,
        cluster: u32,
        size: u32,
    ) -> Result<(), Error> {
        let mut sector = [0u8; 512];
        device.read_sector(loc.sector, &mut sector)?;
        make_entry(
            &mut sector[loc.offset..loc.offset + 32],
            name,
            directory,
            cluster,
            size,
        )?;
        device.write_sector(loc.sector, &sector)
    }
}

fn path_parts(path: &str) -> Result<Vec<&str>, Error> {
    if !path.starts_with('/') || !path.is_ascii() || path.len() > MAX_PATH_BYTES {
        return Err(Error::InvalidPath);
    }
    let mut parts = Vec::new();
    for p in path.split('/').filter(|p| !p.is_empty()) {
        if p == "." || p == ".." {
            return Err(Error::InvalidPath);
        }
        parts.push(p);
    }
    Ok(parts)
}
fn split_parent(path: &str) -> Result<(&str, &str), Error> {
    let _ = path_parts(path)?;
    let idx = path.rfind('/').ok_or(Error::InvalidPath)?;
    let name = &path[idx + 1..];
    if name.is_empty() {
        return Err(Error::InvalidPath);
    }
    let parent = if idx == 0 { "/" } else { &path[..idx] };
    Ok((parent, name))
}
fn short_name(name: &str) -> Result<[u8; 11], Error> {
    if name.is_empty() || !name.is_ascii() {
        return Err(Error::InvalidPath);
    }
    let mut result = [b' '; 11];
    let mut dot = None;
    for (i, b) in name.bytes().enumerate() {
        if b == b'.' {
            if dot.is_some() || i == 0 || i + 1 == name.len() {
                return Err(Error::InvalidPath);
            }
            dot = Some(i);
            continue;
        }
        let b = b.to_ascii_uppercase();
        if !b.is_ascii_alphanumeric() && !b"_$~!#%&-{}()@'`".contains(&b) {
            return Err(Error::InvalidPath);
        }
        let at = if let Some(d) = dot {
            if i - d - 1 >= 3 {
                return Err(Error::InvalidPath);
            }
            8 + i - d - 1
        } else {
            if i >= 8 {
                return Err(Error::InvalidPath);
            }
            i
        };
        result[at] = b;
    }
    Ok(result)
}
fn display_name(name: &[u8; 11]) -> String {
    let base = String::from_utf8_lossy(&name[..8]).trim_end().to_string();
    let ext = String::from_utf8_lossy(&name[8..]).trim_end().to_string();
    if ext.is_empty() {
        base
    } else {
        format!("{base}.{ext}")
    }
}
fn make_entry(
    raw: &mut [u8],
    name: &[u8; 11],
    directory: bool,
    cluster: u32,
    size: u32,
) -> Result<(), Error> {
    if raw.len() != 32 {
        return Err(Error::Corrupt);
    }
    raw.fill(0);
    raw[..11].copy_from_slice(name);
    raw[11] = if directory { 0x10 } else { 0x20 };
    raw[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    raw[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    raw[28..32].copy_from_slice(&size.to_le_bytes());
    Ok(())
}
fn u16at(b: &[u8], i: usize) -> Result<u16, Error> {
    Ok(u16::from_le_bytes(
        b.get(i..i + 2)
            .ok_or(Error::Corrupt)?
            .try_into()
            .map_err(|_| Error::Corrupt)?,
    ))
}
fn u32at(b: &[u8], i: usize) -> Result<u32, Error> {
    Ok(u32::from_le_bytes(
        b.get(i..i + 4)
            .ok_or(Error::Corrupt)?
            .try_into()
            .map_err(|_| Error::Corrupt)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct MemDisk {
        bytes: Vec<u8>,
    }
    impl BlockDevice for MemDisk {
        fn sectors(&self) -> u64 {
            (self.bytes.len() / 512) as u64
        }
        fn read_sector(&mut self, lba: u64, out: &mut [u8; 512]) -> Result<(), Error> {
            let at = lba as usize * 512;
            let Some(src) = self.bytes.get(at..at + 512) else {
                return Err(Error::Io);
            };
            out.copy_from_slice(src);
            Ok(())
        }
        fn write_sector(&mut self, lba: u64, data: &[u8; 512]) -> Result<(), Error> {
            let at = lba as usize * 512;
            let Some(dst) = self.bytes.get_mut(at..at + 512) else {
                return Err(Error::Io);
            };
            dst.copy_from_slice(data);
            Ok(())
        }
    }
    fn fixture() -> MemDisk {
        const START: u32 = 1;
        const RESERVED: u32 = 32;
        const FAT_SECTORS: u32 = 512;
        const CLUSTERS: u32 = 65_525;
        const TOTAL: u32 = RESERVED + 2 * FAT_SECTORS + CLUSTERS;
        let mut d = MemDisk {
            bytes: vec![0; (TOTAL as usize + START as usize) * 512],
        };
        let mut mbr = [0; 512];
        mbr[450] = 0x0c;
        mbr[454..458].copy_from_slice(&START.to_le_bytes());
        mbr[458..462].copy_from_slice(&TOTAL.to_le_bytes());
        mbr[510..512].copy_from_slice(&[0x55, 0xaa]);
        d.write_sector(0, &mbr).unwrap();
        let mut boot = [0; 512];
        boot[11..13].copy_from_slice(&512u16.to_le_bytes());
        boot[13] = 1;
        boot[14..16].copy_from_slice(&(RESERVED as u16).to_le_bytes());
        boot[16] = 2;
        boot[32..36].copy_from_slice(&TOTAL.to_le_bytes());
        boot[36..40].copy_from_slice(&FAT_SECTORS.to_le_bytes());
        boot[44..48].copy_from_slice(&2u32.to_le_bytes());
        boot[510..512].copy_from_slice(&[0x55, 0xaa]);
        d.write_sector(START as u64, &boot).unwrap();
        for fat in 0..2 {
            let mut sector = [0; 512];
            sector[..4].copy_from_slice(&0x0fff_fff8u32.to_le_bytes());
            sector[4..8].copy_from_slice(&0x0fff_ffffu32.to_le_bytes());
            sector[8..12].copy_from_slice(&0x0fff_ffffu32.to_le_bytes());
            d.write_sector((START + RESERVED + fat * FAT_SECTORS) as u64, &sector)
                .unwrap();
        }
        d
    }
    #[test]
    fn creates_directories_and_reads_overwritten_files() {
        let mut disk = fixture();
        let volume = Volume::mount(&mut disk).unwrap();
        volume.mkdir(&mut disk, "/DOCS").unwrap();
        volume
            .write_file(&mut disk, "/DOCS/HELLO.TXT", b"hello FAT32")
            .unwrap();
        let entries = volume.list_dir(&mut disk, "/DOCS").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "HELLO.TXT");
        let mut out = [0; 64];
        let n = volume
            .read_file(&mut disk, "/DOCS/HELLO.TXT", &mut out)
            .unwrap();
        assert_eq!(&out[..n], b"hello FAT32");
        volume
            .write_file(&mut disk, "/DOCS/HELLO.TXT", b"saved again")
            .unwrap();
        let n = volume
            .read_file(&mut disk, "/DOCS/HELLO.TXT", &mut out)
            .unwrap();
        assert_eq!(&out[..n], b"saved again");
    }
    #[test]
    fn rejects_escaping_and_long_paths() {
        let mut disk = fixture();
        let volume = Volume::mount(&mut disk).unwrap();
        assert!(matches!(
            volume.list_dir(&mut disk, "/../"),
            Err(Error::InvalidPath)
        ));
        assert!(matches!(
            volume.write_file(&mut disk, "/TOO-LONG-NAME.TXT", b"x"),
            Err(Error::InvalidPath)
        ));
    }
}
