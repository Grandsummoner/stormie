//! A USB controller plugged into the bento (#58): what the bento, as the USB host, says to
//! it, and what it makes of the answers. The registers are the firmware's part, behind
//! [`Bus`].
//!
//! One device, plugged in directly, with a MIDI interface of the standard class. No hubs.

/// The most that one packet of a full speed device carries.
pub const PACKET: usize = 64;
/// The longest description of a device that we read.
const DESCRIPTION: usize = 512;
const SETTLE_MS: u32 = 100;
const RESET_MS: u32 = 50;
const RECOVER_MS: u32 = 20;
/// For one question to be answered, however often it says "not yet".
const ANSWER_MS: u32 = 2_000;
const RETRIES: u8 = 3;
/// How often it is asked for what was played.
const POLL_MS: u32 = 1;
const ADDRESS: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pid {
    Setup,
    Data0,
    Data1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Control,
    Bulk,
    Interrupt,
}

/// One packet, one way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transaction {
    pub address: u8,
    pub endpoint: u8,
    pub kind: Kind,
    pub input: bool,
    pub pid: Pid,
    /// The endpoint's largest packet.
    pub largest: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It went through, with this many bytes.
    Done(usize),
    /// Not yet.
    Nak,
    Stall,
    Error,
}

/// The port and the one channel we use.
pub trait Bus {
    /// Is something plugged in?
    fn connected(&mut self) -> bool;
    /// Hold the device in reset, or let it go.
    fn reset(&mut self, on: bool);
    /// Start a transaction. `output` is what goes out, empty for one that reads.
    fn start(&mut self, transaction: &Transaction, output: &[u8]);
    /// Nothing while it is under way. What was read lands in `input`.
    fn poll(&mut self, input: &mut [u8; PACKET]) -> Option<Outcome>;
}

