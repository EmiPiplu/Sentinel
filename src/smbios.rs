use crate::firmware::{
    FirmwareInfo,
    SMBIOS_GUID,
    SMBIOS3_GUID,
};
use crate::memory_diagnostics::{
    MemorySnapshot,
    firmware_bytes,
};
pub struct Smbios<'a> {
    pub major: u8,
    pub minor: u8,
    pub entry_point_64: bool,

    pub address: u64,
    pub reported_size: usize,
    pub structure_count: usize,

    table: &'a [u8],
}

pub struct SmbiosRecord<'a> {
    pub kind: u8,
    pub handle: u16,

    pub formatted: &'a [u8],
    pub strings: &'a [u8],
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(offset..offset.checked_add(2)?)?
            .try_into().ok()?
    ))
}

fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset.checked_add(4)?)?
            .try_into().ok()?
    ))
}

fn read_u64(data: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        data.get(offset..offset.checked_add(8)?)?
            .try_into().ok()?
    ))
}

fn checksum_valid(data: &[u8]) -> bool {
    data.iter()
        .fold(0u8, |sum, &byte| sum.wrapping_add(byte))
        == 0
}

impl<'a> Smbios<'a> {
    pub unsafe fn discover(
        firmware: &FirmwareInfo,
        memory: &'a MemorySnapshot<'_>,
    ) -> Option<Self> {
        if let Some(address) =
            firmware.find_table(&SMBIOS3_GUID)
        {
            if let Some(table) = unsafe {
                Self::parse_entry(memory, address, true)
            } {
                return Some(table);
            }
        }

        if let Some(address) =
            firmware.find_table(&SMBIOS_GUID)
        {
            return unsafe {
                Self::parse_entry(memory, address, false)
            };
        }

        None
    }

    unsafe fn parse_entry(
        memory: &'a MemorySnapshot<'_>,
        address: u64,
        modern: bool,
    ) -> Option<Self> {
        let minimum_length = if modern {
            0x18
        } else {
            0x1F
        };

        let header = unsafe {
            firmware_bytes(
                memory,
                address,
                minimum_length,
            )?
        };

        let length = if modern {
            if !header.starts_with(b"_SM3_") {
                return None;
            }

            header[6] as usize
        } else {
            if !header.starts_with(b"_SM_") {
                return None;
            }

            header[5] as usize
        };

        if length < minimum_length {
            return None;
        }

        let entry = unsafe {
            firmware_bytes(memory, address, length)?
        };

        if !checksum_valid(entry) {
            return None;
        }

        let (major, minor, table_address, size, count) =
            if modern {
                (
                    entry[7],
                    entry[8],
                    read_u64(entry, 0x10)?,
                    read_u32(entry, 0x0C)? as usize,
                    None,
                )
            } else {
                if &entry[0x10..0x15] != b"_DMI_"
                    || !checksum_valid(&entry[0x10..0x1F])
                {
                    return None;
                }

                (
                    entry[6],
                    entry[7],
                    read_u32(entry, 0x18)? as u64,
                    read_u16(entry, 0x16)? as usize,
                    Some(read_u16(entry, 0x1C)? as usize),
                )
            };

        let table = unsafe {
            firmware_bytes(
                memory,
                table_address,
                size,
            )?
        };

        let mut result = Self {
            major,
            minor,
            entry_point_64: modern,

            address: table_address,
            reported_size: size,
            structure_count: 0,

            table,
        };

        result.validate(count)?;

        Some(result)
    }
}

fn parse_record(
    table: &[u8],
    offset: usize,
) -> Option<(SmbiosRecord<'_>, usize)> {
    let remaining = table.get(offset..)?;

    if remaining.len() < 4 {
        return None;
    }

    let kind = remaining[0];
    let length = remaining[1] as usize;
    let handle = read_u16(remaining, 2)?;

    if length < 4 || length > remaining.len() {
        return None;
    }

    let formatted = &remaining[..length];

    let tail = &remaining[length..];

    let strings_length = tail.windows(2)
        .position(|pair| pair == [0, 0])?;

    let strings = &tail[..strings_length];

    let next = offset
        .checked_add(length)?
        .checked_add(strings_length)?
        .checked_add(2)?;

    Some((
        SmbiosRecord {
            kind,
            handle,
            formatted,
            strings,
        },
        next,
    ))
}

