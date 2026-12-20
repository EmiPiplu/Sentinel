use crate::boot_info::FramebufferInfo;
use crate::elf::{ELF_PROGRAM_FLAG_EXECUTE, ELF_PROGRAM_FLAG_WRITE};
use crate::initrd::InitrdImage;
use crate::loader::LoadedKernel;
use crate::memory_types::{effective_type, Mtrrs, Pat};
use crate::uefi::{
    align_down, BootServices, EfiStatus, EFI_LOADER_DATA, EFI_LOAD_ERROR, EFI_PAGE_SIZE,
};
use crate::uefi::{
    EfiMemoryDescriptor, MemoryMap, EFI_BOOT_SERVICES_CODE, EFI_BOOT_SERVICES_DATA,
    EFI_CONVENTIONAL_MEMORY, EFI_LOADER_CODE, EFI_MEMORY_MAPPED_IO_PORT_SPACE, EFI_MEMORY_RO,
    EFI_MEMORY_RP, EFI_MEMORY_RUNTIME, EFI_MEMORY_WB, EFI_MEMORY_WP, EFI_ACPI_RECLAIM_MEMORY,
	EFI_ACPI_MEMORY_NVS,
};
use crate::uefi::console::Console;

use crate::boot_info::{DIRECT_MAP_OFFSET, FRAMEBUFFER_VIRTUAL_BASE};
use crate::handoff_data::HandoffData;
use crate::stack::KernelStack;

const DIRECT_MAP_SIZE: u64 = 64 * 1024 * 1024 * 1024 * 1024;

const ENTRY_COUNT: usize = 512;

const PAGE_SIZE_4K: u64 = 4096;
const PAGE_SIZE_2M: u64 = 2 * 1024 * 1024;

const ENTRY_PRESENT: u64 = 1 << 0;
const ENTRY_WRITABLE: u64 = 1 << 1;
const ENTRY_HUGE_PAGE: u64 = 1 << 7;

const ADDRESS_MASK: u64 = 0x000F_FFFF_FFFF_F000;

const ENTRY_USER: u64 = 1 << 2;
const ENTRY_NO_EXECUTE: u64 = 1 << 63;

pub const MAPPING_READ: u32 = 1 << 0;
pub const MAPPING_WRITE: u32 = 1 << 1;
pub const MAPPING_EXECUTE: u32 = 1 << 2;
pub const MAPPING_USER: u32 = 1 << 3;

const ENTRY_PAT_4K: u64 = 1 << 7;
const ENTRY_PAT_2M: u64 = 1 << 12;

use crate::transition::Transition;

