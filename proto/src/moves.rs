//! How notes were bent and pressed while they were recorded (#159): one list for the whole
//! project, sorted by pattern and then by where in it.

use crate::project::{Pattern, PATTERNS, STEP, TRACKS};

/// How many movements a project can hold.
pub const MOVES: usize = 4096;
/// The place of the copied pattern's movements, which no pattern has.
pub const COPIED: u8 = u8::MAX;

/// What moved.
pub const BEND: u8 = 0;
pub const PRESSURE: u8 = 1;
pub const SLIDE: u8 = 2;

/// Where a slide is when nothing pushes it either way.
pub const MIDDLE: u8 = 64;

/// What is done to one held note besides holding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Express {
    /// In 256ths of a semitone.
    pub bend: i16,
    /// 0 to 127.
    pub pressure: u8,
    /// 0 to 127, [`MIDDLE`] is neither way.
    pub slide: u8,
}

impl Express {
    pub const STILL: Self = Self {
        bend: 0,
        pressure: 0,
        slide: MIDDLE,
    };

    pub fn value(self, what: u8) -> i16 {
        match what {
            BEND => self.bend,
            PRESSURE => self.pressure.into(),
            _ => self.slide.into(),
        }
    }

    pub fn set(&mut self, what: u8, value: i16) {
        match what {
            BEND => self.bend = value,
            PRESSURE => self.pressure = value.clamp(0, 127) as u8,
            _ => self.slide = value.clamp(0, 127) as u8,
        }
    }
}

/// The pattern of a track, as one number.
pub const fn place(track: usize, pattern: usize) -> u8 {
    (track * PATTERNS + pattern) as u8
}

const _: () = assert!(TRACKS * PATTERNS < COPIED as usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Move {
    /// Ticks from the start of the pattern.
    pub start: u16,
    pub value: i16,
    pub place: u8,
    pub key: u8,
    pub what: u8,
    spare: u8,
}

impl Move {
    const NONE: Self = Self::new(0, 0, 0, 0, 0);

    pub const fn new(place: u8, start: u16, key: u8, what: u8, value: i16) -> Self {
        Self {
            start,
            value,
            place,
            key,
            what,
            spare: 0,
        }
    }

    fn order(&self) -> (u8, u16) {
        (self.place, self.start)
    }
}

#[derive(Debug)]
#[repr(C)]
pub struct Moves {
    count: u16,
    list: [Move; MOVES],
}

impl Moves {
    pub const fn new() -> Self {
        Self {
            count: 0,
            list: [Move::NONE; MOVES],
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    pub fn all(&self) -> &[Move] {
        &self.list[..usize::from(self.count).min(MOVES)]
    }

    /// Where the first one from this tick of this pattern on is.
    fn first(&self, place: u8, start: u32) -> usize {
        self.all()
            .partition_point(|one| (one.place, u32::from(one.start)) < (place, start))
    }

    /// Those of one pattern.
    pub fn of(&self, place: u8) -> &[Move] {
        &self.all()[self.first(place, 0)..self.first(place, u32::MAX)]
    }

    /// Those at one tick of a pattern.
    pub fn at(&self, place: u8, tick: u32) -> &[Move] {
        &self.all()[self.first(place, tick)..self.first(place, tick + 1)]
    }

    /// Put one in, in place of one for the same thing at the same tick. False when full.
    pub fn write(&mut self, new: Move) -> bool {
        let count = self.all().len();
        let mut at = self.first(new.place, new.start.into());
        while at < count && self.list[at].order() == new.order() {
            if (self.list[at].key, self.list[at].what) == (new.key, new.what) {
                self.list[at] = new;
                return true;
            }
            at += 1;
        }
        if count == MOVES {
            return false;
        }
        self.list.copy_within(at..count, at + 1);
        self.list[at] = new;
        self.count += 1;
        true
    }

    /// Take out those that are `gone`.
    pub fn remove(&mut self, mut gone: impl FnMut(&Move) -> bool) {
        let count = self.all().len();
        let mut kept = 0;
        for at in 0..count {
            if !gone(&self.list[at]) {
                self.list[kept] = self.list[at];
                kept += 1;
            }
        }
        self.count = kept as u16;
    }

    /// Take out those of a pattern that no note is under any more.
    pub fn prune(&mut self, place: u8, pattern: &Pattern) {
        self.remove(|one| {
            one.place == place
                && !pattern.notes().iter().any(|note| {
                    let from = u32::from(note.start.saturating_sub(STEP as u16));
                    let to = u32::from(note.start) + u32::from(note.length) + STEP;
                    note.key == one.key && (from..to).contains(&u32::from(one.start))
                })
        });
    }

    /// Put copies of one pattern's movements in place of another's.
    pub fn copy(&mut self, from: u8, to: u8) {
        self.remove(|one| one.place == to);
        // Read again each time: what is put in may shift them.
        let mut n = 0;
        while let Some(&one) = self.of(from).get(n) {
            self.write(Move { place: to, ..one });
            n += 1;
        }
    }
}

impl Default for Moves {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_stay_in_order_and_one_replaces_another_at_its_tick() {
        let mut moves = Moves::new();
        for (place, start, value) in [(1, 30, 1), (0, 40, 2), (1, 10, 3), (1, 30, 4)] {
            assert!(moves.write(Move::new(place, start, 60, BEND, value)));
        }
        assert_eq!(moves.all().len(), 3);
        let of: Vec<(u16, i16)> = moves
            .of(1)
            .iter()
            .map(|one| (one.start, one.value))
            .collect();
        assert_eq!(of, [(10, 3), (30, 4)]);
        assert_eq!(moves.at(1, 30)[0].value, 4);
        assert!(moves.at(1, 29).is_empty());
        moves.copy(1, 5);
        assert_eq!(
            moves.of(5),
            moves
                .of(1)
                .iter()
                .map(|&one| Move { place: 5, ..one })
                .collect::<Vec<_>>()
        );
        moves.copy(1, 0);
        assert_eq!(moves.of(0).len(), 2);
        moves.remove(|one| one.place == 1);
        assert_eq!(moves.all().len(), 4);
    }
}
