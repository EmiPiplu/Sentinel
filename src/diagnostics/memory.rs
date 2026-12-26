use crate::memory_diagnostics::{MemorySnapshot, MEMORY_TYPE_COUNT};
use crate::uefi::memory::memory_type_name;
use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::{BootServices, EfiStatus};
use crate::diagnostics::common::{decimal_row, page_viewer, register_row};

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

pub(super) fn memory_information(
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