pub struct EffectiveMapping {
    pub physical_start: u64,
    pub virtual_start: u64,
    pub length: u64,
    pub flags: u32,
    pub cache_type: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct MappingRange {
    pub physical_start: u64,
    pub virtual_start: u64,
    pub length: u64,

    pub flags: u32,
    pub pat_index: u32,
}

fn canonicalize_48(address: u64) -> u64 {
    ((address << 16) as i64 >> 16) as u64
}

fn is_canonical_48(address: u64) -> bool {
    canonicalize_48(address) == address
}

unsafe fn walk_table(
    table: *const PageTable,
    level: u32,
    virtual_prefix: u64,
    inherited_flags: u32,
    visit: &mut impl FnMut(MappingRange) -> Result<(), EfiStatus>,
) -> Result<(), EfiStatus> {
    let shift = 12 + (level - 1) * 9;

    for index in 0..ENTRY_COUNT {
        let entry = (*table).entries[index];

        if entry & ENTRY_PRESENT == 0 {
            continue;
        }

        let virtual_address = virtual_prefix | ((index as u64) << shift);

        let mut flags = inherited_flags;

        if entry & ENTRY_WRITABLE == 0 {
            flags &= !MAPPING_WRITE;
        }

        if entry & ENTRY_NO_EXECUTE != 0 {
            flags &= !MAPPING_EXECUTE;
        }

        if entry & ENTRY_USER == 0 {
            flags &= !MAPPING_USER;
        }

        let huge = level > 1 && entry & ENTRY_HUGE_PAGE != 0;

        if level == 4 && huge {
            return Err(EFI_LOAD_ERROR);
        }

        if level == 1 || huge {
            let length = 1u64 << shift;

            let physical_address = (entry & ADDRESS_MASK) & !(length - 1);

            let pat_bit = if level == 1 { 7 } else { 12 };

            let pat_index =
                (((entry >> pat_bit) & 1) << 2) | (((entry >> 4) & 1) << 1) | ((entry >> 3) & 1);

            visit(MappingRange {
                physical_start: physical_address,
                virtual_start: canonicalize_48(virtual_address),
                length,
                flags,
                pat_index: pat_index as u32,
            })?;
        } else {
            let next_table = (entry & ADDRESS_MASK) as *const PageTable;

            if next_table.is_null() {
                return Err(EFI_LOAD_ERROR);
            }

            walk_table(next_table, level - 1, virtual_address, flags, visit)?;
        }
    }

    Ok(())
}

unsafe fn visit_table_pages(
    table: *const PageTable,
    level: u64,
    visitor: &mut impl FnMut(u64) -> Result<(), EfiStatus>,
) -> Result<(), EfiStatus> {
    if table.is_null() || table as u64 & 0xFFF != 0 || !(1..=4).contains(&level) {
        return Err(EFI_LOAD_ERROR);
    }

    visitor(table as u64)?;

    if level == 1 {
        return Ok(());
    }

    for &entry in &(*table).entries {
        if entry & ENTRY_PRESENT == 0 {
            continue;
        }

        if entry & ENTRY_HUGE_PAGE != 0 {
            if level == 4 {
                return Err(EFI_LOAD_ERROR);
            }

            // Large leaf, not another page table.
            continue;
        }

        let child = (entry & ADDRESS_MASK) as *const PageTable;

        visit_table_pages(child, level - 1, visitor)?;
    }

    Ok(())
}

fn is_acpi_map_candidate(
    descriptor: &EfiMemoryDescriptor,
) -> bool {
    matches!(
        descriptor.memory_type,
        EFI_ACPI_RECLAIM_MEMORY
            | EFI_ACPI_MEMORY_NVS
    )
    && descriptor.attribute & EFI_MEMORY_WB != 0
    && descriptor.attribute
        & (EFI_MEMORY_RP | EFI_MEMORY_RUNTIME) == 0
}

fn is_direct_map_candidate(descriptor: &EfiMemoryDescriptor) -> bool {
    let ram_type = matches!(
        descriptor.memory_type,
        EFI_LOADER_CODE
            | EFI_LOADER_DATA
            | EFI_BOOT_SERVICES_CODE
            | EFI_BOOT_SERVICES_DATA
            | EFI_CONVENTIONAL_MEMORY
    );

    let excluded_attributes = EFI_MEMORY_RUNTIME | EFI_MEMORY_RP | EFI_MEMORY_RO | EFI_MEMORY_WP;

    ram_type
        && descriptor.attribute & EFI_MEMORY_WB != 0
        && descriptor.attribute & excluded_attributes == 0
}

fn descriptor_end(descriptor: &EfiMemoryDescriptor, physical_limit: u64) -> Result<u64, EfiStatus> {
    if descriptor.physical_start & (PAGE_SIZE_4K - 1) != 0 {
        return Err(EFI_LOAD_ERROR);
    }

    if descriptor.number_of_pages == 0 {
        return Err(EFI_LOAD_ERROR);
    }

    let length = descriptor
        .number_of_pages
        .checked_mul(PAGE_SIZE_4K)
        .ok_or(EFI_LOAD_ERROR)?;

    let end = descriptor
        .physical_start
        .checked_add(length)
        .ok_or(EFI_LOAD_ERROR)?;

    if end > physical_limit {
        return Err(EFI_LOAD_ERROR);
    }

    Ok(end)
}

impl MappingRange {
    fn can_merge(&self, next: &Self) -> bool {
        self.flags == next.flags
            && self.pat_index == next.pat_index
            && self.physical_start.checked_add(self.length) == Some(next.physical_start)
            && self.virtual_start.checked_add(self.length) == Some(next.virtual_start)
            && self.length.checked_add(next.length).is_some()
    }
}

unsafe fn split_2mib_page(
    boot_services: &BootServices,
    entry: &mut u64,
) -> Result<*mut PageTable, EfiStatus> {
    let old = *entry;

    if old & ENTRY_PRESENT == 0 || old & ENTRY_HUGE_PAGE == 0 {
        return Err(EFI_LOAD_ERROR);
    }

    let physical_base = (old & ADDRESS_MASK) & !(PAGE_SIZE_2M - 1);

    let mut flags = old & !ADDRESS_MASK & !ENTRY_HUGE_PAGE;

    // Translate the large-page PAT bit into
    // its equivalent 4 KiB page-table position.
    if old & ENTRY_PAT_2M != 0 {
        flags |= ENTRY_PAT_4K;
    }

    let table = allocate_zeroed_table(boot_services)?;

    for index in 0..ENTRY_COUNT {
        let physical = physical_base + index as u64 * PAGE_SIZE_4K;

        (*table).entries[index] = physical | flags;
    }

    *entry = (table as u64 & ADDRESS_MASK) | ENTRY_PRESENT | ENTRY_WRITABLE | (old & ENTRY_USER);

    Ok(table)
}

#[repr(C, align(4096))]
struct PageTable {
    entries: [u64; ENTRY_COUNT],
}

pub struct AddressSpace {
    pml4: *mut PageTable,
}

impl AddressSpace {
    pub unsafe fn walk_page_tables(
        &self,
        mut visitor: impl FnMut(u64) -> Result<(), EfiStatus>,
    ) -> Result<(), EfiStatus> {
        visit_table_pages(self.pml4, 4, &mut visitor)
    }

