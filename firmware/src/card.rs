//! The microSD card on SDMMC1. Pins and speed are like in stock's disk mode:
//! four data wires at 24 MHz and always 3.3 V. The card's power is always on.
//!
//! `Command` has everything we can send. Two change the card: one writes a single block,
//! the other many that follow each other. What saving writes with them is up to
//! `proto/src/exfat/write.rs`, which only saves files and deletes projects, and it is never
//! block 0 ([`Card::write_block`], and [`Card::write_blocks`] since #146, the user,
//! 2026-12-30). Only for the computer in microSD mode may any block be written, block 0 too
//! ([`Card::write_any`], #103, the user, 2026-12-28). Nothing can erase or lock.

use shokado_proto::card::{block_count, name, Block, BLOCK};

use crate::clock::Millis;
use crate::mmio::*;
use crate::watchdog;

const SDMMC1: u32 = 0x5200_7000;
const POWER: u32 = SDMMC1;
const CLOCK: u32 = SDMMC1 + 0x04;
const ARGUMENT: u32 = SDMMC1 + 0x08;
const COMMAND: u32 = SDMMC1 + 0x0C;
const ANSWER: u32 = SDMMC1 + 0x14;
const DATA_TIMER: u32 = SDMMC1 + 0x24;
const DATA_LENGTH: u32 = SDMMC1 + 0x28;
const DATA_CONTROL: u32 = SDMMC1 + 0x2C;
const STATUS: u32 = SDMMC1 + 0x34;
const CLEAR: u32 = SDMMC1 + 0x38;
const DMA_CONTROL: u32 = SDMMC1 + 0x50;
const DMA_TO: u32 = SDMMC1 + 0x58;
const SDMMC1_CLOCK: u32 = 1 << 16;

const BAD_CHECKSUM: u32 = 1;
const NO_ANSWER: u32 = 1 << 2;
const ANSWERED: u32 = 1 << 6;
const SENT: u32 = 1 << 7;
const DATA_ENDED: u32 = 1 << 8;
/// Checksum, timeout, overrun, abort, DMA.
const DATA_TROUBLE: u32 = 1 << 1 | 1 << 3 | 1 << 4 | 1 << 5 | 1 << 11 | 1 << 27;
/// Bits of the card's answer that say something went wrong, like a protected card.
const CARD_ERRORS: u32 = 0xFDF9_0000;
const ALL_FLAGS: u32 = 0x1FE0_0FFF;

/// PLL1's Q output, 192 MHz, divided by twice this.
const FIND_SPEED: u32 = 240; // 400 kHz
const READ_SPEED: u32 = 4; // 24 MHz
pub const READ_MHZ: u32 = 24;
const FOUR_WIRES: u32 = 0b01 << 14;
const PAUSE_IF_FULL: u32 = 1 << 17;

const COMMAND_TIMEOUT_MS: u32 = 5;
const WAKE_UP_MS: u32 = 1_000;
const READ_TIMEOUT_MS: u32 = 500;
/// The longest a card may take to write a block.
const WRITE_TIMEOUT_MS: u32 = 1_000;
/// The port counts up to 32 MB. This keeps each read short.
const MOST_BLOCKS: u32 = 2048;
/// The most that saving writes in one go: few enough that a slow card is done well within
/// the time [`wait_for_data`] gives it.
const MOST_SAVED: usize = 128;
/// Memory that the card port can read by itself, of what we use: the internal memory that
/// the stack is in, and the big memory. Not DTCM, and not flash.
const READABLE: [core::ops::Range<usize>; 2] = [0x2400_0000..0x2408_0000, 0xC000_0000..0xC800_0000];

const TROUBLE: &str = "the card had trouble while reading";
const WRITE_TROUBLE: &str = "the card had trouble while writing";

#[derive(Clone, Copy)]
enum Command {
    Reset = 0,
    AskIdentity = 2,
    AskAddress = 3,
    /// After [`Command::SpecialNext`].
    UseWires = 6,
    Select = 7,
    AskVoltage = 8,
    AskSize = 9,
    Stop = 12,
    AskState = 13,
    Read = 18,
    Write = 24,
    WriteMany = 25,
    /// After [`Command::SpecialNext`].
    WakeUp = 41,
    SpecialNext = 55,
}

/// A read that was started and is still running.
pub struct Reading {
    started: u32,
}

pub struct Card {
    pub name: [u8; 5],
    pub blocks: u32,
    address: u32,
}

/// Is a card in the slot?
pub fn inserted(time: &mut Millis) -> bool {
    let two = 12 * 2;
    modify(GPIOI, 0b11 << two, 0);
    modify(GPIOI + 0x0C, 0b11 << two, 0);
    time.pause(1);
    read(GPIOI + GPIO_IDR) >> 12 & 1 == 0
}

