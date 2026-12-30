//! What we tell the battery charger (BQ25620 or 25622) and read from it. The user allowed
//! exactly this on 2026-12-23 (0x1A as it is now on 2026-12-26), and `firmware/src/charger.rs` can send nothing else.
//! 16 bit registers go low byte first.

/// Register, then value.
pub const ONE_BYTE: [(u8, u8); 6] = [
    (0x19, 0xC1), // peak battery current 12 A, fast charge rate as stock
    (0x16, 0x80), // charging off while we set up, watchdog off
    (0x15, 0x1C), // safety timers on, no charger type detection over USB
    (0x14, 0x07), // termination on, charge again 200 mV below the limit
    (0x17, 0x4F), // as after power on
    (0x1A, 0xBD), // no temperature sensor: there is none, and without this it never charges
];

/// At most 1.5 A from USB. The charger changes this by itself after USB was plugged in, so it
/// is checked again and again (issue #35).
pub const USB_LIMIT: (u8, u16) = (0x06, 0x04B0);

pub const TWO_BYTES: [(u8, u16); 6] = [
    (0x02, 0x00C0), // charge with 240 mA
    (0x04, 0x0CD0), // up to 4.1 V
    USB_LIMIT,
    (0x08, 0x0BE0), // input at least 3.8 V
    (0x0E, 0x0B00), // system at least 3.52 V
    (0x26, 0x0080), // voltage meter on
];

/// Sent once a battery is seen: input at least 4.2 V, then charging on.
pub const INPUT_WITH_BATTERY: (u8, u16) = (0x08, 0x0D20);
pub const CHARGING_ON: (u8, u8) = (0x16, 0xA0);

/// The register for turning off, the only other one that is written. Its low four bits:
/// `SHIP_MODE` asks the charger to disconnect the battery, at once, or with USB power when
/// that goes. All four back to 0 takes the request back (allowed on 2026-12-23, and while
/// plugged in on 2026-12-28, #37).
pub const BATTERY_SWITCH: u8 = 0x18;
pub const SHIP_MODE: u8 = 0b0010;

/// What to write there to ask for ship mode, from what is there.
pub fn ask_ship_mode(old: u8) -> u8 {
    old & 0xF0 | SHIP_MODE
}

/// What to write there to take the request back. None if there is none.
pub fn take_back_ship_mode(old: u8) -> Option<u8> {
    (old & 0b11 != 0).then_some(old & 0xF0)
}

pub const STATUS: u8 = 0x1E;
pub const VOLTAGE: u8 = 0x30;
/// The current into the battery, negative out of it, only read. The meter for it is on with
/// the others.
pub const BATTERY_CURRENT: u8 = 0x2A;
/// Allowed on 2026-12-26, only to read.
pub const USB_VOLTAGE: u8 = 0x2C;

/// Where the two parts that [`Registers`] holds start. 0x20 to 0x22 are left out: they say what
/// happened since they were last read.
pub const SETTINGS_AND_STATUS: u8 = 0x02;
pub const METERS: u8 = 0x23;

#[derive(Default)]
pub struct Registers {
    /// 0x02 to 0x1F.
    pub settings: [u8; 0x1E],
    /// 0x23 to 0x38.
    pub meters: [u8; 0x16],
}

/// Below this there is no battery to charge.
pub const BATTERY_MV: u16 = 1000;

/// The battery's voltage. The meter counts in steps of 1.99 mV from bit 1 up.
pub fn millivolts(raw: u16) -> u16 {
    ((u32::from(raw >> 1 & 0x0FFF) * 199) / 100) as u16
}

/// The battery's current: steps of 4 mA from bit 2 up, two's complement. None for the number
/// that says the current turned round while it was measured.
pub fn milliamps(raw: u16) -> Option<i32> {
    (raw & !3 != 0x8000).then(|| i32::from(raw as i16 >> 2) * 4)
}

/// Is the status register's charge state one of the charging ones?
pub fn charging(status: u8) -> bool {
    status & 0b1_1000 != 0
}

/// Does power come in over USB? From the USB voltage as the meter gives it, with stock's
/// limit, about 4 V. The status register can't tell: without the charger type detection, which
/// is off, its bits for this are sometimes 0 with USB plugged in, seen on the bento.
pub fn powered(usb_voltage: u16) -> bool {
    usb_voltage > 4000
}

/// Voltage and the percentage it stands for. A lithium battery's voltage doesn't fall evenly.
/// The points between the ends are what such batteries usually do, not measured on this one.
/// A full one read 4.074 V at rest on the bento, as we only charge to 4.1 V (issue #39).
const CURVE: [(u32, u32); 8] = [
    (3400, 0),
    (3600, 8),
    (3700, 22),
    (3750, 35),
    (3800, 48),
    (3900, 70),
    (4000, 88),
    (4060, 100),
];

/// A rough percentage for showing, from the voltage. While charging the voltage is pushed up,
/// so it only says 100 once the charger has stopped.
pub fn percent(millivolts: u16, charging: bool) -> u32 {
    let millivolts = u32::from(millivolts);
    let above = CURVE.iter().position(|(at, _)| millivolts < *at);
    let percent = match above {
        Some(0) => 0,
        Some(n) => {
            let ((low, from), (high, to)) = (CURVE[n - 1], CURVE[n]);
            from + (millivolts - low) * (to - from) / (high - low)
        }
        None => 100,
    };
    if charging {
        percent.min(99)
    } else {
        percent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_from_usb() {
        assert!(!powered(0));
        assert!(!powered(4000));
        assert!(powered(5000));
    }

    #[test]
    fn limits_stay_low() {
        let value = |register| TWO_BYTES.iter().find(|(at, _)| *at == register).unwrap().1;
        assert_eq!(value(0x02) >> 6, 3, "3 steps of 80 mA");
        assert_eq!((value(0x04) >> 3) * 10, 4100);
        assert_eq!((value(0x06) >> 4) * 20, 1500);
        assert!(ONE_BYTE.contains(&(0x1A, 0xBD)), "missing sensor counts");
    }

    #[test]
    fn ship_mode_is_asked_for_and_taken_back() {
        assert_eq!(ask_ship_mode(0x54), 0x52);
        assert_eq!(take_back_ship_mode(0x52), Some(0x50));
        // Nothing is written if nothing was asked for.
        assert_eq!(take_back_ship_mode(0x54), None);
        assert_eq!(take_back_ship_mode(0x50), None);
    }

    #[test]
    fn readings() {
        assert_eq!(millivolts(0x0F00), 3820);
        assert_eq!(milliamps(57 << 2), Some(228));
        assert_eq!(milliamps((-160_i16 << 2) as u16), Some(-640));
        assert_eq!(milliamps(0x8000), None);
        assert!(!charging(0) && charging(0b0000_1000) && charging(0b0001_0000));
    }

    #[test]
    fn percentage() {
        let at_rest = |millivolts| percent(millivolts, false);
        assert_eq!((at_rest(3000), at_rest(3400), at_rest(4300)), (0, 0, 100));
        assert_eq!((at_rest(3500), at_rest(3800), at_rest(3950)), (4, 48, 79));
        // As seen full on the bento: at rest, and while still charging.
        assert_eq!((at_rest(4074), percent(4095, true)), (100, 99));
        assert!(
            (3000..4300).all(|mv| at_rest(mv) <= at_rest(mv + 1)),
            "never falls"
        );
    }
}
