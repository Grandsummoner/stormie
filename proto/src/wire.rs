//! The sends on the second chip (#79). The sound goes there and back in slots of eight
//! channels a moment, as the bits of the numbers, and the settings go over the link.

use crate::sends::{Returns, Settings};

/// Moments that the second chip runs at once.
pub const PIECE: usize = 8;
/// Channels of one moment, on both ways.
pub const CHANNELS: usize = 8;
/// What the way there arrives by, in channels (measured on the bento, 2026-12-31).
pub const SHIFT: usize = 1;
/// In the channel after what comes back, while the second chip runs the sends. No number of
/// sound has these bits.
pub const MARK: u32 = 0x5346_7FC0;
/// Where [`MARK`] is.
pub const MARK_CHANNEL: usize = 4;

/// What the second chip does with a piece.
#[derive(Debug, Clone, Copy)]
pub struct Far {
    returns: Returns<PIECE>,
    settings: Option<Settings>,
}

impl Far {
    pub const NONE: Self = Self {
        returns: Returns::NONE,
        settings: None,
    };

    pub fn set(&mut self, settings: Settings) {
        self.settings = Some(settings);
    }

    /// What comes back for a piece. None until the settings have come.
    pub fn run(
        &mut self,
        sent: &[[f32; 4]; PIECE],
        line: &mut [i16],
        room: &mut [f32],
    ) -> Option<[[f32; 4]; PIECE]> {
        let settings = self.settings?;
        self.returns.receive(sent);
        Some(self.returns.run(&settings, Some(line), Some(room)))
    }
}

/// The main chip's end of the way, for blocks of `N` moments: what goes with the block that
/// is heard now, and what has come back meanwhile for the next one.
#[derive(Debug, Clone, Copy)]
pub struct Wire<const N: usize> {
    sent: [[f32; 4]; N],
    back: [[f32; 4]; N],
    came: bool,
    /// The last block was mixed with what came back.
    pub used: bool,
}

impl<const N: usize> Wire<N> {
    pub const NONE: Self = Self {
        sent: [[0.0; 4]; N],
        back: [[0.0; 4]; N],
        came: false,
        used: false,
    };

    /// One moment of the block: keep what came back, and give what goes.
    pub fn pass(&mut self, at: usize, back: Option<[f32; 4]>) -> [f32; 4] {
        let at = at.min(N - 1);
        if let Some(back) = back {
            (self.back[at], self.came) = (back, true);
        }
        self.sent[at]
    }

    /// At the start of a block: what came back during the last one, if anything did. A
    /// block that isn't passed along, as when a take is made without sound, has nothing.
    pub fn take(&mut self) -> Option<[[f32; 4]; N]> {
        self.used = core::mem::take(&mut self.came);
        if !self.used {
            self.sent = [[0.0; 4]; N];
        }
        let back = core::mem::replace(&mut self.back, [[0.0; 4]; N]);
        self.used.then_some(back)
    }

    /// The block's sends.
    pub fn send(&mut self, sent: [[f32; 4]; N]) {
        self.sent = sent;
    }
}

/// A number that arrived, unless it can't be sound.
pub fn number(word: u32) -> f32 {
    let number = f32::from_bits(word);
    if number > -64.0 && number < 64.0 {
        number
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use crate::{effects, reverb};

    #[test]
    fn the_far_chip_gives_what_this_one_would() {
        let mut project: std::boxed::Box<Project> =
            unsafe { std::boxed::Box::new_zeroed().assume_init() };
        project.clear();
        project.sends.reverb[0] = 100;
        project.sends.delay[0] = 100;
        let settings = Settings::of(&project);
        let memory = || {
            (
                std::vec![0i16; effects::MEMORY / effects::DELAY_LINES],
                std::vec![0f32; reverb::MEMORY],
            )
        };
        let (mut line, mut room) = memory();
        let (mut far_line, mut far_room) = memory();
        let (mut near, mut here) = (Returns::<PIECE>::NONE, Returns::<PIECE>::NONE);
        let mut far = Far::NONE;
        assert!(far
            .run(&[[0.0; 4]; PIECE], &mut far_line, &mut far_room)
            .is_none());
        far.set(settings);
        let mut loudest = 0.0f32;
        for piece in 0..8000 {
            let sound = [[if piece < 100 { 0.5 } else { 0.0 }; 2]; PIECE];
            near.take(0, [100, 100], &sound);
            here.take(0, [100, 100], &sound);
            let sent = here.hand_over();
            let back = far.run(&sent, &mut far_line, &mut far_room).unwrap();
            assert_eq!(back, near.run(&settings, Some(&mut line), Some(&mut room)));
            loudest = back
                .iter()
                .flatten()
                .fold(loudest, |so_far, x| so_far.max(x.abs()));
        }
        assert!(loudest > 0.1);
    }

    #[test]
    fn a_block_goes_far_only_after_something_came_back() {
        let mut wire = Wire::<4>::NONE;
        assert_eq!(wire.take(), None);
        wire.send([[1.0; 4]; 4]);
        assert_eq!(wire.pass(2, Some([0.5; 4])), [1.0; 4]);
        assert_eq!(wire.take().unwrap()[2], [0.5; 4]);
        assert!(wire.used);
        assert_eq!(wire.pass(2, None), [1.0; 4]);
        assert_eq!(wire.take(), None);
        assert_eq!(wire.pass(2, None), [0.0; 4]);
    }

    #[test]
    fn only_numbers_of_sound_are_taken() {
        assert_eq!(number(0.5f32.to_bits()), 0.5);
        assert_eq!(number(MARK), 0.0);
        assert_eq!(number(0xFFFF_FFFF), 0.0);
    }
}