    pub unsafe fn walk_effective_mappings(
        &self,
        pat: &Pat,
        mtrrs: &Mtrrs,
        physical_bits: u8,
        mut visitor: impl FnMut(EffectiveMapping) -> Result<(), EfiStatus>,
    ) -> Result<(), EfiStatus> {
        self.walk_mappings(|mapping| {
            let pat_type = pat.memory_type(mapping.pat_index).ok_or(EFI_LOAD_ERROR)?;

            let end = mapping
                .physical_start
                .checked_add(mapping.length)
                .ok_or(EFI_LOAD_ERROR)?;

            let mut physical = mapping.physical_start;

            while physical < end {
                let (mtrr_type, boundary) = mtrrs
                    .type_at(physical, physical_bits)
                    .ok_or(EFI_LOAD_ERROR)?;

                let cache_type = effective_type(pat_type, mtrr_type).ok_or(EFI_LOAD_ERROR)?;

                let range_end = end.min(boundary);

                if range_end <= physical {
                    return Err(EFI_LOAD_ERROR);
                }

                let offset = physical - mapping.physical_start;

                visitor(EffectiveMapping {
                    physical_start: physical,

                    virtual_start: mapping.virtual_start + offset,

                    length: range_end - physical,

                    flags: mapping.flags,
                    cache_type,
                })?;

                physical = range_end;
            }

            Ok(())
        })
    }

    unsafe fn lookup_mapping(&self, virtual_address: u64) -> Option<(u64, u32)> {
        if !is_canonical_48(virtual_address) {
            return None;
        }

        let mut table = self.pml4;

        let mut flags = MAPPING_READ | MAPPING_WRITE | MAPPING_EXECUTE | MAPPING_USER;

        for level in (1..=4u64).rev() {
            let shift = 12 + (level - 1) * 9;

            let index = table_index(virtual_address, shift);

            let entry = (*table).entries[index];

            if entry & ENTRY_PRESENT == 0 {
                return None;
            }

            if entry & ENTRY_WRITABLE == 0 {
                flags &= !MAPPING_WRITE;
            }

            if entry & ENTRY_NO_EXECUTE != 0 {
                flags &= !MAPPING_EXECUTE;
            }

            if entry & ENTRY_USER == 0 {
                flags &= !MAPPING_USER;
            }

            let huge = level > 1 && entry & ENTRY_HUGE_PAGE != 0;

            if level == 4 && huge {
                return None;
            }

            if level == 1 || huge {
                let mask = (1u64 << shift) - 1;

                let physical = (entry & ADDRESS_MASK & !mask) | (virtual_address & mask);

                return Some((physical, flags));
            }

            table = (entry & ADDRESS_MASK) as *mut PageTable;

            if table.is_null() {
                return None;
            }
        }

        None
    }

    pub unsafe fn walk_mappings(
        &self,
        mut visit: impl FnMut(MappingRange) -> Result<(), EfiStatus>,
    ) -> Result<(), EfiStatus> {
        let mut pending: Option<MappingRange> = None;

        walk_table(
            self.pml4,
            4,
            0,
            MAPPING_READ | MAPPING_WRITE | MAPPING_EXECUTE | MAPPING_USER,
            &mut |mapping| {
                if let Some(mut previous) = pending.take() {
                    if previous.can_merge(&mapping) {
                        previous.length += mapping.length;

                        pending = Some(previous);

                        return Ok(());
                    }

                    visit(previous)?;
                }

                pending = Some(mapping);

                Ok(())
            },
        )?;

        if let Some(mapping) = pending {
            visit(mapping)?;
        }

        Ok(())
    }
    pub unsafe fn new(boot_services: &BootServices) -> Result<Self, EfiStatus> {
        let pml4 = allocate_zeroed_table(boot_services)?;

        Ok(Self { pml4 })
    }

    pub unsafe fn protect_boot_aliases(
        &mut self,
        boot_services: &BootServices,
        kernel: &LoadedKernel,
        stack: &KernelStack,
        handoff_data: &HandoffData,
    ) -> Result<(), EfiStatus> {
        for segment in kernel.segments() {
            let writable = segment.flags & ELF_PROGRAM_FLAG_WRITE != 0;

            self.protect_direct_aliases(
                boot_services,
                segment.physical_start,
                segment.memory_size,
                writable,
            )?;
        }

        self.protect_direct_aliases(boot_services, stack.physical_start, stack.size(), true)?;

        self.protect_direct_aliases(
            boot_services,
            handoff_data.boot_info_physical,
            handoff_data.boot_info_capacity as u64,
            false,
        )?;

        self.protect_direct_aliases(
            boot_services,
            handoff_data.memory_map_physical,
            handoff_data.memory_map_capacity as u64,
            false,
        )?;

        Ok(())
    }

