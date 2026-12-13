use crate::cpu::CpuFeatures;
use core::arch::asm;

pub struct CpuState {
    pub cr0: u64,
    pub cr3: u64,
    pub cr4: u64,
    pub efer: u64,
    pub xcr0: Option<u64>,
}

pub(crate) fn read_cr0() -> u64 {
    let value: u64;

    unsafe {
        asm!(
            "mov {}, cr0",
            out(reg) value,
            options(nomem, nostack, preserves_flags),
        );
    }

    value
}

fn read_cr3() -> u64 {
    let value: u64;

    unsafe {
        asm!(
            "mov {}, cr3",
            out(reg) value,
            options(nomem, nostack, preserves_flags),
        );
    }

    value
}

pub(crate) fn read_cr4() -> u64 {
    let value: u64;

    unsafe {
        asm!(
            "mov {}, cr4",
            out(reg) value,
            options(nomem, nostack, preserves_flags),
        );
    }

    value
}

pub(crate) unsafe fn read_msr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;

    unsafe {
        asm!(
            "rdmsr",
            in("ecx") msr,
            out("eax") low,
            out("edx") high,
            options(nomem, nostack, preserves_flags),
        );
    }

    ((high as u64) << 32) | low as u64
}

const MSR_EFER: u32 = 0xC000_0080;

unsafe fn read_xcr0() -> u64 {
    let low: u32;
    let high: u32;

    unsafe {
        asm!(
            "xgetbv",
            in("ecx") 0u32,
            out("eax") low,
            out("edx") high,
            options(nomem, nostack, preserves_flags),
        );
    }

    ((high as u64) << 32) | low as u64
}

impl CpuState {
    pub fn capture(features: &CpuFeatures) -> Self {
        let cr0 = read_cr0();
        let cr3 = read_cr3();
        let cr4 = read_cr4();

        let efer = unsafe { read_msr(MSR_EFER) };

        let xcr0 = if features.xsave && (cr4 & (1 << 18)) != 0 {
            Some(unsafe { read_xcr0() })
        } else {
            None
        };

        Self {
            cr0,
            cr3,
            cr4,
            efer,
            xcr0,
        }
    }
}

impl CpuState {
    pub fn configuration_rows(&self) -> impl AsRef<[(&'static str, bool)]> {
        [
            // CR0
            ("Protected mode", self.cr0 & (1 << 0) != 0),
            ("FPU emulation", self.cr0 & (1 << 2) != 0),
            ("Task switched", self.cr0 & (1 << 3) != 0),
            ("Write protection", self.cr0 & (1 << 16) != 0),
            ("Paging", self.cr0 & (1 << 31) != 0),
            // CR4
            ("PAE", self.cr4 & (1 << 5) != 0),
            ("Global pages", self.cr4 & (1 << 7) != 0),
            ("OSFXSR", self.cr4 & (1 << 9) != 0),
            ("OSXMMEXCPT", self.cr4 & (1 << 10) != 0),
            ("UMIP", self.cr4 & (1 << 11) != 0),
            ("LA57", self.cr4 & (1 << 12) != 0),
            ("VMXE", self.cr4 & (1 << 13) != 0),
            ("PCID", self.cr4 & (1 << 17) != 0),
            ("OSXSAVE", self.cr4 & (1 << 18) != 0),
            ("SMEP", self.cr4 & (1 << 20) != 0),
            ("SMAP", self.cr4 & (1 << 21) != 0),
            ("Protection keys", self.cr4 & (1 << 22) != 0),
            ("CET", self.cr4 & (1 << 23) != 0),
            // EFER
            ("SYSCALL enabled", self.efer & (1 << 0) != 0),
            ("Long mode enabled", self.efer & (1 << 8) != 0),
            ("Long mode active", self.efer & (1 << 10) != 0),
            ("NX enabled", self.efer & (1 << 11) != 0),
            ("SVM enabled", self.efer & (1 << 12) != 0),
        ]
    }
}
