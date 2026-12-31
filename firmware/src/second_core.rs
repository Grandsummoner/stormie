//! The M4, the main chip's second core (issue #40).
//!
//! At every reset it starts what is in flash for it, and that goes to sleep at once until the
//! M7 wakes it. We put the address of our own program where it looks for one then, and send it
//! an event. Nothing is written to flash, and any reset undoes it.
//!
//! In flash is either our own little program (sleeper.rs), which looks into the mailbox. Or it
//! is stock's, under a base from before that: it sleeps inside a function, so the address it
//! goes back to is in its memory. If that isn't exactly the one that stock's code leaves
//! there, we don't touch it: waking it would then start stock's screens, or something unknown.

use core::arch::global_asm;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::clock::Millis;
use crate::mmio::*;
use crate::sleeper;

const RCC_AHB2ENR: u32 = RCC + 0xDC;
/// The second core's three memories.
const SRAM_CLOCKS: u32 = 0b111 << 29;
/// Which events reach the M4 while it sleeps deeply. Closed after a reset. Line 80 is the
/// M7's `sev`, found by trying them on the bento on 2026-12-26.
const EXTI_C2EMR3: u32 = 0x5800_00E4;
const M7_EVENT: u32 = 1 << (80 - 64);

/// The M4's own cache for instructions it reads from the main memory, which is slow for it.
/// Stock uses it for flash. It holds one megabyte's worth of addresses: PCACHEADDR.
const ART_CLOCK: u32 = 1 << 14;
const ART_CTR: u32 = 0x4002_4400;
const ART_ON: u32 = 1;

/// Where the sleeping M4 keeps the address it goes back to, and what that is. From stock
/// 1.7.7, and `tests/emulate.py` runs stock's code to check it.
const RETURN_TO: u32 = 0x3003_BCDC;
const STOCK_RETURN: u32 = 0x0811_71CF;
/// Stock's code writes a mark here soon after it was woken.
const STOCK_AWAKE: u32 = 0x3003_A928;
const STOCK_AWAKE_MARK: u32 = 0xDEAD_BEEF;

/// Where the sleeping M4 finds the address it goes to.
struct Door {
    at: u32,
    /// What is there while nobody has touched it.
    shut: u32,
    /// Whether stock's screens may be running.
    stock: bool,
}

fn door() -> Door {
    if read(sleeper::MARK_AT) == sleeper::MARK {
        Door {
            at: sleeper::DOOR,
            shut: sleeper::MARK,
            stock: false,
        }
    } else {
        Door {
            at: RETURN_TO,
            shut: STOCK_RETURN,
            stock: true,
        }
    }
}

/// Our program, above all that stock's code uses, in memory that the M4 has anyway.
const PROGRAM: u32 = 0x3003_C000;
/// What the two cores tell each other. The program below has these addresses too.
const MAILBOX: u32 = 0x3003_FF00;
const ALIVE: u32 = MAILBOX;
const CORE_ID: u32 = MAILBOX + 0x04;
const COUNT: u32 = MAILBOX + 0x08;
const QUESTION: u32 = MAILBOX + 0x0C;
const ANSWER: u32 = MAILBOX + 0x10;
const FAULT: u32 = MAILBOX + 0x14;
/// A function of ours for the M4 to call, back to 0 once it has returned.
const JOB: u32 = MAILBOX + 0x18;
const ARGUMENT: u32 = MAILBOX + 0x1C;
const RESULT: u32 = MAILBOX + 0x20;
/// Says that the program runs, and which one: change it with every change to the program,
/// as a loaded build may find the program of the build before it running.
const ALIVE_MARK: u32 = 0x4D34_0005;

