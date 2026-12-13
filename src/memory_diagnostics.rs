use crate::uefi::{
    BootServices,
    MemoryMap,
    EfiMemoryDescriptor,
    EfiStatus,
    EFI_LOAD_ERROR,
    EFI_UNSUPPORTED,
};

pub const MEMORY_TYPE_COUNT: usize = 16;
pub const UNKNOWN_TYPE_INDEX: usize = 16;

const MAX_TABLE_SIZE: usize = 16 * 1024 * 1024;


pub struct MemorySnapshot<'bs> {
    boot_services: &'bs BootServices,
    map: MemoryMap,

    pub type_pages: [u64; MEMORY_TYPE_COUNT + 1],
    pub total_pages: u64,
    pub highest_address: u64,
}

impl Drop for MemorySnapshot<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.boot_services.free_pool(
                self.map.buffer,
            );
        }
    }
}

impl MemorySnapshot<'_> {
    pub fn descriptor_count(&self) -> usize {
        self.map.descriptor_count()
    }

    pub fn descriptor_size(&self) -> usize {
        self.map.descriptor_size
    }

    pub fn descriptor_version(&self) -> u32 {
        self.map.descriptor_version
    }

    pub fn map_size(&self) -> usize {
        self.map.size
    }

    pub fn map_key(&self) -> usize {
        self.map.key
    }

    pub fn descriptor(
        &self,
        index: usize,
    ) -> Option<EfiMemoryDescriptor> {
        if index >= self.descriptor_count() {
            return None;
        }

        let offset = index.checked_mul(
            self.map.descriptor_size
        )?;

        let end = offset.checked_add(
            core::mem::size_of::<EfiMemoryDescriptor>()
        )?;

        if end > self.map.size {
            return None;
        }

        let descriptor = unsafe {
            self.map.buffer
                .cast::<u8>()
                .add(offset)
                .cast::<EfiMemoryDescriptor>()
                .read_unaligned()
        };

        Some(descriptor)
    }
}

pub(crate) unsafe fn firmware_bytes<'a>(
    memory: &'a MemorySnapshot<'_>,
    address: u64,
    length: usize,
) -> Option<&'a [u8]> {
    if length > MAX_TABLE_SIZE
        || !range_readable(memory, address, length)
    {
        return None;
    }

    Some(unsafe {
        core::slice::from_raw_parts(
            address as *const u8,
            length,
        )
    })
}

fn range_readable(
    memory: &MemorySnapshot<'_>,
    address: u64,
    length: usize,
) -> bool {
    if address == 0 || length == 0 {
        return false;
    }

    let Some(end) = address.checked_add(length as u64)
    else {
        return false;
    };

    let mut cursor = address;

    while cursor < end {
        let mut covered_until = cursor;

        for index in 0..memory.descriptor_count() {
            let Some(d) = memory.descriptor(index) else {
                return false;
            };

            // Allow normal RAM-backed firmware memory.
            if !matches!(d.memory_type, 1..=7 | 9 | 10) {
                continue;
            }

            let Some(bytes) =
                d.number_of_pages.checked_mul(4096)
            else {
                return false;
            };

            let Some(region_end) =
                d.physical_start.checked_add(bytes)
            else {
                return false;
            };

            if cursor >= d.physical_start
                && cursor < region_end
            {
                covered_until =
                    covered_until.max(region_end);
            }
        }

        if covered_until == cursor {
            return false;
        }

        cursor = covered_until.min(end);
    }

    true
}

impl<'bs> MemorySnapshot<'bs> {
    pub fn capture(
        boot_services: &'bs BootServices,
    ) -> Result<Self, EfiStatus> {
        let map = unsafe {
            boot_services.get_memory_map()?
        };

        let mut result = Self {
            boot_services,
            map,

            type_pages: [0; MEMORY_TYPE_COUNT + 1],
            total_pages: 0,
            highest_address: 0,
        };

        if result.map.descriptor_version != 1 {
            return Err(EFI_UNSUPPORTED);
        }

        if result.map.buffer.is_null()
            || result.map.size == 0
            || result.map.size > isize::MAX as usize
            || result.map.descriptor_size
                < core::mem::size_of::<EfiMemoryDescriptor>()
            || result.map.size
                % result.map.descriptor_size != 0
        {
            return Err(EFI_LOAD_ERROR);
        }

        for index in 0..result.descriptor_count() {
            let descriptor = result.descriptor(index)
                .ok_or(EFI_LOAD_ERROR)?;

            let pages = descriptor.number_of_pages;

            let bytes = pages.checked_mul(4096)
                .ok_or(EFI_LOAD_ERROR)?;

            let end = descriptor.physical_start
                .checked_add(bytes)
                .ok_or(EFI_LOAD_ERROR)?;

            let memory_type =
                descriptor.memory_type as usize;

            let bucket = if memory_type < MEMORY_TYPE_COUNT {
                memory_type
            } else {
                UNKNOWN_TYPE_INDEX
            };

            result.type_pages[bucket] =
                result.type_pages[bucket]
                    .checked_add(pages)
                    .ok_or(EFI_LOAD_ERROR)?;

            result.total_pages = result.total_pages
                .checked_add(pages)
                .ok_or(EFI_LOAD_ERROR)?;

            result.highest_address =
                result.highest_address.max(end);
        }

        Ok(result)
    }
}