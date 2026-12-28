/* A build loaded over USB. load.rs has the whole memory map. */
MEMORY
{
  CODE (rwx) : ORIGIN = 0x24010000, LENGTH = 448K
  ITCM (rwx) : ORIGIN = 0x00000000, LENGTH = 64K
  RAM (rw)   : ORIGIN = 0x24000000, LENGTH = 60K
}
