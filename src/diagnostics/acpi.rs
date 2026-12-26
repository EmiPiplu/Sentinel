use crate::acpi_diagnostics::{AcpiRoot, AcpiTable};
use crate::acpi_gas::GenericAddress;
use crate::fadt::Fadt;
use crate::firmware::FirmwareInfo;
use crate::madt::{polarity_name, trigger_name, Madt, MadtRecord};
use crate::mcfg::Mcfg;
use crate::memory_diagnostics::MemorySnapshot;
use crate::uefi::input::SCAN_ESC;
use crate::uefi::{EfiSystemTable, EFI_LOAD_ERROR};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{boolean_row, decimal_row, page_viewer, register_row, smbios_string_row};

fn render_gas(console: &mut Console, gas: &GenericAddress) {
    console.write_str("Address space: ");
    console.write_line(gas.address_space_name());

    register_row(console, "Address", gas.address);

    decimal_row(console, "Register bit width", gas.bit_width as u64);

    decimal_row(console, "Register bit offset", gas.bit_offset as u64);

    console.write_str("Access size: ");
    console.write_line(gas.access_size_name());
}

pub(super) fn fadt_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
) -> Result<(), EfiStatus> {
    let firmware = unsafe { FirmwareInfo::capture(system_table) }.ok_or(EFI_LOAD_ERROR)?;

    let memory = MemorySnapshot::capture(boot_services)?;

    let table = unsafe {
        AcpiRoot::discover(&firmware, &memory).and_then(|acpi| acpi.find_table(&memory, b"FACP"))
    };

    let fadt = table.as_ref().and_then(Fadt::parse);

    let Some(fadt) = fadt else {
        return page_viewer(
            console,
            keyboard,
            boot_services,
            "=== FADT INFORMATION ===",
            1,
            |console, _| {
                console.write_line("FADT unavailable or malformed.");
            },
        );
    };

    let page_count = if fadt.hardware_reduced() {
        5
    } else {
        5 + Fadt::REGISTER_BLOCK_COUNT
    };

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== FADT INFORMATION ===",
        page_count,
        |console, page| {
            render_fadt_page(console, &fadt, page);
        },
    )
}

fn render_fadt_page(console: &mut Console, fadt: &Fadt<'_>, page: usize) {
    match page {
        0 => {
            register_row(console, "Table address", fadt.address);

            decimal_row(console, "Revision", fadt.revision as u64);

            decimal_row(console, "Length", fadt.length as u64);

            console.write_str("Power profile: ");
            console.write_line(fadt.profile_name());

            register_row(console, "Feature flags", fadt.flags as u64);

            if let Some(flags) = fadt.boot_flags {
                register_row(console, "Boot flags", flags as u64);
            }

            console.write_line("");

            boolean_row(console, "Hardware-reduced ACPI", fadt.hardware_reduced());

            boolean_row(console, "Low-power S0 idle", fadt.low_power_s0());

            if let Some(address) = fadt.dsdt_address {
                register_row(console, "DSDT", address);
            }

            if let Some(address) = fadt.facs_address {
                register_row(console, "FACS", address);
            }

            console.write_line("Checksum: VALID");
        }

        1 => {
            let features = fadt.feature_rows();

            for &(name, value) in features.as_ref() {
                boolean_row(console, name, value);
            }
        }

        2 => {
            console.write_line("IA-PC Boot Architecture");
            console.write_line("");

            if let Some(features) = fadt.boot_feature_rows() {
                for (name, value) in features {
                    boolean_row(console, name, value);
                }
            } else {
                console.write_line("Boot flags not reported.");
            }
        }

        3 => {
            console.write_line("Reset mechanism");
            console.write_line("");

            if let Some(gas) = fadt.reset_register() {
                render_gas(console, &gas);

                if let Some(value) = fadt.reset_value() {
                    register_row(console, "Reset value", value as u64);
                }
            } else {
                console.write_line("Reset register unavailable.");
            }
        }

        4 => {
            if fadt.hardware_reduced() {
                console.write_line("Sleep control");

                if let Some(gas) = fadt.sleep_control() {
                    render_gas(console, &gas);
                } else {
                    console.write_line("Not reported");
                }

                console.write_line("");
                console.write_line("Sleep status");

                if let Some(gas) = fadt.sleep_status() {
                    render_gas(console, &gas);
                } else {
                    console.write_line("Not reported");
                }

                return;
            }

            console.write_line("Fixed ACPI configuration");
            console.write_line("");

            if let Some(sci) = fadt.word(46) {
                decimal_row(console, "SCI interrupt", sci as u64);
            }

            if let Some(port) = fadt.dword(48) {
                register_row(console, "SMI command port", port as u64);
            }

            if let Some(value) = fadt.byte(52) {
                register_row(console, "ACPI enable command", value as u64);
            }

            if let Some(value) = fadt.byte(53) {
                register_row(console, "ACPI disable command", value as u64);
            }

            if let Some(timer) = fadt.register_block(5) {
                if timer.legacy_address.is_some() || timer.extended_address.is_some() {
                    decimal_row(
                        console,
                        "PM timer counter bits",
                        if fadt.has_flag(8) { 32 } else { 24 },
                    );
                } else {
                    console.write_line("PM timer not reported.");
                }
            }
        }

        _ => {
            let Some(block) = fadt.register_block(page - 5) else {
                return;
            };

            console.write_line(block.name);
            console.write_line("");

            if let Some(address) = block.legacy_address {
                register_row(console, "Legacy I/O address", address as u64);
            } else {
                console.write_line("Legacy address: Not reported");
            }

            if let Some(length) = block.length_bytes {
                decimal_row(console, "Block length (bytes)", length as u64);
            }

            console.write_line("");

            if let Some(gas) = block.extended_address {
                console.write_line("Extended address:");
                render_gas(console, &gas);
            } else {
                console.write_line("Extended address: Not reported");
            }
        }
    }
}

