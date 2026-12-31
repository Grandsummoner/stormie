//! A made-up keyboard at the other end of the cable.

use super::*;

const DEVICE: [u8; 18] = [
    18, 1, 0, 2, 0, 0, 0, 8, 0x34, 0x12, 0x78, 0x56, 0, 1, 0, 0, 0, 1,
];

/// A keyboard with an audio control interface and a MIDI one: bulk out 2, bulk in 1.
const MIDI_DEVICE: [u8; 50] = [
    9, 2, 50, 0, 2, 1, 0, 0x80, 50, //
    9, 4, 0, 0, 0, 1, 1, 0, 0, //
    9, 4, 1, 0, 2, 1, 3, 0, 0, //
    9, 5, 0x02, 2, 64, 0, 0, 0, 0, //
    9, 5, 0x81, 2, 64, 0, 0, 0, 0, //
    5, 0x25, 1, 1, 1,
];

struct Fake {
    plugged: bool,
    resets: u32,
    description: Vec<u8>,
    address: u8,
    /// Taken once the question is over.
    new_address: Option<u8>,
    configured: u8,
    /// What answers the next reads, and the transaction under way.
    answer: Vec<u8>,
    under_way: Option<(Transaction, Vec<u8>)>,
    toggle: Pid,
    /// Packets of events to send, one for each time it is asked.
    events: Vec<Vec<u8>>,
    /// Say "not yet" every other time.
    slow: bool,
    said_nak: bool,
    /// What we sent it.
    got: Vec<u8>,
    out_toggle: Pid,
}

impl Fake {
    fn new(description: &[u8]) -> Self {
        Self {
            plugged: true,
            resets: 0,
            description: description.to_vec(),
            address: 0,
            new_address: None,
            configured: 0,
            answer: Vec::new(),
            under_way: None,
            toggle: Pid::Data0,
            events: Vec::new(),
            slow: false,
            said_nak: false,
            got: Vec::new(),
            out_toggle: Pid::Data0,
        }
    }
}

impl Bus for Fake {
    fn connected(&mut self) -> bool {
        self.plugged
    }

    fn reset(&mut self, on: bool) {
        self.resets += u32::from(on);
        if on {
            (self.address, self.configured) = (0, 0);
        }
    }

    fn start(&mut self, transaction: &Transaction, output: &[u8]) {
        assert!(self.under_way.is_none(), "one at a time");
        self.under_way = Some((*transaction, output.to_vec()));
    }

    fn poll(&mut self, input: &mut [u8; PACKET]) -> Option<Outcome> {
        let (transaction, output) = self.under_way.take()?;
        assert_eq!(transaction.address, self.address);
        if self.slow && !self.said_nak && transaction.pid != Pid::Setup {
            self.said_nak = true;
            return Some(Outcome::Nak);
        }
        self.said_nak = false;
        if transaction.pid == Pid::Setup {
            let wanted = usize::from(u16::from_le_bytes([output[6], output[7]]));
            self.answer = match (output[1], output[3]) {
                (6, 1) => DEVICE.to_vec(),
                (6, 2) => self.description.clone(),
                _ => Vec::new(),
            };
            self.answer.truncate(wanted);
            match output[1] {
                5 => self.new_address = Some(output[2]),
                9 => self.configured = output[2],
                _ => {}
            }
            return Some(Outcome::Done(8));
        }
        if transaction.endpoint == 0 {
            if !transaction.input {
                return Some(Outcome::Done(0));
            }
            // The status of a question without data: the new address holds from now.
            if let Some(address) = self.new_address.take() {
                self.address = address;
                return Some(Outcome::Done(0));
            }
            let len = self.answer.len().min(usize::from(transaction.largest));
            input[..len].copy_from_slice(&self.answer[..len]);
            self.answer.drain(..len);
            return Some(Outcome::Done(len));
        }
        if !transaction.input {
            assert_eq!(
                (transaction.endpoint, transaction.pid),
                (2, self.out_toggle)
            );
            self.out_toggle = other(self.out_toggle);
            self.got.extend_from_slice(&output);
            return Some(Outcome::Done(output.len()));
        }
        assert_eq!(transaction.endpoint, 1);
        assert_eq!(self.configured, 1);
        assert_eq!(transaction.pid, self.toggle, "the toggle is out of step");
        let Some(packet) = (!self.events.is_empty()).then(|| self.events.remove(0)) else {
            return Some(Outcome::Nak);
        };
        self.toggle = other(self.toggle);
        input[..packet.len()].copy_from_slice(&packet);
        Some(Outcome::Done(packet.len()))
    }
}

