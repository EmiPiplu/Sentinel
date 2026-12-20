pub const BOOT_MAGIC: [u8; 8] = *b"SENTBOOT";

pub const PROTOCOL_MAJOR: u16 = 2;
pub const PROTOCOL_MINOR: u16 = 0;

pub const PROFILE_X86_64_4LEVEL: u32 = 1;

pub const BOOT_HEADER_SIZE: usize = 56;
pub const TAG_HEADER_SIZE: usize = 16;

pub const TAG_ALIGNMENT: usize = 8;
pub const MAX_BOOT_BLOCK_SIZE: usize = 16 * 1024 * 1024;

pub const TAG_FLAG_REQUIRED: u16 = 1 << 0;

pub const TAG_VERSION_1: u16 = 1;

use crate::transition::Transition;
use crate::uefi::{EfiMemoryDescriptor, MemoryMap, EFI_MEMORY_MAPPED_IO_PORT_SPACE};

pub const RESERVATION_KERNEL: u32 = 1;
pub const RESERVATION_PAGE_TABLE: u32 = 2;
pub const RESERVATION_STACK: u32 = 3;
pub const RESERVATION_BOOT_BLOCK: u32 = 4;
pub const RESERVATION_MODULE: u32 = 5;
pub const RESERVATION_FIRMWARE: u32 = 6;
pub const RESERVATION_TRANSITION: u32 = 7;
pub const RESERVATION_FRAMEBUFFER: u32 = 8;
pub const RESERVATION_OTHER: u32 = 9;

const RESERVATION_STRIDE: usize = 32;
const MAX_RESERVATIONS: usize = 256;

#[derive(Clone, Copy)]
struct Reservation {
    physical_start: u64,
    length: u64,
    kind: u32,
    release_condition: u32,
}

impl Reservation {
    const EMPTY: Self = Self {
        physical_start: 0,
        length: 0,
        kind: 0,
        release_condition: 0,
    };

    fn end(&self) -> u64 {
        self.physical_start + self.length
    }
}

struct ReservationList {
    entries: [Reservation; MAX_RESERVATIONS],
    count: usize,
}

impl ReservationList {
    fn new() -> Self {
        Self {
            entries: [Reservation::EMPTY; MAX_RESERVATIONS],
            count: 0,
        }
    }

    fn insert(
        &mut self,
        physical: u64,
        length: u64,
        kind: u32,
        release_condition: u32,
    ) -> Result<(), BootProtocolError> {
        if length == 0 {
            return Err(BootProtocolError::InvalidTag);
        }

        let start = physical & !0xFFF;

        let end = physical
            .checked_add(length)
            .and_then(|end| end.checked_add(0xFFF))
            .ok_or(BootProtocolError::ArithmeticOverflow)?
            & !0xFFF;

        if self.count == MAX_RESERVATIONS {
            return Err(BootProtocolError::BufferTooSmall);
        }

        let record = Reservation {
            physical_start: start,
            length: end - start,
            kind,
            release_condition,
        };

        let mut position = self.count;

        while position != 0 && self.entries[position - 1].physical_start > start {
            position -= 1;
        }

        self.entries.copy_within(position..self.count, position + 1);

        self.entries[position] = record;
        self.count += 1;

        Ok(())
    }

    fn coalesce(&mut self) -> Result<(), BootProtocolError> {
        let mut output = 0usize;

        for index in 0..self.count {
            let current = self.entries[index];

            if output != 0 {
                let previous = &mut self.entries[output - 1];

                if current.physical_start < previous.end() {
                    return Err(BootProtocolError::InvalidTag);
                }

                if current.physical_start == previous.end()
                    && current.kind == previous.kind
                    && current.release_condition == previous.release_condition
                {
                    previous.length = previous
                        .length
                        .checked_add(current.length)
                        .ok_or(BootProtocolError::ArithmeticOverflow)?;

                    continue;
                }
            }

            self.entries[output] = current;
            output += 1;
        }

        self.count = output;

        Ok(())
    }
}

fn memory_descriptor_end(descriptor: &EfiMemoryDescriptor, physical_limit: u64) -> Option<u64> {
    if descriptor.physical_start & 0xFFF != 0 || descriptor.number_of_pages == 0 {
        return None;
    }

    let length = descriptor.number_of_pages.checked_mul(4096)?;

    let end = descriptor.physical_start.checked_add(length)?;

    if end > physical_limit {
        return None;
    }

    Some(end)
}

pub const TAG_MEMORY_MAP: u32 = 1;
pub const TAG_RESERVATIONS: u32 = 2;
pub const TAG_KERNEL_IMAGE: u32 = 3;
pub const TAG_PAGING: u32 = 4;
pub const TAG_MAPPINGS: u32 = 5;
pub const TAG_BOOT_STACK: u32 = 6;

