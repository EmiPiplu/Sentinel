use super::acpi::{acpi_information, fadt_information, madt_information, mcfg_information};
use super::firmware::firmware_information;
use super::memory::memory_information;
use super::pci::export_pci_information;
use super::processor::{cpu_caches, cpu_registers, cpu_topology, virtualisation};
use super::smbios::smbios_information;
use crate::{report, cpu::CpuFeatures};
use crate::uefi::{EfiHandle, EfiSystemTable, EFI_LOAD_ERROR};
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{boolean_viewer, decimal_row, register_row};
use super::handles::export_handle_inventory;
use super::guid_names::GuidNames;
use super::protocol_inventory::export_protocol_inventory;

fn export_hardware_report(
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
    system_table: *mut EfiSystemTable,
    image_handle: EfiHandle,
    names: &GuidNames<'_>,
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
			names,
		)
	});

	section!("UEFI PROTOCOL INVENTORY", |out| {
		export_protocol_inventory(
			out,
			boot_services,
			names,
		)
	});

	section!("UEFI HANDLE INVENTORY", |out| {
		export_handle_inventory(
			out,
			boot_services,
			names,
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

pub(super) fn hardware_report_menu(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    cpu: &CpuFeatures,
    system_table: *mut EfiSystemTable,
    image_handle: EfiHandle,
    names: &GuidNames<'_>,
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
		names,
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

