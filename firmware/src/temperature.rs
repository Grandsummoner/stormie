//! The chip's own temperature sensor, read through its third converter (ADC3). Only that
//! converter's registers are written.

use shokado_proto::temperature::{celsius, Factory};

use crate::mmio::*;

const ADC3: u32 = 0x5802_6000;
const ISR: u32 = ADC3;
const CR: u32 = ADC3 + 0x08;
const SMPR2: u32 = ADC3 + 0x18;
const PCSEL: u32 = ADC3 + 0x1C;
const SQR1: u32 = ADC3 + 0x30;
const DR: u32 = ADC3 + 0x40;
const CCR: u32 = ADC3 + 0x308;

const ADC3_CLOCK: u32 = 1 << 24;
/// A quarter of the bus clock, with the sensor and the fixed voltage connected.
const COMMON: u32 = 0b11 << 16 | 1 << 22 | 1 << 23;
const ENABLE: u32 = 1;
const START: u32 = 1 << 2;
/// For the fastest clock that it takes.
const BOOST: u32 = 0b11 << 8;
const REGULATOR: u32 = 1 << 28;
const CALIBRATE: u32 = 1 << 31;
const READY: u32 = 1;
const DONE: u32 = 1 << 2;
const REGULATOR_READY: u32 = 1 << 12;

const SENSOR: u32 = 18;
const FIXED_VOLTAGE: u32 = 19;

/// The factory's readings, in the chip's system memory.
const COLD: *const u16 = 0x1FF1_E820 as *const u16;
const HOT: *const u16 = 0x1FF1_E840 as *const u16;
const REFERENCE: *const u16 = 0x1FF1_E860 as *const u16;

/// How often a flag is looked at before giving up: far longer than any of them takes.
const PATIENCE: u32 = 100_000;

fn wait(register: u32, bits: u32, want: u32) -> Option<()> {
    (0..PATIENCE)
        .any(|_| read(register) & bits == want)
        .then_some(())
}

fn start() -> Option<()> {
    modify(RCC_AHB4ENR, 0, ADC3_CLOCK);
    read(RCC_AHB4ENR);
    if read(CR) & ENABLE != 0 {
        return Some(());
    }
    write(CCR, COMMON);
    // This also takes it out of its deep sleep.
    write(CR, REGULATOR);
    wait(ISR, REGULATOR_READY, REGULATOR_READY)?;
    write(CR, REGULATOR | BOOST);
    write(CR, REGULATOR | BOOST | CALIBRATE);
    wait(CR, CALIBRATE, 0)?;
    // The longest sampling for both, as the sensor is slow.
    write(
        SMPR2,
        0b111 << (3 * (SENSOR - 10)) | 0b111 << (3 * (FIXED_VOLTAGE - 10)),
    );
    write(PCSEL, 1 << SENSOR | 1 << FIXED_VOLTAGE);
    write(ISR, READY);
    write(CR, REGULATOR | BOOST | ENABLE);
    wait(ISR, READY, READY)
}

fn convert(channel: u32) -> Option<u16> {
    write(SQR1, channel << 6);
    write(ISR, DONE);
    write(CR, REGULATOR | BOOST | START);
    wait(ISR, DONE, DONE)?;
    Some(read(DR) as u16)
}

/// Degrees Celsius, or None if the converter doesn't answer. Takes about 60 us.
pub fn read_celsius() -> Option<i32> {
    start()?;
    let sensor = convert(SENSOR)?;
    let fixed = convert(FIXED_VOLTAGE)?;
    // Safe: these are readable words of the chip's system memory.
    let factory = unsafe {
        Factory {
            cold: COLD.read_volatile(),
            hot: HOT.read_volatile(),
            reference: REFERENCE.read_volatile(),
        }
    };
    celsius(sensor, fixed, factory)
}
