//! Wavetables: a row of single waves, of which an oscillator plays one at a time and moves
//! between them. How a file becomes one, how it is played, and what Random picks.
//!
//! A file is a WAV with one wave after the other, 2048 samples each unless it says otherwise.
//! Loaded, each wave is kept [`LEVELS`] times, each half as long and without the upper half
//! of the tones of the one before. A high note takes a short one, so nothing folds back.

use crate::instrument::*;
use crate::project::*;
use crate::sample;
use crate::wav::Wav;

/// Samples in a wave, as loaded.
pub const WAVE: usize = 2048;
/// How often it is there, the last one with 8 samples.
const LEVELS: usize = 9;
/// Values that a wave takes in memory, with all its levels.
pub const FULL: usize = 2 * WAVE - 8;
/// Waves of a file that are loaded: so many, spread evenly over all of it. Between two of
/// them the oscillator blends.
pub const MOST_WAVES: usize = 64;
/// How loud a table is made, as the root of its mean square, so that no sound is far louder
/// than another.
const LOUDNESS: f32 = 0.2;

/// How a file's waves lie: samples in each, and how many there are.
fn waves_in(frames: usize, said: Option<usize>) -> (usize, usize) {
    let long = said
        .filter(|long| (16..=frames).contains(long))
        .unwrap_or(WAVE);
    if frames >= long && (frames.is_multiple_of(long) || frames >= 8 * long) {
        (long, frames / long)
    } else {
        // Too short or too odd for a table: one wave.
        (frames, 1)
    }
}

/// How long a wave is, if the file has a `clm ` chunk that says so, as Serum's do.
pub fn said(start: &[u8]) -> Option<usize> {
    const MARK: &[u8] = b"clm ";
    let at = start.windows(MARK.len()).position(|part| part == MARK)?;
    let text = start.get(at + 8..)?.strip_prefix(b"<!>")?;
    let digits = text.iter().take_while(|byte| byte.is_ascii_digit());
    let number = digits.fold(0usize, |number, digit| {
        number
            .saturating_mul(10)
            .saturating_add(usize::from(digit - b'0'))
    });
    (number > 0).then_some(number)
}

/// Which wave of the file is number `n` of the `kept`.
fn picked(n: usize, kept: usize, count: usize) -> usize {
    if kept < 2 {
        0
    } else {
        n * (count - 1) / (kept - 1)
    }
}

/// One wave of the file, with this many samples, as the first level of a loaded one.
fn stretch(long: usize, value: impl Fn(usize) -> f32, out: &mut [i16]) {
    if long == out.len() {
        for (n, to) in out.iter_mut().enumerate() {
            *to = sample::narrow(value(n));
        }
        return;
    }
    let many = out.len();
    for (n, to) in out.iter_mut().enumerate() {
        let at = n * long;
        let (whole, part) = (at / many, (at % many) as f32 / many as f32);
        let near = |by: usize| value((whole + long + by - 1) % long);
        let [before, from, to_next, after] = [near(0), near(1), near(2), near(3)];
        let c1 = 0.5 * (to_next - before);
        let c2 = before - 2.5 * from + 2.0 * to_next - 0.5 * after;
        let c3 = 0.5 * (after - before) + 1.5 * (from - to_next);
        *to = (((c3 * part + c2) * part + c1) * part + from) as i16;
    }
}

/// Where a level starts in a loaded wave.
const fn level_at(level: usize) -> usize {
    2 * WAVE - ((2 * WAVE) >> level)
}

/// Half of a filter that lets the lower half of the tones through. Every second one of its
/// values is 0, and it is the same on both sides.
type Half = [f32; 16];

/// To be made once, for [`finish`].
fn half_filter() -> Half {
    use core::f32::consts::PI;
    let mut half = [0.0; 16];
    let reach = 2.0 * half.len() as f32;
    let mut sum = 0.0;
    for (n, value) in half.iter_mut().enumerate() {
        let x = (2 * n + 1) as f32;
        let part = x / reach;
        let window = 0.42 + 0.5 * libm::cosf(PI * part) + 0.08 * libm::cosf(2.0 * PI * part);
        *value = libm::sinf(PI * x / 2.0) / (PI * x) * window;
        sum += 2.0 * *value;
    }
    // Together with the middle, 0.5, they let a steady value through as it is.
    half.map(|value| value * 0.5 / sum)
}

