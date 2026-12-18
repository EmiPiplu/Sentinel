use crate::acpi_diagnostics::AcpiRoot;
use crate::firmware::FirmwareInfo;
use crate::madt::{Madt, MadtRecord};
use crate::memory_diagnostics::MemorySnapshot;

use crate::uefi::{
    BootServices,
    EfiSystemTable,
    EfiStatus,
    EFI_LOAD_ERROR,
};

pub const MAX_PAYLOAD_SIZE: usize = 16 * 1024;

const MAX_RECORDS: usize = 1024;

const STRIDES: [usize; 4] = [
    16, // Processor
    16, // I/O APIC
    8,  // Interrupt source override
    16, // NMI
];

fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

fn put64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

fn apic_address_ok(address: u64, bits: u8) -> bool {
    (32..=52).contains(&bits)
        && address != 0
        && address & 0xFFF == 0
        && address <= (1u64 << bits) - 4096
}

fn flags_ok(flags: u16) -> bool {
    flags & !0xF == 0
        && flags & 3 != 2
        && (flags >> 2) & 3 != 2
}

fn encode(
    r: &MadtRecord<'_>,
    revision: u8,
    bits: u8,
) -> Option<[u8; 16]> {
    let mut entry = [0u8; 16];

    match r.kind {

        // Processor Local APIC / Local x2APIC.
        0 | 9 => {
            let (id, uid, mut flags) = if r.kind == 0 {
                (
                    r.byte(3)? as u32,
                    r.byte(2)? as u32,
                    r.dword(4)?,
                )
            } else {
                (
                    r.dword(4)?,
                    r.dword(12)?,
                    r.dword(8)?,
                )
            };

            // Online-capable was introduced
            // in MADT revision 5.
            if revision < 5 {
                flags &= !2;
            }

            put32(&mut entry, 0, id);
            put32(&mut entry, 4, uid);
            put32(&mut entry, 8, flags);
        }

        // I/O APIC.
        1 => {
            let address = r.dword(4)? as u64;

            if !apic_address_ok(address, bits) {
                return None;
            }

            put64(&mut entry, 0, address);
            put32(&mut entry, 8, r.byte(2)? as u32);
            put32(&mut entry, 12, r.dword(8)?);
        }

        // Interrupt source override.
        2 => {
            let bus = r.byte(2)?;
            let irq = r.byte(3)?;
            let flags = r.word(8)?;

            if bus != 0 ||
                irq >= 16 ||
                !flags_ok(flags)
            {
                return None;
            }

            put32(&mut entry, 0, r.dword(4)?);
            put16(&mut entry, 4, flags);

            entry[6] = bus;
            entry[7] = irq;
        }

        // Global NMI source.
        3 => {
            let flags = r.word(2)?;

            if !flags_ok(flags) {
                return None;
            }

            put32(&mut entry, 4, r.dword(4)?);
            put16(&mut entry, 8, flags);

            entry[11] = 1;
        }

        // Processor Local APIC / x2APIC NMI.
        4 | 10 => {
            let (uid, flags, lint, all) =
                if r.kind == 4 {
                    let uid = r.byte(2)?;

                    (
                        uid as u32,
                        r.word(3)?,
                        r.byte(5)?,
                        uid == 0xFF,
                    )
                } else {
                    let uid = r.dword(4)?;

                    (
                        uid,
                        r.word(2)?,
                        r.byte(8)?,
                        uid == u32::MAX,
                    )
                };

            if lint > 1 || !flags_ok(flags) {
                return None;
            }

            if !all {
                put32(&mut entry, 0, uid);
            }

            put16(&mut entry, 8, flags);

            entry[10] = lint;
            entry[11] = if all { 3 } else { 2 };
        }

        _ => return None,
    }

    Some(entry)
}

fn same_key(
    group: usize,
    a: &[u8],
    b: &[u8],
) -> bool {
    match group {

        // APIC ID or ACPI UID.
        0 => {
            a[..4] == b[..4] ||
            a[4..8] == b[4..8]
        }

        // Physical address, APIC ID or GSI base.
        1 => {
            a[..8] == b[..8] ||
            a[8..12] == b[8..12] ||
            a[12..16] == b[12..16]
        }

        // Bus and source IRQ.
        2 => a[6..8] == b[6..8],

        // NMI identity.
        3 => {
            a[11] == b[11] && match a[11] {
                1 => a[4..8] == b[4..8],

                2 => {
                    a[..4] == b[..4] &&
                    a[10] == b[10]
                }

                3 => a[10] == b[10],

                _ => false,
            }
        }

        _ => false,
    }
}

fn normalize(
    madt: &Madt<'_>,
    bits: u8,
    out: &mut [u8],
) -> Option<usize> {
    if madt.record_count > MAX_RECORDS ||
        !apic_address_ok(
            madt.local_apic_address,
            bits,
        )
    {
        return None;
    }

    out.get_mut(..32)?.fill(0);

    let mut used = 32;
    let mut counts = [0u32; 4];

    // Serialize each record group contiguously.
    for group in 0..4 {
        let start = used;
        let stride = STRIDES[group];

        for i in 0..madt.record_count {
            let record = madt.record(i)?;

            let category = match record.kind {
                0 | 9 => 0,
                1 => 1,
                2 => 2,
                3 | 4 | 10 => 3,

                // Already handled by Madt::parse.
                5 => continue,

                // Unsupported topology record.
                _ => return None,
            };

            if category != group {
                continue;
            }

            let encoded =
                encode(&record, madt.revision, bits)?;

            let entry = &encoded[..stride];

            let mut duplicate = false;

            for previous in
                out[start..used].chunks_exact(stride)
            {
                if previous == entry {
                    duplicate = true;
                    break;
                }

                // Conflicting records are invalid.
                if same_key(group, previous, entry) {
                    return None;
                }
            }

            if duplicate {
                continue;
            }

            out.get_mut(used..used + stride)?
                .copy_from_slice(entry);

            used += stride;
            counts[group] += 1;
        }
    }

    // Require at least one enabled processor.
    if counts[0] == 0 ||
        !out[32..32 + counts[0] as usize * 16]
            .chunks_exact(16)
            .any(|p| p[8] & 1 != 0)
    {
        return None;
    }

    // Write the 32-byte topology header.
    put64(out, 0, madt.local_apic_address);
    put32(out, 8, madt.flags);

    for i in 0..4 {
        put32(out, 12 + i * 4, counts[i]);
    }

    Some(used)
}

pub unsafe fn capture(
    system_table: *mut EfiSystemTable,
    boot_services: &BootServices,
    bits: u8,
    out: &mut [u8],
) -> Result<usize, EfiStatus> {
    let firmware =
        unsafe { FirmwareInfo::capture(system_table) }
            .ok_or(EFI_LOAD_ERROR)?;

    let memory =
        MemorySnapshot::capture(boot_services)?;

    let root = unsafe {
        AcpiRoot::discover(&firmware, &memory)
    }
    .ok_or(EFI_LOAD_ERROR)?;

    let table = unsafe {
        root.find_table(&memory, b"APIC")
    }
    .ok_or(EFI_LOAD_ERROR)?;

    if table.length > 64 * 1024 {
        return Err(EFI_LOAD_ERROR);
    }

    let madt =
        Madt::parse(&table).ok_or(EFI_LOAD_ERROR)?;

    normalize(&madt, bits, out)
        .ok_or(EFI_LOAD_ERROR)
}