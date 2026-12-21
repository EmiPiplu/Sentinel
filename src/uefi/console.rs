use super::guid::EfiGuid;
use super::status::*;
use super::system_table::EfiSystemTable;
use super::types::*;
use crate::VERBOSE_BOOT;
use crate::report::ReportWriter;
use core::fmt::{self, Write};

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

enum ConsoleTarget<'a> {
    Firmware(*mut SimpleTextOutputProtocol),
    Report(&'a mut ReportWriter),
}

pub struct Console<'a> {
    target: ConsoleTarget<'a>,
}

impl<'a> Console<'a> {
    pub unsafe fn from_system_table(
        system_table: *mut EfiSystemTable,
    ) -> Option<Self> {
        if system_table.is_null() {
            return None;
        }

        let output = (*system_table).con_out;

        if output.is_null() {
            return None;
        }

        Some(Self {
            target: ConsoleTarget::Firmware(output),
        })
    }

    pub fn from_report(writer: &'a mut ReportWriter) -> Self {
        Self {
            target: ConsoleTarget::Report(writer),
        }
    }

    pub fn is_report(&self) -> bool {
        matches!(&self.target, ConsoleTarget::Report(_))
    }

    pub fn report_status(&self) -> Result<(), EfiStatus> {
        match &self.target {
            ConsoleTarget::Report(writer) => writer.status(),
            ConsoleTarget::Firmware(_) => Ok(()),
        }
    }

    pub fn dimensions(&self) -> Result<(usize, usize), EfiStatus> {
        let output = match &self.target {
            ConsoleTarget::Firmware(output) => *output,

            // Formatting width for file output.
            ConsoleTarget::Report(_) => return Ok((512, 24)),
        };

        unsafe {
            let mode = (*output).mode;

            if mode.is_null() || (*mode).mode < 0 {
                return Err(EFI_UNSUPPORTED);
            }

            let mut columns = 0usize;
            let mut rows = 0usize;

            let status = ((*output).query_mode)(
                output,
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
        match &self.target {
            ConsoleTarget::Firmware(output) => unsafe {
                ((**output).reset)(*output, FALSE)
            },

            ConsoleTarget::Report(_) => EFI_SUCCESS,
        }
    }

    pub fn clear(&mut self) {
        if let ConsoleTarget::Firmware(output) = &self.target {
            unsafe {
                ((**output).clear_screen)(*output);
            }
        }
    }

    pub fn write_str(&mut self, text: &str) {
        match &mut self.target {
            ConsoleTarget::Report(writer) => {
                writer.write_text(text);
            }

            ConsoleTarget::Firmware(output) => {
                if !VERBOSE_BOOT {
                    return;
                }

                let output = *output;

                let mut buffer = [0u16; 128];
                let mut index = 0;

                for code_unit in text.encode_utf16() {
                    if index == buffer.len() - 1 {
                        buffer[index] = 0;

                        unsafe {
                            ((*output).output_string)(
                                output,
                                buffer.as_mut_ptr(),
                            );
                        }

                        index = 0;
                    }

                    buffer[index] = code_unit;
                    index += 1;
                }

                if index > 0 {
                    buffer[index] = 0;

                    unsafe {
                        ((*output).output_string)(
                            output,
                            buffer.as_mut_ptr(),
                        );
                    }
                }
            }
        }
    }

    pub fn write_line(&mut self, text: &str) {
        self.write_str(text);
        self.write_str("\r\n");
    }

    pub fn write_u64_dec(&mut self, value: u64) {
        let _ = write!(self, "{}", value);
    }

    pub fn write_usize_dec(&mut self, value: usize) {
        let _ = write!(self, "{}", value);
    }

    pub fn write_u64_hex(&mut self, value: u64) {
        let _ = write!(self, "0x{:X}", value);
    }

    pub fn write_hex_fixed(
        &mut self,
        value: u64,
        digits: usize,
    ) {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";

        let digits = digits.min(16);
        let mut buffer = [0u8; 16];

        for index in 0..digits {
            let shift = (digits - index - 1) * 4;

            buffer[index] =
                HEX[((value >> shift) & 0xF) as usize];
        }

        self.write_str(
            core::str::from_utf8(&buffer[..digits])
                .unwrap_or("")
        );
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
            self.write_hex_fixed(
                guid.data4[index] as u64,
                2,
            );
        }
    }
}

impl fmt::Write for Console<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        Console::write_str(self, text);

        self.report_status()
            .map_err(|_| fmt::Error)
    }
}

const _: () = {
    assert!(core::mem::size_of::<SimpleTextOutputProtocol>() == 80);

    assert!(core::mem::offset_of!(SimpleTextOutputProtocol, query_mode) == 24);

    assert!(core::mem::offset_of!(SimpleTextOutputProtocol, clear_screen) == 48);

    assert!(core::mem::offset_of!(SimpleTextOutputProtocol, mode) == 72);
};