    unsafe fn protect_direct_aliases(
        &mut self,
        boot_services: &BootServices,
        physical_start: u64,
        size: u64,
        writable: bool,
    ) -> Result<(), EfiStatus> {
        if size == 0 {
            return Ok(());
        }

        let physical_end = physical_start.checked_add(size).ok_or(EFI_LOAD_ERROR)?;

        let start = align_down(physical_start, PAGE_SIZE_4K);

        let end = physical_end
            .checked_add(PAGE_SIZE_4K - 1)
            .ok_or(EFI_LOAD_ERROR)?
            & !(PAGE_SIZE_4K - 1);

        let mut physical = start;

        while physical < end {
            if physical < DIRECT_MAP_SIZE {
                let virtual_address = DIRECT_MAP_OFFSET + physical;

                if let Some((actual_physical, _)) = self.lookup_mapping(virtual_address) {
                    if actual_physical != physical {
                        return Err(EFI_LOAD_ERROR);
                    }

                    self.restrict_page(boot_services, virtual_address, physical, writable, false)?;
                }
            }

            physical += PAGE_SIZE_4K;
        }

        Ok(())
    }

    pub unsafe fn validate_page_table_access(&self) -> Result<u64, EfiStatus> {
        self.validate_table_access(self.pml4, 4)
    }

    unsafe fn validate_table_access(
        &self,
        table: *const PageTable,
        level: u64,
    ) -> Result<u64, EfiStatus> {
        let physical = table as u64;

        if physical == 0 || physical >= DIRECT_MAP_SIZE || physical & (PAGE_SIZE_4K - 1) != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let virtual_address = DIRECT_MAP_OFFSET + physical;

        let (actual, flags) = self.lookup_mapping(virtual_address).ok_or(EFI_LOAD_ERROR)?;

        if actual != physical || flags != (MAPPING_READ | MAPPING_WRITE) {
            return Err(EFI_LOAD_ERROR);
        }

        let mut count = 1u64;

        if level == 1 {
            return Ok(count);
        }

        for index in 0..ENTRY_COUNT {
            let entry = (*table).entries[index];

            if entry & ENTRY_PRESENT == 0 {
                continue;
            }

            if entry & ENTRY_HUGE_PAGE != 0 {
                if level == 4 {
                    return Err(EFI_LOAD_ERROR);
                }

                continue;
            }

            let child = (entry & ADDRESS_MASK) as *const PageTable;

            count = count
                .checked_add(self.validate_table_access(child, level - 1)?)
                .ok_or(EFI_LOAD_ERROR)?;
        }

        Ok(count)
    }

    unsafe fn existing_4k_leaf(
        &mut self,
        boot_services: &BootServices,
        virtual_address: u64,
    ) -> Result<*mut u64, EfiStatus> {
        let pml4_index = table_index(virtual_address, 39);
        let pdpt_index = table_index(virtual_address, 30);
        let pd_index = table_index(virtual_address, 21);
        let pt_index = table_index(virtual_address, 12);

        let pml4_entry = (*self.pml4).entries[pml4_index];

        if pml4_entry & ENTRY_PRESENT == 0 || pml4_entry & ENTRY_HUGE_PAGE != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let pdpt = (pml4_entry & ADDRESS_MASK) as *mut PageTable;

        let pdpt_entry = (*pdpt).entries[pdpt_index];

        if pdpt_entry & ENTRY_PRESENT == 0 || pdpt_entry & ENTRY_HUGE_PAGE != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let pd = (pdpt_entry & ADDRESS_MASK) as *mut PageTable;

        let pd_entry = &mut (*pd).entries[pd_index];

        if *pd_entry & ENTRY_PRESENT == 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let pt = if *pd_entry & ENTRY_HUGE_PAGE != 0 {
            split_2mib_page(boot_services, pd_entry)?
        } else {
            (*pd_entry & ADDRESS_MASK) as *mut PageTable
        };

        let leaf = &mut (*pt).entries[pt_index];

        if *leaf & ENTRY_PRESENT == 0 {
            return Err(EFI_LOAD_ERROR);
        }

        Ok(leaf as *mut u64)
    }

    unsafe fn restrict_page(
        &mut self,
        boot_services: &BootServices,
        virtual_address: u64,
        expected_physical: u64,
        writable: bool,
        executable: bool,
    ) -> Result<(), EfiStatus> {
        let leaf = self.existing_4k_leaf(boot_services, virtual_address)?;

        if *leaf & ADDRESS_MASK != expected_physical {
            return Err(EFI_LOAD_ERROR);
        }

        if !writable {
            *leaf &= !ENTRY_WRITABLE;
        }

        if !executable {
            *leaf |= ENTRY_NO_EXECUTE;
        }

        Ok(())
    }

    pub unsafe fn map_initrd(
        &mut self,
        boot_services: &BootServices,
        initrd: &InitrdImage,
    ) -> Result<(), EfiStatus> {
        self.map_range_4k(
            boot_services,
            initrd.virtual_start,
            initrd.physical_start,
            initrd.capacity as u64,
            ENTRY_PRESENT | ENTRY_NO_EXECUTE,
        )?;

        self.protect_direct_aliases(
            boot_services,
            initrd.physical_start,
            initrd.capacity as u64,
            false,
        )?;

        Ok(())
    }

    pub fn pml4_physical_address(&self) -> u64 {
        self.pml4 as u64
    }

    pub fn direct_map_size(&self) -> u64 {
        DIRECT_MAP_SIZE
    }

