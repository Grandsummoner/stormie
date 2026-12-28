//! Getting samples ready to play: 16 bit, at the file's own rate. The engine plays them at the
//! matching speed, so nothing has to be worked out while loading. Files above 48 kHz are still
//! converted down to it: skipping through them would let the highest tones fold back.

use crate::beeps::RATE;
use crate::wav::{Sample, Wav};

/// Zero crossings of the filter on each side.
const CROSSINGS: usize = 16;
/// Table entries from one crossing to the next.
const FINE: usize = 128;
pub const TABLE: usize = CROSSINGS * FINE + 2;
/// The top of what we keep, as part of the lower rate's limit.
const KEEP: f32 = 0.94;

/// One side of the filter: a sine divided by its angle, faded out by a Blackman window.
pub fn make_table(table: &mut [f32; TABLE]) {
    use core::f32::consts::PI;
    for (n, value) in table.iter_mut().enumerate() {
        let x = n as f32 / FINE as f32;
        let wave = if n == 0 {
            1.0
        } else {
            libm::sinf(PI * x) / (PI * x)
        };
        let part = (x / CROSSINGS as f32).min(1.0);
        let window = 0.42 + 0.5 * libm::cosf(PI * part) + 0.08 * libm::cosf(2.0 * PI * part);
        *value = wave * window;
    }
}

/// The rate that a file's sample has once it is loaded.
pub fn kept_rate(wav: &Wav) -> u32 {
    wav.rate.min(RATE)
}

/// What to give [`frames`] and [`convert`] when loading: a file that keeps its rate passes
/// for one at 48 kHz, so it is only copied.
pub fn as_loaded(wav: &Wav) -> Wav {
    Wav {
        rate: wav.rate.max(RATE),
        ..*wav
    }
}

/// How many moments at 48 kHz the file becomes.
pub fn frames(wav: &Wav) -> usize {
    (wav.frames as u64 * u64::from(RATE) / u64::from(wav.rate)) as usize
}

/// One sample of the file, -32768 to 32767.
pub fn read(wav: &Wav, file: &[u8], frame: usize, channel: usize) -> f32 {
    let size = wav.sample.bytes();
    let at = wav.data + (frame * usize::from(wav.channels) + channel) * size;
    let mut bytes = [0; 4];
    bytes[4 - size..].copy_from_slice(&file[at..at + size]);
    match wav.sample {
        Sample::Float32 => f32::from_le_bytes(bytes) * 32768.0,
        _ => i32::from_le_bytes(bytes) as f32 / 65536.0,
    }
}

/// `as` keeps it within full scale.
pub fn narrow(value: f32) -> i16 {
    libm::roundf(value) as i16
}

/// 24 bit values to 16, rounded as [`narrow`] does. Reads a word at a time, three for four
/// values: the big memory is slow to read, and a byte costs as much as a word.
fn copy_24(bytes: &[u8], out: &mut [i16]) {
    // A value in the top 24 bits.
    let narrow = |value: u32| {
        let value = value as i32 >> 8;
        ((value + 128 - i32::from(value < 0)) >> 8).min(i32::from(i16::MAX)) as i16
    };
    let (groups, rest) = bytes.as_chunks::<12>();
    let (fours, last) = out.as_chunks_mut::<4>();
    for (four, group) in fours.iter_mut().zip(groups) {
        let (words, _) = group.as_chunks::<4>();
        let [first, second, third] = [words[0], words[1], words[2]].map(u32::from_le_bytes);
        four[0] = narrow(first << 8);
        four[1] = narrow(first >> 16 & 0xFF00 | second << 16);
        four[2] = narrow(second >> 8 & 0x00FF_FF00 | third << 24);
        four[3] = narrow(third & 0xFFFF_FF00);
    }
    let (values, _) = rest.as_chunks::<3>();
    for (to, &[low, middle, high]) in last.iter_mut().zip(values) {
        *to = narrow(u32::from_le_bytes([0, low, middle, high]));
    }
}

/// Moments `from` and on of a file, unchanged in rate, into `out`.
pub fn copy(wav: &Wav, file: &[u8], from: usize, out: &mut [i16]) {
    let channels = usize::from(wav.channels);
    if wav.sample == Sample::Int16 {
        // The usual kind, without the detour through floating point.
        let at = wav.data + from * channels * 2;
        let bytes = &file[at..at + out.len() * 2];
        // Safe: any two bytes make a good value.
        let (before, values, _) = unsafe { bytes.align_to::<i16>() };
        if before.is_empty() && cfg!(target_endian = "little") {
            // Much faster than one at a time: the big memory is slow to read.
            out.copy_from_slice(values);
        } else {
            let (pairs, _) = bytes.as_chunks::<2>();
            for (to, value) in out.iter_mut().zip(pairs) {
                *to = i16::from_le_bytes(*value);
            }
        }
        return;
    }
    if wav.sample == Sample::Int24 {
        let at = wav.data + from * channels * 3;
        return copy_24(&file[at..at + out.len() * 3], out);
    }
    for (n, moment) in out.chunks_exact_mut(channels).enumerate() {
        for (channel, sample) in moment.iter_mut().enumerate() {
            *sample = narrow(read(wav, file, from + n, channel));
        }
    }
}

