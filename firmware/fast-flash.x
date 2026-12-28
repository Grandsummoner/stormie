/* A flashed build keeps all its code in flash. Only a build loaded over USB uses the fast
   memory, so a mistake there can't keep the flashed one from starting. */
  __itcm_start = 0;
  __itcm_end = 0;
  .sleeper ORIGIN(SLEEPER) : { KEEP(*(.sleeper)) } > SLEEPER
