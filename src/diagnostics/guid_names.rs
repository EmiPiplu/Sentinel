use crate::firmware::table_name;
use crate::uefi::console::Console;
use crate::uefi::protocols::protocol_name;
use crate::uefi::EfiGuid;
use crate::uefi_ids::{self, Database, Entry};

pub(super) struct GuidNames<'a> {
    database: Option<Database<'a>>,
    status: &'static str,
}

impl<'a> GuidNames<'a> {
    pub(super) fn new(
        archive: Option<&'a [u8]>,
    ) -> Self {
        if !uefi_ids::self_test() {
            return Self {
                database: None,
                status: "SELF-TEST FAILED",
            };
        }

        let Some(archive) = archive else {
            return Self {
                database: None,
                status: "INITRD UNAVAILABLE",
            };
        };

        match Database::from_archive(archive) {
            Some(database) => Self {
                database: Some(database),
                status: "LOADED",
            },

            None => Self {
                database: None,
                status: "MISSING OR INVALID",
            },
        }
    }

    pub(super) fn protocol(
        &self,
        guid: &EfiGuid,
    ) -> Option<Entry<'a>> {
        if let Some(name) = protocol_name(guid) {
            return Some(Entry {
                kind: "protocol",
                name,
                source: "Sentinel",
            });
        }

        self.database.as_ref()?.lookup(guid)
    }

    pub(super) fn configuration_table(
        &self,
        guid: &EfiGuid,
    ) -> Option<Entry<'a>> {
        if let Some(name) = table_name(guid) {
            return Some(Entry {
                kind: "config-table",
                name,
                source: "Sentinel",
            });
        }

        self.database.as_ref()?.lookup(guid)
    }

    pub(super) fn write_status(
        &self,
        console: &mut Console,
    ) {
        console.write_str("uefi.ids: ");
        console.write_str(self.status);

        if let Some(database) = &self.database {
            console.write_str(" (");
            console.write_usize_dec(
                database.record_count()
            );
            console.write_str(" records)");
        }

        console.write_line("");
    }
}

pub(super) fn decimal_digits(value: usize) -> usize {
    value.max(1).ilog10() as usize + 1
}

pub(super) fn write_bounded(
    console: &mut Console,
    text: &str,
    limit: usize,
) {
    if console.is_report() || text.len() <= limit {
        console.write_str(text);
        return;
    }

    let mut end = limit.saturating_sub(3);

    while !text.is_char_boundary(end) {
        end -= 1;
    }

    console.write_str(&text[..end]);

    if limit >= 3 {
        console.write_str("...");
    }
}

pub(super) fn write_metadata(
    console: &mut Console,
    entry: Option<Entry<'_>>,
    columns: usize,
) {
    let Some(entry) = entry else {
        console.write_line("  No database match");
        return;
    };

    console.write_str("  ");
    console.write_str(entry.kind);
    console.write_str(" | ");

    write_bounded(
        console,
        entry.source,
        columns.saturating_sub(
            entry.kind.len() + 6
        ),
    );

    console.write_line("");
}