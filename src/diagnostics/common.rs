use crate::uefi::input::{SCAN_ESC, SCAN_LEFT, SCAN_RIGHT, SCAN_PAGE_UP, SCAN_PAGE_DOWN};
use crate::uefi::EFI_UNSUPPORTED;
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};

pub(super) fn boolean_row(console: &mut Console, name: &str, value: bool) {
    console.write_str(name);
    console.write_str(": ");

    console.write_line(if value { "YES" } else { "NO" });
}

pub(super) fn smbios_string_row(console: &mut Console, name: &str, value: Option<&str>) {
    console.write_str(name);
    console.write_str(": ");

    let Some(value) = value else {
        console.write_line("Not reported");
        return;
    };

    let mut buffer = [0u8; 40];
    let mut length = 0;

    for byte in value.bytes().take(buffer.len()) {
        buffer[length] = if (0x20..=0x7E).contains(&byte) {
            byte
        } else {
            b'?'
        };

        length += 1;
    }

    console.write_str(core::str::from_utf8(&buffer[..length]).unwrap_or(""));

    if value.len() > length {
        console.write_str("...");
    }

    console.write_line("");
}

pub(super) fn register_row(console: &mut Console, name: &str, value: u64) {
    console.write_str(name);
    console.write_str(": ");
    console.write_u64_hex(value);
    console.write_line("");
}
pub(super) fn boolean_viewer(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    title: &str,
    entries: &[(&str, bool)],
) -> Result<(), EfiStatus> {

	if console.is_report() {
		console.write_line("");
		console.write_line(title);
		console.write_line("");

		for &(name, value) in entries {
			boolean_row(console, name, value);
		}

		return console.report_status();
	}

    let (_, rows) = console.dimensions()?;

    if rows < 8 {
        return Err(EFI_UNSUPPORTED);
    }

    let page_size = rows - 6;

    let page_count = entries.len().div_ceil(page_size).max(1);

    let mut page = 0usize;

    loop {
        console.clear();

        console.write_line(title);

        console.write_str("Page ");
        console.write_usize_dec(page + 1);
        console.write_str(" / ");
        console.write_usize_dec(page_count);
        console.write_line("");

        console.write_line("");

        let start = page * page_size;
        let end = (start + page_size).min(entries.len());

        for &(name, supported) in &entries[start..end] {
            console.write_str(name);
            console.write_str(": ");

            console.write_line(if supported { "YES" } else { "NO" });
        }

        console.write_line("");
        console.write_line("[LEFT/RIGHT] Page   [ESC] Back");

        // Remain on this screen until a useful key arrives.
        loop {
            let key = keyboard.read_key(boot_services)?;

            match key.scan_code {
                SCAN_LEFT | SCAN_PAGE_UP if page > 0 => {
                    page -= 1;
                    break;
                }

                SCAN_RIGHT | SCAN_PAGE_DOWN if page + 1 < page_count => {
                    page += 1;
                    break;
                }

                SCAN_ESC => return Ok(()),

                _ => {}
            }
        }
    }
}

pub(super) fn page_viewer<F>(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    title: &str,
    page_count: usize,
    mut render: F,
) -> Result<(), EfiStatus>
where
    F: FnMut(&mut Console, usize),
{
    let page_count = page_count.max(1);
    let mut page = 0usize;

	if console.is_report() {
		let page_count = page_count.max(1);

		console.write_line("");
		console.write_line(title);

		for page in 0..page_count {
			console.write_line("");

			console.write_str("Page ");
			console.write_usize_dec(page + 1);
			console.write_str(" / ");
			console.write_usize_dec(page_count);
			console.write_line("");

			console.write_line("");

			render(console, page);

			console.report_status()?;
		}

		return Ok(());
	}

    loop {
        console.clear();
        console.write_line(title);

        console.write_str("Page ");
        console.write_usize_dec(page + 1);
        console.write_str(" / ");
        console.write_usize_dec(page_count);
        console.write_line("");

        console.write_line("");

        render(console, page);

        console.write_line("");
        console.write_line("[LEFT/RIGHT] Page   [ESC] Back");

        loop {
            let key = keyboard.read_key(boot_services)?;

            match key.scan_code {
                SCAN_LEFT | SCAN_PAGE_UP if page > 0 => {
                    page -= 1;
                    break;
                }

                SCAN_RIGHT | SCAN_PAGE_DOWN if page + 1 < page_count => {
                    page += 1;
                    break;
                }

                SCAN_ESC => return Ok(()),

                _ => {}
            }
        }
    }
}

pub(super) fn decimal_row(console: &mut Console, name: &str, value: u64) {
    console.write_str(name);
    console.write_str(": ");
    console.write_u64_dec(value);
    console.write_line("");
}

