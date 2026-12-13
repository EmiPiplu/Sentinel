use core::arch::x86_64::__cpuid;

use crate::cpu_state::{read_cr0, read_msr};
use crate::uefi::console::Console;

const MSR_PAT: u32 = 0x277;

const MSR_MTRRCAP: u32 = 0xFE;
const MSR_MTRR_DEF_TYPE: u32 = 0x2FF;

const MSR_MTRR_PHYSBASE0: u32 = 0x200;
const MSR_MTRR_PHYSMASK0: u32 = 0x201;

const FIXED_MTRRS: [u32; 11] = [
    0x250,
    0x258,
    0x259,
    0x268,
    0x269,
    0x26A,
    0x26B,
    0x26C,
    0x26D,
    0x26E,
    0x26F,
];

pub fn type_name(value: u8) -> &'static str {
    match value {
        0 => "UC",
        1 => "WC",
        4 => "WT",
        5 => "WP",
        6 => "WB",
        7 => "UC-",
        _ => "Reserved",
    }
}

pub struct Pat {
    pub entries: [u8; 8],
}

impl Pat {
    pub unsafe fn capture() -> Option<Self> {
        let features = __cpuid(1);

        // MSR and PAT support.
        if features.edx & (1 << 5) == 0
            || features.edx & (1 << 16) == 0
        {
            return None;
        }

        let raw = read_msr(MSR_PAT);

        Some(Self {
            entries: raw.to_le_bytes(),
        })
    }

    pub fn memory_type(&self, index: u32) -> Option<u8> {
        self.entries.get(index as usize).copied()
    }

    pub fn find(&self, memory_type: u8) -> Option<u32> {
        self.entries
            .iter()
            .position(|&entry| entry == memory_type)
            .map(|index| index as u32)
    }
}

#[derive(Clone, Copy)]
pub struct VariableMtrr {
    pub base: u64,
    pub mask: u64,
}

pub struct Mtrrs {
    pub capabilities: u64,
    pub default_type: u64,

    pub variable_count: usize,
    pub variable: [VariableMtrr; 255],

    pub fixed: [u64; 11],
}

impl Mtrrs {
    pub unsafe fn capture() -> Option<Self> {
        let features = __cpuid(1);

        // MSR and MTRR support.
        if features.edx & (1 << 5) == 0
            || features.edx & (1 << 12) == 0
        {
            return None;
        }

        let capabilities = read_msr(MSR_MTRRCAP);
        let default_type = read_msr(MSR_MTRR_DEF_TYPE);

        let variable_count =
            (capabilities & 0xFF) as usize;

        let mut result = Self {
            capabilities,
            default_type,
            variable_count,

            variable: [VariableMtrr {
                base: 0,
                mask: 0,
            }; 255],

            fixed: [0; 11],
        };

        for index in 0..variable_count {
            let offset = index as u32 * 2;

            result.variable[index] = VariableMtrr {
                base: read_msr(
                    MSR_MTRR_PHYSBASE0 + offset
                ),
                mask: read_msr(
                    MSR_MTRR_PHYSMASK0 + offset
                ),
            };
        }

        // Fixed-range MTRRs supported.
        if capabilities & (1 << 8) != 0 {
            for (index, msr) in
                FIXED_MTRRS.iter().enumerate()
            {
                result.fixed[index] = read_msr(*msr);
            }
        }

        Some(result)
    }

    pub fn enabled(&self) -> bool {
        self.default_type & (1 << 11) != 0
    }

    pub fn fixed_enabled(&self) -> bool {
        self.enabled()
            && self.capabilities & (1 << 8) != 0
            && self.default_type & (1 << 10) != 0
    }
    fn fixed_type_at(&self, physical: u64) -> (u8, u64) {
        let (register, slot, granularity) =
            if physical < 0x80000 {
                (0, physical / 0x10000, 0x10000)
            } else if physical < 0xC0000 {
                let offset = physical - 0x80000;

                (
                    1 + offset / 0x20000,
                    (offset % 0x20000) / 0x4000,
                    0x4000,
                )
            } else {
                let offset = physical - 0xC0000;

                (
                    3 + offset / 0x8000,
                    (offset % 0x8000) / 0x1000,
                    0x1000,
                )
            };

        let value =
            (self.fixed[register as usize] >> (slot * 8))
                as u8;

        let end =
            (physical & !(granularity - 1)) + granularity;

        (value, end)
    }

