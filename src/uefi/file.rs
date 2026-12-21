use super::boot_services::{BootServices, PoolBuffer};
use super::guid::EfiGuid;
use super::memory::EFI_LOADER_DATA;
use super::status::{efi_error, EFI_BUFFER_TOO_SMALL, EFI_INVALID_PARAMETER, EFI_LOAD_ERROR};
use super::types::*;

pub const EFI_FILE_MODE_READ: u64 = 0x0000_0000_0000_0001;

pub const EFI_FILE_INFO_ID: EfiGuid = EfiGuid::new(
    0x09576e92,
    0x6d3f,
    0x11d2,
    [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
);

pub const EFI_FILE_MODE_WRITE: u64 =
    0x0000_0000_0000_0002;

pub const EFI_FILE_MODE_CREATE: u64 =
    0x8000_0000_0000_0000;

#[repr(C)]
pub struct EfiTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub pad1: u8,
    pub nanosecond: u32,
    pub time_zone: i16,
    pub daylight: u8,
    pub pad2: u8,
}

#[repr(C)]
pub struct EfiFileInfo {
    pub size: u64,
    pub file_size: u64,
    pub physical_size: u64,
    pub create_time: EfiTime,
    pub last_access_time: EfiTime,
    pub modification_time: EfiTime,
    pub attribute: u64,

    // Variable-length CHAR16 file name begins here.
    // We only need the fields before it, especially file_size.
    pub file_name: [EfiChar16; 1],
}

pub type EfiFileWrite = unsafe extern "efiapi" fn(
    this: *mut EfiFileProtocol,
    buffer_size: *mut usize,
    buffer: *mut EfiVoid,
) -> EfiStatus;

pub type EfiFileFlush = unsafe extern "efiapi" fn(
    this: *mut EfiFileProtocol,
) -> EfiStatus;

pub type EfiFileOpen = unsafe extern "efiapi" fn(
    this: *mut EfiFileProtocol,
    new_handle: *mut *mut EfiFileProtocol,
    file_name: *mut EfiChar16,
    open_mode: u64,
    attributes: u64,
) -> EfiStatus;

pub type EfiFileClose = unsafe extern "efiapi" fn(this: *mut EfiFileProtocol) -> EfiStatus;

pub type EfiFileRead = unsafe extern "efiapi" fn(
    this: *mut EfiFileProtocol,
    buffer_size: *mut usize,
    buffer: *mut EfiVoid,
) -> EfiStatus;

pub type EfiFileSetPosition =
    unsafe extern "efiapi" fn(this: *mut EfiFileProtocol, position: u64) -> EfiStatus;

pub type EfiFileGetInfo = unsafe extern "efiapi" fn(
    this: *mut EfiFileProtocol,
    information_type: *const EfiGuid,
    buffer_size: *mut usize,
    buffer: *mut EfiVoid,
) -> EfiStatus;

#[repr(C)]
pub struct EfiFileProtocol {
    pub revision: u64,
    pub open: EfiFileOpen,
    pub close: EfiFileClose,
    pub delete: usize,
    pub read: EfiFileRead,
    pub write: EfiFileWrite,
    pub get_position: usize,
    pub set_position: EfiFileSetPosition,
    pub get_info: EfiFileGetInfo,
	pub set_info: usize,
	pub flush: EfiFileFlush,
}

pub struct FileHandle {
    handle: *mut EfiFileProtocol,
}

impl FileHandle {
    pub unsafe fn new(handle: *mut EfiFileProtocol) -> Option<Self> {
        if handle.is_null() {
            return None;
        }

        Some(Self { handle })
    }
    pub unsafe fn open_read(
		&self,
		path: &mut [EfiChar16],
	) -> Result<FileHandle, EfiStatus> {
		self.open(path, EFI_FILE_MODE_READ)
	}

	pub unsafe fn write(
		&self,
		buffer: &[u8],
	) -> Result<usize, EfiStatus> {
		if self.handle.is_null() {
			return Err(EFI_INVALID_PARAMETER);
		}

		if buffer.is_empty() {
			return Ok(0);
		}

		let mut size = buffer.len();

		let status = ((*self.handle).write)(
			self.handle,
			&mut size,
			buffer.as_ptr() as *mut EfiVoid,
		);

		if efi_error(status) {
			return Err(status);
		}

		if size > buffer.len() {
			return Err(EFI_LOAD_ERROR);
		}

		Ok(size)
	}

