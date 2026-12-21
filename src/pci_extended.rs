use crate::pci_capabilities::{
    CapabilityList,
    CapabilityStatus,
};
use crate::pci::PciDevice;
use crate::pci_capabilities::DecodeError;
use crate::uefi::EfiStatus;

pub const EXTENDED_START: u16 = 0x100;
pub const EXTENDED_END: u16 = 0x1000;

pub const MAX_EXTENDED_CAPABILITIES: usize =
    (EXTENDED_END as usize
        - EXTENDED_START as usize) / 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtendedCapability {
    pub offset: u16,
    pub id: u16,
    pub version: u8,
    pub next: u16,
}

impl ExtendedCapability {
    const EMPTY: Self = Self {
        offset: 0,
        id: 0,
        version: 0,
        next: 0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendedCapabilityStatus {
    Complete,
    Empty,

    NotPcie,
    ConventionalListInvalid(CapabilityStatus),

    AccessUnavailable(EfiStatus),
    AllOnesFirstHeader,

    InvalidPointer(u16),
    InvalidHeader(u16),
    Cycle(u16),
    ReadFailed(u16, EfiStatus),
    LimitReached,
}

pub struct ExtendedCapabilityList {
    entries: [
        ExtendedCapability;
        MAX_EXTENDED_CAPABILITIES
    ],

    count: usize,

    pub status: ExtendedCapabilityStatus,
}

impl ExtendedCapabilityList {
    pub fn entries(&self) -> &[ExtendedCapability] {
        &self.entries[..self.count]
    }

    pub fn discover<F>(
        conventional: &CapabilityList,
        mut read: F,
    ) -> Self
    where
        F: FnMut(u32) -> Result<u32, EfiStatus>,
    {
        use ExtendedCapabilityStatus::*;

        let mut list = Self {
            entries: [
                ExtendedCapability::EMPTY;
                MAX_EXTENDED_CAPABILITIES
            ],

            count: 0,
            status: Complete,
        };

        // Only attempt extended configuration discovery
        // on verified PCI Express functions for now.
        match conventional.status {
            CapabilityStatus::Complete => {}

            CapabilityStatus::NotAdvertised => {
                list.status = NotPcie;
                return list;
            }

            status => {
                list.status =
                    ConventionalListInvalid(status);

                return list;
            }
        }

        let is_pcie = conventional.entries()
            .iter()
            .any(|entry| entry.id == 0x10);

        if !is_pcie {
            list.status = NotPcie;
            return list;
        }

        let mut offset = EXTENDED_START;

        // One bit per possible DWORD-aligned header.
        let mut visited = [
            0u64;
            MAX_EXTENDED_CAPABILITIES.div_ceil(64)
        ];

        while offset != 0 {
            // Check the pointer before accessing hardware.
            if offset < EXTENDED_START
                || offset >= EXTENDED_END
                || offset & 3 != 0
            {
                list.status = InvalidPointer(offset);
                return list;
            }

            let index =
                (offset - EXTENDED_START) as usize / 4;

            let word = index / 64;
            let bit = 1u64 << (index % 64);

            if visited[word] & bit != 0 {
                list.status = Cycle(offset);
                return list;
            }

            visited[word] |= bit;

            if list.count == MAX_EXTENDED_CAPABILITIES {
                list.status = LimitReached;
                return list;
            }

            let header = match read(offset as u32) {
                Ok(value) => value,

                Err(status) => {
                    list.status = if list.count == 0 {
                        AccessUnavailable(status)
                    } else {
                        ReadFailed(offset, status)
                    };

                    return list;
                }
            };

            // An all-zero first header means the
            // extended capability list is empty.
            if list.count == 0 && header == 0 {
                list.status = Empty;
                return list;
            }

            if header == u32::MAX {
                list.status = if list.count == 0 {
                    AllOnesFirstHeader
                } else {
                    InvalidHeader(offset)
                };

                return list;
            }

            let capability = ExtendedCapability {
                offset,

                id: (header & 0xFFFF) as u16,

                version:
                    ((header >> 16) & 0xF) as u8,

                next:
                    ((header >> 20) & 0xFFF) as u16,
            };

            list.entries[list.count] = capability;
            list.count += 1;

            offset = capability.next;
        }

        list
    }
}

pub fn extended_capability_name(id: u16) -> &'static str {
    match id {
        0x0000 => "Null capability",
        0x0001 => "Advanced Error Reporting",
        0x0002 => "Virtual Channel",
        0x0003 => "Device Serial Number",
        0x0004 => "Power Budgeting",

        0x0005 => "Root Complex Link Declaration",
        0x0006 => "Root Complex Internal Link",
        0x0007 => "Root Complex Event Collector",
        0x0008 => "Multifunction Virtual Channel",
        0x0009 => "Virtual Channel",

        0x000B => "Vendor Specific",
        0x000D => "Access Control Services",
        0x000E => "Alternative Routing-ID",
        0x000F => "Address Translation Services",

        0x0010 => "SR-IOV",
        0x0011 => "MR-IOV",
        0x0012 => "Multicast",
        0x0013 => "Page Request Interface",

        0x0015 => "Resizable BAR",
        0x0016 => "Dynamic Power Allocation",
        0x0017 => "TPH Requester",
        0x0018 => "Latency Tolerance Reporting",
        0x0019 => "Secondary PCI Express",

        0x001B => "Process Address Space ID",
        0x001D => "Downstream Port Containment",
        0x001E => "L1 Power Management Substates",
        0x001F => "Precision Time Measurement",

        0x0023 => "Designated Vendor Specific",
        0x0025 => "Data Link Feature",
        0x0026 => "Physical Layer 16 GT/s",
		0x0027 => "Lane Margining at Receiver",
        0x002A => "Physical Layer 32 GT/s",
        0x002E => "Data Object Exchange",

        _ => "Unknown extended capability",
    }
}

pub fn self_test() -> bool {
    use ExtendedCapabilityStatus::*;

    fn header(id: u16, version: u8, next: u16) -> u32 {
        id as u32
            | ((version as u32) << 16)
            | ((next as u32) << 20)
    }

    // Synthetic conventional PCIe capability.
    let pcie = CapabilityList::discover(
        1 << 4,
        0,
        0x40,
        |_| Ok(0x0000_0010),
    );

    // Valid list with a backward pointer.
    {
        let list = ExtendedCapabilityList::discover(
            &pcie,
            |offset| match offset {
                0x100 => Ok(header(0x0001, 2, 0x180)),
                0x180 => Ok(header(0x000D, 1, 0x140)),
                0x140 => Ok(header(0x0003, 1, 0)),
                _ => Ok(u32::MAX),
            },
        );

        if list.status != Complete
            || list.entries().len() != 3
            || list.entries()[2].offset != 0x140
        {
            return false;
        }
    }

    // Circular list.
    if ExtendedCapabilityList::discover(
        &pcie,
        |_| Ok(header(0x0001, 2, 0x100)),
    ).status != Cycle(0x100) {
        return false;
    }

    // Misaligned pointer.
    if ExtendedCapabilityList::discover(
        &pcie,
        |_| Ok(header(0x0001, 2, 0x102)),
    ).status != InvalidPointer(0x102) {
        return false;
    }

    // Pointer into conventional configuration space.
    if ExtendedCapabilityList::discover(
        &pcie,
        |_| Ok(header(0x0001, 2, 0x80)),
    ).status != InvalidPointer(0x80) {
        return false;
    }

    // Empty configuration.
    if ExtendedCapabilityList::discover(
        &pcie,
        |_| Ok(0),
    ).status != Empty {
        return false;
    }

    // All-ones configuration.
    if ExtendedCapabilityList::discover(
        &pcie,
        |_| Ok(u32::MAX),
    ).status != AllOnesFirstHeader {
        return false;
    }

    true
}

pub(crate) struct ExtendedCapabilityReader<'a> {
    device: &'a PciDevice,
    base: u32,
    end: u32,
}

impl<'a> ExtendedCapabilityReader<'a> {
    pub(crate) fn new(
        device: &'a PciDevice,
        list: &ExtendedCapabilityList,
        capability: ExtendedCapability,
        expected_id: u16,
    ) -> Result<Self, DecodeError> {
        if list.status != ExtendedCapabilityStatus::Complete
            || capability.id != expected_id
            || capability.version == 0
            || !list.entries().contains(&capability)
        {
            return Err(DecodeError::InvalidCapability);
        }

        let base = capability.offset as u32;

        let end = list.entries()
            .iter()
            .map(|entry| entry.offset as u32)
            .filter(|&offset| offset > base)
            .min()
            .unwrap_or(EXTENDED_END as u32);

        let reader = Self {
            device,
            base,
            end,
        };

        let header = reader.read(0)?;

        let expected_header =
            capability.id as u32
            | ((capability.version as u32) << 16)
            | ((capability.next as u32) << 20);

        if header != expected_header {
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