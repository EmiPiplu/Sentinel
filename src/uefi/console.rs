use super::guid::EfiGuid;
use super::status::*;
use super::system_table::EfiSystemTable;
use super::types::*;
use crate::VERBOSE_BOOT;

pub type EfiTextReset = unsafe extern "efiapi" fn(
    this: *mut SimpleTextOutputProtocol,
    extended_verification: EfiBoolean,
) -> EfiStatus;

pub type EfiTextString = unsafe extern "efiapi" fn(
    this: *mut SimpleTextOutputProtocol,
    string: *mut EfiChar16,
) -> EfiStatus;

pub type EfiTextClearScreen =
    unsafe extern "efiapi" fn(this: *mut SimpleTextOutputProtocol) -> EfiStatus;

#[repr(C)]
pub struct SimpleTextOutputMode {
    pub max_mode: i32,
    pub mode: i32,
    pub attribute: i32,
    pub cursor_column: i32,
    pub cursor_row: i32,
    pub cursor_visible: EfiBoolean,
}

pub type EfiTextQueryMode = unsafe extern "efiapi" fn(
    this: *mut SimpleTextOutputProtocol,
    mode_number: usize,
    columns: *mut usize,
    rows: *mut usize,
) -> EfiStatus;

#[repr(C)]
pub struct SimpleTextOutputProtocol {
    pub reset: EfiTextReset,
    pub output_string: EfiTextString,
    pub test_string: *mut EfiVoid,
    pub query_mode: EfiTextQueryMode,
    pub set_mode: *mut EfiVoid,
    pub set_attribute: *mut EfiVoid,
    pub clear_screen: EfiTextClearScreen,
    pub set_cursor_position: *mut EfiVoid,
    pub enable_cursor: *mut EfiVoid,
    pub mode: *mut SimpleTextOutputMode,
}

pub struct Console {
    output: *mut SimpleTextOutputProtocol,
}

impl Console {
    pub unsafe fn from_system_table(system_table: *mut EfiSystemTable) -> Option<Self> {
        if system_table.is_null() {
            return None;
        }

        let output = (*system_table).con_out;

        if output.is_null() {
            return None;
        }

        Some(Self { output })
    }
    pub fn write_hex_fixed(&mut self, value: u64, digits: usize) {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";

        let digits = digits.min(16);
        let mut buffer = [0u8; 16];

        for index in 0..digits {
            let shift = (digits - index - 1) * 4;

            buffer[index] = HEX[((value >> shift) & 0xF) as usize];
        }

        self.write_str(core::str::from_utf8(&buffer[..digits]).unwrap_or(""));
    }

    pub fn write_guid(&mut self, guid: &EfiGuid) {
        self.write_hex_fixed(guid.data1 as u64, 8);
        self.write_str("-");

        self.write_hex_fixed(guid.data2 as u64, 4);
        self.write_str("-");

        self.write_hex_fixed(guid.data3 as u64, 4);
        self.write_str("-");

        self.write_hex_fixed(guid.data4[0] as u64, 2);
        self.write_hex_fixed(guid.data4[1] as u64, 2);
        self.write_str("-");

        for index in 2..8 {
            self.write_hex_fixed(guid.data4[index] as u64, 2);
        }
    }
    pub fn dimensions(&self) -> Result<(usize, usize), EfiStatus> {
        unsafe {
            let mode = (*self.output).mode;

            if mode.is_null() || (*mode).mode < 0 {
                return Err(EFI_UNSUPPORTED);
            }

            let mut columns = 0usize;
            let mut rows = 0usize;

            let status = ((*self.output).query_mode)(
                self.output,
                (*mode).mode as usize,
                &mut columns,
                &mut rows,
            );

            if efi_error(status) {
                Err(status)
            } else {
                Ok((columns, rows))
            }
        }
    }
    pub fn reset(&mut self) -> EfiStatus {
        unsafe { ((*self.output).reset)(self.output, FALSE) }
    }
    pub fn clear(&mut self) {
        unsafe {
            ((*self.output).clear_screen)(self.output);
        }
    }
    pub fn write_line(&mut self, text: &str) {
        self.write_str(text);
        self.write_str("\r\n");
    }
    pub fn write_u64_dec(&mut self, mut value: u64) {
        
        if  !VERBOSE_BOOT {
            return;
        }
        
        if value == 0 {
            self.write_str("0");
            return;
        }

        let mut reversed_digits = [0u16; 20];
        let mut digit_count = 0;

        while value > 0 {
            let digit = value % 10;
            reversed_digits[digit_count] = b'0' as u16 + digit as u16;
            digit_count += 1;
            value /= 10;
        }

        let mut output = [0u16; 21];
        let mut index = 0;

        while index < digit_count {
            output[index] = reversed_digits[digit_count - 1 - index];
            index += 1;
        }

        output[digit_count] = 0;

        unsafe {
            ((*self.output).output_string)(self.output, output.as_mut_ptr());
        }
    }
    pub fn write_usize_dec(&mut self, mut value: usize) {
        
        if  !VERBOSE_BOOT {
            return;
        }

        if value == 0 {
            self.write_str("0");
            return;
        }

        let mut reversed_digits = [0u16; 20];
        let mut digit_count = 0;

        while value > 0 {
            let digit = value % 10;
            reversed_digits[digit_count] = b'0' as u16 + digit as u16;
            digit_count += 1;
            value /= 10;
        }

        let mut output = [0u16; 21];
        let mut index = 0;

        while index < digit_count {
            output[index] = reversed_digits[digit_count - 1 - index];
            index += 1;
        }

        output[digit_count] = 0;

        unsafe {
            ((*self.output).output_string)(self.output, output.as_mut_ptr());
        }
    }
    pub fn write_u64_hex(&mut self, value: u64) {
        
        if  !VERBOSE_BOOT {
            return;
        }
        
        self.write_str("0x");

        let mut started = false;

        for shift in (0..64).step_by(4).rev() {
            let digit = ((value >> shift) & 0xF) as u8;

            if digit != 0 || started || shift == 0 {
                started = true;

                let ch = if digit < 10 {
                    b'0' + digit
                } else {
                    b'A' + (digit - 10)
                };

                let mut buffer = [0u16; 2];
                buffer[0] = ch as u16;
                buffer[1] = 0;

                unsafe {
                    ((*self.output).output_string)(self.output, buffer.as_mut_ptr());
                }
            }
        }
    }
    pub fn write_str(&mut self, text: &str) {

        if  !VERBOSE_BOOT {
            return;
        }

        let mut buffer = [0u16; 128];
        let mut index = 0;

        for code_unit in text.encode_utf16() {
            if index == buffer.len() - 1 {
                buffer[index] = 0;

                unsafe {
                    ((*self.output).output_string)(self.output, buffer.as_mut_ptr());
                }

                index = 0;
            }

            buffer[index] = code_unit;
            index += 1;
        }

        if index > 0 {
            buffer[index] = 0;

            unsafe {
                ((*self.output).output_string)(self.output, buffer.as_mut_ptr());
            }
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<SimpleTextOutputProtocol>() == 80);

    assert!(core::mem::offset_of!(SimpleTextOutputProtocol, query_mode) == 24);

    assert!(core::mem::offset_of!(SimpleTextOutputProtocol, clear_screen) == 48);

    assert!(core::mem::offset_of!(SimpleTextOutputProtocol, mode) == 72);
};