/// Fill in the shorter levels of one loaded wave from its first.
fn finish(wave: &mut [i16], half: &Half) {
    for level in 1..LEVELS {
        let (long, short) = (WAVE >> (level - 1), WAVE >> level);
        let (before, after) = wave.split_at_mut(level_at(level));
        let from = &before[level_at(level - 1)..][..long];
        for (n, to) in after[..short].iter_mut().enumerate() {
            let middle = 2 * n;
            let mut sum = 0.5 * f32::from(from[middle]);
            for (place, weight) in half.iter().enumerate() {
                let away = 2 * place + 1;
                let up = from[(middle + away) & (long - 1)];
                let down = from[middle.wrapping_sub(away) & (long - 1)];
                sum += weight * (f32::from(up) + f32::from(down));
            }
            *to = libm::roundf(sum) as i16;
        }
    }
}

/// What to multiply a table by, so that all of them are about equally loud. Looks at the
/// first levels only.
fn evened(table: &[i16]) -> f32 {
    let (waves, _) = table.as_chunks::<FULL>();
    let (mut squares, mut peak, mut count) = (0.0f32, 1.0f32, 1.0f32);
    for wave in waves {
        // Every fourth is enough to know how loud it is.
        for value in wave[..WAVE].iter().step_by(4) {
            let value = f32::from(*value);
            squares += value * value / 1e6;
            peak = peak.max(value.abs());
            count += 1.0;
        }
    }
    let mean = libm::sqrtf(squares / count) * 1e3;
    if mean < 1.0 {
        return 1.0;
    }
    (LOUDNESS * 32_768.0 / mean).min(32_000.0 / peak)
}

/// Take the steady part out of a wave: it would only be a click at each note.
fn centre(wave: &mut [i16]) {
    let sum: i64 = wave.iter().map(|value| i64::from(*value)).sum();
    let steady = (sum / wave.len().max(1) as i64) as i16;
    for value in wave {
        *value = value.saturating_sub(steady);
    }
}

/// Load a file's waves into `out`, and say how many. `said` is from [`said`], and `bytes`
/// gets a part of the file: from this byte, so many. Of two channels only the first counts.
pub fn load<'a>(
    wav: &Wav,
    said: Option<usize>,
    out: &mut [i16],
    mut bytes: impl FnMut(usize, usize) -> Result<&'a [u8], &'static str>,
) -> Result<u16, &'static str> {
    let (long, count) = waves_in(wav.frames, said);
    if long == 0 {
        return Err("the file is empty");
    }
    let kept = count.min(MOST_WAVES);
    let out = out
        .get_mut(..kept * FULL)
        .ok_or("no room left for samples")?;
    let one = Wav {
        data: 0,
        frames: long,
        ..*wav
    };
    let size = long * wav.sample.bytes() * usize::from(wav.channels);
    let (loaded, _) = out.as_chunks_mut::<FULL>();
    for (n, wave) in loaded.iter_mut().enumerate() {
        let from = wav.data + picked(n, kept, count) * size;
        let part = bytes(from, size)?;
        if part.len() < size {
            return Err("the file is cut short");
        }
        stretch(
            long,
            |at| sample::read(&one, part, at, 0),
            &mut wave[..WAVE],
        );
        centre(&mut wave[..WAVE]);
    }
    let gain = evened(out);
    let half = half_filter();
    for wave in out.as_chunks_mut::<FULL>().0 {
        for value in &mut wave[..WAVE] {
            *value = sample::narrow(f32::from(*value) * gain);
        }
        finish(wave, &half);
    }
    Ok(kept as u16)
}

/// Two loaded tables. Without any waves an oscillator is silent.
pub type Tables<'a> = [&'a [i16]; 2];

/// What a note remembers: where its two oscillators are in their waves, and for how many
/// moments it has sounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Oscillators {
    phases: [u32; 2],
    played: u32,
}

