use super::types::*;

pub type EfiMemoryType = u32;

pub type EfiAllocateType = u32;



pub const EFI_PAGE_SIZE: u64 = 4096;

pub const EFI_ALLOCATE_ANY_PAGES: EfiAllocateType = 0;
pub const EFI_ALLOCATE_MAX_ADDRESS: EfiAllocateType = 1;
pub const EFI_ALLOCATE_ADDRESS: EfiAllocateType = 2;

pub const EFI_MEMORY_WB: u64 = 0x0000_0008;
pub const EFI_MEMORY_WP: u64 = 0x0000_1000;
pub const EFI_MEMORY_RP: u64 = 0x0000_2000;
pub const EFI_MEMORY_RO: u64 = 0x0002_0000;
pub const EFI_MEMORY_RUNTIME: u64 = 1 << 63;

pub const EFI_RESERVED_MEMORY_TYPE: EfiMemoryType = 0;
pub const EFI_LOADER_CODE: EfiMemoryType = 1;
pub const EFI_LOADER_DATA: EfiMemoryType = 2;
pub const EFI_BOOT_SERVICES_CODE: EfiMemoryType = 3;
pub const EFI_BOOT_SERVICES_DATA: EfiMemoryType = 4;
pub const EFI_RUNTIME_SERVICES_CODE: EfiMemoryType = 5;
pub const EFI_RUNTIME_SERVICES_DATA: EfiMemoryType = 6;
pub const EFI_CONVENTIONAL_MEMORY: EfiMemoryType = 7;
pub const EFI_UNUSABLE_MEMORY: EfiMemoryType = 8;
pub const EFI_ACPI_RECLAIM_MEMORY: EfiMemoryType = 9;
pub const EFI_ACPI_MEMORY_NVS: EfiMemoryType = 10;
pub const EFI_MEMORY_MAPPED_IO: EfiMemoryType = 11;
pub const EFI_MEMORY_MAPPED_IO_PORT_SPACE: EfiMemoryType = 12;
pub const EFI_PAL_CODE: EfiMemoryType = 13;
pub const EFI_PERSISTENT_MEMORY: EfiMemoryType = 14;

#[repr(C)]
pub struct EfiMemoryDescriptor {
    pub memory_type: EfiMemoryType,
    pub physical_start: EfiPhysicalAddress,
    pub virtual_start: EfiVirtualAddress,
    pub number_of_pages: u64,
    pub attribute: u64,
}

pub struct MemoryMap {
    pub buffer: *mut EfiVoid,
    pub size: usize,
    pub key: usize,
    pub descriptor_size: usize,
    pub descriptor_version: u32,
}

impl MemoryMap {
    pub fn descriptor_count(&self) -> usize {
        if self.descriptor_size == 0 {
            0
        } else {
            self.size / self.descriptor_size
        }
    }
    pub fn validate_layout(&self) -> bool {
        !self.buffer.is_null()
            && self.descriptor_version == 1
            && self.descriptor_size
                >= core::mem::size_of::<EfiMemoryDescriptor>()
            && self.size != 0
            && self.size % self.descriptor_size == 0
    }

    pub unsafe fn descriptor(
        &self,
        index: usize,
    ) -> Option<EfiMemoryDescriptor> {
        if !self.validate_layout()
            || index >= self.descriptor_count()
        {
            return None;
        }

        let offset = index
            .checked_mul(self.descriptor_size)?;

        let pointer = (self.buffer as *const u8)
            .add(offset)
            as *const EfiMemoryDescriptor;

        Some(core::ptr::read_unaligned(pointer))
    }
}

pub type EfiGetMemoryMap = unsafe extern "efiapi" fn(
    memory_map_size: *mut usize,
    memory_map: *mut EfiMemoryDescriptor,
    map_key: *mut usize,
    descriptor_size: *mut usize,
    descriptor_version: *mut u32,
) -> EfiStatus;

pub type EfiExitBootServices = unsafe extern "efiapi" fn(
    image_handle: EfiHandle,
    map_key: usize,
) -> EfiStatus;

pub type EfiAllocatePages = unsafe extern "efiapi" fn(
    allocate_type: EfiAllocateType,
    memory_type: EfiMemoryType,
    pages: usize,
    memory: *mut EfiPhysicalAddress,
) -> EfiStatus;

pub type EfiFreePages = unsafe extern "efiapi" fn(
    memory: EfiPhysicalAddress,
    pages: usize,
) -> EfiStatus;

pub type EfiAllocatePool = unsafe extern "efiapi" fn(
    pool_type: EfiMemoryType,
    size: usize,
    buffer: *mut *mut EfiVoid,
) -> EfiStatus;

pub type EfiFreePool = unsafe extern "efiapi" fn(
    buffer: *mut EfiVoid,
) -> EfiStatus;

pub fn align_down(value: u64, alignment: u64) -> u64 {
    value & !(alignment - 1)
}

pub fn align_up(value: u64, alignment: u64) -> Option<u64> {
    let mask = alignment - 1;
    value.checked_add(mask).map(|v| v & !mask)
}

pub fn pages_for_range(start: u64, size: u64) -> Option<usize> {
    if size == 0 {
        return Some(0);
    }

    let end = start.checked_add(size)?;
    let aligned_start = align_down(start, EFI_PAGE_SIZE);
    let aligned_end = align_up(end, EFI_PAGE_SIZE)?;

    let bytes = aligned_end.checked_sub(aligned_start)?;
    let pages = bytes / EFI_PAGE_SIZE;

    if pages > usize::MAX as u64 {
        return None;
    }

    Some(pages as usize)
}

pub const EFI_UNACCEPTED_MEMORY: EfiMemoryType = 15;

pub fn memory_type_name(
    memory_type: EfiMemoryType,
) -> &'static str {
    match memory_type {
        0 => "Reserved",
        1 => "Loader Code",
        2 => "Loader Data",
        3 => "Boot Services Code",
        4 => "Boot Services Data",
        5 => "Runtime Services Code",
        6 => "Runtime Services Data",
        7 => "Conventional Memory",
        8 => "Unusable Memory",
        9 => "ACPI Reclaim",
        10 => "ACPI NVS",
        11 => "Memory Mapped IO",
        12 => "IO Port Space",
        13 => "PAL Code",
        14 => "Persistent Memory",
        15 => "Unaccepted Memory",
        _ => "Unknown / Vendor Defined",
    }
}

const _: () = {
    use core::mem::{size_of, offset_of};

    assert!(size_of::<EfiMemoryDescriptor>() == 40);

    assert!(offset_of!(
        EfiMemoryDescriptor, physical_start
    ) == 8);

    assert!(offset_of!(
        EfiMemoryDescriptor, virtual_start
    ) == 16);

    assert!(offset_of!(
        EfiMemoryDescriptor, number_of_pages
    ) == 24);

    assert!(offset_of!(
        EfiMemoryDescriptor, attribute
    ) == 32);
};

