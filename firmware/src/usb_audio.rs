//! The bento as a sound card for the computer (#76), next to the serial port: USB Audio
//! Class 2, only from the bento to the computer. `proto/src/usb_audio.rs` has the sums.
//!
//! A packet is due every half millisecond, and the main loop can be away for longer than
//! that. So a timer's interrupt, our only one, hands them over. It touches nothing but the
//! timer, the registers and buffer of its own endpoint, and reads the sound's ring.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use shokado_proto::usb_audio::{self as sums, MOMENT_WORDS, MOST, PACKET_BYTES};
use usb_device::class_prelude::*;
use usb_device::control::{Recipient, RequestType};
use usb_device::endpoint::{IsochronousSynchronizationType, IsochronousUsageType};

use crate::mmio::*;
use crate::sound;

const AUDIO: u8 = 1;
const CONTROL: u8 = 1;
const STREAMING: u8 = 2;
const VERSION_2: u8 = 0x20;
const CS_INTERFACE: u8 = 0x24;
const CS_ENDPOINT: u8 = 0x25;
/// The clock, where the sound comes from, and the way to the computer.
const CLOCK: u8 = 1;
const SOURCE: u8 = 2;
const SINK: u8 = 3;
const CURRENT: u8 = 1;
const RANGE: u8 = 2;
const FREQUENCY: u8 = 1;
const CLOCK_VALID: u8 = 2;
const RATE: u32 = shokado_proto::beeps::RATE;

const TIM6: u32 = 0x4000_1000;
const TIMER_CLOCK: u32 = 1 << 4;
/// Its interrupt, number 54.
const NVIC_ENABLE_1: u32 = 0xE000_E104;
const INTERRUPT: u32 = 1 << (54 - 32);
const NVIC_DISABLE: u32 = 0xE000_E180;
const NVIC_FORGET: u32 = 0xE000_E280;
const ICSR: u32 = 0xE000_ED04;
/// 125 us at the timer's 240 MHz.
const TICK: u32 = 30_000;
/// A packet not taken after this many ticks, 1 ms, was armed for the wrong half frame.
const PATIENCE: u32 = 8;

const GRSTCTL: u32 = USB1_OTG_HS + 0x10;
const FLUSH: u32 = 1 << 5;
const ENABLED: u32 = 1 << 31;
const STOP: u32 = 1 << 30;
const ODD: u32 = 1 << 29;
const EVEN: u32 = 1 << 28;
const REFUSE: u32 = 1 << 27;
const ACCEPT: u32 = 1 << 26;
const IN_USE: u32 = 1 << 15;

/// The endpoint's number, whether the computer is listening, and [`sums::gain`].
static ENDPOINT: AtomicU32 = AtomicU32::new(0);
static LISTENING: AtomicBool = AtomicBool::new(false);
static GAIN: AtomicU32 = AtomicU32::new(256);
/// The interrupt's own: the next moment to send, the half frame it is armed for, and how
/// long a packet has been waiting.
static SENT: AtomicU32 = AtomicU32::new(0);
static FOR_ODD: AtomicBool = AtomicBool::new(false);
static WAITED: AtomicU32 = AtomicU32::new(0);
/// For `info`: packets, and how often it lost touch with the audio chip.
static PACKETS: AtomicU32 = AtomicU32::new(0);
static LOST: AtomicU32 = AtomicU32::new(0);

pub struct Audio<'a, B: UsbBus> {
    control: InterfaceNumber,
    stream: InterfaceNumber,
    endpoint: EndpointIn<'a, B>,
    listening: bool,
}

impl<'a, B: UsbBus> Audio<'a, B> {
    pub fn new(bus: &'a UsbBusAllocator<B>) -> Self {
        let (control, stream) = (bus.interface(), bus.interface());
        // Every 4 microframes, on our own clock.
        let endpoint = bus.isochronous(
            IsochronousSynchronizationType::Asynchronous,
            IsochronousUsageType::Data,
            PACKET_BYTES,
            3,
        );
        ENDPOINT.store(endpoint.address().index() as u32, Ordering::Relaxed);
        Self {
            control,
            stream,
            endpoint,
            listening: false,
        }
    }