pub(super) fn mcfg_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
) -> Result<(), EfiStatus> {
    let firmware = unsafe { FirmwareInfo::capture(system_table) }.ok_or(EFI_LOAD_ERROR)?;

    let memory = MemorySnapshot::capture(boot_services)?;

    let table = unsafe {
        AcpiRoot::discover(&firmware, &memory).and_then(|acpi| acpi.find_table(&memory, b"MCFG"))
    };

    let mcfg = table.as_ref().and_then(Mcfg::parse);

    let Some(mcfg) = mcfg else {
        return page_viewer(
            console,
            keyboard,
            boot_services,
            "=== PCI EXPRESS CONFIGURATION ===",
            1,
            |console, _| {
                console.write_line("MCFG unavailable or malformed.");
            },
        );
    };

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== PCI EXPRESS CONFIGURATION ===",
        mcfg.allocation_count + 1,
        |console, page| {
            if page == 0 {
                register_row(console, "MCFG address", mcfg.address);

                decimal_row(console, "Revision", mcfg.revision as u64);

                decimal_row(console, "ECAM allocations", mcfg.allocation_count as u64);

                console.write_line("");
                console.write_line("Checksum: VALID");
                console.write_line("Allocation layout: VALID");
                console.write_line("Overlapping ranges: NO");

                return;
            }

            let Some(entry) = mcfg.allocation(page - 1) else {
                return;
            };

            decimal_row(console, "PCI segment", entry.segment as u64);

            decimal_row(console, "Starting bus", entry.start_bus as u64);

            decimal_row(console, "Ending bus", entry.end_bus as u64);

            decimal_row(console, "Bus count", entry.bus_count() as u64);

            console.write_line("");

            register_row(console, "ECAM base", entry.base_address);

            register_row(console, "Region start", entry.region_start().unwrap());

            register_row(
                console,
                "Region end (exclusive)",
                entry.region_end().unwrap(),
            );

            decimal_row(
                console,
                "Region size (MiB)",
                entry.region_size() / (1024 * 1024),
            );

            console.write_line("");

            decimal_row(console, "Configuration bytes per function", 4096);

            decimal_row(console, "Functions per device", 8);

            decimal_row(console, "Devices per bus", 32);
        },
    )
}

fn interrupt_flags(console: &mut Console, flags: u16) {
    register_row(console, "Flags", flags as u64);

    console.write_str("Polarity: ");
    console.write_line(polarity_name(flags));

    console.write_str("Trigger mode: ");
    console.write_line(trigger_name(flags));
}

fn processor_apic_row(console: &mut Console, uid: u32, apic_id: u32, flags: u32) {
    decimal_row(console, "ACPI processor UID", uid as u64);

    register_row(console, "APIC ID", apic_id as u64);

    register_row(console, "Processor flags", flags as u64);

    boolean_row(console, "Enabled", flags & 1 != 0);

    boolean_row(console, "Online-capable bit", flags & 2 != 0);
}

