use super::boot_services::BootServices;
use super::status::*;
use super::system_table::EfiSystemTable;
use super::types::*;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EfiInputKey {
    pub scan_code: u16,
    pub unicode_char: EfiChar16,
}

pub type EfiInputReset = unsafe extern "efiapi" fn(
    this: *mut SimpleTextInputProtocol,
    extended_verification: EfiBoolean,
) -> EfiStatus;

pub type EfiInputReadKey = unsafe extern "efiapi" fn(
    this: *mut SimpleTextInputProtocol,
    key: *mut EfiInputKey,
) -> EfiStatus;

#[repr(C)]
pub struct SimpleTextInputProtocol {
    pub reset: EfiInputReset,
    pub read_key_stroke: EfiInputReadKey,
    pub wait_for_key: EfiEvent,
}

pub const SCAN_UP: u16 = 0x01;
pub const SCAN_DOWN: u16 = 0x02;
pub const SCAN_RIGHT: u16 = 0x03;
pub const SCAN_LEFT: u16 = 0x04;
pub const SCAN_PAGE_UP: u16 = 0x09;
pub const SCAN_PAGE_DOWN: u16 = 0x0A;
pub const SCAN_ESC: u16 = 0x17;

pub struct Keyboard {
    input: *mut SimpleTextInputProtocol,
}

impl Keyboard {
    pub unsafe fn from_system_table(system_table: *mut EfiSystemTable) -> Option<Self> {
        if system_table.is_null() {
            return None;
        }

        let input = (*system_table).con_in;

        if input.is_null() {
            return None;
        }

        Some(Self { input })
    }

    pub fn read_key(&self, boot_services: &BootServices) -> Result<EfiInputKey, EfiStatus> {
        loop {
            let mut key = EfiInputKey {
                scan_code: 0,
                unicode_char: 0,
            };

            let status = unsafe { ((*self.input).read_key_stroke)(self.input, &mut key) };

            match status {
                EFI_SUCCESS => return Ok(key),

                EFI_NOT_READY => {
                    let event = unsafe { (*self.input).wait_for_key };

                    boot_services.wait_for_event(event)?;
                }

                _ => return Err(status),
            }
        }
    }
}