impl Smbios<'_> {
    fn validate(
        &mut self,
        expected_count: Option<usize>,
    ) -> Option<()> {
        let mut offset = 0usize;
        let mut count = 0usize;

        loop {
            if expected_count == Some(count) {
                self.structure_count = count;
                self.table = &self.table[..offset];
                return Some(());
            }

            let (record, next) =
                parse_record(self.table, offset)?;

            count += 1;
            offset = next;

            if record.kind == 127 {
                self.structure_count = count;
                self.table = &self.table[..offset];

                return Some(());
            }
        }
    }

    pub fn used_size(&self) -> usize {
        self.table.len()
    }

    pub fn record(
        &self,
        index: usize,
    ) -> Option<SmbiosRecord<'_>> {
        if index >= self.structure_count {
            return None;
        }

        let mut offset = 0;

        for current in 0..=index {
            let (record, next) =
                parse_record(self.table, offset)?;

            if current == index {
                return Some(record);
            }

            offset = next;
        }

        None
    }
}

impl SmbiosRecord<'_> {
    pub fn byte(&self, offset: usize) -> Option<u8> {
        self.formatted.get(offset).copied()
    }

    pub fn word(&self, offset: usize) -> Option<u16> {
        read_u16(self.formatted, offset)
    }

    pub fn dword(&self, offset: usize) -> Option<u32> {
        read_u32(self.formatted, offset)
    }

    pub fn string(&self, offset: usize) -> Option<&str> {
        let index = self.byte(offset)?;

        if index == 0 {
            return None;
        }

        let bytes = self.strings
            .split(|&byte| byte == 0)
            .nth(index as usize - 1)?;

        if bytes.is_empty() {
            return None;
        }

        core::str::from_utf8(bytes).ok()
    }

    pub fn memory_size_kib(&self) -> Option<u64> {
        if self.kind != 17 {
            return None;
        }

        match self.word(0x0C)? {
            0xFFFF => None,

            0x7FFF => {
                Some(
                    ((self.dword(0x1C)? & 0x7FFF_FFFF)
                        as u64) * 1024
                )
            }

            size if size & 0x8000 != 0 => {
                Some((size & 0x7FFF) as u64)
            }

            size => Some(size as u64 * 1024),
        }
    }

    pub fn memory_speed(
        &self,
        configured: bool,
    ) -> Option<u32> {
        if self.kind != 17 {
            return None;
        }

        let (offset, extended_offset) = if configured {
            (0x20, 0x58)
        } else {
            (0x15, 0x54)
        };

        let speed = self.word(offset)?;

        match speed {
            0 => None,
            0xFFFF => {
                self.dword(extended_offset)
                    .filter(|&value| value != 0)
            }
            value => Some(value as u32),
        }
    }

}

pub fn record_name(kind: u8) -> &'static str {
    match kind {
        0 => "BIOS Information",
        1 => "System Information",
        2 => "Baseboard Information",
        3 => "System Chassis",
        4 => "Processor Information",
        7 => "Cache Information",
        8 => "Port Connector",
        9 => "System Slot",
        11 => "OEM Strings",
        13 => "BIOS Language",
        16 => "Physical Memory Array",
        17 => "Memory Device",
        19 => "Memory Array Mapped Address",
        20 => "Memory Device Mapped Address",
        22 => "Portable Battery",
        24 => "Hardware Security",
        32 => "System Boot Information",
        39 => "System Power Supply",
        41 => "Onboard Device",
        43 => "TPM Device",
        44 => "Processor Additional Information",
        45 => "Firmware Inventory",
        46 => "String Property",
        126 => "Inactive",
        127 => "End of Table",
        128..=255 => "OEM Specific",
        _ => "Other SMBIOS Structure",
    }
}

pub fn memory_kind_name(kind: u8) -> &'static str {
    match kind {
        0x0F => "SDRAM",
        0x12 => "DDR",
        0x13 => "DDR2",
        0x18 => "DDR3",
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        _ => "Unknown / Other",
    }
}