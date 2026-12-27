use core::cmp::Reverse;
use core::mem::size_of;

use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;

use crate::uefi::{
    BootServices,
    EfiGuid,
    EfiStatus,
    PoolBuffer,
    EFI_LOADER_DATA,
    EFI_LOAD_ERROR,
};

use super::common::{
    decimal_row,
    page_viewer,
    register_row,
};

use super::guid_names::{
    decimal_digits,
    write_bounded,
    write_metadata,
    GuidNames,
};

const MAX_UNIQUE_GUIDS: usize = 4096;

#[repr(C)]
#[derive(Clone, Copy)]
struct Frequency {
    guid: EfiGuid,
    count: usize,
}

struct Inventory<'a> {
    entries: &'a [Frequency],

    handles: usize,
    occurrences: usize,

    failed_queries: usize,
    unreadable_guids: usize,
    omitted_occurrences: usize,
}

fn capture<'a>(
    boot_services: &BootServices,
    storage: &'a mut [Frequency],
) -> Result<Inventory<'a>, EfiStatus> {
    let handles = boot_services.locate_all_handles()?;

    let mut used = 0usize;
    let mut occurrences = 0usize;

    let mut failed_queries = 0usize;
    let mut unreadable_guids = 0usize;
    let mut omitted_occurrences = 0usize;

    for handle_index in 0..handles.len() {
        let Some(handle) = handles.get(handle_index) else {
            failed_queries += 1;
            continue;
        };

        let protocols = match boot_services
            .protocols_per_handle(handle)
        {
            Ok(protocols) => protocols,

            Err(_) => {
                failed_queries += 1;
                continue;
            }
        };

        occurrences += protocols.len();

        for protocol_index in 0..protocols.len() {
            let Some(guid) = protocols.get(protocol_index) else {
                unreadable_guids += 1;
                continue;
            };

            // Have we already encountered this GUID?
            if let Some(entry) = storage[..used]
                .iter_mut()
                .find(|entry| entry.guid == guid)
            {
                entry.count += 1;
                continue;
            }

            // A new GUID requires another inventory entry.
            if used == storage.len() {
                omitted_occurrences += 1;
                continue;
            }

            storage[used] = Frequency {
                guid,
                count: 1,
            };

            used += 1;
        }
    }

    // Highest frequency first.
    // Equal frequencies are sorted by GUID.
    storage[..used].sort_unstable_by_key(|entry| {
        (
            Reverse(entry.count),
            entry.guid.data1,
            entry.guid.data2,
            entry.guid.data3,
            entry.guid.data4,
        )
    });

    Ok(Inventory {
        entries: &storage[..used],

        handles: handles.len(),
        occurrences,

        failed_queries,
        unreadable_guids,
        omitted_occurrences,
    })
}

