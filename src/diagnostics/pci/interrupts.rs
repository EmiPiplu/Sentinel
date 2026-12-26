use super::{print_pci_location, render_decode_error};
use crate::pci::PciDevice;
use crate::pci_capabilities::{Capability, CapabilityList};
use crate::pci_interrupts::{CAP_MSI, CAP_MSIX, MsiInfo, MsixInfo, decode_msi, decode_msix, valid_memory_bar};
use crate::uefi::console::Console;
use crate::diagnostics::common::{boolean_row, decimal_row, register_row};

pub(super) fn render_msi(
    console: &mut Console,
    info: &MsiInfo,
) {
    register_row(
        console,
        "Message control",
        info.control as u64,
    );

    boolean_row(
        console,
        "MSI enabled",
        info.enabled,
    );

    boolean_row(
        console,
        "64-bit addressing",
        info.address_64bit,
    );

    boolean_row(
        console,
        "Per-vector masking",
        info.mask_bits.is_some(),
    );

    match info.max_messages {
        Some(count) => decimal_row(
            console,
            "Maximum messages",
            count as u64,
        ),

        None => console.write_line(
            "Maximum messages: Reserved encoding"
        ),
    }

    match info.configured_messages {
        Some(count) => decimal_row(
            console,
            "Configured messages",
            count as u64,
        ),

        None => console.write_line(
            "Configured messages: Reserved encoding"
        ),
    }

    register_row(
        console,
        "Message address",
        info.address,
    );

    register_row(
        console,
        "Message data",
        info.data as u64,
    );

    if let Some(mask) = info.mask_bits {
        register_row(
            console,
            "Vector mask",
            mask as u64,
        );
    }

    if let Some(pending) = info.pending_bits {
        register_row(
            console,
            "Pending vectors",
            pending as u64,
        );
    }

    if let (Some(max), Some(configured)) =
        (info.max_messages, info.configured_messages)
    {
        if configured > max {
            console.write_line(
                "WARNING: Configured count exceeds maximum"
            );
        }
    }
}

pub(super) fn render_msix(
    console: &mut Console,
    device: &PciDevice,
    info: &MsixInfo,
) {
    register_row(
        console,
        "Message control",
        info.control as u64,
    );

    boolean_row(
        console,
        "MSI-X enabled",
        info.enabled,
    );

    boolean_row(
        console,
        "Function masked",
        info.function_masked,
    );

    decimal_row(
        console,
        "Table entries",
        info.table_size as u64,
    );

    console.write_line("");

    decimal_row(
        console,
        "Table BAR",
        info.table.bar as u64,
    );

    register_row(
        console,
        "Table offset",
        info.table.offset as u64,
    );

    decimal_row(
        console,
        "Table bytes",
        info.table_bytes() as u64,
    );

    boolean_row(
        console,
        "Table BAR valid",
        valid_memory_bar(device, info.table.bar),
    );

    console.write_line("");

    decimal_row(
        console,
        "PBA BAR",
        info.pba.bar as u64,
    );

    register_row(
        console,
        "PBA offset",
        info.pba.offset as u64,
    );

    decimal_row(
        console,
        "PBA bytes",
        info.pba_bytes() as u64,
    );

    boolean_row(
        console,
        "PBA BAR valid",
        valid_memory_bar(device, info.pba.bar),
    );
}

pub(super) fn render_interrupt_capability(
    console: &mut Console,
    device: &PciDevice,
    list: &CapabilityList,
    capability: Capability,
) {
    console.write_str("Location: ");

    print_pci_location(
        console,
        &device.descriptor.location,
    );

    register_row(
        console,
        "Capability offset",
        capability.offset as u64,
    );

    console.write_line("");

    match capability.id {
        CAP_MSI => {
            match decode_msi(device, list, capability) {
                Ok(info) => render_msi(console, &info),

                Err(error) =>
                    render_decode_error(console, error),
            }
        }

        CAP_MSIX => {
            match decode_msix(device, list, capability) {
                Ok(info) =>
                    render_msix(console, device, &info),

                Err(error) =>
                    render_decode_error(console, error),
            }
        }

        _ => console.write_line(
            "No decoder available"
        ),
    }
}