pub const TAG_FRAMEBUFFER: u32 = 7;
pub const TAG_MODULES: u32 = 8;
pub const TAG_ACPI_ROOT: u32 = 9;
pub const TAG_INTERRUPT_TOPOLOGY: u32 = 10;
pub const TAG_PCIE_SEGMENTS: u32 = 11;
pub const TAG_SMBIOS: u32 = 12;
pub const TAG_CPU_SNAPSHOT: u32 = 13;

use crate::loader::{LoadedKernel, MAX_LOAD_SEGMENTS};

pub const KERNEL_IMAGE_PREFIX_SIZE: usize = 24;
pub const KERNEL_SEGMENT_SIZE: usize = 40;

use crate::stack::KernelStack;

pub const BOOT_STACK_PAYLOAD_SIZE: usize = 32;

use crate::boot_info::DIRECT_MAP_OFFSET;
use crate::cpu::CpuFeatures;
use crate::cpu_state::{read_cr0, read_cr4};
use crate::paging::AddressSpace;

pub const PAGING_PAYLOAD_SIZE: usize = 40;

pub const PAGING_NX_ENFORCED: u64 = 1 << 0;
pub const PAGING_WRITE_PROTECT: u64 = 1 << 1;

use crate::boot_info::FramebufferInfo;
use crate::handoff_data::HandoffData;
use crate::memory_types::{Mtrrs, Pat};
use crate::uefi::{EfiStatus, EFI_LOAD_ERROR};
use crate::initrd::InitrdImage;

pub const MAPPING_KIND_DIRECT_RAM: u32 = 1;
pub const MAPPING_KIND_KERNEL: u32 = 2;
pub const MAPPING_KIND_STACK: u32 = 3;
pub const MAPPING_KIND_BOOT_BLOCK: u32 = 4;
pub const MAPPING_KIND_MODULE: u32 = 5;
pub const MAPPING_KIND_FRAMEBUFFER: u32 = 6;
pub const MAPPING_KIND_TRANSITION: u32 = 7;
pub const MAPPING_KIND_FIRMWARE: u32 = 8;
pub const MAPPING_KIND_OTHER: u32 = 9;

const MAPPING_STRIDE: usize = 40;
const MAX_MAPPING_RECORDS: usize = 80;

#[derive(Clone, Copy)]
struct MappingRecord {
    physical_start: u64,
    virtual_start: u64,
    length: u64,

    flags: u32,
    cache_type: u32,
    kind: u32,
}

impl MappingRecord {
    const EMPTY: Self = Self {
        physical_start: 0,
        virtual_start: 0,
        length: 0,

        flags: 0,
        cache_type: 0,
        kind: 0,
    };

    fn can_merge(&self, next: &Self) -> bool {
        self.flags == next.flags
            && self.cache_type == next.cache_type
            && self.kind == next.kind
            && self.physical_start.checked_add(self.length) == Some(next.physical_start)
            && self.virtual_start.checked_add(self.length) == Some(next.virtual_start)
            && self.length.checked_add(next.length).is_some()
    }
}

