use crate::firmware::FirmwareInfo;
use crate::memory_diagnostics::MemorySnapshot;
use crate::smbios::{memory_kind_name, record_name, Smbios, SmbiosRecord};
use crate::uefi::{EfiSystemTable, EFI_LOAD_ERROR};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{decimal_row, page_viewer, register_row, smbios_string_row};

fn smbios_number_row(console: &mut Console, name: &str, value: Option<u64>) {
    match value {
        Some(value) => {
            decimal_row(console, name, value);
        }

        None => {
            console.write_str(name);
            console.write_line(": Not reported");
        }
    }
}

fn render_smbios_record(console: &mut Console, record: &SmbiosRecord<'_>) {
    console.write_line(record_name(record.kind));

    decimal_row(console, "Structure type", record.kind as u64);

    register_row(console, "Handle", record.handle as u64);

    decimal_row(console, "Formatted length", record.formatted.len() as u64);

    console.write_line("");

    match record.kind {
        0 => {
            smbios_string_row(console, "Vendor", record.string(4));

            smbios_string_row(console, "Version", record.string(5));

            smbios_string_row(console, "Release date", record.string(8));
        }

        1 => {
            smbios_string_row(console, "Manufacturer", record.string(4));

            smbios_string_row(console, "Product", record.string(5));

            smbios_string_row(console, "Version", record.string(6));

            smbios_string_row(console, "SKU", record.string(0x19));

            smbios_string_row(console, "Family", record.string(0x1A));
        }

        2 => {
            smbios_string_row(console, "Manufacturer", record.string(4));

            smbios_string_row(console, "Product", record.string(5));

            smbios_string_row(console, "Version", record.string(6));

            smbios_string_row(console, "Location", record.string(0x0A));
        }

        3 => {
            smbios_string_row(console, "Manufacturer", record.string(4));

            smbios_number_row(
                console,
                "Chassis type",
                record.byte(5).map(|v| (v & 0x7F) as u64),
            );

            smbios_string_row(console, "Version", record.string(6));
        }

        4 => {
            smbios_string_row(console, "Socket", record.string(4));

            smbios_string_row(console, "Manufacturer", record.string(7));

            smbios_string_row(console, "Processor", record.string(0x10));

            smbios_number_row(
                console,
                "Max speed (MHz)",
                record.word(0x14).filter(|&v| v != 0).map(u64::from),
            );

            smbios_number_row(
                console,
                "Current speed (MHz)",
                record.word(0x16).filter(|&v| v != 0).map(u64::from),
            );
        }

        17 => {
            smbios_string_row(console, "Device", record.string(0x10));

            smbios_string_row(console, "Bank", record.string(0x11));

            smbios_string_row(console, "Manufacturer", record.string(0x17));

            smbios_string_row(console, "Part number", record.string(0x1A));

            console.write_str("Memory type: ");

            console.write_line(memory_kind_name(record.byte(0x12).unwrap_or(0)));

            smbios_number_row(console, "Capacity (KiB)", record.memory_size_kib());

            smbios_number_row(
                console,
                "Speed (MT/s)",
                record.memory_speed(false).map(u64::from),
            );

            smbios_number_row(
                console,
                "Configured speed (MT/s)",
                record.memory_speed(true).map(u64::from),
            );
        }

        127 => {
            console.write_line("End of SMBIOS table.");
        }

        _ => {
            console.write_line("Decoder not implemented.");
        }
    }
}

pub(super) fn smbios_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
) -> Result<(), EfiStatus> {
    let firmware = unsafe { FirmwareInfo::capture(system_table) }.ok_or(EFI_LOAD_ERROR)?;

    let memory = MemorySnapshot::capture(boot_services)?;

    let smbios = unsafe { Smbios::discover(&firmware, &memory) };

    let Some(smbios) = smbios else {
        return page_viewer(
            console,
            keyboard,
            boot_services,
            "=== SMBIOS ===",
            1,
            |console, _| {
                console.write_line("No supported, valid SMBIOS table found.");
            },
        );
    };

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== SMBIOS INFORMATION ===",
        smbios.structure_count + 1,
        |console, page| {
            if page == 0 {
                console.write_str("SMBIOS version: ");
                console.write_u64_dec(smbios.major as u64);
                console.write_str(".");
                console.write_u64_dec(smbios.minor as u64);
                console.write_line("");

                console.write_str("Entry point: ");

                console.write_line(if smbios.entry_point_64 {
                    "64-bit"
                } else {
                    "32-bit"
                });

                register_row(console, "Structure table", smbios.address);

                decimal_row(console, "Reported size", smbios.reported_size as u64);

                decimal_row(console, "Used bytes", smbios.used_size() as u64);

                decimal_row(console, "Structures", smbios.structure_count as u64);

                console.write_line("");
                console.write_line("Entry point checksum: VALID");
                console.write_line("Record boundaries: VALID");

                return;
            }

            if let Some(record) = smbios.record(page - 1) {
                render_smbios_record(console, &record);
            }
        },
    )
}

