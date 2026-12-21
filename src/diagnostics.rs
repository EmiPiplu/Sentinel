use crate::cpu::CpuFeatures;
use crate::menu::{self, MenuState};
use crate::acpi_diagnostics::{AcpiRoot, AcpiTable};
use crate::acpi_gas::GenericAddress;
use crate::cache::CpuCaches;
use crate::cpu_state::CpuState;
use crate::fadt::Fadt;
use crate::firmware::{table_name, FirmwareInfo};
use crate::madt::{polarity_name, trigger_name, Madt, MadtRecord};
use crate::mcfg::Mcfg;
use crate::memory_diagnostics::{MemorySnapshot, MEMORY_TYPE_COUNT};
use crate::pci_aer::*;
use crate::pci_acs::*;
use crate::report;
use core::fmt::Write as _;

use crate::pci_extended::{
    ExtendedCapability,
    ExtendedCapabilityList,
};
use crate::pcie::*;
use crate::pci::*;
use crate::topology::{level_name, CpuTopology};
use crate::uefi::console::Console;
use crate::uefi::input::*;
use crate::uefi::pci_io::{PciLocation, PCI_IO_PROTOCOL_GUID};
use crate::uefi::EFI_NOT_FOUND;
use crate::uefi::{BootServices, EfiStatus, EFI_UNSUPPORTED};
use crate::uefi::{EfiSystemTable, EFI_LOAD_ERROR};
use crate::virtualisation::{SvmCapabilities, SvmFirmwareState};
use crate::pci_power::*;
use crate::{cpio, initrd};
use crate::pci_ids::{Database, PciNames};
use crate::uefi::EfiHandle;
use crate::pci_capabilities::{
    CapabilityStatus, DecodeError, capability_name,
};
use crate::pci_extended::{
    self,
    ExtendedCapabilityStatus,
    extended_capability_name,
};
use crate::pci_interrupts::*;

use crate::pci_capabilities::{
    Capability,
    CapabilityList,
};
use crate::uefi::memory::memory_type_name;

use crate::smbios::{memory_kind_name, record_name, Smbios, SmbiosRecord};

pub enum MenuAction {
    Boot,
    Exit,
}

fn export_hardware_report(
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
    system_table: *mut EfiSystemTable,
    image_handle: EfiHandle,
) -> Result<ReportSummary, EfiStatus> {

	if !crate::crc32::self_test() {
		return Err(EFI_LOAD_ERROR);
	}

    let (name, mut writer) = report::create_report(
        boot_services,
        image_handle,
    )?;

    let mut output = Console::from_report(&mut writer);

    let mut failed_sections = 0usize;

    output.write_line("SENTINEL HARDWARE REPORT");
    output.write_line("Project Sisyphus");

    output.write_str("Sentinel version: ");
    output.write_line(env!("CARGO_PKG_VERSION"));

    output.write_line("Report format: 1");
    output.write_line("Source: Pre-boot UEFI diagnostics");
    output.write_line("Policy: Shared report");

    macro_rules! section {
        ($title:literal, $render:expr) => {
            export_section(
                &mut output,
                $title,
                &mut failed_sections,
                $render,
            )?;
        };
    }

    section!("CPU IDENTIFICATION", |out| {
        cpu.print_identity(out);
        Ok(())
    });

    section!("CPU FEATURES", |out| {
        let features = cpu.feature_rows();

        boolean_viewer(
            out,
            keyboard,
            boot_services,
            "CPU capabilities",
            features.as_ref(),
        )
    });

    section!("CPU REGISTERS", |out| {
        cpu_registers(
            out,
            keyboard,
            boot_services,
            cpu,
        )
    });

    section!("CPU TOPOLOGY", |out| {
        cpu_topology(
            out,
            keyboard,
            boot_services,
            cpu,
        )
    });

    section!("CPU CACHES", |out| {
        cpu_caches(
            out,
            keyboard,
            boot_services,
            cpu,
        )
    });

    section!("VIRTUALISATION", |out| {
        virtualisation(
            out,
            keyboard,
            boot_services,
            cpu,
        )
    });

    section!("UEFI FIRMWARE", |out| {
        firmware_information(
            out,
            keyboard,
            boot_services,
            system_table,
        )
    });

    section!("MEMORY MAP", |out| {
        memory_information(
            out,
            keyboard,
            boot_services,
        )
    });

    section!("SMBIOS", |out| {
        smbios_information(
            out,
            keyboard,
            boot_services,
            system_table,
        )
    });

    section!("ACPI TABLES", |out| {
        acpi_information(
            out,
            keyboard,
            boot_services,
            system_table,
        )
    });

    section!("INTERRUPT CONTROLLERS", |out| {
        madt_information(
            out,
            keyboard,
            boot_services,
            system_table,
        )
    });

    section!("PCI EXPRESS CONFIGURATION", |out| {
        mcfg_information(
            out,
            keyboard,
            boot_services,
            system_table,
        )
    });

    section!("FIXED ACPI DESCRIPTION", |out| {
        fadt_information(
            out,
            keyboard,
            boot_services,
            system_table,
        )
    });

    section!("PCI DEVICE INVENTORY", |out| {
        export_pci_information(
            out,
            keyboard,
            boot_services,
            image_handle,
        )
    });

    output.write_line("");
    output.write_line("================================");
    output.write_line("REPORT SUMMARY");
    output.write_line("================================");

    decimal_row(
        &mut output,
        "Failed sections",
        failed_sections as u64,
    );

    output.write_line("END OF SENTINEL REPORT");

    output.report_status()?;

    // Release the mutable borrow of the writer.
    drop(output);

    let digest = writer.finish()?;

	report::verify_report(
		boot_services,
		image_handle,
		&name,
		&digest,
	)?;

	Ok(ReportSummary {
		name,
		bytes_written: digest.bytes_written,
		crc32: digest.crc32,
		failed_sections,
	})
}