fn run(host: &mut Host, fake: &mut Fake, from: u32, ms: u32) -> Vec<u8> {
    let mut heard = Vec::new();
    for now in from..from + ms {
        for _ in 0..3 {
            host.step(now, fake, &mut |byte| heard.push(byte));
        }
    }
    heard
}

#[test]
fn a_keyboard_is_set_up_and_heard() {
    let (mut host, mut fake) = (Host::new(), Fake::new(&MIDI_DEVICE));
    fake.slow = true;
    run(&mut host, &mut fake, 0, 400);
    assert_eq!(host.state(), State::Listening(0x1234, 0x5678));
    assert_eq!((fake.resets, fake.configured), (1, 1));
    fake.slow = false;
    // A note on and off, padding, and a clock tick.
    fake.events
        .push(vec![0x09, 0x90, 60, 100, 0x08, 0x80, 60, 0]);
    fake.events.push(vec![0, 0, 0, 0, 0x0F, 0xF8, 0, 0]);
    let heard = run(&mut host, &mut fake, 400, 20);
    assert_eq!(heard, [0x90, 60, 100, 0x80, 60, 0, 0xF8]);
}

#[test]
fn unplugging_starts_over() {
    let (mut host, mut fake) = (Host::new(), Fake::new(&MIDI_DEVICE));
    run(&mut host, &mut fake, 0, 400);
    fake.plugged = false;
    run(&mut host, &mut fake, 400, 2);
    assert_eq!(host.state(), State::Nothing);
    fake = Fake::new(&MIDI_DEVICE);
    run(&mut host, &mut fake, 500, 400);
    assert!(matches!(host.state(), State::Listening(..)));
}

#[test]
fn what_is_no_midi_device_is_left_alone() {
    let mut drive = MIDI_DEVICE;
    drive[23] = 8; // the second interface is storage
    let (mut host, mut fake) = (Host::new(), Fake::new(&drive));
    run(&mut host, &mut fake, 0, 3_000);
    assert!(matches!(host.state(), State::Unusable(_)));
    assert_eq!(fake.configured, 0);
    // A description that ends in the middle of an entry, or has one of length 0.
    for length in 0..MIDI_DEVICE.len() {
        find_midi(&MIDI_DEVICE[..length]);
    }
    assert_eq!(find_midi(&[9, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]), None);
}

#[test]
fn one_that_never_answers_is_given_up() {
    let mut host = Host::new();
    struct Silent;
    impl Bus for Silent {
        fn connected(&mut self) -> bool {
            true
        }
        fn reset(&mut self, _: bool) {}
        fn start(&mut self, _: &Transaction, _: &[u8]) {}
        fn poll(&mut self, _: &mut [u8; PACKET]) -> Option<Outcome> {
            None
        }
    }
    for now in 0..3_000 {
        host.step(now, &mut Silent, &mut |_| {});
    }
    assert_eq!(host.state(), State::Unusable("it doesn't answer"));
}

#[test]
fn clocks_are_sent_one_event_each() {
    let (mut host, mut fake) = (Host::new(), Fake::new(&MIDI_DEVICE));
    host.send(0xF8); // before it is ready: lost
    run(&mut host, &mut fake, 0, 400);
    host.send(0xFA);
    host.send(0xF8);
    run(&mut host, &mut fake, 400, 10);
    assert_eq!(fake.got, [0x0F, 0xFA, 0, 0, 0x0F, 0xF8, 0, 0]);
}

/// Asking for notes when there are none doesn't lose the clocks that wait meanwhile.
#[test]
fn a_clock_survives_that_nothing_was_played() {
    let (mut host, mut fake) = (Host::new(), Fake::new(&MIDI_DEVICE));
    run(&mut host, &mut fake, 0, 400);
    let mut now = 400;
    while fake.under_way.is_none() {
        host.step(now, &mut fake, &mut |_| ());
        now += 1;
    }
    host.send(0xF8);
    run(&mut host, &mut fake, now, 10);
    assert_eq!(fake.got, [0x0F, 0xF8, 0, 0]);
}
