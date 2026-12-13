use crate::uefi::{BootServices, EfiStatus, EFI_LOADER_DATA, EFI_LOAD_ERROR, EFI_PAGE_SIZE};

pub const KERNEL_STACK_PAGES: usize = 16;
pub const KERNEL_STACK_MAX_ADDRESS: u64 = 0xFFFF_FFFF;

// Stack grows downward. This is the exclusive stack top.
pub const KERNEL_STACK_VIRTUAL_END: u64 = 0xFFFF_FFFF_9000_0000;

pub struct KernelStack {
    pub physical_start: u64,
    pub physical_end: u64,

    pub virtual_start: u64,
    pub virtual_end: u64,

    pub pages: usize,
}

impl KernelStack {
    pub fn initial_rsp(&self) -> u64 {
        (self.virtual_end & !0xF) - 8
    }
    pub unsafe fn allocate(boot_services: &BootServices) -> Result<Self, EfiStatus> {
        let physical_start = boot_services.allocate_pages_below(
            EFI_LOADER_DATA,
            KERNEL_STACK_PAGES,
            KERNEL_STACK_MAX_ADDRESS,
        )?;

        let stack_size = KERNEL_STACK_PAGES
            .checked_mul(EFI_PAGE_SIZE as usize)
            .ok_or(EFI_LOAD_ERROR)?;

        let physical_end = physical_start
            .checked_add(stack_size as u64)
            .ok_or(EFI_LOAD_ERROR)?;

        let virtual_end = KERNEL_STACK_VIRTUAL_END;
        let virtual_start = virtual_end
            .checked_sub(stack_size as u64)
            .ok_or(EFI_LOAD_ERROR)?;

        core::ptr::write_bytes(physical_start as *mut u8, 0, stack_size);

        Ok(Self {
            physical_start,
            physical_end,

            virtual_start,
            virtual_end,

            pages: KERNEL_STACK_PAGES,
        })
    }

    pub fn size(&self) -> u64 {
        self.physical_end - self.physical_start
    }
}