/// What is there, to be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Nothing,
    Starting,
    /// A MIDI device that we listen to: its maker's and its own number.
    Listening(u16, u16),
    /// Why this one isn't used, until it is unplugged.
    Unusable(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Question {
    FirstEight,
    Address,
    Device,
    ShortDescription,
    Description,
    Configure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Setup,
    Read,
    /// The empty packet that ends it, the other way round.
    Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Empty,
    Settling(u32),
    Resetting(u32),
    Recovering(u32),
    Asking(Question, Stage),
    Listening,
    Unusable(&'static str),
}

/// Where the MIDI comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub number: u8,
    pub kind: Kind,
    pub largest: u16,
}

pub struct Host {
    phase: Phase,
    /// A transaction is under way.
    waiting: bool,
    since: u32,
    errors: u8,
    toggle: Pid,
    /// The largest packet of the device's endpoint 0, and its address.
    largest: u16,
    address: u8,
    ids: (u16, u16),
    configuration: u8,
    midi: Endpoint,
    read: usize,
    description: [u8; DESCRIPTION],
}

impl Default for Host {
    fn default() -> Self {
        Self::new()
    }
}

impl Host {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Empty,
            waiting: false,
            since: 0,
            errors: 0,
            toggle: Pid::Data0,
            largest: 8,
            address: 0,
            ids: (0, 0),
            configuration: 0,
            midi: Endpoint {
                number: 0,
                kind: Kind::Bulk,
                largest: 0,
            },
            read: 0,
            description: [0; DESCRIPTION],
        }
    }

    pub fn state(&self) -> State {
        match self.phase {
            Phase::Empty => State::Nothing,
            Phase::Listening => State::Listening(self.ids.0, self.ids.1),
            Phase::Unusable(why) => State::Unusable(why),
            _ => State::Starting,
        }
    }

    /// Call often. `heard` gets each byte of MIDI.
    pub fn step(&mut self, now: u32, bus: &mut impl Bus, heard: &mut impl FnMut(u8)) {
        if !bus.connected() {
            if self.phase != Phase::Empty {
                *self = Self::new();
                bus.reset(false);
            }
            return;
        }
        match self.phase {
            Phase::Empty => self.phase = Phase::Settling(now),
            Phase::Settling(since) if now.wrapping_sub(since) >= SETTLE_MS => {
                bus.reset(true);
                self.phase = Phase::Resetting(now);
            }
            Phase::Resetting(since) if now.wrapping_sub(since) >= RESET_MS => {
                bus.reset(false);
                self.phase = Phase::Recovering(now);
            }
            Phase::Recovering(since) if now.wrapping_sub(since) >= RECOVER_MS => {
                self.ask(Question::FirstEight, now);
            }
            Phase::Asking(question, stage) => self.asking(question, stage, now, bus),
            Phase::Listening => self.listen(now, bus, heard),
            _ => {}
        }
    }

    fn ask(&mut self, question: Question, now: u32) {
        self.phase = Phase::Asking(question, Stage::Setup);
        (self.since, self.errors, self.read, self.waiting) = (now, 0, 0, false);
    }

    /// The eight bytes of a question, and how many bytes it reads.
    fn setup(&self, question: Question) -> ([u8; 8], usize) {
        let get = |kind: u8, len: usize| {
            let [low, high] = (len as u16).to_le_bytes();
            ([0x80, 6, 0, kind, 0, 0, low, high], len)
        };
        match question {
            Question::FirstEight => get(1, 8),
            Question::Address => ([0, 5, ADDRESS, 0, 0, 0, 0, 0], 0),
            Question::Device => get(1, 18),
            Question::ShortDescription => get(2, 9),
            Question::Description => {
                let total = u16::from_le_bytes([self.description[2], self.description[3]]);
                get(2, usize::from(total).clamp(9, DESCRIPTION))
            }
            Question::Configure => ([0, 9, self.configuration, 0, 0, 0, 0, 0], 0),
        }
    }

    fn asking(&mut self, question: Question, stage: Stage, now: u32, bus: &mut impl Bus) {
        if now.wrapping_sub(self.since) > ANSWER_MS {
            self.phase = Phase::Unusable("it doesn't answer");
            return;
        }
        let (bytes, wanted) = self.setup(question);
        if !self.waiting {
            let (input, pid, output): (bool, Pid, &[u8]) = match stage {
                Stage::Setup => (false, Pid::Setup, &bytes),
                Stage::Read => (true, self.toggle, &[]),
                Stage::Status => (wanted == 0, Pid::Data1, &[]),
            };
            let transaction = Transaction {
                address: self.address,
                endpoint: 0,
                kind: Kind::Control,
                input,
                pid,
                largest: self.largest,
            };
            bus.start(&transaction, output);
            self.waiting = true;
            return;
        }
        let mut packet = [0; PACKET];
        let Some(outcome) = bus.poll(&mut packet) else {
            return;
        };
        self.waiting = false;
        let len = match outcome {
            Outcome::Done(len) => len,
            Outcome::Nak => return,
            Outcome::Stall => {
                self.phase = Phase::Unusable("it refuses a question");
                return;
            }
            Outcome::Error => {
                self.errors += 1;
                if self.errors > RETRIES {
                    self.phase = Phase::Unusable("the connection is bad");
                }
                return;
            }
        };
        self.errors = 0;
        match stage {
            Stage::Setup => {
                self.toggle = Pid::Data1;
                let next = if wanted > 0 {
                    Stage::Read
                } else {
                    Stage::Status
                };
                self.phase = Phase::Asking(question, next);
            }
            Stage::Read => {
                let room = wanted - self.read;
                let new = len.min(room).min(PACKET);
                self.description[self.read..][..new].copy_from_slice(&packet[..new]);
                self.read += new;
                self.toggle = other(self.toggle);
                if self.read >= wanted || len < usize::from(self.largest) {
                    self.phase = Phase::Asking(question, Stage::Status);
                }
            }
            Stage::Status => self.answered(question, now),
        }
    }

    fn answered(&mut self, question: Question, now: u32) {
        let read = self.read;
        match question {
            Question::FirstEight => {
                let largest = self.description[7];
                if read < 8 || ![8, 16, 32, 64].contains(&largest) {
                    self.phase = Phase::Unusable("its description is wrong");
                    return;
                }
                self.largest = largest.into();
                self.ask(Question::Address, now);
            }
            Question::Address => {
                self.address = ADDRESS;
                self.ask(Question::Device, now);
            }
            Question::Device => {
                let word =
                    |at| u16::from_le_bytes([self.description[at], self.description[at + 1]]);
                self.ids = (word(8), word(10));
                if self.description[4] == 9 {
                    self.phase = Phase::Unusable("a hub: plug the controller in directly");
                    return;
                }
                self.ask(Question::ShortDescription, now);
            }
            Question::ShortDescription => self.ask(Question::Description, now),
            Question::Description => match find_midi(&self.description[..read]) {
                Some((configuration, midi)) => {
                    (self.configuration, self.midi) = (configuration, midi);
                    self.ask(Question::Configure, now);
                }
                None => self.phase = Phase::Unusable("it has no MIDI of the standard kind"),
            },
            Question::Configure => {
                self.phase = Phase::Listening;
                (self.toggle, self.waiting, self.since) = (Pid::Data0, false, now);
            }
        }
    }

    fn listen(&mut self, now: u32, bus: &mut impl Bus, heard: &mut impl FnMut(u8)) {
        if !self.waiting {
            if now.wrapping_sub(self.since) < POLL_MS {
                return;
            }
            self.since = now;
            let transaction = Transaction {
                address: self.address,
                endpoint: self.midi.number,
                kind: self.midi.kind,
                input: true,
                pid: self.toggle,
                largest: self.midi.largest,
            };
            bus.start(&transaction, &[]);
            self.waiting = true;
            return;
        }
        let mut packet = [0; PACKET];
        let Some(outcome) = bus.poll(&mut packet) else {
            return;
        };
        self.waiting = false;
        match outcome {
            Outcome::Done(len) => {
                (self.toggle, self.errors) = (other(self.toggle), 0);
                for event in packet[..len.min(PACKET)].as_chunks::<4>().0 {
                    event_bytes(*event).iter().for_each(|&byte| heard(byte));
                }
            }
            Outcome::Nak => self.errors = 0,
            Outcome::Stall => self.phase = Phase::Unusable("it stopped sending"),
            Outcome::Error => {
                self.errors += 1;
                if self.errors > 100 {
                    self.phase = Phase::Unusable("the connection is bad");
                }
            }
        }
    }
}

