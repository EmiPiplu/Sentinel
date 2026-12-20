use crate::acpi_diagnostics::Rsdp;

use crate::firmware::{
    FirmwareInfo,
    ACPI_20_GUID,
    ACPI_10_GUID,
};

use crate::memory_diagnostics::{
    MemorySnapshot,
    firmware_bytes,
};

use crate::uefi::{
    BootServices,
    EfiSystemTable,
    EfiStatus,
    EFI_LOAD_ERROR,
};

pub const MAX_PAYLOAD_SIZE: usize = 8 + 4096;

pub unsafe fn capture(
    system_table: *mut EfiSystemTable,
    boot_services: &BootServices,
    physical_bits: u8,
    out: &mut [u8; MAX_PAYLOAD_SIZE],
) -> Result<usize, EfiStatus> {
    if !(32..=52).contains(&physical_bits) {
        return Err(EFI_LOAD_ERROR);
    }

    let firmware = unsafe {
        FirmwareInfo::capture(system_table)
    }.ok_or(EFI_LOAD_ERROR)?;

    let memory =
        MemorySnapshot::capture(boot_services)?;

    let physical_limit = 1u64 << physical_bits;

    for guid in [ACPI_20_GUID, ACPI_10_GUID] {
        let Some(address) = firmware.find_table(&guid) else {
            continue;
        };

        if address == 0 || address >= physical_limit {
            continue;
        }

        let Some(rsdp) = (unsafe {
            Rsdp::read(&memory, address)
        }) else {
            continue;
        };

        if rsdp.length as u64 > physical_limit - address {
            continue;
        }

        let Some(bytes) = (unsafe {
            firmware_bytes(&memory, address, rsdp.length)
        }) else {
            continue;
        };

        let used = 8 + bytes.len();

        if used > out.len() {
            continue;
        }

        out[..8].copy_from_slice(
            &address.to_le_bytes()
        );

        out[8..used].copy_from_slice(bytes);

        return Ok(used);
    }

    Err(EFI_LOAD_ERROR)
}