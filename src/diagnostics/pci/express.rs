use super::{print_pci_location, render_decode_error};
use crate::pci::PciDevice;
use crate::pci_capabilities::{Capability, CapabilityList};
use crate::pcie::{PcieInfo, PcieLinkInfo, PcieLinkInfo2, port_type_name, link_speed_name, aspm_name, decode_pcie};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{boolean_row, decimal_row, page_viewer, register_row};

fn payload_size_row(
    console: &mut Console,
    name: &str,
    value: Option<u32>,
) {
    console.write_str(name);
    console.write_str(": ");

    match value {
        Some(bytes) => {
            console.write_u64_dec(bytes as u64);
            console.write_line(" bytes");
        }

        None => {
            console.write_line("Reserved encoding");
        }
    }
}

fn link_speed_row(
    console: &mut Console,
    name: &str,
    speed: u8,
) {
    console.write_str(name);
    console.write_str(": ");

    console.write_str(link_speed_name(speed));

    if speed > 6 {
        console.write_str(" (");
        console.write_u64_hex(speed as u64);
        console.write_str(")");
    }

    console.write_line("");
}

pub(super) fn render_pcie_device(
    console: &mut Console,
    info: &PcieInfo,
) {
    console.write_str("Device type: ");
    console.write_line(
        port_type_name(info.port_type)
    );

    decimal_row(
        console,
        "Capability version",
        info.version as u64,
    );

    boolean_row(
        console,
        "Slot implemented",
        info.slot_implemented,
    );

    register_row(
        console,
        "Device capabilities",
        info.device_capabilities as u64,
    );

    register_row(
        console,
        "Device control",
        info.device_control as u64,
    );

    register_row(
        console,
        "Device status",
        info.device_status as u64,
    );

    // Event collectors do not have an ordinary
    // requester payload configuration.
    if info.port_type != 0xA {
        payload_size_row(
            console,
            "Maximum supported payload",
            info.max_payload_supported,
        );

        payload_size_row(
            console,
            "Configured payload",
            info.max_payload_configured,
        );

        payload_size_row(
            console,
            "Maximum read request",
            info.max_read_request,
        );

        boolean_row(
            console,
            "Extended tags supported",
            info.extended_tags_supported,
        );

        boolean_row(
            console,
            "Extended tags enabled",
            info.extended_tags_enabled,
        );
    }
}

pub(super) fn render_pcie_link(
    console: &mut Console,
    link: &PcieLinkInfo,
) {
    link_speed_row(
        console,
        "Maximum link speed",
        link.maximum_speed,
    );

    link_speed_row(
        console,
        "Current link speed",
        link.current_speed,
    );

    decimal_row(
        console,
        "Maximum link width",
        link.maximum_width as u64,
    );

    decimal_row(
        console,
        "Negotiated link width",
        link.current_width as u64,
    );

    console.write_str("ASPM supported: ");
    console.write_line(
        aspm_name(link.aspm_supported)
    );

    console.write_str("ASPM configured: ");
    console.write_line(
        aspm_name(link.aspm_configured)
    );

    boolean_row(
        console,
        "Link training bit",
        link.training,
    );

    match link.data_link_active {
        Some(active) => boolean_row(
            console,
            "Data link active",
            active,
        ),

        None => console.write_line(
            "Data link active: Not reported"
        ),
    }

    register_row(
        console,
        "Link capabilities",
        link.capabilities as u64,
    );

    register_row(
        console,
        "Link control",
        link.control as u64,
    );

    register_row(
        console,
        "Link status",
        link.status as u64,
    );
}

pub(super) fn render_pcie_link2(
    console: &mut Console,
    info: &PcieLinkInfo2,
) {
    link_speed_row(
        console,
        "Advertised target speed",
        info.target_speed,
    );

    register_row(
        console,
        "Supported speed vector",
        info.supported_speeds as u64,
    );

    if info.supported_speeds == 0 {
        console.write_line(
            "Speed vector not reported"
        );
    } else {
        console.write_line("Supported link speeds:");

        for speed in 1u8..=7 {
            if info.supported_speeds
                & (1u8 << (speed - 1)) != 0
            {
                link_speed_row(
                    console,
                    "  Speed",
                    speed,
                );
            }
        }
    }

    register_row(
        console,
        "Link capabilities 2",
        info.capabilities as u64,
    );

    register_row(
        console,
        "Link control 2",
        info.control as u64,
    );

    register_row(
        console,
        "Link status 2",
        info.status as u64,
    );
}

pub(super) fn pci_express_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    device: &PciDevice,
    list: &CapabilityList,
    capability: Capability,
) -> Result<(), EfiStatus> {
    let info = match decode_pcie(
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
                "=== PCI EXPRESS ===",
                1,
                |console, _| {
                    render_decode_error(console, error);
                },
            );
        }
    };

    let page_count = match &info.link {
        None => 1,

        Some(link) => {
            if link.extended.is_some() {
                3
            } else {
                2
            }
        }
    };

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== PCI EXPRESS ===",
        page_count,
        |console, page| {
            console.write_str("Location: ");

            print_pci_location(
                console,
                &device.descriptor.location,
            );

            match page {
                0 => {
                    render_pcie_device(console, &info);
                }

                1 => {
                    if let Some(link) = &info.link {
                        render_pcie_link(console, link);
                    }
                }

                2 => {
                    if let Some(link) = &info.link {
                        match &link.extended {
                            Some(Ok(extended)) => {
                                render_pcie_link2(
                                    console,
                                    extended,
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

                _ => {}
            }
        },
    )
}