impl Card {
    pub fn start(time: &mut Millis) -> Result<Self, &'static str> {
        if !inserted(time) {
            return Err("no card in the slot");
        }
        start_port(time);

        send(time, Command::Reset, 0)?;
        // 3.3 V, and a pattern that it sends back.
        if send(time, Command::AskVoltage, 0x1AA)? & 0xFFF != 0x1AA {
            return Err("the card doesn't take our voltage");
        }
        let start = time.now();
        loop {
            send(time, Command::SpecialNext, 0)?;
            // More than 2 GB is fine, 3.2 to 3.4 V, no change to 1.8 V.
            let state = send(time, Command::WakeUp, 0x4030_0000)?;
            if state >> 31 == 1 {
                if state >> 30 & 1 == 0 {
                    return Err("cards up to 2 GB don't work yet");
                }
                break;
            }
            if time.now().wrapping_sub(start) > WAKE_UP_MS {
                return Err("the card doesn't wake up");
            }
            time.pause(5);
        }
        send(time, Command::AskIdentity, 0)?;
        let identity = long_answer();
        let address = send(time, Command::AskAddress, 0)? & 0xFFFF_0000;
        send(time, Command::AskSize, address)?;
        let blocks = block_count(long_answer()).ok_or("cards up to 2 GB don't work yet")?;
        send(time, Command::Select, address)?;
        wait_until_ready(time, address)?;
        send(time, Command::SpecialNext, address)?;
        send(time, Command::UseWires, 0b10)?; // four, until it's reset
        write(CLOCK, READ_SPEED | FOUR_WIRES | PAUSE_IF_FULL);
        Ok(Self {
            name: name(identity),
            blocks,
            address,
        })
    }

    pub fn read_block(&self, time: &mut Millis, block: u32) -> Result<Block, &'static str> {
        #[repr(align(4))]
        struct Aligned(Block);
        let mut data = Aligned([0; BLOCK]);
        // The compiler doesn't know that the port writes this.
        let to = core::hint::black_box(&raw mut data.0);
        unsafe { self.read(time, block, 1, to as u32)? };
        Ok(unsafe { to.read_volatile() })
    }

    /// Read blocks into the memory at `to`.
    ///
    /// # Safety
    /// That memory must be ours, and nobody else may use it meanwhile.
    pub unsafe fn read(
        &self,
        time: &mut Millis,
        block: u32,
        count: u32,
        to: u32,
    ) -> Result<(), &'static str> {
        if block.checked_add(count).is_none_or(|end| end > self.blocks) {
            return Err("that is behind the end of the card");
        }
        let mut done = 0;
        while done < count {
            let now = (count - done).min(MOST_BLOCKS);
            self.read_some(time, block + done, now, to + done * BLOCK as u32)?;
            done += now;
        }
        Ok(())
    }

    /// Write one block. Not the first one of the card, which says where everything is.
    pub fn write_block(
        &self,
        time: &mut Millis,
        block: u32,
        data: &Block,
    ) -> Result<(), &'static str> {
        #[repr(align(4))]
        struct Aligned(Block);
        if block == 0 || block >= self.blocks {
            return Err("that block is not for writing");
        }
        let data = Aligned(*data);
        // The compiler doesn't know that the port reads this.
        let from = core::hint::black_box(&raw const data.0);
        self.send_blocks(time, Command::Write, block, from as u32, BLOCK as u32)
    }

    /// Whether the card port can read `data` where it is: in memory that it reaches, from a
    /// multiple of 4.
    pub fn reads_from(data: &[u8]) -> bool {
        let from = data.as_ptr() as usize;
        let end = from.checked_add(data.len());
        from.is_multiple_of(4)
            && end.is_some_and(|end| {
                READABLE
                    .iter()
                    .any(|memory| memory.start <= from && end <= memory.end)
            })
    }

    /// Write blocks that follow each other, for saving. Not the first one of the card.
    /// `data` is whole blocks, and [`Card::reads_from`] it.
    pub fn write_blocks(
        &self,
        time: &mut Millis,
        block: u32,
        data: &[u8],
    ) -> Result<(), &'static str> {
        let count = u32::try_from(data.len() / BLOCK).ok();
        let behind = count.and_then(|count| block.checked_add(count));
        let odd = !data.len().is_multiple_of(BLOCK) || !Self::reads_from(data);
        if block == 0 || odd || behind.is_none_or(|end| end > self.blocks) {
            return Err("those blocks are not for writing");
        }
        let starts = (block..).step_by(MOST_SAVED);
        for (at, part) in starts.zip(data.chunks(MOST_SAVED * BLOCK)) {
            let from = core::hint::black_box(part.as_ptr());
            self.send_blocks(time, Command::WriteMany, at, from as u32, part.len() as u32)?;
        }
        Ok(())
    }

    /// Write any blocks, the first of the card too: only for the computer in microSD mode.
    /// `data` is whole blocks, starts at a multiple of 4 and is where the card can read.
    pub fn write_any(
        &self,
        time: &mut Millis,
        block: u32,
        data: &[u8],
    ) -> Result<(), &'static str> {
        let count = (data.len() / BLOCK) as u32;
        let behind = block.checked_add(count);
        let odd = !data.len().is_multiple_of(BLOCK) || !(data.as_ptr() as usize).is_multiple_of(4);
        if count == 0 || count > MOST_BLOCKS || odd || behind.is_none_or(|end| end > self.blocks) {
            return Err("those blocks are not for writing");
        }
        let from = core::hint::black_box(data.as_ptr());
        self.send_blocks(
            time,
            Command::WriteMany,
            block,
            from as u32,
            data.len() as u32,
        )
    }

    fn send_blocks(
        &self,
        time: &mut Millis,
        command: Command,
        block: u32,
        from: u32,
        len: u32,
    ) -> Result<(), &'static str> {
        let many = matches!(command, Command::WriteMany);
        write(DATA_CONTROL, 0);
        write(CLEAR, ALL_FLAGS);
        write(DATA_TIMER, WRITE_TIMEOUT_MS * READ_MHZ * 1000);
        write(DATA_LENGTH, len);
        write(DATA_CONTROL, 9 << 4); // blocks of 512 bytes, to the card
        write(DMA_TO, from); // the same register for both ways
        write(DMA_CONTROL, 1);
        cortex_m::asm::dsb();
        let result = send(time, command, block).and_then(|answer| {
            if answer & CARD_ERRORS != 0 {
                return Err(WRITE_TROUBLE);
            }
            wait_for_data(time).map_err(|_| WRITE_TROUBLE)
        });
        write(DMA_CONTROL, 0);
        // Many blocks go on until it is told to stop. After trouble one may still wait.
        let stopped = if many || result.is_err() {
            send(time, Command::Stop, 0)
        } else {
            Ok(0)
        };
        write(DATA_CONTROL, 0);
        write(CLEAR, ALL_FLAGS);
        // Also after trouble: it may still be busy with what it got.
        let ready = wait_until_ready(time, self.address);
        result?;
        // Trouble with the last blocks may only show in the answer to the stop, and is
        // gone once it has been given.
        if many && stopped? & CARD_ERRORS != 0 {
            return Err(WRITE_TROUBLE);
        }
        ready
    }

    fn read_some(
        &self,
        time: &mut Millis,
        block: u32,
        count: u32,
        to: u32,
    ) -> Result<(), &'static str> {
        // Safe: the caller has promised what `begin_read` asks for.
        let reading = unsafe { self.begin_read(time, block, count, to)? };
        loop {
            if let Some(result) = self.poll_read(time, &reading) {
                return result;
            }
            watchdog::feed();
        }
    }

    /// Start reading at most [`MOST_BLOCKS`] blocks into the memory at `to`. Nothing else
    /// may be asked of the card until [`Card::poll_read`] has given a result.
    ///
    /// # Safety
    /// That memory must be ours, and nobody else may use it until then.
    pub unsafe fn begin_read(
        &self,
        time: &mut Millis,
        block: u32,
        count: u32,
        to: u32,
    ) -> Result<Reading, &'static str> {
        let behind = block.checked_add(count);
        if count > MOST_BLOCKS || behind.is_none_or(|end| end > self.blocks) {
            return Err("that is behind the end of the card");
        }
        write(DATA_CONTROL, 0);
        write(CLEAR, ALL_FLAGS);
        write(DATA_TIMER, READ_TIMEOUT_MS * READ_MHZ * 1000);
        write(DATA_LENGTH, count * BLOCK as u32);
        write(DATA_CONTROL, 9 << 4 | 1 << 1); // blocks of 512 bytes, from the card
        write(DMA_TO, to);
        write(DMA_CONTROL, 1);
        cortex_m::asm::dsb();
        let started = time.now();
        if let Err(why) = send(time, Command::Read, block) {
            let _ = self.end_read(time);
            return Err(why);
        }
        Ok(Reading { started })
    }

    /// None while it still runs.
    pub fn poll_read(
        &self,
        time: &mut Millis,
        reading: &Reading,
    ) -> Option<Result<(), &'static str>> {
        let status = read(STATUS);
        let result = if status & DATA_TROUBLE != 0 {
            Err(TROUBLE)
        } else if status & DATA_ENDED != 0 {
            Ok(())
        } else if time.now().wrapping_sub(reading.started) > 2 * READ_TIMEOUT_MS {
            Err("the card takes too long")
        } else {
            return None;
        };
        let ended = self.end_read(time);
        Some(result.and(ended))
    }

    fn end_read(&self, time: &mut Millis) -> Result<(), &'static str> {
        write(DMA_CONTROL, 0);
        // It keeps sending until we stop it, whether it went well or not.
        let stopped = send(time, Command::Stop, 0);
        write(DATA_CONTROL, 0);
        write(CLEAR, ALL_FLAGS);
        cortex_m::asm::dsb();
        stopped?;
        wait_until_ready(time, self.address)
    }
}

