use core::arch::x86_64::{__cpuid, __cpuid_count};

use crate::cpu::CpuFeatures;

#[derive(Clone, Copy)]
pub struct TopologyLevel {
    pub level_type: u8,
    pub shift: u8,
    pub logical_processors: u16,
    pub apic_id: u32,
}

impl TopologyLevel {
    const EMPTY: Self = Self {
        level_type: 0,
        shift: 0,
        logical_processors: 0,
        apic_id: 0,
    };
}

pub struct CpuTopology {
    pub source: Option<u32>,
    pub levels: [TopologyLevel; 32],
    pub level_count: usize,

    pub initial_apic_id: u8,
    pub legacy_logical_count: Option<u8>,

    pub amd_extended_apic_id: Option<u32>,
    pub amd_core_register: Option<u32>,
    pub amd_node_register: Option<u32>,
}

impl CpuTopology {
    pub fn detect(cpu: &CpuFeatures) -> Self {
        let leaf1 = __cpuid(1);

        let mut result = Self {
            source: None,
            levels: [TopologyLevel::EMPTY; 32],
            level_count: 0,

            initial_apic_id: (leaf1.ebx >> 24) as u8,

            legacy_logical_count: if leaf1.edx & (1 << 28) != 0 {
                Some(((leaf1.ebx >> 16) & 0xFF) as u8)
            } else {
                None
            },

            amd_extended_apic_id: None,
            amd_core_register: None,
            amd_node_register: None,
        };

        let amd = cpu.vendor == *b"AuthenticAMD";

        let candidates = [
            (0x8000_0026, amd && cpu.max_extended_leaf >= 0x8000_0026),
            (
                0x1F,
                cpu.vendor == *b"GenuineIntel" && cpu.max_basic_leaf >= 0x1F,
            ),
            (0x0B, cpu.max_basic_leaf >= 0x0B),
        ];

        for (leaf, supported) in candidates {
            if !supported {
                continue;
            }

            if result.enumerate(leaf) {
                break;
            }
        }

        if amd && cpu.max_extended_leaf >= 0x8000_001E {
            let ext = __cpuid(0x8000_0001);

            if ext.ecx & (1 << 22) != 0 {
                let topology = __cpuid(0x8000_001E);

                result.amd_extended_apic_id = Some(topology.eax);

                result.amd_core_register = Some(topology.ebx);

                result.amd_node_register = Some(topology.ecx);
            }
        }

        result
    }

    fn enumerate(&mut self, leaf: u32) -> bool {
        self.level_count = 0;

        for index in 0..self.levels.len() {
            let r = __cpuid_count(leaf, index as u32);

            let level_type = ((r.ecx >> 8) & 0xFF) as u8;

            let logical_processors = (r.ebx & 0xFFFF) as u16;

            if level_type == 0 || logical_processors == 0 {
                break;
            }

            self.levels[index] = TopologyLevel {
                level_type,
                shift: (r.eax & 0x1F) as u8,
                logical_processors,
                apic_id: r.edx,
            };

            self.level_count += 1;
        }

        if self.level_count != 0 {
            self.source = Some(leaf);
            true
        } else {
            false
        }
    }
}

pub fn level_name(leaf: u32, level_type: u8) -> &'static str {
    if leaf == 0x8000_0026 {
        match level_type {
            1 => "Core",
            2 => "Complex",
            3 => "CCD / Die",
            4 => "Socket",
            _ => "Unknown",
        }
    } else {
        match level_type {
            1 => "SMT / Thread",
            2 => "Core",
            3 => "Module",
            4 => "Tile",
            5 => "Die",
            6 => "Die group",
            _ => "Unknown",
        }
    }
}