fn other(pid: Pid) -> Pid {
    if pid == Pid::Data0 {
        Pid::Data1
    } else {
        Pid::Data0
    }
}

/// The MIDI bytes of one event of USB MIDI: its first byte says what the other three are.
pub fn event_bytes(event: [u8; 4]) -> Bytes {
    let len = match event[0] & 0xF {
        0x0 | 0x1 => 0,
        0x5 | 0xF => 1,
        0x2 | 0x6 | 0xC | 0xD => 2,
        _ => 3,
    };
    Bytes { event, len }
}

/// See [`event_bytes`].
pub struct Bytes {
    event: [u8; 4],
    len: usize,
}

impl core::ops::Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.event[1..1 + self.len]
    }
}

/// The configuration of a device's description, and the endpoint of its MIDI interface
/// that sends to us.
pub fn find_midi(description: &[u8]) -> Option<(u8, Endpoint)> {
    let configuration = *description.get(5)?;
    let (mut rest, mut in_midi) = (description, false);
    while let [len, kind, ..] = *rest {
        let entry = rest.get(..usize::from(len).max(2))?;
        rest = &rest[entry.len()..];
        match (kind, entry) {
            // An interface: audio (1), MIDI streaming (3)?
            (4, [_, _, _, _, _, class, subclass, ..]) => in_midi = (*class, *subclass) == (1, 3),
            (5, [_, _, address, attributes, low, high, ..]) if in_midi => {
                let kind = match attributes & 3 {
                    2 => Kind::Bulk,
                    3 => Kind::Interrupt,
                    _ => continue,
                };
                let largest = u16::from_le_bytes([*low, *high]) & 0x7FF;
                if address & 0x80 != 0 && (1..=PACKET as u16).contains(&largest) {
                    let number = address & 0xF;
                    let endpoint = Endpoint {
                        number,
                        kind,
                        largest,
                    };
                    return Some((configuration, endpoint));
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
