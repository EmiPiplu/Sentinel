mod acs;
mod aer;
mod express;
mod extended;
mod interrupts;
mod power;
mod report;

pub(super) use self::report::export_pci_information;

use self::express::pci_express_information;
use self::extended::pci_extended_information;
use self::interrupts::render_interrupt_capability;
use self::power::pci_power_information;
use crate::{cpio, initrd};
use crate::menu::{self, MenuState};
use crate::pci::{PciDevice, class_name, BAR_MEMORY32, BAR_MEMORY64, BAR_IO, BAR_MEMORY_BELOW_1M};
use crate::pci_capabilities::{Capability, CapabilityList, CapabilityStatus, DecodeError, capability_name};
use crate::pci_ids::{Database, PciNames};
use crate::pci_interrupts::{CAP_MSI, CAP_MSIX};
use crate::pci_power::CAP_PM;
use crate::pcie::CAP_PCIE;
use crate::uefi::input::{SCAN_ESC, SCAN_LEFT, SCAN_RIGHT, SCAN_PAGE_UP, SCAN_PAGE_DOWN};
use crate::uefi::pci_io::{PciLocation, PCI_IO_PROTOCOL_GUID};
use crate::uefi::{EfiHandle, EFI_NOT_FOUND};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{boolean_row, decimal_row, page_viewer, register_row};

fn render_decode_error(
    console: &mut Console,
    error: DecodeError,
) {
    match error {
        DecodeError::InvalidCapability => {
            console.write_line(
                "Invalid capability descriptor"
            );
        }

        DecodeError::ChangedHeader => {
            console.write_line(
                "Capability header changed"
            );
        }

        DecodeError::OutOfBounds(offset) => {
            register_row(
                console,
                "Out-of-bounds register",
                offset as u64,
            );
        }

        DecodeError::ReadFailed(offset, status) => {
            register_row(
                console,
                "Register read failed",
                offset as u64,
            );

            register_row(
                console,
                "EFI status",
                status as u64,
            );
        }
    }
}
fn detailed_capabilities(
    list: &CapabilityList,
) -> impl Iterator<Item = &Capability> {
    list.entries()
        .iter()
        .filter(move |entry| {
            list.status == CapabilityStatus::Complete
                && matches!(
                    entry.id,
                    CAP_MSI | CAP_MSIX |
                    CAP_PCIE | CAP_PM
                )
        })
}

fn pci_device_menu(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    device: &PciDevice,
    database: Option<&Database<'_>>,
) -> Result<(), EfiStatus> {

	let d = &device.descriptor;

	let names = database
		.map(|db| {
			db.lookup_full(
				d.vendor_id,
				d.device_id,
				device.subsystem_ids(),
			)
		})
		.unwrap_or_default();

    let mut state = MenuState::new();

    let capabilities = device.capabilities();

	let has_capabilities =
		device.status() & (1 << 4) != 0;

	let show_extended =
		capabilities.status == CapabilityStatus::Complete
			&& capabilities.entries()
				.iter()
				.any(|entry| entry.id == CAP_PCIE);

	let base_count =
		2usize
		+ usize::from(has_capabilities)
		+ usize::from(show_extended);

	let count = base_count
		+ detailed_capabilities(&capabilities).count();

	let count = base_count
		+ detailed_capabilities(&capabilities).count();

    loop {
        let selection = menu::select(
            console,
            keyboard,
            boot_services,
            "=== PCI DEVICE ===",
            count,
            &mut state,
            |console| {
                let d = &device.descriptor;

                write_pci_location(
                    console,
                    &d.location,
                );

                console.write_str("  ");

                console.write_line(class_name(
                    d.class,
                    d.subclass,
                    d.programming_interface,
                ));
            },
            |console, index| {
							match index {
								0 => console.write_str("Identification"),

								1 => console.write_str("Resources"),

								2 => console.write_str("Capability inventory"),

								3 if show_extended => {
									console.write_str("Extended capability inventory");
								}

								_ => {
									if let Some(capability) =
										detailed_capabilities(&capabilities)
											.nth(index - base_count)
									{
										console.write_str(
											capability_name(capability.id)
										);

										console.write_str(" @ 0x");

										console.write_hex_fixed(
											capability.offset as u64,
											2,
										);
									}
								}
							}
						},
        )?;

        match selection {
            None => return Ok(()),

            Some(0) => {
				let page_count =
					if device.subsystem_ids().is_some() {
						3
					} else {
						2
					};

				page_viewer(
					console,
					keyboard,
					boot_services,
					"=== PCI IDENTIFICATION ===",
					page_count,
					|console, page| {
						match page {
							0 => render_pci_device(
								console,
								device,
							),

							1 => render_pci_names(
								console,
								device,
								&names,
							),

							2 => render_pci_subsystem(
								console,
								device,
								&names,
							),

							_ => {}
						}
					},
				)?;
			}

            Some(1) => {
                page_viewer(
                    console,
                    keyboard,
                    boot_services,
                    "=== PCI RESOURCES ===",
                    1,
                    |console, _| {
                        render_pci_resources(
                            console,
                            device,
                        );
                    },
                )?;
            }

            Some(2) => {
                pci_capability_information(
                    console,
                    keyboard,
                    boot_services,
                    device,
                )?;
            }

			Some(3) if show_extended => {
				pci_extended_information(
					console,
					keyboard,
					boot_services,
					device,
					&capabilities,
				)?;
			}

			Some(index) if index >= base_count => {
				if let Some(capability) =
					detailed_capabilities(&capabilities)
						.nth(index - base_count)
				{
					let capability = *capability;

					match capability.id {
						CAP_PCIE => {
							pci_express_information(
								console,
								keyboard,
								boot_services,
								device,
								&capabilities,
								capability,
							)?;
						}

						CAP_MSI | CAP_MSIX => {
							page_viewer(
								console,
								keyboard,
								boot_services,
								capability_name(capability.id),
								1,
								|console, _| {
									render_interrupt_capability(
										console,
										device,
										&capabilities,
										capability,
									);
								},
							)?;
						}

						CAP_PM => {
							pci_power_information(
								console,
								keyboard,
								boot_services,
								device,
								&capabilities,
								capability,
							)?;
						}

						_ => {}
					}
				}
			}

            _ => {}
        }
    }
}

