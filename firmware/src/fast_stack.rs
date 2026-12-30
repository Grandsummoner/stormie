//! A stack of its own for mixing the sound, in the fast memory next to the processor (DTCM).
//! Mixing goes to the stack far more often than to anything else, and the main stack is in
//! memory that isn't cached (issue #78).
//!
//! Drawing a strip of the screen runs here too (display.rs): it goes deep, and the main stack
//! has little room.
//!
//! The main stack stays where it is: the card moves blocks by itself into buffers that may be
//! on it, and it can't reach this memory. So nothing that uses the card may run here.

use core::arch::asm;

use crate::mmio::write;

const BOTTOM: u32 = 0x2000_E000;
const TOP: u32 = 0x2001_0000;

/// The memory checks what it holds against what was written, so all of it is written in
/// whole words before the first use.
pub fn prepare() {
    for at in (BOTTOM..TOP).step_by(4) {
        write(at, 0);
    }
}

/// Do `work` on the fast stack. [`prepare`] must have run, and `work` must not call this.
pub fn run<F: FnOnce()>(work: F) {
    extern "C" fn call<F: FnOnce()>(work: &mut Option<F>) {
        if let Some(work) = work.take() {
            work();
        }
    }
    let mut work = Some(work);
    // Safe: nothing else uses that memory, there are no interrupts, and r4, which keeps
    // the old stack meanwhile, is left as it was by the call.
    unsafe {
        asm!(
            "mov r4, sp",
            "mov sp, {top}",
            "blx {call}",
            "mov sp, r4",
            top = in(reg) TOP,
            call = in(reg) call::<F> as *const () as usize,
            inlateout("r0") &raw mut work => _,
            out("r4") _,
            // What a call may change. Named one by one: `clobber_abi` also names registers
            // that this chip doesn't have, which LLVM warns about.
            out("r1") _, out("r2") _, out("r3") _, out("r12") _, out("lr") _,
            out("s0") _, out("s1") _, out("s2") _, out("s3") _,
            out("s4") _, out("s5") _, out("s6") _, out("s7") _,
            out("s8") _, out("s9") _, out("s10") _, out("s11") _,
            out("s12") _, out("s13") _, out("s14") _, out("s15") _,
        );
    }
}
