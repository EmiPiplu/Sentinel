use crate::pci::PciDevice;

use crate::pci_capabilities::{
    Capability,
    CapabilityList,
    CapabilityReader,
    DecodeError,
};

pub const CAP_PCIE: u8 = 0x10;

pub fn port_type_name(kind: u8) -> &'static str {
    match kind {
        0x0 => "PCIe endpoint",
        0x1 => "Legacy endpoint",
        0x4 => "Root port",
        0x5 => "Upstream switch port",
        0x6 => "Downstream switch port",
        0x7 => "PCIe to PCI/PCI-X bridge",
        0x8 => "PCI/PCI-X to PCIe bridge",
        0x9 => "Root complex integrated endpoint",
        0xA => "Root complex event collector",

        _ => "Unknown port type",
    }
}

fn has_link_registers(kind: u8) -> bool {
    matches!(
        kind,
        0x0 | 0x1 | 0x4 | 0x5 |
        0x6 | 0x7 | 0x8
    )
}

pub fn link_speed_name(speed: u8) -> &'static str {
    match speed {
        1 => "2.5 GT/s (Gen 1)",
        2 => "5 GT/s (Gen 2)",
        3 => "8 GT/s (Gen 3)",
        4 => "16 GT/s (Gen 4)",
        5 => "32 GT/s (Gen 5)",
        6 => "64 GT/s (Gen 6)",

        0 => "Not reported",
        _ => "Unknown speed encoding",
    }
}

pub fn aspm_name(value: u8) -> &'static str {
    match value & 3 {
        0 => "None",
        1 => "L0s",
        2 => "L1",
        3 => "L0s and L1",
        _ => unreachable!(),
    }
}

fn decode_payload_size(value: u32) -> Option<u32> {
    match value {
        0..=5 => Some(128u32 << value),
        _ => None,
    }
}

pub struct PcieInfo {
    pub version: u8,
    pub port_type: u8,
    pub slot_implemented: bool,

    pub device_capabilities: u32,
    pub device_control: u16,
    pub device_status: u16,

    pub max_payload_supported: Option<u32>,
    pub max_payload_configured: Option<u32>,
    pub max_read_request: Option<u32>,

    pub extended_tags_supported: bool,
    pub extended_tags_enabled: bool,

    pub link: Option<PcieLinkInfo>,
}

pub struct PcieLinkInfo {
    pub capabilities: u32,
    pub control: u16,
    pub status: u16,

    pub maximum_speed: u8,
    pub maximum_width: u8,

    pub current_speed: u8,
    pub current_width: u8,

    pub aspm_supported: u8,
    pub aspm_configured: u8,

    pub training: bool,
    pub data_link_active: Option<bool>,

    pub extended:
        Option<Result<PcieLinkInfo2, DecodeError>>,
}

pub struct PcieLinkInfo2 {
    pub capabilities: u32,
    pub control: u16,
    pub status: u16,

    pub supported_speeds: u8,
    pub target_speed: u8,
}

pub fn decode_pcie(
    device: &PciDevice,
    list: &CapabilityList,
    capability: Capability,
) -> Result<PcieInfo, DecodeError> {
    let reader = CapabilityReader::new(
        device,
        list,
        capability,
        CAP_PCIE,
    )?;

    let flags = (reader.read(0)? >> 16) as u16;

    let version = (flags & 0xF) as u8;

    let port_type =
        ((flags >> 4) & 0xF) as u8;

    if version == 0 {
        return Err(DecodeError::InvalidCapability);
    }

    let slot_implemented =
        flags & (1 << 8) != 0;

    let device_capabilities =
        reader.read(0x04)?;

    let device_registers =
        reader.read(0x08)?;

    let device_control =
        device_registers as u16;

    let device_status =
        (device_registers >> 16) as u16;

    let link = if has_link_registers(port_type) {
        Some(decode_link(&reader, version)?)
    } else {
        None
    };

    Ok(PcieInfo {
        version,
        port_type,
        slot_implemented,

        device_capabilities,
        device_control,
        device_status,

        max_payload_supported: decode_payload_size(
            device_capabilities & 7
        ),

        max_payload_configured: decode_payload_size(
            ((device_control >> 5) & 7) as u32
        ),

        max_read_request: decode_payload_size(
            ((device_control >> 12) & 7) as u32
        ),

        extended_tags_supported:
            device_capabilities & (1 << 5) != 0,

        extended_tags_enabled:
            device_control & (1 << 8) != 0,

        link,
    })
}

fn decode_link(
    reader: &CapabilityReader<'_>,
    version: u8,
) -> Result<PcieLinkInfo, DecodeError> {
    let capabilities = reader.read(0x0C)?;

    let registers = reader.read(0x10)?;

    let control = registers as u16;
    let status = (registers >> 16) as u16;

    let active_reporting =
        capabilities & (1 << 20) != 0;

    let extended = if version >= 2 {
        Some(decode_link2(reader))
    } else {
        None
    };

    Ok(PcieLinkInfo {
        capabilities,
        control,
        status,

        maximum_speed:
            (capabilities & 0xF) as u8,

        maximum_width:
            ((capabilities >> 4) & 0x3F) as u8,

        current_speed:
            (status & 0xF) as u8,

        current_width:
            ((status >> 4) & 0x3F) as u8,

        aspm_supported:
            ((capabilities >> 10) & 3) as u8,

        aspm_configured:
            (control & 3) as u8,

        training:
            status & (1 << 11) != 0,

        data_link_active: if active_reporting {
            Some(status & (1 << 13) != 0)
        } else {
            None
        },

        extended,
    })
}

fn decode_link2(
    reader: &CapabilityReader<'_>,
) -> Result<PcieLinkInfo2, DecodeError> {
    let capabilities = reader.read(0x2C)?;

    let registers = reader.read(0x30)?;

    let control = registers as u16;
    let status = (registers >> 16) as u16;

    Ok(PcieLinkInfo2 {
        capabilities,
        control,
        status,

        supported_speeds:
            ((capabilities >> 1) & 0x7F) as u8,

        target_speed:
            (control & 0xF) as u8,
    })
}