fn pci_capability_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    device: &PciDevice,
) -> Result<(), EfiStatus> {
    let mut page = 0usize;

    loop {
        console.clear();

        console.write_line(
            "=== PCI CAPABILITIES ==="
        );

        console.write_line("");

        let page_count = render_pci_capabilities(
            console,
            device,
            &mut page,
        ).max(1);

        console.write_line("");

        console.write_line(
            "[LEFT/RIGHT] Page   [ESC] Back"
        );

        loop {
            let key = keyboard.read_key(
                boot_services
            )?;

            match key.scan_code {
                SCAN_ESC => return Ok(()),

                SCAN_LEFT | SCAN_PAGE_UP
                    if page > 0 =>
                {
                    page -= 1;
                    break;
                }

                SCAN_RIGHT | SCAN_PAGE_DOWN
                    if page + 1 < page_count =>
                {
                    page += 1;
                    break;
                }

                _ => {}
            }
        }
    }
}

fn write_pci_location(
    console: &mut Console,
    location: &PciLocation,
) {
    console.write_hex_fixed(
        location.segment as u64, 4
    );

    console.write_str(":");

    console.write_hex_fixed(
        location.bus as u64, 2
    );

    console.write_str(":");

    console.write_hex_fixed(
        location.device as u64, 2
    );

    console.write_str(".");

    console.write_hex_fixed(
        location.function as u64, 1
    );
}

fn print_pci_location(
    console: &mut Console,
    location: &PciLocation,
) {
    write_pci_location(console, location);
    console.write_line("");
}

fn render_pci_device(console: &mut Console, device: &PciDevice) {
    let d = &device.descriptor;

    console.write_str("Location: ");
    print_pci_location(console, &d.location);

    console.write_line(class_name(d.class, d.subclass, d.programming_interface));

    console.write_line("");

    register_row(console, "Vendor ID", d.vendor_id as u64);
    register_row(console, "Device ID", d.device_id as u64);

    register_row(console, "Class", d.class as u64);
    register_row(console, "Subclass", d.subclass as u64);

    register_row(
        console,
        "Programming interface",
        d.programming_interface as u64,
    );

    register_row(console, "Revision", d.revision as u64);

    register_row(console, "Header type", device.header_kind() as u64);

    boolean_row(console, "Multifunction bit", device.multifunction());

    if let Some((vendor, id)) = device.subsystem_ids() {
        register_row(console, "Subsystem vendor", vendor as u64);
        register_row(console, "Subsystem ID", id as u64);
    }

    if let Some((primary, secondary, subordinate)) = device.bridge_buses() {
        decimal_row(console, "Primary bus", primary as u64);
        decimal_row(console, "Secondary bus", secondary as u64);
        decimal_row(console, "Subordinate bus", subordinate as u64);
    }
}

