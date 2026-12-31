//! The card as a USB drive (#103): the "bulk only" way of USB mass storage, with the SCSI
//! commands that computers send. A drive with no card in it until it is given one.

pub const BLOCK: usize = 512;
/// The longest packet either way, at high speed.
pub const PACKET: usize = 512;

pub trait Disk {
    fn blocks(&self) -> u32;
    /// Both take whole blocks, and say whether it went well.
    fn read(&mut self, at: u32, into: &mut [u8]) -> bool;
    fn write(&mut self, at: u32, from: &[u8]) -> bool;
}

/// The two ways of the USB connection.
pub trait Pipe {
    /// The length of a packet from the computer, if one has come.
    fn receive(&mut self, packet: &mut [u8]) -> Option<usize>;
    /// False if it can't be taken yet.
    fn send(&mut self, packet: &[u8]) -> bool;
}

/// What is wrong, as SCSI says it: the key and the code.
type Sense = (u8, u8);
const FINE: Sense = (0, 0);
const NO_CARD: Sense = (0x02, 0x3A);
const NEW_CARD: Sense = (0x06, 0x28);
const BAD_COMMAND: Sense = (0x05, 0x20);
const BEHIND_THE_END: Sense = (0x05, 0x21);
const READ_ERROR: Sense = (0x03, 0x11);
const WRITE_ERROR: Sense = (0x03, 0x0C);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Command,
    In,
    Out,
    Status,
}

/// The data of the command under way.
#[derive(Debug, Clone, Copy)]
struct Transfer {
    tag: u32,
    /// Bytes the computer still waits to get or give.
    expected: u32,
    /// Of those, the ones that we have something for.
    left: u32,
    /// The next block of the card. None for an answer that is already in the buffer, or data
    /// that is thrown away.
    block: Option<u32>,
    /// What of the buffer is filled, and how far it is sent.
    filled: usize,
    at: usize,
    /// An empty packet has to say that there is no more.
    end_needed: bool,
    failed: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Drive {
    phase: Phase,
    now: Transfer,
    sense: Sense,
    /// The computer was told that a card is there.
    seen: bool,
    ejected: bool,
}

impl Drive {
    pub const NEW: Self = Self {
        phase: Phase::Command,
        now: Transfer {
            tag: 0,
            expected: 0,
            left: 0,
            block: None,
            filled: 0,
            at: 0,
            end_needed: false,
            failed: false,
        },
        sense: FINE,
        seen: false,
        ejected: false,
    };

    /// The computer starts over.
    pub fn reset(&mut self) {
        self.phase = Phase::Command;
    }

    /// The computer has ejected the card. Said once.
    pub fn take_ejected(&mut self) -> bool {
        core::mem::take(&mut self.ejected)
    }

    /// Do the next piece. `buffer` holds whole blocks. False if there was nothing to do.
    pub fn step(
        &mut self,
        pipe: &mut impl Pipe,
        disk: Option<&mut dyn Disk>,
        buffer: &mut [u8],
    ) -> bool {
        if disk.is_none() {
            self.seen = false;
        }
        match self.phase {
            Phase::Command => {
                let Some(len) = pipe.receive(buffer) else {
                    return false;
                };
                if len == 31 && buffer.starts_with(b"USBC") {
                    self.command(disk, buffer);
                }
                true
            }
            Phase::In => self.send_data(pipe, disk, buffer),
            Phase::Out => self.take_data(pipe, disk, buffer),
            Phase::Status => self.send_status(pipe),
        }
    }

    fn command(&mut self, disk: Option<&mut dyn Disk>, buffer: &mut [u8]) {
        let tag = u32::from_le_bytes(word(buffer, 4));
        let expected = u32::from_le_bytes(word(buffer, 8));
        let to_us = buffer[12] & 0x80 == 0;
        let mut command = [0; 16];
        command.copy_from_slice(&buffer[15..31]);
        self.now = Transfer {
            tag,
            expected,
            left: 0,
            block: None,
            filled: 0,
            at: 0,
            end_needed: false,
            failed: false,
        };
        if command[0] != 0x03 {
            self.sense = FINE;
        }
        if let Err(sense) = self.run(&command, disk, buffer) {
            (self.sense, self.now.failed) = (sense, true);
            (self.now.left, self.now.block) = (0, None);
        }
        // A computer may ask for less than there is.
        self.now.left = self.now.left.min(expected);
        if self.now.block.is_some() {
            self.now.left -= self.now.left % BLOCK as u32;
        }
        self.now.filled = self.now.filled.min(self.now.left as usize);
        self.phase = if expected == 0 {
            Phase::Status
        } else if to_us {
            Phase::Out
        } else {
            self.now.end_needed = self.now.left < expected;
            Phase::In
        };
    }

    /// Set up the data of a command, or say what is wrong with it.
    fn run(
        &mut self,
        command: &[u8; 16],
        disk: Option<&mut dyn Disk>,
        buffer: &mut [u8],
    ) -> Result<(), Sense> {
        match command[0] {
            0x03 => {
                let (key, code) = core::mem::replace(&mut self.sense, FINE);
                let mut answer = [0; 18];
                (answer[0], answer[2], answer[7], answer[12]) = (0x70, key, 10, code);
                self.answer(buffer, &answer);
            }
            0x12 => self.answer(buffer, &inquiry()),
            0x1A => self.answer(buffer, &[3, 0, 0, 0]),
            0x5A => self.answer(buffer, &[0, 6, 0, 0, 0, 0, 0, 0]),
            // Removing may be forbidden and allowed: our button works either way.
            0x1E => {}
            0x1B => {
                // Stop, with "eject" or without: Linux's "safely remove" leaves that out.
                // A stop that only asks to save power says so in the upper half.
                if command[4] & 0xF1 == 0 {
                    self.ejected = disk.is_some();
                }
            }
            opcode => {
                let disk = disk.filter(|_| !self.ejected).ok_or(NO_CARD)?;
                if !self.seen {
                    self.seen = true;
                    return Err(NEW_CARD);
                }
                self.card_command(opcode, command, disk.blocks(), buffer)?;
            }
        }
        Ok(())
    }