    pub unsafe fn map_kernel_stack(
        &mut self,
        boot_services: &BootServices,
        stack: &KernelStack,
    ) -> Result<(), EfiStatus> {
        self.map_range_4k(
            boot_services,
            stack.virtual_start,
            stack.physical_start,
            stack.size(),
            ENTRY_PRESENT | ENTRY_WRITABLE | ENTRY_NO_EXECUTE,
        )
    }

    pub unsafe fn map_handoff_data(
        &mut self,
        boot_services: &BootServices,
        handoff_data: &HandoffData,
    ) -> Result<(), EfiStatus> {
        self.map_range_4k(
            boot_services,
            handoff_data.boot_info_virtual,
            handoff_data.boot_info_physical,
            handoff_data.boot_info_capacity as u64,
            ENTRY_PRESENT | ENTRY_NO_EXECUTE,
        )?;

        self.map_range_4k(
            boot_services,
            handoff_data.memory_map_virtual,
            handoff_data.memory_map_physical,
            handoff_data.memory_map_capacity as u64,
            ENTRY_PRESENT | ENTRY_NO_EXECUTE,
        )
    }

    pub unsafe fn map_direct_physical_memory(
        &mut self,
        boot_services: &BootServices,
        memory_map: &MemoryMap,
        physical_bits: u8,
		include_acpi: bool,
    ) -> Result<Option<u64>, EfiStatus> {
        if !memory_map.validate_layout() || !(32..=52).contains(&physical_bits) {
            return Err(EFI_LOAD_ERROR);
        }

        let physical_limit = 1u64 << physical_bits;

        let map_limit = DIRECT_MAP_SIZE.min(physical_limit);

        let mut first_large = None;

        // Validate the descriptors before constructing mappings.
        for i in 0..memory_map.descriptor_count() {
            let descriptor = memory_map.descriptor(i).ok_or(EFI_LOAD_ERROR)?;

            if descriptor.memory_type == EFI_MEMORY_MAPPED_IO_PORT_SPACE {
                continue;
            }

            let end = descriptor_end(&descriptor, physical_limit)?;

            for j in 0..i {
                let previous = memory_map.descriptor(j).ok_or(EFI_LOAD_ERROR)?;

                if previous.memory_type == EFI_MEMORY_MAPPED_IO_PORT_SPACE {
                    continue;
                }

                let previous_end = descriptor_end(&previous, physical_limit)?;

                if descriptor.physical_start < previous_end && previous.physical_start < end {
                    return Err(EFI_LOAD_ERROR);
                }
            }
        }

        // Construct the direct RAM map.
        for i in 0..memory_map.descriptor_count() {
            let descriptor = memory_map.descriptor(i).ok_or(EFI_LOAD_ERROR)?;

            let acpi = include_acpi
				&& is_acpi_map_candidate(&descriptor);

			if !is_direct_map_candidate(&descriptor) && !acpi {
				continue;
			}

            let end = descriptor_end(&descriptor, physical_limit)?;

            // Leave physical page zero unmapped.
            let start = descriptor.physical_start.max(PAGE_SIZE_4K);

            let end = end.min(map_limit);

            if start >= end {
                continue;
            }

			let flags = ENTRY_PRESENT
			| ENTRY_NO_EXECUTE
			| if acpi {
				0
			} else {
				ENTRY_WRITABLE
			};

            self.map_direct_range(
				boot_services,
				start,
				end,
				&mut first_large,
				flags,
			)?;
        }

        Ok(first_large)
    }

	unsafe fn map_direct_range(
		&mut self,
		boot_services: &BootServices,
		start: u64,
		end: u64,
		first_large: &mut Option<u64>,
		flags: u64,
	) -> Result<(), EfiStatus> {
        let mut physical = start;
        while physical < end {
            let virtual_address = DIRECT_MAP_OFFSET + physical;

            let remaining = end - physical;

            if physical & (PAGE_SIZE_2M - 1) == 0 && remaining >= PAGE_SIZE_2M {
                self.map_2mib_page(boot_services, virtual_address, physical, flags)?;

                if first_large.is_none() {
                    *first_large = Some(physical);
                }

                physical += PAGE_SIZE_2M;
            } else {
                self.map_4k_page(boot_services, virtual_address, physical, flags)?;

                physical += PAGE_SIZE_4K;
            }
        }

        Ok(())
    }

