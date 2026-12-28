//! The battery charger. What goes to it is in `shokado_proto::charger`, plus the one for
//! power off, and nothing else: the user allowed exactly that on 2026-12-23.

use shokado_proto::charger::*;

use crate::clock::Millis;
use crate::i2c::Charger;

#[derive(Clone, Copy, Default)]
pub struct Battery {
    pub millivolts: u16,
    pub charging: bool,
}

/// Stock's way of setting up, with charging off until a battery is seen.
pub fn set_up(time: &mut Millis) -> Result<(), &'static str> {
    let charger = Charger::open(time)?;
    for (register, value) in ONE_BYTE {
        charger.write(time, &[register, value])?;
    }
    for (register, value) in TWO_BYTES {
        let [low, high] = value.to_le_bytes();
        charger.write(time, &[register, low, high])?;
    }
    Ok(())
}

/// How the battery is doing. Turns charging on once there is one, which `on` remembers, and
/// puts the limit for USB back if the charger changed it.
pub fn look(time: &mut Millis, on: &mut bool) -> Result<Battery, &'static str> {
    let charger = Charger::open(time)?;
    let mut look = Look::default();
    loop {
        if let Some(battery) = look.step(&charger, time, on)? {
            return Ok(battery);
        }
    }
}

/// The same in steps of about half a millisecond, for while there is sound to fill.
#[derive(Default)]
pub struct Look {
    steps_done: u8,
    millivolts: u16,
}

impl Look {
    pub fn next(
        &mut self,
        time: &mut Millis,
        on: &mut bool,
    ) -> Result<Option<Battery>, &'static str> {
        self.step(&Charger::open_again(), time, on)
    }

    fn step(
        &mut self,
        charger: &Charger,
        time: &mut Millis,
        on: &mut bool,
    ) -> Result<Option<Battery>, &'static str> {
        let step = self.steps_done;
        self.steps_done += 1;
        match step {
            0 => {
                let (register, value) = USB_LIMIT;
                let mut limit = [0; 2];
                charger.read(time, register, &mut limit)?;
                if u16::from_le_bytes(limit) != value {
                    let [low, high] = value.to_le_bytes();
                    charger.write(time, &[register, low, high])?;
                }
            }
            1 => {
                let mut voltage = [0; 2];
                charger.read(time, VOLTAGE, &mut voltage)?;
                self.millivolts = millivolts(u16::from_le_bytes(voltage));
            }
            2 if !*on && self.millivolts >= BATTERY_MV => {
                let (register, value) = INPUT_WITH_BATTERY;
                let [low, high] = value.to_le_bytes();
                charger.write(time, &[register, low, high])?;
                let (register, value) = CHARGING_ON;
                charger.write(time, &[register, value])?;
                *on = true;
            }
            2 => {}
            _ => {
                let mut status = [0];
                charger.read(time, STATUS, &mut status)?;
                return Ok(Some(Battery {
                    millivolts: self.millivolts,
                    charging: charging(status[0]),
                }));
            }
        }
        Ok(None)
    }
}

/// Is power coming in over USB? None if the charger doesn't answer.
pub fn usb_power(time: &mut Millis) -> Option<bool> {
    let charger = Charger::open(time).ok()?;
    let mut voltage = [0; 2];
    charger.read(time, USB_VOLTAGE, &mut voltage).ok()?;
    Some(powered(u16::from_le_bytes(voltage)))
}

/// The charger's registers as they are, to find out what differs between two moments (issue
/// #35). Reading them was allowed on 2026-12-26. Leaves out the ones that reading clears.
pub fn registers(time: &mut Millis) -> Result<Registers, &'static str> {
    let charger = Charger::open(time)?;
    let mut all = Registers::default();
    charger.read(time, SETTINGS_AND_STATUS, &mut all.settings)?;
    charger.read(time, METERS, &mut all.meters)?;
    Ok(all)
}

/// Turn the bento off: the charger's ship mode, as stock does it. Reads register 0x18 and
/// writes it back with only the low four bits changed. With USB power it happens once USB
/// is unplugged.
pub fn disconnect_battery(time: &mut Millis) -> Result<(), &'static str> {
    const REGISTER: u8 = 0x18;
    const SHIP_MODE: u8 = 0b0010;
    let charger = Charger::open(time)?;
    let mut old = [0];
    charger.read(time, REGISTER, &mut old)?;
    charger.write(time, &[REGISTER, old[0] & 0xF0 | SHIP_MODE])
}
