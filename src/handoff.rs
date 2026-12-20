use crate::boot_protocol;
use crate::handoff_data::HandoffData;
use crate::initrd::InitrdImage;
use crate::loader::LoadedKernel;
use crate::memory_types::{Mtrrs, Pat};
use crate::paging::AddressSpace;
use crate::stack::KernelStack;
use crate::uefi::console::Console;
use core::arch::asm;

use crate::boot_info::{BootInfo, FramebufferInfo};
use crate::uefi::{BootServices, EfiHandle, EfiStatus, EFI_INVALID_PARAMETER};

const MAX_EXIT_BOOT_SERVICES_ATTEMPTS: usize = 3;

use crate::transition::Transition;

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
    framebuffer: Option<&FramebufferInfo>,
    kernel_stack: &KernelStack,
    handoff_data: &HandoffData,
    address_space: &AddressSpace,
    transition: &Transition,
    pat: &Pat,
    mtrrs: &Mtrrs,
    physical_bits: u8,
    initrd: Option<&InitrdImage>,
    topology: Option<&[u8]>,
	acpi_root: Option<&[u8]>,
) -> EfiStatus {
    console.write_line("Preparing final boot handoff...");
    console.write_line("Getting memory map and exiting UEFI boot services...");

    let buffer = core::slice::from_raw_parts_mut(
        handoff_data.boot_info_physical as *mut u8,
        handoff_data.boot_info_capacity,
    );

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
            pat,
            mtrrs,
            physical_bits,
            &memory_map,
            transition,
            framebuffer,
            initrd,
            topology,
			acpi_root
        )
        .is_err()
        {
            halt_forever()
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
