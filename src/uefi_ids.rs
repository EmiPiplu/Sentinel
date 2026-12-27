use crate::uefi::EfiGuid;


#[derive(Clone, Copy)]
pub struct Entry<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub source: &'a str,
}


pub struct Database<'a> {
    text: &'a str,
    record_count: usize,
}


fn valid_guid(text: &str) -> bool {
    let bytes = text.as_bytes();

    if bytes.len() != 36 {
        return false;
    }

    for (i, &byte) in bytes.iter().enumerate() {
        match i {
            8 | 13 | 18 | 23 => {
                if byte != b'-' {
                    return false;
                }
            }

            _ => {
                if !byte.is_ascii_hexdigit() {
                    return false;
                }
            }
        }
    }

    true
}


fn valid_field(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| {
            byte.is_ascii()
                && !byte.is_ascii_control()
        })
}


fn parse_record(line: &str) -> Option<(&str, Entry<'_>)> {
    let mut fields = line.split('\t');

    let guid = fields.next()?;
    let kind = fields.next()?;
    let name = fields.next()?;
    let source = fields.next()?;

    if fields.next().is_some() {
        return None;
    }

    if !valid_guid(guid) {
        return None;
    }

    if !matches!(
        kind,
        "protocol"
            | "guid"
            | "ppi"
            | "partition"
            | "config-table"
            | "symbol"
    ) {
        return None;
    }

    if !valid_field(name) || !valid_field(source) {
        return None;
    }

    Some((
        guid,
        Entry {
            kind,
            name,
            source,
        },
    ))
}


fn guid_key(guid: &EfiGuid) -> [u8; 36] {
    const HEX: &[u8; 16] =
        b"0123456789ABCDEF";

    let mut bytes = [0u8; 16];

    bytes[0..4].copy_from_slice(
        &guid.data1.to_be_bytes()
    );

    bytes[4..6].copy_from_slice(
        &guid.data2.to_be_bytes()
    );

    bytes[6..8].copy_from_slice(
        &guid.data3.to_be_bytes()
    );

    bytes[8..16].copy_from_slice(
        &guid.data4
    );

    let mut result =
        *b"00000000-0000-0000-0000-000000000000";

    let mut offset = 0usize;

    for byte in bytes {
        if result[offset] == b'-' {
            offset += 1;
        }

        result[offset] =
            HEX[(byte >> 4) as usize];

        result[offset + 1] =
            HEX[(byte & 0x0F) as usize];

        offset += 2;
    }

    result
}


impl<'a> Database<'a> {
    pub fn new(bytes: &'a [u8]) -> Option<Self> {
        let text =
            core::str::from_utf8(bytes).ok()?;

        let mut lines = text.lines();

        if lines.next()? != "# uefi.ids v1" {
            return None;
        }

        let mut record_count = 0usize;

        for line in lines {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            parse_record(line)?;

            record_count += 1;
        }

        if record_count == 0 {
            return None;
        }

        Some(Self {
            text,
            record_count,
        })
    }


    pub fn from_archive(
        archive: &'a [u8],
    ) -> Option<Self> {
        let bytes = crate::cpio::find_file(
            archive,
            b"uefi.ids",
        )?;

        Self::new(bytes)
    }


    pub fn record_count(&self) -> usize {
        self.record_count
    }


    pub fn lookup(
        &self,
        guid: &EfiGuid,
    ) -> Option<Entry<'a>> {
        let key = guid_key(guid);

        for line in self.text.lines() {
            let Some(prefix) =
                line.as_bytes().get(..36)
            else {
                continue;
            };

            if !prefix.eq_ignore_ascii_case(&key) {
                continue;
            }

            if let Some((_, entry)) = parse_record(line) {
                return Some(entry);
            }
        }

        None
    }
}


pub fn self_test() -> bool {
    const TEST_DATABASE: &[u8] = concat!(
        "# uefi.ids v1\n",
        "# Test records\n",

        "BC62157E-3E33-4FEC-9920-2D3B36D750DF",
        "\tprotocol",
        "\tLoaded Image Device Path",
        "\tEDK II\n",

        "BC62157E-3E33-4FEC-9920-2D3B36D750DF",
        "\tsymbol",
        "\tSecondary alias",
        "\tVendor database\n",

        "c12a7328-f81f-11d2-ba4b-00a0c93ec93b",
        "\tpartition",
        "\tEFI System Partition",
        "\tGPT\n",
    ).as_bytes();

    let Some(database) =
        Database::new(TEST_DATABASE)
    else {
        return false;
    };

    if database.record_count() != 3 {
        return false;
    }

    let loaded_image_path = EfiGuid::new(
        0xBC62157E,
        0x3E33,
        0x4FEC,
        [
            0x99, 0x20, 0x2D, 0x3B,
            0x36, 0xD7, 0x50, 0xDF,
        ],
    );

    let esp = EfiGuid::new(
        0xC12A7328,
        0xF81F,
        0x11D2,
        [
            0xBA, 0x4B, 0x00, 0xA0,
            0xC9, 0x3E, 0xC9, 0x3B,
        ],
    );

    let unknown = EfiGuid::new(
        0,
        0,
        0,
        [0; 8],
    );

    match database.lookup(&loaded_image_path) {
        Some(entry)
            if entry.name == "Loaded Image Device Path"
                && entry.kind == "protocol" => {}

        _ => return false,
    }

    match database.lookup(&esp) {
        Some(entry)
            if entry.name == "EFI System Partition"
                && entry.kind == "partition" => {}

        _ => return false,
    }

    if database.lookup(&unknown).is_some() {
        return false;
    }

    if Database::new(b"# Invalid database\n").is_some() {
        return false;
    }

    true
}