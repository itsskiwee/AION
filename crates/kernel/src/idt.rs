//! Ring-0 interrupt gates and flat segments (Intel SDM Vol. 3A, sections 3.4, 6.10).
use core::arch::{asm, global_asm};

const CODE_SELECTOR: u16 = 8;
const DATA_SELECTOR: u16 = 16;
const IRQ1_VECTOR: usize = 0x21;
const IRQ0_VECTOR: usize = 0x20;

#[cfg(target_arch = "x86_64")]
const CODE_DESCRIPTOR: u64 = 0x00af_9b00_0000_ffff;
#[cfg(target_arch = "x86")]
const CODE_DESCRIPTOR: u64 = 0x00cf_9b00_0000_ffff;
// The accessed bits are preset so the CPU never writes to the read-only GDT.
static GDT: [u64; 3] = [0, CODE_DESCRIPTOR, 0x00cf_9300_0000_ffff];

#[repr(C, packed)]
struct TablePointer {
    limit: u16,
    base: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Gate {
    offset_low: u16,
    selector: u16,
    flags: u16,
    offset_high: u16,
    #[cfg(target_arch = "x86_64")]
    offset_upper: u32,
    #[cfg(target_arch = "x86_64")]
    reserved: u32,
}

impl Gate {
    const fn new(address: usize) -> Self {
        Self {
            offset_low: address as u16,
            selector: CODE_SELECTOR,
            flags: 0x8e00,
            offset_high: (address >> 16) as u16,
            #[cfg(target_arch = "x86_64")]
            offset_upper: (address >> 32) as u32,
            #[cfg(target_arch = "x86_64")]
            reserved: 0,
        }
    }
}

static mut IDT: [Gate; 48] = [Gate::new(0); 48];

unsafe extern "C" {
    static exception_entries: [usize; 32];
    fn unexpected_interrupt();
    fn keyboard_interrupt();
    fn timer_interrupt();
    fn load_gdt(pointer: *const TablePointer, code: usize, data: usize);
}

pub fn install() {
    let gdt = TablePointer {
        limit: (size_of_val(&GDT) - 1) as u16,
        base: GDT.as_ptr() as usize,
    };
    let idt = TablePointer {
        limit: (size_of::<[Gate; 48]>() - 1) as u16,
        base: (&raw const IDT).addr(),
    };
    // SAFETY: boot enters with IF clear. The one boot CPU owns the IDT, and
    // all entries, GDT descriptors and the current stack are kernel-mapped.
    unsafe {
        let table = &raw mut IDT;
        for (vector, gate) in (*table).iter_mut().enumerate() {
            let entry = match vector {
                0..=31 => exception_entries[vector],
                IRQ1_VECTOR => keyboard_interrupt as *const () as usize,
                IRQ0_VECTOR => timer_interrupt as *const () as usize,
                _ => unexpected_interrupt as *const () as usize,
            };
            *gate = Gate::new(entry);
        }
        load_gdt(&gdt, CODE_SELECTOR.into(), DATA_SELECTOR.into());
        asm!("lidt [{0}]", in(reg) &idt, options(readonly, nostack, preserves_flags));
    }
}

#[unsafe(no_mangle)]
extern "C" fn kernel_exception(vector: usize) -> ! {
    super::serial_write("AUNIVRA: EXCEPTION vector=0x");
    super::serial_hex(vector as u64);
    super::serial_write("\n");
    super::halt()
}

global_asm!(
    ".macro exception vector",
    "exception_\\vector:",
    "push \\vector",
    "jmp exception_common",
    ".endm",
    ".irp vector,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
    "exception \\vector",
    ".endr",
    "unexpected_interrupt:",
    "push 255",
    "jmp exception_common",
);

#[cfg(target_arch = "x86_64")]
global_asm!(
    "load_gdt:",
    "lgdt [rdi]",
    "push rsi",
    "lea rax, [rip + 2f]",
    "push rax",
    "retfq",
    "2:",
    "mov ds, dx",
    "mov es, dx",
    "mov ss, dx",
    "ret",
    "exception_common:",
    // Fatal exceptions never return, so hardware error codes need no cleanup.
    "pop rdi",
    "cld",
    "and rsp, -16",
    "call kernel_exception",
    "keyboard_interrupt:",
    "push rax",
    "push rcx",
    "push rdx",
    "push rsi",
    "push rdi",
    "push r8",
    "push r9",
    "push r10",
    "push r11",
    "push rbx",
    "mov rbx, rsp",
    "and rsp, -16",
    "cld",
    "call keyboard_irq",
    "mov rsp, rbx",
    "pop rbx",
    "pop r11",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rdi",
    "pop rsi",
    "pop rdx",
    "pop rcx",
    "pop rax",
    "iretq",
    "timer_interrupt:",
    "push rax",
    "push rcx",
    "push rdx",
    "push rsi",
    "push rdi",
    "push r8",
    "push r9",
    "push r10",
    "push r11",
    "push rbx",
    "mov rbx, rsp",
    "and rsp, -16",
    "cld",
    "call timer_irq",
    "mov rsp, rbx",
    "pop rbx",
    "pop r11",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rdi",
    "pop rsi",
    "pop rdx",
    "pop rcx",
    "pop rax",
    "iretq",
    ".pushsection .rodata",
    ".balign 8",
    "exception_entries:",
    ".irp vector,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
    ".quad exception_\\vector",
    ".endr",
    ".popsection",
);

#[cfg(target_arch = "x86")]
global_asm!(
    "load_gdt:",
    "mov eax, [esp + 4]",
    "mov edx, [esp + 12]",
    "lgdt [eax]",
    "push dword ptr [esp + 8]",
    "mov eax, offset gdt_loaded",
    "push eax",
    "retf",
    "gdt_loaded:",
    "mov ds, dx",
    "mov es, dx",
    "mov ss, dx",
    "ret",
    "exception_common:",
    "pop eax",
    "cld",
    "and esp, -16",
    "sub esp, 12",
    "push eax",
    "call kernel_exception",
    "keyboard_interrupt:",
    "pushad",
    "mov ebx, esp",
    "and esp, -16",
    "cld",
    "call keyboard_irq",
    "mov esp, ebx",
    "popad",
    "iretd",
    "timer_interrupt:",
    "pushad",
    "mov ebx, esp",
    "and esp, -16",
    "cld",
    "call timer_irq",
    "mov esp, ebx",
    "popad",
    "iretd",
    ".pushsection .rodata",
    ".balign 4",
    "exception_entries:",
    ".irp vector,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
    ".long exception_\\vector",
    ".endr",
    ".popsection",
);
