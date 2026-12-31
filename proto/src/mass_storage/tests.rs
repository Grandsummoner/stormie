use super::*;
use std::collections::VecDeque;

struct Card {
    data: Vec<u8>,
    broken: bool,
}

impl Disk for Card {
    fn blocks(&self) -> u32 {
        (self.data.len() / BLOCK) as u32
    }

    fn read(&mut self, at: u32, into: &mut [u8]) -> bool {
        let at = at as usize * BLOCK;
        into.copy_from_slice(&self.data[at..at + into.len()]);
        !self.broken
    }

    fn write(&mut self, at: u32, from: &[u8]) -> bool {
        let at = at as usize * BLOCK;
        assert_eq!(from.len() % BLOCK, 0);
        self.data[at..at + from.len()].copy_from_slice(from);
        !self.broken
    }
}

#[derive(Default)]
struct Wire {
    to_us: VecDeque<Vec<u8>>,
    to_pc: Vec<Vec<u8>>,
    full: bool,
}

impl Pipe for Wire {
    fn receive(&mut self, packet: &mut [u8]) -> Option<usize> {
        let sent = self.to_us.pop_front()?;
        packet[..sent.len()].copy_from_slice(&sent);
        Some(sent.len())
    }

    fn send(&mut self, packet: &[u8]) -> bool {
        // Busy every other time, as the real one may be.
        self.full = !self.full;
        if !self.full {
            return false;
        }
        self.to_pc.push(packet.to_vec());
        true
    }
}

struct Computer {
    drive: Drive,
    card: Card,
    with_card: bool,
    wire: Wire,
}

impl Computer {
    fn new() -> Self {
        Self {
            drive: Drive::NEW,
            card: Card {
                data: (0..64 * BLOCK).map(|n| (n / 7) as u8).collect(),
                broken: false,
            },
            with_card: true,
            wire: Wire::default(),
        }
    }

    /// A command, with `data` for the drive, or room for `room` bytes from it. Returns what
    /// came, the status and what wasn't transferred.
    fn ask(&mut self, command: &[u8], data: &[u8], room: usize) -> (Vec<u8>, u8, u32) {
        let len = if data.is_empty() { room } else { data.len() };
        let mut wrapper = b"USBC\x78\x56\x34\x12".to_vec();
        wrapper.extend((len as u32).to_le_bytes());
        wrapper.push(if data.is_empty() { 0x80 } else { 0 });
        wrapper.extend([0, command.len() as u8]);
        wrapper.extend(command);
        wrapper.resize(31, 0);
        self.wire.to_us.push_back(wrapper);
        self.wire
            .to_us
            .extend(data.chunks(PACKET).map(<[u8]>::to_vec));
        let mut buffer = [0; 4 * BLOCK];
        for _ in 0..1000 {
            let card: Option<&mut dyn Disk> = if self.with_card {
                Some(&mut self.card)
            } else {
                None
            };
            self.drive.step(&mut self.wire, card, &mut buffer);
        }
        let status = self.wire.to_pc.pop().unwrap();
        assert_eq!(
            (status.len(), &status[..8]),
            (13, &b"USBS\x78\x56\x34\x12"[..])
        );
        let residue = u32::from_le_bytes(word(&status, 8));
        let got = std::mem::take(&mut self.wire.to_pc);
        // Less than asked for ends with a short packet.
        if room > 0 && residue > 0 {
            assert!(got.last().unwrap().len() < PACKET);
        }
        assert!(self.wire.to_us.is_empty());
        (got.concat(), status[12], residue)
    }

    fn sense(&mut self) -> (u8, u8) {
        let (answer, status, _) = self.ask(&[0x03, 0, 0, 0, 18], &[], 18);
        assert_eq!(status, 0);
        (answer[2], answer[12])
    }

    /// Ask whether it is ready, past the news that there is a card.
    fn mount(&mut self) {
        assert_eq!(self.ask(&[0], &[], 0).1, 1);
        assert_eq!(self.sense(), NEW_CARD);
        assert_eq!(self.ask(&[0], &[], 0).1, 0);
    }
}

fn transfer(opcode: u8, at: u32, count: u16) -> Vec<u8> {
    let mut command = vec![opcode, 0];
    command.extend(at.to_be_bytes());
    command.push(0);
    command.extend(count.to_be_bytes());
    command.push(0);
    command
}

