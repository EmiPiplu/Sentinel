use crate::handoff_data::HandoffData;
use crate::initrd::InitrdImage;
use crate::loader::LoadedKernel;
use crate::paging::AddressSpace;
use crate::stack::KernelStack;
use crate::uefi::console::Console;
use core::arch::asm;
use crate::boot_protocol;
use crate::uefi::{EFI_LOAD_ERROR, EFI_PAGE_SIZE};
use crate::memory_types::{Pat, Mtrrs};

use crate::boot_info::{BootInfo, FramebufferInfo, BOOT_INFO_VERSION, DIRECT_MAP_OFFSET};
use crate::uefi::{BootServices, EfiHandle, EfiStatus, EFI_INVALID_PARAMETER};

const MAX_EXIT_BOOT_SERVICES_ATTEMPTS: usize = 3;
const USE_V2_TEST_HANDOFF: bool = true;

use crate::transition::Transition;

type KernelEntry = extern "sysv64" fn(*const BootInfo) -> !;

fn halt_forever() -> ! {
    unsafe {
        asm!("cli", "2:", "hlt", "jmp 2b", options(noreturn, nostack),);
    }
}

pub unsafe fn exit_boot_services_and_jump(
    image_handle: EfiHandle,
    boot_services: &BootServices,
    console: &mut Console,
    loaded_kernel: &LoadedKernel,
    framebuffer: FramebufferInfo,
    rsdp_addr: u64,
    kernel_stack: &KernelStack,
    handoff_data: &HandoffData,
    initrd: &InitrdImage,
    address_space: &AddressSpace,
    transition: &Transition,
    pat: &Pat,
    mtrrs: &Mtrrs,
    physical_bits: u8,
) -> EfiStatus {
    console.write_line("Preparing final boot handoff...");
    console.write_line("Getting memory map and exiting UEFI boot services...");

    if !USE_V2_TEST_HANDOFF {
        console.write_line(
            "Legacy handoff does not support sparse mappings."
        );

        return EFI_LOAD_ERROR;
    }

    let buffer = core::slice::from_raw_parts_mut(
            handoff_data.boot_info_physical as *mut u8,
            handoff_data.boot_info_capacity,
        );


    let mut attempt = 0usize;

    

    for attempt in 1..=MAX_EXIT_BOOT_SERVICES_ATTEMPTS {
        
        let memory_map = match boot_services.get_memory_map_into(
            handoff_data.memory_map_physical as *mut _,
            handoff_data.memory_map_capacity,
        ) {
            Ok(memory_map) => memory_map,

            Err(status) => {
                if attempt == 1 {
                    console.write_line("Failed to get final memory map.");

                    return status;
                }

                halt_forever();
            }
        };

        if memory_map.size > handoff_data.memory_map_capacity {
            halt_forever();
        }

       if boot_protocol::write_boot_block(
            buffer,
            handoff_data.boot_info_physical,
            handoff_data.boot_info_virtual,
            loaded_kernel,
            kernel_stack,
            address_space,
            handoff_data,
            initrd,
            &framebuffer,
            pat,
            mtrrs,
            physical_bits,
            &memory_map,
            transition
        ).is_err() {
            halt_forever()
        }


        if !USE_V2_TEST_HANDOFF {
 
            let boot_info_ptr = handoff_data.boot_info_physical as *mut BootInfo;
                *boot_info_ptr = BootInfo {
                    boot_info_version: BOOT_INFO_VERSION,
                    boot_info_size: core::mem::size_of::<BootInfo>(),

                    memory_map: handoff_data.memory_map_virtual as *const u8,
                    memory_map_size: memory_map.size,
                    memory_map_descriptor_size: memory_map.descriptor_size,
                    memory_map_descriptor_version: memory_map.descriptor_version,

                    framebuffer,
                    kernel_physical_start: loaded_kernel.physical_start,
                    kernel_physical_end: loaded_kernel.physical_end,
                    kernel_virtual_start: loaded_kernel.virtual_start,
                    kernel_virtual_end: loaded_kernel.virtual_end,

                    rsdp_addr,

                    kernel_stack_physical_start: kernel_stack.physical_start,
                    kernel_stack_physical_end: kernel_stack.physical_end,
                    kernel_stack_virtual_start: kernel_stack.virtual_start,
                    kernel_stack_virtual_end: kernel_stack.virtual_end,

                    pml4_physical_address: address_space.pml4_physical_address(),
                    direct_map_offset: DIRECT_MAP_OFFSET,
                    direct_map_size: address_space.direct_map_size(),

                    boot_info_physical_address: handoff_data.boot_info_physical,
                    boot_info_virtual_address: handoff_data.boot_info_virtual,

                    memory_map_physical_address: handoff_data.memory_map_physical,
                    memory_map_virtual_address: handoff_data.memory_map_virtual,
                    memory_map_capacity: handoff_data.memory_map_capacity,

                    initrd_physical_start: initrd.physical_start,
                    initrd_physical_end: initrd.physical_end,
                    initrd_virtual_start: initrd.virtual_start,
                    initrd_virtual_end: initrd.virtual_end,
                    initrd_size: initrd.size,
                };
            
        }

        

        let exit_status = boot_services.exit_boot_services(image_handle, memory_map.key);

        match exit_status {
            Ok(()) => {
                transition.enter(
                    address_space.pml4_physical_address(),
                    loaded_kernel.entry_address,
                    handoff_data.boot_info_virtual as *const u8,
                    kernel_stack.virtual_end,
                );
            }

            Err(EFI_INVALID_PARAMETER) => {
                // The memory map key may be stale.
                // Retry without using other firmware protocols.
                continue;
            }

            Err(_) => {
                halt_forever();
            }
        }
    }

    halt_forever();
}