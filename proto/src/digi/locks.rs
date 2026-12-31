//! Parameter locks: a value that holds for one step only. They live in their [`Pattern`],
//! so undo and saving take them along. All zeros is none.
//!
//! [`Pattern`]: crate::project::Pattern

use crate::project::Slot;

/// Locks of one track in one pattern.
pub const LOCKS: usize = 56;
/// The settings that can be locked, one for each knob.
pub const PARAMS: usize = 13;
pub const NAMES: [&str; PARAMS] = [
    "Tune", "Start", "Freq", "Reso", "Attack", "Decay", "Volume", "Pan", "Sustain", "Release",
    "End", "Play", "Type",
];
pub const PITCH: usize = 0;
pub const START: usize = 1;
pub const CUTOFF: usize = 2;
pub const RESONANCE: usize = 3;
pub const ATTACK: usize = 4;
pub const DECAY: usize = 5;
pub const VOLUME: usize = 6;
pub const PAN: usize = 7;
pub const SUSTAIN: usize = 8;
pub const RELEASE: usize = 9;
pub const END: usize = 10;
pub const MODE: usize = 11;
pub const FILTER: usize = 12;
/// Moments of the sample that one step of Start stands for.
const START_UNIT: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Lock {
    pub step: u8,
    /// Which sound of a kit, by its key. 0 is every note of the step.
    pub key: u8,
    pub param: u8,
    spare: u8,
    pub value: i16,
}

/// The value of one setting of a sound, as a lock holds it.
pub fn read(slot: &Slot, param: usize) -> i16 {
    let most = i16::MAX as u32;
    match param {
        PITCH => slot.tune,
        START => (slot.start / START_UNIT).min(most) as i16,
        CUTOFF => i16::from(slot.cutoff),
        RESONANCE => i16::from(slot.resonance),
        ATTACK => slot.attack.min(i16::MAX as u16) as i16,
        DECAY => slot.decay.min(i16::MAX as u16) as i16,
        VOLUME => i16::from(slot.volume),
        PAN => i16::from(slot.pan),
        SUSTAIN => i16::from(slot.sustain),
        RELEASE => slot.release.min(i16::MAX as u16) as i16,
        END => (slot.end / START_UNIT).min(most) as i16,
        MODE => i16::from(slot.mode),
        FILTER => i16::from(slot.filter),
        _ => 0,
    }
}

pub fn write(slot: &mut Slot, param: usize, value: i16) {
    let up_to = |most: i16| value.clamp(0, most);
    match param {
        PITCH => slot.tune = value.clamp(-2400, 2400),
        START => slot.start = u32::from(up_to(i16::MAX) as u16) * START_UNIT,
        CUTOFF => slot.cutoff = up_to(100) as u8,
        RESONANCE => slot.resonance = up_to(100) as u8,
        ATTACK => slot.attack = up_to(5000) as u16,
        DECAY => slot.decay = up_to(10_000) as u16,
        VOLUME => slot.volume = up_to(200) as u8,
        PAN => slot.pan = value.clamp(-100, 100) as i8,
        SUSTAIN => slot.sustain = up_to(100) as u8,
        RELEASE => slot.release = up_to(10_000) as u16,
        END => slot.end = u32::from(up_to(i16::MAX) as u16) * START_UNIT,
        MODE => slot.mode = up_to(i16::from(crate::project::LOOP)) as u8,
        FILTER => slot.filter = up_to(i16::from(crate::project::BAND_PASS)) as u8,
        _ => {}
    }
    // A cutoff or resonance without a filter would not be heard.
    if matches!(param, CUTOFF | RESONANCE) && slot.filter == crate::project::NO_FILTER {
        slot.filter = crate::project::LOW_PASS;
    }
}

/// What one step of a knob changes.
pub const fn nudge(param: usize) -> i16 {
    match param {
        PITCH => 100,
        ATTACK => 5,
        DECAY | RELEASE => 25,
        START | END => 2,
        _ => 1,
    }
}

/// The locks of one note, as a voice keeps them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Locked {
    which: u16,
    values: [i16; PARAMS],
}

impl Locked {
    pub const NONE: Self = Self {
        which: 0,
        values: [0; PARAMS],
    };

    pub fn apply(&self, mut slot: Slot) -> Slot {
        for (param, value) in self.values.iter().enumerate() {
            if self.which >> param & 1 != 0 {
                write(&mut slot, param, *value);
            }
        }
        slot
    }
}

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct Locks {
    count: u16,
    items: [Lock; LOCKS],
}

impl Locks {
    pub const EMPTY: Self = Self {
        count: 0,
        items: [Lock {
            step: 0,
            key: 0,
            param: 0,
            spare: 0,
            value: 0,
        }; LOCKS],
    };

    pub fn all(&self) -> &[Lock] {
        &self.items[..usize::from(self.count).min(LOCKS)]
    }

    pub fn get(&self, step: u8, key: u8, param: u8) -> Option<i16> {
        let same = |lock: &&Lock| lock.step == step && lock.key == key && lock.param == param;
        self.all().iter().find(same).map(|lock| lock.value)
    }

    /// False when there is no room for another lock.
    pub fn set(&mut self, step: u8, key: u8, param: u8, value: i16) -> bool {
        let count = self.all().len();
        let same = |lock: &&mut Lock| lock.step == step && lock.key == key && lock.param == param;
        if let Some(lock) = self.items[..count].iter_mut().find(same) {
            lock.value = value;
        } else if let Some(free) = self.items.get_mut(count) {
            *free = Lock {
                step,
                key,
                param,
                spare: 0,
                value,
            };
            self.count += 1;
        } else {
            return false;
        }
        true
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Remove the locks of a step, for one sound or with key 0 for all of them.
    pub fn clear_step(&mut self, step: u8, key: u8) {
        let mut kept = 0;
        for n in 0..self.all().len() {
            let lock = self.items[n];
            if lock.step != step || (key != 0 && lock.key != key) {
                self.items[kept] = lock;
                kept += 1;
            }
        }
        self.count = kept as u16;
    }

    /// What a note of this key on this step plays with.
    pub fn of_note(&self, step: u8, key: u8) -> Locked {
        let mut locked = Locked::default();
        let mine = |lock: &&Lock| lock.step == step && (lock.key == 0 || lock.key == key);
        for lock in self.all().iter().filter(mine) {
            let param = usize::from(lock.param) % PARAMS;
            locked.which |= 1 << param;
            locked.values[param] = lock.value;
        }
        locked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_changes_only_its_step_and_sound() {
        let mut locks = Locks::EMPTY;
        assert!(locks.set(4, 36, PITCH as u8, 700));
        assert_eq!(locks.of_note(4, 36).apply(Slot::EMPTY).tune, 700);
        assert_eq!(locks.of_note(5, 36).apply(Slot::EMPTY), Slot::EMPTY);
        assert_eq!(locks.of_note(4, 37).apply(Slot::EMPTY), Slot::EMPTY);
    }

    #[test]
    fn setting_again_replaces_and_full_refuses() {
        let mut locks = Locks::EMPTY;
        for step in 0..LOCKS as u8 {
            assert!(locks.set(step, 0, PAN as u8, 1));
        }
        assert!(locks.set(0, 0, PAN as u8, 2));
        assert!(!locks.set(0, 0, VOLUME as u8, 1));
        locks.clear_step(0, 0);
        assert_eq!(locks.all().len(), LOCKS - 1);
    }
}
