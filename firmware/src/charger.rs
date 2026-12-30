//! The battery charger. What goes to it is in `shokado_proto::charger`, and nothing else:
//! the user allowed exactly that on 2026-12-23, and the request for power off and taking it
//! back on 2026-12-28.

use shokado_proto::charger::*;
pub use shokado_proto::gauge::Battery;

use crate::clock::Millis;
use crate::i2c::Charger;

/// Stock's way of setting up, with charging off until a battery is seen.
pub fn set_up(time: &mut Millis) -> Result<(), &'static str> {
    // Whatever woke us, unplugging must not cut the power now.
    stay_connected(time)?;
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
    battery: Battery,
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
                self.battery.millivolts = millivolts(u16::from_le_bytes(voltage));
            }
            2 if !*on && self.battery.millivolts >= BATTERY_MV => {
                let (register, value) = INPUT_WITH_BATTERY;
                let [low, high] = value.to_le_bytes();
                charger.write(time, &[register, low, high])?;
                let (register, value) = CHARGING_ON;
                charger.write(time, &[register, value])?;
                *on = true;
            }
            2 => {}
            3 => {
                let mut current = [0; 2];
                charger.read(time, BATTERY_CURRENT, &mut current)?;
                self.battery.milliamps = milliamps(u16::from_le_bytes(current));
            }
            4 => {
                let mut voltage = [0; 2];
                charger.read(time, USB_VOLTAGE, &mut voltage)?;
                self.battery.powered = powered(u16::from_le_bytes(voltage));
            }
            _ => {
                let mut status = [0];
                charger.read(time, STATUS, &mut status)?;
                self.battery.charging = charging(status[0]);
                return Ok(Some(self.battery));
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
    let charger = Charger::open(time)?;
    let mut old = [0];
    charger.read(time, BATTERY_SWITCH, &mut old)?;
    charger.write(time, &[BATTERY_SWITCH, ask_ship_mode(old[0])])
}

/// Take that request back, if it is still waiting for USB power to go. Before anything that
/// starts the bento again.
pub fn stay_connected(time: &mut Millis) -> Result<(), &'static str> {
    let charger = Charger::open(time)?;
    let mut old = [0];
    charger.read(time, BATTERY_SWITCH, &mut old)?;
    match take_back_ship_mode(old[0]) {
        Some(value) => charger.write(time, &[BATTERY_SWITCH, value]),
        None => Ok(()),
    }
}
