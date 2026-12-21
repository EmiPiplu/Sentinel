use crate::pci::PciDevice;
use crate::pci_capabilities::DecodeError;

use crate::pci_extended::{
    ExtendedCapability,
    ExtendedCapabilityList,
    ExtendedCapabilityReader,
};

pub const EXT_CAP_ACS: u16 = 0x000D;

pub const ACS_FEATURES: &[(u8, &str)] = &[
    (0, "Source validation"),
    (1, "Translation blocking"),
    (2, "P2P request redirection"),
    (3, "P2P completion redirection"),
    (4, "Upstream forwarding"),
    (5, "P2P egress control"),
    (6, "Direct translated P2P"),
];

pub struct AcsInfo {
    pub capabilities: u16,
    pub control: u16,

    pub egress_vector_bits: Option<u16>,
}

pub fn decode_acs(
    device: &PciDevice,
    list: &ExtendedCapabilityList,
    capability: ExtendedCapability,
) -> Result<AcsInfo, DecodeError> {
    let reader = ExtendedCapabilityReader::new(
        device,
        list,
        capability,
        EXT_CAP_ACS,
    )?;

    let registers = reader.read(0x04)?;

    let capabilities = registers as u16;
    let control = (registers >> 16) as u16;

    let egress_vector_bits =
        if capabilities & (1 << 5) != 0 {
            let size = capabilities >> 8;

            Some(if size == 0 {
                256
            } else {
                size
            })
        } else {
            None
        };

    Ok(AcsInfo {
        capabilities,
        control,
        egress_vector_bits,
    })
}