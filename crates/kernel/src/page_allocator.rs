//! Physical page allocation from the boot memory map.

use aunivra_boot_protocol::{MemoryRegion, MemoryType};

// Intel SDM Vol. 3A, 4.5: the initial 4 KiB paging granule.
const PAGE_SIZE: u64 = 4096;
const MAX_RANGES: usize = 256;
#[cfg(target_arch = "x86")]
const PHYSICAL_LIMIT: u64 = 1u64 << 32;
#[cfg(target_arch = "x86_64")]
// Intel SDM Vol. 3A, 4.5: physical addresses are at most 52 bits wide.
const PHYSICAL_LIMIT: u64 = 1u64 << 52;

#[derive(Clone, Copy, Default)]
struct Range {
    start: u64,
    end: u64,
}

pub struct PageAllocator {
    free: [Range; MAX_RANGES],
    free_count: usize,
    managed: [Range; MAX_RANGES],
    managed_count: usize,
    allocated: [Range; MAX_RANGES],
    allocated_count: usize,
    boot_info: [Range; MAX_RANGES],
    boot_info_count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    RangeCapacity,
    InvalidPage,
}

impl PageAllocator {
    pub const fn new() -> Self {
        Self {
            free: [Range { start: 0, end: 0 }; MAX_RANGES],
            free_count: 0,
            managed: [Range { start: 0, end: 0 }; MAX_RANGES],
            managed_count: 0,
            allocated: [Range { start: 0, end: 0 }; MAX_RANGES],
            allocated_count: 0,
            boot_info: [Range { start: 0, end: 0 }; MAX_RANGES],
            boot_info_count: 0,
        }
    }

