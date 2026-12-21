use crate::pci::PciDevice;

use crate::pci_capabilities::{
    CapabilityList,
    CapabilityReader,
    DecodeError,
};

use crate::pci_extended::{
    ExtendedCapability,
    ExtendedCapabilityList,
    ExtendedCapabilityReader,
};

use crate::pcie::CAP_PCIE;

pub const EXT_CAP_AER: u16 = 0x0001;

pub struct AerInfo {
    pub uncorrectable_status: u32,
    pub uncorrectable_mask: u32,
    pub uncorrectable_severity: u32,

    pub correctable_status: u32,
    pub correctable_mask: u32,

    pub capabilities_control: u32,

    pub header_log: Result<[u32; 4], DecodeError>,

    pub root: Result<Option<AerRootInfo>, DecodeError>,
}

pub struct AerRootInfo {
    pub command: u32,
    pub status: u32,
    pub error_source: u32,
}

pub const CORRECTABLE_ERRORS: &[(u8, &str)] = &[
    (0, "Receiver error"),
    (6, "Bad TLP"),
    (7, "Bad DLLP"),
    (8, "Replay number rollover"),
    (12, "Replay timer timeout"),
    (13, "Advisory non-fatal"),
    (14, "Corrected internal error"),
    (15, "Header log overflow"),
];

pub const UNCORRECTABLE_ERRORS: &[(u8, &str)] = &[
    (4, "Data link protocol error"),
    (5, "Surprise down"),
    (12, "Poisoned TLP"),
    (13, "Flow control protocol error"),
    (14, "Completion timeout"),
    (15, "Completer abort"),
    (16, "Unexpected completion"),
    (17, "Receiver overflow"),
    (18, "Malformed TLP"),
    (19, "ECRC error"),
    (20, "Unsupported request"),
    (21, "ACS violation"),
    (22, "Uncorrectable internal error"),
    (23, "Multicast blocked TLP"),
    (24, "AtomicOp egress blocked"),
    (25, "TLP prefix blocked"),
];

pub fn decode_aer(
    device: &PciDevice,
    conventional: &CapabilityList,
    extended: &ExtendedCapabilityList,
    capability: ExtendedCapability,
) -> Result<AerInfo, DecodeError> {
    let reader = ExtendedCapabilityReader::new(
        device,
        extended,
        capability,
        EXT_CAP_AER,
    )?;

    Ok(AerInfo {
        uncorrectable_status: reader.read(0x04)?,
        uncorrectable_mask: reader.read(0x08)?,
        uncorrectable_severity: reader.read(0x0C)?,

        correctable_status: reader.read(0x10)?,
        correctable_mask: reader.read(0x14)?,

        capabilities_control: reader.read(0x18)?,

        header_log: read_header_log(&reader),

        root: decode_root(
            device,
            conventional,
            &reader,
        ),
    })
}

fn read_header_log(
    reader: &ExtendedCapabilityReader<'_>,
) -> Result<[u32; 4], DecodeError> {
    Ok([
        reader.read(0x1C)?,
        reader.read(0x20)?,
        reader.read(0x24)?,
        reader.read(0x28)?,
    ])
}

fn decode_root(
    device: &PciDevice,
    conventional: &CapabilityList,
    reader: &ExtendedCapabilityReader<'_>,
) -> Result<Option<AerRootInfo>, DecodeError> {
    let pcie = conventional.entries()
        .iter()
        .find(|entry| entry.id == CAP_PCIE)
        .copied()
        .ok_or(DecodeError::InvalidCapability)?;

    let pcie_reader = CapabilityReader::new(
        device,
        conventional,
        pcie,
        CAP_PCIE,
    )?;

    let flags = (pcie_reader.read(0)? >> 16) as u16;

    if flags & 0xF == 0 {
        return Err(DecodeError::InvalidCapability);
    }

    let port_type = (flags >> 4) & 0xF;

    // Root Ports and Root Complex Event Collectors.
    if !matches!(port_type, 0x4 | 0xA) {
        return Ok(None);
    }

    Ok(Some(AerRootInfo {
        command: reader.read(0x2C)?,
        status: reader.read(0x30)?,
        error_source: reader.read(0x34)?,
    }))
}