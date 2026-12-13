use super::types::*;
use super::guid::EfiGuid;
use super::status::*;

pub const PCI_IO_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0x4CF5B200,
        0x68B8,
        0x4CA5,
        [0x9E, 0xEC, 0xB2, 0x3E,
         0x3F, 0x50, 0x02, 0x9A],
    );

pub const PCI_IO_WIDTH_UINT32: u32 = 2;

pub type EfiPciConfigRead = unsafe extern "efiapi" fn(
    this: *mut EfiPciIoProtocol,
    width: u32,
    offset: u32,
    count: usize,
    buffer: *mut EfiVoid,
) -> EfiStatus;

pub type EfiPciGetLocation = unsafe extern "efiapi" fn(
    this: *mut EfiPciIoProtocol,
    segment: *mut usize,
    bus: *mut usize,
    device: *mut usize,
    function: *mut usize,
) -> EfiStatus;

#[repr(C)]
pub struct EfiPciIoProtocol {
    pub poll_mem: usize,
    pub poll_io: usize,

    pub mem_read: usize,
    pub mem_write: usize,

    pub io_read: usize,
    pub io_write: usize,

    pub pci_read: EfiPciConfigRead,
    pub pci_write: usize,

    pub copy_mem: usize,

    pub map: usize,
    pub unmap: usize,

    pub allocate_buffer: usize,
    pub free_buffer: usize,

    pub flush: usize,

    pub get_location: EfiPciGetLocation,

    pub attributes: usize,
    pub get_bar_attributes: usize,
    pub set_bar_attributes: usize,

    pub rom_size: u64,
    pub rom_image: *mut EfiVoid,
}

const _: () = {
    use core::mem::{size_of, offset_of};

    assert!(size_of::<EfiPciIoProtocol>() == 160);

    assert!(offset_of!(
        EfiPciIoProtocol, pci_read
    ) == 48);

    assert!(offset_of!(
        EfiPciIoProtocol, get_location
    ) == 112);

    assert!(offset_of!(
        EfiPciIoProtocol, rom_image
    ) == 152);
};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PciLocation {
    pub segment: u16,
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub reserved: [u8; 3],
}

const _: () = {
    assert!(core::mem::size_of::<PciLocation>() == 8);
};

pub struct PciIo {
    protocol: *mut EfiPciIoProtocol,
}

impl PciIo {
    pub unsafe fn new(
        protocol: *mut EfiPciIoProtocol,
    ) -> Option<Self> {
        if protocol.is_null() {
            return None;
        }

        Some(Self { protocol })
    }

    pub fn location(&self) -> Result<PciLocation, EfiStatus> {
        let mut segment = 0usize;
        let mut bus = 0usize;
        let mut device = 0usize;
        let mut function = 0usize;

        let status = unsafe {
            ((*self.protocol).get_location)(
                self.protocol,
                &mut segment,
                &mut bus,
                &mut device,
                &mut function,
            )
        };

        if efi_error(status) {
            return Err(status);
        }

        if segment > 0xFFFF
            || bus > 255
            || device > 31
            || function > 7
        {
            return Err(EFI_LOAD_ERROR);
        }

        Ok(PciLocation {
            segment: segment as u16,
            bus: bus as u8,
            device: device as u8,
            function: function as u8,
            reserved: [0; 3],
        })
    }

    pub fn read_dwords(
        &self,
        offset: u32,
        buffer: &mut [u32],
    ) -> Result<(), EfiStatus> {
        if buffer.is_empty() || offset & 3 != 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        let size = buffer.len()
            .checked_mul(4)
            .ok_or(EFI_INVALID_PARAMETER)?;

        let end = (offset as usize)
            .checked_add(size)
            .ok_or(EFI_INVALID_PARAMETER)?;

        if end > 4096 {
            return Err(EFI_INVALID_PARAMETER);
        }

        let status = unsafe {
            ((*self.protocol).pci_read)(
                self.protocol,
                PCI_IO_WIDTH_UINT32,
                offset,
                buffer.len(),
                buffer.as_mut_ptr().cast(),
            )
        };

        if efi_error(status) {
            Err(status)
        } else {
            Ok(())
        }
    }

}