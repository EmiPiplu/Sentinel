use super::guid::EfiGuid;
use super::system_table::EfiSystemTable;
use super::types::*;

pub const EFI_LOADED_IMAGE_PROTOCOL_GUID: EfiGuid = EfiGuid::new(
    0x5b1b31a1,
    0x9562,
    0x11d2,
    [0x8e, 0x3f, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
);

#[repr(C)]
pub struct EfiLoadedImageProtocol {
    pub revision: u32,
    pub parent_handle: EfiHandle,
    pub system_table: *mut EfiSystemTable,

    // Source location of the image.
    pub device_handle: EfiHandle,
    pub file_path: *mut EfiVoid,
    pub reserved: *mut EfiVoid,

    pub load_options_size: u32,
    pub load_options: *mut EfiVoid,

    pub image_base: *mut EfiVoid,
    pub image_size: u64,

    pub image_code_type: u32,
    pub image_data_type: u32,

    pub unload: usize,
}
