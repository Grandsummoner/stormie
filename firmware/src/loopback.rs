//! A test of the way to the second chip and back (#79): a pattern goes out on SAI2, and what
//! our `bento2.bin` sends back says which channel each way lands in. Both halves of SAI2 take their
//! clocks from the sound's SAI1, which must run. Nothing of this is heard.

use core::fmt::Write;
use core::ptr::addr_of_mut;

use shokado_proto::loopback;

use crate::clock::Millis;
use crate::mmio::*;

const SAI2: u32 = 0x4001_5C00;
const SENDS: u32 = SAI2 + 0x04;
const RECEIVES: u32 = SAI2 + 0x24;
const SAI2_CLOCK: u32 = 1 << 23;
const ON: u32 = 1 << 16;
const TAKES_DMA: u32 = 1 << 17;
/// 32 bits, another port makes the clocks.
const SENDER: u32 = 0xE0 | 0b10 | 0b10 << 10;
/// Takes each bit on the other clock edge: on the same one all came back a bit late.
const RECEIVER: u32 = 0xE0 | 0b11 | 0b10 << 10 | 1 << 9;
/// As the sound's own: 256 bits, high for the first half, eight samples of 32 bits.
const FRAME: u32 = 0x0002_7FFF;
const SLOTS: u32 = 0xFFFF_0780;

const DMA2: u32 = 0x4002_0400;
const DMA_CLEAR: u32 = DMA2 + 0x08;
const DMAMUX: u32 = 0x4002_0800;
const ROUND: u32 = 0x0003_5500;
const FROM_MEMORY: u32 = 1 << 6;
/// 16 moments of eight samples, twice what the second chip holds. Small, as the flash build
/// has little memory to spare.
const WORDS: usize = 16 * 8;
/// Long enough for many rounds.
const RUN_MS: u32 = 100;

static mut SENT: [u32; WORDS] = [0; WORDS];
static mut GOT: [u32; WORDS] = [0; WORDS];

pub fn test(time: &mut Millis, say: &mut impl Write) {
    let (sent, got) = (addr_of_mut!(SENT), addr_of_mut!(GOT));
    for n in 0..WORDS {
        // Safe: no stream runs, and nothing else uses these.
        unsafe {
            sent.cast::<u32>()
                .add(n)
                .write_volatile(loopback::pattern(n as u32));
            got.cast::<u32>().add(n).write_volatile(0);
        }
    }
    crate::sound::give_clocks(time);
    start(sent as u32, got as u32);
    time.pause(RUN_MS);
    stop(time);
    // Safe: the streams have stopped.
    let got = unsafe { got.read_volatile() };
    let _ = match loopback::shifts(&got) {
        Some((there, back, same)) => write!(
            say,
            "# loopback: {same} of {WORDS} words, {there:?} channels on the way there, \
             {back} on the way back\r\n"
        ),
        None => {
            let some = got.iter().filter(|word| **word != 0).count();
            write!(
                say,
                "# loopback failed: nothing from the second chip, {some} words aren't 0, \
                 the first {:08x} {:08x}\r\n",
                got[0], got[1]
            )
        }
    };
}

fn start(sent: u32, got: u32) {
    // GPIO D and G
    modify(RCC_AHB4ENR, 0, 1 << 3 | 1 << 6);
    read(RCC_AHB4ENR);
    pin(GPIOD, 11, 0);
    // Pulled down, so that nothing arrives while nothing is sent.
    pin(GPIOG, 10, 0b10);
    // Clocked by PLL1, fast enough to follow another port's bits.
    modify(RCC_D2CCIP1R, 0b111 << 6, 0);
    modify(RCC_APB2ENR, 0, SAI2_CLOCK);
    read(RCC_APB2ENR);
    for (half, mode) in [(SENDS, SENDER), (RECEIVES, RECEIVER)] {
        write(half, mode);
        write(half + 0x04, 1 << 3 | 1);
        write(half + 0x08, FRAME);
        write(half + 0x0C, SLOTS);
    }
    stream(2, 16, RECEIVES, 90, got, ROUND);
    stream(3, 22, SENDS, 89, sent, ROUND | FROM_MEMORY);
    for half in [RECEIVES, SENDS] {
        modify(half, 0, TAKES_DMA);
    }
    for half in [RECEIVES, SENDS] {
        modify(half, 0, ON);
    }
}

fn stream(number: u32, flags: u32, half: u32, request: u32, memory: u32, how: u32) {
    let at = DMA2 + 0x10 + number * 0x18;
    write(DMAMUX + (8 + number) * 4, request);
    write(DMA_CLEAR, 0x3D << flags);
    write(at + 0x04, WORDS as u32);
    write(at + 0x08, half + 0x1C);
    write(at + 0x0C, memory);
    write(at, how);
    modify(at, 0, 1);
}

fn stop(time: &mut Millis) {
    for half in [SENDS, RECEIVES] {
        modify(half, ON | TAKES_DMA, 0);
        time.wait_for(half, ON, 0);
    }
    for number in [2, 3] {
        let at = DMA2 + 0x10 + number * 0x18;
        modify(at, 1, 0);
        time.wait_for(at, 1, 0);
    }
    modify(RCC_APB2ENR, SAI2_CLOCK, 0);
}

fn pin(port: u32, pin: u32, pull: u32) {
    let two = pin * 2;
    modify(port + 0x04, 1 << pin, 0);
    modify(port + 0x08, 0b11 << two, 0);
    modify(port + 0x0C, 0b11 << two, pull << two);
    let high = (pin - 8) * 4;
    modify(port + 0x24, 0xF << high, 10 << high);
    modify(port, 0b11 << two, 0b10 << two);
}