fn render_madt_record(console: &mut Console, record: &MadtRecord<'_>) {
    console.write_line(crate::madt::record_name(record.kind));

    decimal_row(console, "Record type", record.kind as u64);

    decimal_row(console, "Length", record.bytes.len() as u64);

    console.write_line("");

    match record.kind {
        0 => {
            processor_apic_row(
                console,
                record.byte(2).unwrap() as u32,
                record.byte(3).unwrap() as u32,
                record.dword(4).unwrap(),
            );
        }

        1 => {
            decimal_row(console, "I/O APIC ID", record.byte(2).unwrap() as u64);

            register_row(console, "Physical address", record.dword(4).unwrap() as u64);

            decimal_row(
                console,
                "Global interrupt base",
                record.dword(8).unwrap() as u64,
            );
        }

        2 => {
            decimal_row(console, "Bus", record.byte(2).unwrap() as u64);

            decimal_row(console, "Source IRQ", record.byte(3).unwrap() as u64);

            decimal_row(
                console,
                "Global system interrupt",
                record.dword(4).unwrap() as u64,
            );

            interrupt_flags(console, record.word(8).unwrap());
        }

        3 => {
            decimal_row(
                console,
                "Global system interrupt",
                record.dword(4).unwrap() as u64,
            );

            interrupt_flags(console, record.word(2).unwrap());
        }

        4 => {
            let uid = record.byte(2).unwrap();

            if uid == 0xFF {
                console.write_line("Processor: All processors");
            } else {
                decimal_row(console, "ACPI processor UID", uid as u64);
            }

            decimal_row(console, "LINT input", record.byte(5).unwrap() as u64);

            interrupt_flags(console, record.word(3).unwrap());
        }

        5 => {
            register_row(
                console,
                "64-bit local APIC address",
                record.qword(4).unwrap(),
            );
        }

        9 => {
            processor_apic_row(
                console,
                record.dword(12).unwrap(),
                record.dword(4).unwrap(),
                record.dword(8).unwrap(),
            );
        }

        10 => {
            let uid = record.dword(4).unwrap();

            if uid == u32::MAX {
                console.write_line("Processor: All processors");
            } else {
                decimal_row(console, "ACPI processor UID", uid as u64);
            }

            decimal_row(console, "LINT input", record.byte(8).unwrap() as u64);

            interrupt_flags(console, record.word(2).unwrap());
        }

        _ => {
            console.write_line("Decoder not implemented.");
        }
    }
}

pub(super) fn madt_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
) -> Result<(), EfiStatus> {
    let firmware = unsafe { FirmwareInfo::capture(system_table) }.ok_or(EFI_LOAD_ERROR)?;

    let memory = MemorySnapshot::capture(boot_services)?;

    let table = unsafe {
        AcpiRoot::discover(&firmware, &memory).and_then(|acpi| acpi.find_table(&memory, b"APIC"))
    };

    let madt = table.as_ref().and_then(Madt::parse);

    let Some(madt) = madt else {
        return page_viewer(
            console,
            keyboard,
            boot_services,
            "=== MADT INFORMATION ===",
            1,
            |console, _| {
                console.write_line("MADT unavailable or malformed.");
            },
        );
    };

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== MADT INFORMATION ===",
        madt.record_count + 1,
        |console, page| {
            if page == 0 {
                register_row(console, "Table address", madt.address);

                decimal_row(console, "Revision", madt.revision as u64);

                register_row(console, "Local APIC address", madt.local_apic_address);

                register_row(console, "MADT flags", madt.flags as u64);

                boolean_row(console, "Legacy PIC present", madt.legacy_pic_present());

                console.write_line("");

                decimal_row(console, "Total records", madt.record_count as u64);

                decimal_row(console, "Processor records", madt.processor_count as u64);

                decimal_row(
                    console,
                    "Enabled processor records",
                    madt.enabled_processor_count as u64,
                );

                decimal_row(console, "I/O APICs", madt.io_apic_count as u64);

                decimal_row(
                    console,
                    "Interrupt source overrides",
                    madt.override_count as u64,
                );

                console.write_line("");
                console.write_line("Checksum: VALID");
                console.write_line("Record boundaries: VALID");

                return;
            }

            if let Some(record) = madt.record(page - 1) {
                render_madt_record(console, &record);
            }
        },
    )
}

fn acpi_text_row(console: &mut Console, name: &str, bytes: &[u8]) {
    smbios_string_row(console, name, core::str::from_utf8(bytes).ok());
}