global_asm!(
    r#"
    .syntax unified
    .cpu cortex-m4
    .section .rodata.second_core, "a"
    .balign 4
    .global __second_core_start
    .global __second_core_end
    .set second_core_at, 0x3003C000
__second_core_start:
    .word 0x30048000            @ stack, down from the end of the third SRAM
    .word second_core_at + (6f - __second_core_start) + 1
    .rept 14
    .word second_core_at + (8f - __second_core_start) + 1
    .endr
    .thumb
6:  cpsid i                     @ no interrupts
    movw r4, #0xFF00            @ the mailbox
    movt r4, #0x3003
    movs r1, #0
    msr CONTROL, r1             @ privileged, main stack
    isb
    movw r0, #0x8000
    movt r0, #0x3004
    msr MSP, r0
    movw r2, #0xED00            @ SCB
    movt r2, #0xE000
    movw r3, #0xC000
    movt r3, #0x3003
    str r3, [r2, #0x08]         @ VTOR
    str r1, [r2, #0x10]         @ SCR: no deep sleep
    str r1, [r2, #0x94]         @ memory protection off, while it is set up
    ldr r3, [r2, #0x88]         @ CPACR: FPU on
    orr r3, r3, #0xF00000
    str r3, [r2, #0x88]
    adr r6, 5f
    movs r7, #6
2:  ldmia r6!, {{r0, r3}}
    str r0, [r2, #0x9C]         @ RBAR, with the region's number
    str r3, [r2, #0xA0]         @ RASR
    subs r7, #1
    bne 2b
    movs r3, #5                 @ on, and everything else keeps the default map
    str r3, [r2, #0x94]
    dsb
    isb
    ldr r3, [r2]                @ CPUID
    str r3, [r4, #0x04]
    movs r5, #0                 @ the count
    str r5, [r4, #0x08]
    str r5, [r4, #0x14]
    str r5, [r4, #0x18]
    dmb
    movw r3, #0x0005            @ ALIVE_MARK
    movt r3, #0x4D34
    str r3, [r4]                @ alive
7:  ldr r3, [r4, #0x0C]         @ the question, answered with all its bits turned over
    mvns r3, r3
    str r3, [r4, #0x10]
    adds r5, #1
    str r5, [r4, #0x08]
    ldr r3, [r4, #0x18]         @ a job?
    cbz r3, 3f
    dmb                         @ see all that the M7 wrote for it
    ldr r0, [r4, #0x1C]
    blx r3
    str r0, [r4, #0x20]
    dmb
    movs r3, #0
    str r3, [r4, #0x18]         @ done
3:  wfe                         @ sleep until the M7 has something for it (#77)
    b 7b
    .balign 4
5:  @ What this core must never touch, and how it sees the rest. Flash is also locked.
    .word 0x08000000 + 0x10, 0x05020029     @ flash: read only
    .word 0x52002000 + 0x11, 0x10010017     @ flash controller: nothing
    .word 0x58024800 + 0x12, 0x10010013     @ power controller: nothing
    .word 0x58004000 + 0x13, 0x10010013     @ clock and backup registers: nothing
    .word 0x40005400 + 0x14, 0x10010013     @ the charger's wires: nothing
    .word 0xC0000000 + 0x15, 0x13080035     @ the big memory: ordinary, not cached
8:  movw r0, #0xFF00            @ any fault: say which, and stay here
    movt r0, #0x3003
    mrs r1, IPSR
    str r1, [r0, #0x14]
    dsb
9:  b 9b
    .balign 4
__second_core_end:
    .previous
    .cpu cortex-m7
"#
);

extern "C" {
    static __second_core_start: u32;
    static __second_core_end: u32;
}

/// Our program answered, and may be given jobs.
static READY: AtomicBool = AtomicBool::new(false);

pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

/// Give it no more jobs, after one that didn't end.
pub fn give_up() {
    READY.store(false, Ordering::Relaxed);
}

pub fn busy() -> bool {
    ready() && read(JOB) != 0
}

/// What the last job gave.
pub fn result() -> u32 {
    read(RESULT)
}

/// Wait for the job to end. One that never does ends with the watchdog's restart: going on
/// while the second core still runs our code is no option when another build is loaded.
pub fn rest() {
    while busy() {}
}

/// What the M4 is doing, as far as its memory tells.
pub enum State {
    /// Asleep where we expect it, so it can be started.
    Asleep,
    /// It runs our program and answers.
    Ours {
        core: u32,
        count: u32,
        /// Whether a function of ours gave the same on both cores.
        agrees: bool,
    },
    /// Our program ran into a fault of this number.
    Fault(u32),
    /// None of these: the address, and the mark of stock's code. Leave it alone.
    Unknown { address: u32, mark: u32 },
}

/// Only looks, except for a question in the mailbox if our program is there.
pub fn look(time: &mut Millis) -> Result<State, &'static str> {
    modify(RCC_AHB2ENR, 0, SRAM_CLOCKS);
    read(RCC_AHB2ENR);
    let door = door();
    let address = read(door.at);
    let mark = if door.stock { read(STOCK_AWAKE) } else { 0 };
    if address == door.shut && mark != STOCK_AWAKE_MARK {
        return Ok(State::Asleep);
    }
    let alive = read(ALIVE);
    if address == entry() && alive != ALIVE_MARK && alive >> 16 == ALIVE_MARK >> 16 {
        return Err("an older program of ours runs on it: restart first");
    }
    if address != entry() || read(ALIVE) != ALIVE_MARK {
        return Ok(State::Unknown { address, mark });
    }
    let fault = read(FAULT);
    if fault != 0 {
        return Ok(State::Fault(fault));
    }
    if read(JOB) != 0 {
        return Err("our program on the M4 is busy");
    }
    let question = time.micros();
    write(QUESTION, question);
    signal();
    if !time.wait_for(ANSWER, u32::MAX, !question) {
        return Err("our program on the M4 doesn't answer");
    }
    speed_up();
    let agrees = check(time)?;
    READY.store(agrees, Ordering::Relaxed);
    Ok(State::Ours {
        agrees,
        core: read(CORE_ID),
        count: read(COUNT),
    })
}

/// Have the M4 call a function of ours. It must only use memory that both cores see, and
/// no statics. Only while `look` says that our program is there.
pub fn run(job: extern "C" fn(u32) -> u32, argument: u32) {
    write(ARGUMENT, argument);
    cortex_m::asm::dsb();
    write(JOB, job as usize as u32);
    signal();
}

/// Wake the M4 from its sleep, with all that was written for it in place. An event that
/// comes before it sleeps is kept, so none is missed.
fn signal() {
    cortex_m::asm::dsb();
    cortex_m::asm::sev();
}

/// Run a job to see that the M4 gets the same from our code as this core does.
fn check(time: &mut Millis) -> Result<bool, &'static str> {
    let argument = time.micros() | 1;
    run(probe, argument);
    if !time.wait_for(JOB, u32::MAX, 0) {
        return Err("the job on the M4 doesn't end");
    }
    Ok(read(RESULT) == probe(argument))
}

/// Some work for both the integer and the floating point part.
extern "C" fn probe(start: u32) -> u32 {
    let mut values = [0.0_f32; 32];
    for (at, value) in values.iter_mut().enumerate() {
        *value = core::hint::black_box(start % 1000 + at as u32) as f32 / 7.0;
    }
    values.iter().fold(start, |sum, value| {
        sum.rotate_left(5) ^ (value * value).to_bits()
    })
}

/// Start our program on the M4, if it is asleep where we expect it.
pub fn start(time: &mut Millis) -> Result<State, &'static str> {
    match look(time)? {
        State::Asleep => {}
        // Prepared, but it slept on. Any wake-up now leads to our program.
        State::Unknown { address, .. } if address == entry() => return wake(time),
        State::Ours { .. } => return Err("it already runs"),
        State::Fault(_) | State::Unknown { .. } => {
            return Err("it isn't asleep where it should be")
        }
    }
    let (from, to) = (&raw const __second_core_start, &raw const __second_core_end);
    let words = (to as u32 - from as u32) / 4;
    for at in (MAILBOX..MAILBOX + 0x30).step_by(4) {
        write(at, 0);
    }
    for at in (0..words * 4).step_by(4) {
        write(PROGRAM + at, read(from as u32 + at));
    }
    cortex_m::asm::dsb();
    if (0..words * 4)
        .step_by(4)
        .any(|at| read(PROGRAM + at) != read(from as u32 + at))
    {
        return Err("its memory doesn't keep the program");
    }
    let door = door();
    write(door.at, entry());
    cortex_m::asm::dsb();
    if read(door.at) != entry() {
        return Err("the address didn't change");
    }
    wake(time)
}

/// Have it ready for jobs, starting our program on it if that isn't running yet.
pub fn prepare(time: &mut Millis) -> Result<(), &'static str> {
    let mut state = look(time)?;
    if matches!(state, State::Asleep | State::Unknown { .. }) {
        state = start(time)?;
    }
    match state {
        State::Ours { agrees: true, .. } => Ok(()),
        State::Ours { .. } => Err("it gets another result than the m7"),
        State::Fault(_) => Err("it stopped in our program"),
        State::Asleep | State::Unknown { .. } => Err("it doesn't run our program"),
    }
}

/// Turn the accelerator on for the code we are running. Off first: that empties it, and it
/// may hold the code of the build before this one.
fn speed_up() {
    modify(RCC_AHB1ENR, 0, ART_CLOCK);
    read(RCC_AHB1ENR);
    let page = probe as extern "C" fn(u32) -> u32 as usize as u32 >> 20;
    write(ART_CTR, 0);
    write(ART_CTR, page << 8);
    write(ART_CTR, page << 8 | ART_ON);
}

/// Send the event that the M4 waits for. Only once the address it goes back to is ours.
fn wake(time: &mut Millis) -> Result<State, &'static str> {
    modify(EXTI_C2EMR3, 0, M7_EVENT);
    read(EXTI_C2EMR3);
    signal();
    if !time.wait_for(ALIVE, u32::MAX, ALIVE_MARK) {
        return Err("it was woken, but our program doesn't run");
    }
    look(time)
}

/// Our program's first instruction, from its vector table.
fn entry() -> u32 {
    read(&raw const __second_core_start as u32 + 4)
}
