use crate::{crc32, uefi::*};
use crate::crc32::Crc32;

pub const REPORT_NAME_LENGTH: usize = 23;

pub type ReportName = [u8; REPORT_NAME_LENGTH];

pub struct ReportWriter {
    file: FileHandle,

    buffer: [u8; 4096],
    used: usize,

    bytes_written: usize,
    error: Option<EfiStatus>,
	crc: Crc32,
}

#[derive(Clone, Copy)]
pub struct ReportDigest {
    pub bytes_written: usize,
    pub crc32: u32,
}

impl ReportWriter {
    pub fn new(file: FileHandle) -> Self {
        Self {
            file,

            buffer: [0; 4096],
            used: 0,

            bytes_written: 0,
            error: None,
			crc: Crc32::new(),
        }
    }

    pub fn status(&self) -> Result<(), EfiStatus> {
        match self.error {
            Some(status) => Err(status),
            None => Ok(()),
        }
    }

    fn flush_buffer(&mut self) -> Result<(), EfiStatus> {
		self.status()?;

		if self.used == 0 {
			return Ok(());
		}

		let bytes = &self.buffer[..self.used];

		unsafe {
			self.file.write_all(bytes)?;
		}

		self.crc.update(bytes);

		self.bytes_written += self.used;
		self.used = 0;

		Ok(())
	}

    pub fn write_text(&mut self, text: &str) {
        if self.error.is_some() {
            return;
        }

        let mut bytes = text.as_bytes();

        while !bytes.is_empty() {
            let available = self.buffer.len() - self.used;
            let count = available.min(bytes.len());

            self.buffer[self.used..self.used + count]
                .copy_from_slice(&bytes[..count]);

            self.used += count;
            bytes = &bytes[count..];

            if self.used == self.buffer.len() {
                if let Err(status) = self.flush_buffer() {
                    self.error = Some(status);
                    return;
                }
            }
        }
    }

    pub fn finish(mut self) -> Result<ReportDigest, EfiStatus> {
		self.flush_buffer()?;

		let digest = ReportDigest {
			bytes_written: self.bytes_written,
			crc32: self.crc.finish(),
		};

		unsafe {
			self.file.flush()?;
			self.file.close()?;
		}

		Ok(digest)
	}
}

pub fn verify_report(
    boot_services: &BootServices,
    image_handle: EfiHandle,
    name: &ReportName,
    expected: &ReportDigest,
) -> Result<(), EfiStatus> {
    let root = open_boot_volume(
        boot_services,
        image_handle,
    )?;

    let mut path = [0u16; REPORT_NAME_LENGTH + 1];

    for (index, &byte) in name.iter().enumerate() {
        path[index] = byte as u16;
    }

    let file = unsafe {
        root.open_read(&mut path)?
    };

    let actual_size = unsafe {
        file.file_size(boot_services)?
    };

    if actual_size != expected.bytes_written {
        return Err(EFI_LOAD_ERROR);
    }

    unsafe {
        file.set_position(0)?;
    }

    let mut buffer = [0u8; 4096];
    let mut crc = Crc32::new();

    let mut remaining = expected.bytes_written;

    while remaining != 0 {
        let count = remaining.min(buffer.len());

        let read = unsafe {
            file.read(&mut buffer[..count])?
        };

        if read == 0 {
            return Err(EFI_LOAD_ERROR);
        }

        crc.update(&buffer[..read]);

        remaining -= read;
    }

    // Verify that we have actually reached EOF.
    let mut extra = [0u8; 1];

    if unsafe { file.read(&mut extra)? } != 0 {
        return Err(EFI_LOAD_ERROR);
    }

    if crc.finish() != expected.crc32 {
        return Err(EFI_LOAD_ERROR);
    }

    unsafe {
        file.close()?;
    }

    Ok(())
}

fn open_boot_volume(
    boot_services: &BootServices,
    image_handle: EfiHandle,
) -> Result<FileHandle, EfiStatus> {
    unsafe {
        let image =
            boot_services.handle_protocol::<EfiLoadedImageProtocol>(
                image_handle,
                &EFI_LOADED_IMAGE_PROTOCOL_GUID,
            )?;

        if image.is_null() {
            return Err(EFI_LOAD_ERROR);
        }

        let device = (*image).device_handle;

        if device.is_null() {
            return Err(EFI_LOAD_ERROR);
        }

        let protocol =
            boot_services.handle_protocol::<EfiSimpleFileSystemProtocol>(
                device,
                &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
            )?;

        let filesystem =
            SimpleFileSystem::new(protocol).ok_or(EFI_LOAD_ERROR)?;

        filesystem.open_volume()
    }
}

pub fn create_report(
    boot_services: &BootServices,
    image_handle: EfiHandle,
) -> Result<(ReportName, ReportWriter), EfiStatus> {
    let root = open_boot_volume(
        boot_services,
        image_handle,
    )?;

    for index in 0..1000usize {
        let mut name = *b"sentinel-report-000.txt";

        name[16] = b'0' + ((index / 100) % 10) as u8;
        name[17] = b'0' + ((index / 10) % 10) as u8;
        name[18] = b'0' + (index % 10) as u8;

        let mut path = [0u16; REPORT_NAME_LENGTH + 1];

        for (index, &byte) in name.iter().enumerate() {
            path[index] = byte as u16;
        }

        match unsafe { root.open_read(&mut path) } {
            Ok(existing) => {
                drop(existing);
                continue;
            }

            Err(EFI_NOT_FOUND) => {}

            Err(status) => return Err(status),
        }

        let file = unsafe {
            root.open_create(&mut path)?
        };

        // Additional protection against overwriting
        // a file that already contains data.
        if unsafe { file.file_size(boot_services)? } != 0 {
            drop(file);
            continue;
        }

        unsafe {
            file.set_position(0)?;
        }

        return Ok((
            name,
            ReportWriter::new(file),
        ));
    }

    Err(EFI_LOAD_ERROR)
}