/// How long the way through the table takes, in moments: 20 s down to a twentieth of one.
fn period(speed: u16) -> f32 {
    let part = f32::from(speed.min(100)) / 100.0;
    960_000.0 * libm::expf(-5.991 * part)
}

/// How long the way through the table takes at this speed, in milliseconds.
pub fn way_ms(speed: u16) -> u32 {
    (period(speed) / 48.0) as u32
}

/// How far along the way a note is after this many moments, 0 to 1.
fn along(played: u32, own: &[u16; OWN]) -> f32 {
    let part = played as f32 / period(own[SPEED]);
    if own[WAY] != 0 {
        return part.min(1.0);
    }
    let part = part * 0.5;
    let part = part - libm::floorf(part);
    let up = 1.0 - libm::fabsf(2.0 * part - 1.0);
    up * up * (3.0 - 2.0 * up)
}

/// Where an oscillator is in its table, 0 to 1, after this many moments of a note.
pub fn place(own: &[u16; OWN], second: bool, played: u32) -> f32 {
    let start = own[if second { SECOND_WAVE } else { FIRST_WAVE }];
    let moved = f32::from(own[MOVE].min(100)) / 100.0 * along(played, own);
    let at = f32::from(start.min(1000)) / 1000.0 + moved;
    // Turns around at the end of the table.
    if at > 1.0 {
        2.0 - at
    } else {
        at
    }
}

/// The value of a table at this place in it, and this far along the wave: -1 to 1 at its
/// loudest. For the screens.
pub fn look(table: &[i16], place: f32, along: f32) -> f32 {
    let (waves, _) = table.as_chunks::<FULL>();
    let Some(last) = waves.len().checked_sub(1) else {
        return 0.0;
    };
    let at = place.clamp(0.0, 1.0) * last as f32;
    let first = (at as usize).min(last);
    let index = ((along * WAVE as f32) as usize).min(WAVE - 1);
    let value = |wave: usize| f32::from(waves[wave.min(last)][index]) / 32_768.0;
    value(first) + (value(first + 1) - value(first)) * (at - first as f32)
}

/// How fast a note goes through a wave: 2^32 is a whole wave each moment.
pub fn speed(key: f32) -> u64 {
    let hertz = 440.0 * libm::powf(2.0, (key - 69.0) / 12.0);
    (hertz.min(20_000.0) / 48_000.0 * 4_294_967_296.0) as u64
}

impl Oscillators {
    pub const NEW: Self = Self {
        phases: [0; 2],
        played: 0,
    };

    /// The next moments of a note. `step` is from [`speed`], and `apart` how much faster
    /// the second oscillator goes than the first.
    pub fn render(
        &mut self,
        tables: Tables,
        own: &[u16; OWN],
        (step, apart): (u64, f32),
        out: &mut [[f32; 2]],
    ) {
        let mix = f32::from(own[MIX].min(100)) / 100.0;
        let aside = 1.0 - f32::from(own[WAVE_SPREAD].min(100)) / 100.0;
        let steps = [step as f32, step as f32 * apart];
        for (n, table) in tables.into_iter().enumerate() {
            let (waves, _) = table.as_chunks::<FULL>();
            let loud = libm::sqrtf(if n == 0 { 1.0 - mix } else { mix });
            if waves.is_empty() || loud == 0.0 {
                continue;
            }
            let gain = if n == 0 {
                [loud, loud * aside]
            } else {
                [loud * aside, loud]
            };
            let at = place(own, n == 1, self.played) * (waves.len() - 1) as f32;
            let first = (at as usize).min(waves.len() - 1);
            let pair = [&waves[first], &waves[(first + 1).min(waves.len() - 1)]];
            let step = steps[n].min(4e9) as u32;
            sweep(
                pair,
                at - first as f32,
                (&mut self.phases[n], step),
                gain,
                out,
            );
        }
        self.played = self.played.saturating_add(out.len() as u32);
    }
}

