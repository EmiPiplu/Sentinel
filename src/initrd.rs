use crate::boot_info::INITRD_VIRTUAL_BASE;
use crate::uefi::console::Console;
use crate::uefi::{
    BootServices, EfiChar16, EfiStatus, FileHandle, EFI_LOADER_DATA, EFI_LOAD_ERROR, EFI_PAGE_SIZE,
};
use crate::uefi::{
    EfiHandle,
    EfiLoadedImageProtocol,
    EfiSimpleFileSystemProtocol,
    PoolBuffer,
    SimpleFileSystem,
    EFI_LOADED_IMAGE_PROTOCOL_GUID,
    EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
};
pub struct InitrdImage {
    pub physical_start: u64,
    pub physical_end: u64,

    pub virtual_start: u64,
    pub virtual_end: u64,

    pub size: usize,
    pub capacity: usize,
}

pub unsafe fn read_diagnostic_archive<'bs>(
    boot_services: &'bs BootServices,
    image_handle: EfiHandle,
) -> Result<PoolBuffer<'bs>, EfiStatus> {
    let loaded_image =
        boot_services.handle_protocol::<EfiLoadedImageProtocol>(
            image_handle,
            &EFI_LOADED_IMAGE_PROTOCOL_GUID,
        )?;

    let device_handle = (*loaded_image).device_handle;

    if device_handle.is_null() {
        return Err(EFI_LOAD_ERROR);
    }

    let protocol =
        boot_services.handle_protocol::<EfiSimpleFileSystemProtocol>(
            device_handle,
            &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
        )?;

    let filesystem =
        SimpleFileSystem::new(protocol).ok_or(EFI_LOAD_ERROR)?;

    let root = filesystem.open_volume()?;

    let mut path: [EfiChar16; 11] = [
        'i' as EfiChar16,
        'n' as EfiChar16,
        'i' as EfiChar16,
        't' as EfiChar16,
        'r' as EfiChar16,
        'd' as EfiChar16,
        '.' as EfiChar16,
        'i' as EfiChar16,
        'm' as EfiChar16,
        'g' as EfiChar16,
        0,
    ];

    let file = root.open_read(&mut path)?;

    let size = file.file_size(boot_services)?;

    const MAX_INITRD_SIZE: usize = 16 * 1024 * 1024;

    if size == 0 || size > MAX_INITRD_SIZE {
        return Err(EFI_LOAD_ERROR);
    }

    let mut buffer =
        PoolBuffer::new(
            boot_services,
            EFI_LOADER_DATA,
            size,
        )?;

    file.set_position(0)?;

    let bytes_read = file.read_all(buffer.as_mut_slice())?;

    if bytes_read != size {
        return Err(EFI_LOAD_ERROR);
    }

    Ok(buffer)
}

pub unsafe fn load_initrd(
    boot_services: &BootServices,
    root: &FileHandle,
    console: &mut Console,
) -> Result<InitrdImage, EfiStatus> {
    console.write_line("Opening initrd.img...");

    let mut path: [EfiChar16; 11] = [
        'i' as EfiChar16,
        'n' as EfiChar16,
        'i' as EfiChar16,
        't' as EfiChar16,
        'r' as EfiChar16,
        'd' as EfiChar16,
        '.' as EfiChar16,
        'i' as EfiChar16,
        'm' as EfiChar16,
        'g' as EfiChar16,
        0,
    ];

    let initrd_file = root.open_read(&mut path)?;

    console.write_line("Opened initrd.img.");
    console.write_line("Getting initrd size...");

    let initrd_size = initrd_file.file_size(boot_services)?;

    const MAX_INITRD_SIZE: usize =
        16 * 1024 * 1024;

    if initrd_size > MAX_INITRD_SIZE {
        console.write_line("Initrd exceeds size limit.");

        return Err(EFI_LOAD_ERROR);
    }

    if initrd_size == 0 {
        console.write_line("initrd.img is empty.");
        return Err(EFI_LOAD_ERROR);
    }

    console.write_str("initrd.img size: ");
    console.write_u64_dec(initrd_size as u64);
    console.write_line(" bytes.");

    let pages = pages_for_size(initrd_size)?;
    let capacity = pages
        .checked_mul(EFI_PAGE_SIZE as usize)
        .ok_or(EFI_LOAD_ERROR)?;

    console.write_str("Allocating initrd pages: ");
    console.write_u64_dec(pages as u64);
    console.write_line("");

    let physical_start = boot_services.allocate_pages(EFI_LOADER_DATA, pages)?;

    let result = (|| -> Result<InitrdImage, EfiStatus> {
        let physical_end = physical_start
            .checked_add(capacity as u64)
            .ok_or(EFI_LOAD_ERROR)?;

        let virtual_start = INITRD_VIRTUAL_BASE;

        let virtual_end = virtual_start
            .checked_add(capacity as u64)
            .ok_or(EFI_LOAD_ERROR)?;

        if capacity > isize::MAX as usize {
            return Err(EFI_LOAD_ERROR);
        }

        core::ptr::write_bytes(physical_start as *mut u8, 0, capacity);

        let buffer = core::slice::from_raw_parts_mut(physical_start as *mut u8, initrd_size);

        initrd_file.set_position(0)?;

        console.write_line("Reading initrd.img...");

        let bytes_read = initrd_file.read_all(buffer)?;

        if bytes_read != initrd_size {
            console.write_line("Failed to read full initrd.img.");

            return Err(EFI_LOAD_ERROR);
        }

        Ok(InitrdImage {
            physical_start,
            physical_end,
            virtual_start,
            virtual_end,
            size: initrd_size,
            capacity,
        })
    })();

    if result.is_err() {
        let _ = boot_services.free_pages(physical_start, pages);
    }

    if result.is_ok() {
        console.write_line("Loaded initrd.img.");
    }

    result
}

fn pages_for_size(size: usize) -> Result<usize, EfiStatus> {
    let page_size = EFI_PAGE_SIZE as usize;

    let pages = size.checked_add(page_size - 1).ok_or(EFI_LOAD_ERROR)? / page_size;

    if pages == 0 {
        return Err(EFI_LOAD_ERROR);
    }

    Ok(pages)
}