    pub unsafe fn map_framebuffer_high(
        &mut self,
        boot_services: &BootServices,
        framebuffer: &mut FramebufferInfo,
        mtrrs: &Mtrrs,
        physical_bits: u8,
        console: &mut Console,
    ) -> Result<(), EfiStatus> {

        console.write_str("  Framebuffer physical: ");
        console.write_u64_hex(framebuffer.physical_base);
        console.write_line("");

        console.write_str("  GOP reported size:    ");
        console.write_u64_hex(framebuffer.size as u64);
        console.write_line("");

        let visible_size = framebuffer
            .pixels_per_scan_line
            .checked_mul(4)
            .and_then(|pitch| {
                pitch.checked_mul(framebuffer.height)
            })
            .ok_or(EFI_LOAD_ERROR)?;

        console.write_str("  Visible image size:   ");
        console.write_u64_hex(visible_size as u64);
        console.write_line("");
        
        if visible_size == 0 || visible_size > framebuffer.size {
            return Err(EFI_LOAD_ERROR);
        }
        let start = align_down(framebuffer.physical_base, PAGE_SIZE_4K);

        let offset = framebuffer.physical_base - start;

        let end = framebuffer
            .physical_base
            .checked_add(visible_size as u64)
            .and_then(|end| crate::uefi::align_up(end, PAGE_SIZE_4K))
            .ok_or(EFI_LOAD_ERROR)?;

        let length = end - start;

        if !(32..=52).contains(&physical_bits)
            || end > (1u64 << physical_bits)
            || length == 0
            || length > 64 * 1024 * 1024
        {
            return Err(EFI_LOAD_ERROR);
        }

        let mut physical = start;

        while physical < end {
            let (memory_type, boundary) =
                match mtrrs.type_at(physical, physical_bits) {
                    Some(result) => result,

                    None => {
                        console.write_str(
                            "  Unable to resolve MTRR at: "
                        );

                        console.write_u64_hex(physical);
                        console.write_line("");

                        return Err(EFI_LOAD_ERROR);
                    }
                };

            console.write_str("  Framebuffer MTRR type: ");
            console.write_line(
                crate::memory_types::type_name(memory_type)
            );

            if effective_type(0, memory_type) != Some(0)
                || boundary <= physical
            {
                console.write_line(
                    "  Framebuffer cache type rejected."
                );

                return Err(EFI_LOAD_ERROR);
            }

            physical = boundary.min(end);
        }

        self.walk_mappings(|mapping| {
            let mapped_end = mapping
                .physical_start
                .checked_add(mapping.length)
                .ok_or(EFI_LOAD_ERROR)?;

            if start < mapped_end && mapping.physical_start < end {
                console.write_line(
                    "  Framebuffer overlaps an existing mapping."
                );

                console.write_str("  Conflicting physical: ");
                console.write_u64_hex(mapping.physical_start);
                console.write_line("");

                console.write_str("  Conflicting virtual:  ");
                console.write_u64_hex(mapping.virtual_start);
                console.write_line("");

                return Err(EFI_LOAD_ERROR);
            }

            Ok(())
        })?;
        let pml4_index = table_index(FRAMEBUFFER_VIRTUAL_BASE, 39);

        let pdpt_index = table_index(FRAMEBUFFER_VIRTUAL_BASE, 30);

        let root_entry = (*self.pml4).entries[pml4_index];

        if root_entry & ENTRY_PRESENT == 0
            || root_entry & ENTRY_WRITABLE == 0
            || root_entry & (ENTRY_HUGE_PAGE | ENTRY_USER) != 0
        {
            return Err(EFI_LOAD_ERROR);
        }

        let pdpt = (root_entry & ADDRESS_MASK) as *mut PageTable;

        if pdpt.is_null() || (*pdpt).entries[pdpt_index] != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let pt_count = ((length + PAGE_SIZE_2M - 1) / PAGE_SIZE_2M) as usize;

        let table_pages = 1 + pt_count;
        let existing_tables = self.validate_page_table_access()?;

        if existing_tables + table_pages as u64 > 217 {
            return Err(EFI_LOAD_ERROR);
        }
        let tables = boot_services.allocate_pages(EFI_LOADER_DATA, table_pages)?;

        let directory = tables as *mut PageTable;
        for index in 0..table_pages {
            let address = tables + index as u64 * PAGE_SIZE_4K;

            let accessible = address < DIRECT_MAP_SIZE
                && self.lookup_mapping(DIRECT_MAP_OFFSET + address)
                    == Some((address, MAPPING_READ | MAPPING_WRITE));

            let write_back = mtrrs
                .type_at(address, physical_bits)
                .map(|(kind, boundary)| kind == 6 && boundary >= address + PAGE_SIZE_4K)
                .unwrap_or(false);

            if !accessible || !write_back {
                boot_services.free_pages(tables, table_pages)?;

                return Err(EFI_LOAD_ERROR);
            }
        }

        core::ptr::write_bytes(tables as *mut u8, 0, table_pages * PAGE_SIZE_4K as usize);
        let flags = ENTRY_PRESENT | ENTRY_WRITABLE | ENTRY_NO_EXECUTE | (1 << 3) | (1 << 4);

        for index in 0..pt_count {
            let table_physical = tables + (index as u64 + 1) * PAGE_SIZE_4K;

            let table = table_physical as *mut PageTable;

            (*directory).entries[index] = table_physical | ENTRY_PRESENT | ENTRY_WRITABLE;

            for leaf in 0..ENTRY_COUNT {
                let physical = start + index as u64 * PAGE_SIZE_2M + leaf as u64 * PAGE_SIZE_4K;

                if physical >= end {
                    break;
                }

                (*table).entries[leaf] = physical | flags;
            }
        }
        (*pdpt).entries[pdpt_index] = tables | ENTRY_PRESENT | ENTRY_WRITABLE;

        framebuffer.virtual_base = FRAMEBUFFER_VIRTUAL_BASE + offset;

        framebuffer.base = framebuffer.virtual_base as *mut u8;

        framebuffer.size = visible_size;

        Ok(())
    }
    pub unsafe fn map_kernel(
        &mut self,
        boot_services: &BootServices,
        loaded_kernel: &LoadedKernel,
    ) -> Result<(), EfiStatus> {
        for segment in loaded_kernel.segments() {
            if segment.memory_size == 0 {
                continue;
            }

            // This bootstrap implementation supports
            // higher-half kernels only.
            if segment.virtual_start < 0xFFFF_8000_0000_0000 {
                return Err(EFI_LOAD_ERROR);
            }

            let writable = segment.flags & ELF_PROGRAM_FLAG_WRITE != 0;

            let executable = segment.flags & ELF_PROGRAM_FLAG_EXECUTE != 0;

            if writable && executable {
                return Err(EFI_LOAD_ERROR);
            }

            let mut flags = ENTRY_PRESENT;

            if writable {
                flags |= ENTRY_WRITABLE;
            }

            if !executable {
                flags |= ENTRY_NO_EXECUTE;
            }

            self.map_range_4k(
                boot_services,
                segment.virtual_start,
                segment.physical_start,
                segment.memory_size,
                flags,
            )?;
        }

        Ok(())
    }

