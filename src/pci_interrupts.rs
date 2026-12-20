use crate::pci::PciDevice;

use crate::pci_capabilities::{
    Capability,
    CapabilityList,
    CapabilityStatus,
};

use crate::uefi::EfiStatus;

#[derive(Clone, Copy, Debug)]
pub enum DecodeError {
    InvalidCapability,
    ChangedHeader,
    OutOfBounds(u32),
    ReadFailed(u32, EfiStatus),
}

struct CapabilityReader<'a> {
    device: &'a PciDevice,
    base: u32,
    end: u32,
}

impl<'a> CapabilityReader<'a> {
    fn new(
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

    fn read(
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

pub const CAP_MSI: u8 = 0x05;
pub const CAP_MSIX: u8 = 0x11;

pub struct MsiInfo {
    pub control: u16,

    pub enabled: bool,
    pub address_64bit: bool,

    pub max_messages: Option<u32>,
    pub configured_messages: Option<u32>,

    pub address: u64,
    pub data: u16,

    pub mask_bits: Option<u32>,
    pub pending_bits: Option<u32>,
}

fn msi_message_count(encoded: u16) -> Option<u32> {
    match encoded {
        0..=5 => Some(1u32 << encoded),
        _ => None,
    }
}

pub fn decode_msi(
    device: &PciDevice,
    list: &CapabilityList,
    capability: Capability,
) -> Result<MsiInfo, DecodeError> {
    let reader = CapabilityReader::new(
        device,
        list,
        capability,
        CAP_MSI,
    )?;

    let control = (reader.read(0)? >> 16) as u16;

    let enabled = control & 1 != 0;

    let address_64bit =
        control & (1 << 7) != 0;

    let masking =
        control & (1 << 8) != 0;

    let max_messages = msi_message_count(
        (control >> 1) & 7
    );

    let configured_messages = msi_message_count(
        (control >> 4) & 7
    );

    let address_low = reader.read(0x04)?;

    let (address, data_offset) = if address_64bit {
        let address_high = reader.read(0x08)?;

        (
            ((address_high as u64) << 32)
                | address_low as u64,
            0x0C,
        )
    } else {
        (address_low as u64, 0x08)
    };

    let data = reader.read(data_offset)? as u16;

    let (mask_bits, pending_bits) = if masking {
        (
            Some(reader.read(data_offset + 4)?),
            Some(reader.read(data_offset + 8)?),
        )
    } else {
        (None, None)
    };

    Ok(MsiInfo {
        control,

        enabled,
        address_64bit,

        max_messages,
        configured_messages,

        address,
        data,

        mask_bits,
        pending_bits,
    })
}

pub struct MsixRegion {
    pub bar: u8,
    pub offset: u32,
}

impl MsixRegion {
    fn decode(raw: u32) -> Self {
        Self {
            bar: (raw & 7) as u8,
            offset: raw & !7,
        }
    }
}

pub struct MsixInfo {
    pub control: u16,

    pub enabled: bool,
    pub function_masked: bool,

    pub table_size: u32,

    pub table: MsixRegion,
    pub pba: MsixRegion,
}

impl MsixInfo {
    pub fn table_bytes(&self) -> u32 {
        self.table_size * 16
    }

    pub fn pba_bytes(&self) -> u32 {
        self.table_size.div_ceil(64) * 8
    }
}

pub fn decode_msix(
    device: &PciDevice,
    list: &CapabilityList,
    capability: Capability,
) -> Result<MsixInfo, DecodeError> {
    let reader = CapabilityReader::new(
        device,
        list,
        capability,
        CAP_MSIX,
    )?;

    let control = (reader.read(0)? >> 16) as u16;

    let table = reader.read(0x04)?;
    let pba = reader.read(0x08)?;

    Ok(MsixInfo {
        control,

        enabled: control & (1 << 15) != 0,

        function_masked:
            control & (1 << 14) != 0,

        table_size:
            ((control & 0x07FF) as u32) + 1,

        table: MsixRegion::decode(table),

        pba: MsixRegion::decode(pba),
    })
}

pub fn valid_memory_bar(
    device: &PciDevice,
    index: u8,
) -> bool {
    use crate::pci::{
        BAR_MEMORY32,
        BAR_MEMORY64,
    };

    let mut slot = 0usize;

    while slot < device.bar_slots() {
        let Some(bar) = device.decode_bar(slot) else {
            return false;
        };

        if slot == index as usize {
            return matches!(
                bar.kind,
                BAR_MEMORY32 | BAR_MEMORY64
            );
        }

        slot += bar.slots as usize;
    }

    false
}