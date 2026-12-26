use super::print_pci_location;
use super::acs::pci_acs_information;
use super::aer::pci_aer_information;
use crate::menu::{self, MenuState};
use crate::pci::PciDevice;
use crate::pci_acs::EXT_CAP_ACS;
use crate::pci_aer::EXT_CAP_AER;
use crate::pci_capabilities::CapabilityList;
use crate::pci_extended::{self, ExtendedCapabilityStatus, extended_capability_name};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{decimal_row, page_viewer, register_row};

pub(super) fn render_extended_status(
    console: &mut Console,
    status: ExtendedCapabilityStatus,
) {
    use ExtendedCapabilityStatus::*;

    match status {
        Complete => {
            console.write_line(
                "Extended capability list: VALID"
            );
        }

        Empty => {
            console.write_line(
                "No extended capabilities reported"
            );
        }

        NotPcie => {
            console.write_line(
                "PCI Express capability not advertised"
            );
        }

        ConventionalListInvalid(_) => {
            console.write_line(
                "Conventional capability list invalid"
            );
        }

        AccessUnavailable(status) => {
            register_row(
                console,
                "Extended access unavailable",
                status as u64,
            );
        }

        AllOnesFirstHeader => {
            console.write_line(
                "Extended configuration: All-ones header"
            );
        }

        InvalidPointer(offset) => {
            register_row(
                console,
                "Invalid extended pointer",
                offset as u64,
            );
        }

        InvalidHeader(offset) => {
            register_row(
                console,
                "Invalid extended header",
                offset as u64,
            );
        }

        Cycle(offset) => {
            register_row(
                console,
                "Extended capability cycle",
                offset as u64,
            );
        }

        ReadFailed(offset, status) => {
            register_row(
                console,
                "Read failed at",
                offset as u64,
            );

            register_row(
                console,
                "EFI status",
                status as u64,
            );
        }

        LimitReached => {
            console.write_line(
                "Extended capability limit reached"
            );
        }
    }
}

pub(super) fn pci_extended_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    device: &PciDevice,
    conventional: &CapabilityList,
) -> Result<(), EfiStatus> {
    if !pci_extended::self_test() {
        return page_viewer(
            console,
            keyboard,
            boot_services,
            "=== EXTENDED CAPABILITIES ===",
            1,
            |console, _| {
                console.write_line(
                    "Extended capability parser test FAILED"
                );
            },
        );
    }

	let list = device.extended_capabilities(conventional);

	let entries = list.entries();

	let mut state = MenuState::new();

	loop {
		let selection = menu::select(
			console,
			keyboard,
			boot_services,
			"=== EXTENDED CAPABILITIES ===",
			entries.len(),
			&mut state,
			|console| {
				console.write_str("Location: ");

				print_pci_location(
					console,
					&device.descriptor.location,
				);

				render_extended_status(console, list.status);

				decimal_row(
					console,
					"Capabilities discovered",
					entries.len() as u64,
				);
			},
			|console, index| {
				let entry = &entries[index];

				console.write_str("0x");

				console.write_hex_fixed(
					entry.offset as u64,
					3,
				);

				console.write_str(" [");

				console.write_hex_fixed(
					entry.id as u64,
					4,
				);

				console.write_str("] v");

				console.write_u64_dec(entry.version as u64);

				console.write_str(" ");

				console.write_str(
					extended_capability_name(entry.id)
				);

				if list.status == ExtendedCapabilityStatus::Complete
					&& matches!(entry.id, EXT_CAP_AER | EXT_CAP_ACS)
				{
					console.write_str(" *");
				}
			},
		)?;

		let Some(index) = selection else {
			return Ok(());
		};

		let capability = entries[index];

		if list.status == ExtendedCapabilityStatus::Complete {
			match capability.id {
				EXT_CAP_AER => {
					pci_aer_information(
						console,
						keyboard,
						boot_services,
						device,
						conventional,
						&list,
						capability,
					)?;

					continue;
				}

				EXT_CAP_ACS => {
					pci_acs_information(
						console,
						keyboard,
						boot_services,
						device,
						&list,
						capability,
					)?;

					continue;
				}

				_ => {}
			}
		}

		page_viewer(
			console,
			keyboard,
			boot_services,
			"=== EXTENDED CAPABILITY ===",
			1,
			|console, _| {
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

				console.write_line("");

				if list.status != ExtendedCapabilityStatus::Complete {
					console.write_line("Capability list is invalid.");
				} else {
					console.write_line("No detailed decoder available.");
				}
			},
		)?;
	}

}

