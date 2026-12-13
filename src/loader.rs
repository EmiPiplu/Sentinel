use core::mem::size_of;

use crate::elf::{Elf64Header, Elf64ProgramHeader};
use crate::uefi::console::Console;
use crate::uefi::{
    align_down, pages_for_range, BootServices, EfiMemoryType, EfiStatus, PageAllocation,
    EFI_LOADER_CODE, EFI_LOADER_DATA, EFI_LOAD_ERROR, EFI_PAGE_SIZE,
};

use crate::boot_request::{BootRequest, NOTE_NAME, NOTE_TYPE};

pub const MAX_LOAD_SEGMENTS: usize = 32;

#[derive(Clone, Copy)]
pub struct LoadedSegment {
    pub physical_start: u64,
    pub virtual_start: u64,
    pub memory_size: u64,
    pub file_size: u64,
    pub flags: u32,
}

impl LoadedSegment {
    pub const fn empty() -> Self {
        Self {
            physical_start: 0,
            virtual_start: 0,
            memory_size: 0,
            file_size: 0,
            flags: 0,
        }
    }
}

pub struct LoadedKernel {
    pub entry_address: u64,
    pub load_segment_count: usize,

    pub physical_start: u64,
    pub physical_end: u64,

    pub virtual_start: u64,
    pub virtual_end: u64,

    segments: [LoadedSegment; MAX_LOAD_SEGMENTS],
    segment_count: usize,

    pub request: BootRequest,
}

impl LoadedKernel {
    pub fn segments(&self) -> &[LoadedSegment] {
        &self.segments[..self.segment_count]
    }
}

