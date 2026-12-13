use core::arch::global_asm;

use crate::uefi::{
    BootServices,
    EfiStatus,
    EFI_LOADER_DATA,
    EFI_LOAD_ERROR,
    EFI_PAGE_SIZE,
};

use crate::uefi::console::Console;
pub const TRANSITION_STACK_PAGES: usize = 4;

use core::arch::asm;

const DESCRIPTOR_PAGES: usize = 8;

const TSS_OFFSET: usize = 0x3000;
const TSS_SIZE: usize = 104;

const DOUBLE_FAULT_STACK_OFFSET: usize = 0x4000;
const DOUBLE_FAULT_STACK_SIZE: usize = 0x4000;

const TSS_SELECTOR_OFFSET: usize = 0xFE2;

const TRANSITION_CODE_SELECTOR: u16 = 0x08;

const CODE_DESCRIPTOR: u64 = 0x00AF_9B00_0000_FFFF;
const DATA_DESCRIPTOR: u64 = 0x00CF_9300_0000_FFFF;

const GDT_LIMIT: u16 = 0x0FBF;

const GDTR_OFFSET: usize = 0xFC0;
const BRIDGE_IDTR_OFFSET: usize = 0xFCA;
const FINAL_IDTR_OFFSET: usize = 0xFD4;

const DATA_SELECTOR_OFFSET: usize = 0xFDE;
const FIRMWARE_CS_OFFSET: usize = 0xFE0;

pub struct Transition {
    pub code_start: u64,
    pub code_size: u64,

    pub stack_start: u64,
    pub stack_end: u64,

    pub descriptor_start: u64,
}

global_asm!(
    ".text",
    ".p2align 12",

    ".global sentinel_transition_enter",
    "sentinel_transition_enter:",

    // Disable maskable interrupts.
    "cli",

    // Abandon the firmware stack.
    "mov rsp, r8",
    "and rsp, -16",

    // Normalise the required RFLAGS bits.
    "pushfq",
    "pop rax",
    "and rax, -0x44701",
    "push rax",
    "popfq",

    // Confirm the firmware CS has not changed.
    "mov ax, cs",
    "cmp ax, word ptr [r9 + 0xFE0]",
    "jne sentinel_transition_fatal",

    // Install the bridging IDT.
    "lidt [r9 + 0xFCA]",

    // Install Sentinel's GDT.
    "lgdt [r9 + 0xFC0]",

    // Reload CS with our own code selector.
    "push 8",
    "lea rax, [rip + 4f]",
    "push rax",
    "retfq",

    "4:",

    // Reload data and stack selectors.
    "mov ax, word ptr [r9 + 0xFDE]",
    "mov ds, ax",
    "mov es, ax",
    "mov ss, ax",

    // Reload data and stack selectors.
    "mov ax, word ptr [r9 + 0xFDE]",
    "mov ds, ax",
    "mov es, ax",
    "mov ss, ax",

    // Load Sentinel's temporary TSS.
    "mov ax, word ptr [r9 + 0xFE2]",
    "ltr ax",

    // Install the final transition IDT.
    "lidt [r9 + 0xFD4]",

    // Install the final transition IDT.
    "lidt [r9 + 0xFD4]",

    // Save the original CR4.
    "mov r9, cr4",

    // Temporarily disable PGE if enabled.
    "test r9, 0x80",
    "jz 2f",

    "mov rax, r9",
    "and rax, -129",
    "mov cr4, rax",

    "2:",

    // Activate the new address space.
    "mov cr3, rdi",

    // Restore the original PGE state.
    "test r9, 0x80",
    "jz 3f",

    "mov cr4, r9",

    "3:",

    

    // Establish the kernel stack.
    "mov rsp, rcx",
    "and rsp, -16",
    "sub rsp, 8",
    "mov qword ptr [rsp], 0",

    // Establish the kernel entry convention.
    "xor ebp, ebp",
    "mov rdi, rdx",

    // Enter Sisyphus.
    "jmp rsi",


    ".global sentinel_transition_fatal",
    "sentinel_transition_fatal:",

    "mov bl, 0x21", // '!'
    "jmp 8f",

    ".global sentinel_transition_double_fault",
    "sentinel_transition_double_fault:",

    "mov bl, 0x44", // 'D'

    "8:",
    "cli",

    "mov dx, 0x3FD",
    "mov ecx, 100000",

    "5:",
    "in al, dx",
    "test al, 0x20",
    "jnz 6f",
    "loop 5b",
    "jmp 7f",

    "6:",
    "mov dx, 0x3F8",
    "mov al, bl",
    "out dx, al",

    "7:",
    "hlt",
    "jmp 7b",

    ".p2align 12",
    ".global sentinel_transition_end",
    "sentinel_transition_end:",
);

