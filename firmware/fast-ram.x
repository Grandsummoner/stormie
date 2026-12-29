/* Code that runs from the fast memory next to the processor (ITCM): a build loaded over USB
   only, so that there is more room for one, and the sound is quicker (#78). load.rs copies
   it there. The second core can't reach it, tools/image.py checks that it doesn't try. */
  .itcm ORIGIN(ITCM) : {
    __itcm_start = .;
    . += 8; /* nothing lives at address 0 */
    /* The sound. */
    *(.text.*13shokado_proto6engine*)
    *(.text.*13shokado_proto7effects*5State*)
    *(.text.*13shokado_proto5sends*)
    *(.text.*13shokado_proto6reverb*)
    *(.text.*13shokado_proto8granular*Clouds*)
    *(.text.*13shokado_proto9wavetable*Oscillators*)
    *(.text.*10fast_stack3run4call*run_sound*)
    /* The card and reading its files: only the first core does that. Writing them isn't
       needed quickly, and there is no room for it (#67). */
    *(.text.*13shokado_proto5exfatNt*)
    *(.text.*13shokado_proto5exfat4Disk*)
    . = ALIGN(8); /* the memory checks itself in eights */
    __itcm_end = .;
  } > ITCM
  /DISCARD/ : { *(.sleeper) }
