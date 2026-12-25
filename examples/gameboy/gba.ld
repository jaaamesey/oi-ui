/* Game Boy Advance: the program stays in the cartridge, and the heap is in the slower 256 KB next to the processor. The 32 KB
   inside it hold what has to be fast, with a stack at their start. What goes too deep for that has another at the end of the
   slower memory. */
ENTRY(_start)
MEMORY {
  rom   (rx)  : ORIGIN = 0x08000000, LENGTH = 32M
  iwram (rwx) : ORIGIN = 0x03000000, LENGTH = 32K
  ewram (rwx) : ORIGIN = 0x02000000, LENGTH = 256K
}
SECTIONS {
  .stack (NOLOAD) : { . = . + 17K; } > iwram
  .text : { KEEP(*(.start)) } > rom
  .iwram : ALIGN(4) {
    *(.iwram .iwram.*)
    *libgcc.a:*(.text .text.*)
    *(.text.*compiler_builtins*mem*)
    *(.text.*gameboy4soft*4Soft4find*)
    *(.text.*gameboy4soft*4Soft4rows*)
    . = ALIGN(4);
  } > iwram AT > rom
  .rest : ALIGN(4) { *(.text .text.*) *(.rodata .rodata.*) . = ALIGN(4); } > rom
  .data : ALIGN(4) { *(.data .data.*) . = ALIGN(4); } > iwram AT > rom
  .bss (NOLOAD) : ALIGN(4) { *(.bss .bss.*) *(COMMON) . = ALIGN(8); } > iwram
  __iwram = ADDR(.iwram); __iwram_end = ADDR(.iwram) + SIZEOF(.iwram); __iwram_from = LOADADDR(.iwram);
  __data = ADDR(.data); __data_end = ADDR(.data) + SIZEOF(.data); __data_from = LOADADDR(.data);
  __bss = ADDR(.bss); __bss_end = ADDR(.bss) + SIZEOF(.bss);
  __stack = ORIGIN(iwram) + 17K; __deep = ORIGIN(ewram) + LENGTH(ewram); __bottom = __deep - 10K;
  __spare = __bss_end; __spare_end = ORIGIN(iwram) + 0x7f00;
  __heap = ORIGIN(ewram); __heap_end = __bottom;
  /DISCARD/ : { *(.ARM.exidx* .ARM.extab* .comment .ARM.attributes) }
}
