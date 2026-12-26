use super::{print_pci_location, render_decode_error};
use crate::pci::PciDevice;
use crate::pci_aer::{AerInfo, AerRootInfo, CORRECTABLE_ERRORS, UNCORRECTABLE_ERRORS, decode_aer};
use crate::pci_capabilities::CapabilityList;
use crate::pci_extended::{ExtendedCapability, ExtendedCapabilityList};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{boolean_row, decimal_row, page_viewer, register_row};

fn render_aer_error_rows(
    console: &mut Console,
    errors: &[(u8, &str)],
    status: u32,
    mask: u32,
    severity: Option<u32>,
) {
    for &(bit, name) in errors {
        let flag = 1u32 << bit;

        console.write_str(name);
        console.write_str(": ");

        console.write_str(
            if status & flag != 0 {
                "SET"
            } else {
                "Clear"
            }
        );

        console.write_str(" / ");

        console.write_str(
            if mask & flag != 0 {
                "Masked"
            } else {
                "Unmasked"
            }
        );

        if let Some(severity) = severity {
            console.write_str(" / ");

            console.write_str(
                if severity & flag != 0 {
                    "Fatal"
                } else {
                    "Non-fatal"
                }
            );
        }

        console.write_line("");
    }
}

pub(super) fn pci_aer_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    device: &PciDevice,
    conventional: &CapabilityList,
    extended: &ExtendedCapabilityList,
    capability: ExtendedCapability,
) -> Result<(), EfiStatus> {
    let result = decode_aer(
        device,
        conventional,
        extended,
        capability,
    );

    let page_count = match &result {
        Ok(info) => {
            if matches!(&info.root, Ok(None)) {
                5
            } else {
                6
            }
        }

        Err(_) => 1,
    };

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== ADVANCED ERROR REPORTING ===",
        page_count,
        |console, page| {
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

            match page {
                0 => {
                    register_row(
                        console,
                        "Uncorrectable status",
                        info.uncorrectable_status as u64,
                    );

                    register_row(
                        console,
                        "Uncorrectable mask",
                        info.uncorrectable_mask as u64,
                    );

                    register_row(
                        console,
                        "Uncorrectable severity",
                        info.uncorrectable_severity as u64,
                    );

                    register_row(
                        console,
                        "Correctable status",
                        info.correctable_status as u64,
                    );

                    register_row(
                        console,
                        "Correctable mask",
                        info.correctable_mask as u64,
                    );

                    console.write_line("");

                    register_row(
                        console,
                        "Unmasked uncorrectable",
                        (info.uncorrectable_status
                            & !info.uncorrectable_mask) as u64,
                    );

                    register_row(
                        console,
                        "Unmasked correctable",
                        (info.correctable_status
                            & !info.correctable_mask) as u64,
                    );
                }

                1 => {
                    console.write_line("Correctable errors");
                    console.write_line("");

                    render_aer_error_rows(
                        console,
                        CORRECTABLE_ERRORS,
                        info.correctable_status,
                        info.correctable_mask,
                        None,
                    );
                }

                2 | 3 => {
                    console.write_line("Uncorrectable errors");
                    console.write_line("");

                    let start = (page - 2) * 8;
                    let end = start + 8;

                    render_aer_error_rows(
                        console,
                        &UNCORRECTABLE_ERRORS[start..end],
                        info.uncorrectable_status,
                        info.uncorrectable_mask,
                        Some(info.uncorrectable_severity),
                    );
                }

                4 => render_aer_control(console, info),

                5 => {
                    match &info.root {
                        Ok(Some(root)) => {
                            render_aer_root(console, root);
                        }

                        Err(error) => {
                            render_decode_error(console, *error);
                        }

                        Ok(None) => {}
                    }
                }

                _ => {}
            }
        },
    )
}

fn render_aer_control(
    console: &mut Console,
    info: &AerInfo,
) {
    let value = info.capabilities_control;

    register_row(
        console,
        "Capabilities/control",
        value as u64,
    );

    decimal_row(
        console,
        "First error pointer (raw)",
        (value & 0x1F) as u64,
    );

    boolean_row(
        console,
        "ECRC generation supported",
        value & (1 << 5) != 0,
    );

    boolean_row(
        console,
        "ECRC generation enabled",
        value & (1 << 6) != 0,
    );

    boolean_row(
        console,
        "ECRC checking supported",
        value & (1 << 7) != 0,
    );

    boolean_row(
        console,
        "ECRC checking enabled",
        value & (1 << 8) != 0,
    );

	if console.is_report() {
		console.write_line(
			"Raw TLP header log: Omitted from shared report"
		);

		return;
	}

    console.write_line("");
    console.write_line("Raw TLP header log:");

    match &info.header_log {
        Ok(log) => {
            for (index, value) in log.iter().enumerate() {
                console.write_str("DWORD ");
                console.write_usize_dec(index);
                console.write_str(": ");
                console.write_u64_hex(*value as u64);
                console.write_line("");
            }
        }

        Err(error) => {
            render_decode_error(console, *error);
        }
    }
}

fn render_aer_root(
    console: &mut Console,
    root: &AerRootInfo,
) {
    register_row(console, "Root command", root.command as u64);
    register_row(console, "Root status", root.status as u64);

    boolean_row(
        console,
        "Correctable reporting enabled",
        root.command & 1 != 0,
    );

    boolean_row(
        console,
        "Non-fatal reporting enabled",
        root.command & 2 != 0,
    );

    boolean_row(
        console,
        "Fatal reporting enabled",
        root.command & 4 != 0,
    );

    console.write_line("");

    boolean_row(
        console,
        "Correctable error received",
        root.status & 1 != 0,
    );

    boolean_row(
        console,
        "Non-fatal error received",
        root.status & (1 << 5) != 0,
    );

    boolean_row(
        console,
        "Fatal error received",
        root.status & (1 << 6) != 0,
    );

    decimal_row(
        console,
        "AER interrupt message number",
        ((root.status >> 27) & 0x1F) as u64,
    );

    register_row(
        console,
        "Error source register (raw)",
        root.error_source as u64,
    );
}