    /// The commands that need the card.
    fn card_command(
        &mut self,
        opcode: u8,
        command: &[u8; 16],
        blocks: u32,
        buffer: &mut [u8],
    ) -> Result<(), Sense> {
        match opcode {
            // Ready? Everything is written already, and was checked by the card.
            0x00 | 0x2F | 0x35 => {}
            0x25 => {
                let mut answer = [0; 8];
                answer[..4].copy_from_slice(&blocks.saturating_sub(1).to_be_bytes());
                answer[4..].copy_from_slice(&(BLOCK as u32).to_be_bytes());
                self.answer(buffer, &answer);
            }
            0x23 => {
                let mut answer = [0; 12];
                answer[3] = 8;
                answer[4..8].copy_from_slice(&blocks.to_be_bytes());
                answer[8..].copy_from_slice(&[2, 0, 2, 0]); // formatted, 512 bytes
                self.answer(buffer, &answer);
            }
            0x28 | 0x2A => {
                let at = u32::from_be_bytes(word(command, 2));
                let count = u32::from(u16::from_be_bytes([command[7], command[8]]));
                if at.checked_add(count).is_none_or(|end| end > blocks) {
                    return Err(BEHIND_THE_END);
                }
                (self.now.block, self.now.left) = (Some(at), count * BLOCK as u32);
            }
            _ => return Err(BAD_COMMAND),
        }
        Ok(())
    }

    fn answer(&mut self, buffer: &mut [u8], answer: &[u8]) {
        buffer[..answer.len()].copy_from_slice(answer);
        (self.now.filled, self.now.left) = (answer.len(), answer.len() as u32);
    }

    fn send_data(
        &mut self,
        pipe: &mut impl Pipe,
        disk: Option<&mut dyn Disk>,
        buffer: &mut [u8],
    ) -> bool {
        let now = &mut self.now;
        if now.left == 0 {
            // After full packets only, an empty one says that there is no more.
            if now.end_needed && !pipe.send(&[]) {
                return false;
            }
            self.phase = Phase::Status;
            return true;
        }
        if now.at == now.filled {
            let len = (now.left as usize).min(buffer.len());
            let read = match (now.block, disk) {
                (Some(block), Some(disk)) => disk.read(block, &mut buffer[..len]),
                _ => false,
            };
            if !read {
                (self.sense, now.failed, now.left) = (READ_ERROR, true, 0);
                now.end_needed = true;
                return true;
            }
            now.block = now.block.map(|block| block + (len / BLOCK) as u32);
            (now.filled, now.at) = (len, 0);
        }
        let len = (now.filled - now.at).min(PACKET);
        if !pipe.send(&buffer[now.at..now.at + len]) {
            return false;
        }
        now.at += len;
        now.left -= len as u32;
        now.expected -= len as u32;
        now.end_needed &= len == PACKET;
        true
    }

    fn take_data(
        &mut self,
        pipe: &mut impl Pipe,
        disk: Option<&mut dyn Disk>,
        buffer: &mut [u8],
    ) -> bool {
        let now = &mut self.now;
        let room = buffer.len() - now.filled;
        let mut packet = [0; PACKET];
        let Some(len) = pipe.receive(&mut packet) else {
            return false;
        };
        now.expected = now.expected.saturating_sub(len as u32);
        let kept = len.min(now.left as usize).min(room);
        buffer[now.filled..now.filled + kept].copy_from_slice(&packet[..kept]);
        now.filled += kept;
        now.left -= kept as u32;
        let done = now.left == 0 || now.expected == 0;
        if now.filled == buffer.len() || (done && now.filled >= BLOCK) {
            let len = now.filled / BLOCK * BLOCK;
            let written = match (now.block, disk) {
                (Some(block), Some(disk)) => disk.write(block, &buffer[..len]),
                _ => false,
            };
            if written {
                now.block = now.block.map(|block| block + (len / BLOCK) as u32);
            } else {
                (self.sense, now.failed, now.left) = (WRITE_ERROR, true, 0);
            }
            now.filled = 0;
        }
        if self.now.expected == 0 {
            self.phase = Phase::Status;
        }
        true
    }

    fn send_status(&mut self, pipe: &mut impl Pipe) -> bool {
        let mut status = [0; 13];
        status[..4].copy_from_slice(b"USBS");
        status[4..8].copy_from_slice(&self.now.tag.to_le_bytes());
        status[8..12].copy_from_slice(&self.now.expected.to_le_bytes());
        status[12] = u8::from(self.now.failed);
        if !pipe.send(&status) {
            return false;
        }
        self.phase = Phase::Command;
        true
    }
}

fn word(bytes: &[u8], at: usize) -> [u8; 4] {
    [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]
}

/// Who we are: a removable drive.
fn inquiry() -> [u8; 36] {
    let mut answer = [0; 36];
    answer[..5].copy_from_slice(&[0, 0x80, 4, 2, 31]);
    answer[8..].copy_from_slice(b"Shokado SD card         0001");
    answer
}

#[cfg(test)]
mod tests;
