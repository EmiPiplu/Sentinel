use core::ffi::c_void;

pub type EfiVoid = c_void;
pub type EfiEvent = *mut EfiVoid;
pub type EfiHandle = *mut EfiVoid;
pub type EfiStatus = usize;
pub type EfiChar16 = u16;
pub type EfiBoolean = u8;

pub type EfiPhysicalAddress = u64;
pub type EfiVirtualAddress = u64;

pub const FALSE: EfiBoolean = 0;

#[repr(C)]
pub struct EfiTableHeader {
    pub signature: u64,
    pub revision: u32,
    pub header_size: u32,
    pub crc32: u32,
    pub reserved: u32,
}
