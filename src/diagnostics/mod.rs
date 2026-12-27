mod acpi;
mod common;
mod export;
mod firmware;
mod guid_names;
mod handles;
mod memory;
mod pci;
mod processor;
mod protocol_inventory;
mod smbios;

use self::acpi::acpi_menu;
use self::export::hardware_report_menu;
use self::firmware::firmware_information;
use self::guid_names::GuidNames;
use self::handles::handles_information;
use self::memory::memory_information;
use self::pci::pci_information;
use self::processor::processor_menu;
use self::protocol_inventory::protocol_inventory_information;
use self::smbios::smbios_information;

use crate::cpu::CpuFeatures;

use crate::uefi::{
    BootServices,
    EfiHandle,
    EfiStatus,
    EfiSystemTable,
    EFI_UNSUPPORTED,
};

use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;

pub enum MenuAction {
    Boot,
    Exit,
}

pub fn run(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
    system_table: *mut EfiSystemTable,
    image_handle: EfiHandle,
) -> Result<MenuAction, EfiStatus> {
    let (columns, rows) = console.dimensions()?;

    if columns < 64 || rows < 20 {
        return Err(EFI_UNSUPPORTED);
    }

    // Retain ownership of the diagnostic archive for
    // the lifetime of the diagnostics session.
    let archive = unsafe {
        crate::initrd::read_diagnostic_archive(
            boot_services,
            image_handle,
        )
    }.ok();

    // The database borrows its contents from the archive.
    //
    // Failure to load the database is non-fatal.
    let names = GuidNames::new(
        archive.as_ref().map(|buffer| {
            buffer.as_slice()
        })
    );

    loop {
        console.clear();

        console.write_line("==============================");
        console.write_line("          S E N T I N E L");
        console.write_line("      Project Sisyphus");
        console.write_line("==============================");

        console.write_line("");

        console.write_line("[1] Boot Sisyphus");
        console.write_line("[2] Processor diagnostics");
        console.write_line("[3] Firmware information");
        console.write_line("[4] Memory diagnostics");
        console.write_line("[5] SMBIOS information");
        console.write_line("[6] ACPI diagnostics");
        console.write_line("[7] PCI devices");
        console.write_line("[8] Return to firmware");
        console.write_line("[9] Export hardware report");
        console.write_line("[A] UEFI handle explorer");
        console.write_line("[B] UEFI protocol inventory");

        console.write_line("");

        console.write_str("Console: ");
        console.write_usize_dec(columns);
        console.write_str(" x ");
        console.write_usize_dec(rows);
        console.write_line("");

        let key = keyboard.read_key(boot_services)?;

        match key.unicode_char {
            0x31 => {
                console.clear();
                return Ok(MenuAction::Boot);
            }

            0x32 => processor_menu(
                console,
                keyboard,
                boot_services,
                cpu,
            )?,

            0x33 => firmware_information(
                console,
                keyboard,
                boot_services,
                system_table,
                &names,
            )?,

            0x34 => memory_information(
                console,
                keyboard,
                boot_services,
            )?,

            0x35 => smbios_information(
                console,
                keyboard,
                boot_services,
                system_table,
            )?,

            0x36 => acpi_menu(
                console,
                keyboard,
                boot_services,
                system_table,
            )?,

            0x37 => pci_information(
                console,
                keyboard,
                boot_services,
                image_handle,
            )?,

            0x38 => {
                console.clear();
                return Ok(MenuAction::Exit);
            }

            0x39 => hardware_report_menu(
                console,
                keyboard,
                boot_services,
                cpu,
                system_table,
                image_handle,
                &names,
            )?,

            0x41 | 0x61 => handles_information(
                console,
                keyboard,
                boot_services,
                &names,
            )?,

            0x42 | 0x62 => protocol_inventory_information(
                console,
                keyboard,
                boot_services,
                &names,
            )?,

            _ => {}
        }
    }
}