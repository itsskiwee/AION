ENTRY(boot_start)
SECTIONS
{
    . = 0x7c00;
    .boot : { KEEP(*(.boot)) }
    . = 0x8000;
    .stage2 : { KEEP(*(.stage2)) }
  /DISCARD/ : {
    *(.text .text.* .rodata .rodata.* .data .data.* .bss .bss.*)
    *(.eh_frame .eh_frame.* .comment .note .note.* .got .got.*)
  }
}
