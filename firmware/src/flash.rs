//! Reading flash. There is no code here, or anywhere else, that writes it.

use core::arch::asm;

use crate::mmio::{modify, read, write};
use shokado_proto::{CHUNK, FLASH_LEN, FLASH_START};

const SCB_CCR: u32 = 0xE000_ED14;
const SCB_CFSR: u32 = 0xE000_ED28;
const BFHFNMIGN: u32 = 1 << 8;

/// Reads one chunk. Returns false if the chip refused, for example because part
/// of the bootloader is read protected. Normally that would be a fault; with
/// FAULTMASK and BFHFNMIGN set the read just returns junk and sets a flag.
pub fn read_chunk(addr: u32, out: &mut [u8; CHUNK]) -> bool {
    assert!(addr.is_multiple_of(CHUNK as u32));
    assert!(addr >= FLASH_START && addr - FLASH_START <= FLASH_LEN - CHUNK as u32);

    modify(SCB_CCR, 0, BFHFNMIGN);
    // With FAULTMASK set the memory protection is off, and with it what keeps our data out
    // of the cache: a word stored then stays in the cache, and is later looked for in
    // memory (issue #34). So all of it is read into registers, and stored afterwards.
    let mut words = [0u32; CHUNK / 4];
    let [w0, w1, w2, w3, w4, w5, w6, w7] = &mut words;
    // Safe: it only reads what was checked above, and FAULTMASK is put back.
    unsafe {
        asm!(
            "msr FAULTMASK, {mask}",
            "dsb",
            "isb",
            "ldr {w0}, [{at}]",
            "ldr {w1}, [{at}, #4]",
            "ldr {w2}, [{at}, #8]",
            "ldr {w3}, [{at}, #12]",
            "ldr {w4}, [{at}, #16]",
            "ldr {w5}, [{at}, #20]",
            "ldr {w6}, [{at}, #24]",
            "ldr {w7}, [{at}, #28]",
            "dsb",
            "mov {mask}, #0",
            "msr FAULTMASK, {mask}",
            "isb",
            at = in(reg) addr,
            mask = inout(reg) 1 => _,
            w0 = out(reg) *w0, w1 = out(reg) *w1, w2 = out(reg) *w2, w3 = out(reg) *w3,
            w4 = out(reg) *w4, w5 = out(reg) *w5, w6 = out(reg) *w6, w7 = out(reg) *w7,
        );
    }
    for (to, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *to = word.to_le_bytes();
    }
    let bus_faults = read(SCB_CFSR) & 0xFF00;
    write(SCB_CFSR, bus_faults);
    modify(SCB_CCR, BFHFNMIGN, 0);
    bus_faults == 0
}
