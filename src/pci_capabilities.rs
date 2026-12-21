use crate::{pci::PciDevice, uefi::EfiStatus};

pub const MAX_CAPABILITIES: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capability {
    pub offset: u8,
    pub id: u8,
    pub next: u8,
}

impl Capability {
    const EMPTY: Self = Self {
        offset: 0,
        id: 0,
        next: 0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityStatus {
    Complete,
    NotAdvertised,
    UnsupportedHeader,
    EmptyAdvertisedList,
    InvalidPointer(u8),
    Cycle(u8),
    InvalidHeader(u8),
    ReadFailed(u8, EfiStatus),
    LimitReached,
}

pub struct CapabilityList {
    entries: [Capability; MAX_CAPABILITIES],
    count: usize,

    pub status: CapabilityStatus,
}

impl CapabilityList {
    pub fn entries(&self) -> &[Capability] {
        &self.entries[..self.count]
    }

    pub fn discover<F>(
        status: u16,
        header_kind: u8,
        first: u8,
        mut read: F,
    ) -> Self
    where
        F: FnMut(u32) -> Result<u32, EfiStatus>,
    {
        let mut list = Self {
            entries: [Capability::EMPTY; MAX_CAPABILITIES],
            count: 0,
            status: CapabilityStatus::Complete,
        };

        if status & (1 << 4) == 0 {
            list.status =
                CapabilityStatus::NotAdvertised;

            return list;
        }

        // Standard endpoints and PCI-to-PCI bridges.
        if header_kind != 0 && header_kind != 1 {
            list.status =
                CapabilityStatus::UnsupportedHeader;

            return list;
        }

        if first == 0 {
            list.status =
                CapabilityStatus::EmptyAdvertisedList;

            return list;
        }

        let mut offset = first;
        let mut visited = 0u64;

        while offset != 0 {
            // Validate the capability pointer.
            if offset < 0x40
                || offset > 0xFC
                || offset & 3 != 0
            {
                list.status =
                    CapabilityStatus::InvalidPointer(offset);

                return list;
            }

            // Each bit represents a DWORD offset.
            let bit = 1u64 << (offset / 4);

            if visited & bit != 0 {
                list.status =
                    CapabilityStatus::Cycle(offset);

                return list;
            }

            visited |= bit;

            if list.count == MAX_CAPABILITIES {
                list.status =
                    CapabilityStatus::LimitReached;

                return list;
            }

            let value = match read(offset as u32) {
                Ok(value) => value,

                Err(status) => {
                    list.status =
                        CapabilityStatus::ReadFailed(
                            offset,
                            status,
                        );

                    return list;
                }
            };

            if value == u32::MAX {
                list.status =
                    CapabilityStatus::InvalidHeader(offset);

                return list;
            }

            let capability = Capability {
                offset,
                id: value as u8,
                next: (value >> 8) as u8,
            };

            list.entries[list.count] = capability;
            list.count += 1;

            offset = capability.next;
        }

        list
    }
}

pub fn capability_name(id: u8) -> &'static str {
    match id {
        0x00 => "Null capability",
        0x01 => "Power Management",
        0x02 => "AGP",
        0x03 => "Vital Product Data",
        0x04 => "Slot Identification",
        0x05 => "MSI",
        0x06 => "CompactPCI Hot Swap",
        0x07 => "PCI-X",
        0x08 => "HyperTransport",
        0x09 => "Vendor Specific",
        0x0A => "Debug Port",
        0x0B => "CompactPCI Resource Control",
        0x0C => "Hot-Plug Controller",
        0x0D => "Bridge Subsystem ID",
        0x0E => "AGP 8x",
        0x0F => "Secure Device",
        0x10 => "PCI Express",
        0x11 => "MSI-X",
        0x12 => "SATA Configuration",
        0x13 => "Advanced Features",
        0x14 => "Enhanced Allocation",
        0x15 => "Flattening Portal Bridge",

        _ => "Unknown capability",
    }
}

#[derive(Clone, Copy, Debug)]
pub enum DecodeError {
    InvalidCapability,
    ChangedHeader,
    OutOfBounds(u32),
    ReadFailed(u32, EfiStatus),
}

pub(crate) struct CapabilityReader<'a> {
    device: &'a PciDevice,
    base: u32,
    end: u32,
}

impl<'a> CapabilityReader<'a> {
    pub(crate) fn new(
        device: &'a PciDevice,
        list: &CapabilityList,
        capability: Capability,
        expected_id: u8,
    ) -> Result<Self, DecodeError> {
        if list.status != CapabilityStatus::Complete
            || capability.id != expected_id
            || !list.entries().contains(&capability)
        {
            return Err(DecodeError::InvalidCapability);
        }

        let base = capability.offset as u32;

        // Find the next capability in address order.
        // Linked-list order is not necessarily address order.
        let end = list.entries()
            .iter()
            .map(|entry| entry.offset as u32)
            .filter(|&offset| offset > base)
            .min()
            .unwrap_or(0x100);

        let reader = Self {
            device,
            base,
            end,
        };

        let header = reader.read(0)?;

        if header == u32::MAX
            || header as u8 != capability.id
            || (header >> 8) as u8 != capability.next
        {
            return Err(DecodeError::ChangedHeader);
        }

        Ok(reader)
    }

    pub(crate) fn read(
        &self,
        relative: u32,
    ) -> Result<u32, DecodeError> {
        let offset = self.base
            .checked_add(relative)
            .ok_or(DecodeError::OutOfBounds(relative))?;

        let end = offset
            .checked_add(4)
            .ok_or(DecodeError::OutOfBounds(offset))?;

        if relative & 3 != 0 || end > self.end {
            return Err(DecodeError::OutOfBounds(offset));
        }

        self.device.read_config_dword(offset)
            .map_err(|status| {
                DecodeError::ReadFailed(offset, status)
            })
    }
}