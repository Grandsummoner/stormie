/* build.rs picks memory-flash.x or memory-ram.x. */
INCLUDE memory.x

ENTRY(Reset)

SECTIONS
{
  .vectors ORIGIN(CODE) : { __vectors = .; KEEP(*(.vectors)) } > CODE
  /* The fonts, at a fixed place: a build loaded over USB reads them there instead of
     carrying its own (proto/src/ui/faces.rs), and has nothing here. */
  .fonts ORIGIN(CODE) + 0x400 : { KEEP(*(.fonts)) } > CODE
  INCLUDE fast.x
  .text : { *(.text.reset) *(.text .text.*) } > CODE
  .rodata : ALIGN(4) { *(.rodata .rodata.*) . = ALIGN(4); } > CODE

  /* The stack sits at the very bottom of RAM. If it overflows it leaves RAM,
     which faults and restarts the bento instead of corrupting data. */
  .stack (NOLOAD) : { . += 16K; __stack_top = .; } > RAM

  .data : ALIGN(4) { __data_start = .; *(.data .data.*) . = ALIGN(4); __data_end = .; } > RAM AT > CODE
  __data_load = LOADADDR(.data);
  .bss (NOLOAD) : ALIGN(4) { __bss_start = .; *(.bss .bss.*) *(COMMON) . = ALIGN(4); __bss_end = .; } > RAM

  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*) *(.ARM.extab .ARM.extab.*) }
}

ASSERT(SIZEOF(.vectors) == 166 * 4, "vector table has the wrong size");
ASSERT(SIZEOF(.fonts) == 0 || ADDR(.fonts) == 0x08040400, "the fonts moved");
ASSERT(__stack_top % 8 == 0, "stack must be 8 byte aligned");
