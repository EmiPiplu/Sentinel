use super::file::{EfiFileProtocol, FileHandle};
use super::guid::EfiGuid;
use super::status::{efi_error, EFI_INVALID_PARAMETER};
use super::types::*;

pub const EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID: EfiGuid = EfiGuid::new(
    0x964e5b22,
    0x6459,
    0x11d2,
    [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
);

pub type EfiSimpleFileSystemOpenVolume = unsafe extern "efiapi" fn(
    this: *mut EfiSimpleFileSystemProtocol,
    root: *mut *mut EfiFileProtocol,
) -> EfiStatus;

#[repr(C)]
pub struct EfiSimpleFileSystemProtocol {
    pub revision: u64,
    pub open_volume: EfiSimpleFileSystemOpenVolume,
}

pub struct SimpleFileSystem {
    protocol: *mut EfiSimpleFileSystemProtocol,
}

impl SimpleFileSystem {
    pub unsafe fn new(protocol: *mut EfiSimpleFileSystemProtocol) -> Option<Self> {
        if protocol.is_null() {
            return None;
        }

        Some(Self { protocol })
    }

    pub unsafe fn open_volume(&self) -> Result<FileHandle, EfiStatus> {
        let mut root: *mut EfiFileProtocol = core::ptr::null_mut();

        let status = ((*self.protocol).open_volume)(self.protocol, &mut root);

        if efi_error(status) {
            return Err(status);
        }

        if root.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        Ok(FileHandle::new(root).unwrap())
    }
}
