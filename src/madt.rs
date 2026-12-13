use crate::acpi_diagnostics::AcpiTable;

const MADT_HEADER_SIZE: usize = 44;

pub struct Madt<'a> {
    pub address: u64,
    pub revision: u8,

    pub local_apic_address: u64,
    pub flags: u32,

    pub record_count: usize,
    pub processor_count: usize,
    pub enabled_processor_count: usize,
    pub io_apic_count: usize,
    pub override_count: usize,

    records: &'a [u8],
}

pub struct MadtRecord<'a> {
    pub kind: u8,
    pub bytes: &'a [u8],
}

impl MadtRecord<'_> {
    pub fn byte(&self, offset: usize) -> Option<u8> {
        self.bytes.get(offset).copied()
    }

    pub fn word(&self, offset: usize) -> Option<u16> {
        Some(u16::from_le_bytes(
            self.bytes
                .get(offset..offset.checked_add(2)?)?
                .try_into().ok()?
        ))
    }

    pub fn dword(&self, offset: usize) -> Option<u32> {
        Some(u32::from_le_bytes(
            self.bytes
                .get(offset..offset.checked_add(4)?)?
                .try_into().ok()?
        ))
    }

    pub fn qword(&self, offset: usize) -> Option<u64> {
        Some(u64::from_le_bytes(
            self.bytes
                .get(offset..offset.checked_add(8)?)?
                .try_into().ok()?
        ))
    }
}

fn parse_record(
    data: &[u8],
    offset: usize,
) -> Option<(MadtRecord<'_>, usize)> {
    let remaining = data.get(offset..)?;

    if remaining.len() < 2 {
        return None;
    }

    let kind = remaining[0];
    let length = remaining[1] as usize;

    if length < 2 || length > remaining.len() {
        return None;
    }

    let minimum_length = match kind {
        0 => 8,   // Processor Local APIC
        1 => 12,  // I/O APIC
        2 => 10,  // Interrupt Source Override
        3 => 8,   // NMI Source
        4 => 6,   // Local APIC NMI
        5 => 12,  // Local APIC Address Override
        9 => 16,  // Processor Local x2APIC
        10 => 12, // Local x2APIC NMI

        _ => 2,
    };

    if length < minimum_length {
        return None;
    }

    Some((
        MadtRecord {
            kind,
            bytes: &remaining[..length],
        },
        offset.checked_add(length)?,
    ))
}

impl<'a> Madt<'a> {
    pub fn parse(table: &AcpiTable<'a>) -> Option<Self> {
        if &table.signature != b"APIC"
            || !table.checksum_valid
            || table.bytes.len() < MADT_HEADER_SIZE
        {
            return None;
        }

        let local_apic_address = u32::from_le_bytes(
            table.bytes[36..40].try_into().ok()?
        ) as u64;

        let flags = u32::from_le_bytes(
            table.bytes[40..44].try_into().ok()?
        );

        let mut result = Self {
            address: table.address,
            revision: table.revision,

            local_apic_address,
            flags,

            record_count: 0,
            processor_count: 0,
            enabled_processor_count: 0,
            io_apic_count: 0,
            override_count: 0,

            records: &table.bytes[MADT_HEADER_SIZE..],
        };

        let mut offset = 0usize;
        let mut address_override_seen = false;

        while offset < result.records.len() {
            let (record, next) =
                parse_record(result.records, offset)?;

            match record.kind {
                0 | 9 => {
                    result.processor_count += 1;

                    let flags = if record.kind == 0 {
                        record.dword(4)?
                    } else {
                        record.dword(8)?
                    };

                    if flags & 1 != 0 {
                        result.enabled_processor_count += 1;
                    }
                }

                1 => {
                    result.io_apic_count += 1;
                }

                2 => {
                    result.override_count += 1;
                }

                5 => {
                    if address_override_seen {
                        return None;
                    }

                    result.local_apic_address =
                        record.qword(4)?;

                    address_override_seen = true;
                }

                _ => {}
            }

            result.record_count += 1;
            offset = next;
        }

        Some(result)
    }

    pub fn legacy_pic_present(&self) -> bool {
        self.flags & 1 != 0
    }

    pub fn record(
        &self,
        index: usize,
    ) -> Option<MadtRecord<'_>> {
        if index >= self.record_count {
            return None;
        }

        let mut offset = 0usize;

        for current in 0..=index {
            let (record, next) =
                parse_record(self.records, offset)?;

            if current == index {
                return Some(record);
            }

            offset = next;
        }

        None
    }
}

pub fn record_name(kind: u8) -> &'static str {
    match kind {
        0 => "Processor Local APIC",
        1 => "I/O APIC",
        2 => "Interrupt Source Override",
        3 => "NMI Source",
        4 => "Local APIC NMI",
        5 => "Local APIC Address Override",
        6 => "I/O SAPIC",
        7 => "Local SAPIC",
        8 => "Platform Interrupt Source",
        9 => "Processor Local x2APIC",
        10 => "Local x2APIC NMI",

        _ => "Unknown / Other MADT Record",
    }
}

pub fn polarity_name(flags: u16) -> &'static str {
    match flags & 0b11 {
        0 => "Bus default",
        1 => "Active high",
        2 => "Reserved",
        3 => "Active low",

        _ => unreachable!(),
    }
}

pub fn trigger_name(flags: u16) -> &'static str {
    match (flags >> 2) & 0b11 {
        0 => "Bus default",
        1 => "Edge triggered",
        2 => "Reserved",
        3 => "Level triggered",

        _ => unreachable!(),
    }
}