/// Add one oscillator: a blend of two waves of its table.
#[inline(always)]
fn sweep(
    pair: [&[i16; FULL]; 2],
    blend: f32,
    (phase, step): (&mut u32, u32),
    gain: [f32; 2],
    out: &mut [[f32; 2]],
) {
    // The first level that is gone through no faster than one value a moment.
    let values = step.saturating_sub(1) >> 21;
    let level = ((32 - values.leading_zeros()) as usize).min(LEVELS - 1);
    let (from, long) = (level_at(level), WAVE >> level);
    let bits = 11 - level as u32;
    let [one, other] = pair.map(|wave| &wave[from..from + long]);
    let gain = gain.map(|gain| gain / 32_768.0);
    let mut at = *phase;
    for moment in out {
        let index = (at >> (32 - bits)) as usize;
        let part = (at << bits) as f32 * (1.0 / 4_294_967_296.0);
        at = at.wrapping_add(step);
        let read = |by: usize| {
            let place = (index + by) & (long - 1);
            let from = f32::from(one[place]);
            from + (f32::from(other[place]) - from) * blend
        };
        // A curve through four values: with straight lines the high notes get tones that
        // don't belong to them.
        let (before, from, to, after) = (read(long - 1), read(0), read(1), read(2));
        let slope = 0.5 * (to - before);
        let bend = before - 2.5 * from + 2.0 * to - 0.5 * after;
        let twist = 0.5 * (after - before) + 1.5 * (from - to);
        let value = ((twist * part + bend) * part + slope) * part + from;
        moment[0] += value * gain[0];
        moment[1] += value * gain[1];
    }
    *phase = at;
}

/// Random numbers for a new sound, the same ones for the same seed.
pub struct Dice(u32);

impl Dice {
    pub fn new(seed: u32) -> Self {
        // Seeds that are close to each other mustn't give sounds that are.
        Self(seed.wrapping_mul(0x9E37_79B9) ^ 0x6A09_E667 | 1)
    }

    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0.wrapping_mul(0x2545_F491) >> 8
    }

    /// `low` to `high`, both included.
    pub fn roll(&mut self, low: u32, high: u32) -> u32 {
        low + self.next() % (high - low + 1)
    }

    fn one_in(&mut self, chances: u32) -> bool {
        self.roll(1, chances) == 1
    }
}

