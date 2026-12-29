//! Quiet beeps to find out which output is which. One voice for each of the audio chip's
//! eight outputs: the even ones (left) at 500 Hz, the odd ones (right) at 1000 Hz.

pub const RATE: u32 = 48_000;
pub const OUTPUTS: usize = 8;
/// One sample for each output, as the audio chip wants them.
pub type Frame = [i32; OUTPUTS];

/// Percent of what the audio chip can do.
pub const LOUDEST: u32 = 20;
pub const DEFAULT_LOUDNESS: u32 = 2;
/// The groovebox's, in percent of the audio chip's full level. Its volume knobs turn down
/// from here. The user chose it on 2026-12-29, as 2 was too quiet on headphones.
pub const GROOVE_LOUDNESS: u32 = 10;

const PERIOD: usize = 96;
/// Going up or down takes 10 ms, so it doesn't click.
const RAMP: i32 = 480;

/// One turn, up to 32767. Each value follows from the two before it.
const SINE: [i16; PERIOD] = {
    const ONE: i64 = 1 << 40;
    const TWO_COS: i64 = 2_194_314_977_962; // 2 cos(2 pi / 96)
    const SIN: i64 = 71_911_501_081; // sin(2 pi / 96)
    let mut table = [0; PERIOD];
    let (mut before, mut now) = (-SIN, 0i64);
    let mut n = 0;
    while n < PERIOD {
        table[n] = ((now * 32767 + ONE / 2) >> 40) as i16;
        let next = ((TWO_COS as i128 * now as i128) >> 40) as i64 - before;
        (before, now) = (now, next);
        n += 1;
    }
    table
};

pub struct Beeps {
    loudness: i32,
    at: usize,
    level: [i32; OUTPUTS],
}

impl Beeps {
    pub fn new(percent: u32) -> Self {
        Self {
            loudness: percent.min(LOUDEST) as i32,
            at: 0,
            level: [0; OUTPUTS],
        }
    }

    /// The next moment of sound, with these outputs on.
    pub fn next(&mut self, on: &[bool; OUTPUTS]) -> Frame {
        let mut frame = [0; OUTPUTS];
        for (n, sample) in frame.iter_mut().enumerate() {
            let level = &mut self.level[n];
            *level = (*level + if on[n] { 1 } else { -1 }).clamp(0, RAMP);
            if *level > 0 {
                let sine = i32::from(SINE[self.at * (1 + n % 2) % PERIOD]);
                // 65536 / (100 percent * RAMP) is 512 / 375.
                *sample = sine * *level * self.loudness / 375 * 512;
            }
        }
        self.at = (self.at + 1) % PERIOD;
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine() {
        for (n, value) in SINE.iter().enumerate() {
            let want = (n as f64 * std::f64::consts::TAU / 96.0).sin() * 32767.0;
            assert!(
                (f64::from(*value) - want).abs() < 0.6,
                "{n}: {value} {want}"
            );
        }
    }

    #[test]
    fn only_the_outputs_that_are_on() {
        let mut beeps = Beeps::new(LOUDEST);
        let mut on = [false; OUTPUTS];
        (on[2], on[7]) = (true, true);
        let frames: Vec<Frame> = (0..4800).map(|_| beeps.next(&on)).collect();
        for n in 0..OUTPUTS {
            let peak = frames
                .iter()
                .map(|frame| frame[n].unsigned_abs())
                .max()
                .unwrap();
            let turns = frames.windows(2).filter(|w| w[0][n] < 0 && w[1][n] >= 0);
            if on[n] {
                let want = f64::from(1u32 << 31) * f64::from(LOUDEST) / 100.0;
                assert!((f64::from(peak) / want - 1.0).abs() < 0.001, "{n}: {peak}");
                let want = if n == 2 { 49 } else { 99 };
                assert!(turns.count().abs_diff(want) <= 1);
            } else {
                assert_eq!(peak, 0);
            }
        }
    }

    #[test]
    fn starts_and_stops_softly() {
        let mut beeps = Beeps::new(LOUDEST);
        let mut last = 0;
        for n in 0..3000 {
            let sample = beeps.next(&[n < 1000; OUTPUTS])[0];
            // The steepest a 500 Hz sine gets, and a little for the ramp.
            assert!((sample - last).abs() < (1 << 29) / 15, "a click at {n}");
            last = sample;
            assert!(n < 1480 || sample == 0);
        }
    }

    #[test]
    fn never_louder_than_the_limit() {
        let mut beeps = Beeps::new(100);
        let peak = (0..2000)
            .map(|_| beeps.next(&[true; OUTPUTS])[1].abs())
            .max();
        assert!(peak.unwrap() < (1 << 29));
    }
}
