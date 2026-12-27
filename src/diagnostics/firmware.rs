use crate::firmware::FirmwareInfo;

use super::guid_names::{
    GuidNames,
    decimal_digits,
    write_bounded,
};
use crate::uefi::{EfiSystemTable, EFI_LOAD_ERROR};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{decimal_row, page_viewer, register_row};

pub(super) fn firmware_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
    names: &GuidNames<'_>,
) -> Result<(), EfiStatus> {
    let (columns, _) = console.dimensions()?;

    let firmware = unsafe {
        FirmwareInfo::capture(system_table)
    }.ok_or(EFI_LOAD_ERROR)?;

    const TABLES_PER_PAGE: usize = 3;

    let page_count = 1 + firmware.table_count.div_ceil(TABLES_PER_PAGE);

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== FIRMWARE INFORMATION ===",
        page_count,
        |console, page| {
            if page == 0 {
                console.write_str("Firmware vendor: ");
                console.write_line(firmware.vendor_name());

                register_row(console, "Firmware revision", firmware.revision as u64);

                console.write_str("UEFI version: ");

                print_uefi_revision(console, firmware.uefi_revision);

                register_row(
                    console,
                    "UEFI revision (raw)",
                    firmware.uefi_revision as u64,
                );

                console.write_line("");

                register_row(console, "System table", firmware.system_table_address);

                register_row(console, "Boot services", firmware.boot_services_address);

                register_row(
                    console,
                    "Runtime services",
                    firmware.runtime_services_address,
                );

                console.write_line("");

                decimal_row(
                    console,
                    "Reported configuration tables",
                    firmware.reported_table_count as u64,
                );

                decimal_row(
                    console,
                    "Captured configuration tables",
                    firmware.table_count as u64,
                );

                if firmware.reported_table_count != firmware.table_count {
                    console.write_line("Warning: Table snapshot incomplete.");
                }

                return;
            }

            let start = (page - 1) * TABLES_PER_PAGE;

            let end = (start + TABLES_PER_PAGE).min(firmware.table_count);

            for index in start..end {
                if let Some(entry) = &firmware.tables[index] {
                    console.write_str("Table ");
                    console.write_usize_dec(index);
                    console.write_str(": ");

                    let name = names
						.configuration_table(&entry.guid)
						.map(|entry| entry.name)
						.unwrap_or("Unknown configuration table");

					write_bounded(
						console,
						name,
						columns.saturating_sub(
							decimal_digits(index) + 9
						),
					);

					console.write_line("");

                    console.write_str("GUID: ");
                    console.write_guid(&entry.guid);
                    console.write_line("");

                    register_row(console, "Address", entry.address);

                    console.write_line("");
                }
            }
        },
    )
}

fn print_uefi_revision(console: &mut Console, revision: u32) {
    let major = revision >> 16;
    let minor = revision & 0xFFFF;

    console.write_u64_dec(major as u64);
    console.write_str(".");

    console.write_u64_dec((minor / 10) as u64);

    if minor % 10 != 0 {
        console.write_str(".");
        console.write_u64_dec((minor % 10) as u64);
    }

    console.write_line("");
}