fn write_table_pointer(
    buffer: &mut [u8],
    offset: usize,
    limit: u16,
    base: u64,
) {
    buffer[offset..offset + 2]
        .copy_from_slice(&limit.to_le_bytes());

    buffer[offset + 2..offset + 10]
        .copy_from_slice(&base.to_le_bytes());
}

fn write_interrupt_gate(
    buffer: &mut [u8],
    handler: u64,
    selector: u16,
) {
    buffer.fill(0);

    buffer[0..2].copy_from_slice(
        &(handler as u16).to_le_bytes(),
    );

    buffer[2..4].copy_from_slice(
        &selector.to_le_bytes(),
    );

    // IST = 0 for this chapter.
    buffer[4] = 0;

    // Present, ring zero, interrupt gate.
    buffer[5] = 0x8E;

    buffer[6..8].copy_from_slice(
        &((handler >> 16) as u16).to_le_bytes(),
    );

    buffer[8..12].copy_from_slice(
        &((handler >> 32) as u32).to_le_bytes(),
    );
}

unsafe extern "sysv64" {
    fn sentinel_transition_enter(
        pml4: u64,
        kernel_entry: u64,
        boot_info: *const u8,
        kernel_stack_top: u64,
        transition_stack_top: u64,
        descriptor_start: u64,
    ) -> !;

    fn sentinel_transition_fatal() -> !;
    fn sentinel_transition_double_fault() -> !;

    static sentinel_transition_end: u8;
}

unsafe fn allocate_descriptors(
    boot_services: &BootServices,
    console: &mut Console,
) -> Result<u64, EfiStatus> {
    let firmware_cs: u16;

    asm!(
        "mov {0:x}, cs",
        out(reg) firmware_cs,
        options(nomem, nostack, preserves_flags),
    );

    console.write_str("  Firmware CS: ");
    console.write_u64_hex(firmware_cs as u64);
    console.write_line("");

    if firmware_cs == 0
        || firmware_cs & 7 != 0
        || firmware_cs > GDT_LIMIT - 7
    {
        console.write_line(
            "  Firmware CS selector rejected."
        );

        return Err(EFI_LOAD_ERROR);
    }

    let data_selector: u16 =
        if firmware_cs == 0x10 {
            0x18
        } else {
            0x10
        };

    let tss_selector = [0x20u16, 0x30, 0x40]
        .into_iter()
        .find(|&selector| {
            selector != firmware_cs
                && selector + 8 != firmware_cs
                && selector != data_selector
                && selector + 8 != data_selector
        })
        .ok_or(EFI_LOAD_ERROR)?;

    console.write_line("  Requesting descriptor pages...");

    let base = boot_services.allocate_pages_below(
        EFI_LOADER_DATA,
        DESCRIPTOR_PAGES,
        0xFFFF_FFFF,
    )?;

    let buffer = core::slice::from_raw_parts_mut(
        base as *mut u8,
        DESCRIPTOR_PAGES * EFI_PAGE_SIZE as usize,
    );

    buffer.fill(0);

    // Populate the GDT.
    for (selector, descriptor) in [
        (TRANSITION_CODE_SELECTOR, CODE_DESCRIPTOR),
        (firmware_cs, CODE_DESCRIPTOR),
        (data_selector, DATA_DESCRIPTOR),
    ] {
        let offset = selector as usize;

        buffer[offset..offset + 8]
            .copy_from_slice(&descriptor.to_le_bytes());
    }


    let tss_base = base + TSS_OFFSET as u64;

    let double_fault_stack_top = base
        + DOUBLE_FAULT_STACK_OFFSET as u64
        + DOUBLE_FAULT_STACK_SIZE as u64;

    write_tss_descriptor(
        buffer,
        tss_selector as usize,
        tss_base,
    );

    // IST1 resides at byte offset 36 in the TSS.
    buffer[TSS_OFFSET + 36..TSS_OFFSET + 44]
        .copy_from_slice(
            &double_fault_stack_top.to_le_bytes(),
        );

    // No I/O permission bitmap.
    buffer[TSS_OFFSET + 102..TSS_OFFSET + 104]
        .copy_from_slice(
            &(TSS_SIZE as u16).to_le_bytes(),
        );

    let handler =
        sentinel_transition_fatal as *const () as u64;

    // Populate both IDTs.
    for vector in 0..256 {
        let bridge = 0x1000 + vector * 16;
        let final_gate = 0x2000 + vector * 16;

        write_interrupt_gate(
            &mut buffer[bridge..bridge + 16],
            handler,
            firmware_cs,
        );

        write_interrupt_gate(
            &mut buffer[final_gate..final_gate + 16],
            handler,
            TRANSITION_CODE_SELECTOR,
        );
    }

    let double_fault_handler =
        sentinel_transition_double_fault
            as *const () as u64;

    let gate_offset = 0x2000 + 8 * 16;

    write_interrupt_gate(
        &mut buffer[gate_offset..gate_offset + 16],
        double_fault_handler,
        TRANSITION_CODE_SELECTOR,
    );

    // Select IST1.
    buffer[gate_offset + 4] = 1;

    write_table_pointer(
        buffer,
        GDTR_OFFSET,
        GDT_LIMIT,
        base,
    );

    write_table_pointer(
        buffer,
        BRIDGE_IDTR_OFFSET,
        0xFFF,
        base + 0x1000,
    );

    write_table_pointer(
        buffer,
        FINAL_IDTR_OFFSET,
        0xFFF,
        base + 0x2000,
    );

    buffer[DATA_SELECTOR_OFFSET..DATA_SELECTOR_OFFSET + 2]
        .copy_from_slice(&data_selector.to_le_bytes());

    buffer[FIRMWARE_CS_OFFSET..FIRMWARE_CS_OFFSET + 2]
        .copy_from_slice(&firmware_cs.to_le_bytes());

    buffer[TSS_SELECTOR_OFFSET..TSS_SELECTOR_OFFSET + 2]
        .copy_from_slice(&tss_selector.to_le_bytes());


    console.write_str("  Transition TSS selector: ");
    console.write_u64_hex(tss_selector as u64);
    console.write_line("");

    console.write_str("  Transition TSS base:     ");
    console.write_u64_hex(tss_base);
    console.write_line("");

    console.write_str("  Double fault stack top:  ");
    console.write_u64_hex(double_fault_stack_top);
    console.write_line("");

    Ok(base)
}