fn start_port(time: &mut Millis) {
    // GPIO C and D
    modify(RCC_AHB4ENR, 0, 1 << 2 | 1 << 3);
    modify(RCC_D1CCIPR, 1 << 16, 0); // clocked by PLL1
    modify(RCC_AHB3ENR, 0, SDMMC1_CLOCK);
    read(RCC_AHB3ENR);
    modify(RCC_AHB3RSTR, 0, SDMMC1_CLOCK);
    modify(RCC_AHB3RSTR, SDMMC1_CLOCK, 0);
    read(RCC_AHB3RSTR);
    for pin in 8..12 {
        card_pin(GPIOC, pin, 1, 1);
    }
    card_pin(GPIOC, 12, 0, 3);
    card_pin(GPIOD, 2, 1, 1);
    write(CLOCK, FIND_SPEED);
    time.pause(2);
    write(POWER, 0b11); // our side of the wires, not the card's power
    time.pause(2); // the card needs 74 clocks first
}

fn card_pin(port: u32, pin: u32, pull: u32, speed: u32) {
    let two = pin * 2;
    modify(port + 0x04, 1 << pin, 0);
    modify(port + 0x08, 0b11 << two, speed << two);
    modify(port + 0x0C, 0b11 << two, pull << two);
    let four = pin % 8 * 4;
    modify(port + 0x20 + pin / 8 * 4, 0xF << four, 12 << four);
    modify(port, 0b11 << two, 0b10 << two);
}

