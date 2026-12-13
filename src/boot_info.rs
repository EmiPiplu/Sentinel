pub const BOOT_INFO_VERSION: u32 = 1;

pub const DIRECT_MAP_OFFSET: u64 = 0xFFFF_8000_0000_0000;
pub const FRAMEBUFFER_VIRTUAL_BASE: u64 = 0xFFFF_FF80_0000_0000;
pub const BOOT_INFO_VIRTUAL_ADDRESS: u64 = 0xFFFF_FFFF_9100_0000;
pub const MEMORY_MAP_VIRTUAL_ADDRESS: u64 = 0xFFFF_FFFF_9120_0000;
pub const INITRD_VIRTUAL_BASE: u64 = 0xFFFF_FFFF_9200_0000;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FramebufferInfo {
    pub base: *mut u8,
    pub size: usize,

    pub width: usize,
    pub height: usize,
    pub pixels_per_scan_line: usize,

    pub pixel_format: u32,

    pub red_mask: u32,
    pub green_mask: u32,
    pub blue_mask: u32,
    pub reserved_mask: u32,

    pub physical_base: u64,
    pub virtual_base: u64,
}

impl FramebufferInfo {
    pub const fn empty() -> Self {
        Self {
            base: core::ptr::null_mut(),
            size: 0,

            width: 0,
            height: 0,
            pixels_per_scan_line: 0,

            pixel_format: 0,

            red_mask: 0,
            green_mask: 0,
            blue_mask: 0,
            reserved_mask: 0,

            physical_base: 0,
            virtual_base: 0,
        }
    }
}

#[repr(C)]
pub struct BootInfo {
    pub boot_info_version: u32,
    pub boot_info_size: usize,

    pub memory_map: *const u8,
    pub memory_map_size: usize,
    pub memory_map_descriptor_size: usize,
    pub memory_map_descriptor_version: u32,

    pub framebuffer: FramebufferInfo,

    pub kernel_physical_start: u64,
    pub kernel_physical_end: u64,
    pub kernel_virtual_start: u64,
    pub kernel_virtual_end: u64,

    pub rsdp_addr: u64,

    pub kernel_stack_physical_start: u64,
    pub kernel_stack_physical_end: u64,
    pub kernel_stack_virtual_start: u64,
    pub kernel_stack_virtual_end: u64,

    pub pml4_physical_address: u64,
    pub direct_map_offset: u64,
    pub direct_map_size: u64,

    pub boot_info_physical_address: u64,
    pub boot_info_virtual_address: u64,

    pub memory_map_physical_address: u64,
    pub memory_map_virtual_address: u64,
    pub memory_map_capacity: usize,

    pub initrd_physical_start: u64,
    pub initrd_physical_end: u64,
    pub initrd_virtual_start: u64,
    pub initrd_virtual_end: u64,
    pub initrd_size: usize,
}

impl BootInfo {
    pub const fn empty() -> Self {
        Self {
            memory_map: core::ptr::null(),
            memory_map_size: 0,
            memory_map_descriptor_size: 0,
            memory_map_descriptor_version: 0,

            framebuffer: FramebufferInfo::empty(),

            boot_info_version: BOOT_INFO_VERSION,
            boot_info_size: core::mem::size_of::<BootInfo>(),
            kernel_physical_start: 0,
            kernel_physical_end: 0,
            kernel_virtual_start: 0,
            kernel_virtual_end: 0,

            rsdp_addr: 0,

            kernel_stack_physical_start: 0,
            kernel_stack_physical_end: 0,
            kernel_stack_virtual_start: 0,
            kernel_stack_virtual_end: 0,

            pml4_physical_address: 0,
            direct_map_offset: DIRECT_MAP_OFFSET,
            direct_map_size: 0,

            boot_info_physical_address: 0,
            boot_info_virtual_address: BOOT_INFO_VIRTUAL_ADDRESS,

            memory_map_physical_address: 0,
            memory_map_virtual_address: MEMORY_MAP_VIRTUAL_ADDRESS,
            memory_map_capacity: 0,

            initrd_physical_start: 0,
            initrd_physical_end: 0,
            initrd_virtual_start: 0,
            initrd_virtual_end: 0,
            initrd_size: 0,
        }
    }
}