	pub unsafe fn write_all(
		&self,
		mut buffer: &[u8],
	) -> Result<(), EfiStatus> {
		while !buffer.is_empty() {
			let written = self.write(buffer)?;

			if written == 0 {
				return Err(EFI_LOAD_ERROR);
			}

			buffer = &buffer[written..];
		}

		Ok(())
	}

	pub unsafe fn flush(&self) -> Result<(), EfiStatus> {
		if self.handle.is_null() {
			return Err(EFI_INVALID_PARAMETER);
		}

		let status = ((*self.handle).flush)(self.handle);

		if efi_error(status) {
			Err(status)
		} else {
			Ok(())
		}
	}

	pub unsafe fn close(mut self) -> Result<(), EfiStatus> {
		let handle = core::mem::replace(
			&mut self.handle,
			core::ptr::null_mut(),
		);

		if handle.is_null() {
			return Err(EFI_INVALID_PARAMETER);
		}

		let status = ((*handle).close)(handle);

		if efi_error(status) {
			Err(status)
		} else {
			Ok(())
		}
	}

	pub unsafe fn open_create(
		&self,
		path: &mut [EfiChar16],
	) -> Result<FileHandle, EfiStatus> {
		self.open(
			path,
			EFI_FILE_MODE_READ
				| EFI_FILE_MODE_WRITE
				| EFI_FILE_MODE_CREATE,
		)
	}

	unsafe fn open(
		&self,
		path: &mut [EfiChar16],
		mode: u64,
	) -> Result<FileHandle, EfiStatus> {
		if self.handle.is_null() || path.last() != Some(&0) {
			return Err(EFI_INVALID_PARAMETER);
		}

		let mut new_handle = core::ptr::null_mut();

		let status = ((*self.handle).open)(
			self.handle,
			&mut new_handle,
			path.as_mut_ptr(),
			mode,
			0,
		);

		if efi_error(status) {
			return Err(status);
		}

		FileHandle::new(new_handle)
			.ok_or(EFI_INVALID_PARAMETER)
	}

    pub unsafe fn file_size(&self, boot_services: &BootServices) -> Result<usize, EfiStatus> {
        if self.handle.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        let mut capacity = 512usize;

        for _ in 0..3 {
            let mut buffer = PoolBuffer::new(boot_services, EFI_LOADER_DATA, capacity)?;

            let mut info_size = capacity;

            let status = ((*self.handle).get_info)(
                self.handle,
                &EFI_FILE_INFO_ID,
                &mut info_size,
                buffer.as_mut_ptr(),
            );

            if status == EFI_BUFFER_TOO_SMALL {
                if info_size <= capacity {
                    return Err(EFI_LOAD_ERROR);
                }

                capacity = info_size;
                continue;
            }

            if efi_error(status) {
                return Err(status);
            }

            let min_size = core::mem::offset_of!(EfiFileInfo, file_name);

            if info_size < min_size || info_size > capacity {
                return Err(EFI_LOAD_ERROR);
            }

            let info = buffer.as_mut_ptr().cast::<EfiFileInfo>();

            let file_size = core::ptr::addr_of!((*info).file_size).read_unaligned();

            return usize::try_from(file_size).map_err(|_| EFI_LOAD_ERROR);
        }

        Err(EFI_BUFFER_TOO_SMALL)
    }
    pub unsafe fn read(&self, buffer: &mut [u8]) -> Result<usize, EfiStatus> {
        if self.handle.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        let mut buffer_size = buffer.len();

        let status = ((*self.handle).read)(
            self.handle,
            &mut buffer_size,
            buffer.as_mut_ptr() as *mut EfiVoid,
        );

        if efi_error(status) {
            return Err(status);
        }

        if buffer_size > buffer.len() {
            return Err(EFI_LOAD_ERROR);
        }

        Ok(buffer_size)
    }
    pub unsafe fn set_position(&self, position: u64) -> Result<(), EfiStatus> {
        if self.handle.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        let status = ((*self.handle).set_position)(self.handle, position);

        if efi_error(status) {
            return Err(status);
        }

        Ok(())
    }
    pub unsafe fn read_all(&self, buffer: &mut [u8]) -> Result<usize, EfiStatus> {
        let mut total_read = 0;

        while total_read < buffer.len() {
            let bytes_read = self.read(&mut buffer[total_read..])?;

            if bytes_read == 0 {
                break;
            }

            total_read += bytes_read;
        }

        Ok(total_read)
    }
}

impl Drop for FileHandle {
    fn drop(&mut self) {
        let handle = core::mem::replace(&mut self.handle, core::ptr::null_mut());

        if !handle.is_null() {
            let _ = unsafe { ((*handle).close)(handle) };
        }
    }
}
