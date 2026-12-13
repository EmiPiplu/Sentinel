use crate::boot_info::{BOOT_INFO_VIRTUAL_ADDRESS, MEMORY_MAP_VIRTUAL_ADDRESS};
use crate::uefi::{BootServices, EfiStatus, EFI_LOADER_DATA, EFI_LOAD_ERROR, EFI_PAGE_SIZE};

pub const MEMORY_MAP_BUFFER_PAGES: usize = 128;

pub const BOOT_BLOCK_PAGES: usize = 256;

pub const BOOT_BLOCK_CAPACITY: usize =
    BOOT_BLOCK_PAGES * EFI_PAGE_SIZE as usize;

pub struct HandoffData {
    pub boot_info_physical: u64,
    pub boot_info_virtual: u64,

    pub memory_map_physical: u64,
    pub memory_map_virtual: u64,
    pub memory_map_capacity: usize,
    pub boot_info_capacity: usize,
}

impl HandoffData {
    pub unsafe fn allocate(boot_services: &BootServices) -> Result<Self, EfiStatus> {
  
        let boot_info_physical = boot_services.allocate_pages(
            EFI_LOADER_DATA,
            BOOT_BLOCK_PAGES,
        )?;

        core::ptr::write_bytes(
            boot_info_physical as *mut u8,
            0,
            BOOT_BLOCK_CAPACITY,
        );

        let memory_map_physical =
            boot_services.allocate_pages(EFI_LOADER_DATA, MEMORY_MAP_BUFFER_PAGES)?;

        let memory_map_capacity = MEMORY_MAP_BUFFER_PAGES
            .checked_mul(EFI_PAGE_SIZE as usize)
            .ok_or(EFI_LOAD_ERROR)?;

        core::ptr::write_bytes(memory_map_physical as *mut u8, 0, memory_map_capacity);

        Ok(Self {
            boot_info_physical,
            boot_info_virtual: BOOT_INFO_VIRTUAL_ADDRESS,

            memory_map_physical,
            memory_map_virtual: MEMORY_MAP_VIRTUAL_ADDRESS,
            memory_map_capacity,
            boot_info_capacity: BOOT_BLOCK_CAPACITY,
        })
    }
}
