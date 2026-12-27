use super::guid::EfiGuid;
use super::memory::{
    EfiAllocatePages, EfiAllocatePool, EfiExitBootServices, EfiFreePages, EfiFreePool,
    EfiGetMemoryMap, EfiMemoryDescriptor, EfiMemoryType, MemoryMap, EFI_ALLOCATE_ADDRESS,
    EFI_ALLOCATE_ANY_PAGES, EFI_ALLOCATE_MAX_ADDRESS, EFI_LOADER_DATA,
};
use super::status::{efi_error, EFI_BUFFER_TOO_SMALL, EFI_INVALID_PARAMETER, EFI_LOAD_ERROR};
use super::system_table::EfiSystemTable;
use super::types::*;

pub type EfiLocateProtocol = unsafe extern "efiapi" fn(
    protocol: *const EfiGuid,
    registration: *mut EfiVoid,
    interface: *mut *mut EfiVoid,
) -> EfiStatus;

pub type EfiSetWatchdogTimer = unsafe extern "efiapi" fn(
    timeout: usize,
    watchdog_code: u64,
    data_size: usize,
    watchdog_data: *mut EfiChar16,
) -> EfiStatus;

pub type EfiLocateHandleBuffer = unsafe extern "efiapi" fn(
    search_type: u32,
    protocol: *const EfiGuid,
    search_key: *mut EfiVoid,
    number_of_handles: *mut usize,
    buffer: *mut *mut EfiHandle,
) -> EfiStatus;

pub type EfiProtocolsPerHandle = unsafe extern "efiapi" fn(
    handle: EfiHandle,
    protocol_buffer: *mut *mut *mut EfiGuid,
    protocol_buffer_count: *mut usize,
) -> EfiStatus;

const ALL_HANDLES: u32 = 0;
const BY_PROTOCOL: u32 = 2;

pub type EfiHandleProtocol = unsafe extern "efiapi" fn(
    handle: EfiHandle,
    protocol: *const EfiGuid,
    interface: *mut *mut EfiVoid,
) -> EfiStatus;

pub type EfiWaitForEvent = unsafe extern "efiapi" fn(
    number_of_events: usize,
    events: *mut EfiEvent,
    index: *mut usize,
) -> EfiStatus;

#[repr(C)]
pub struct EfiBootServices {
    pub hdr: EfiTableHeader,

    // Task Priority Services
    pub raise_tpl: usize,
    pub restore_tpl: usize,

    // Memory Services
    pub allocate_pages: EfiAllocatePages,
    pub free_pages: EfiFreePages,
    pub get_memory_map: EfiGetMemoryMap,
    pub allocate_pool: EfiAllocatePool,
    pub free_pool: EfiFreePool,

    // Event & Timer Services
    pub create_event: usize,
    pub set_timer: usize,
    pub wait_for_event: EfiWaitForEvent,
    pub signal_event: usize,
    pub close_event: usize,
    pub check_event: usize,

    // Protocol Handler Services
    pub install_protocol_interface: usize,
    pub reinstall_protocol_interface: usize,
    pub uninstall_protocol_interface: usize,
    pub handle_protocol: EfiHandleProtocol,

    pub reserved: usize,
    pub register_protocol_notify: usize,
    pub locate_handle: usize,
    pub locate_device_path: usize,
    pub install_configuration_table: usize,

    pub load_image: usize,
    pub start_image: usize,
    pub exit: usize,
    pub unload_image: usize,
    pub exit_boot_services: EfiExitBootServices,

    pub get_next_monotonic_count: usize,
    pub stall: usize,
    pub set_watchdog_timer: EfiSetWatchdogTimer,

    pub connect_controller: usize,
    pub disconnect_controller: usize,

    pub open_protocol: usize,
    pub close_protocol: usize,
    pub open_protocol_information: usize,

    pub protocols_per_handle: EfiProtocolsPerHandle,
    pub locate_handle_buffer: EfiLocateHandleBuffer,
    pub locate_protocol: EfiLocateProtocol,
}

const _: () = {
    assert!(
        core::mem::offset_of!(
            EfiBootServices,
            protocols_per_handle
        ) == 304
    );

    assert!(
        core::mem::offset_of!(
            EfiBootServices,
            locate_handle_buffer
        ) == 312
    );
};

pub struct HandleBuffer<'bs> {
    boot_services: &'bs BootServices,
    ptr: *mut EfiHandle,
    count: usize,
}

impl HandleBuffer<'_> {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> Option<EfiHandle> {
        if index >= self.count {
            return None;
        }

        let handle = unsafe { *self.ptr.add(index) };

        if handle.is_null() {
            None
        } else {
            Some(handle)
        }
    }
}

impl Drop for HandleBuffer<'_> {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            let _ = unsafe { self.boot_services.free_pool(self.ptr.cast()) };
        }
    }
}