    pub fn initialize(&mut self, regions: &[MemoryRegion]) -> Result<(), Error> {
        self.free_count = 0;
        self.managed_count = 0;
        self.allocated_count = 0;
        self.boot_info_count = 0;
        for region in regions {
            let end = region
                .physical_base
                .checked_add(region.length)
                .ok_or(Error::InvalidPage)?
                .min(PHYSICAL_LIMIT);
            if region.physical_base >= PHYSICAL_LIMIT {
                continue;
            }
            let start = region
                .physical_base
                .checked_add(PAGE_SIZE - 1)
                .ok_or(Error::InvalidPage)?
                & !(PAGE_SIZE - 1);
            let end = end & !(PAGE_SIZE - 1);
            if start >= end {
                continue;
            }
            match region.kind {
                kind if kind == MemoryType::Usable as u32 => {
                    self.push_managed(Range { start, end })?;
                    self.push_free(Range { start, end })?;
                }
                kind if kind == MemoryType::BootInfo as u32 => {
                    self.push_managed(Range { start, end })?;
                    if self.boot_info_count == MAX_RANGES {
                        return Err(Error::RangeCapacity);
                    }
                    self.boot_info[self.boot_info_count] = Range { start, end };
                    self.boot_info_count += 1;
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn reclaim_boot_info(&mut self) -> Result<u64, Error> {
        let mut reclaimed = 0u64;
        for index in 0..self.boot_info_count {
            let range = self.boot_info[index];
            self.push_free(range)?;
            reclaimed = reclaimed
                .checked_add(range.end - range.start)
                .ok_or(Error::InvalidPage)?;
        }
        self.boot_info_count = 0;
        Ok(reclaimed)
    }

    pub fn allocate_page(&mut self, max_address: u64) -> Option<u64> {
        let range = self.free.first()?;
        let address = range.start;
        let next = address.checked_add(PAGE_SIZE)?;
        if next > max_address {
            return None;
        }
        self.push_allocated(Range {
            start: address,
            end: next,
        })
        .ok()?;
        self.free[0].start = next;
        if next == self.free[0].end {
            self.remove_free(0);
        }
        Some(address)
    }

    pub fn free_page(&mut self, address: u64) -> Result<(), Error> {
        if address & (PAGE_SIZE - 1) != 0 {
            return Err(Error::InvalidPage);
        }
        let Some(index) = self.allocated[..self.allocated_count]
            .iter()
            .position(|range| address >= range.start && address < range.end)
        else {
            return Err(Error::InvalidPage);
        };
        let end = address.checked_add(PAGE_SIZE).ok_or(Error::InvalidPage)?;
        let range = self.allocated[index];
        if address > range.start && end < range.end && self.allocated_count == MAX_RANGES {
            return Err(Error::RangeCapacity);
        }
        self.push_free(Range {
            start: address,
            end,
        })?;
        if address == range.start && end == range.end {
            self.remove_allocated(index);
        } else if address == range.start {
            self.allocated[index].start = end;
        } else if end == range.end {
            self.allocated[index].end = address;
        } else {
            for current in (index + 1..self.allocated_count).rev() {
                self.allocated[current + 1] = self.allocated[current];
            }
            self.allocated[index].end = address;
            self.allocated[index + 1] = Range {
                start: end,
                end: range.end,
            };
            self.allocated_count += 1;
        }
        Ok(())
    }

    pub fn free_bytes(&self) -> u64 {
        self.free[..self.free_count]
            .iter()
            .map(|range| range.end - range.start)
            .sum()
    }

    pub fn allocated_bytes(&self) -> u64 {
        self.allocated[..self.allocated_count]
            .iter()
            .map(|range| range.end - range.start)
            .sum()
    }

    fn push_managed(&mut self, range: Range) -> Result<(), Error> {
        if self.managed_count == MAX_RANGES {
            return Err(Error::RangeCapacity);
        }
        self.managed[self.managed_count] = range;
        self.managed_count += 1;
        Ok(())
    }

    fn push_allocated(&mut self, range: Range) -> Result<(), Error> {
        let mut index = 0;
        while index < self.allocated_count && self.allocated[index].start < range.start {
            index += 1;
        }
        if (index > 0 && self.allocated[index - 1].end > range.start)
            || (index < self.allocated_count && range.end > self.allocated[index].start)
        {
            return Err(Error::InvalidPage);
        }
        if index > 0 && self.allocated[index - 1].end == range.start {
            self.allocated[index - 1].end = range.end;
            if index < self.allocated_count
                && self.allocated[index - 1].end == self.allocated[index].start
            {
                self.allocated[index - 1].end = self.allocated[index].end;
                self.remove_allocated(index);
            }
            return Ok(());
        }
        if index < self.allocated_count && range.end == self.allocated[index].start {
            self.allocated[index].start = range.start;
            return Ok(());
        }
        if self.allocated_count == MAX_RANGES {
            return Err(Error::RangeCapacity);
        }
        for current in (index..self.allocated_count).rev() {
            self.allocated[current + 1] = self.allocated[current];
        }
        self.allocated[index] = range;
        self.allocated_count += 1;
        Ok(())
    }

    fn remove_allocated(&mut self, index: usize) {
        for current in index..self.allocated_count - 1 {
            self.allocated[current] = self.allocated[current + 1];
        }
        self.allocated_count -= 1;
    }

    fn push_free(&mut self, range: Range) -> Result<(), Error> {
        let mut index = 0;
        while index < self.free_count && self.free[index].start < range.start {
            index += 1;
        }
        if (index > 0 && self.free[index - 1].end > range.start)
            || (index < self.free_count && range.end > self.free[index].start)
        {
            return Err(Error::InvalidPage);
        }
        if index > 0 && self.free[index - 1].end == range.start {
            self.free[index - 1].end = range.end;
            if index < self.free_count && self.free[index - 1].end == self.free[index].start {
                self.free[index - 1].end = self.free[index].end;
                self.remove_free(index);
            }
            return Ok(());
        }
        if index < self.free_count && range.end == self.free[index].start {
            self.free[index].start = range.start;
            return Ok(());
        }
        if self.free_count == MAX_RANGES {
            return Err(Error::RangeCapacity);
        }
        for current in (index..self.free_count).rev() {
            self.free[current + 1] = self.free[current];
        }
        self.free[index] = range;
        self.free_count += 1;
        Ok(())
    }

    fn remove_free(&mut self, index: usize) {
        for current in index..self.free_count - 1 {
            self.free[current] = self.free[current + 1];
        }
        self.free_count -= 1;
    }
}
