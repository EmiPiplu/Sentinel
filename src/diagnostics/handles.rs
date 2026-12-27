use crate::menu::{self, MenuState};

use crate::uefi::console::Console;
use crate::uefi::input::Keyboard;
use crate::uefi::protocols::KNOWN_PROTOCOLS;

use crate::uefi::{
    BootServices,
    EfiHandle,
    EfiStatus,
    ProtocolBuffer,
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

fn preferred_protocol<'a>(
    protocols: &ProtocolBuffer<'_>,
    names: &GuidNames<'a>,
) -> &'a str {
    // Preserve the preferred ordering of Sentinel's
    // built-in protocol names.
    for &(guid, name) in KNOWN_PROTOCOLS {
        if protocols.contains(&guid) {
            return name;
        }
    }

    // Otherwise, find a recognisable GUID in the database.
    for index in 0..protocols.len() {
        let Some(guid) = protocols.get(index) else {
            continue;
        };

        if let Some(entry) = names.protocol(&guid) {
            return entry.name;
        }
    }

    if protocols.is_empty() {
        "No protocols"
    } else {
        "Unknown protocols"
    }
}

fn render_protocol(
    console: &mut Console,
    protocols: &ProtocolBuffer<'_>,
    index: usize,
    names: &GuidNames<'_>,
    columns: usize,
) {
    let Some(guid) = protocols.get(index) else {
        console.write_line("Unavailable protocol GUID");
        console.write_line("");
        console.write_line("");
        return;
    };

    let entry = names.protocol(&guid);

    console.write_usize_dec(index);
    console.write_str(": ");

    write_bounded(
        console,
        entry.map(|entry| entry.name)
            .unwrap_or("Unknown protocol"),
        columns.saturating_sub(
            decimal_digits(index) + 3
        ),
    );

    console.write_line("");

    console.write_str("  ");
    console.write_guid(&guid);
    console.write_line("");

    write_metadata(console, entry, columns);
}

fn render_handle_summary(
    console: &mut Console,
    boot_services: &BootServices,
    handle: EfiHandle,
    index: usize,
    names: &GuidNames<'_>,
    columns: usize,
) {
    console.write_str("Handle ");
    console.write_usize_dec(index);
    console.write_str(" | ");

    match boot_services.protocols_per_handle(handle) {
        Ok(protocols) => {
            let reserved =
                4
                + 7
                + decimal_digits(index)
                + 3
                + 3
                + decimal_digits(protocols.len())
                + 10
                + 1;

            write_bounded(
                console,
                preferred_protocol(&protocols, names),
                columns.saturating_sub(reserved),
            );

            console.write_str(" | ");
            console.write_usize_dec(protocols.len());
            console.write_str(" protocols");
        }

        Err(_) => {
            console.write_str("Protocol query failed");
        }
    }
}

fn handle_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    handle: EfiHandle,
    index: usize,
    names: &GuidNames<'_>,
) -> Result<(), EfiStatus> {
    let (columns, _) = console.dimensions()?;

    let protocols = match boot_services
        .protocols_per_handle(handle)
    {
        Ok(protocols) => protocols,

        Err(status) => {
            return page_viewer(
                console,
                keyboard,
                boot_services,
                "=== UEFI HANDLE ===",
                1,
                |console, _| {
                    decimal_row(
                        console,
                        "Handle index",
                        index as u64,
                    );

                    console.write_line(
                        "Protocol discovery failed."
                    );

                    register_row(
                        console,
                        "EFI status",
                        status as u64,
                    );
                },
            );
        }
    };

    // Each protocol now occupies three rows:
    // name, GUID, classification/source.
    const PROTOCOLS_PER_PAGE: usize = 3;

    let page_count = protocols
        .len()
        .div_ceil(PROTOCOLS_PER_PAGE)
        .max(1);

    page_viewer(
        console,
        keyboard,
        boot_services,
        "=== UEFI HANDLE ===",
        page_count,
        |console, page| {
            decimal_row(
                console,
                "Handle index",
                index as u64,
            );

            decimal_row(
                console,
                "Protocols",
                protocols.len() as u64,
            );

            console.write_line("");

            if protocols.is_empty() {
                console.write_line(
                    "No protocols available."
                );
                return;
            }

            let start = page * PROTOCOLS_PER_PAGE;

            let end = (start + PROTOCOLS_PER_PAGE)
                .min(protocols.len());

            for protocol_index in start..end {
                render_protocol(
                    console,
                    &protocols,
                    protocol_index,
                    names,
                    columns,
                );
            }
        },
    )
}

pub(super) fn handles_information(
    console: &mut Console,
    keyboard: &Keyboard,
    boot_services: &BootServices,
    names: &GuidNames<'_>,
) -> Result<(), EfiStatus> {
    let (columns, _) = console.dimensions()?;

    let handles = match boot_services.locate_all_handles() {
        Ok(handles) => handles,

        Err(status) => {
            return page_viewer(
                console,
                keyboard,
                boot_services,
                "=== UEFI HANDLES ===",
                1,
                |console, _| {
                    console.write_line(
                        "Handle enumeration failed."
                    );

                    register_row(
                        console,
                        "EFI status",
                        status as u64,
                    );
                },
            );
        }
    };

    let mut state = MenuState::new();

    loop {
        let selection = menu::select(
            console,
            keyboard,
            boot_services,
            "=== UEFI HANDLES ===",
            handles.len(),
            &mut state,

            |console| {
                decimal_row(
                    console,
                    "Handles",
                    handles.len() as u64,
                );

                names.write_status(console);
            },

            |console, index| {
                match handles.get(index) {
                    Some(handle) => {
                        render_handle_summary(
                            console,
                            boot_services,
                            handle,
                            index,
                            names,
                            columns,
                        );
                    }

                    None => {
                        console.write_str("Invalid handle");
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

        handle_information(
            console,
            keyboard,
            boot_services,
            handle,
            index,
            names,
        )?;
    }
}

pub(super) fn export_handle_inventory(
    console: &mut Console,
    boot_services: &BootServices,
    names: &GuidNames<'_>,
) -> Result<(), EfiStatus> {
    let (columns, _) = console.dimensions()?;
    let handles = boot_services.locate_all_handles()?;

    decimal_row(
        console,
        "Handles",
        handles.len() as u64,
    );

    names.write_status(console);

    let mut failed_queries = 0usize;

    for index in 0..handles.len() {
        console.write_line("");
        console.write_line(
            "--------------------------------"
        );

        decimal_row(
            console,
            "Handle index",
            index as u64,
        );

        let Some(handle) = handles.get(index) else {
            console.write_line("Invalid handle");
            failed_queries += 1;
            console.report_status()?;
            continue;
        };

        match boot_services.protocols_per_handle(handle) {
            Ok(protocols) => {
                decimal_row(
                    console,
                    "Protocols",
                    protocols.len() as u64,
                );

                console.write_line("");

                for protocol_index in 0..protocols.len() {
                    render_protocol(
                        console,
                        &protocols,
                        protocol_index,
                        names,
                        columns,
                    );
                }
            }

            Err(status) => {
                failed_queries += 1;

                console.write_line(
                    "Protocol query failed"
                );

                register_row(
                    console,
                    "EFI status",
                    status as u64,
                );
            }
        }

        console.report_status()?;
    }

    console.write_line("");

    decimal_row(
        console,
        "Failed handle queries",
        failed_queries as u64,
    );

    console.report_status()
}