#[test]
fn without_a_card_it_says_so() {
    let mut computer = Computer::new();
    computer.with_card = false;
    let (name, status, _) = computer.ask(&[0x12, 0, 0, 0, 36], &[], 36);
    assert_eq!((&name[8..23], status), (&b"Shokado SD card"[..], 0));
    for command in [vec![0], vec![0x25], transfer(0x28, 0, 1)] {
        assert_eq!(computer.ask(&command, &[], 0).1, 1);
        assert_eq!(computer.sense(), NO_CARD);
    }
    // And what was asked to be written goes nowhere.
    let before = computer.card.data.clone();
    let (_, status, residue) = computer.ask(&transfer(0x2A, 0, 2), &[9; 2 * BLOCK], 0);
    assert_eq!((status, residue), (1, 0));
    assert_eq!(computer.card.data, before);
}

#[test]
fn a_card_is_read_and_written() {
    let mut computer = Computer::new();
    computer.mount();
    let (size, ..) = computer.ask(&[0x25], &[], 8);
    assert_eq!(size, [0, 0, 0, 63, 0, 0, 2, 0]);
    // More than the buffer holds, both ways.
    let (read, status, residue) = computer.ask(&transfer(0x28, 3, 11), &[], 11 * BLOCK);
    assert_eq!((status, residue), (0, 0));
    assert_eq!(read, computer.card.data[3 * BLOCK..14 * BLOCK]);
    let new: Vec<u8> = (0..9 * BLOCK).map(|n| (n % 251) as u8).collect();
    let (_, status, residue) = computer.ask(&transfer(0x2A, 0, 9), &new, 0);
    assert_eq!((status, residue), (0, 0));
    assert_eq!(computer.card.data[..9 * BLOCK], new);
}

#[test]
fn a_short_answer_ends_with_a_short_packet() {
    let mut computer = Computer::new();
    computer.mount();
    let (read, status, residue) = computer.ask(&transfer(0x28, 0, 1), &[], 2 * BLOCK);
    assert_eq!((read.len(), status, residue), (BLOCK, 0, BLOCK as u32));
}

#[test]
fn what_goes_wrong_is_said() {
    let mut computer = Computer::new();
    computer.mount();
    assert_eq!(computer.ask(&transfer(0x28, 63, 2), &[], 2 * BLOCK).1, 1);
    assert_eq!(computer.sense(), BEHIND_THE_END);
    assert_eq!(computer.ask(&[0xA8], &[], 100).1, 1);
    assert_eq!(computer.sense(), BAD_COMMAND);
    computer.card.broken = true;
    assert_eq!(computer.ask(&transfer(0x28, 0, 2), &[], 2 * BLOCK).1, 1);
    assert_eq!(computer.sense(), READ_ERROR);
    let (_, status, residue) = computer.ask(&transfer(0x2A, 0, 9), &[1; 9 * BLOCK], 0);
    assert_eq!((status, residue), (1, 0));
    assert_eq!(computer.sense(), WRITE_ERROR);
}

#[test]
fn a_plain_stop_ejects_too_but_not_one_to_save_power() {
    let mut computer = Computer::new();
    computer.mount();
    for keeps in [0x01, 0x03, 0x30] {
        assert_eq!(computer.ask(&[0x1B, 0, 0, 0, keeps], &[], 0).1, 0);
        assert!(!computer.drive.take_ejected(), "{keeps:02x}");
    }
    assert_eq!(computer.ask(&[0x1B, 0, 0, 0, 0], &[], 0).1, 0);
    assert!(computer.drive.take_ejected());
}

#[test]
fn ejecting_takes_the_card_away() {
    let mut computer = Computer::new();
    computer.mount();
    assert!(!computer.drive.take_ejected());
    assert_eq!(computer.ask(&[0x1B, 0, 0, 0, 2], &[], 0).1, 0);
    assert_eq!(computer.ask(&[0], &[], 0).1, 1);
    assert_eq!(computer.sense(), NO_CARD);
    assert!(computer.drive.take_ejected() && !computer.drive.take_ejected());
}

#[test]
fn a_computer_may_ask_for_less_than_there_is() {
    let mut computer = Computer::new();
    let (name, status, residue) = computer.ask(&[0x12, 0, 0, 0, 5], &[], 5);
    assert_eq!((name.len(), status, residue), (5, 0, 0));
    computer.mount();
    let (read, _, residue) = computer.ask(&transfer(0x28, 0, 2), &[], BLOCK + 100);
    assert_eq!((read.len(), residue), (BLOCK, 100));
    assert_eq!(read, computer.card.data[..BLOCK]);
}
