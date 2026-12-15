use crate::boot_info::FramebufferInfo;

use super::guid::EfiGuid;
use super::types::*;

pub const EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID: EfiGuid = EfiGuid::new(
    0x9042a9de,
    0x23dc,
    0x4a38,
    [0x96, 0xfb, 0x7a, 0xde, 0xd0, 0x80, 0x51, 0x6a],
);

pub const PIXEL_RED_GREEN_BLUE_RESERVED_8_BIT_PER_COLOR: u32 = 0;
pub const PIXEL_BLUE_GREEN_RED_RESERVED_8_BIT_PER_COLOR: u32 = 1;
pub const PIXEL_BIT_MASK: u32 = 2;
pub const PIXEL_BLT_ONLY: u32 = 3;
pub const PIXEL_FORMAT_MAX: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EfiPixelBitmask {
    pub red_mask: u32,
    pub green_mask: u32,
    pub blue_mask: u32,
    pub reserved_mask: u32,
}

#[repr(C)]
pub struct EfiGraphicsOutputModeInformation {
    pub version: u32,
    pub horizontal_resolution: u32,
    pub vertical_resolution: u32,
    pub pixel_format: u32,
    pub pixel_information: EfiPixelBitmask,
    pub pixels_per_scan_line: u32,
}

#[repr(C)]
pub struct EfiGraphicsOutputProtocolMode {
    pub max_mode: u32,
    pub mode: u32,
    pub info: *mut EfiGraphicsOutputModeInformation,
    pub size_of_info: usize,
    pub frame_buffer_base: EfiPhysicalAddress,
    pub frame_buffer_size: usize,
}

#[repr(C)]
pub struct EfiGraphicsOutputProtocol {
    pub query_mode: usize,
    pub set_mode: usize,
    pub blt: usize,
    pub mode: *mut EfiGraphicsOutputProtocolMode,
}

pub struct GraphicsOutput {
    protocol: *mut EfiGraphicsOutputProtocol,
}

impl GraphicsOutput {
    pub unsafe fn new(protocol: *mut EfiGraphicsOutputProtocol) -> Option<Self> {
        if protocol.is_null() {
            return None;
        }

        Some(Self { protocol })
    }

    pub unsafe fn framebuffer_info(&self) -> Option<FramebufferInfo> {
        let mode = (*self.protocol).mode;

        if mode.is_null() {
            return None;
        }

        let info = (*mode).info;

        if info.is_null()
            || (*mode).size_of_info < core::mem::size_of::<EfiGraphicsOutputModeInformation>()
            || (*mode).mode >= (*mode).max_mode
        {
            return None;
        }

        let framebuffer_base = (*mode).frame_buffer_base;
        let framebuffer_size = (*mode).frame_buffer_size;

        if framebuffer_base == 0 || framebuffer_size == 0 {
            return None;
        }

        let pixel_format = (*info).pixel_format;

        if pixel_format == PIXEL_BLT_ONLY {
            return None;
        }

        Some(FramebufferInfo {
            // Temporary. This will be replaced by a high virtual mapping later.
            base: framebuffer_base as *mut u8,
            size: framebuffer_size,

            width: (*info).horizontal_resolution as usize,
            height: (*info).vertical_resolution as usize,
            pixels_per_scan_line: (*info).pixels_per_scan_line as usize,

            pixel_format,

            red_mask: (*info).pixel_information.red_mask,
            green_mask: (*info).pixel_information.green_mask,
            blue_mask: (*info).pixel_information.blue_mask,
            reserved_mask: (*info).pixel_information.reserved_mask,

            physical_base: framebuffer_base,
            virtual_base: framebuffer_base,
        })
    }
}

pub unsafe fn discover_framebuffer(boot_services: &super::BootServices) -> Option<FramebufferInfo> {
    let protocol = boot_services
        .locate_protocol::<EfiGraphicsOutputProtocol>(&EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID)
        .ok()?;

    let graphics = GraphicsOutput::new(protocol)?;

    let mut fb = graphics.framebuffer_info()?;

    match fb.pixel_format {
        PIXEL_RED_GREEN_BLUE_RESERVED_8_BIT_PER_COLOR => {
            fb.red_mask = 0x000000FF;
            fb.green_mask = 0x0000FF00;
            fb.blue_mask = 0x00FF0000;
        }

        PIXEL_BLUE_GREEN_RED_RESERVED_8_BIT_PER_COLOR => {
            fb.red_mask = 0x00FF0000;
            fb.green_mask = 0x0000FF00;
            fb.blue_mask = 0x000000FF;
        }

        _ => return None,
    }

    fb.reserved_mask = 0xFF000000;

    if fb.width == 0 || fb.height == 0 || fb.pixels_per_scan_line < fb.width {
        return None;
    }

    let pitch = fb.pixels_per_scan_line.checked_mul(4)?;

    if pitch > u32::MAX as usize
        || pitch.checked_mul(fb.height)? > fb.size
        || fb.physical_base & 3 != 0
        || fb.physical_base.checked_add(fb.size as u64).is_none()
    {
        return None;
    }

    Some(fb)
}
