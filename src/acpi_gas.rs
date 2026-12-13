#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GenericAddress {
    pub address: u64,

    pub address_space: u8,
    pub bit_width: u8,
    pub bit_offset: u8,
    pub access_size: u8,

    pub reserved: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GenericAddress>() == 16);
    assert!(core::mem::align_of::<GenericAddress>() == 8);

    assert!(core::mem::offset_of!(
        GenericAddress, address_space
    ) == 8);
};

impl GenericAddress {
    pub fn parse(
        data: &[u8],
        offset: usize,
    ) -> Option<Self> {
        let bytes = data.get(
            offset..offset.checked_add(12)?
        )?;

        Some(Self {
            address: u64::from_le_bytes(
                bytes[4..12].try_into().ok()?
            ),

            address_space: bytes[0],
            bit_width: bytes[1],
            bit_offset: bytes[2],
            access_size: bytes[3],

            reserved: 0,
        })
    }

    pub fn is_present(&self) -> bool {
        self.address != 0
    }

    pub fn address_space_name(&self) -> &'static str {
        match self.address_space {
            0x00 => "System Memory",
            0x01 => "System I/O",
            0x02 => "PCI Configuration",
            0x03 => "Embedded Controller",
            0x04 => "SMBus",
            0x05 => "System CMOS",
            0x06 => "PCI BAR Target",
            0x07 => "IPMI",
            0x08 => "GPIO",
            0x09 => "Generic Serial Bus",
            0x0A => "PCC",
            0x0B => "Platform Runtime Mechanism",
            0x7F => "Functional Fixed Hardware",
            _ => "Unknown / Other",
        }
    }

    pub fn access_size_name(&self) -> &'static str {
        match self.access_size {
            0 => "Unspecified",
            1 => "Byte",
            2 => "Word",
            3 => "Dword",
            4 => "Qword",
            _ => "Reserved",
        }
    }
}