    pub fn pml4_address(&self) -> u64 {
        self.pml4 as u64
    }

    pub unsafe fn validate_transition_mappings(
        &self,
        transition: &Transition,
    ) -> Result<(), EfiStatus> {
        let expected_identity_bytes =
            transition.code_size + transition.stack_size() + transition.descriptor_size();

        let mut identity_bytes = 0u64;

        self.walk_mappings(|mapping| {
            // No writable executable mappings.
            if mapping.flags & MAPPING_WRITE != 0 && mapping.flags & MAPPING_EXECUTE != 0 {
                return Err(EFI_LOAD_ERROR);
            }

            // All mappings must be supervisor-only.
            if mapping.flags & MAPPING_USER != 0 {
                return Err(EFI_LOAD_ERROR);
            }

            // Inspect lower-half mappings.
            if mapping.virtual_start < (1u64 << 47) {
                if mapping.virtual_start == 0 || mapping.virtual_start != mapping.physical_start {
                    return Err(EFI_LOAD_ERROR);
                }

                identity_bytes = identity_bytes
                    .checked_add(mapping.length)
                    .ok_or(EFI_LOAD_ERROR)?;
            }

            Ok(())
        })?;

        if identity_bytes != expected_identity_bytes {
            return Err(EFI_LOAD_ERROR);
        }

        Ok(())
    }

    pub unsafe fn map_transition(
        &mut self,
        boot_services: &BootServices,
        transition: &Transition,
    ) -> Result<(), EfiStatus> {
        // Executable trampoline and fatal handlers.
        self.map_range_4k(
            boot_services,
            transition.code_start,
            transition.code_start,
            transition.code_size,
            ENTRY_PRESENT,
        )?;

        // Ordinary transition stack.
        self.map_range_4k(
            boot_services,
            transition.stack_start,
            transition.stack_start,
            transition.stack_size(),
            ENTRY_PRESENT | ENTRY_WRITABLE | ENTRY_NO_EXECUTE,
        )?;

        // GDT, IDTs, TSS and double-fault stack.
        self.map_range_4k(
            boot_services,
            transition.descriptor_start,
            transition.descriptor_start,
            transition.descriptor_size(),
            ENTRY_PRESENT | ENTRY_WRITABLE | ENTRY_NO_EXECUTE,
        )?;

        // Prevent writable aliases of the trampoline.
        self.protect_direct_aliases(
            boot_services,
            transition.code_start,
            transition.code_size,
            false,
        )?;

        Ok(())
    }

    unsafe fn map_range_4k(
        &mut self,
        boot_services: &BootServices,
        virtual_start: u64,
        physical_start: u64,
        size: u64,
        flags: u64,
    ) -> Result<(), EfiStatus> {
        if size == 0 {
            return Ok(());
        }

        let virtual_page_start = align_down(virtual_start, PAGE_SIZE_4K);
        let page_offset = virtual_start
            .checked_sub(virtual_page_start)
            .ok_or(EFI_LOAD_ERROR)?;

        let physical_page_start = physical_start
            .checked_sub(page_offset)
            .ok_or(EFI_LOAD_ERROR)?;

        let mapped_size = page_offset.checked_add(size).ok_or(EFI_LOAD_ERROR)?;

        let page_count = pages_for_size(mapped_size)?;

        let rounded_size = page_count.checked_mul(PAGE_SIZE_4K).ok_or(EFI_LOAD_ERROR)?;

        let virtual_last = virtual_page_start
            .checked_add(rounded_size - 1)
            .ok_or(EFI_LOAD_ERROR)?;

        let physical_last = physical_page_start
            .checked_add(rounded_size - 1)
            .ok_or(EFI_LOAD_ERROR)?;

        if !is_canonical_48(virtual_page_start) || !is_canonical_48(virtual_last) {
            return Err(EFI_LOAD_ERROR);
        }

        // A mapping must not cross the non-canonical hole.
        if (virtual_page_start >> 47) != (virtual_last >> 47) {
            return Err(EFI_LOAD_ERROR);
        }

        if physical_page_start & !ADDRESS_MASK != 0 || physical_last & !(ADDRESS_MASK | 0xFFF) != 0
        {
            return Err(EFI_LOAD_ERROR);
        }

        let mut page_index = 0u64;

        while page_index < page_count {
            let virtual_address = virtual_page_start + page_index * PAGE_SIZE_4K;
            let physical_address = physical_page_start + page_index * PAGE_SIZE_4K;

            self.map_4k_page(boot_services, virtual_address, physical_address, flags)?;

            page_index += 1;
        }

        Ok(())
    }