pub fn load_kernel_elf(
    boot_services: &BootServices,
    console: &mut Console,
    kernel_file: &[u8],
) -> Result<LoadedKernel, EfiStatus> {
    console.write_line("Checking ELF64 header...");

    let elf_header = read_struct::<Elf64Header>(kernel_file, 0)?;

    validate_elf_header(console, &elf_header)?;

    console.write_str("Kernel entry point: ");
    console.write_u64_hex(elf_header.entry);
    console.write_line("");

    console.write_str("Program header count: ");
    console.write_u64_dec(elf_header.program_header_entry_count as u64);
    console.write_line("");

    console.write_line("ELF64 header validation successful.");
    console.write_line("Checking ELF64 program header table...");

    validate_program_header_table(console, kernel_file, &elf_header)?;

    console.write_line("");
    console.write_line("Checking kernel boot request...");

    let request = read_boot_request(console, kernel_file, &elf_header)?;

    console.write_str("  Protocol major: ");
    console.write_u64_dec(request.major as u64);
    console.write_line("");

    console.write_str("  Minimum minor:  ");
    console.write_u64_dec(request.minimum_minor as u64);
    console.write_line("");

    console.write_str("  Boot profile:   ");
    console.write_u64_dec(request.profile as u64);
    console.write_line("");

    console.write_str("  Required tags:  ");
    console.write_u64_hex(request.required_tags);
    console.write_line("");

    console.write_str("  Optional tags:  ");
    console.write_u64_hex(request.optional_tags);
    console.write_line("");

    console.write_str("  Required features: ");
    console.write_u64_hex(request.required_features);
    console.write_line("");

    console.write_line("Boot request accepted.");
    console.write_line("");

    let load_segment_count = validate_load_segments(console, kernel_file, &elf_header)?;

    console.write_str("LOAD segment count: ");
    console.write_u64_dec(load_segment_count as u64);
    console.write_line("");

    console.write_line("ELF64 program header validation successful.");
    console.write_line("Loading PT_LOAD segments into memory...");

    let mut physical_start = u64::MAX;
    let mut physical_end = 0u64;

    let mut virtual_start = u64::MAX;
    let mut virtual_end = 0u64;

    let mut segments = [LoadedSegment::empty(); MAX_LOAD_SEGMENTS];
    let mut segment_count = 0usize;

    let mut allocations: [Option<PageAllocation<'_>>; MAX_LOAD_SEGMENTS] =
        core::array::from_fn(|_| None);

    for index in 0..elf_header.program_header_entry_count as usize {
        let program_header = read_program_header(kernel_file, &elf_header, index)?;

        if !program_header.is_load() {
            continue;
        }

        if program_header.memory_size == 0 {
            continue;
        }

        let segment_physical_start = program_header.physical_address;
        let segment_physical_end =
            checked_add_u64(program_header.physical_address, program_header.memory_size)?;

        let segment_virtual_start = program_header.virtual_address;
        let segment_virtual_end =
            checked_add_u64(program_header.virtual_address, program_header.memory_size)?;

        if segment_count == MAX_LOAD_SEGMENTS {
            console.write_line("Too many LOAD segments.");
            return Err(EFI_LOAD_ERROR);
        }

        segments[segment_count] = LoadedSegment {
            physical_start: segment_physical_start,
            virtual_start: segment_virtual_start,
            memory_size: program_header.memory_size,
            file_size: program_header.file_size,
            flags: program_header.flags,
        };

        segment_count += 1;

        physical_start = physical_start.min(segment_physical_start);
        physical_end = physical_end.max(segment_physical_end);

        virtual_start = virtual_start.min(segment_virtual_start);
        virtual_end = virtual_end.max(segment_virtual_end);

        let allocation = load_segment(boot_services, console, kernel_file, &program_header, index)?;

        allocations[segment_count - 1] = Some(allocation);
    }

    if physical_start == u64::MAX || virtual_start == u64::MAX {
        console.write_line("No non-empty LOAD segments were loaded.");
        return Err(EFI_LOAD_ERROR);
    }

    console.write_line("All LOAD segments loaded.");

    console.write_str("Kernel physical range: ");
    console.write_u64_hex(physical_start);
    console.write_str(" - ");
    console.write_u64_hex(physical_end);
    console.write_line("");

    console.write_str("Kernel virtual range: ");
    console.write_u64_hex(virtual_start);
    console.write_str(" - ");
    console.write_u64_hex(virtual_end);
    console.write_line("");

    // All segments loaded successfully.
    //
    // Relinquish temporary allocation ownership.
    // The loaded kernel's pages must remain allocated.
    for allocation in allocations.into_iter().flatten() {
        let _ = allocation.into_raw();
    }

    Ok(LoadedKernel {
        entry_address: elf_header.entry,
        load_segment_count: segment_count,

        physical_start,
        physical_end,

        virtual_start,
        virtual_end,

        segments,
        segment_count,

        request,
    })
}

fn align_note(value: usize, alignment: usize) -> Result<usize, EfiStatus> {
    value
        .checked_add(alignment - 1)
        .map(|v| v & !(alignment - 1))
        .ok_or(EFI_LOAD_ERROR)
}

fn parse_note_segment(
    console: &mut Console,
    bytes: &[u8],
    alignment: usize,
    request: &mut Option<BootRequest>,
) -> Result<(), EfiStatus> {
    let mut offset = 0usize;

    while offset < bytes.len() {
        ensure_range_inside_file(bytes, offset, 12)?;

        let name_size = read_struct::<u32>(bytes, offset)? as usize;

        let descriptor_size = read_struct::<u32>(bytes, offset + 4)? as usize;

        let note_type = read_struct::<u32>(bytes, offset + 8)?;

        let name_start = offset + 12;

        let name_end = checked_add(name_start, name_size)?;

        let descriptor_start = align_note(name_end, alignment)?;

        let descriptor_end = checked_add(descriptor_start, descriptor_size)?;

        let next = align_note(descriptor_end, alignment)?;

        if next > bytes.len() {
            return Err(EFI_LOAD_ERROR);
        }

        let name = &bytes[name_start..name_end];

        if name == NOTE_NAME && note_type == NOTE_TYPE {
            if request.is_some() {
                console.write_line("Duplicate Sentinel boot request.");

                return Err(EFI_LOAD_ERROR);
            }

            if alignment != 4 {
                console.write_line("Invalid Sentinel note alignment.");

                return Err(EFI_LOAD_ERROR);
            }

            let name_padding = &bytes[name_end..descriptor_start];

            let descriptor_padding = &bytes[descriptor_end..next];

            if name_padding.iter().any(|&b| b != 0) || descriptor_padding.iter().any(|&b| b != 0) {
                return Err(EFI_LOAD_ERROR);
            }

            let descriptor = &bytes[descriptor_start..descriptor_end];

            *request = Some(BootRequest::decode(descriptor).map_err(|message| {
                console.write_line(message);
                EFI_LOAD_ERROR
            })?);
        }

        offset = next;
    }

    Ok(())
}

fn read_boot_request(
    console: &mut Console,
    kernel_file: &[u8],
    elf_header: &Elf64Header,
) -> Result<BootRequest, EfiStatus> {
    let mut request = None;

    for index in 0..elf_header.program_header_entry_count as usize {
        let header = read_program_header(kernel_file, elf_header, index)?;

        if !header.is_note() {
            continue;
        }

        let alignment = match header.align {
            4 => 4usize,
            8 => 8usize,

            _ => {
                console.write_line("Unsupported ELF note alignment.");

                return Err(EFI_LOAD_ERROR);
            }
        };

        let start = u64_to_usize(header.offset)?;
        let size = u64_to_usize(header.file_size)?;

        if start & (alignment - 1) != 0 {
            return Err(EFI_LOAD_ERROR);
        }

        ensure_range_inside_file(kernel_file, start, size)?;

        parse_note_segment(
            console,
            &kernel_file[start..start + size],
            alignment,
            &mut request,
        )?;
    }

    match request {
        Some(request) => Ok(request),

        None => {
            console.write_line("Kernel has no Sentinel boot request.");

            Err(EFI_LOAD_ERROR)
        }
    }
}

fn validate_elf_header(console: &mut Console, elf_header: &Elf64Header) -> Result<(), EfiStatus> {
    if !elf_header.valid_magic() {
        console.write_line("Invalid ELF magic.");
        return Err(EFI_LOAD_ERROR);
    }

    console.write_line("Valid ELF magic.");

    if !elf_header.is_64_bit() {
        console.write_line("Kernel is not ELF64.");
        return Err(EFI_LOAD_ERROR);
    }

    console.write_line("ELF class: 64-bit.");

    if !elf_header.is_little_endian() {
        console.write_line("Kernel is not little-endian.");
        return Err(EFI_LOAD_ERROR);
    }

    console.write_line("ELF encoding: little-endian.");

    if !elf_header.valid_version() {
        console.write_line("Unsupported ELF version.");
        return Err(EFI_LOAD_ERROR);
    }

    console.write_line("ELF version is valid.");

    if !elf_header.is_x86_64() {
        console.write_line("Kernel is not x86_64.");
        return Err(EFI_LOAD_ERROR);
    }

    console.write_line("ELF machine: x86_64.");

    if !elf_header.is_executable() {
        console.write_line("Kernel is not an executable ELF.");
        return Err(EFI_LOAD_ERROR);
    }

    console.write_line("ELF type: executable.");

    if elf_header.header_size as usize != size_of::<Elf64Header>() {
        console.write_line("Unexpected ELF header size.");
        return Err(EFI_LOAD_ERROR);
    }

    Ok(())
}

fn validate_program_header_table(
    console: &mut Console,
    kernel_file: &[u8],
    elf_header: &Elf64Header,
) -> Result<(), EfiStatus> {
    let expected_program_header_size = size_of::<Elf64ProgramHeader>();

    if elf_header.program_header_entry_size as usize != expected_program_header_size {
        console.write_line("Unexpected ELF program header entry size.");
        return Err(EFI_LOAD_ERROR);
    }

    if elf_header.program_header_entry_count == 0 {
        console.write_line("ELF file has no program headers.");
        return Err(EFI_LOAD_ERROR);
    }

    let program_header_offset = u64_to_usize(elf_header.program_header_offset)?;
    let program_header_count = elf_header.program_header_entry_count as usize;
    let program_header_entry_size = elf_header.program_header_entry_size as usize;

    let program_header_table_size = checked_mul(program_header_count, program_header_entry_size)?;

    ensure_range_inside_file(
        kernel_file,
        program_header_offset,
        program_header_table_size,
    )?;

    console.write_line("Program header table is inside the file.");

    Ok(())
}

fn validate_load_segments(
    console: &mut Console,
    kernel_file: &[u8],
    elf_header: &Elf64Header,
) -> Result<usize, EfiStatus> {
    let mut load_segment_count = 0usize;

    for index in 0..elf_header.program_header_entry_count as usize {
        let program_header = read_program_header(kernel_file, elf_header, index)?;

        console.write_str("Program header ");
        console.write_u64_dec(index as u64);
        console.write_line(":");

        console.write_str("  type: ");
        console.write_u64_dec(program_header.program_type as u64);

        if program_header.is_load() {
            console.write_str(" PT_LOAD");
        }

        console.write_line("");

        console.write_str("  file offset: ");
        console.write_u64_hex(program_header.offset);
        console.write_line("");

        console.write_str("  virtual address: ");
        console.write_u64_hex(program_header.virtual_address);
        console.write_line("");

        console.write_str("  physical address: ");
        console.write_u64_hex(program_header.physical_address);
        console.write_line("");

        console.write_str("  file size: ");
        console.write_u64_dec(program_header.file_size);
        console.write_line("");

        console.write_str("  memory size: ");
        console.write_u64_dec(program_header.memory_size);
        console.write_line("");

        console.write_str("  alignment: ");
        console.write_u64_hex(program_header.align);
        console.write_line("");

        if !program_header.is_load() {
            continue;
        }

        load_segment_count += 1;

        if program_header.memory_size < program_header.file_size {
            console.write_line("  invalid segment: memory size is smaller than file size.");
            return Err(EFI_LOAD_ERROR);
        }

        let segment_file_start = u64_to_usize(program_header.offset)?;
        let segment_file_size = u64_to_usize(program_header.file_size)?;

        ensure_range_inside_file(kernel_file, segment_file_start, segment_file_size)?;

        console.write_line("  LOAD segment is valid.");
    }

    if load_segment_count == 0 {
        console.write_line("ELF file has no LOAD segments.");
        return Err(EFI_LOAD_ERROR);
    }

    Ok(load_segment_count)
}

fn load_segment<'bs>(
    boot_services: &'bs BootServices,
    console: &mut Console,
    kernel_file: &[u8],
    program_header: &Elf64ProgramHeader,
    index: usize,
) -> Result<PageAllocation<'bs>, EfiStatus> {
    if program_header.memory_size == 0 {
        return Err(EFI_LOAD_ERROR);
    }

    let segment_start = program_header.physical_address;
    let segment_size = program_header.memory_size;

    let allocation_start = align_down(segment_start, EFI_PAGE_SIZE);

    let pages = match pages_for_range(segment_start, segment_size) {
        Some(pages) if pages > 0 => pages,
        _ => {
            console.write_line("Failed to calculate segment page count.");
            return Err(EFI_LOAD_ERROR);
        }
    };

    let memory_type = memory_type_for_segment(program_header);

    console.write_str("Allocating segment ");
    console.write_u64_dec(index as u64);
    console.write_str(" at ");
    console.write_u64_hex(allocation_start);
    console.write_str(", pages: ");
    console.write_u64_dec(pages as u64);
    console.write_line("");

    let allocation = unsafe {
        PageAllocation::allocate_at(boot_services, memory_type, allocation_start, pages)
    }?;

    let allocated_address = allocation.address();

    console.write_str("Allocated at ");
    console.write_u64_hex(allocated_address);
    console.write_line("");

    let source_offset = u64_to_usize(program_header.offset)?;
    let source_size = u64_to_usize(program_header.file_size)?;

    if source_size > 0 {
        let source = unsafe { kernel_file.as_ptr().add(source_offset) };

        let destination = program_header.physical_address as *mut u8;

        unsafe {
            core::ptr::copy_nonoverlapping(source, destination, source_size);
        }
    }

    let zero_start = checked_add_u64(program_header.physical_address, program_header.file_size)?;

    let zero_size = match program_header
        .memory_size
        .checked_sub(program_header.file_size)
    {
        Some(size) => size,
        None => return Err(EFI_LOAD_ERROR),
    };

    if zero_size > 0 {
        let zero_size = u64_to_usize(zero_size)?;

        unsafe {
            core::ptr::write_bytes(zero_start as *mut u8, 0, zero_size);
        }
    }

    console.write_line("Segment loaded.");

    Ok(allocation)
}