/// Returns the first word of the answer.
fn send(time: &mut Millis, command: Command, argument: u32) -> Result<u32, &'static str> {
    const NONE: u32 = 0;
    const SHORT: u32 = 0b01 << 8;
    const LONG: u32 = 0b11 << 8;
    let answer = match command {
        Command::Reset => NONE,
        Command::AskIdentity | Command::AskSize => LONG,
        _ => SHORT,
    };
    let kind = match command {
        Command::Read | Command::Write | Command::WriteMany => 1 << 6, // starts the data
        Command::Stop => 1 << 7,                                       // and ends it
        _ => 0,
    };
    write(CLEAR, BAD_CHECKSUM | NO_ANSWER | ANSWERED | SENT);
    write(ARGUMENT, argument);
    write(COMMAND, command as u32 | answer | kind | 1 << 12);
    let start = time.now();
    let status = loop {
        let status = read(STATUS);
        if status & (BAD_CHECKSUM | NO_ANSWER | ANSWERED | SENT) != 0 {
            break status;
        }
        if time.now().wrapping_sub(start) > COMMAND_TIMEOUT_MS {
            return Err("the card port is stuck");
        }
        watchdog::feed();
    };
    if status & NO_ANSWER != 0 {
        return Err("the card doesn't answer");
    }
    // This one's answer has no checksum.
    if status & BAD_CHECKSUM != 0 && !matches!(command, Command::WakeUp) {
        return Err("the card's answer was damaged");
    }
    Ok(read(ANSWER))
}

fn long_answer() -> [u32; 4] {
    core::array::from_fn(|n| read(ANSWER + n as u32 * 4))
}

fn wait_for_data(time: &mut Millis) -> Result<(), &'static str> {
    let start = time.now();
    loop {
        let status = read(STATUS);
        if status & DATA_TROUBLE != 0 {
            return Err(TROUBLE);
        }
        if status & DATA_ENDED != 0 {
            return Ok(());
        }
        if time.now().wrapping_sub(start) > 2 * READ_TIMEOUT_MS {
            return Err("the card takes too long");
        }
        watchdog::feed();
    }
}

/// Until the card is done with everything before.
fn wait_until_ready(time: &mut Millis, address: u32) -> Result<(), &'static str> {
    const READY: u32 = 1 << 8;
    const WAITS_FOR_COMMANDS: u32 = 4 << 9;
    let start = time.now();
    loop {
        watchdog::feed();
        let state = send(time, Command::AskState, address)?;
        if state & CARD_ERRORS != 0 {
            return Err("the card reports an error");
        }
        if state & (READY | 0xF << 9) == READY | WAITS_FOR_COMMANDS {
            return Ok(());
        }
        if time.now().wrapping_sub(start) > WRITE_TIMEOUT_MS {
            return Err("the card stays busy");
        }
    }
}
