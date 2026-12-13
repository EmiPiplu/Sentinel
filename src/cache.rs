use core::arch::x86_64::{__cpuid, __cpuid_count};

use crate::cpu::CpuFeatures;

#[derive(Clone, Copy)]
pub struct CacheInfo {
    pub level: u8,
    pub kind: u8,

    pub line_size: u64,
    pub partitions: u64,
    pub ways: u64,
    pub sets: u64,

    pub sharing_ids: u32,
    pub size_bytes: Option<u64>,
}

impl CacheInfo {
    const EMPTY: Self = Self {
        level: 0,
        kind: 0,
        line_size: 0,
        partitions: 0,
        ways: 0,
        sets: 0,
        sharing_ids: 0,
        size_bytes: None,
    };

    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            1 => "Data",
            2 => "Instruction",
            3 => "Unified",
            _ => "Unknown",
        }
    }
}

pub struct CpuCaches {
    pub source: Option<u32>,
    pub entries: [CacheInfo; 32],
    pub count: usize,

    pub legacy_l1: Option<(u32, u32)>,
    pub legacy_l2_l3: Option<(u32, u32)>,
}

impl CpuCaches {
    pub fn detect(cpu: &CpuFeatures) -> Self {
        let mut result = Self {
            source: None,
            entries: [CacheInfo::EMPTY; 32],
            count: 0,

            legacy_l1: None,
            legacy_l2_l3: None,
        };

        let amd = cpu.vendor == *b"AuthenticAMD";

        if amd {
            if cpu.max_extended_leaf >= 0x8000_001D {
                let ext = __cpuid(0x8000_0001);

                if ext.ecx & (1 << 22) != 0 {
                    result.enumerate(0x8000_001D);
                }
            }

            if cpu.max_extended_leaf >= 0x8000_0005 {
                let r = __cpuid(0x8000_0005);

                result.legacy_l1 = Some((r.ecx, r.edx));
            }

            if cpu.max_extended_leaf >= 0x8000_0006 {
                let r = __cpuid(0x8000_0006);

                result.legacy_l2_l3 = Some((r.ecx, r.edx));
            }
        } else if cpu.max_basic_leaf >= 4 {
            result.enumerate(4);
        }

        result
    }
    fn enumerate(&mut self, leaf: u32) {
        self.count = 0;

        for index in 0..self.entries.len() {
            let r = __cpuid_count(leaf, index as u32);

            let kind = (r.eax & 0x1F) as u8;

            if kind == 0 {
                break;
            }

            let line_size = ((r.ebx & 0xFFF) as u64) + 1;

            let partitions = (((r.ebx >> 12) & 0x3FF) as u64) + 1;

            let ways = (((r.ebx >> 22) & 0x3FF) as u64) + 1;

            let sets = r.ecx as u64 + 1;

            let size_bytes = line_size
                .checked_mul(partitions)
                .and_then(|v| v.checked_mul(ways))
                .and_then(|v| v.checked_mul(sets));

            self.entries[index] = CacheInfo {
                kind,
                level: ((r.eax >> 5) & 0x7) as u8,

                line_size,
                partitions,
                ways,
                sets,

                sharing_ids: ((r.eax >> 14) & 0xFFF) + 1,

                size_bytes,
            };

            self.count += 1;
        }

        if self.count != 0 {
            self.source = Some(leaf);
        }
    }
}