    fn listen(&mut self, listening: bool) {
        self.listening = listening;
        LISTENING.store(listening, Ordering::Relaxed);
    }

    /// The clock's answer to a question, if it is one of ours.
    fn clock(&self, request: &usb_device::control::Request) -> Option<([u8; 14], usize)> {
        let [_, selector] = request.value.to_le_bytes();
        let [_, entity] = request.index.to_le_bytes();
        if entity != CLOCK {
            return None;
        }
        let mut answer = [0; 14];
        let rate = RATE.to_le_bytes();
        let len = match (request.request, selector) {
            (CURRENT, FREQUENCY) => {
                answer[..4].copy_from_slice(&rate);
                4
            }
            (CURRENT, CLOCK_VALID) => {
                answer[0] = 1;
                1
            }
            (RANGE, FREQUENCY) => {
                // One range, from our rate to our rate in steps of 0.
                answer[0] = 1;
                answer[2..6].copy_from_slice(&rate);
                answer[6..10].copy_from_slice(&rate);
                14
            }
            _ => return None,
        };
        Some((answer, len))
    }
}

impl<B: UsbBus> UsbClass<B> for Audio<'_, B> {
    fn get_configuration_descriptors(
        &self,
        writer: &mut DescriptorWriter,
    ) -> usb_device::Result<()> {
        let rate_fixed = 0b01;
        let channels = sound::CHANNELS as u8;
        writer.iad(self.control, 2, AUDIO, 0, VERSION_2, None)?;
        writer.interface(self.control, AUDIO, CONTROL, VERSION_2)?;
        // Version 2.00, "other" kind of thing, 46 bytes of these in all.
        writer.write(CS_INTERFACE, &[1, 0x00, 0x02, 0xFF, 46, 0, 0])?;
        // The clock: inside, fixed, its frequency can be read.
        writer.write(CS_INTERFACE, &[0x0A, CLOCK, 1, rate_fixed, 0, 0])?;
        // Where the sound comes from: a line connector with our channels, none with a place.
        writer.write(
            CS_INTERFACE,
            &[
                2, SOURCE, 0x03, 0x06, 0, CLOCK, channels, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
        )?;
        // Where it goes: the computer.
        writer.write(
            CS_INTERFACE,
            &[3, SINK, 0x01, 0x01, 0, SOURCE, CLOCK, 0, 0, 0],
        )?;
        // Setting 0 sends nothing, setting 1 the sound.
        writer.interface(self.stream, AUDIO, STREAMING, VERSION_2)?;
        writer.interface_alt(self.stream, 1, AUDIO, STREAMING, VERSION_2, None)?;
        writer.write(
            CS_INTERFACE,
            &[1, SINK, 0, 1, 1, 0, 0, 0, channels, 0, 0, 0, 0, 0],
        )?;
        // PCM: 3 bytes a sample, all 24 bits.
        writer.write(CS_INTERFACE, &[2, 1, 3, 24])?;
        writer.endpoint(&self.endpoint)?;
        writer.write(CS_ENDPOINT, &[1, 0, 0, 0, 0, 0])
    }

    fn reset(&mut self) {
        self.listen(false);
    }

    fn get_alt_setting(&mut self, interface: InterfaceNumber) -> Option<u8> {
        (interface == self.stream).then_some(u8::from(self.listening))
    }

    fn set_alt_setting(&mut self, interface: InterfaceNumber, alternative: u8) -> bool {
        let ours = interface == self.stream && alternative <= 1;
        if ours {
            self.listen(alternative == 1);
        }
        ours
    }

    fn control_in(&mut self, transfer: ControlIn<B>) {
        let request = *transfer.request();
        let [interface, _] = request.index.to_le_bytes();
        if request.request_type != RequestType::Class
            || request.recipient != Recipient::Interface
            || interface != u8::from(self.control)
        {
            return;
        }
        match self.clock(&request) {
            Some((answer, len)) => {
                let len = len.min(usize::from(request.length));
                transfer.accept_with(&answer[..len]).ok();
            }
            None => {
                transfer.reject().ok();
            }
        }
    }
}