/// Moments `from` and on of the converted sample into `out`, with the channels taking turns.
/// `file` is what `wav` was parsed from. Long files can be done in pieces.
pub fn convert(wav: &Wav, file: &[u8], table: &[f32; TABLE], from: usize, out: &mut [i16]) {
    if wav.rate == RATE {
        return copy(wav, file, from, out);
    }
    let channels = usize::from(wav.channels);
    for (n, moment) in out.chunks_exact_mut(channels).enumerate() {
        let n = (from + n) as u64;
        // Where this moment is in the file.
        let position = n * u64::from(wav.rate);
        let at = (position / u64::from(RATE)) as isize;
        let part = (position % u64::from(RATE)) as f32 / RATE as f32;
        // Going down, the filter must be narrower, and reaches further.
        let scale = KEEP * (RATE as f32 / wav.rate as f32).min(1.0);
        let reach = (CROSSINGS as f32 / scale) as isize + 1;
        let mut sum = [0.0; 2];
        for offset in (1 - reach)..=reach {
            let from_file = at + offset;
            if from_file < 0 || from_file >= wav.frames as isize {
                continue;
            }
            let x = libm::fabsf((offset as f32 - part) * scale) * FINE as f32;
            let i = x as usize;
            if i >= TABLE - 2 {
                continue;
            }
            let weight = table[i] + (table[i + 1] - table[i]) * (x - i as f32);
            for (channel, sum) in sum.iter_mut().enumerate().take(channels) {
                *sum += weight * read(wav, file, from_file as usize, channel);
            }
        }
        for (channel, sample) in moment.iter_mut().enumerate() {
            *sample = narrow(sum[channel] * scale);
        }
    }
}

/// What a sampler wants to know, from the file's "smpl" chunk if it has one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Markers {
    pub root: Option<u8>,
    /// First moment of the loop and the one behind its end, at the file's rate.
    pub repeat: Option<(u32, u32)>,
}

pub fn markers(file: &[u8]) -> Markers {
    find_markers(file, 12).unwrap_or_default()
}

/// The same, looking from the chunk that starts at `at`, in a part of a file. None if
/// there is no "smpl" chunk in it.
pub fn find_markers(file: &[u8], mut at: usize) -> Option<Markers> {
    let long = |at: usize| {
        let word = file.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes([word[0], word[1], word[2], word[3]]))
    };
    while let (Some(id), Some(len)) = (file.get(at..at + 4), long(at + 4)) {
        let body = at + 8;
        if id == b"smpl" {
            let root = long(body + 12).filter(|n| *n < 128).map(|n| n as u8);
            let repeat = long(body + 28)
                .filter(|n| *n > 0)
                .and_then(|_| Some((long(body + 44)?, long(body + 48)?.checked_add(1)?)))
                .filter(|(start, end)| start < end);
            return Some(Markers { root, repeat });
        }
        let Some(next) = body.checked_add(len as usize + (len as usize & 1)) else {
            break;
        };
        at = next;
    }
    None
}

/// The note in a file name like "Piano F#2.wav" or "bass_Bb-1". C3 is 60, as in Bitwig.
/// The last one in the name counts.
pub fn note_in_name(name: &str) -> Option<u8> {
    let name = match name.rsplit_once('.') {
        Some((stem, _)) => stem,
        None => name,
    };
    name.split([' ', '_', '/']).rev().find_map(|word| {
        // "Pad-C3" as well, but the minus of "C-1" stays.
        parse_note(word).or_else(|| {
            word.match_indices('-')
                .find_map(|(i, _)| parse_note(&word[i + 1..]))
        })
    })
}

