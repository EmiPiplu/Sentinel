pub const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
pub const ELF_CLASS_64: u8 = 2;
pub const ELF_DATA_LITTLE_ENDIAN: u8 = 1;
pub const ELF_TYPE_EXECUTABLE: u16 = 2;
pub const ELF_MACHINE_X86_64: u16 = 0x3E;
pub const ELF_VERSION_CURRENT: u32 = 1;

pub const ELF_PROGRAM_TYPE_LOAD: u32 = 1;
pub const ELF_PROGRAM_FLAG_EXECUTE: u32 = 1;
pub const ELF_PROGRAM_FLAG_WRITE: u32 = 2;
pub const ELF_PROGRAM_TYPE_NOTE: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Elf64Header {
    pub ident: [u8; 16],

    pub elf_type: u16,
    pub machine: u16,
    pub version: u32,

    pub entry: u64,

    pub program_header_offset: u64,
    pub section_header_offset: u64,

    pub flags: u32,

    pub header_size: u16,
    pub program_header_entry_size: u16,
    pub program_header_entry_count: u16,

    pub section_header_entry_size: u16,
    pub section_header_entry_count: u16,

    pub section_name_string_table_index: u16,
}

impl Elf64Header {
    pub fn valid_magic(&self) -> bool {
        self.ident[0] == ELF_MAGIC[0]
            && self.ident[1] == ELF_MAGIC[1]
            && self.ident[2] == ELF_MAGIC[2]
            && self.ident[3] == ELF_MAGIC[3]
    }

    pub fn is_64_bit(&self) -> bool {
        self.ident[4] == ELF_CLASS_64
    }

    pub fn is_little_endian(&self) -> bool {
        self.ident[5] == ELF_DATA_LITTLE_ENDIAN
    }

    pub fn valid_version(&self) -> bool {
        self.version == ELF_VERSION_CURRENT
    }

    pub fn is_x86_64(&self) -> bool {
        self.machine == ELF_MACHINE_X86_64
    }

    pub fn is_executable(&self) -> bool {
        self.elf_type == ELF_TYPE_EXECUTABLE
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Elf64ProgramHeader {
    pub program_type: u32,
    pub flags: u32,

    pub offset: u64,
    pub virtual_address: u64,
    pub physical_address: u64,

    pub file_size: u64,
    pub memory_size: u64,

    pub align: u64,
}

impl Elf64ProgramHeader {
    pub fn is_load(&self) -> bool {
        self.program_type == ELF_PROGRAM_TYPE_LOAD
    }

    pub fn is_executable(&self) -> bool {
        (self.flags & ELF_PROGRAM_FLAG_EXECUTE) != 0
    }

    pub fn is_note(&self) -> bool {
        self.program_type == ELF_PROGRAM_TYPE_NOTE
    }
}
