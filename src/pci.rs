use crate::uefi::pci_io::{EfiPciIoProtocol, PciIo, PciLocation, PCI_IO_PROTOCOL_GUID};
use crate::uefi::*;
use crate::pci_capabilities::CapabilityList;
use crate::pci_extended::ExtendedCapabilityList;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PciDeviceDescriptor {
    pub location: PciLocation,

    pub vendor_id: u16,
    pub device_id: u16,

    pub class: u8,
    pub subclass: u8,
    pub programming_interface: u8,
    pub revision: u8,

    pub header_type: u8,
    pub reserved: [u8; 3],
}

const _: () = {
    assert!(core::mem::size_of::<PciDeviceDescriptor>() == 20);
};

pub struct PciDevice {
    pub descriptor: PciDeviceDescriptor,

    header: [u32; 16],

    pci: PciIo,
}

impl PciDevice {
    pub fn discover(boot_services: &BootServices, handle: EfiHandle) -> Result<Self, EfiStatus> {
        let protocol = unsafe {
            boot_services.handle_protocol::<EfiPciIoProtocol>(handle, &PCI_IO_PROTOCOL_GUID)?
        };

        let pci = unsafe { PciIo::new(protocol) }.ok_or(EFI_LOAD_ERROR)?;

        let location = pci.location()?;

        let mut header = [0u32; 16];

        pci.read_dwords(0, &mut header)?;

        let vendor_id = header[0] as u16;

        if vendor_id == 0xFFFF {
            return Err(EFI_NOT_FOUND);
        }

        let descriptor = PciDeviceDescriptor {
            location,

            vendor_id,
            device_id: (header[0] >> 16) as u16,

            class: (header[2] >> 24) as u8,
            subclass: (header[2] >> 16) as u8,

            programming_interface: (header[2] >> 8) as u8,

            revision: header[2] as u8,

            header_type: (header[3] >> 16) as u8,

            reserved: [0; 3],
        };

        Ok(Self {
			descriptor,
			header,
			pci,
		})
    }

	pub fn extended_capabilities(
		&self,
		conventional: &CapabilityList,
	) -> ExtendedCapabilityList {
		ExtendedCapabilityList::discover(
			conventional,
			|offset| self.read_config_dword(offset),
		)
	}

	pub fn read_config_dword(
		&self,
		offset: u32,
	) -> Result<u32, EfiStatus> {
		let mut value = [0u32; 1];

		self.pci.read_dwords(offset, &mut value)?;

		Ok(value[0])
	}

	pub fn capabilities(&self) -> CapabilityList {
		let first = self.header[0x34 / 4] as u8;

		CapabilityList::discover(
			self.status(),
			self.header_kind(),
			first,
			|offset| self.read_config_dword(offset),
		)
	}

    pub fn command(&self) -> u16 {
        self.header[1] as u16
    }

    pub fn status(&self) -> u16 {
        (self.header[1] >> 16) as u16
    }

    pub fn header_kind(&self) -> u8 {
        self.descriptor.header_type & 0x7F
    }

    pub fn multifunction(&self) -> bool {
        self.descriptor.header_type & 0x80 != 0
    }

    pub fn subsystem_ids(&self) -> Option<(u16, u16)> {
        if self.header_kind() != 0 {
            return None;
        }

        Some((self.header[11] as u16, (self.header[11] >> 16) as u16))
    }

    pub fn bridge_buses(&self) -> Option<(u8, u8, u8)> {
        if self.header_kind() != 1 {
            return None;
        }

        let value = self.header[6];

        Some((value as u8, (value >> 8) as u8, (value >> 16) as u8))
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PciBar {
    pub address: u64,
    pub raw_low: u32,
    pub raw_high: u32,

    pub index: u8,
    pub slots: u8,
    pub kind: u8,
    pub prefetchable: u8,

    pub reserved: u32,
}

pub const BAR_MEMORY32: u8 = 0;
pub const BAR_MEMORY64: u8 = 1;
pub const BAR_IO: u8 = 2;
pub const BAR_MEMORY_BELOW_1M: u8 = 3;
pub const BAR_RESERVED: u8 = 255;

impl PciDevice {
    pub fn bar_slots(&self) -> usize {
        match self.header_kind() {
            0 => 6,
            1 => 2,
            _ => 0,
        }
    }

    pub fn decode_bar(&self, index: usize) -> Option<PciBar> {
        if index >= self.bar_slots() {
            return None;
        }

        let low = self.header[4 + index];

        let mut bar = PciBar {
            address: 0,
            raw_low: low,
            raw_high: 0,

            index: index as u8,
            slots: 1,
            kind: BAR_RESERVED,
            prefetchable: 0,

            reserved: 0,
        };

        if low & 1 != 0 {
            bar.kind = BAR_IO;
            bar.address = (low & !3) as u64;

            return Some(bar);
        }

        bar.prefetchable = ((low >> 3) & 1) as u8;

        match (low >> 1) & 3 {
            0 => {
                bar.kind = BAR_MEMORY32;
                bar.address = (low & !0xF) as u64;
            }

            1 => {
                bar.kind = BAR_MEMORY_BELOW_1M;
                bar.address = (low & 0x000F_FFF0) as u64;
            }

            2 => {
                if index + 1 >= self.bar_slots() {
                    return Some(bar);
                }

                let high = self.header[5 + index];

                bar.kind = BAR_MEMORY64;
                bar.slots = 2;
                bar.raw_high = high;

                bar.address = ((high as u64) << 32) | ((low & !0xF) as u64);
            }

            _ => {}
        }

        Some(bar)
    }
}

pub fn class_name(class: u8, subclass: u8, interface: u8) -> &'static str {
    match (class, subclass, interface) {
        (0x01, 0x01, _) => "IDE controller",
        (0x01, 0x04, _) => "RAID controller",
        (0x01, 0x06, 0x01) => "SATA AHCI controller",
        (0x01, 0x08, 0x02) => "NVMe controller",
        (0x01, _, _) => "Mass storage controller",

        (0x02, 0x00, _) => "Ethernet controller",
        (0x02, _, _) => "Network controller",

        (0x03, 0x00, _) => "VGA controller",
        (0x03, 0x02, _) => "3D controller",
        (0x03, _, _) => "Display controller",

        (0x04, 0x03, _) => "High Definition Audio",
        (0x04, _, _) => "Multimedia controller",

        (0x05, _, _) => "Memory controller",

        (0x06, 0x00, _) => "Host bridge",
        (0x06, 0x01, _) => "ISA bridge",
        (0x06, 0x04, _) => "PCI-to-PCI bridge",
        (0x06, _, _) => "Bridge device",

        (0x07, _, _) => "Communication controller",

        (0x08, 0x06, _) => "IOMMU",
        (0x08, _, _) => "System peripheral",

        (0x09, _, _) => "Input controller",

        (0x0C, 0x03, 0x00) => "USB UHCI controller",
        (0x0C, 0x03, 0x10) => "USB OHCI controller",
        (0x0C, 0x03, 0x20) => "USB EHCI controller",
        (0x0C, 0x03, 0x30) => "USB xHCI controller",
        (0x0C, 0x05, _) => "SMBus controller",
        (0x0C, _, _) => "Serial bus controller",

        (0x0D, _, _) => "Wireless controller",
        (0x10, _, _) => "Encryption controller",
        (0x11, _, _) => "Signal processing controller",
        (0x12, _, _) => "Processing accelerator",

        _ => "Unknown / Other device",
    }
}