/// How loud the audio chip's samples are, so the computer gets them at full level.
pub fn set_loudness(percent: u32) {
    GAIN.store(sums::gain(percent), Ordering::Relaxed);
}

/// Packets sent, and how often it lost touch with the sound.
pub fn counts() -> (u32, u32) {
    (
        PACKETS.load(Ordering::Relaxed),
        LOST.load(Ordering::Relaxed),
    )
}

/// Start the timer and let its interrupt in. Once, at full speed, before serving USB.
pub fn start() {
    modify(RCC_APB1LENR, 0, TIMER_CLOCK);
    read(RCC_APB1LENR);
    write(TIM6 + 0x2C, TICK - 1); // ARR
    write(TIM6 + 0x0C, 1); // interrupt when it wraps
    write(TIM6, 1);
    // Whoever ran before us may have left some on, and theirs would end up in `fault`.
    for word in 0..8 {
        write(NVIC_DISABLE + word * 4, u32::MAX);
        write(NVIC_FORGET + word * 4, u32::MAX);
    }
    write(ICSR, 1 << 27 | 1 << 25); // no PendSV or SysTick waiting
    write(NVIC_ENABLE_1, INTERRUPT);
    // Safe: the only interrupt that can arrive now is the one above.
    unsafe { cortex_m::interrupt::enable() };
}

/// No more interrupts, before another build takes over.
pub fn stop() {
    cortex_m::interrupt::disable();
    LISTENING.store(false, Ordering::Relaxed);
}

/// Every 125 us: see that a packet is waiting for the computer.
#[no_mangle]
extern "C" fn usb_audio_tick() {
    write(TIM6 + 0x10, 0); // seen
    let number = ENDPOINT.load(Ordering::Relaxed);
    let control = USB1_OTG_HS + 0x900 + number * 0x20;
    let state = read(control);
    if state & IN_USE == 0 {
        return;
    }
    if !LISTENING.load(Ordering::Relaxed) {
        if state & ENABLED != 0 {
            write(control, state | STOP | REFUSE);
        }
        return;
    }
    if state & ENABLED != 0 {
        let waited = WAITED.load(Ordering::Relaxed) + 1;
        WAITED.store(waited, Ordering::Relaxed);
        if waited > PATIENCE {
            let odd = !FOR_ODD.load(Ordering::Relaxed);
            FOR_ODD.store(odd, Ordering::Relaxed);
            WAITED.store(0, Ordering::Relaxed);
            write(control, state | if odd { ODD } else { EVEN });
        }
        return;
    }
    send(number, control);
}

fn send(number: u32, control: u32) {
    let (from, count) = match sound::playing_at() {
        Some(at) => {
            let sent = SENT.load(Ordering::Relaxed) as usize;
            let (from, count) = sums::next(sent, at, sound::RING);
            if from != sent {
                LOST.fetch_add(1, Ordering::Relaxed);
            }
            SENT.store(((from + count) % sound::RING) as u32, Ordering::Relaxed);
            (Some(from), count)
        }
        // No sound runs: silence, at about our rate.
        None => (None, MOST - 4),
    };
    let bytes = (count * MOMENT_WORDS * 4) as u32;
    // Room in the endpoint's buffer, in words. A packet that was never taken, when the
    // computer stopped listening, is still in it: throw that away.
    if read(control + 0x18) & 0xFFFF < bytes / 4 {
        write(GRSTCTL, number << 6 | FLUSH);
        return;
    }
    write(control + 0x10, 1 << 29 | 1 << 19 | bytes); // one packet
    let parity = if FOR_ODD.load(Ordering::Relaxed) {
        ODD
    } else {
        EVEN
    };
    write(control, read(control) | ACCEPT | ENABLED | parity);
    let buffer = USB1_OTG_HS + 0x1000 * (number + 1);
    let gain = GAIN.load(Ordering::Relaxed);
    for n in 0..count {
        let moment = from.map_or([0; sound::CHANNELS], |from| sound::moment(from + n));
        for word in sums::pack(&moment, gain) {
            write(buffer, word);
        }
    }
    WAITED.store(0, Ordering::Relaxed);
    PACKETS.fetch_add(1, Ordering::Relaxed);
}
