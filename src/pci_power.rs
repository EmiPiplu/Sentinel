use crate::pci::PciDevice;

use crate::pci_capabilities::{
    Capability,
    CapabilityList,
    CapabilityReader,
    DecodeError,
};

pub const CAP_PM: u8 = 0x01;

pub struct PowerManagementInfo {
    pub capabilities: u16,
    pub control_status: u16,

    pub version: u8,

    pub d1_supported: bool,
    pub d2_supported: bool,

    pub current_state: u8,

    pub device_specific_init: bool,
    pub no_soft_reset: bool,

    pub pme_supported_states: u8,
    pub pme_enabled: bool,
    pub pme_status: bool,

    pub auxiliary_current_code: u8,

    pub data_select: u8,
    pub data_scale: u8,
    pub data_register: u8,
}

pub fn power_state_name(state: u8) -> &'static str {
    match state {
        0 => "D0",
        1 => "D1",
        2 => "D2",
        3 => "D3hot",
        _ => "Unknown",
    }
}

pub fn pm_version_name(version: u8) -> &'static str {
    match version {
        1 => "1.0",
        2 => "1.1",
        3 => "1.2",
        _ => "Unknown",
    }
}

pub fn decode_power_management(
    device: &PciDevice,
    list: &CapabilityList,
    capability: Capability,
) -> Result<PowerManagementInfo, DecodeError> {
    let reader = CapabilityReader::new(
        device,
        list,
        capability,
        CAP_PM,
    )?;

    let header = reader.read(0x00)?;
    let registers = reader.read(0x04)?;

    let capabilities = (header >> 16) as u16;

    let control_status = registers as u16;

    Ok(PowerManagementInfo {
        capabilities,
        control_status,

        version:
            (capabilities & 7) as u8,

        d1_supported:
            capabilities & (1 << 9) != 0,

        d2_supported:
            capabilities & (1 << 10) != 0,

        current_state:
            (control_status & 3) as u8,

        device_specific_init:
            capabilities & (1 << 5) != 0,

        no_soft_reset:
            control_status & (1 << 3) != 0,

        pme_supported_states:
            ((capabilities >> 11) & 0x1F) as u8,

        pme_enabled:
            control_status & (1 << 8) != 0,

        pme_status:
            control_status & (1 << 15) != 0,

        auxiliary_current_code:
            ((capabilities >> 6) & 7) as u8,

        data_select:
            ((control_status >> 9) & 0xF) as u8,

        data_scale:
            ((control_status >> 13) & 3) as u8,

        data_register:
            (registers >> 24) as u8,
    })
}