/* Takes the place of stock's main app, started by the bootloader. The second core starts at
   SLEEPER, see sleeper.rs. */
MEMORY
{
  CODE (rx) : ORIGIN = 0x08040000, LENGTH = 640K
  SLEEPER (r) : ORIGIN = 0x08100000, LENGTH = 1K
  RAM (rw)  : ORIGIN = 0x24000000, LENGTH = 60K
}
