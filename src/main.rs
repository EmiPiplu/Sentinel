#![no_std]
#![no_main]

use core::panic::PanicInfo;

mod acpi;
mod boot_info;
mod cache;
mod memory_types;
mod cpu;
mod acpi_gas;
mod fadt;
mod pci;
mod boot_protocol;
mod cpu_state;
mod transition;
mod diagnostics;
mod elf;
mod firmware;
mod handoff;
mod handoff_data;
mod initrd;
mod madt;
mod mcfg;
mod acpi_diagnostics;
mod loader;
mod paging;
mod stack;
mod smbios;
mod topology;
mod uefi;
mod memory_diagnostics;
mod virtualisation;

use diagnostics::MenuAction;
use uefi::input::Keyboard;

use uefi::console::Console;
use uefi::{
    BootServices, EfiChar16, EfiGraphicsOutputProtocol, EfiHandle, EfiLoadedImageProtocol,
    EfiStatus, EfiSystemTable, GraphicsOutput, PoolBuffer, SimpleFileSystem,
    EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID, EFI_LOADED_IMAGE_PROTOCOL_GUID, EFI_LOADER_DATA,
    EFI_LOAD_ERROR, EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID, EFI_SUCCESS,
};

#[no_mangle]
pub extern "efiapi" fn efi_main(
    image_handle: EfiHandle,
    system_table: *mut EfiSystemTable,
) -> EfiStatus {
    let mut console = match unsafe { Console::from_system_table(system_table) } {
        Some(console) => console,
        None => return EFI_LOAD_ERROR,
    };

    console.reset();
    console.clear();

    console.write_line("Testing Boot Protocol v2");

    if !boot_protocol::self_test() {
        console.write_line("Boot protocol test FAILED");
        return EFI_LOAD_ERROR;
    }

    console.write_line("Boot protocol test PASSED");

    console.write_line("Finding Boot Services");

    let boot_services = match unsafe { BootServices::from_system_table(system_table) } {
        Some(boot_services) => boot_services,
        None => {
            console.write_line("Failed to find boot services.");
            return EFI_LOAD_ERROR;
        }
    };

    if let Err(status) = boot_services.disable_watchdog() {
        console.write_line("Failed to disable watchdog.");
        return status;
    }

    let keyboard = match unsafe { Keyboard::from_system_table(system_table) } {
        Some(keyboard) => keyboard,

        None => {
            console.write_line("Keyboard unavailable.");
            return EFI_LOAD_ERROR;
        }
    };

    let cpu_features = cpu::CpuFeatures::detect();

    match diagnostics::run(
        &mut console,
        &keyboard,
        &boot_services,
        &cpu_features,
        system_table,
    ) {
        Ok(MenuAction::Boot) => {}

        Ok(MenuAction::Exit) => {
            return EFI_SUCCESS;
        }

        Err(status) => {
            console.write_line("Diagnostics failed.");
            return status;
        }
    }

    console.write_line("Finding Loaded Image Protocol from image handle");

    let loaded_image = match unsafe {
        boot_services.handle_protocol::<EfiLoadedImageProtocol>(
            image_handle,
            &EFI_LOADED_IMAGE_PROTOCOL_GUID,
        )
    } {
        Ok(loaded_image) => loaded_image,
        Err(status) => {
            console.write_line("Failed to get loaded image protocol.");
            return status;
        }
    };

    let device_handle = unsafe { (*loaded_image).device_handle };

    if device_handle.is_null() {
        console.write_line("Loaded image has no device handle.");
        return EFI_LOAD_ERROR;
    }

    console.write_line("Finding simple file system protocol");

    let simple_file_system_protocol = match unsafe {
        boot_services.handle_protocol::<uefi::EfiSimpleFileSystemProtocol>(
            device_handle,
            &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
        )
    } {
        Ok(protocol) => protocol,
        Err(status) => {
            console.write_line("Failed to get simple file system protocol.");
            return status;
        }
    };

    let simple_file_system = match unsafe { SimpleFileSystem::new(simple_file_system_protocol) } {
        Some(simple_file_system) => simple_file_system,
        None => {
            console.write_line("Simple file system protocol was null.");
            return EFI_LOAD_ERROR;
        }
    };

    let root = match unsafe { simple_file_system.open_volume() } {
        Ok(root) => root,
        Err(status) => {
            console.write_line("Failed to open boot volume.");
            return status;
        }
    };

    let mut kernel_path: [EfiChar16; 11] = [
        'k' as EfiChar16,
        'e' as EfiChar16,
        'r' as EfiChar16,
        'n' as EfiChar16,
        'e' as EfiChar16,
        'l' as EfiChar16,
        '.' as EfiChar16,
        'e' as EfiChar16,
        'l' as EfiChar16,
        'f' as EfiChar16,
        0,
    ];

    let kernel_file = match unsafe { root.open_read(&mut kernel_path) } {
        Ok(file) => file,
        Err(status) => {
            console.write_line("Failed to open kernel.elf.");
            return status;
        }
    };

    console.write_line("Opened kernel.elf.");

    console.write_line("Getting kernel.elf file size...");

    let kernel_size = match unsafe { kernel_file.file_size(&boot_services) } {
        Ok(size) => size,
        Err(status) => {
            console.write_line("Failed to get kernel.elf file size.");
            return status;
        }
    };

    if kernel_size == 0 {
        console.write_line("kernel.elf is empty.");

        return EFI_LOAD_ERROR;
    }

    console.write_str("kernel.elf size: ");
    console.write_u64_dec(kernel_size as u64);
    console.write_line(" bytes.");

    console.write_line("Allocating memory for kernel.elf...");

    let mut kernel_buffer =
        match unsafe { PoolBuffer::new(&boot_services, EFI_LOADER_DATA, kernel_size) } {
            Ok(buffer) => buffer,
            Err(status) => {
                console.write_line("Failed to allocate kernel buffer.");
                return status;
            }
        };

    console.write_line("Allocated kernel buffer.");

    let kernel_slice = kernel_buffer.as_mut_slice();

    let set_position_result = unsafe { kernel_file.set_position(0) };

    if let Err(status) = set_position_result {
        console.write_line("Failed to reset kernel file position.");
        return status;
    }

    console.write_line("Reading full kernel.elf...");

    let bytes_read = match unsafe { kernel_file.read_all(kernel_slice) } {
        Ok(bytes_read) => bytes_read,
        Err(status) => {
            console.write_line("Failed to read kernel.elf.");
            return status;
        }
    };

    console.write_str("Read ");
    console.write_u64_dec(bytes_read as u64);
    console.write_line(" bytes from kernel.elf.");

    if bytes_read != kernel_size {
        console.write_line("Did not read the full kernel file.");
        return EFI_LOAD_ERROR;
    }

    console.write_line("Full kernel file is now in memory.");

    let loaded_kernel = match loader::load_kernel_elf(&boot_services, &mut console, kernel_slice) {
        Ok(loaded_kernel) => loaded_kernel,
        Err(status) => {
            console.write_line("Failed to load kernel ELF.");
            return status;
        }
    };

    console.write_str("Kernel entry point is ");
    console.write_u64_hex(loaded_kernel.entry_address);
    console.write_line("");

    console.write_str("Loaded PT_LOAD segments: ");
    console.write_u64_dec(loaded_kernel.load_segment_count as u64);
    console.write_line("");

    let initrd = match unsafe { initrd::load_initrd(&boot_services, &root, &mut console) } {
        Ok(initrd) => initrd,
        Err(status) => {
            console.write_line("Failed to load initrd.img.");

            return status;
        }
    };

    console.write_str("Initrd physical range: ");
    console.write_u64_hex(initrd.physical_start);
    console.write_str(" - ");
    console.write_u64_hex(initrd.physical_end);
    console.write_line("");

    console.write_str("Initrd virtual range: ");
    console.write_u64_hex(initrd.virtual_start);
    console.write_str(" - ");
    console.write_u64_hex(initrd.virtual_end);
    console.write_line("");

    console.write_str("Initrd usable size: ");
    console.write_u64_dec(initrd.size as u64);
    console.write_line(" bytes.");

    // Release all temporary filesystem resources
    // while UEFI boot services are still available.

    drop(kernel_buffer);
    drop(kernel_file);
    drop(root);

    console.write_line("Raw ELF file buffer freed.");

    console.write_line("Locating Graphics Output Protocol...");

    let graphics_protocol = match unsafe {
        boot_services
            .locate_protocol::<EfiGraphicsOutputProtocol>(&EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID)
    } {
        Ok(protocol) => protocol,
        Err(status) => {
            console.write_line("Failed to locate Graphics Output Protocol.");

            return status;
        }
    };

    let graphics_output = match unsafe { GraphicsOutput::new(graphics_protocol) } {
        Some(graphics_output) => graphics_output,
        None => {
            console.write_line("Graphics Output Protocol pointer was null.");

            return EFI_LOAD_ERROR;
        }
    };

    let mut framebuffer = match unsafe { graphics_output.framebuffer_info() } {
        Some(framebuffer) => framebuffer,
        None => {
            console.write_line("Failed to get framebuffer information.");

            return EFI_LOAD_ERROR;
        }
    };

    console.write_line("Framebuffer information discovered.");

    console.write_str("Framebuffer base: ");
    console.write_u64_hex(framebuffer.base as u64);
    console.write_line("");

    console.write_str("Framebuffer size: ");
    console.write_u64_dec(framebuffer.size as u64);
    console.write_line(" bytes");

    console.write_str("Resolution: ");
    console.write_u64_dec(framebuffer.width as u64);
    console.write_str("x");
    console.write_u64_dec(framebuffer.height as u64);
    console.write_line("");

    console.write_str("Pixels per scan line: ");
    console.write_u64_dec(framebuffer.pixels_per_scan_line as u64);
    console.write_line("");

    console.write_str("Pixel format: ");
    console.write_u64_dec(framebuffer.pixel_format as u64);
    console.write_line("");

    console.write_line("Finding ACPI RSDP...");

    let acpi_rsdp_address = match unsafe { acpi::find_rsdp(system_table) } {
        Some(address) => address,
        None => {
            console.write_line("Failed to find ACPI RSDP.");

            return EFI_LOAD_ERROR;
        }
    };

    console.write_str("ACPI RSDP found at ");
    console.write_u64_hex(acpi_rsdp_address);
    console.write_line("");

    console.write_line("Checking paging protection support...");

    if !cpu_features.nx {
        console.write_line("CPU does not support NX.");
        return EFI_LOAD_ERROR;
    }

    let efer = unsafe {
        cpu_state::read_msr(0xC000_0080)
    };

    let cr0 = cpu_state::read_cr0();
    let cr4 = cpu_state::read_cr4();

    if efer & (1 << 11) == 0 {
        console.write_line("NXE is not enabled.");
        return EFI_LOAD_ERROR;
    }

    if cr0 & (1 << 16) == 0 {
        console.write_line("Write protection is not enabled.");
        return EFI_LOAD_ERROR;
    }

    if cr4 & (
        (1 << 12) | // LA57
        (1 << 17) | // PCIDE
        (1 << 23)   // CET
    ) != 0 {
        console.write_line("Unsupported paging configuration.");
        return EFI_LOAD_ERROR;
    }

    console.write_line("Paging protection checks PASSED.");

    let pat = match unsafe {
        memory_types::Pat::capture()
    } {
        Some(pat) => pat,

        None => {
            console.write_line("PAT unavailable.");
            return EFI_LOAD_ERROR;
        }
    };

    let mtrrs = match unsafe {
        memory_types::Mtrrs::capture()
    } {
        Some(mtrrs) => mtrrs,

        None => {
            console.write_line("MTRRs unavailable.");
            return EFI_LOAD_ERROR;
        }
    };

    memory_types::dump(
        &mut console,
        &pat,
        &mtrrs,
    );

    if pat.memory_type(0) != Some(6)
        || pat.memory_type(3) != Some(0)
    {
        console.write_line(
            "Unsupported bootstrap PAT layout."
        );

        return EFI_LOAD_ERROR;
    }

    if memory_types::global_cache_disabled() {
        console.write_line(
            "Unsupported global cache configuration."
        );

        return EFI_LOAD_ERROR;
    }

    console.write_line("Creating bootloader page tables...");

    let mut address_space = match unsafe { paging::AddressSpace::new(&boot_services) } {
        Ok(address_space) => address_space,
        Err(status) => {
            console.write_line("Failed to create address space.");

            return status;
        }
    };



    console.write_line("Mapping kernel virtual addresses...");

    if let Err(status) = unsafe { address_space.map_kernel(&boot_services, &loaded_kernel) } {
        console.write_line("Failed to map kernel virtual addresses.");

        return status;
    }

    console.write_line("Bootloader page tables are ready.");

    console.write_line("Allocating kernel stack...");

    let kernel_stack = match unsafe { stack::KernelStack::allocate(&boot_services) } {
        Ok(stack) => stack,
        Err(status) => {
            console.write_line("Failed to allocate kernel stack.");

            return status;
        }
    };

    console.write_str("Kernel stack physical range: ");
    console.write_u64_hex(kernel_stack.physical_start);
    console.write_str(" - ");
    console.write_u64_hex(kernel_stack.physical_end);
    console.write_line("");

    console.write_str("Kernel stack virtual range: ");
    console.write_u64_hex(kernel_stack.virtual_start);
    console.write_str(" - ");
    console.write_u64_hex(kernel_stack.virtual_end);
    console.write_line("");

    console.write_line("Allocating handoff data pages...");

    let handoff_data = match unsafe { handoff_data::HandoffData::allocate(&boot_services) } {
        Ok(data) => data,
        Err(status) => {
            console.write_line("Failed to allocate handoff data pages.");

            return status;
        }
    };

    console.write_line(
        "Obtaining preliminary memory map..."
    );

    let preliminary_map = match unsafe {
        boot_services.get_memory_map_into(
            handoff_data.memory_map_physical as *mut _,
            handoff_data.memory_map_capacity,
        )
    } {
        Ok(map) => map,

        Err(status) => {
            console.write_line(
                "Failed to obtain preliminary memory map."
            );

            return status;
        }
    };

    console.write_str("Memory descriptors: ");
    console.write_u64_dec(
        preliminary_map.descriptor_count() as u64
    );
    console.write_line("");

    let physical_bits =
        match cpu_features.physical_address_bits {
            Some(bits) => bits,

            None => {
                console.write_line(
                    "Physical address width unavailable."
                );

                return EFI_LOAD_ERROR;
            }
        };

    console.write_line("Constructing sparse direct map...");

    let first_large = match unsafe {
        address_space.map_direct_physical_memory(
            &boot_services,
            &preliminary_map,
            physical_bits,
            &framebuffer,
        )
    } {
        Ok(first_large) => first_large,

        Err(status) => {
            console.write_line(
                "Failed to construct sparse direct map."
            );

            return status;
        }
    };

    console.write_line("Sparse direct map constructed.");

    console.write_line("Mapping kernel stack high...");

    if let Err(status) = unsafe { address_space.map_kernel_stack(&boot_services, &kernel_stack) } {
        console.write_line("Failed to map kernel stack.");

        return status;
    }

    console.write_line("Mapping handoff data high...");

    if let Err(status) = unsafe { address_space.map_handoff_data(&boot_services, &handoff_data) } {
        console.write_line("Failed to map handoff data.");

        return status;
    }

    console.write_line("Mapping framebuffer high...");

    if let Err(status) =
        unsafe { address_space.map_framebuffer_high(&boot_services, &mut framebuffer) }
    {
        console.write_line("Failed to map framebuffer high.");

        return status;
    }

    console.write_line("Mapping initrd high...");

    if let Err(status) = unsafe { address_space.map_initrd(&boot_services, &initrd) } {
        console.write_line("Failed to map initrd.");

        return status;
    }

    

    console.write_line("Protecting boot memory aliases...");

    if let Err(status) = unsafe {
        address_space.protect_boot_aliases(
            &boot_services,
            &loaded_kernel,
            &kernel_stack,
            &handoff_data,
            &initrd,
        )
    } {
        console.write_line("Failed to protect boot aliases.");

        return status;
    }

    console.write_line("Boot alias protection complete.");

    console.write_line("Allocating transition environment...");

    let transition = match unsafe {
        transition::Transition::allocate(
            &boot_services,
            &mut console,
        )
    } {
        Ok(transition) => transition,

        Err(status) => {
            console.write_line(
                "Failed to allocate transition environment."
            );

            console.write_str("EFI status: ");
            console.write_u64_hex(status as u64);
            console.write_line("");

            return status;
        }
    };

    console.write_line(
        "Mapping dedicated transition environment..."
    );

    if let Err(status) = unsafe {
        address_space.map_transition(
            &boot_services,
            &transition,
        )
    } {
        console.write_line(
            "Failed to map transition environment."
        );

        return status;
    }

    console.write_line(
        "Transition mappings complete."
    );

    console.write_line(
        "Validating transition address space..."
    );

    if let Err(status) = unsafe {
        address_space.validate_transition_mappings(
            &transition,
        )
    } {
        console.write_line(
            "Transition mapping validation FAILED."
        );

        return status;
    }

    console.write_line(
        "Transition mapping validation PASSED."
    );

    console.write_line(
        "Validating page-table accessibility..."
    );

    let table_count = match unsafe {
        address_space.validate_page_table_access()
    } {
        Ok(count) => count,

        Err(status) => {
            console.write_line(
                "Page-table accessibility check FAILED."
            );

            return status;
        }
    };

    console.write_str("Accessible page tables: ");
    console.write_u64_dec(table_count);
    console.write_line("");

    console.write_line(
        "Page-table accessibility check PASSED."
    );

    console.write_line(
        "Resolving effective mapping types..."
    );

    let mut wb_bytes = 0u64;
    let mut uc_bytes = 0u64;
    let mut mapping_count = 0u64;

    let result = unsafe {
        address_space.walk_effective_mappings(
            &pat,
            &mtrrs,
            physical_bits,
            |mapping| {
                match mapping.cache_type {
                    0 => uc_bytes += mapping.length,
                    3 => wb_bytes += mapping.length,
                    _ => return Err(EFI_LOAD_ERROR),
                }

                mapping_count += 1;

                Ok(())
            },
        )
    };

    if let Err(status) = result {
        console.write_line(
            "Effective mapping resolution FAILED."
        );

        return status;
    }

    console.write_str("  Effective ranges: ");
    console.write_u64_dec(mapping_count);
    console.write_line("");

    console.write_str("  Write-back bytes: ");
    console.write_u64_hex(wb_bytes);
    console.write_line("");

    console.write_str("  Uncacheable bytes: ");
    console.write_u64_hex(uc_bytes);
    console.write_line("");

    console.write_line(
        "Effective mapping resolution PASSED."
    );

    console.write_str("Transition code:  ");
    console.write_u64_hex(transition.code_start);
    console.write_line("");

    console.write_str("Transition size:  ");
    console.write_u64_hex(transition.code_size);
    console.write_line("");

    console.write_str("Transition stack: ");
    console.write_u64_hex(transition.stack_start);
    console.write_line("");

    console.write_str("Transition top:   ");
    console.write_u64_hex(transition.stack_end);
    console.write_line("");

    console.write_str("Transition descriptors: ");
    console.write_u64_hex(transition.descriptor_start);
    console.write_line("");

    console.write_str("Descriptor size: ");
    console.write_u64_hex(transition.descriptor_size());
    console.write_line("");

    console.write_str("BootInfo physical address: ");
    console.write_u64_hex(handoff_data.boot_info_physical);
    console.write_line("");

    console.write_str("BootInfo virtual address: ");
    console.write_u64_hex(handoff_data.boot_info_virtual);
    console.write_line("");

    console.write_str("Memory map physical address: ");
    console.write_u64_hex(handoff_data.memory_map_physical);
    console.write_line("");

    console.write_str("Memory map virtual address: ");
    console.write_u64_hex(handoff_data.memory_map_virtual);
    console.write_line("");

    return unsafe {
        handoff::exit_boot_services_and_jump(
            image_handle,
            &boot_services,
            &mut console,
            &loaded_kernel,
            framebuffer,
            acpi_rsdp_address,
            &kernel_stack,
            &handoff_data,
            &initrd,
            &address_space,
            &transition,
            &pat,
            &mtrrs,
            physical_bits,
        )
    };
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}
