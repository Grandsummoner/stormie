/* The second chip's bootloader starts bento2.bin where it is, in the QSPI flash chip. It takes
   files up to 0x7B6FE bytes. */
MEMORY
{
  CODE (rx) : ORIGIN = 0x90000000, LENGTH = 0x7B6FC
  RAM (rw)  : ORIGIN = 0x20000000, LENGTH = 128K
}

ENTRY(Reset)

SECTIONS
{
  .vectors ORIGIN(CODE) : { __vectors = .; KEEP(*(.vectors)) } > CODE
  .text : { *(.text.reset) *(.text .text.*) } > CODE
  .rodata : ALIGN(4) { *(.rodata .rodata.*) . = ALIGN(4); } > CODE

  /* At the very bottom: an overflow leaves the memory, which is a fault. */
  .stack (NOLOAD) : { . += 16K; __stack_top = .; } > RAM

  .data : ALIGN(4) { __data_start = .; *(.data .data.*) . = ALIGN(4); __data_end = .; } > RAM AT > CODE
  __data_load = LOADADDR(.data);
  .bss (NOLOAD) : ALIGN(4) { __bss_start = .; *(.bss .bss.*) *(COMMON) . = ALIGN(4); __bss_end = .; } > RAM

  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*) *(.ARM.extab .ARM.extab.*) *(.fonts) }
}

ASSERT(SIZEOF(.vectors) == 166 * 4, "vector table has the wrong size");
ASSERT(__stack_top % 8 == 0, "stack must be 8 byte aligned");