fn parse_note(word: &str) -> Option<u8> {
    let mut letters = word.chars();
    let step: i32 = match letters.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = letters.as_str();
    let (bend, rest) = match rest.as_bytes().first() {
        Some(b'#') => (1, &rest[1..]),
        Some(b'b') => (-1, &rest[1..]),
        _ => (0, rest),
    };
    if !matches!(rest.as_bytes(), [b'0'..=b'9'] | [b'-', b'1'..=b'2']) {
        return None;
    }
    let octave: i32 = rest.parse().ok()?;
    u8::try_from((octave + 2) * 12 + step + bend)
        .ok()
        .filter(|n| *n < 128)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav;

    fn wave(rate: u32, hz: f32, frames: usize) -> (Wav, Vec<u8>) {
        let file: Vec<u8> = (0..frames)
            .flat_map(|n| ((sine(rate, hz, n) * 16000.0).round() as i16).to_le_bytes())
            .collect();
        let wav = Wav {
            rate,
            channels: 1,
            sample: Sample::Int16,
            data: 0,
            frames,
        };
        (wav, file)
    }

    fn sine(rate: u32, hz: f32, n: usize) -> f32 {
        // In double precision, as the angle gets big.
        (n as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
    }

    fn converted(wav: &Wav, file: &[u8]) -> Vec<i16> {
        let mut table = [0.0; TABLE];
        make_table(&mut table);
        let mut out = vec![0; frames(wav)];
        // In two pieces, which must not show.
        let half = out.len() / 2;
        let (first, second) = out.split_at_mut(half);
        convert(wav, file, &table, 0, first);
        convert(wav, file, &table, half, second);
        out
    }

    /// How far off a converted sine is, in dB below the sine itself.
    fn noise(rate: u32, hz: f32) -> f32 {
        let (wav, file) = wave(rate, hz, rate as usize / 4);
        let out = converted(&wav, &file);
        let mut worst = 0.0f32;
        for (n, got) in out.iter().enumerate().skip(100).take(out.len() - 200) {
            let want = sine(RATE, hz, n) * 16000.0;
            worst = worst.max((f32::from(*got) - want).abs());
        }
        20.0 * (worst / 16000.0).log10()
    }

    #[test]
    fn other_rates_stay_clean() {
        for (rate, hz) in [
            (44_100, 1000.0),
            (44_100, 15_000.0),
            (96_000, 5000.0),
            (22_050, 3000.0),
        ] {
            let db = noise(rate, hz);
            assert!(db < -55.0, "{rate} {hz}: {db}");
        }
    }

    #[test]
    fn too_high_for_48_khz_is_removed() {
        let (wav, file) = wave(96_000, 36_000.0, 24_000);
        let loudest = converted(&wav, &file)[100..11_000]
            .iter()
            .map(|sample| sample.unsigned_abs())
            .max();
        assert!(loudest.unwrap() < 30, "{loudest:?}");
    }

    #[test]
    fn same_rate_is_copied() {
        let (wav, file) = wave(48_000, 1000.0, 100);
        let out = converted(&wav, &file);
        assert_eq!(out.len(), 100);
        for (got, want) in out.iter().zip(file.as_chunks::<2>().0) {
            assert_eq!(*got, i16::from_le_bytes(*want));
        }
    }

    #[test]
    fn lower_rates_are_only_copied() {
        for (rate, kept, moments) in [
            (22_050, 22_050, 1000),
            (44_100, 44_100, 1000),
            (48_000, 48_000, 1000),
            (96_000, 48_000, 500),
        ] {
            let (wav, _) = wave(rate, 1000.0, 1000);
            assert_eq!(kept_rate(&wav), kept, "{rate}");
            assert_eq!(frames(&as_loaded(&wav)), moments, "{rate}");
        }
    }

    #[test]
    fn note_names() {
        for (name, note) in [
            ("Piano C3.wav", 60),
            ("bass_F#2.wav", 54),
            ("Pad-Bb1", 46),
            ("C-2.wav", 0),
            ("/Samples/Keys/A4 loud.wav", 81),
        ] {
            assert_eq!(note_in_name(name), Some(note), "{name}");
        }
        for name in ["kick.wav", "Snare 12.wav", "Bass.wav", "C33", "H2"] {
            assert_eq!(note_in_name(name), None, "{name}");
        }
    }

    #[test]
    fn sampler_chunk() {
        let mut file = b"RIFF\0\0\0\0WAVEodd \x01\0\0\0a\0smpl\x3c\0\0\0".to_vec();
        let mut body = [0u32; 15];
        (body[3], body[7]) = (48, 1);
        (body[11], body[12]) = (100, 199);
        file.extend(body.iter().flat_map(|w| w.to_le_bytes()));
        let got = markers(&file);
        assert_eq!(
            got,
            Markers {
                root: Some(48),
                repeat: Some((100, 200))
            }
        );
        for end in 0..file.len() {
            markers(&file[..end]);
        }
        assert!(wav::parse(&file).is_err());
    }

    /// The quick way for 24 bit gives what one value at a time through floating point gives.
    #[test]
    fn copy_24_rounds_as_the_slow_way_does() {
        let edges: [i32; 10] = [
            0, 127, 128, 129, -127, -128, -129, 0x7F_FFFF, -0x80_0000, -384,
        ];
        let spread = (0..4001).map(|n: i32| n.wrapping_mul(1_000_003) << 8 >> 8);
        let values: Vec<i32> = edges.into_iter().chain(spread).collect();
        let mut file = vec![0; 3];
        file.extend(values.iter().flat_map(|value| {
            let [low, middle, high, _] = value.to_le_bytes();
            [low, middle, high]
        }));
        let wav = Wav {
            rate: RATE,
            channels: 1,
            sample: Sample::Int24,
            data: 3,
            frames: values.len(),
        };
        for from in [0, 1, 5] {
            let mut got = vec![0; values.len() - from];
            copy(&wav, &file, from, &mut got);
            let want: Vec<i16> = (from..values.len())
                .map(|frame| narrow(read(&wav, &file, frame, 0)))
                .collect();
            assert_eq!(got, want);
        }
    }
}
