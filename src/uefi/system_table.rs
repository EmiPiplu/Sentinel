use super::boot_services::EfiBootServices;
use super::console::SimpleTextOutputProtocol;
use super::guid::EfiGuid;
use super::input::SimpleTextInputProtocol;
use super::types::*;

#[repr(C)]
pub struct EfiConfigurationTable {
    pub vendor_guid: EfiGuid,
    pub vendor_table: *mut EfiVoid,
}

#[repr(C)]
pub struct EfiSystemTable {
    pub hdr: EfiTableHeader,

    pub firmware_vendor: *mut EfiChar16,
    pub firmware_revision: u32,

    pub console_in_handle: EfiHandle,
    pub con_in: *mut SimpleTextInputProtocol,

    pub console_out_handle: EfiHandle,
    pub con_out: *mut SimpleTextOutputProtocol,

    pub standard_error_handle: EfiHandle,
    pub std_err: *mut SimpleTextOutputProtocol,

    pub runtime_services: *mut EfiVoid,
    pub boot_services: *mut EfiBootServices,

    pub number_of_table_entries: usize,
    pub configuration_table: *mut EfiConfigurationTable,
}

const _: () = {
    use core::mem::{offset_of, size_of};

    assert!(size_of::<EfiTableHeader>() == 24);
    assert!(size_of::<EfiGuid>() == 16);
    assert!(size_of::<EfiConfigurationTable>() == 24);
    assert!(size_of::<EfiSystemTable>() == 120);

    assert!(offset_of!(EfiSystemTable, firmware_vendor) == 24);

    assert!(offset_of!(EfiSystemTable, runtime_services) == 88);

    assert!(offset_of!(EfiSystemTable, boot_services) == 96);

    assert!(offset_of!(EfiSystemTable, number_of_table_entries) == 104);

    assert!(offset_of!(EfiSystemTable, configuration_table) == 112);
};