#[must_use]
pub struct ProtocolBuffer<'bs> {
    boot_services: &'bs BootServices,
    ptr: *mut *mut EfiGuid,
    count: usize,
}

impl ProtocolBuffer<'_> {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn get(&self, index: usize) -> Option<EfiGuid> {
        if index >= self.count {
            return None;
        }

        let guid = unsafe {
            self.ptr.add(index).read_unaligned()
        };

        if guid.is_null() {
            return None;
        }

        Some(unsafe {
            guid.read_unaligned()
        })
    }

    pub fn contains(&self, guid: &EfiGuid) -> bool {
        for index in 0..self.count {
            if self.get(index).as_ref() == Some(guid) {
                return true;
            }
        }

        false
    }
}

impl Drop for ProtocolBuffer<'_> {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            let _ = unsafe {
                self.boot_services.free_pool(
                    self.ptr.cast()
                )
            };
        }
    }
}

pub struct BootServices {
    table: *mut EfiBootServices,
}

/// Owns a temporary UEFI pool allocation.
///
/// Must be dropped before attempting ExitBootServices.
pub struct PoolBuffer<'bs> {
    boot_services: &'bs BootServices,
    ptr: *mut EfiVoid,
    len: usize,
}

impl<'bs> PoolBuffer<'bs> {
    pub unsafe fn new(
        boot_services: &'bs BootServices,
        memory_type: EfiMemoryType,
        len: usize,
    ) -> Result<Self, EfiStatus> {
        if len == 0 || len > isize::MAX as usize {
            return Err(EFI_INVALID_PARAMETER);
        }

        let ptr = boot_services.allocate_pool(memory_type, len)?;

        core::ptr::write_bytes(ptr.cast::<u8>(), 0, len);

        Ok(Self {
            boot_services,
            ptr,
            len,
        })
    }

	pub fn as_slice(&self) -> &[u8] {
		unsafe {
			core::slice::from_raw_parts(
				self.ptr.cast::<u8>(),
				self.len,
			)
		}
	}

    pub fn as_mut_ptr(&mut self) -> *mut EfiVoid {
        self.ptr
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(self.ptr.cast::<u8>(), self.len) }
    }
}

impl Drop for PoolBuffer<'_> {
    fn drop(&mut self) {
        let _ = unsafe { self.boot_services.free_pool(self.ptr) };
    }
}

/// Owns a UEFI physical page allocation.
///
/// Must be dropped or explicitly relinquished before
/// attempting ExitBootServices.
#[must_use]
pub struct PageAllocation<'bs> {
    boot_services: &'bs BootServices,
    address: EfiPhysicalAddress,
    pages: usize,
}

impl<'bs> PageAllocation<'bs> {
    pub unsafe fn allocate_at(
        boot_services: &'bs BootServices,
        memory_type: EfiMemoryType,
        address: EfiPhysicalAddress,
        pages: usize,
    ) -> Result<Self, EfiStatus> {
        let address = boot_services.allocate_pages_at(memory_type, address, pages)?;

        Ok(Self {
            boot_services,
            address,
            pages,
        })
    }

    pub unsafe fn allocate(
        boot_services: &'bs BootServices,
        memory_type: EfiMemoryType,
        pages: usize,
    ) -> Result<Self, EfiStatus> {
        let address = boot_services.allocate_pages(memory_type, pages)?;

        Ok(Self {
            boot_services,
            address,
            pages,
        })
    }

    pub fn address(&self) -> EfiPhysicalAddress {
        self.address
    }

    pub fn pages(&self) -> usize {
        self.pages
    }

    /// Relinquishes ownership without freeing the pages.
    ///
    /// The caller becomes responsible for their lifetime.
    pub fn into_raw(self) -> (EfiPhysicalAddress, usize) {
        let address = self.address;
        let pages = self.pages;

        core::mem::forget(self);

        (address, pages)
    }
}

impl Drop for PageAllocation<'_> {
    fn drop(&mut self) {
        let _ = unsafe { self.boot_services.free_pages(self.address, self.pages) };
    }
}