    pub fn type_at(
        &self,
        physical: u64,
        physical_bits: u8,
    ) -> Option<(u8, u64)> {
        if !(32..=52).contains(&physical_bits)
            || !self.enabled()
        {
            return None;
        }

        let limit = 1u64 << physical_bits;

        if physical >= limit {
            return None;
        }

        if self.fixed_enabled() && physical < 0x100000 {
            let result = self.fixed_type_at(physical);

            return match result.0 {
                0 | 6 => Some(result),
                _ => None,
            };
        }

        let mut next_boundary = limit;
        let mut matched_type = None;

        for entry in &self.variable[..self.variable_count] {
            if !entry.enabled() {
                continue;
            }

            let (start, end, memory_type) =
                entry.range(physical_bits)?;

            if physical < start {
                next_boundary = next_boundary.min(start);
                continue;
            }

            if physical >= end {
                continue;
            }

            next_boundary = next_boundary.min(end);

            matched_type = Some(match (
                matched_type,
                memory_type,
            ) {
                (None, 0 | 6) => memory_type,

                // UC takes precedence over WB.
                (Some(0), 0 | 6) => 0,
                (Some(6), 0) => 0,

                (Some(6), 6) => 6,

                _ => return None,
            });
        }

        let memory_type = matched_type.unwrap_or(
            (self.default_type & 0xFF) as u8
        );

        match memory_type {
            0 | 6 => Some((memory_type, next_boundary)),
            _ => None,
        }
    }

}

pub fn dump(
    console: &mut Console,
    pat: &Pat,
    mtrrs: &Mtrrs,
) {
    console.write_line("=== MEMORY TYPES ===");

    console.write_str("CR0: ");
    console.write_u64_hex(read_cr0());
    console.write_line("");

    console.write_line("");
    console.write_line("PAT entries:");

    for (index, entry) in pat.entries.iter().enumerate() {
        console.write_str("  PAT ");
        console.write_u64_dec(index as u64);
        console.write_str(": ");

        console.write_str(type_name(*entry));
        console.write_str(" (");
        console.write_u64_hex(*entry as u64);
        console.write_line(")");
    }

    console.write_line("");
    console.write_line("MTRR configuration:");

    console.write_str("  Capabilities: ");
    console.write_u64_hex(mtrrs.capabilities);
    console.write_line("");

    console.write_str("  Default type: ");
    console.write_u64_hex(mtrrs.default_type);
    console.write_line("");

    console.write_str("  Enabled: ");
    console.write_line(
        if mtrrs.enabled() { "YES" } else { "NO" }
    );

    console.write_str("  Fixed enabled: ");
    console.write_line(
        if mtrrs.fixed_enabled() { "YES" } else { "NO" }
    );

    console.write_str("  Default memory type: ");
    console.write_line(
        type_name((mtrrs.default_type & 0xFF) as u8)
    );

    console.write_line("");
    console.write_line("Variable MTRRs:");

    for index in 0..mtrrs.variable_count {
        let entry = &mtrrs.variable[index];

        console.write_str("  MTRR ");
        console.write_u64_dec(index as u64);

        if entry.mask & (1 << 11) != 0 {
            console.write_line(" [VALID]");
        } else {
            console.write_line(" [DISABLED]");
        }

        console.write_str("    Base: ");
        console.write_u64_hex(entry.base);
        console.write_line("");

        console.write_str("    Mask: ");
        console.write_u64_hex(entry.mask);
        console.write_line("");

        console.write_str("    Type: ");
        console.write_line(
            type_name((entry.base & 0xFF) as u8)
        );
    }

    if mtrrs.fixed_enabled() {
        console.write_line("");
        console.write_line("Fixed MTRRs:");

        for (index, value) in mtrrs.fixed.iter().enumerate() {
            console.write_str("  MSR ");
            console.write_u64_hex(FIXED_MTRRS[index] as u64);
            console.write_str(": ");
            console.write_u64_hex(*value);
            console.write_line("");
        }
    }

    console.write_line("");
}

impl VariableMtrr {
    pub fn enabled(&self) -> bool {
        self.mask & (1 << 11) != 0
    }

    pub fn range(
        &self,
        physical_bits: u8,
    ) -> Option<(u64, u64, u8)> {
        if !self.enabled()
            || !(32..=52).contains(&physical_bits)
        {
            return None;
        }

        let limit = 1u64 << physical_bits;
        let address_mask = (limit - 1) & !0xFFF;

        let base = self.base & address_mask;
        let mask = self.mask & address_mask;

        let length =
            ((!mask) & address_mask) + 0x1000;

        if !length.is_power_of_two()
            || base & (length - 1) != 0
        {
            return None;
        }

        let end = base.checked_add(length)?;

        if end > limit {
            return None;
        }

        Some((
            base,
            end,
            (self.base & 0xFF) as u8,
        ))
    }
}

pub fn effective_type(
    pat_type: u8,
    mtrr_type: u8,
) -> Option<u32> {
    match (pat_type, mtrr_type) {
        // Effective UC.
        (0, 0 | 6) => Some(0),
        (6, 0) => Some(0),

        // Effective WB.
        (6, 6) => Some(3),

        _ => None,
    }
}

pub fn global_cache_disabled() -> bool {
    let cr0 = unsafe { read_cr0() };

    cr0 & ((1 << 30) | (1 << 29)) != 0
}