use crate::uefi::console::Console;
use core::arch::x86_64::{__cpuid, __cpuid_count};

pub struct CpuFeatures {
    pub vendor: [u8; 12],

    pub max_basic_leaf: u32,
    pub max_extended_leaf: u32,

    pub physical_address_bits: Option<u8>,
    pub linear_address_bits: Option<u8>,

    // Memory management
    pub nx: bool,
    pub page_1g: bool,
    pub la57: bool,
    pub pcid: bool,
    pub invpcid: bool,

    // Security
    pub smep: bool,
    pub smap: bool,
    pub umip: bool,
    pub pku: bool,

    // Randomness
    pub rdrand: bool,
    pub rdseed: bool,

    // Interrupts and timing
    pub x2apic: bool,
    pub tsc_deadline: bool,
    pub invariant_tsc: bool,

    // Execution environment
    pub hypervisor: bool,
    pub svm: bool,
    pub vmx: bool,

    pub brand: Option<[u8; 48]>,
    pub signature: Option<u32>,

    pub sse: bool,
    pub sse2: bool,
    pub sse3: bool,
    pub ssse3: bool,
    pub sse41: bool,
    pub sse42: bool,

    pub xsave: bool,
    pub osxsave: bool,

    pub avx: bool,
    pub avx2: bool,
    pub avx512f: bool,
    pub fma: bool,

    pub aes: bool,
    pub sha: bool,

    pub bmi1: bool,
    pub bmi2: bool,
}

fn detect_brand(max_extended_leaf: u32) -> Option<[u8; 48]> {
    if max_extended_leaf < 0x8000_0004 {
        return None;
    }

    let mut brand = [0u8; 48];

    for i in 0..3 {
        let result = __cpuid(0x8000_0002 + i);
        let offset = i as usize * 16;

        brand[offset..offset + 4].copy_from_slice(&result.eax.to_le_bytes());

        brand[offset + 4..offset + 8].copy_from_slice(&result.ebx.to_le_bytes());

        brand[offset + 8..offset + 12].copy_from_slice(&result.ecx.to_le_bytes());

        brand[offset + 12..offset + 16].copy_from_slice(&result.edx.to_le_bytes());
    }

    Some(brand)
}

fn decode_signature(signature: u32, vendor: &[u8; 12]) -> (u32, u32, u32) {
    let stepping = signature & 0xF;

    let base_model = (signature >> 4) & 0xF;
    let base_family = (signature >> 8) & 0xF;

    let extended_model = (signature >> 16) & 0xF;
    let extended_family = (signature >> 20) & 0xFF;

    let family = if base_family == 0xF {
        base_family + extended_family
    } else {
        base_family
    };

    let model = if base_family == 0xF || (vendor == b"GenuineIntel" && base_family == 0x6) {
        base_model | (extended_model << 4)
    } else {
        base_model
    };

    (family, model, stepping)
}

fn bit(value: u32, index: u32) -> bool {
    (value & (1u32 << index)) != 0
}

impl CpuFeatures {
    pub fn detect() -> Self {
        let basic = __cpuid(0);
        let extended = __cpuid(0x8000_0000);

        let max_basic_leaf = basic.eax;
        let max_extended_leaf = extended.eax;

        let mut vendor = [0u8; 12];

        vendor[0..4].copy_from_slice(&basic.ebx.to_le_bytes());

        vendor[4..8].copy_from_slice(&basic.edx.to_le_bytes());

        vendor[8..12].copy_from_slice(&basic.ecx.to_le_bytes());

        let leaf1 = (max_basic_leaf >= 1).then(|| __cpuid(1));

        let leaf7 = (max_basic_leaf >= 7).then(|| __cpuid_count(7, 0));

        let ext1 = (max_extended_leaf >= 0x8000_0001).then(|| __cpuid(0x8000_0001));

        let ext7 = (max_extended_leaf >= 0x8000_0007).then(|| __cpuid(0x8000_0007));

        let ext8 = (max_extended_leaf >= 0x8000_0008).then(|| __cpuid(0x8000_0008));

        Self {
            vendor,

            brand: detect_brand(max_extended_leaf),
            signature: leaf1.map(|r| r.eax),

            max_basic_leaf,
            max_extended_leaf,

            physical_address_bits: ext8.map(|r| (r.eax & 0xFF) as u8),

            linear_address_bits: ext8.map(|r| ((r.eax >> 8) & 0xFF) as u8),

            nx: ext1.is_some_and(|r| bit(r.edx, 20)),
            page_1g: ext1.is_some_and(|r| bit(r.edx, 26)),
            la57: leaf7.is_some_and(|r| bit(r.ecx, 16)),
            pcid: leaf1.is_some_and(|r| bit(r.ecx, 17)),
            invpcid: leaf7.is_some_and(|r| bit(r.ebx, 10)),

            smep: leaf7.is_some_and(|r| bit(r.ebx, 7)),
            smap: leaf7.is_some_and(|r| bit(r.ebx, 20)),
            umip: leaf7.is_some_and(|r| bit(r.ecx, 2)),
            pku: leaf7.is_some_and(|r| bit(r.ecx, 3)),

            rdrand: leaf1.is_some_and(|r| bit(r.ecx, 30)),
            rdseed: leaf7.is_some_and(|r| bit(r.ebx, 18)),

            x2apic: leaf1.is_some_and(|r| bit(r.ecx, 21)),
            tsc_deadline: leaf1.is_some_and(|r| bit(r.ecx, 24)),

            invariant_tsc: ext7.is_some_and(|r| bit(r.edx, 8)),

            hypervisor: leaf1.is_some_and(|r| bit(r.ecx, 31)),
            svm: ext1.is_some_and(|r| bit(r.ecx, 2)),
            vmx: leaf1.is_some_and(|r| bit(r.ecx, 5)),

            sse: leaf1.is_some_and(|r| bit(r.edx, 25)),
            sse2: leaf1.is_some_and(|r| bit(r.edx, 26)),
            sse3: leaf1.is_some_and(|r| bit(r.ecx, 0)),
            ssse3: leaf1.is_some_and(|r| bit(r.ecx, 9)),
            sse41: leaf1.is_some_and(|r| bit(r.ecx, 19)),
            sse42: leaf1.is_some_and(|r| bit(r.ecx, 20)),

            xsave: leaf1.is_some_and(|r| bit(r.ecx, 26)),
            osxsave: leaf1.is_some_and(|r| bit(r.ecx, 27)),

            avx: leaf1.is_some_and(|r| bit(r.ecx, 28)),
            avx2: leaf7.is_some_and(|r| bit(r.ebx, 5)),
            avx512f: leaf7.is_some_and(|r| bit(r.ebx, 16)),
            fma: leaf1.is_some_and(|r| bit(r.ecx, 12)),

            aes: leaf1.is_some_and(|r| bit(r.ecx, 25)),
            sha: leaf7.is_some_and(|r| bit(r.ebx, 29)),

            bmi1: leaf7.is_some_and(|r| bit(r.ebx, 3)),
            bmi2: leaf7.is_some_and(|r| bit(r.ebx, 8)),
        }
    }
}