impl BootServices {
    pub unsafe fn from_system_table(system_table: *mut EfiSystemTable) -> Option<Self> {
        if system_table.is_null() {
            return None;
        }

        let table = (*system_table).boot_services;

        if table.is_null() {
            return None;
        }

        Some(Self { table })
    }
    pub fn locate_handles(
		&self,
		protocol: &EfiGuid,
	) -> Result<HandleBuffer<'_>, EfiStatus> {
		self.locate_handle_buffer(
			BY_PROTOCOL,
			protocol,
		)
	}

	pub fn locate_all_handles(
		&self,
	) -> Result<HandleBuffer<'_>, EfiStatus> {
		self.locate_handle_buffer(
			ALL_HANDLES,
			core::ptr::null(),
		)
	}

	fn locate_handle_buffer(
		&self,
		search_type: u32,
		protocol: *const EfiGuid,
	) -> Result<HandleBuffer<'_>, EfiStatus> {
		let mut count = 0usize;

		let mut buffer: *mut EfiHandle =
			core::ptr::null_mut();

		let status = unsafe {
			((*self.table).locate_handle_buffer)(
				search_type,
				protocol,
				core::ptr::null_mut(),
				&mut count,
				&mut buffer,
			)
		};

		if efi_error(status) {
			return Err(status);
		}

		let result = HandleBuffer {
			boot_services: self,
			ptr: buffer,
			count,
		};

		if count >
			isize::MAX as usize
				/ core::mem::size_of::<EfiHandle>()
			|| (count != 0 && buffer.is_null())
		{
			return Err(EFI_LOAD_ERROR);
		}

		Ok(result)
	}

	pub fn protocols_per_handle(
		&self,
		handle: EfiHandle,
	) -> Result<ProtocolBuffer<'_>, EfiStatus> {
		if handle.is_null() {
			return Err(EFI_INVALID_PARAMETER);
		}

		let mut count = 0usize;

		let mut buffer: *mut *mut EfiGuid =
			core::ptr::null_mut();

		let status = unsafe {
			((*self.table).protocols_per_handle)(
				handle,
				&mut buffer,
				&mut count,
			)
		};

		if efi_error(status) {
			return Err(status);
		}

		let result = ProtocolBuffer {
			boot_services: self,
			ptr: buffer,
			count,
		};

		if count >
			isize::MAX as usize
				/ core::mem::size_of::<*mut EfiGuid>()
			|| (count != 0 && buffer.is_null())
		{
			return Err(EFI_LOAD_ERROR);
		}

		Ok(result)
	}
    pub fn disable_watchdog(&self) -> Result<(), EfiStatus> {
        let status = unsafe { ((*self.table).set_watchdog_timer)(0, 0, 0, core::ptr::null_mut()) };

        if efi_error(status) {
            Err(status)
        } else {
            Ok(())
        }
    }
    pub unsafe fn allocate_pages_at(
        &self,
        memory_type: EfiMemoryType,
        address: EfiPhysicalAddress,
        pages: usize,
    ) -> Result<EfiPhysicalAddress, EfiStatus> {
        if pages == 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        let mut memory = address;

        let status =
            ((*self.table).allocate_pages)(EFI_ALLOCATE_ADDRESS, memory_type, pages, &mut memory);

        if efi_error(status) {
            return Err(status);
        }

        if memory != address {
            return Err(EFI_INVALID_PARAMETER);
        }

        Ok(memory)
    }
    pub unsafe fn allocate_pages(
        &self,
        memory_type: EfiMemoryType,
        pages: usize,
    ) -> Result<EfiPhysicalAddress, EfiStatus> {
        if pages == 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        let mut memory: EfiPhysicalAddress = 0;

        let status =
            ((*self.table).allocate_pages)(EFI_ALLOCATE_ANY_PAGES, memory_type, pages, &mut memory);

        if efi_error(status) {
            return Err(status);
        }

        if memory == 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        Ok(memory)
    }
    pub unsafe fn allocate_pages_below(
        &self,
        memory_type: EfiMemoryType,
        pages: usize,
        max_address: EfiPhysicalAddress,
    ) -> Result<EfiPhysicalAddress, EfiStatus> {
        if pages == 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        let mut memory = max_address;

        let status = ((*self.table).allocate_pages)(
            EFI_ALLOCATE_MAX_ADDRESS,
            memory_type,
            pages,
            &mut memory,
        );

        if efi_error(status) {
            return Err(status);
        }

        if memory == 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        Ok(memory)
    }
    pub unsafe fn free_pages(
        &self,
        address: EfiPhysicalAddress,
        pages: usize,
    ) -> Result<(), EfiStatus> {
        if pages == 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        let status = ((*self.table).free_pages)(address, pages);

        if efi_error(status) {
            return Err(status);
        }

        Ok(())
    }
    pub unsafe fn handle_protocol<T>(
        &self,
        handle: EfiHandle,
        protocol: &EfiGuid,
    ) -> Result<*mut T, EfiStatus> {
        if handle.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        let mut interface: *mut EfiVoid = core::ptr::null_mut();

        let status =
            ((*self.table).handle_protocol)(handle, protocol as *const EfiGuid, &mut interface);

        if efi_error(status) {
            return Err(status);
        }

        if interface.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        Ok(interface as *mut T)
    }
    pub unsafe fn allocate_pool(
        &self,
        memory_type: EfiMemoryType,
        size: usize,
    ) -> Result<*mut EfiVoid, EfiStatus> {
        if size == 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        let mut buffer: *mut EfiVoid = core::ptr::null_mut();

        let status = ((*self.table).allocate_pool)(memory_type, size, &mut buffer);

        if efi_error(status) {
            return Err(status);
        }

        if buffer.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        Ok(buffer)
    }
    pub unsafe fn free_pool(&self, buffer: *mut EfiVoid) -> Result<(), EfiStatus> {
        if buffer.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        let status = ((*self.table).free_pool)(buffer);

        if efi_error(status) {
            return Err(status);
        }

        Ok(())
    }

    pub fn wait_for_event(&self, event: EfiEvent) -> Result<(), EfiStatus> {
        let mut events = [event];
        let mut index = 0usize;

        let status = unsafe {
            ((*self.table).wait_for_event)(events.len(), events.as_mut_ptr(), &mut index)
        };

        if efi_error(status) {
            Err(status)
        } else {
            Ok(())
        }
    }

    pub unsafe fn get_memory_map(&self) -> Result<MemoryMap, EfiStatus> {
        let mut memory_map_size = 0usize;
        let mut map_key = 0usize;
        let mut descriptor_size = 0usize;
        let mut descriptor_version = 0u32;

        let status = ((*self.table).get_memory_map)(
            &mut memory_map_size,
            core::ptr::null_mut(),
            &mut map_key,
            &mut descriptor_size,
            &mut descriptor_version,
        );

        if status != EFI_BUFFER_TOO_SMALL {
            if efi_error(status) {
                return Err(status);
            }

            return Err(EFI_LOAD_ERROR);
        }

        if descriptor_size == 0 {
            descriptor_size = core::mem::size_of::<EfiMemoryDescriptor>();
        }

        let extra_size = match descriptor_size.checked_mul(16) {
            Some(size) => size,
            None => return Err(EFI_LOAD_ERROR),
        };

        memory_map_size = match memory_map_size.checked_add(extra_size) {
            Some(size) => size,
            None => return Err(EFI_LOAD_ERROR),
        };

        for _ in 0..3 {
            let buffer = self.allocate_pool(EFI_LOADER_DATA, memory_map_size)?;

            let mut actual_size = memory_map_size;

            let status = ((*self.table).get_memory_map)(
                &mut actual_size,
                buffer as *mut EfiMemoryDescriptor,
                &mut map_key,
                &mut descriptor_size,
                &mut descriptor_version,
            );

            if status == EFI_BUFFER_TOO_SMALL {
                let _ = self.free_pool(buffer);

                memory_map_size = match actual_size.checked_add(extra_size) {
                    Some(size) => size,
                    None => return Err(EFI_LOAD_ERROR),
                };

                continue;
            }

            if efi_error(status) {
                let _ = self.free_pool(buffer);
                return Err(status);
            }

            return Ok(MemoryMap {
                buffer,
                size: actual_size,
                key: map_key,
                descriptor_size,
                descriptor_version,
            });
        }

        Err(EFI_BUFFER_TOO_SMALL)
    }
    pub unsafe fn get_memory_map_into(
        &self,
        buffer: *mut EfiVoid,
        capacity: usize,
    ) -> Result<MemoryMap, EfiStatus> {
        if buffer.is_null() || capacity == 0 {
            return Err(EFI_INVALID_PARAMETER);
        }

        let mut memory_map_size = capacity;
        let mut map_key = 0usize;
        let mut descriptor_size = 0usize;
        let mut descriptor_version = 0u32;

        let status = ((*self.table).get_memory_map)(
            &mut memory_map_size,
            buffer as *mut EfiMemoryDescriptor,
            &mut map_key,
            &mut descriptor_size,
            &mut descriptor_version,
        );

        if efi_error(status) {
            return Err(status);
        }

        Ok(MemoryMap {
            buffer,
            size: memory_map_size,
            key: map_key,
            descriptor_size,
            descriptor_version,
        })
    }
    pub unsafe fn exit_boot_services(
        &self,
        image_handle: EfiHandle,
        map_key: usize,
    ) -> Result<(), EfiStatus> {
        let status = ((*self.table).exit_boot_services)(image_handle, map_key);

        if efi_error(status) {
            return Err(status);
        }

        Ok(())
    }
    pub unsafe fn locate_protocol<T>(&self, protocol: &EfiGuid) -> Result<*mut T, EfiStatus> {
        let mut interface: *mut EfiVoid = core::ptr::null_mut();

        let status = ((*self.table).locate_protocol)(
            protocol as *const EfiGuid,
            core::ptr::null_mut(),
            &mut interface,
        );

        if efi_error(status) {
            return Err(status);
        }

        if interface.is_null() {
            return Err(EFI_INVALID_PARAMETER);
        }

        Ok(interface as *mut T)
    }
}
