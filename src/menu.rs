use crate::uefi::console::Console;
use crate::uefi::input::*;

use crate::uefi::{
    BootServices,
    EfiStatus,
    EFI_UNSUPPORTED,
};

pub struct MenuState {
    page: usize,
}

impl MenuState {
    pub const fn new() -> Self {
        Self {
            page: 0,
        }
    }
}

pub fn select<H, F>(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    title: &str,
    count: usize,
    state: &mut MenuState,
    mut render_header: H,
    mut render_entry: F,
) -> Result<Option<usize>, EfiStatus>
where
    H: FnMut(&mut Console),
    F: FnMut(&mut Console, usize),
{
    let (_, rows) = console.dimensions()?;

    const RESERVED_ROWS: usize = 9;
    const MAX_ENTRIES: usize = 9;

    let entries_per_page = rows
        .saturating_sub(RESERVED_ROWS)
        .min(MAX_ENTRIES);

    if entries_per_page == 0 {
        return Err(EFI_UNSUPPORTED);
    }

    let page_count = count
        .div_ceil(entries_per_page)
        .max(1);

    state.page = state.page.min(page_count - 1);

    loop {
        console.clear();

        console.write_line(title);
        console.write_line("");

        render_header(console);

        console.write_str("Page ");
        console.write_usize_dec(state.page + 1);
        console.write_str(" / ");
        console.write_usize_dec(page_count);
        console.write_line("");

        console.write_line("");

        let start = state.page * entries_per_page;

        let end = start
            .saturating_add(entries_per_page)
            .min(count);

        for index in start..end {
            console.write_str("[");

            console.write_usize_dec(
                index - start + 1
            );

            console.write_str("] ");

            render_entry(console, index);

            console.write_line("");
        }

        if count == 0 {
            console.write_line("No entries available.");
        }

        console.write_line("");

        console.write_line(
            "[LEFT/RIGHT] Page   [ESC] Back"
        );

        loop {
            let key = keyboard.read_key(
                boot_services
            )?;

            match key.scan_code {
                SCAN_ESC => {
                    return Ok(None);
                }

                SCAN_LEFT | SCAN_PAGE_UP
                    if state.page > 0 =>
                {
                    state.page -= 1;
                    break;
                }

                SCAN_RIGHT | SCAN_PAGE_DOWN
                    if state.page + 1 < page_count =>
                {
                    state.page += 1;
                    break;
                }

                _ => {}
            }

            if key.scan_code == 0
                && key.unicode_char >= 0x31
                && key.unicode_char <= 0x39
            {
                let selection =
                    (key.unicode_char - 0x31)
                        as usize;

                if selection < end - start {
                    return Ok(Some(start + selection));
                }
            }
        }
    }
}