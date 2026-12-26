use core::fmt::Write as _;
use super::{render_decode_error, render_pci_device, render_pci_names, render_pci_resources, render_pci_subsystem};
use super::acs::pci_acs_information;
use super::aer::pci_aer_information;
use super::express::{render_pcie_device, render_pcie_link, render_pcie_link2};
use super::extended::render_extended_status;
use super::interrupts::{render_msi, render_msix};
use super::power::{render_pme, render_power_management};
use crate::{cpio, initrd};
use crate::pci::PciDevice;
use crate::pci_aer::EXT_CAP_AER;
use crate::pci_acs::EXT_CAP_ACS;
use crate::pci_capabilities::{CapabilityStatus, capability_name};
use crate::pci_extended::{self, ExtendedCapabilityStatus, extended_capability_name};
use crate::pci_ids::Database;
use crate::pci_interrupts::{CAP_MSI, CAP_MSIX, decode_msi, decode_msix};
use crate::pci_power::{CAP_PM, decode_power_management};
use crate::pcie::{CAP_PCIE, decode_pcie};
use crate::uefi::pci_io::PCI_IO_PROTOCOL_GUID;
use crate::uefi::{EfiHandle, EFI_NOT_FOUND};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{boolean_row, decimal_row, register_row};

pub(in crate::diagnostics) fn export_pci_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    image_handle: EfiHandle,
) -> Result<(), EfiStatus> {
    let archive = unsafe {
        initrd::read_diagnostic_archive(
            boot_services,
            image_handle,
        )
    }.ok();

    let database = archive
        .as_ref()
        .and_then(|buffer| {
            cpio::find_file(
                buffer.as_slice(),
                b"pci.ids",
            )
        })
        .and_then(Database::new);

    boolean_row(
        console,
        "PCI database available",
        database.is_some(),
    );

    let handles = match boot_services
        .locate_handles(&PCI_IO_PROTOCOL_GUID)
    {
        Ok(handles) => handles,

        Err(EFI_NOT_FOUND) => {
            console.write_line("No PCI I/O handles found.");
            return Ok(());
        }

        Err(status) => return Err(status),
    };

    decimal_row(
        console,
        "PCI functions reported",
        handles.len() as u64,
    );

    let extended_valid = pci_extended::self_test();

    boolean_row(
        console,
        "Extended capability parser self-test",
        extended_valid,
    );

    for index in 0..handles.len() {
        console.write_line("");
        console.write_line("--------------------------------");

        decimal_row(
            console,
            "PCI function index",
            index as u64,
        );

        let Some(handle) = handles.get(index) else {
            console.write_line("Handle unavailable.");
            continue;
        };

        let device = match PciDevice::discover(
            boot_services,
            handle,
        ) {
            Ok(device) => device,

            Err(status) => {
                register_row(
                    console,
                    "Device discovery failed",
                    status as u64,
                );

                continue;
            }
        };

        let d = &device.descriptor;

        let names = database
            .as_ref()
            .map(|db| {
                db.lookup_full(
                    d.vendor_id,
                    d.device_id,
                    device.subsystem_ids(),
                )
            })
            .unwrap_or_default();

        render_pci_device(console, &device);

        console.write_line("");

        render_pci_names(
            console,
            &device,
            &names,
        );

        if device.subsystem_ids().is_some() {
            console.write_line("");

            render_pci_subsystem(
                console,
                &device,
                &names,
            );
        }

        console.write_line("");
        console.write_line("Resources");

        render_pci_resources(console, &device);

        export_pci_capabilities(
            console,
            keyboard,
            boot_services,
            &device,
            extended_valid,
        )?;

        console.report_status()?;
    }

    Ok(())
}

fn export_pci_capabilities(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    device: &PciDevice,
    extended_valid: bool,
) -> Result<(), EfiStatus> {
    let conventional = device.capabilities();

    console.write_line("");
    console.write_line("Conventional capabilities");

    let _ = write!(
        console,
        "Discovery status: {:?}",
        conventional.status,
    );

    console.write_line("");

    for &capability in conventional.entries() {
        console.write_line("");

        console.write_line(
            capability_name(capability.id)
        );

        register_row(
            console,
            "Capability ID",
            capability.id as u64,
        );

        register_row(
            console,
            "Offset",
            capability.offset as u64,
        );

        register_row(
            console,
            "Next capability",
            capability.next as u64,
        );

        if conventional.status != CapabilityStatus::Complete {
            console.write_line("Detailed decoding skipped.");
            continue;
        }

        match capability.id {
            CAP_PM => {
                match decode_power_management(
                    device,
                    &conventional,
                    capability,
                ) {
                    Ok(info) => {
                        render_power_management(console, &info);
                        render_pme(console, &info);
                    }

                    Err(error) => {
                        render_decode_error(console, error);
                    }
                }
            }

            CAP_MSI => {
                match decode_msi(
                    device,
                    &conventional,
                    capability,
                ) {
                    Ok(info) => render_msi(console, &info),

                    Err(error) => {
                        render_decode_error(console, error);
                    }
                }
            }

            CAP_MSIX => {
                match decode_msix(
                    device,
                    &conventional,
                    capability,
                ) {
                    Ok(info) => {
                        render_msix(console, device, &info);
                    }

                    Err(error) => {
                        render_decode_error(console, error);
                    }
                }
            }

            CAP_PCIE => {
                match decode_pcie(
                    device,
                    &conventional,
                    capability,
                ) {
                    Ok(info) => {
                        render_pcie_device(console, &info);

                        if let Some(link) = &info.link {
                            render_pcie_link(console, link);

                            match &link.extended {
                                Some(Ok(info)) => {
                                    render_pcie_link2(
                                        console,
                                        info,
                                    );
                                }

                                Some(Err(error)) => {
                                    render_decode_error(
                                        console,
                                        *error,
                                    );
                                }

                                None => {}
                            }
                        }
                    }

                    Err(error) => {
                        render_decode_error(console, error);
                    }
                }
            }

            _ => {
                console.write_line("No detailed decoder.");
            }
        }

        console.report_status()?;
    }

    if !extended_valid {
        console.write_line(
            "Extended capability discovery skipped: self-test failed."
        );

        return Ok(());
    }

    let extended = device.extended_capabilities(
        &conventional
    );

    console.write_line("");
    console.write_line("Extended capabilities");

    render_extended_status(console, extended.status);

    for &capability in extended.entries() {
        console.write_line("");

        console.write_line(
            extended_capability_name(capability.id)
        );

        register_row(
            console,
            "Capability ID",
            capability.id as u64,
        );

        register_row(
            console,
            "Offset",
            capability.offset as u64,
        );

        decimal_row(
            console,
            "Version",
            capability.version as u64,
        );

        register_row(
            console,
            "Next capability",
            capability.next as u64,
        );

        if extended.status != ExtendedCapabilityStatus::Complete {
            console.write_line("Detailed decoding skipped.");
            continue;
        }

        match capability.id {
            EXT_CAP_AER => {
                pci_aer_information(
                    console,
                    keyboard,
                    boot_services,
                    device,
                    &conventional,
                    &extended,
                    capability,
                )?;
            }

            EXT_CAP_ACS => {
                pci_acs_information(
                    console,
                    keyboard,
                    boot_services,
                    device,
                    &extended,
                    capability,
                )?;
            }

            _ => {
                console.write_line("No detailed decoder.");
            }
        }

        console.report_status()?;
    }

    Ok(())
}