fn hardware_report_menu(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
    system_table: *mut EfiSystemTable,
    image_handle: EfiHandle,
) -> Result<(), EfiStatus> {
    console.clear();

    console.write_line("=== HARDWARE REPORT ===");
    console.write_line("");
    console.write_line("Generating report...");
    console.write_line("");

    match export_hardware_report(
        keyboard,
        boot_services,
        cpu,
        system_table,
        image_handle,
    ) {
        Ok(summary) => {
            console.write_line("Report saved successfully.");
            console.write_line("");

            console.write_str("Filename: ");

            console.write_line(
                core::str::from_utf8(&summary.name)
                    .unwrap_or("Unknown")
            );

            decimal_row(
                console,
                "Bytes written",
                summary.bytes_written as u64,
            );

            decimal_row(
                console,
                "Failed sections",
                summary.failed_sections as u64,
            );

			console.write_str("CRC32: 0x");

			console.write_hex_fixed(
				summary.crc32 as u64,
				8,
			);

			console.write_line("");

			console.write_line("Readback verification: PASSED");
        }

        Err(status) => {
			console.write_line(
				"Report export or verification FAILED."
			);
            register_row(
                console,
                "EFI status",
                status as u64,
            );

            console.write_line(
                "An incomplete report file may remain."
            );
        }
    }

    console.write_line("");
    console.write_line("[Press any key to return]");

    keyboard.read_key(boot_services)?;

    Ok(())
}

struct ReportSummary {
    name: report::ReportName,
    bytes_written: usize,
    crc32: u32,
    failed_sections: usize,
}

fn export_section<F>(
    console: &mut Console,
    title: &str,
    failed_sections: &mut usize,
    render: F,
) -> Result<(), EfiStatus>
where
    F: FnOnce(&mut Console) -> Result<(), EfiStatus>,
{
    console.write_line("");
    console.write_line("================================");
    console.write_line(title);
    console.write_line("================================");

    console.report_status()?;

    let result = render(console);

    // A file error must abort the report.
    console.report_status()?;

    // A hardware discovery error need not.
    if let Err(status) = result {
        *failed_sections += 1;

        console.write_line("Section unavailable.");

        register_row(
            console,
            "EFI status",
            status as u64,
        );
    }

    console.report_status()
}