fn write_tss_descriptor(
    buffer: &mut [u8],
    offset: usize,
    base: u64,
) {
    let limit = (TSS_SIZE - 1) as u64;

    let low =
        (limit & 0xFFFF)
        | ((base & 0xFF_FFFF) << 16)
        | (0x89u64 << 40)
        | (((limit >> 16) & 0xF) << 48)
        | (((base >> 24) & 0xFF) << 56);

    let high = base >> 32;

    buffer[offset..offset + 8]
        .copy_from_slice(&low.to_le_bytes());

    buffer[offset + 8..offset + 16]
        .copy_from_slice(&high.to_le_bytes());
}

impl Transition {
    pub unsafe fn allocate(
        boot_services: &BootServices,
        console: &mut Console,
    ) -> Result<Self, EfiStatus> {
        let code_start =
            sentinel_transition_enter as *const () as u64;

        let code_end =
            core::ptr::addr_of!(sentinel_transition_end) as u64;

        console.write_str("  Trampoline start: ");
        console.write_u64_hex(code_start);
        console.write_line("");

        console.write_str("  Trampoline end:   ");
        console.write_u64_hex(code_end);
        console.write_line("");

        let code_size = code_end
            .checked_sub(code_start)
            .ok_or(EFI_LOAD_ERROR)?;

        if code_start & (EFI_PAGE_SIZE - 1) != 0
            || code_size != EFI_PAGE_SIZE
        {
            console.write_line(
                "  Invalid trampoline layout."
            );

            console.write_str("  Code size: ");
            console.write_u64_hex(code_size);
            console.write_line("");

            return Err(EFI_LOAD_ERROR);
        }

        console.write_line("  Allocating transition stack...");

        let stack_start = boot_services.allocate_pages_below(
            EFI_LOADER_DATA,
            TRANSITION_STACK_PAGES,
            0xFFFF_FFFF,
        )?;

        let stack_size =
            TRANSITION_STACK_PAGES as u64 * EFI_PAGE_SIZE;

        let stack_end = stack_start
            .checked_add(stack_size)
            .ok_or(EFI_LOAD_ERROR)?;

        core::ptr::write_bytes(
            stack_start as *mut u8,
            0,
            stack_size as usize,
        );

        console.write_line("  Allocating descriptor tables...");

        let descriptor_start =
            allocate_descriptors(boot_services, console)?;

        console.write_line("  Descriptor allocation PASSED");

        Ok(Self {
            code_start,
            code_size,
            stack_start,
            stack_end,
            descriptor_start,
        })
    }

    pub fn stack_size(&self) -> u64 {
        self.stack_end - self.stack_start
    }

    pub fn descriptor_size(&self) -> u64 {
        DESCRIPTOR_PAGES as u64 * EFI_PAGE_SIZE
    }

    pub unsafe fn enter(
        &self,
        pml4: u64,
        kernel_entry: u64,
        boot_info: *const u8,
        kernel_stack_top: u64,
    ) -> ! {
        sentinel_transition_enter(
            pml4,
            kernel_entry,
            boot_info,
            kernel_stack_top,
            self.stack_end,
            self.descriptor_start,
        );
    }

}