use super::{print_pci_location, render_decode_error};
use crate::pci::PciDevice;
use crate::pci_acs::{ACS_FEATURES, decode_acs};
use crate::pci_extended::{ExtendedCapability, ExtendedCapabilityList};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{decimal_row, page_viewer, register_row};

pub(super) fn pci_acs_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    device: &PciDevice,
    extended: &ExtendedCapabilityList,
    capability: ExtendedCapability,
) -> Result<(), EfiStatus> {
    let result = decode_acs(
        device,
        extended,
        capability,
    );

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== ACCESS CONTROL SERVICES ===",
        1,
        |console, _| {
            console.write_str("Location: ");

            print_pci_location(
                console,
                &device.descriptor.location,
            );

            let info = match &result {
                Ok(info) => info,

                Err(error) => {
                    render_decode_error(console, *error);
                    return;
                }
            };

            register_row(
                console,
                "ACS capabilities",
                info.capabilities as u64,
            );

            register_row(
                console,
                "ACS control",
                info.control as u64,
            );

            console.write_line("");
            console.write_line("Feature: Supported / Control set");
            console.write_line("");

            for &(bit, name) in ACS_FEATURES {
                let flag = 1u16 << bit;

                console.write_str(name);
                console.write_str(": ");

                console.write_str(
                    if info.capabilities & flag != 0 {
                        "YES"
                    } else {
                        "NO"
                    }
                );

                console.write_str(" / ");

                console.write_line(
                    if info.control & flag != 0 {
                        "YES"
                    } else {
                        "NO"
                    }
                );
            }

            console.write_line("");

            if let Some(bits) = info.egress_vector_bits {
                decimal_row(
                    console,
                    "Egress vector bits",
                    bits as u64,
                );
            } else {
                console.write_line("Egress vector: Not advertised");
            }
        },
    )
}

