//! Turns a mix down while it is too loud, so that many notes at once don't distort.

/// From here on it is turned down. Full scale is 1.
pub const LOUDEST: f32 = 0.8;
/// How much of the way back up it goes with each block, which are 1500 a second: most of it
/// in a fifth of a second, slower than any note swings.
const UP: f32 = 1.0 / 300.0;

#[derive(Debug, Clone, Copy)]
pub struct Limiter {
    /// At the start of the block, and at its end.
    from: f32,
    to: f32,
}

impl Limiter {
    pub const OPEN: Self = Self { from: 1.0, to: 1.0 };

    /// The next block, whose loudest moment is this. It is known before any of it is heard,
    /// so the way down is there in time but for the block's first moments.
    pub fn block(&mut self, peak: f32) {
        self.from = self.to;
        let wanted = if peak > LOUDEST { LOUDEST / peak } else { 1.0 };
        self.to = if wanted < self.from {
            wanted
        } else {
            self.from + (wanted - self.from) * UP
        };
    }

    /// What to multiply a moment of the block by, `part` of the way through it.
    pub fn at(&self, part: f32) -> f32 {
        self.from + (self.to - self.from) * part
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_turns_down_at_once_and_comes_back_slowly() {
        let mut limiter = Limiter::OPEN;
        limiter.block(0.8);
        assert_eq!(limiter.at(1.0), 1.0);
        limiter.block(3.2);
        assert_eq!((limiter.at(0.0), limiter.at(1.0)), (1.0, 0.25));
        // Between two swings of a low note, 15 blocks, it hardly moves.
        for _ in 0..15 {
            limiter.block(0.0);
        }
        assert!(limiter.at(1.0) < 0.29);
        for _ in 0..3000 {
            limiter.block(0.1);
        }
        assert!(limiter.at(1.0) > 0.99);
        // Whatever comes in, it stays a number.
        limiter.block(f32::NAN);
        limiter.block(f32::INFINITY);
        limiter.block(0.0);
        assert!(limiter.at(0.5).is_finite());
    }
}