/// A whole new sound for a wavetable track, but for the two tables: they are for the caller
/// to pick. Everything stays where it can be played: no press is silent or takes for ever.
pub fn random(dice: &mut Dice) -> ([u16; OWN], [Slot; 2]) {
    let mut own = usual(WAVETABLE);
    own[FIRST_WAVE] = dice.roll(0, 1000) as u16;
    own[SECOND_WAVE] = dice.roll(0, 1000) as u16;
    own[MOVE] = if dice.one_in(5) {
        0
    } else {
        dice.roll(10, 100) as u16
    };
    own[SPEED] = dice.roll(5, 75) as u16;
    own[WAY] = u16::from(dice.one_in(3));
    own[MIX] = dice.roll(20, 80) as u16;
    own[WAVE_SPREAD] = dice.roll(0, 80) as u16;

    // Played short, or slow and long.
    let slow = dice.one_in(3);
    let (attack, release) = if slow {
        (dice.roll(100, 900), dice.roll(400, 2500))
    } else {
        (dice.roll(0, 12), dice.roll(40, 700))
    };
    // Half of them fade while they are held, some of those to nothing.
    let (decay, sustain) = if dice.one_in(2) {
        (dice.roll(150, 1800), dice.roll(0, 70))
    } else {
        (0, 100)
    };
    let filter = match dice.roll(1, 6) {
        1..=4 => LOW_PASS,
        5 => BAND_PASS,
        _ => NO_FILTER,
    };
    let sound = Slot {
        mode: GATE,
        attack: attack as u16,
        decay: decay as u16,
        sustain: sustain as u8,
        release: release as u16,
        filter,
        // 450 Hz and up: a low note still comes through.
        cutoff: dice.roll(45, 92) as u8,
        resonance: dice.roll(0, 55) as u8,
        ..Slot::EMPTY
    };
    // The second one is a little out of tune, sometimes another octave or a fifth away.
    let detune = dice.roll(0, 18) as i16;
    let away = [0, 0, 0, 0, 1200, 1200, -1200, 700][dice.roll(0, 7) as usize];
    let second = Slot {
        tune: away + detune,
        ..sound
    };
    (own, [sound, second])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A loaded table of saws, each wave with its tones up to `tones`.
    fn table(waves: usize, tones: usize) -> Vec<i16> {
        let half = half_filter();
        let mut table = vec![0; waves * FULL];
        for wave in table.chunks_mut(FULL) {
            for (n, value) in wave[..WAVE].iter_mut().enumerate() {
                let turn = n as f64 / WAVE as f64 * core::f64::consts::TAU;
                let tones = (1..=tones).map(|tone| (turn * tone as f64).sin() / tone as f64);
                *value = (tones.sum::<f64>() * 12_000.0) as i16;
            }
            finish(wave, &half);
        }
        table
    }

    fn sound(table: &[i16], key: f32, own: &[u16; OWN]) -> Vec<[f32; 2]> {
        let mut notes = Oscillators::NEW;
        let mut out = vec![[0.0; 2]; 4800];
        for block in out.chunks_mut(32) {
            notes.render([table, table], own, (speed(key), 1.0), block);
        }
        out
    }

    #[test]
    fn levels_lie_one_after_the_other() {
        assert_eq!(level_at(0), 0);
        assert_eq!(level_at(1), WAVE);
        assert_eq!(level_at(LEVELS - 1) + 8, FULL);
    }

    #[test]
    fn a_note_has_its_pitch() {
        let table = table(1, 1);
        let out = sound(&table, 69.0, &usual(WAVETABLE));
        let ups = out.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0);
        assert!(
            (43..=45).contains(&ups.count()),
            "440 Hz for a tenth of a second"
        );
    }

    /// How loud the loudest tone is that doesn't belong to a note of a saw, next to the
    /// lowest one that does.
    fn folded(hertz: f64) -> f64 {
        // 900 tones, of which only a few can be heard.
        let table = table(1, 900);
        let key = 69.0 + 12.0 * (hertz as f32 / 440.0).log2();
        let out = sound(&table, key, &usual(WAVETABLE));
        let level = |hertz: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, moment) in out.iter().enumerate() {
                let turn = n as f64 * hertz / 48_000.0 * core::f64::consts::TAU;
                re += f64::from(moment[0]) * turn.cos();
                im += f64::from(moment[0]) * turn.sin();
            }
            (re * re + im * im).sqrt() / out.len() as f64
        };
        let others = (1..240).map(|n| f64::from(n) * 100.0);
        let others = others.filter(|tone| tone % hertz != 0.0);
        others.map(level).fold(0.0, f64::max) / level(hertz)
    }

    /// Measured with the brightest sound there is. Notes that go evenly into 48,000 would
    /// hide it, as what folds back lands on their own tones.
    #[test]
    fn high_notes_do_not_fold_back() {
        for (hertz, most) in [
            (300.0, 0.001),
            (700.0, 0.02),
            (1300.0, 0.03),
            (2300.0, 0.03),
            (5100.0, 0.1),
        ] {
            let folded = folded(hertz);
            assert!(folded < most, "{hertz} Hz: {folded}");
        }
    }

    #[test]
    fn files_say_how_their_waves_lie() {
        assert_eq!(waves_in(1_040_384, None), (2048, 508));
        assert_eq!(waves_in(256 * 256, Some(256)), (256, 256));
        assert_eq!(waves_in(600, None), (600, 1), "a single wave");
        assert_eq!(waves_in(3000, None), (3000, 1));
        assert_eq!(
            said(b"RIFFxxxxWAVEclm \x30\0\0\0<!>1024 10000000"),
            Some(1024)
        );
        assert_eq!(said(b"RIFFxxxxWAVEfmt "), None);
        assert_eq!((picked(0, 64, 508), picked(63, 64, 508)), (0, 507));
        assert_eq!(picked(0, 1, 1), 0);
    }

    #[test]
    fn a_wave_of_another_length_is_stretched() {
        let wave: Vec<i16> = (0..600)
            .map(|n| ((n as f32 / 600.0 * core::f32::consts::TAU).sin() * 20_000.0) as i16)
            .collect();
        let mut out = [0; WAVE];
        stretch(600, |n| f32::from(wave[n]), &mut out);
        assert!((i32::from(out[WAVE / 4]) - 20_000).abs() < 20);
        assert!(i32::from(out[WAVE / 2]).abs() < 100);
    }

    #[test]
    fn a_file_becomes_a_table() {
        // 100 waves, each louder than the one before, 24 bit with two channels.
        let wave = |n: usize, at: usize| {
            let turn = at as f32 / 256.0 * core::f32::consts::TAU;
            (turn.sin() * (n + 1) as f32 * 80_000.0) as i32
        };
        let mut file = vec![0u8; 44];
        for (n, at) in (0..100).flat_map(|n| (0..256).map(move |at| (n, at))) {
            file.extend(&wave(n, at).to_le_bytes()[..3]);
            file.extend([9, 9, 9]);
        }
        let wav = Wav {
            rate: 44_100,
            channels: 2,
            sample: crate::wav::Sample::Int24,
            data: 44,
            frames: 25_600,
        };
        let mut out = vec![0; 70 * FULL];
        let kept = load(&wav, Some(256), &mut out, |from, len| {
            file.get(from..from + len).ok_or("past the end")
        });
        assert_eq!(kept, Ok(64));
        let peak = |n: usize| out[n * FULL..][..WAVE].iter().max().copied().unwrap();
        assert!(peak(63) > 60 * peak(0) && peak(63) < 32_001);
        assert_eq!(
            look(&out[..64 * FULL], 1.0, 0.25),
            f32::from(peak(63)) / 32_768.0
        );
        let short = load(&wav, Some(256), &mut out[..FULL], |_, _| Ok(&[]));
        assert_eq!(short, Err("no room left for samples"));
        let cut = load(&wav, Some(256), &mut out, |_, _| Ok(&[]));
        assert_eq!(cut, Err("the file is cut short"));
    }

    #[test]
    fn loudness_is_evened_out() {
        let mut table = table(2, 1);
        for value in &mut table {
            *value /= 50;
        }
        let gain = evened(&table);
        let loud = 12_000.0 / 50.0 * gain / 32_768.0 / core::f32::consts::SQRT_2;
        assert!((loud - LOUDNESS).abs() < 0.01, "{loud}");
        assert_eq!(evened(&[0; FULL]), 1.0, "silence stays");
        let mut wave = [1000i16; 8];
        centre(&mut wave);
        assert_eq!(wave, [0; 8]);
    }

    #[test]
    fn the_position_moves_and_turns_around() {
        let mut own = usual(WAVETABLE);
        (own[FIRST_WAVE], own[MOVE], own[SPEED], own[WAY]) = (800, 100, 100, 1);
        assert!((place(&own, false, 0) - 0.8).abs() < 0.001);
        assert!(
            (place(&own, false, 1 << 20) - 0.2).abs() < 0.001,
            "once, then it stays"
        );
        own[WAY] = 0;
        for played in (0..200_000).step_by(777) {
            assert!((0.0..=1.0).contains(&place(&own, false, played)));
        }
        assert_eq!((way_ms(0), way_ms(100)), (20_000, 50));
    }

    #[test]
    fn random_sounds_can_all_be_heard() {
        let table = table(8, 40);
        let mut different = std::collections::HashSet::new();
        for seed in 0..200 {
            let (own, [first, second]) = random(&mut Dice::new(seed));
            different.insert(own);
            let names = names(WAVETABLE).len();
            assert!((0..names).all(|n| own[n] <= most(WAVETABLE, n)));
            assert!(first.attack <= 1000 && first.release <= 3000);
            assert!((-1200..=1218).contains(&second.tune));
            let loud = sound(&table, 48.0, &own);
            let loudest = loud
                .iter()
                .fold(0.0f32, |most, sides| most.max(sides[0].abs()));
            assert!((0.05..2.0).contains(&loudest), "seed {seed}: {loudest}");
        }
        assert!(different.len() > 190);
    }
}
