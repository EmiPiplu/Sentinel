use crate::cpu::CpuFeatures;
use core::arch::x86_64::__cpuid;

pub struct SvmCapabilities {
    pub revision: u8,
    pub asid_count: u32,
    pub flags: u32,
}

impl SvmCapabilities {
    pub fn detect(cpu: &CpuFeatures) -> Option<Self> {
        if !cpu.svm || cpu.max_extended_leaf < 0x8000_000A {
            return None;
        }

        let result = __cpuid(0x8000_000A);

        Some(Self {
            revision: (result.eax & 0xFF) as u8,
            asid_count: result.ebx,
            flags: result.edx,
        })
    }

    fn has(&self, bit: u32) -> bool {
        self.flags & (1u32 << bit) != 0
    }
}

impl SvmCapabilities {
    pub fn feature_rows(&self) -> impl AsRef<[(&'static str, bool)]> {
        [
            ("Nested paging", self.has(0)),
            ("LBR virtualisation", self.has(1)),
            ("SVM lock", self.has(2)),
            ("NRIP save", self.has(3)),
            ("TSC rate control", self.has(4)),
            ("VMCB clean bits", self.has(5)),
            ("Flush by ASID", self.has(6)),
            ("Decode assists", self.has(7)),
            ("Pause filtering", self.has(10)),
            ("Pause filter threshold", self.has(12)),
            ("AVIC", self.has(13)),
            ("Virtual VMLOAD/VMSAVE", self.has(15)),
            ("Virtual GIF", self.has(16)),
        ]
    }
}

use crate::cpu_state::read_msr;

const MSR_VM_CR: u32 = 0xC001_0114;

pub struct SvmFirmwareState {
    pub vm_cr: u64,
    pub locked: bool,
    pub disabled: bool,
}

impl SvmFirmwareState {
    pub fn detect(cpu: &CpuFeatures) -> Option<Self> {
        if !cpu.svm || cpu.vendor != *b"AuthenticAMD" || cpu.hypervisor {
            return None;
        }

        let vm_cr = unsafe { read_msr(MSR_VM_CR) };

        Some(Self {
            vm_cr,
            locked: vm_cr & (1 << 3) != 0,
            disabled: vm_cr & (1 << 4) != 0,
        })
    }
}