fn render_pci_resources(console: &mut Console, device: &PciDevice) {
    console.write_str("Location: ");
    print_pci_location(console, &device.descriptor.location);

    register_row(console, "Command", device.command() as u64);
    register_row(console, "Status", device.status() as u64);

    boolean_row(console, "I/O space enabled", device.command() & 1 != 0);

    boolean_row(console, "Memory space enabled", device.command() & 2 != 0);

    boolean_row(console, "Bus mastering enabled", device.command() & 4 != 0);

    boolean_row(
        console,
        "Capabilities list",
        device.status() & (1 << 4) != 0,
    );

    console.write_line("");

    let mut index = 0;

    while index < device.bar_slots() {
        let Some(bar) = device.decode_bar(index) else {
            break;
        };

        console.write_str("BAR ");
        console.write_usize_dec(index);
        console.write_str(": ");

        if bar.raw_low == 0 && bar.raw_high == 0 {
            console.write_line("Zero / unassigned");

            index += bar.slots as usize;
            continue;
        }

        let kind = match bar.kind {
            BAR_MEMORY32 => "MMIO32",
            BAR_MEMORY64 => "MMIO64",
            BAR_IO => "I/O",
            BAR_MEMORY_BELOW_1M => "MMIO below 1M",
            _ => "Reserved / Invalid",
        };

        console.write_str(kind);
        console.write_str(" ");

        console.write_u64_hex(bar.address);

        if bar.prefetchable != 0 {
            console.write_str(" Prefetchable");
        }

        console.write_line("");

        index += bar.slots as usize;
    }

    if device.bar_slots() == 0 {
        console.write_line("BAR layout not supported.");
    }
}

