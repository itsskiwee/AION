ENTRY(_start)
KERNEL_BASE = 0xffffffff80000000;
KERNEL_PHYSICAL_BASE = 0x00200000;

PHDRS
{
    text PT_LOAD FLAGS(5);   /* read + execute */
    rodata PT_LOAD FLAGS(4); /* read only */
    data PT_LOAD FLAGS(6);   /* read + write */
}

SECTIONS
{
    .text KERNEL_BASE : AT(KERNEL_PHYSICAL_BASE) { *(.text .text.*) } :text
    .rodata ALIGN(4096) : AT(KERNEL_PHYSICAL_BASE + (ADDR(.rodata) - KERNEL_BASE)) { *(.rodata .rodata.*) } :rodata
    .data ALIGN(4096) : AT(KERNEL_PHYSICAL_BASE + (ADDR(.data) - KERNEL_BASE)) { *(.data .data.*) } :data
    .bss ALIGN(4096) : AT(KERNEL_PHYSICAL_BASE + (ADDR(.bss) - KERNEL_BASE)) { *(COMMON) *(.bss .bss.*) } :data
    /DISCARD/ : { *(.eh_frame .eh_frame_hdr) }
}
