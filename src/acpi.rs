use crate::uefi::{EfiGuid, EfiSystemTable};

const ACPI_20_TABLE_GUID: EfiGuid = EfiGuid::new(
    0x8868e871,
    0xe4f1,
    0x11d3,
    [0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c, 0x88, 0x81],
);

const ACPI_10_TABLE_GUID: EfiGuid = EfiGuid::new(
    0xeb9d2d30,
    0x2d88,
    0x11d3,
    [0x9a, 0x16, 0x00, 0x90, 0x27, 0x3f, 0xc1, 0x4d],
);

const RSDP_SIGNATURE: &[u8; 8] = b"RSD PTR ";

pub unsafe fn find_rsdp(system_table: *mut EfiSystemTable) -> Option<u64> {
    if system_table.is_null() {
        return None;
    }

    let entries = (*system_table).configuration_table;
    let entry_count = (*system_table).number_of_table_entries;

    if entries.is_null() {
        return None;
    }

    let mut acpi_10_fallback = None;

    for index in 0..entry_count {
        let entry = &*entries.add(index);

        if entry.vendor_table.is_null() {
            continue;
        }

        let address = entry.vendor_table as u64;

        if entry.vendor_guid == ACPI_20_TABLE_GUID {
            if validate_rsdp(entry.vendor_table as *const u8) {
                return Some(address);
            }
        }

        if entry.vendor_guid == ACPI_10_TABLE_GUID {
            if validate_rsdp(entry.vendor_table as *const u8) {
                acpi_10_fallback = Some(address);
            }
        }
    }

    acpi_10_fallback
}

unsafe fn validate_rsdp(rsdp: *const u8) -> bool {
    if rsdp.is_null() {
        return false;
    }

    for index in 0..RSDP_SIGNATURE.len() {
        if *rsdp.add(index) != RSDP_SIGNATURE[index] {
            return false;
        }
    }

    if checksum(rsdp, 20) != 0 {
        return false;
    }

    let revision = *rsdp.add(15);

    if revision >= 2 {
        let length = core::ptr::read_unaligned(rsdp.add(20) as *const u32) as usize;

        if length < 36 {
            return false;
        }

        // Keep this sanity limit conservative. The RSDP itself is tiny.
        if length > 4096 {
            return false;
        }

        if checksum(rsdp, length) != 0 {
            return false;
        }
    }

    true
}

unsafe fn checksum(bytes: *const u8, length: usize) -> u8 {
    let mut sum = 0u8;
    let mut index = 0usize;

    while index < length {
        sum = sum.wrapping_add(*bytes.add(index));
        index += 1;
    }

    sum
}