    unsafe fn map_4k_page(
        &mut self,
        boot_services: &BootServices,
        virtual_address: u64,
        physical_address: u64,
        flags: u64,
    ) -> Result<(), EfiStatus> {
        if virtual_address & (PAGE_SIZE_4K - 1) != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        if physical_address & (PAGE_SIZE_4K - 1) != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        if !is_canonical_48(virtual_address) {
            return Err(EFI_LOAD_ERROR);
        }

        if physical_address & !ADDRESS_MASK != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let pml4_index = table_index(virtual_address, 39);
        let pdpt_index = table_index(virtual_address, 30);
        let pd_index = table_index(virtual_address, 21);
        let pt_index = table_index(virtual_address, 12);

        let pml4 = &mut *self.pml4;
        let pdpt = ensure_next_table(boot_services, &mut pml4.entries[pml4_index])?;
        let pd = ensure_next_table(boot_services, &mut (*pdpt).entries[pdpt_index])?;

        let pd_entry = (*pd).entries[pd_index];

        if (pd_entry & ENTRY_PRESENT) != 0 && (pd_entry & ENTRY_HUGE_PAGE) != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let pt = ensure_next_table(boot_services, &mut (*pd).entries[pd_index])?;

        install_leaf(
            &mut (*pt).entries[pt_index],
            (physical_address & ADDRESS_MASK) | flags | ENTRY_PRESENT,
        )
    }

    unsafe fn map_2mib_page(
        &mut self,
        boot_services: &BootServices,
        virtual_address: u64,
        physical_address: u64,
        flags: u64,
    ) -> Result<(), EfiStatus> {
        if virtual_address & (PAGE_SIZE_2M - 1) != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        if physical_address & (PAGE_SIZE_2M - 1) != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        if !is_canonical_48(virtual_address) {
            return Err(EFI_LOAD_ERROR);
        }

        if physical_address & !ADDRESS_MASK != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let pml4_index = table_index(virtual_address, 39);
        let pdpt_index = table_index(virtual_address, 30);
        let pd_index = table_index(virtual_address, 21);

        let pml4 = &mut *self.pml4;
        let pdpt = ensure_next_table(boot_services, &mut pml4.entries[pml4_index])?;
        let pd = ensure_next_table(boot_services, &mut (*pdpt).entries[pdpt_index])?;

        install_leaf(
            &mut (*pd).entries[pd_index],
            (physical_address & ADDRESS_MASK) | flags | ENTRY_PRESENT | ENTRY_HUGE_PAGE,
        )
    }
}

unsafe fn allocate_zeroed_table(boot_services: &BootServices) -> Result<*mut PageTable, EfiStatus> {
    let address = boot_services.allocate_pages(EFI_LOADER_DATA, 1)?;

    let table = address as *mut PageTable;

    core::ptr::write_bytes(table as *mut u8, 0, EFI_PAGE_SIZE as usize);

    Ok(table)
}

unsafe fn ensure_next_table(
    boot_services: &BootServices,
    entry: &mut u64,
) -> Result<*mut PageTable, EfiStatus> {
    if *entry & ENTRY_PRESENT != 0 {
        if *entry & ENTRY_HUGE_PAGE != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        let address = *entry & ADDRESS_MASK;

        if address == 0 {
            return Err(EFI_LOAD_ERROR);
        }

        return Ok(address as *mut PageTable);
    }

    let table = allocate_zeroed_table(boot_services)?;

    *entry = (table as u64 & ADDRESS_MASK) | ENTRY_PRESENT | ENTRY_WRITABLE;

    Ok(table)
}

fn install_leaf(entry: &mut u64, value: u64) -> Result<(), EfiStatus> {
    if *entry & ENTRY_PRESENT != 0 {
        return Err(EFI_LOAD_ERROR);
    }

    *entry = value;

    Ok(())
}

fn table_index(address: u64, shift: u64) -> usize {
    ((address >> shift) & 0x1FF) as usize
}

fn pages_for_size(size: u64) -> Result<u64, EfiStatus> {
    let pages = size.checked_add(PAGE_SIZE_4K - 1).ok_or(EFI_LOAD_ERROR)? / PAGE_SIZE_4K;

    Ok(pages)
}