fn render_acpi_table(console: &mut Console, table: &AcpiTable<'_>) {
    use crate::acpi_diagnostics::table_name;

    console.write_line(table_name(&table.signature));

    acpi_text_row(console, "Signature", &table.signature);

    register_row(console, "Address", table.address);

    decimal_row(console, "Length (bytes)", table.length as u64);

    decimal_row(console, "Revision", table.revision as u64);

    console.write_str("Checksum: ");

    console.write_line(if table.checksum_valid {
        "VALID"
    } else {
        "INVALID"
    });

    console.write_line("");

    acpi_text_row(console, "OEM ID", &table.oem_id);

    acpi_text_row(console, "OEM table ID", &table.oem_table_id);

    register_row(console, "OEM revision", table.oem_revision as u64);

    acpi_text_row(console, "Creator ID", &table.creator_id);

    register_row(console, "Creator revision", table.creator_revision as u64);

    if &table.signature == b"FACP" {
        console.write_line("");

        if let Some(address) = table.dsdt_address() {
            register_row(console, "DSDT address", address);
        }

        if let Some(address) = table.facs_address() {
            register_row(console, "FACS address", address);
        }
    }
}

pub(super) fn acpi_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
) -> Result<(), EfiStatus> {
    let firmware = unsafe { FirmwareInfo::capture(system_table) }.ok_or(EFI_LOAD_ERROR)?;

    let memory = MemorySnapshot::capture(boot_services)?;

    let acpi = unsafe { AcpiRoot::discover(&firmware, &memory) };

    let Some(acpi) = acpi else {
        return page_viewer(
            console,
            keyboard,
            boot_services,
            "=== ACPI INFORMATION ===",
            1,
            |console, _| {
                console.write_line("No readable, valid ACPI root found.");
            },
        );
    };

    let dsdt_address =
        unsafe { acpi.find_table(&memory, b"FACP") }.and_then(|fadt| fadt.dsdt_address());

    let page_count = 2 + acpi.entry_count + usize::from(dsdt_address.is_some());

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== ACPI INFORMATION ===",
        page_count,
        |console, page| {
            if page == 0 {
                register_row(console, "RSDP address", acpi.rsdp.address);

                decimal_row(console, "RSDP revision", acpi.rsdp.revision as u64);

                decimal_row(console, "RSDP length", acpi.rsdp.length as u64);

                acpi_text_row(console, "OEM ID", &acpi.rsdp.oem_id);

                console.write_line("RSDP checksum: VALID");
                console.write_line("");

                register_row(console, "RSDT address", acpi.rsdp.rsdt_address);

                register_row(console, "XSDT address", acpi.rsdp.xsdt_address);

                acpi_text_row(console, "Selected root", &acpi.root.signature);

                decimal_row(
                    console,
                    "Reported root entries",
                    acpi.reported_entry_count as u64,
                );

                decimal_row(console, "Browsable root entries", acpi.entry_count as u64);

                return;
            }

            if page == 1 {
                render_acpi_table(console, &acpi.root);
                return;
            }

            let index = page - 2;

            if index < acpi.entry_count {
                match unsafe { acpi.table(&memory, index) } {
                    Some(table) => {
                        render_acpi_table(console, &table);
                    }

                    None => {
                        console.write_line("Table unavailable or malformed.");

                        if let Some(address) = acpi.entry_address(index) {
                            register_row(console, "Address", address);
                        }
                    }
                }

                return;
            }

            if let Some(address) = dsdt_address {
                match unsafe { AcpiTable::read(&memory, address) } {
                    Some(table) if &table.signature == b"DSDT" => {
                        render_acpi_table(console, &table);
                    }

                    _ => {
                        console.write_line("DSDT unavailable or malformed.");

                        register_row(console, "Address", address);
                    }
                }
            }
        },
    )
}

pub(super) fn acpi_menu(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
) -> Result<(), EfiStatus> {
    loop {
        console.clear();

        console.write_line("=== ACPI DIAGNOSTICS ===");
        console.write_line("");

        console.write_line("[1] ACPI table explorer");
        console.write_line("[2] Interrupt controllers (MADT)");
        console.write_line("[3] PCI Express configuration (MCFG)");
        console.write_line("[4] Fixed ACPI description (FADT)");

        console.write_line("");
        console.write_line("[ESC] Main menu");

        let key = keyboard.read_key(boot_services)?;

        if key.scan_code == SCAN_ESC {
            return Ok(());
        }

        match key.unicode_char {
            0x31 => acpi_information(console, keyboard, boot_services, system_table)?,

            0x32 => madt_information(console, keyboard, boot_services, system_table)?,

            0x33 => mcfg_information(console, keyboard, boot_services, system_table)?,

            0x34 => fadt_information(console, keyboard, boot_services, system_table)?,

            _ => {}
        }
    }
}