fn with_inventory(
    boot_services: &BootServices,
    render: impl FnOnce(&Inventory<'_>)
        -> Result<(), EfiStatus>,
) -> Result<(), EfiStatus> {
    let size =
        MAX_UNIQUE_GUIDS * size_of::<Frequency>();

    let mut buffer = unsafe {
        PoolBuffer::new(
            boot_services,
            EFI_LOADER_DATA,
            size,
        )
    }?;

    // PoolBuffer provides zero-initialised storage.
    //
    // Frequency consists entirely of integer fields,
    // so zero is a valid representation.
    //
    // Check that the allocation has suitable alignment
    // and can hold the entire requested inventory.
    let (prefix, storage, suffix) = unsafe {
        buffer.as_mut_slice()
            .align_to_mut::<Frequency>()
    };

    if !prefix.is_empty()
        || !suffix.is_empty()
        || storage.len() != MAX_UNIQUE_GUIDS
    {
        return Err(EFI_LOAD_ERROR);
    }

    let inventory = capture(
        boot_services,
        storage,
    )?;

    render(&inventory)
}

fn render_overview(
    console: &mut Console,
    inventory: &Inventory<'_>,
    names: &GuidNames<'_>,
) {
    let mut resolved_guids = 0usize;
    let mut resolved_occurrences = 0usize;

    let mut unresolved_guids = 0usize;
    let mut unresolved_occurrences = 0usize;

    for entry in inventory.entries {
        if names.protocol(&entry.guid).is_some() {
            resolved_guids += 1;
            resolved_occurrences += entry.count;
        } else {
            unresolved_guids += 1;
            unresolved_occurrences += entry.count;
        }
    }

    names.write_status(console);

    decimal_row(
        console,
        "Handles",
        inventory.handles as u64,
    );

    decimal_row(
        console,
        "Protocol occurrences",
        inventory.occurrences as u64,
    );

    decimal_row(
        console,
        "Unique GUIDs recorded",
        inventory.entries.len() as u64,
    );

    decimal_row(
        console,
        "Resolved GUIDs",
        resolved_guids as u64,
    );

    decimal_row(
        console,
        "Unresolved GUIDs",
        unresolved_guids as u64,
    );

    decimal_row(
        console,
        "Resolved occurrences",
        resolved_occurrences as u64,
    );

    decimal_row(
        console,
        "Unresolved occurrences",
        unresolved_occurrences as u64,
    );

    decimal_row(
        console,
        "Failed handle queries",
        inventory.failed_queries as u64,
    );

    decimal_row(
        console,
        "Unreadable GUIDs",
        inventory.unreadable_guids as u64,
    );

    decimal_row(
        console,
        "Omitted occurrences",
        inventory.omitted_occurrences as u64,
    );

    if inventory.omitted_occurrences != 0 {
        console.write_line(
            "Warning: GUID inventory capacity exceeded."
        );
    }
}

fn render_frequency(
    console: &mut Console,
    frequency: &Frequency,
    names: &GuidNames<'_>,
    columns: usize,
) {
    let entry = names.protocol(&frequency.guid);

    console.write_usize_dec(frequency.count);
    console.write_str("x | ");

    write_bounded(
        console,
        entry.map(|entry| entry.name)
            .unwrap_or("Unknown protocol"),
        columns.saturating_sub(
            decimal_digits(frequency.count) + 5
        ),
    );

    console.write_line("");

    console.write_str("  ");
    console.write_guid(&frequency.guid);
    console.write_line("");

    write_metadata(
        console,
        entry,
        columns,
    );
}

pub(super) fn protocol_inventory_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    names: &GuidNames<'_>,
) -> Result<(), EfiStatus> {
    let (columns, _) = console.dimensions()?;

    let result = with_inventory(
        boot_services,
        |inventory| {
            const ENTRIES_PER_PAGE: usize = 4;

            let page_count = 1
                + inventory.entries.len()
                    .div_ceil(ENTRIES_PER_PAGE);

            page_viewer(
                console,
                keyboard,
                boot_services,
                "=== UEFI PROTOCOL INVENTORY ===",
                page_count,
                |console, page| {
                    if page == 0 {
                        render_overview(
                            console,
                            inventory,
                            names,
                        );

                        return;
                    }

                    let start =
                        (page - 1) * ENTRIES_PER_PAGE;

                    let end =
                        (start + ENTRIES_PER_PAGE)
                            .min(inventory.entries.len());

                    for entry in
                        &inventory.entries[start..end]
                    {
                        render_frequency(
                            console,
                            entry,
                            names,
                            columns,
                        );
                    }
                },
            )
        },
    );

    match result {
        Ok(()) => Ok(()),

        Err(status) => page_viewer(
            console,
            keyboard,
            boot_services,
            "=== UEFI PROTOCOL INVENTORY ===",
            1,
            |console, _| {
                console.write_line(
                    "Protocol inventory unavailable."
                );

                register_row(
                    console,
                    "EFI status",
                    status as u64,
                );
            },
        ),
    }
}

pub(super) fn export_protocol_inventory(
    console: &mut Console,
    boot_services: &BootServices,
    names: &GuidNames<'_>,
) -> Result<(), EfiStatus> {
    let (columns, _) = console.dimensions()?;

    with_inventory(
        boot_services,
        |inventory| {
            render_overview(
                console,
                inventory,
                names,
            );

            console.write_line("");
            console.write_line(
                "GUID frequencies:"
            );
            console.write_line("");

            for entry in inventory.entries {
                render_frequency(
                    console,
                    entry,
                    names,
                    columns,
                );

                console.write_line("");
                console.report_status()?;
            }

            console.report_status()
        },
    )
}