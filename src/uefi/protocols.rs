use super::guid::EfiGuid;

use super::graphics::EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID;
use super::loaded_image::EFI_LOADED_IMAGE_PROTOCOL_GUID;
use super::pci_io::PCI_IO_PROTOCOL_GUID;
use super::simple_file_system::EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID;

pub const EFI_DEVICE_PATH_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0x09576e91,
        0x6d3f,
        0x11d2,
        [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
    );



pub const EFI_DEVICE_PATH_TO_TEXT_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0x8b843e20,
        0x8132,
        0x4852,
        [0x90, 0xcc, 0x55, 0x1a, 0x4e, 0x4a, 0x7f, 0x1c],
    );

pub const EFI_EDID_DISCOVERED_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0x1c0c34f6,
        0xd380,
        0x41fa,
        [0xa0, 0x49, 0x8a, 0xd0, 0x6c, 0x1a, 0x66, 0xaa],
    );

pub const EFI_EDID_ACTIVE_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0xbd8c1056,
        0x9f36,
        0x44ec,
        [0x92, 0xa8, 0xa6, 0x33, 0x7f, 0x81, 0x79, 0x86],
    );

pub const EFI_USB_IO_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0x2b2f68d6,
        0x0cd2,
        0x44cf,
        [0x8e, 0x8b, 0xbb, 0xa2, 0x0b, 0x1b, 0x5b, 0x75],
    );

pub const EFI_BLOCK_IO_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0x964e5b21,
        0x6459,
        0x11d2,
        [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
    );

pub const EFI_DISK_IO_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0xce345171,
        0xba0b,
        0x11d2,
        [0x8e, 0x4f, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
    );

pub const EFI_SIMPLE_TEXT_INPUT_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0x387477c1,
        0x69c7,
        0x11d2,
        [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
    );

pub const EFI_SIMPLE_TEXT_OUTPUT_PROTOCOL_GUID: EfiGuid =
    EfiGuid::new(
        0x387477c2,
        0x69c7,
        0x11d2,
        [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
    );

pub const EFI_DECOMPRESS_PROTOCOL: EfiGuid = 
	EfiGuid::new(
            0xd8117cfe,
            0x94a6,
            0x11d4,
            [0x9a, 0x3a, 0x00, 0x90, 0x27, 0x3f, 0xc1, 0x4d],
        );

// Order determines which protocol is preferred
// when displaying a handle's short description.
pub const KNOWN_PROTOCOLS: &[(EfiGuid, &str)] = &[
    (
        EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID,
        "Graphics Output",
    ),
    (
        EFI_EDID_ACTIVE_PROTOCOL_GUID,
        "EDID Active",
    ),
    (
        EFI_EDID_DISCOVERED_PROTOCOL_GUID,
        "EDID Discovered",
    ),
    (
        EFI_USB_IO_PROTOCOL_GUID,
        "USB I/O",
    ),
    (
        EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
        "Simple File System",
    ),
    (
        EFI_BLOCK_IO_PROTOCOL_GUID,
        "Block I/O",
    ),
    (
        EFI_DISK_IO_PROTOCOL_GUID,
        "Disk I/O",
    ),
    (
        PCI_IO_PROTOCOL_GUID,
        "PCI I/O",
    ),
    (
        EFI_LOADED_IMAGE_PROTOCOL_GUID,
        "Loaded Image",
    ),
    (
        EFI_SIMPLE_TEXT_INPUT_PROTOCOL_GUID,
        "Simple Text Input",
    ),
    (
        EFI_SIMPLE_TEXT_OUTPUT_PROTOCOL_GUID,
        "Simple Text Output",
    ),
    (
        EFI_DEVICE_PATH_TO_TEXT_PROTOCOL_GUID,
        "Device Path To Text",
    ),
    (
        EFI_DEVICE_PATH_PROTOCOL_GUID,
        "Device Path",
    ),
	(
		EFI_DECOMPRESS_PROTOCOL,
		"EFI Decompress"
	),
];

pub fn protocol_name(
    guid: &EfiGuid,
) -> Option<&'static str> {
    for &(known_guid, name) in KNOWN_PROTOCOLS {
        if known_guid == *guid {
            return Some(name);
        }
    }

    None
}