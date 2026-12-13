use crate::acpi_diagnostics::AcpiTable;
use crate::acpi_gas::GenericAddress;

pub struct Fadt<'a> {
    pub address: u64,
    pub revision: u8,
    pub length: usize,

    pub flags: u32,
    pub boot_flags: Option<u16>,

    pub dsdt_address: Option<u64>,
    pub facs_address: Option<u64>,

    bytes: &'a [u8],
}

impl Fadt<'_> {
    pub fn byte(&self, offset: usize) -> Option<u8> {
        self.bytes.get(offset).copied()
    }

    pub fn word(&self, offset: usize) -> Option<u16> {
        Some(u16::from_le_bytes(
            self.bytes
                .get(offset..offset.checked_add(2)?)?
                .try_into().ok()?
        ))
    }

    pub fn dword(&self, offset: usize) -> Option<u32> {
        Some(u32::from_le_bytes(
            self.bytes
                .get(offset..offset.checked_add(4)?)?
                .try_into().ok()?
        ))
    }
}

impl<'a> Fadt<'a> {
    pub fn parse(table: &AcpiTable<'a>) -> Option<Self> {
        if &table.signature != b"FACP"
            || !table.checksum_valid
            || table.bytes.len() < 116
        {
            return None;
        }

        let flags = u32::from_le_bytes(
            table.bytes[112..116].try_into().ok()?
        );

        let boot_flags = if table.revision >= 3 {
            Some(u16::from_le_bytes(
                table.bytes[109..111].try_into().ok()?
            ))
        } else {
            None
        };

        Some(Self {
            address: table.address,
            revision: table.revision,
            length: table.length,

            flags,
            boot_flags,

            dsdt_address: table.dsdt_address(),
            facs_address: table.facs_address(),

            bytes: table.bytes,
        })
    }

    pub fn has_flag(&self, bit: u32) -> bool {
        self.flags & (1u32 << bit) != 0
    }

    pub fn hardware_reduced(&self) -> bool {
        self.revision >= 5 && self.has_flag(20)
    }

    pub fn low_power_s0(&self) -> bool {
        self.revision >= 5 && self.has_flag(21)
    }
}

impl Fadt<'_> {
    pub fn preferred_profile(&self) -> Option<u8> {
        if self.revision < 3 {
            return None;
        }

        self.byte(45)
    }

    pub fn profile_name(&self) -> &'static str {
        match self.preferred_profile() {
            Some(0) => "Unspecified",
            Some(1) => "Desktop",
            Some(2) => "Mobile",
            Some(3) => "Workstation",
            Some(4) => "Enterprise Server",
            Some(5) => "SOHO Server",
            Some(6) => "Appliance PC",
            Some(7) => "Performance Server",
            Some(8) => "Tablet",
            Some(_) => "Unknown",
            None => "Not reported",
        }
    }
}

impl Fadt<'_> {
    pub fn feature_rows(
        &self,
    ) -> impl AsRef<[(&'static str, bool)]> {
        [
            ("WBINVD supported", self.has_flag(0)),
            ("WBINVD flush only", self.has_flag(1)),
            ("Processor C1", self.has_flag(2)),
            ("C2 on multiprocessor", self.has_flag(3)),

            ("Control-method power button", self.has_flag(4)),
            ("Control-method sleep button", self.has_flag(5)),

            ("RTC wake from S4", self.has_flag(7)),
            ("32-bit PM timer", self.has_flag(8)),
            ("Docking capability", self.has_flag(9)),

            ("Reset register supported",
                self.revision >= 3 && self.has_flag(10)),

            ("Sealed case", self.has_flag(11)),
            ("Headless platform", self.has_flag(12)),
            ("PCIe wake", self.has_flag(14)),
            ("Use platform clock", self.has_flag(15)),
            ("Remote power-on", self.has_flag(17)),
            ("Hardware-reduced ACPI", self.hardware_reduced()),
            ("Low-power S0 idle", self.low_power_s0()),
        ]
    }

    pub fn boot_feature_rows(
        &self,
    ) -> Option<[(&'static str, bool); 6]> {
        let flags = self.boot_flags?;

        Some([
            ("Legacy devices", flags & (1 << 0) != 0),
            ("8042 keyboard controller", flags & (1 << 1) != 0),
            ("VGA not present flag", flags & (1 << 2) != 0),
            ("MSI prohibited", flags & (1 << 3) != 0),
            ("OS ASPM control prohibited", flags & (1 << 4) != 0),
            ("CMOS RTC not present flag", flags & (1 << 5) != 0),
        ])
    }
}

pub struct PowerRegisterBlock {
    pub name: &'static str,
    pub legacy_address: Option<u32>,
    pub extended_address: Option<GenericAddress>,
    pub length_bytes: Option<u8>,
}

impl Fadt<'_> {
    pub const REGISTER_BLOCK_COUNT: usize = 8;

    pub fn register_block(
        &self,
        index: usize,
    ) -> Option<PowerRegisterBlock> {
        let (name, legacy, extended, length) = match index {
            0 => ("PM1a Event",   56, 148, 88),
            1 => ("PM1b Event",   60, 160, 88),
            2 => ("PM1a Control", 64, 172, 89),
            3 => ("PM1b Control", 68, 184, 89),
            4 => ("PM2 Control",  72, 196, 90),
            5 => ("PM Timer",     76, 208, 91),
            6 => ("GPE0",         80, 220, 92),
            7 => ("GPE1",         84, 232, 93),
            _ => return None,
        };

        Some(PowerRegisterBlock {
            name,

            legacy_address: self.dword(legacy)
                .filter(|&address| address != 0),

            extended_address: if self.revision >= 3 {
                GenericAddress::parse(self.bytes, extended)
                    .filter(|gas| gas.is_present())
            } else {
                None
            },

            length_bytes: self.byte(length),
        })
    }
}

impl Fadt<'_> {
    pub fn reset_register(&self) -> Option<GenericAddress> {
        if self.revision < 3 || !self.has_flag(10) {
            return None;
        }

        GenericAddress::parse(self.bytes, 116)
            .filter(|gas| gas.is_present())
    }

    pub fn reset_value(&self) -> Option<u8> {
        self.reset_register()?;
        self.byte(128)
    }

    pub fn sleep_control(&self) -> Option<GenericAddress> {
        if !self.hardware_reduced() {
            return None;
        }

        GenericAddress::parse(self.bytes, 244)
            .filter(|gas| gas.is_present())
    }

    pub fn sleep_status(&self) -> Option<GenericAddress> {
        if !self.hardware_reduced() {
            return None;
        }

        GenericAddress::parse(self.bytes, 256)
            .filter(|gas| gas.is_present())
    }
}