fn export_pci_information(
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

fn pci_aer_information(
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

fn pci_acs_information(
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

fn render_extended_status(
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

fn pci_extended_information(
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

fn render_power_management(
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

fn render_pme(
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

fn pci_power_information(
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

fn render_pcie_device(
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

fn render_pcie_link(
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

fn render_pcie_link2(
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

fn pci_express_information(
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

fn render_msi(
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

fn render_msix(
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
fn render_interrupt_capability(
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

fn pci_information(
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

fn render_gas(console: &mut Console, gas: &GenericAddress) {
    console.write_str("Address space: ");
    console.write_line(gas.address_space_name());

    register_row(console, "Address", gas.address);

    decimal_row(console, "Register bit width", gas.bit_width as u64);

    decimal_row(console, "Register bit offset", gas.bit_offset as u64);

    console.write_str("Access size: ");
    console.write_line(gas.access_size_name());
}

fn fadt_information(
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

fn mcfg_information(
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

fn boolean_row(console: &mut Console, name: &str, value: bool) {
    console.write_str(name);
    console.write_str(": ");

    console.write_line(if value { "YES" } else { "NO" });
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

fn madt_information(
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

fn acpi_information(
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

fn smbios_string_row(console: &mut Console, name: &str, value: Option<&str>) {
    console.write_str(name);
    console.write_str(": ");

    let Some(value) = value else {
        console.write_line("Not reported");
        return;
    };

    let mut buffer = [0u8; 40];
    let mut length = 0;

    for byte in value.bytes().take(buffer.len()) {
        buffer[length] = if (0x20..=0x7E).contains(&byte) {
            byte
        } else {
            b'?'
        };

        length += 1;
    }

    console.write_str(core::str::from_utf8(&buffer[..length]).unwrap_or(""));

    if value.len() > length {
        console.write_str("...");
    }

    console.write_line("");
}

fn smbios_number_row(console: &mut Console, name: &str, value: Option<u64>) {
    match value {
        Some(value) => {
            decimal_row(console, name, value);
        }

        None => {
            console.write_str(name);
            console.write_line(": Not reported");
        }
    }
}

fn render_smbios_record(console: &mut Console, record: &SmbiosRecord<'_>) {
    console.write_line(record_name(record.kind));

    decimal_row(console, "Structure type", record.kind as u64);

    register_row(console, "Handle", record.handle as u64);

    decimal_row(console, "Formatted length", record.formatted.len() as u64);

    console.write_line("");

    match record.kind {
        0 => {
            smbios_string_row(console, "Vendor", record.string(4));

            smbios_string_row(console, "Version", record.string(5));

            smbios_string_row(console, "Release date", record.string(8));
        }

        1 => {
            smbios_string_row(console, "Manufacturer", record.string(4));

            smbios_string_row(console, "Product", record.string(5));

            smbios_string_row(console, "Version", record.string(6));

            smbios_string_row(console, "SKU", record.string(0x19));

            smbios_string_row(console, "Family", record.string(0x1A));
        }

        2 => {
            smbios_string_row(console, "Manufacturer", record.string(4));

            smbios_string_row(console, "Product", record.string(5));

            smbios_string_row(console, "Version", record.string(6));

            smbios_string_row(console, "Location", record.string(0x0A));
        }

        3 => {
            smbios_string_row(console, "Manufacturer", record.string(4));

            smbios_number_row(
                console,
                "Chassis type",
                record.byte(5).map(|v| (v & 0x7F) as u64),
            );

            smbios_string_row(console, "Version", record.string(6));
        }

        4 => {
            smbios_string_row(console, "Socket", record.string(4));

            smbios_string_row(console, "Manufacturer", record.string(7));

            smbios_string_row(console, "Processor", record.string(0x10));

            smbios_number_row(
                console,
                "Max speed (MHz)",
                record.word(0x14).filter(|&v| v != 0).map(u64::from),
            );

            smbios_number_row(
                console,
                "Current speed (MHz)",
                record.word(0x16).filter(|&v| v != 0).map(u64::from),
            );
        }

        17 => {
            smbios_string_row(console, "Device", record.string(0x10));

            smbios_string_row(console, "Bank", record.string(0x11));

            smbios_string_row(console, "Manufacturer", record.string(0x17));

            smbios_string_row(console, "Part number", record.string(0x1A));

            console.write_str("Memory type: ");

            console.write_line(memory_kind_name(record.byte(0x12).unwrap_or(0)));

            smbios_number_row(console, "Capacity (KiB)", record.memory_size_kib());

            smbios_number_row(
                console,
                "Speed (MT/s)",
                record.memory_speed(false).map(u64::from),
            );

            smbios_number_row(
                console,
                "Configured speed (MT/s)",
                record.memory_speed(true).map(u64::from),
            );
        }

        127 => {
            console.write_line("End of SMBIOS table.");
        }

        _ => {
            console.write_line("Decoder not implemented.");
        }
    }
}

fn smbios_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
) -> Result<(), EfiStatus> {
    let firmware = unsafe { FirmwareInfo::capture(system_table) }.ok_or(EFI_LOAD_ERROR)?;

    let memory = MemorySnapshot::capture(boot_services)?;

    let smbios = unsafe { Smbios::discover(&firmware, &memory) };

    let Some(smbios) = smbios else {
        return page_viewer(
            console,
            keyboard,
            boot_services,
            "=== SMBIOS ===",
            1,
            |console, _| {
                console.write_line("No supported, valid SMBIOS table found.");
            },
        );
    };

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== SMBIOS INFORMATION ===",
        smbios.structure_count + 1,
        |console, page| {
            if page == 0 {
                console.write_str("SMBIOS version: ");
                console.write_u64_dec(smbios.major as u64);
                console.write_str(".");
                console.write_u64_dec(smbios.minor as u64);
                console.write_line("");

                console.write_str("Entry point: ");

                console.write_line(if smbios.entry_point_64 {
                    "64-bit"
                } else {
                    "32-bit"
                });

                register_row(console, "Structure table", smbios.address);

                decimal_row(console, "Reported size", smbios.reported_size as u64);

                decimal_row(console, "Used bytes", smbios.used_size() as u64);

                decimal_row(console, "Structures", smbios.structure_count as u64);

                console.write_line("");
                console.write_line("Entry point checksum: VALID");
                console.write_line("Record boundaries: VALID");

                return;
            }

            if let Some(record) = smbios.record(page - 1) {
                render_smbios_record(console, &record);
            }
        },
    )
}

fn firmware_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    system_table: *mut EfiSystemTable,
) -> Result<(), EfiStatus> {
    let firmware = unsafe { FirmwareInfo::capture(system_table) }.ok_or(EFI_LOAD_ERROR)?;

    const TABLES_PER_PAGE: usize = 3;

    let page_count = 1 + firmware.table_count.div_ceil(TABLES_PER_PAGE);

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== FIRMWARE INFORMATION ===",
        page_count,
        |console, page| {
            if page == 0 {
                console.write_str("Firmware vendor: ");
                console.write_line(firmware.vendor_name());

                register_row(console, "Firmware revision", firmware.revision as u64);

                console.write_str("UEFI version: ");

                print_uefi_revision(console, firmware.uefi_revision);

                register_row(
                    console,
                    "UEFI revision (raw)",
                    firmware.uefi_revision as u64,
                );

                console.write_line("");

                register_row(console, "System table", firmware.system_table_address);

                register_row(console, "Boot services", firmware.boot_services_address);

                register_row(
                    console,
                    "Runtime services",
                    firmware.runtime_services_address,
                );

                console.write_line("");

                decimal_row(
                    console,
                    "Reported configuration tables",
                    firmware.reported_table_count as u64,
                );

                decimal_row(
                    console,
                    "Captured configuration tables",
                    firmware.table_count as u64,
                );

                if firmware.reported_table_count != firmware.table_count {
                    console.write_line("Warning: Table snapshot incomplete.");
                }

                return;
            }

            let start = (page - 1) * TABLES_PER_PAGE;

            let end = (start + TABLES_PER_PAGE).min(firmware.table_count);

            for index in start..end {
                if let Some(entry) = &firmware.tables[index] {
                    console.write_str("Table ");
                    console.write_usize_dec(index);
                    console.write_str(": ");

                    console.write_line(table_name(&entry.guid));

                    console.write_str("GUID: ");
                    console.write_guid(&entry.guid);
                    console.write_line("");

                    register_row(console, "Address", entry.address);

                    console.write_line("");
                }
            }
        },
    )
}

fn print_uefi_revision(console: &mut Console, revision: u32) {
    let major = revision >> 16;
    let minor = revision & 0xFFFF;

    console.write_u64_dec(major as u64);
    console.write_str(".");

    console.write_u64_dec((minor / 10) as u64);

    if minor % 10 != 0 {
        console.write_str(".");
        console.write_u64_dec((minor % 10) as u64);
    }

    console.write_line("");
}

fn cpu_topology(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
) -> Result<(), EfiStatus> {
    let topology = CpuTopology::detect(cpu);

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== CPU TOPOLOGY ===",
        topology.level_count + 1,
        |console, page| {
            if page == 0 {
                register_row(console, "Initial APIC ID", topology.initial_apic_id as u64);

                if let Some(count) = topology.legacy_logical_count {
                    decimal_row(console, "Legacy logical ID count", count as u64);
                }

                if let Some(source) = topology.source {
                    register_row(console, "Topology CPUID leaf", source as u64);
                } else {
                    console.write_line("Extended topology unavailable.");
                }

                decimal_row(console, "Topology levels", topology.level_count as u64);

                if let Some(id) = topology.amd_extended_apic_id {
                    register_row(console, "AMD extended APIC ID", id as u64);
                }

                if let Some(value) = topology.amd_core_register {
                    register_row(console, "AMD core register", value as u64);
                }

                if let Some(value) = topology.amd_node_register {
                    register_row(console, "AMD node register", value as u64);
                }

                return;
            }

            let level = &topology.levels[page - 1];

            console.write_str("Domain: ");
            console.write_line(level_name(topology.source.unwrap_or(0), level.level_type));

            decimal_row(console, "Level type", level.level_type as u64);

            decimal_row(
                console,
                "Reported logical processors",
                level.logical_processors as u64,
            );

            decimal_row(console, "APIC ID shift", level.shift as u64);

            register_row(console, "Extended APIC ID", level.apic_id as u64);

            register_row(
                console,
                "Enclosing domain ID",
                (level.apic_id >> level.shift) as u64,
            );
        },
    )
}

fn legacy_cache_row(console: &mut Console, name: &str, size_kib: u64, line_size: u64) {
    console.write_str(name);
    console.write_str(": ");

    if size_kib == 0 {
        console.write_line("Not reported");
        return;
    }

    console.write_u64_dec(size_kib);
    console.write_str(" KiB, line size ");
    console.write_u64_dec(line_size);
    console.write_line(" bytes");
}

fn cpu_caches(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
) -> Result<(), EfiStatus> {
    let caches = CpuCaches::detect(cpu);

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== CPU CACHES ===",
        caches.count + 1,
        |console, page| {
            if page == 0 {
                if let Some(source) = caches.source {
                    register_row(console, "Cache CPUID leaf", source as u64);

                    decimal_row(console, "Cache entries", caches.count as u64);
                } else {
                    console.write_line("Deterministic caches unavailable.");
                }

                console.write_line("");

                if let Some((data, instruction)) = caches.legacy_l1 {
                    console.write_line("Legacy cache information:");

                    legacy_cache_row(
                        console,
                        "L1 Data",
                        (data >> 24) as u64,
                        (data & 0xFF) as u64,
                    );

                    legacy_cache_row(
                        console,
                        "L1 Instruction",
                        (instruction >> 24) as u64,
                        (instruction & 0xFF) as u64,
                    );
                }

                if let Some((l2, l3)) = caches.legacy_l2_l3 {
                    legacy_cache_row(console, "L2", (l2 >> 16) as u64, (l2 & 0xFF) as u64);

                    legacy_cache_row(
                        console,
                        "L3 (reported minimum)",
                        ((l3 >> 18) as u64) * 512,
                        (l3 & 0xFF) as u64,
                    );
                }

                return;
            }

            let cache = &caches.entries[page - 1];

            decimal_row(console, "Cache level", cache.level as u64);

            console.write_str("Type: ");
            console.write_line(cache.kind_name());

            if let Some(size) = cache.size_bytes {
                decimal_row(console, "Capacity (bytes)", size);

                decimal_row(console, "Capacity (KiB)", size / 1024);
            } else {
                console.write_line("Capacity: Invalid / overflow");
            }

            decimal_row(console, "Cache line size", cache.line_size);

            decimal_row(console, "Associativity", cache.ways);

            decimal_row(console, "Partitions", cache.partitions);

            decimal_row(console, "Sets", cache.sets);

            decimal_row(console, "Max sharing IDs", cache.sharing_ids as u64);
        },
    )
}

fn virtualisation(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
) -> Result<(), EfiStatus> {
    let svm = SvmCapabilities::detect(cpu);
    let firmware = SvmFirmwareState::detect(cpu);
    let state = CpuState::capture(cpu);

    console.clear();
    console.write_line("=== VIRTUALISATION ===");
    console.write_line("");

    console.write_str("AMD SVM: ");
    console.write_line(if cpu.svm { "YES" } else { "NO" });

    console.write_str("Intel VMX: ");
    console.write_line(if cpu.vmx { "YES" } else { "NO" });

    console.write_str("Hypervisor present: ");
    console.write_line(if cpu.hypervisor { "YES" } else { "NO" });

    console.write_str("SVM enabled: ");
    console.write_line(if state.efer & (1 << 12) != 0 {
        "YES"
    } else {
        "NO"
    });

    console.write_line("");

    if let Some(svm) = &svm {
        register_row(console, "SVM revision", svm.revision as u64);

        console.write_str("Available ASIDs: ");
        console.write_u64_dec(svm.asid_count as u64);
        console.write_line("");

        register_row(console, "SVM feature flags", svm.flags as u64);
    }

    console.write_line("");

    match firmware {
        Some(firmware) => {
            register_row(console, "VM_CR", firmware.vm_cr);

            console.write_str("SVM configuration locked: ");
            console.write_line(if firmware.locked { "YES" } else { "NO" });

            console.write_str("SVM disabled by VM_CR: ");
            console.write_line(if firmware.disabled { "YES" } else { "NO" });
        }

        None => {
            console.write_line("VM_CR: Not probed");
        }
    }

    console.write_line("");

	if console.is_report() {
		if let Some(svm) = &svm {
			let entries = svm.feature_rows();

			return boolean_viewer(
				console,
				keyboard,
				boot_services,
				"=== SVM CAPABILITIES ===",
				entries.as_ref(),
			);
		}

		return console.report_status();
	}

    if svm.is_some() {
        console.write_line("[ENTER] SVM capabilities");
    }

    console.write_line("[ESC] Return to menu");

    loop {
        let key = keyboard.read_key(boot_services)?;

        if key.scan_code == SCAN_ESC {
            return Ok(());
        }

        if key.unicode_char == 0x0D {
            if let Some(svm) = &svm {
                let entries = svm.feature_rows();

                return boolean_viewer(
                    console,
                    keyboard,
                    boot_services,
                    "=== SVM CAPABILITIES ===",
                    entries.as_ref(),
                );
            }
        }
    }
}

fn register_row(console: &mut Console, name: &str, value: u64) {
    console.write_str(name);
    console.write_str(": ");
    console.write_u64_hex(value);
    console.write_line("");
}
fn cpu_registers(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
) -> Result<(), EfiStatus> {
    let state = CpuState::capture(cpu);

    console.clear();
    console.write_line("=== CPU REGISTERS ===");
    console.write_line("");

    register_row(console, "CR0 ", state.cr0);
    register_row(console, "CR3 ", state.cr3);
    register_row(console, "CR4 ", state.cr4);
    register_row(console, "EFER", state.efer);

    match state.xcr0 {
        Some(value) => {
            register_row(console, "XCR0", value);
        }

        None => {
            console.write_line("XCR0: Unavailable");
        }
    }

    console.write_line("");

    console.write_line(if state.cr4 & (1 << 12) != 0 {
        "Paging mode: 5-level"
    } else {
        "Paging mode: 4-level"
    });

	if console.is_report() {
		let entries = state.configuration_rows();

		return boolean_viewer(
			console,
			keyboard,
			boot_services,
			"=== CPU CONFIGURATION ===",
			entries.as_ref(),
		);
	}

    console.write_line("");
    console.write_line("[ENTER] Decoded configuration");
    console.write_line("[ESC] Return to menu");

    loop {
        let key = keyboard.read_key(boot_services)?;

        if key.scan_code == SCAN_ESC {
            return Ok(());
        }

        if key.unicode_char == 0x0D {
            let entries = state.configuration_rows();

            return boolean_viewer(
                console,
                keyboard,
                boot_services,
                "=== CPU CONFIGURATION ===",
                entries.as_ref(),
            );
        }
    }
}

fn cpu_identity(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
) -> Result<(), EfiStatus> {
    console.clear();

    cpu.print_identity(console);

    console.write_line("");
    console.write_line("[ESC] Return to menu");

    loop {
        let key = keyboard.read_key(boot_services)?;

        if key.scan_code == SCAN_ESC {
            return Ok(());
        }
    }
}

fn boolean_viewer(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    title: &str,
    entries: &[(&str, bool)],
) -> Result<(), EfiStatus> {

	if console.is_report() {
		console.write_line("");
		console.write_line(title);
		console.write_line("");

		for &(name, value) in entries {
			boolean_row(console, name, value);
		}

		return console.report_status();
	}

    let (_, rows) = console.dimensions()?;

    if rows < 8 {
        return Err(EFI_UNSUPPORTED);
    }

    let page_size = rows - 6;

    let page_count = entries.len().div_ceil(page_size).max(1);

    let mut page = 0usize;

    loop {
        console.clear();

        console.write_line(title);

        console.write_str("Page ");
        console.write_usize_dec(page + 1);
        console.write_str(" / ");
        console.write_usize_dec(page_count);
        console.write_line("");

        console.write_line("");

        let start = page * page_size;
        let end = (start + page_size).min(entries.len());

        for &(name, supported) in &entries[start..end] {
            console.write_str(name);
            console.write_str(": ");

            console.write_line(if supported { "YES" } else { "NO" });
        }

        console.write_line("");
        console.write_line("[LEFT/RIGHT] Page   [ESC] Back");

        // Remain on this screen until a useful key arrives.
        loop {
            let key = keyboard.read_key(boot_services)?;

            match key.scan_code {
                SCAN_LEFT | SCAN_PAGE_UP if page > 0 => {
                    page -= 1;
                    break;
                }

                SCAN_RIGHT | SCAN_PAGE_DOWN if page + 1 < page_count => {
                    page += 1;
                    break;
                }

                SCAN_ESC => return Ok(()),

                _ => {}
            }
        }
    }
}

fn page_viewer<F>(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    title: &str,
    page_count: usize,
    mut render: F,
) -> Result<(), EfiStatus>
where
    F: FnMut(&mut Console, usize),
{
    let page_count = page_count.max(1);
    let mut page = 0usize;

	if console.is_report() {
		let page_count = page_count.max(1);

		console.write_line("");
		console.write_line(title);

		for page in 0..page_count {
			console.write_line("");

			console.write_str("Page ");
			console.write_usize_dec(page + 1);
			console.write_str(" / ");
			console.write_usize_dec(page_count);
			console.write_line("");

			console.write_line("");

			render(console, page);

			console.report_status()?;
		}

		return Ok(());
	}

    loop {
        console.clear();
        console.write_line(title);

        console.write_str("Page ");
        console.write_usize_dec(page + 1);
        console.write_str(" / ");
        console.write_usize_dec(page_count);
        console.write_line("");

        console.write_line("");

        render(console, page);

        console.write_line("");
        console.write_line("[LEFT/RIGHT] Page   [ESC] Back");

        loop {
            let key = keyboard.read_key(boot_services)?;

            match key.scan_code {
                SCAN_LEFT | SCAN_PAGE_UP if page > 0 => {
                    page -= 1;
                    break;
                }

                SCAN_RIGHT | SCAN_PAGE_DOWN if page + 1 < page_count => {
                    page += 1;
                    break;
                }

                SCAN_ESC => return Ok(()),

                _ => {}
            }
        }
    }
}

fn decimal_row(console: &mut Console, name: &str, value: u64) {
    console.write_str(name);
    console.write_str(": ");
    console.write_u64_dec(value);
    console.write_line("");
}

fn memory_size_row(console: &mut Console, name: &str, pages: u64) {
    console.write_str(name);
    console.write_str(": ");

    let mib = pages / 256;
    let remaining_kib = (pages % 256) * 4;

    console.write_u64_dec(mib);
    console.write_str(" MiB");

    if remaining_kib != 0 {
        console.write_str(" + ");
        console.write_u64_dec(remaining_kib);
        console.write_str(" KiB");
    }

    console.write_line("");
}

fn memory_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
) -> Result<(), EfiStatus> {
    let snapshot = MemorySnapshot::capture(boot_services)?;

    const REGIONS_PER_PAGE: usize = 2;
    const SUMMARY_PAGES: usize = 3;

    let page_count = SUMMARY_PAGES + snapshot.descriptor_count().div_ceil(REGIONS_PER_PAGE);

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== UEFI MEMORY MAP ===",
        page_count,
        |console, page| {
            if page == 0 {
                decimal_row(console, "Descriptors", snapshot.descriptor_count() as u64);

                decimal_row(
                    console,
                    "Descriptor size",
                    snapshot.descriptor_size() as u64,
                );

                decimal_row(
                    console,
                    "Descriptor version",
                    snapshot.descriptor_version() as u64,
                );

                decimal_row(console, "Map size (bytes)", snapshot.map_size() as u64);

                register_row(console, "Snapshot map key", snapshot.map_key() as u64);

                console.write_line("");

                memory_size_row(console, "Total described space", snapshot.total_pages);

                memory_size_row(console, "Conventional memory", snapshot.type_pages[7]);

                memory_size_row(console, "Boot services code", snapshot.type_pages[3]);

                memory_size_row(console, "Boot services data", snapshot.type_pages[4]);

                register_row(
                    console,
                    "Highest address (exclusive)",
                    snapshot.highest_address,
                );

                console.write_line("");
                console.write_line("Totals include non-RAM regions.");

                return;
            }

            if page < SUMMARY_PAGES {
                console.write_line("Memory usage by type:");

                console.write_line("");

                let start = (page - 1) * 9;

                let end = (start + 9).min(MEMORY_TYPE_COUNT + 1);

                for index in start..end {
                    memory_size_row(
                        console,
                        memory_type_name(index as u32),
                        snapshot.type_pages[index],
                    );
                }

                return;
            }

            let start = (page - SUMMARY_PAGES) * REGIONS_PER_PAGE;

            let end = (start + REGIONS_PER_PAGE).min(snapshot.descriptor_count());

            for index in start..end {
                if let Some(descriptor) = snapshot.descriptor(index) {
                    console.write_str("Region ");
                    console.write_usize_dec(index);
                    console.write_str(": ");

                    console.write_line(memory_type_name(descriptor.memory_type));

                    decimal_row(console, "Type ID", descriptor.memory_type as u64);

                    register_row(console, "Physical start", descriptor.physical_start);

                    register_row(
                        console,
                        "Physical end (exclusive)",
                        descriptor.physical_start + descriptor.number_of_pages * 4096,
                    );

                    memory_size_row(console, "Size", descriptor.number_of_pages);

                    register_row(console, "Attributes", descriptor.attribute);

                    console.write_line("");
                }
            }
        },
    )
}

fn acpi_menu(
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

fn processor_menu(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
) -> Result<(), EfiStatus> {
    loop {
        console.clear();

        console.write_line("=== PROCESSOR DIAGNOSTICS ===");

        console.write_line("");

        console.write_line("[1] CPU identification");
        console.write_line("[2] CPU capabilities");
        console.write_line("[3] CPU registers");
        console.write_line("[4] Virtualisation");
        console.write_line("[5] CPU topology");
        console.write_line("[6] CPU caches");

        console.write_line("");
        console.write_line("[ESC] Main menu");

        let key = keyboard.read_key(boot_services)?;

        if key.scan_code == SCAN_ESC {
            return Ok(());
        }

        match key.unicode_char {
            0x31 => cpu_identity(console, keyboard, boot_services, cpu)?,

            0x32 => {
                let features = cpu.feature_rows();

                boolean_viewer(
                    console,
                    keyboard,
                    boot_services,
                    "=== CPU CAPABILITIES ===",
                    features.as_ref(),
                )?;
            }

            0x33 => cpu_registers(console, keyboard, boot_services, cpu)?,

            0x34 => virtualisation(console, keyboard, boot_services, cpu)?,

            0x35 => cpu_topology(console, keyboard, boot_services, cpu)?,

            0x36 => cpu_caches(console, keyboard, boot_services, cpu)?,

            _ => {}
        }
    }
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

            0x32 => processor_menu(console, keyboard, boot_services, cpu)?,

            0x33 => firmware_information(console, keyboard, boot_services, system_table)?,

            0x34 => memory_information(console, keyboard, boot_services)?,

            0x35 => smbios_information(console, keyboard, boot_services, system_table)?,

            0x36 => acpi_menu(console, keyboard, boot_services, system_table)?,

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
			)?,

            _ => {}
        }
    }
}
