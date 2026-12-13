use crate::firmware::{
    FirmwareInfo,
    ACPI_10_GUID,
    ACPI_20_GUID,
};

use crate::memory_diagnostics::{
    MemorySnapshot,
    firmware_bytes,
};

const SDT_HEADER_SIZE: usize = 36;
const MAX_ROOT_ENTRIES: usize = 512;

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

pub struct Rsdp {
    pub address: u64,
    pub revision: u8,
    pub oem_id: [u8; 6],

    pub rsdt_address: u64,
    pub xsdt_address: u64,

    pub length: usize,
}

impl Rsdp {
    unsafe fn read(
        memory: &MemorySnapshot<'_>,
        address: u64,
    ) -> Option<Self> {
        let legacy = unsafe {
            firmware_bytes(memory, address, 20)?
        };

        if &legacy[..8] != b"RSD PTR " {
            return None;
        }

        if !checksum_valid(legacy) {
            return None;
        }

        let mut result = Self {
            address,
            revision: legacy[15],
            oem_id: legacy[9..15].try_into().ok()?,

            rsdt_address:
                read_u32(legacy, 16)? as u64,

            xsdt_address: 0,
            length: 20,
        };

        if result.revision >= 2 {
            let header = unsafe {
                firmware_bytes(memory, address, 36)?
            };

            let length = read_u32(header, 20)? as usize;

            if !(36..=4096).contains(&length) {
                return None;
            }

            let extended = unsafe {
                firmware_bytes(memory, address, length)?
            };

            if !checksum_valid(extended) {
                return None;
            }

            result.xsdt_address =
                read_u64(extended, 24)?;

            result.length = length;
        }

        Some(result)
    }
}

pub struct AcpiTable<'a> {
    pub address: u64,

    pub signature: [u8; 4],
    pub length: usize,
    pub revision: u8,

    pub checksum_valid: bool,

    pub oem_id: [u8; 6],
    pub oem_table_id: [u8; 8],
    pub oem_revision: u32,

    pub creator_id: [u8; 4],
    pub creator_revision: u32,

    pub bytes: &'a [u8],
}

impl<'a> AcpiTable<'a> {
    pub unsafe fn read(
        memory: &'a MemorySnapshot<'_>,
        address: u64,
    ) -> Option<Self> {
        let header = unsafe {
            firmware_bytes(
                memory,
                address,
                SDT_HEADER_SIZE,
            )?
        };

        let length = read_u32(header, 4)? as usize;

        if length < SDT_HEADER_SIZE {
            return None;
        }

        let bytes = unsafe {
            firmware_bytes(memory, address, length)?
        };

        Some(Self {
            address,

            signature: bytes[0..4].try_into().ok()?,
            length,
            revision: bytes[8],

            checksum_valid: checksum_valid(bytes),

            oem_id: bytes[10..16].try_into().ok()?,
            oem_table_id: bytes[16..24].try_into().ok()?,
            oem_revision: read_u32(bytes, 24)?,

            creator_id: bytes[28..32].try_into().ok()?,
            creator_revision: read_u32(bytes, 32)?,

            bytes,
        })
    }
}

pub fn table_name(signature: &[u8; 4]) -> &'static str {
    match signature {
        b"RSDT" => "Root System Description",
        b"XSDT" => "Extended System Description",

        b"FACP" => "Fixed ACPI Description",
        b"DSDT" => "Differentiated System Description",
        b"SSDT" => "Secondary System Description",

        b"APIC" => "Multiple APIC Description",
        b"MCFG" => "PCI Express Configuration",
        b"HPET" => "High Precision Event Timer",

        b"BGRT" => "Boot Graphics Resource",
        b"BOOT" => "Simple Boot Flag",
        b"FPDT" => "Firmware Performance Data",

        b"DMAR" => "Intel DMA Remapping",
        b"IVRS" => "AMD I/O Virtualisation",

        b"SRAT" => "System Resource Affinity",
        b"SLIT" => "System Locality Information",
        b"PPTT" => "Processor Properties Topology",

        b"TPM2" => "Trusted Platform Module 2.0",
        b"TCPA" => "Trusted Computing Platform",

        b"ECDT" => "Embedded Controller Resources",
        b"SBST" => "Smart Battery Specification",
        b"LPIT" => "Low Power Idle",

        b"SPCR" => "Serial Port Console Redirection",
        b"DBG2" => "Debug Port Description",
        b"DBGP" => "Debug Port",

        b"HEST" => "Hardware Error Source",
        b"BERT" => "Boot Error Record",
        b"ERST" => "Error Record Serialization",
        b"EINJ" => "Error Injection",

        b"MSDM" => "Microsoft Data Management",
        b"SLIC" => "Software Licensing",

        b"WAET" => "Windows ACPI Emulated Devices",
        b"WSMT" => "Windows SMM Security Mitigations",

        _ => "Unknown ACPI Table",
    }
}

