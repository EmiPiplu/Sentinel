use crate::uefi::{EfiGuid, EfiSystemTable};

pub const ACPI_20_GUID: EfiGuid = EfiGuid::new(
    0x8868E871,
    0xE4F1,
    0x11D3,
    [0xBC, 0x22, 0x00, 0x80, 0xC7, 0x3C, 0x88, 0x81],
);

pub const ACPI_10_GUID: EfiGuid = EfiGuid::new(
    0xEB9D2D30,
    0x2D88,
    0x11D3,
    [0x9A, 0x16, 0x00, 0x90, 0x27, 0x3F, 0xC1, 0x4D],
);

pub const SMBIOS_GUID: EfiGuid = EfiGuid::new(
    0xEB9D2D31,
    0x2D88,
    0x11D3,
    [0x9A, 0x16, 0x00, 0x90, 0x27, 0x3F, 0xC1, 0x4D],
);

pub const SMBIOS3_GUID: EfiGuid = EfiGuid::new(
    0xF2FD1544,
    0x9794,
    0x4A2C,
    [0x99, 0x2E, 0xE5, 0xBB, 0xCF, 0x20, 0xE3, 0x94],
);

pub const MEMORY_ATTRIBUTES_GUID: EfiGuid = EfiGuid::new(
    0xDCFA911D,
    0x26EB,
    0x469F,
    [0xA2, 0x20, 0x38, 0xB7, 0xDC, 0x46, 0x12, 0x20],
);

pub const LZMA_GUID: EfiGuid = EfiGuid::new(
    0xEE4E5898,
    0x3914,
    0x4259,
    [0x9D, 0x6E, 0xDC, 0x7B, 0xD7, 0x94, 0x03, 0xCF],
);

pub const DXE_SERVICES_GUID: EfiGuid = EfiGuid::new(
    0x05AD34BA,
    0x6F02,
    0x4214,
    [0x95, 0x2E, 0x4D, 0xA0, 0x39, 0x8E, 0x2B, 0xB9],
);

pub const HOB_LIST_GUID: EfiGuid = EfiGuid::new(
    0x7739F24C,
    0x93D7,
    0x11D4,
    [0x9A, 0x3A, 0x00, 0x90, 0x27, 0x3F, 0xC1, 0x4D],
);

pub const MEMORY_TYPE_INFO_GUID: EfiGuid = EfiGuid::new(
    0x4C19049F,
    0x4137,
    0x4DD3,
    [0x9C, 0x10, 0x8B, 0x97, 0xA8, 0x3F, 0xFD, 0xFA],
);

pub const DEBUG_IMAGE_INFO_GUID: EfiGuid = EfiGuid::new(
    0x49152E77,
    0x1ADA,
    0x4764,
    [0xB7, 0xA2, 0x7A, 0xFE, 0xFE, 0xD9, 0x5E, 0x8B],
);

pub const MEMORY_STATUS_CODE_GUID: EfiGuid = EfiGuid::new(
    0x060CC026,
    0x4C0D,
    0x4DDA,
    [0x8F, 0x41, 0x59, 0x5F, 0xEF, 0x00, 0xA5, 0x02],
);

pub fn table_name(guid: &EfiGuid) -> Option<&'static str> {
    match *guid {
        ACPI_20_GUID => Some("ACPI 2.0+"),
        ACPI_10_GUID => Some("ACPI 1.0"),

        SMBIOS_GUID => Some("SMBIOS"),
        SMBIOS3_GUID => Some("SMBIOS 3.x"),

        MEMORY_ATTRIBUTES_GUID =>
            Some("Memory Attributes"),

        LZMA_GUID =>
            Some("LZMA Decompression"),

        DXE_SERVICES_GUID =>
            Some("DXE Services"),

        HOB_LIST_GUID =>
            Some("HOB List"),

        MEMORY_TYPE_INFO_GUID =>
            Some("Memory Type Information"),

        DEBUG_IMAGE_INFO_GUID =>
            Some("Debug Image Information"),

        MEMORY_STATUS_CODE_GUID =>
            Some("Memory Status Code Record"),

        _ => None,
    }
}

const MAX_CONFIG_TABLES: usize = 128;

const EFI_SYSTEM_TABLE_SIGNATURE: u64 = 0x5453595320494249;

#[derive(Clone, Copy)]
pub struct ConfigurationEntry {
    pub guid: EfiGuid,
    pub address: u64,
}

pub struct FirmwareInfo {
    pub vendor: [u8; 48],
    pub vendor_length: usize,

    pub revision: u32,
    pub uefi_revision: u32,

    pub system_table_address: u64,
    pub runtime_services_address: u64,
    pub boot_services_address: u64,

    pub reported_table_count: usize,
    pub table_count: usize,

    pub tables: [Option<ConfigurationEntry>; MAX_CONFIG_TABLES],
}

impl FirmwareInfo {
    pub unsafe fn capture(system_table: *mut EfiSystemTable) -> Option<Self> {
        if system_table.is_null() {
            return None;
        }

        let table = unsafe { &*system_table };

        if table.hdr.signature != EFI_SYSTEM_TABLE_SIGNATURE {
            return None;
        }

        if (table.hdr.header_size as usize) < core::mem::size_of::<EfiSystemTable>() {
            return None;
        }

        let mut result = Self {
            vendor: [0; 48],
            vendor_length: 0,

            revision: table.firmware_revision,
            uefi_revision: table.hdr.revision,

            system_table_address: system_table as u64,
            runtime_services_address: table.runtime_services as u64,
            boot_services_address: table.boot_services as u64,

            reported_table_count: table.number_of_table_entries,

            table_count: 0,
            tables: [None; MAX_CONFIG_TABLES],
        };

        if !table.firmware_vendor.is_null() {
            for index in 0..result.vendor.len() {
                let character = unsafe { *table.firmware_vendor.add(index) };

                if character == 0 {
                    break;
                }

                result.vendor[index] = if (0x20..=0x7E).contains(&character) {
                    character as u8
                } else {
                    b'?'
                };

                result.vendor_length += 1;
            }
        }

        if !table.configuration_table.is_null() {
            let count = table.number_of_table_entries.min(MAX_CONFIG_TABLES);

            for index in 0..count {
                let entry = unsafe { &*table.configuration_table.add(index) };

                result.tables[index] = Some(ConfigurationEntry {
                    guid: entry.vendor_guid,
                    address: entry.vendor_table as u64,
                });

                result.table_count += 1;
            }
        }

        Some(result)
    }

    pub fn vendor_name(&self) -> &str {
        if self.vendor_length == 0 {
            return "Unknown";
        }

        core::str::from_utf8(&self.vendor[..self.vendor_length]).unwrap_or("Unknown")
    }

    pub fn find_table(&self, guid: &EfiGuid) -> Option<u64> {
        self.tables
            .iter()
            .flatten()
            .find(|entry| entry.guid == *guid && entry.address != 0)
            .map(|entry| entry.address)
    }
}
