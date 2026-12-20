use crate::boot_protocol::{PROFILE_X86_64_4LEVEL, PROTOCOL_MAJOR, PROTOCOL_MINOR};

pub const NOTE_NAME: &[u8] = b"SENTINEL\0";
pub const NOTE_TYPE: u32 = 0x53425032;
pub const NOTE_DESCRIPTOR_SIZE: usize = 32;

pub const CORE_TAGS: u64 = 0x7E;

// Only advertise tags we can actually supply.
const SUPPORTED_TAGS: u64 =
    CORE_TAGS
    | (1u64 << 7)
    | (1u64 << 8)
    | (1u64 << 9)
    | (1u64 << 10);

const SUPPORTED_FEATURES: u64 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BootRequest {
    pub major: u16,
    pub minimum_minor: u16,
    pub profile: u32,

    pub required_tags: u64,
    pub required_features: u64,
    pub optional_tags: u64,
}

const _: () = {
    assert!(core::mem::size_of::<BootRequest>() == 32);
};

impl BootRequest {
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != NOTE_DESCRIPTOR_SIZE {
            return Err("Invalid boot request size.");
        }

        let request = Self {
            major: u16::from_le_bytes(bytes[0..2].try_into().unwrap()),

            minimum_minor: u16::from_le_bytes(bytes[2..4].try_into().unwrap()),

            profile: u32::from_le_bytes(bytes[4..8].try_into().unwrap()),

            required_tags: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),

            required_features: u64::from_le_bytes(bytes[16..24].try_into().unwrap()),

            optional_tags: u64::from_le_bytes(bytes[24..32].try_into().unwrap()),
        };

        request.validate()?;

        Ok(request)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.major != PROTOCOL_MAJOR {
            return Err("Unsupported boot protocol major.");
        }

        if self.minimum_minor > PROTOCOL_MINOR {
            return Err("Unsupported boot protocol minor.");
        }

        if self.profile != PROFILE_X86_64_4LEVEL {
            return Err("Unsupported boot profile.");
        }

        if (self.required_tags | self.optional_tags) & 1 != 0 {
            return Err("Invalid tag zero requested.");
        }

        if self.required_tags & !SUPPORTED_TAGS != 0 {
            return Err("Unsupported required boot tags.");
        }

        if self.required_features & !SUPPORTED_FEATURES != 0 {
            return Err("Unsupported required boot features.");
        }

        Ok(())
    }

    pub fn requires_tag(&self, kind: u32) -> bool {
        if kind == 0 || kind >= 64 {
            return false;
        }

        let mask = 1u64 << kind;

        (self.required_tags | CORE_TAGS) & mask != 0
    }

    pub fn wants_tag(&self, kind: u32) -> bool {
        if kind == 0 || kind >= 64 {
            return false;
        }

        self.requires_tag(kind) || self.optional_tags & (1u64 << kind) != 0
    }
}