fn render_pci_capabilities(
    console: &mut Console,
    device: &PciDevice,
    detail_page: &mut usize,
) -> usize {
    const ENTRIES_PER_PAGE: usize = 8;

    console.write_str("Location: ");

    print_pci_location(
        console,
        &device.descriptor.location,
    );

    let list = device.capabilities();
    let entries = list.entries();

    match list.status {
        CapabilityStatus::Complete => {
            console.write_line("Capability list: VALID");
        }

        CapabilityStatus::NotAdvertised => {
            console.write_line(
                "Capability list: Not advertised"
            );
        }

        CapabilityStatus::UnsupportedHeader => {
            console.write_line(
                "Capability list: Unsupported header"
            );
        }

        CapabilityStatus::EmptyAdvertisedList => {
            console.write_line(
                "Capability list: Advertised but empty"
            );
        }

        CapabilityStatus::InvalidPointer(offset) => {
            register_row(
                console,
                "Invalid capability pointer",
                offset as u64,
            );
        }

        CapabilityStatus::Cycle(offset) => {
            register_row(
                console,
                "Capability list cycle",
                offset as u64,
            );
        }

        CapabilityStatus::InvalidHeader(offset) => {
            register_row(
                console,
                "Invalid capability header",
                offset as u64,
            );
        }

        CapabilityStatus::ReadFailed(offset, status) => {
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

        CapabilityStatus::LimitReached => {
            console.write_line(
                "Capability list limit reached"
            );
        }
    }

    decimal_row(
        console,
        "Capabilities discovered",
        entries.len() as u64,
    );

    let page_count = entries
        .len()
        .div_ceil(ENTRIES_PER_PAGE)
        .max(1);

    *detail_page =
        (*detail_page).min(page_count - 1);

    console.write_str("Capability page ");
    console.write_usize_dec(*detail_page + 1);
    console.write_str(" / ");
    console.write_usize_dec(page_count);
    console.write_line("");

    console.write_line("");

    let start = *detail_page * ENTRIES_PER_PAGE;

    let end = (start + ENTRIES_PER_PAGE)
        .min(entries.len());

    for entry in &entries[start..end] {
        console.write_str("0x");
        console.write_hex_fixed(entry.offset as u64, 2);

        console.write_str(" [");
        console.write_hex_fixed(entry.id as u64, 2);
        console.write_str("] ");

        console.write_line(capability_name(entry.id));
    }

    page_count
}

fn write_pci_list_name(
    console: &mut Console,
    name: &str,
    max_columns: usize,
) {
    let mut buffer = [0u8; 128];
    let mut length = 0;

    for ch in name.chars().take(max_columns.min(buffer.len())) {
        buffer[length] = if ch.is_ascii_graphic() || ch == ' ' {
            ch as u8
        } else {
            b'?'
        };

        length += 1;
    }

    console.write_str(
        core::str::from_utf8(&buffer[..length]).unwrap_or("")
    );
}

pub(super) fn pci_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    image_handle: EfiHandle,
) -> Result<(), EfiStatus> {
    let handles = match boot_services
        .locate_handles(&PCI_IO_PROTOCOL_GUID)
    {
        Ok(handles) => handles,

        Err(EFI_NOT_FOUND) => {
            return page_viewer(
                console,
                keyboard,
                boot_services,
                "=== PCI DEVICES ===",
                1,
                |console, _| {
                    console.write_line(
                        "No PCI I/O handles found."
                    );
                },
            );
        }

        Err(status) => return Err(status),
    };

	let archive = unsafe {
		initrd::read_diagnostic_archive(
			boot_services,
			image_handle,
		)
	}.ok();

	let database = archive
		.as_ref()
		.and_then(|buffer| {
			cpio::find_file(buffer.as_slice(), b"pci.ids")
		})
		.and_then(Database::new);

	let (columns, _) = console.dimensions()?;

    let mut state = MenuState::new();

    loop {
        let selection = menu::select(
            console,
            keyboard,
            boot_services,
            "=== PCI DEVICES ===",
            handles.len(),
            &mut state,
            |console| {
                console.write_str("Devices: ");
				console.write_usize_dec(handles.len());

				console.write_str(" | pci.ids: ");

				console.write_line(
					if database.is_some() {
						"LOADED"
					} else {
						"UNAVAILABLE"
					}
				);
            },
            |console, index| {
                let Some(handle) = handles.get(index)
                else {
                    console.write_str("Invalid handle");
                    return;
                };

                match PciDevice::discover(
                    boot_services,
                    handle,
                ) {
                    Ok(device) => {
                        let d = &device.descriptor;

                        write_pci_location(
                            console,
                            &d.location,
                        );

                        console.write_str("  ");

                        let names = database
							.as_ref()
							.map(|db| {
								db.lookup(d.vendor_id, d.device_id)
							})
							.unwrap_or_default();

						let name = names.device.unwrap_or_else(|| {
							class_name(
								d.class,
								d.subclass,
								d.programming_interface,
							)
						});

						write_pci_list_name(
							console,
							name,
							columns.saturating_sub(19),
						);
                    }

                    Err(_) => {
                        console.write_str(
                            "Unreadable PCI function"
                        );
                    }
                }
            },
        )?;

        let Some(index) = selection else {
            return Ok(());
        };

        let Some(handle) = handles.get(index) else {
            continue;
        };

        match PciDevice::discover(
            boot_services,
            handle,
        ) {
            Ok(device) => {
                pci_device_menu(
					console,
					keyboard,
					boot_services,
					&device,
					database.as_ref(),
				)?;
            }

            Err(status) => {
                page_viewer(
                    console,
                    keyboard,
                    boot_services,
                    "=== PCI DEVICE ERROR ===",
                    1,
                    |console, _| {
                        console.write_line(
                            "Unable to read PCI function."
                        );

                        register_row(
                            console,
                            "EFI status",
                            status as u64,
                        );
                    },
                )?;
            }
        }
    }
}

fn render_pci_names(
    console: &mut Console,
    device: &PciDevice,
    names: &PciNames<'_>,
) {
    let d = &device.descriptor;

    console.write_str("Location: ");
    print_pci_location(console, &d.location);

    console.write_line("");

    register_row(console, "Vendor ID", d.vendor_id as u64);

    console.write_line(
        names.vendor.unwrap_or("Unknown vendor")
    );

    console.write_line("");

    register_row(console, "Device ID", d.device_id as u64);

    console.write_line(
        names.device.unwrap_or("Unknown device")
    );

    console.write_line("");

    console.write_str("Device class: ");

    console.write_line(class_name(
        d.class,
        d.subclass,
        d.programming_interface,
    ));
}

fn render_pci_subsystem(
    console: &mut Console,
    device: &PciDevice,
    names: &PciNames<'_>,
) {
    console.write_str("Location: ");

    print_pci_location(
        console,
        &device.descriptor.location,
    );

    console.write_line("");

    let Some((vendor, id)) = device.subsystem_ids() else {
        console.write_line("Subsystem identifiers unavailable.");
        return;
    };

    register_row(
        console,
        "Subsystem vendor ID",
        vendor as u64,
    );

    console.write_line(
        names.subsystem_vendor.unwrap_or("Unknown vendor")
    );

    console.write_line("");

    register_row(
        console,
        "Subsystem device ID",
        id as u64,
    );

    console.write_line(
        names.subsystem.unwrap_or("Unknown subsystem")
    );
}