fn mapping_kind_at(
    virtual_address: u64,
    kernel: &LoadedKernel,
    regions: &[(u64, u64, u32)],
) -> Result<(u32, u64), EfiStatus> {
    let mut kind = MAPPING_KIND_OTHER;
    let mut boundary = u64::MAX;

    let mut consider = |start: u64, length: u64, candidate: u32| -> Result<(), EfiStatus> {
        if length == 0 {
            return Ok(());
        }

        let end = start.checked_add(length).ok_or(EFI_LOAD_ERROR)?;

        let start = start & !0xFFF;

        let end = end.checked_add(0xFFF).ok_or(EFI_LOAD_ERROR)? & !0xFFF;

        if virtual_address < start {
            boundary = boundary.min(start);
        } else if virtual_address < end {
            if kind != MAPPING_KIND_OTHER && kind != candidate {
                return Err(EFI_LOAD_ERROR);
            }

            kind = candidate;
            boundary = boundary.min(end);
        }

        Ok(())
    };

    for &(start, length, candidate) in regions {
        consider(start, length, candidate)?;
    }

    for segment in kernel.segments() {
        consider(
            segment.virtual_start,
            segment.memory_size,
            MAPPING_KIND_KERNEL,
        )?;
    }

    Ok((kind, boundary))
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BootHeader {
    pub magic: [u8; 8],

    pub major: u16,
    pub minor: u16,

    pub header_size: u32,
    pub total_size: u32,
    pub tag_count: u32,

    pub profile: u32,
    pub flags: u32,

    pub physical_base: u64,
    pub virtual_base: u64,

    pub enabled_features: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TagHeader {
    pub kind: u32,

    pub version: u16,
    pub flags: u16,

    pub size: u32,
    pub reserved: u32,
}

const _: () = {
    use core::mem::{align_of, offset_of, size_of};

    assert!(size_of::<BootHeader>() == 56);
    assert!(align_of::<BootHeader>() == 8);

    assert!(offset_of!(BootHeader, major) == 8);
    assert!(offset_of!(BootHeader, header_size) == 12);
    assert!(offset_of!(BootHeader, total_size) == 16);
    assert!(offset_of!(BootHeader, tag_count) == 20);
    assert!(offset_of!(BootHeader, profile) == 24);
    assert!(offset_of!(BootHeader, flags) == 28);
    assert!(offset_of!(BootHeader, physical_base) == 32);
    assert!(offset_of!(BootHeader, virtual_base) == 40);
    assert!(offset_of!(BootHeader, enabled_features) == 48);

    assert!(size_of::<TagHeader>() == 16);
    assert!(align_of::<TagHeader>() == 4);

    assert!(offset_of!(TagHeader, version) == 4);
    assert!(offset_of!(TagHeader, flags) == 6);
    assert!(offset_of!(TagHeader, size) == 8);
    assert!(offset_of!(TagHeader, reserved) == 12);
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootProtocolError {
    InvalidBuffer,
    InvalidAddress,
    InvalidTag,
    InvalidFlags,
    BufferTooSmall,
    ArithmeticOverflow,
}

pub struct BootBlockWriter<'a> {
    buffer: &'a mut [u8],

    used: usize,
    tag_count: u32,
}

fn write_u16(buffer: &mut [u8], offset: usize, value: u16) {
    buffer[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u32(buffer: &mut [u8], offset: usize, value: u32) {
    buffer[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_u64(buffer: &mut [u8], offset: usize, value: u64) {
    buffer[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

impl<'a> BootBlockWriter<'a> {
    pub fn new(
        buffer: &'a mut [u8],
        physical_base: u64,
        virtual_base: u64,
    ) -> Result<Self, BootProtocolError> {
        if buffer.len() < BOOT_HEADER_SIZE || buffer.len() > MAX_BOOT_BLOCK_SIZE {
            return Err(BootProtocolError::InvalidBuffer);
        }

        if physical_base & 0xFFF != 0 || virtual_base & 0xFFF != 0 {
            return Err(BootProtocolError::InvalidAddress);
        }

        buffer[..BOOT_HEADER_SIZE].fill(0);

        buffer[0..8].copy_from_slice(&BOOT_MAGIC);

        write_u16(buffer, 8, PROTOCOL_MAJOR);
        write_u16(buffer, 10, PROTOCOL_MINOR);

        write_u32(buffer, 12, BOOT_HEADER_SIZE as u32);
        write_u32(buffer, 16, BOOT_HEADER_SIZE as u32);
        write_u32(buffer, 20, 0);

        write_u32(buffer, 24, PROFILE_X86_64_4LEVEL);
        write_u32(buffer, 28, 0);

        write_u64(buffer, 32, physical_base);
        write_u64(buffer, 40, virtual_base);

        write_u64(buffer, 48, 0);

        Ok(Self {
            buffer,
            used: BOOT_HEADER_SIZE,
            tag_count: 0,
        })
    }

    pub fn push_paging(&mut self, address_space: &AddressSpace) -> Result<(), BootProtocolError> {
        let root = address_space.pml4_physical_address();

        let features = CpuFeatures::detect();

        let physical_bits = features
            .physical_address_bits
            .ok_or(BootProtocolError::InvalidTag)?;

        if !(32..=52).contains(&physical_bits) {
            return Err(BootProtocolError::InvalidTag);
        }

        if root == 0 || root & 0xFFF != 0 || root >= (1u64 << physical_bits) {
            return Err(BootProtocolError::InvalidAddress);
        }

        let cr0 = read_cr0();
        let cr4 = read_cr4();

        // Four-level paging requires LA57 to be clear.
        if cr4 & (1 << 12) != 0 {
            return Err(BootProtocolError::InvalidTag);
        }

        // Our initial profile does not support active PCID.
        if cr4 & (1 << 17) != 0 {
            return Err(BootProtocolError::InvalidTag);
        }

        let mut flags = 0u64;

        if cr0 & (1 << 16) != 0 {
            flags |= PAGING_WRITE_PROTECT;
        }

        // Do not advertise NX enforcement yet.
        // Our current page tables do not enforce it.

        let mut payload = [0u8; PAGING_PAYLOAD_SIZE];

        write_u64(&mut payload, 0, root);
        write_u64(&mut payload, 8, DIRECT_MAP_OFFSET);
        write_u64(&mut payload, 16, 4096);

        write_u32(&mut payload, 24, 4);

        payload[28] = physical_bits;
        payload[29] = 48;

        write_u64(&mut payload, 32, flags);

        self.push_tag(TAG_PAGING, TAG_VERSION_1, TAG_FLAG_REQUIRED, &payload)
    }

    pub fn push_reservations(
        &mut self,
        kernel: &LoadedKernel,
        stack: &KernelStack,
        handoff_data: &HandoffData,
        address_space: &AddressSpace,
        transition: &Transition,
        framebuffer: Option<&FramebufferInfo>,
        initrd: Option<&InitrdImage>,
    ) -> Result<(), BootProtocolError> {
        let mut list = ReservationList::new();

        // Kernel segments.
        for segment in kernel.segments() {
            list.insert(
                segment.physical_start,
                segment.memory_size,
                RESERVATION_KERNEL,
                1,
            )?;
        }

        // Active page tables.
        unsafe {
            address_space.walk_page_tables(|physical| {
                list.insert(physical, 4096, RESERVATION_PAGE_TABLE, 2)
                    .map_err(|_| EFI_LOAD_ERROR)
            })
        }
        .map_err(|_| BootProtocolError::InvalidTag)?;

        // Kernel bootstrap stack.
        list.insert(stack.physical_start, stack.size(), RESERVATION_STACK, 3)?;

        // Full boot block allocation.
        list.insert(
            handoff_data.boot_info_physical,
            handoff_data.boot_info_capacity as u64,
            RESERVATION_BOOT_BLOCK,
            4,
        )?;

        // Separate memory map scratch allocation.
        list.insert(
            handoff_data.memory_map_physical,
            handoff_data.memory_map_capacity as u64,
            RESERVATION_FIRMWARE,
            6,
        )?;

        // Transition executable page.
        list.insert(
            transition.code_start,
            transition.code_size,
            RESERVATION_TRANSITION,
            7,
        )?;

        // Transition stack.
        list.insert(
            transition.stack_start,
            transition.stack_size(),
            RESERVATION_TRANSITION,
            7,
        )?;

        // Descriptor tables, TSS and emergency stack.
        list.insert(
            transition.descriptor_start,
            transition.descriptor_size(),
            RESERVATION_TRANSITION,
            7,
        )?;

        if let Some(fb) = framebuffer {
            list.insert(fb.physical_base, fb.size as u64, RESERVATION_FRAMEBUFFER, 0)?;
        }

        if let Some(image) = initrd {
            list.insert(
                image.physical_start,
                image.capacity as u64,
                RESERVATION_MODULE,
                5,
            )?;
        }

        list.coalesce()?;

        let mut payload = [0u8; 8 + MAX_RESERVATIONS * RESERVATION_STRIDE];

        write_u32(&mut payload, 0, list.count as u32);

        write_u32(&mut payload, 4, RESERVATION_STRIDE as u32);

        for (index, record) in list.entries[..list.count].iter().enumerate() {
            let offset = 8 + index * RESERVATION_STRIDE;

            write_u64(&mut payload, offset, record.physical_start);

            write_u64(&mut payload, offset + 8, record.length);

            write_u32(&mut payload, offset + 16, record.kind);

            write_u32(&mut payload, offset + 20, record.release_condition);
        }

        self.push_tag(
            TAG_RESERVATIONS,
            TAG_VERSION_1,
            TAG_FLAG_REQUIRED,
            &payload[..8 + list.count * RESERVATION_STRIDE],
        )
    }

    pub unsafe fn push_memory_map(
        &mut self,
        map: &MemoryMap,
        physical_bits: u8,
    ) -> Result<(), BootProtocolError> {
        if !map.validate_layout()
            || map.descriptor_size & 7 != 0
            || !(32..=52).contains(&physical_bits)
        {
            return Err(BootProtocolError::InvalidTag);
        }

        let count = map.descriptor_count();
        let stride = map.descriptor_size;

        if count == 0 || count > u32::MAX as usize || stride > u32::MAX as usize {
            return Err(BootProtocolError::InvalidTag);
        }

        let physical_limit = 1u64 << physical_bits;

        // Validate the final physical memory ranges.
        for i in 0..count {
            let a = map.descriptor(i).ok_or(BootProtocolError::InvalidTag)?;

            if a.memory_type == EFI_MEMORY_MAPPED_IO_PORT_SPACE {
                continue;
            }

            let a_end =
                memory_descriptor_end(&a, physical_limit).ok_or(BootProtocolError::InvalidTag)?;

            for j in 0..i {
                let b = map.descriptor(j).ok_or(BootProtocolError::InvalidTag)?;

                if b.memory_type == EFI_MEMORY_MAPPED_IO_PORT_SPACE {
                    continue;
                }

                let b_end = memory_descriptor_end(&b, physical_limit)
                    .ok_or(BootProtocolError::InvalidTag)?;

                if a.physical_start < b_end && b.physical_start < a_end {
                    return Err(BootProtocolError::InvalidTag);
                }
            }
        }

        let mut prefix = [0u8; 16];

        write_u32(&mut prefix, 0, map.descriptor_version);
        write_u32(&mut prefix, 4, stride as u32);
        write_u32(&mut prefix, 8, count as u32);

        let descriptors = core::slice::from_raw_parts(map.buffer as *const u8, map.size);

        let start = self.used;

        self.push_tag_parts(
            TAG_MEMORY_MAP,
            TAG_VERSION_1,
            TAG_FLAG_REQUIRED,
            &prefix,
            descriptors,
        )?;

        // Clear the known padding inside each descriptor.
        let descriptor_start = start + TAG_HEADER_SIZE + prefix.len();

        for index in 0..count {
            let offset = descriptor_start + index * stride;

            self.buffer[offset + 4..offset + 8].fill(0);
        }

        Ok(())
    }

    pub fn push_kernel_image(&mut self, kernel: &LoadedKernel) -> Result<(), BootProtocolError> {
        let segments = kernel.segments();

        if segments.is_empty() || segments.len() > MAX_LOAD_SEGMENTS {
            return Err(BootProtocolError::InvalidTag);
        }

        let mut payload = [0u8; KERNEL_IMAGE_PREFIX_SIZE + MAX_LOAD_SEGMENTS * KERNEL_SEGMENT_SIZE];

        write_u64(&mut payload, 0, kernel.entry_address);

        // Load bias: zero for fixed-address executables.
        write_u64(&mut payload, 8, 0);

        write_u32(&mut payload, 16, segments.len() as u32);

        write_u32(&mut payload, 20, KERNEL_SEGMENT_SIZE as u32);

        for (index, segment) in segments.iter().enumerate() {
            let offset = KERNEL_IMAGE_PREFIX_SIZE + index * KERNEL_SEGMENT_SIZE;

            write_u64(&mut payload, offset, segment.physical_start);

            write_u64(&mut payload, offset + 8, segment.virtual_start);

            write_u64(&mut payload, offset + 16, segment.memory_size);

            write_u64(&mut payload, offset + 24, segment.file_size);

            write_u32(&mut payload, offset + 32, segment.flags);
        }

        let payload_size = KERNEL_IMAGE_PREFIX_SIZE + segments.len() * KERNEL_SEGMENT_SIZE;

        self.push_tag(
            TAG_KERNEL_IMAGE,
            TAG_VERSION_1,
            TAG_FLAG_REQUIRED,
            &payload[..payload_size],
        )
    }

    pub fn push_boot_stack(&mut self, stack: &KernelStack) -> Result<(), BootProtocolError> {
        let length = stack.size();

        if length < 64 * 1024
            || length & 0xFFF != 0
            || stack.physical_start & 0xFFF != 0
            || stack.virtual_start & 0xFFF != 0
            || stack.virtual_start.checked_add(length) != Some(stack.virtual_end)
        {
            return Err(BootProtocolError::InvalidTag);
        }

        let mut payload = [0u8; BOOT_STACK_PAYLOAD_SIZE];

        write_u64(&mut payload, 0, stack.physical_start);
        write_u64(&mut payload, 8, stack.virtual_start);
        write_u64(&mut payload, 16, length);
        write_u64(&mut payload, 24, stack.initial_rsp());

        self.push_tag(TAG_BOOT_STACK, TAG_VERSION_1, TAG_FLAG_REQUIRED, &payload)
    }

    pub fn push_mappings(
        &mut self,
        address_space: &AddressSpace,
        kernel: &LoadedKernel,
        stack: &KernelStack,
        handoff_data: &HandoffData,
        framebuffer: Option<&FramebufferInfo>,
        pat: &Pat,
        mtrrs: &Mtrrs,
        physical_bits: u8,
        initrd: Option<&InitrdImage>,
    ) -> Result<(), BootProtocolError> {
        let regions = [
            (0, 1u64 << 47, MAPPING_KIND_TRANSITION),
            (
                DIRECT_MAP_OFFSET,
                address_space.direct_map_size(),
                MAPPING_KIND_DIRECT_RAM,
            ),
            (stack.virtual_start, stack.size(), MAPPING_KIND_STACK),
            (
                handoff_data.boot_info_virtual,
                handoff_data.boot_info_capacity as u64,
                MAPPING_KIND_BOOT_BLOCK,
            ),
            (
                handoff_data.memory_map_virtual,
                handoff_data.memory_map_capacity as u64,
                MAPPING_KIND_FIRMWARE,
            ),
            framebuffer.map_or((0, 0, MAPPING_KIND_FRAMEBUFFER), |fb| {
                (fb.virtual_base, fb.size as u64, MAPPING_KIND_FRAMEBUFFER)
            }),
            initrd.map_or(
                (0, 0, MAPPING_KIND_MODULE),
                |image| (
                    image.virtual_start,
                    image.capacity as u64,
                    MAPPING_KIND_MODULE,
                ),
            ),
        ];

        let mut records = [MappingRecord::EMPTY; MAX_MAPPING_RECORDS];

        let mut count = 0usize;

        unsafe {
            address_space.walk_effective_mappings(pat, mtrrs, physical_bits, |mapping| {
                let mut offset = 0u64;

                while offset < mapping.length {
                    let virtual_start = mapping.virtual_start + offset;

                    let physical_start = mapping.physical_start + offset;

                    let (kind, boundary) = mapping_kind_at(virtual_start, kernel, &regions)?;

                    if boundary <= virtual_start {
                        return Err(EFI_LOAD_ERROR);
                    }

                    let length = (mapping.length - offset).min(boundary - virtual_start);

                    let record = MappingRecord {
                        physical_start,
                        virtual_start,
                        length,

                        flags: mapping.flags,
                        cache_type: mapping.cache_type,
                        kind,
                    };

                    if kind == MAPPING_KIND_OTHER {
                        return Err(EFI_LOAD_ERROR);
                    }

                    if kind == MAPPING_KIND_DIRECT_RAM
                        && physical_start.checked_add(DIRECT_MAP_OFFSET) != Some(virtual_start)
                    {
                        return Err(EFI_LOAD_ERROR);
                    }

                    if kind == MAPPING_KIND_TRANSITION && physical_start != virtual_start {
                        return Err(EFI_LOAD_ERROR);
                    }

                    if count != 0 && records[count - 1].can_merge(&record) {
                        records[count - 1].length += length;
                    } else {
                        if count == MAX_MAPPING_RECORDS {
                            return Err(EFI_LOAD_ERROR);
                        }

                        records[count] = record;
                        count += 1;
                    }

                    offset += length;
                }

                Ok(())
            })
        }
        .map_err(|_| BootProtocolError::InvalidTag)?;

        if count == 0 {
            return Err(BootProtocolError::InvalidTag);
        }

        for i in 0..count {
            let a = &records[i];

            if a.flags & 1 == 0 || a.flags & !0x7 != 0 || a.flags & 0x6 == 0x6 {
                return Err(BootProtocolError::InvalidTag);
            }

            let a_end = a
                .physical_start
                .checked_add(a.length)
                .ok_or(BootProtocolError::ArithmeticOverflow)?;

            for b in &records[..i] {
                let b_end = b
                    .physical_start
                    .checked_add(b.length)
                    .ok_or(BootProtocolError::ArithmeticOverflow)?;

                let overlaps = a.physical_start < b_end && b.physical_start < a_end;

                if !overlaps {
                    continue;
                }

                // Aliases must agree on effective cache type.
                if a.cache_type != b.cache_type {
                    return Err(BootProtocolError::InvalidTag);
                }

                // Our current policy requires aliases to
                // agree on whether the memory is writable.
                if (a.flags ^ b.flags) & 0x2 != 0 {
                    return Err(BootProtocolError::InvalidTag);
                }
            }
        }
        let mut payload = [0u8; 8 + MAX_MAPPING_RECORDS * MAPPING_STRIDE];

        write_u32(&mut payload, 0, count as u32);

        write_u32(&mut payload, 4, MAPPING_STRIDE as u32);

        for (index, record) in records[..count].iter().enumerate() {
            let offset = 8 + index * MAPPING_STRIDE;

            write_u64(&mut payload, offset, record.physical_start);

            write_u64(&mut payload, offset + 8, record.virtual_start);

            write_u64(&mut payload, offset + 16, record.length);

            write_u32(&mut payload, offset + 24, record.flags);

            write_u32(&mut payload, offset + 28, record.cache_type);

            write_u32(&mut payload, offset + 32, record.kind);
        }

        self.push_tag(
            TAG_MAPPINGS,
            TAG_VERSION_1,
            TAG_FLAG_REQUIRED,
            &payload[..8 + count * MAPPING_STRIDE],
        )
    }

    fn push_tag_parts(
        &mut self,
        kind: u32,
        version: u16,
        flags: u16,
        first: &[u8],
        second: &[u8],
    ) -> Result<(), BootProtocolError> {
        if kind == 0 || version == 0 {
            return Err(BootProtocolError::InvalidTag);
        }

        if flags & !TAG_FLAG_REQUIRED != 0 {
            return Err(BootProtocolError::InvalidFlags);
        }

        let payload_size = first
            .len()
            .checked_add(second.len())
            .ok_or(BootProtocolError::ArithmeticOverflow)?;

        let tag_size = TAG_HEADER_SIZE
            .checked_add(payload_size)
            .ok_or(BootProtocolError::ArithmeticOverflow)?;

        let padded_size = align_tag(tag_size).ok_or(BootProtocolError::ArithmeticOverflow)?;

        let start = self.used;

        let end = start
            .checked_add(padded_size)
            .ok_or(BootProtocolError::ArithmeticOverflow)?;

        if end > self.buffer.len() {
            return Err(BootProtocolError::BufferTooSmall);
        }

        let new_count = self
            .tag_count
            .checked_add(1)
            .ok_or(BootProtocolError::ArithmeticOverflow)?;

        let tag = &mut self.buffer[start..end];

        tag.fill(0);

        write_u32(tag, 0, kind);
        write_u16(tag, 4, version);
        write_u16(tag, 6, flags);

        write_u32(tag, 8, tag_size as u32);
        write_u32(tag, 12, 0);

        let middle = TAG_HEADER_SIZE + first.len();

        tag[TAG_HEADER_SIZE..middle].copy_from_slice(first);

        tag[middle..tag_size].copy_from_slice(second);

        self.used = end;
        self.tag_count = new_count;

        Ok(())
    }

    pub fn push_tag(
        &mut self,
        kind: u32,
        version: u16,
        flags: u16,
        payload: &[u8],
    ) -> Result<(), BootProtocolError> {
        self.push_tag_parts(kind, version, flags, payload, &[])
    }

    pub fn push_framebuffer(
        &mut self,
        fb: &FramebufferInfo,
        required: bool,
    ) -> Result<(), BootProtocolError> {
        let mut payload = [0u8; 64];

        write_u64(&mut payload, 0, fb.physical_base);
        write_u64(&mut payload, 8, fb.virtual_base);
        write_u64(&mut payload, 16, fb.size as u64);

        write_u32(&mut payload, 24, fb.width as u32);
        write_u32(&mut payload, 28, fb.height as u32);

        write_u32(&mut payload, 32, (fb.pixels_per_scan_line * 4) as u32);

        // Protocol format 1: 32-bit colour masks.
        write_u32(&mut payload, 36, 1);

        write_u32(&mut payload, 40, fb.red_mask);
        write_u32(&mut payload, 44, fb.green_mask);
        write_u32(&mut payload, 48, fb.blue_mask);
        write_u32(&mut payload, 52, fb.reserved_mask);

        write_u32(&mut payload, 56, 4);

        let flags = if required { TAG_FLAG_REQUIRED } else { 0 };

        self.push_tag(TAG_FRAMEBUFFER, TAG_VERSION_1, flags, &payload)
    }

    pub fn push_initrd(
        &mut self,
        image: &InitrdImage,
        required: bool,
    ) -> Result<(), BootProtocolError> {
        const NAME: &[u8] = b"initrd";

        const STRIDE: usize = 40;
        const NAME_OFFSET: usize = 8 + STRIDE;

        let mut payload = [
            0u8;
            NAME_OFFSET + NAME.len()
        ];

        write_u32(&mut payload, 0, 1);
        write_u32(&mut payload, 4, STRIDE as u32);

        write_u64(&mut payload, 8, image.physical_start);
        write_u64(&mut payload, 16, image.virtual_start);
        write_u64(&mut payload, 24, image.size as u64);

        // Module kind: initrd.
        write_u32(&mut payload, 32, 1);

        // Module flags remain zero.
        write_u32(&mut payload, 40, NAME_OFFSET as u32);
        write_u32(&mut payload, 44, NAME.len() as u32);

        payload[NAME_OFFSET..].copy_from_slice(NAME);

        self.push_tag(
            TAG_MODULES,
            TAG_VERSION_1,
            if required {
                TAG_FLAG_REQUIRED
            } else {
                0
            },
            &payload,
        )
    }

    pub fn used_size(&self) -> usize {
        self.used
    }

    pub fn remaining_capacity(&self) -> usize {
        self.buffer.len() - self.used
    }

    pub fn tag_count(&self) -> u32 {
        self.tag_count
    }

    pub fn finish(self) -> &'a [u8] {
        let buffer = self.buffer;

        write_u32(buffer, 16, self.used as u32);
        write_u32(buffer, 20, self.tag_count);

        &buffer[..self.used]
    }
}

fn align_tag(value: usize) -> Option<usize> {
    value
        .checked_add(TAG_ALIGNMENT - 1)
        .map(|value| value & !(TAG_ALIGNMENT - 1))
}

pub fn self_test() -> bool {
    let mut buffer = [0xA5u8; 104];

    let mut writer = match BootBlockWriter::new(&mut buffer, 0x0020_0000, 0xFFFF_FFFF_9100_0000) {
        Ok(writer) => writer,
        Err(_) => return false,
    };

    if writer.used_size() != 56 || writer.tag_count() != 0 {
        return false;
    }

    // Synthetic identifiers for testing only.
    // These are not published protocol tags.

    if writer
        .push_tag(0xFFFF_FFFE, 1, 0, &[0x11, 0x22, 0x33])
        .is_err()
    {
        return false;
    }

    if writer.used_size() != 80 || writer.tag_count() != 1 || writer.remaining_capacity() != 24 {
        return false;
    }

    // Deliberately attempt to exceed the buffer.

    if writer.push_tag(0xFFFF_FFFD, 1, 0, &[0u8; 32]) != Err(BootProtocolError::BufferTooSmall) {
        return false;
    }

    // The failed operation must not change the state.

    if writer.used_size() != 80 || writer.tag_count() != 1 {
        return false;
    }

    if writer.push_tag(0xFFFF_FFFD, 1, 0, &[0x44; 8]).is_err() {
        return false;
    }

    let bytes = writer.finish();

    if bytes.len() != 104 {
        return false;
    }

    // Check the protocol header.

    if bytes[0..8] != BOOT_MAGIC {
        return false;
    }

    if bytes[8..10] != 2u16.to_le_bytes() {
        return false;
    }

    if bytes[16..20] != 104u32.to_le_bytes() {
        return false;
    }

    if bytes[20..24] != 2u32.to_le_bytes() {
        return false;
    }

    // Check the first tag.

    if bytes[56..60] != 0xFFFF_FFFEu32.to_le_bytes() {
        return false;
    }

    if bytes[64..68] != 19u32.to_le_bytes() {
        return false;
    }

    if bytes[72..75] != [0x11, 0x22, 0x33] {
        return false;
    }

    if bytes[75..80] != [0u8; 5] {
        return false;
    }

    // Check the second tag.

    if bytes[80..84] != 0xFFFF_FFFDu32.to_le_bytes() {
        return false;
    }

    if bytes[88..92] != 24u32.to_le_bytes() {
        return false;
    }

    if bytes[96..104] != [0x44u8; 8] {
        return false;
    }

    true
}

pub fn write_boot_block(
    buffer: &mut [u8],
    physical_base: u64,
    virtual_base: u64,
    kernel: &LoadedKernel,
    stack: &KernelStack,
    address_space: &AddressSpace,
    handoff_data: &HandoffData,
    pat: &Pat,
    mtrrs: &Mtrrs,
    physical_bits: u8,
    memory_map: &MemoryMap,
    transition: &Transition,
    framebuffer: Option<&FramebufferInfo>,
    initrd: Option<&InitrdImage>,
    topology: Option<&[u8]>,
	acpi_root: Option<&[u8]>,
) -> Result<usize, BootProtocolError> {
    let mut writer = BootBlockWriter::new(buffer, physical_base, virtual_base)?;

    writer.push_kernel_image(kernel)?;
    writer.push_boot_stack(stack)?;
    writer.push_paging(address_space)?;
    writer.push_mappings(
        address_space,
        kernel,
        stack,
        handoff_data,
        framebuffer,
        pat,
        mtrrs,
        physical_bits,
        initrd
    )?;

    unsafe {
        writer.push_memory_map(memory_map, physical_bits)?;
    }

    writer.push_reservations(
        kernel,
        stack,
        handoff_data,
        address_space,
        transition,
        framebuffer,
        initrd
    )?;

    if let Some(fb) = framebuffer {
        writer.push_framebuffer(fb, kernel.request.requires_tag(TAG_FRAMEBUFFER))?;
    } else if kernel.request.requires_tag(TAG_FRAMEBUFFER) {
        return Err(BootProtocolError::InvalidTag);
    }

    if let Some(image) = initrd {
        writer.push_initrd(
            image,
            kernel.request.requires_tag(TAG_MODULES),
        )?;
    } else if kernel.request.requires_tag(TAG_MODULES) {
        return Err(BootProtocolError::InvalidTag);
    }

    if let Some(payload) = topology {
        writer.push_tag(
            TAG_INTERRUPT_TOPOLOGY,
            TAG_VERSION_1,
            if kernel.request.requires_tag(
                TAG_INTERRUPT_TOPOLOGY
            ) {
                TAG_FLAG_REQUIRED
            } else {
                0
            },
            payload,
        )?;
    } else if kernel.request.requires_tag(
        TAG_INTERRUPT_TOPOLOGY
    ) {
        return Err(BootProtocolError::InvalidTag);
    }

	if let Some(payload) = acpi_root {
		writer.push_tag(
			TAG_ACPI_ROOT,
			TAG_VERSION_1,
			if kernel.request.requires_tag(TAG_ACPI_ROOT) {
				TAG_FLAG_REQUIRED
			} else {
				0
			},
			payload,
		)?;
	} else if kernel.request.requires_tag(TAG_ACPI_ROOT) {
		return Err(BootProtocolError::InvalidTag);
	}

    Ok(writer.finish().len())
}