impl CpuFeatures {
    pub fn print_identity(&self, console: &mut Console) {
        console.write_line("");
        console.write_line("=== CPU CAPABILITIES ===");

        console.write_str("Vendor: ");
        console.write_line(core::str::from_utf8(&self.vendor).unwrap_or("Unknown"));

        if let Some(brand) = &self.brand {
            console.write_str("Processor: ");

            console.write_line(
                core::str::from_utf8(brand)
                    .unwrap_or("Unknown")
                    .trim_matches('\0')
                    .trim(),
            );
        }

        if let Some(signature) = self.signature {
            let (family, model, stepping) = decode_signature(signature, &self.vendor);

            console.write_str("CPU signature: ");
            console.write_u64_hex(signature as u64);
            console.write_line("");

            console.write_str("CPU family: ");
            console.write_u64_hex(family as u64);
            console.write_line("");

            console.write_str("CPU model: ");
            console.write_u64_hex(model as u64);
            console.write_line("");

            console.write_str("CPU stepping: ");
            console.write_u64_hex(stepping as u64);
            console.write_line("");
        }

        console.write_str("Maximum basic leaf: ");
        console.write_u64_hex(self.max_basic_leaf as u64);
        console.write_line("");

        console.write_str("Maximum extended leaf: ");
        console.write_u64_hex(self.max_extended_leaf as u64);
        console.write_line("");

        print_address_bits(
            console,
            "Physical address width: ",
            self.physical_address_bits,
        );

        print_address_bits(
            console,
            "Linear address width:   ",
            self.linear_address_bits,
        );

        if self.hypervisor {
            let info = __cpuid(0x4000_0000);

            if (0x4000_0000..=0x4FFF_FFFF).contains(&info.eax) {
                let mut vendor = [0u8; 12];

                vendor[0..4].copy_from_slice(&info.ebx.to_le_bytes());

                vendor[4..8].copy_from_slice(&info.ecx.to_le_bytes());

                vendor[8..12].copy_from_slice(&info.edx.to_le_bytes());

                console.write_str("Hypervisor vendor: ");

                console.write_line(
                    core::str::from_utf8(&vendor)
                        .unwrap_or("Unknown")
                        .trim_end_matches('\0'),
                );

                console.write_str("Maximum hypervisor leaf: ");
                console.write_u64_hex(info.eax as u64);
                console.write_line("");
            }
        }
    }
}

impl CpuFeatures {
    pub fn feature_rows(&self) -> impl AsRef<[(&'static str, bool)]> {
        [
            ("NX", self.nx),
            ("1 GiB pages", self.page_1g),
            ("LA57", self.la57),
            ("PCID", self.pcid),
            ("INVPCID", self.invpcid),
            ("SMEP", self.smep),
            ("SMAP", self.smap),
            ("UMIP", self.umip),
            ("PKU", self.pku),
            ("RDRAND", self.rdrand),
            ("RDSEED", self.rdseed),
            ("x2APIC", self.x2apic),
            ("TSC deadline", self.tsc_deadline),
            ("Invariant TSC", self.invariant_tsc),
            ("Hypervisor advertised", self.hypervisor),
            ("AMD SVM", self.svm),
            ("Intel VMX", self.vmx),
            ("SSE", self.sse),
            ("SSE2", self.sse2),
            ("SSE3", self.sse3),
            ("SSSE3", self.ssse3),
            ("SSE4.1", self.sse41),
            ("SSE4.2", self.sse42),
            ("XSAVE", self.xsave),
            ("OSXSAVE", self.osxsave),
            ("AVX", self.avx),
            ("AVX2", self.avx2),
            ("AVX-512 Foundation", self.avx512f),
            ("FMA", self.fma),
            ("AES instructions", self.aes),
            ("SHA extensions", self.sha),
            ("BMI1", self.bmi1),
            ("BMI2", self.bmi2),
            // Keep all your remaining features here.
        ]
    }
}

fn print_address_bits(console: &mut Console, name: &str, bits: Option<u8>) {
    console.write_str(name);

    match bits {
        Some(bits) => {
            console.write_u64_dec(bits as u64);
            console.write_line(" bits");
        }

        None => console.write_line("Unknown"),
    }
}
