use crate::cache::CpuCaches;
use crate::cpu::CpuFeatures;
use crate::cpu_state::CpuState;
use crate::topology::{level_name, CpuTopology};
use crate::virtualisation::{SvmCapabilities, SvmFirmwareState};
use crate::uefi::input::SCAN_ESC;
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{boolean_viewer, decimal_row, page_viewer, register_row};

pub(super) fn cpu_topology(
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

pub(super) fn cpu_caches(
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

pub(super) fn virtualisation(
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

pub(super) fn cpu_registers(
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

pub(super) fn processor_menu(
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