fn memory_type_for_segment(program_header: &Elf64ProgramHeader) -> EfiMemoryType {
    if program_header.is_executable() {
        EFI_LOADER_CODE
    } else {
        EFI_LOADER_DATA
    }
}

fn read_program_header(
    kernel_file: &[u8],
    elf_header: &Elf64Header,
    index: usize,
) -> Result<Elf64ProgramHeader, EfiStatus> {
    let program_header_offset = u64_to_usize(elf_header.program_header_offset)?;
    let program_header_entry_size = elf_header.program_header_entry_size as usize;

    let entry_offset = checked_mul(index, program_header_entry_size)?;

    let offset = checked_add(program_header_offset, entry_offset)?;

    read_struct::<Elf64ProgramHeader>(kernel_file, offset)
}

fn read_struct<T: Copy>(bytes: &[u8], offset: usize) -> Result<T, EfiStatus> {
    ensure_range_inside_file(bytes, offset, size_of::<T>())?;

    let value = unsafe { core::ptr::read_unaligned(bytes.as_ptr().add(offset) as *const T) };

    Ok(value)
}

fn ensure_range_inside_file(bytes: &[u8], start: usize, size: usize) -> Result<(), EfiStatus> {
    let end = checked_add(start, size)?;

    if end > bytes.len() {
        return Err(EFI_LOAD_ERROR);
    }

    Ok(())
}

fn u64_to_usize(value: u64) -> Result<usize, EfiStatus> {
    if value > usize::MAX as u64 {
        return Err(EFI_LOAD_ERROR);
    }

    Ok(value as usize)
}

fn checked_add(left: usize, right: usize) -> Result<usize, EfiStatus> {
    left.checked_add(right).ok_or(EFI_LOAD_ERROR)
}

fn checked_mul(left: usize, right: usize) -> Result<usize, EfiStatus> {
    left.checked_mul(right).ok_or(EFI_LOAD_ERROR)
}

fn checked_add_u64(left: u64, right: u64) -> Result<u64, EfiStatus> {
    left.checked_add(right).ok_or(EFI_LOAD_ERROR)
}
