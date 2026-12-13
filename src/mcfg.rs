use crate::acpi_diagnostics::AcpiTable;

const MCFG_HEADER_SIZE: usize = 44;
const MCFG_ENTRY_SIZE: usize = 16;

const MAX_ALLOCATIONS: usize = 512;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PcieSegmentDescriptor {
    pub base_address: u64,
    pub segment: u16,
    pub start_bus: u8,
    pub end_bus: u8,
    pub reserved: u32,
}

const _: () = {
    use core::mem::{size_of, align_of, offset_of};

    assert!(size_of::<PcieSegmentDescriptor>() == 16);
    assert!(align_of::<PcieSegmentDescriptor>() == 8);

    assert!(offset_of!(
        PcieSegmentDescriptor, segment
    ) == 8);

    assert!(offset_of!(
        PcieSegmentDescriptor, reserved
    ) == 12);
};

impl PcieSegmentDescriptor {
    pub fn bus_count(&self) -> u16 {
        self.end_bus as u16
            - self.start_bus as u16
            + 1
    }

    pub fn region_start(&self) -> Option<u64> {
        self.base_address.checked_add(
            (self.start_bus as u64) << 20
        )
    }

    pub fn region_end(&self) -> Option<u64> {
        self.base_address.checked_add(
            (self.end_bus as u64 + 1) << 20
        )
    }

    pub fn region_size(&self) -> u64 {
        (self.bus_count() as u64) << 20
    }

    pub fn config_address(
        &self,
        bus: u8,
        device: u8,
        function: u8,
        offset: u16,
    ) -> Option<u64> {
        if bus < self.start_bus
            || bus > self.end_bus
            || device >= 32
            || function >= 8
            || offset >= 4096
        {
            return None;
        }

        let displacement =
            ((bus as u64) << 20)
            | ((device as u64) << 15)
            | ((function as u64) << 12)
            | offset as u64;

        self.base_address.checked_add(displacement)
    }
}

fn parse_entry(
    bytes: &[u8],
) -> Option<PcieSegmentDescriptor> {
    if bytes.len() != MCFG_ENTRY_SIZE {
        return None;
    }

    let entry = PcieSegmentDescriptor {
        base_address: u64::from_le_bytes(
            bytes[0..8].try_into().ok()?
        ),

        segment: u16::from_le_bytes(
            bytes[8..10].try_into().ok()?
        ),

        start_bus: bytes[10],
        end_bus: bytes[11],

        reserved: 0,
    };

    if entry.start_bus > entry.end_bus {
        return None;
    }

    if entry.base_address == 0 {
        return None;
    }

    // Require at least 1 MiB alignment.
    if entry.base_address & 0xF_FFFF != 0 {
        return None;
    }

    // Validate address arithmetic.
    entry.region_start()?;
    entry.region_end()?;

    Some(entry)
}

pub struct Mcfg<'a> {
    pub address: u64,
    pub revision: u8,
    pub allocation_count: usize,

    entries: &'a [u8],
}

impl<'a> Mcfg<'a> {
    pub fn parse(table: &AcpiTable<'a>) -> Option<Self> {
        if &table.signature != b"MCFG"
            || !table.checksum_valid
            || table.bytes.len() < MCFG_HEADER_SIZE
        {
            return None;
        }

        let entries = &table.bytes[MCFG_HEADER_SIZE..];

        if entries.len() % MCFG_ENTRY_SIZE != 0 {
            return None;
        }

        let allocation_count =
            entries.len() / MCFG_ENTRY_SIZE;

        if allocation_count == 0
            || allocation_count > MAX_ALLOCATIONS
        {
            return None;
        }

        let result = Self {
            address: table.address,
            revision: table.revision,
            allocation_count,
            entries,
        };

        // Validate every entry and check for overlaps.
        for index in 0..allocation_count {
            let current = result.allocation(index)?;

            for previous_index in 0..index {
                let previous =
                    result.allocation(previous_index)?;

                let bus_overlap =
                    current.segment == previous.segment
                    && current.start_bus <= previous.end_bus
                    && previous.start_bus <= current.end_bus;

                if bus_overlap {
                    return None;
                }

                let address_overlap =
                    current.region_start()?
                        < previous.region_end()?
                    && previous.region_start()?
                        < current.region_end()?;

                if address_overlap {
                    return None;
                }
            }
        }

        Some(result)
    }

    pub fn allocation(
        &self,
        index: usize,
    ) -> Option<PcieSegmentDescriptor> {
        if index >= self.allocation_count {
            return None;
        }

        let start = index * MCFG_ENTRY_SIZE;
        let end = start + MCFG_ENTRY_SIZE;

        parse_entry(self.entries.get(start..end)?)
    }
    pub fn find_segment(
        &self,
        segment: u16,
        bus: u8,
    ) -> Option<PcieSegmentDescriptor> {
        for index in 0..self.allocation_count {
            let allocation = self.allocation(index)?;

            if allocation.segment == segment
                && bus >= allocation.start_bus
                && bus <= allocation.end_bus
            {
                return Some(allocation);
            }
        }

        None
    }
}