pub struct AcpiRoot<'a> {
    pub rsdp: Rsdp,
    pub root: AcpiTable<'a>,

    pub entry_width: usize,
    pub reported_entry_count: usize,
    pub entry_count: usize,
}

impl<'a> AcpiRoot<'a> {
    pub unsafe fn discover(
        firmware: &FirmwareInfo,
        memory: &'a MemorySnapshot<'_>,
    ) -> Option<Self> {
        for guid in [ACPI_20_GUID, ACPI_10_GUID] {
            let Some(address) =
                firmware.find_table(&guid)
            else {
                continue;
            };

            let Some(rsdp) = (unsafe {
                Rsdp::read(memory, address)
            }) else {
                continue;
            };

            let candidates = [
                (rsdp.xsdt_address, *b"XSDT", 8usize),
                (rsdp.rsdt_address, *b"RSDT", 4usize),
            ];

            for (address, signature, width) in candidates {
                if address == 0 {
                    continue;
                }

                let Some(root) = (unsafe {
                    AcpiTable::read(memory, address)
                }) else {
                    continue;
                };

                if root.signature != signature
                    || !root.checksum_valid
                {
                    continue;
                }

                let payload_size =
                    root.length - SDT_HEADER_SIZE;

                if payload_size % width != 0 {
                    continue;
                }

                let count = payload_size / width;

                return Some(Self {
                    rsdp,
                    root,

                    entry_width: width,
                    reported_entry_count: count,
                    entry_count: count.min(MAX_ROOT_ENTRIES),
                });
            }
        }

        None
    }

    pub fn entry_address(&self, index: usize) -> Option<u64> {
        if index >= self.entry_count {
            return None;
        }

        let offset = SDT_HEADER_SIZE
            + index * self.entry_width;

        match self.entry_width {
            4 => Some(read_u32(self.root.bytes, offset)? as u64),
            8 => read_u64(self.root.bytes, offset),

            _ => None,
        }
    }

    pub unsafe fn table(
        &self,
        memory: &'a MemorySnapshot<'_>,
        index: usize,
    ) -> Option<AcpiTable<'a>> {
        let address = self.entry_address(index)?;

        unsafe {
            AcpiTable::read(memory, address)
        }
    }

    pub unsafe fn find_table(
        &self,
        memory: &'a MemorySnapshot<'_>,
        signature: &[u8; 4],
    ) -> Option<AcpiTable<'a>> {
        for index in 0..self.entry_count {
            let Some(table) = (unsafe {
                self.table(memory, index)
            }) else {
                continue;
            };

            if &table.signature == signature
                && table.checksum_valid
            {
                return Some(table);
            }
        }

        None
    }
}

impl AcpiTable<'_> {
    pub fn dsdt_address(&self) -> Option<u64> {
        self.fadt_pointer(40, 140)
    }

    pub fn facs_address(&self) -> Option<u64> {
        self.fadt_pointer(36, 132)
    }

    fn fadt_pointer(
        &self,
        legacy_offset: usize,
        extended_offset: usize,
    ) -> Option<u64> {
        if &self.signature != b"FACP"
            || !self.checksum_valid
        {
            return None;
        }

        if let Some(address) =
            read_u64(self.bytes, extended_offset)
        {
            if address != 0 {
                return Some(address);
            }
        }

        read_u32(self.bytes, legacy_offset)
            .map(u64::from)
            .filter(|&address| address != 0)
    }
}