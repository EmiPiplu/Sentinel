use super::{print_pci_location, render_decode_error};
use crate::pci::PciDevice;
use crate::pci_capabilities::{Capability, CapabilityList};
use crate::pci_power::{PowerManagementInfo, power_state_name, pm_version_name, decode_power_management};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{
    boolean_row,
    decimal_row,
    page_viewer,
    register_row,
};

pub(super) fn render_power_management(
    console: &mut Console,
    info: &PowerManagementInfo,
) {
    console.write_str("PM specification: ");

    console.write_line(
        pm_version_name(info.version)
    );

    register_row(
        console,
        "PMC",
        info.capabilities as u64,
    );

    register_row(
        console,
        "PMCSR",
        info.control_status as u64,
    );

    console.write_str("Current power state: ");

    console.write_line(
        power_state_name(info.current_state)
    );

    boolean_row(
        console,
        "D1 supported",
        info.d1_supported,
    );

    boolean_row(
        console,
        "D2 supported",
        info.d2_supported,
    );

    boolean_row(
        console,
        "Device specific initialisation",
        info.device_specific_init,
    );

    boolean_row(
        console,
        "No soft reset bit",
        info.no_soft_reset,
    );

    decimal_row(
        console,
        "Data select",
        info.data_select as u64,
    );

    decimal_row(
        console,
        "Data scale",
        info.data_scale as u64,
    );

    register_row(
        console,
        "Raw data register",
        info.data_register as u64,
    );
}

pub(super) fn render_pme(
    console: &mut Console,
    info: &PowerManagementInfo,
) {
    boolean_row(
        console,
        "PME enabled",
        info.pme_enabled,
    );

    boolean_row(
        console,
        "PME status",
        info.pme_status,
    );

    console.write_line("");
    console.write_line("PME generation supported:");

    let states = [
        "  D0",
        "  D1",
        "  D2",
        "  D3hot",
        "  D3cold",
    ];

    for (index, name) in states.iter().enumerate() {
        boolean_row(
            console,
            name,
            info.pme_supported_states & (1 << index) != 0,
        );
    }

    console.write_line("");

    register_row(
        console,
        "Auxiliary current code",
        info.auxiliary_current_code as u64,
    );

    let current_ma = match info.auxiliary_current_code {
        1 => Some(55),
        2 => Some(100),
        3 => Some(160),
        4 => Some(220),
        5 => Some(270),
        6 => Some(320),
        7 => Some(375),

        _ => None,
    };

    if info.pme_supported_states & (1 << 4) != 0 {
        if let Some(current) = current_ma {
            console.write_str(
                "Auxiliary current requirement: "
            );

            console.write_u64_dec(current);
            console.write_line(" mA");
        } else {
            console.write_line(
                "Auxiliary current: Not explicitly reported"
            );
        }
    } else {
        console.write_line(
            "Auxiliary current: Not applicable"
        );
    }
}

pub(super) fn pci_power_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    device: &PciDevice,
    list: &CapabilityList,
    capability: Capability,
) -> Result<(), EfiStatus> {
    let info = match decode_power_management(
        device,
        list,
        capability,
    ) {
        Ok(info) => info,

        Err(error) => {
            return page_viewer(
                console,
                keyboard,
                boot_services,
                "=== PCI POWER MANAGEMENT ===",
                1,
                |console, _| {
                    render_decode_error(console, error);
                },
            );
        }
    };

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== PCI POWER MANAGEMENT ===",
        2,
        |console, page| {
            console.write_str("Location: ");

            print_pci_location(
                console,
                &device.descriptor.location,
            );

            match page {
                0 => render_power_management(
                    console,
                    &info,
                ),

                1 => render_pme(
                    console,
                    &info,
                ),

                _ => {}
            }
        },
    )
}

