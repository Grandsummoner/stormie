//! WAV files: where the samples are and what they look like.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    Int16,
    Int24,
    Int32,
    Float32,
}

impl Sample {
    pub fn bytes(self) -> usize {
        match self {
            Self::Int16 => 2,
            Self::Int24 => 3,
            Self::Int32 | Self::Float32 => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wav {
    pub rate: u32,
    pub channels: u16,
    pub sample: Sample,
    /// Where the samples start in the file.
    pub data: usize,
    /// Moments, each with one sample per channel.
    pub frames: usize,
}

const NOT_WAV: &str = "not a WAV file";

pub fn parse(file: &[u8]) -> Result<Wav, &'static str> {
    parse_start(file, file.len()).map(|(wav, _)| wav)
}

/// The same from the start of a file of `size` bytes. Also returns where the chunk behind
/// the samples starts.
pub fn parse_start(file: &[u8], size: usize) -> Result<(Wav, usize), &'static str> {
    let word = |at: usize| {
        let bytes = file.get(at..)?.first_chunk()?;
        Some(u16::from_le_bytes(*bytes))
    };
    let long = |at: usize| Some(u32::from(word(at)?) | u32::from(word(at + 2)?) << 16);
    if file.get(..4) != Some(b"RIFF") || file.get(8..12) != Some(b"WAVE") {
        return Err(NOT_WAV);
    }
    let (mut at, mut format) = (12, None);
    loop {
        let id = file.get(at..at + 4).ok_or(NOT_WAV)?;
        let len = long(at + 4).ok_or(NOT_WAV)? as usize;
        let body = at + 8;
        if id == b"fmt " {
            let mut kind = word(body).ok_or(NOT_WAV)?;
            if kind == 0xFFFE {
                kind = word(body + 24).ok_or(NOT_WAV)?; // the real one is further on
            }
            let channels = word(body + 2).ok_or(NOT_WAV)?;
            let rate = long(body + 4).ok_or(NOT_WAV)?;
            let sample = match (kind, word(body + 14).ok_or(NOT_WAV)?) {
                (1, 16) => Sample::Int16,
                (1, 24) => Sample::Int24,
                (1, 32) => Sample::Int32,
                (3, 32) => Sample::Float32,
                _ => return Err("this kind of WAV doesn't work yet"),
            };
            if !(1..=2).contains(&channels) || !(1..=192_000).contains(&rate) {
                return Err("this kind of WAV doesn't work yet");
            }
            format = Some((rate, channels, sample));
        } else if id == b"data" {
            let (rate, channels, sample) = format.ok_or(NOT_WAV)?;
            // A cut off file still plays as far as it goes.
            let len = len.min(size.saturating_sub(body));
            let wav = Wav {
                rate,
                channels,
                sample,
                data: body,
                frames: len / (sample.bytes() * usize::from(channels)),
            };
            return Ok((wav, body + len + (len & 1)));
        }
        // Every chunk starts at an even address.
        at = body
            .checked_add(len)
            .and_then(|end| end.checked_add(len & 1))
            .filter(|next| *next < file.len())
            .ok_or(NOT_WAV)?;
    }
}

impl Wav {
    /// One moment as left and right, full scale. `file` is what was parsed.
    fn frame(&self, file: &[u8], n: usize) -> [i32; 2] {
        let size = self.sample.bytes();
        let start = self.data + n * size * usize::from(self.channels);
        let one = |channel: usize| {
            let at = start + channel * size;
            let mut bytes = [0; 4];
            bytes[4 - size..].copy_from_slice(&file[at..at + size]);
            match self.sample {
                // `as` keeps it within full scale.
                Sample::Float32 => (f32::from_le_bytes(bytes) * 2_147_483_648.0) as i32,
                _ => i32::from_le_bytes(bytes),
            }
        };
        [one(0), one(usize::from(self.channels) - 1)]
    }
}

/// Plays a WAV once, at any rate, on a 48 kHz output.
#[derive(Debug, Clone, Copy)]
pub struct Player {
    pub wav: Wav,
    /// Moment in the file, and how far to the next in 65536ths.
    at: usize,
    part: u32,
    step: u32,
    loudness: u32,
}

impl Player {
    pub fn new(wav: Wav, percent: u32) -> Self {
        Self {
            wav,
            at: 0,
            part: 0,
            step: (u64::from(wav.rate) * 65536 / u64::from(crate::beeps::RATE)) as u32,
            loudness: percent.min(crate::beeps::LOUDEST),
        }
    }

    pub fn done(&self) -> bool {
        self.at >= self.wav.frames
    }

    /// The next moment, silent when done. `file` is what was parsed.
    pub fn next(&mut self, file: &[u8]) -> [i32; 2] {
        if self.done() {
            return [0; 2];
        }
        let now = self.wav.frame(file, self.at);
        let after = self.wav.frame(file, (self.at + 1).min(self.wav.frames - 1));
        let out = core::array::from_fn(|channel| {
            let slope = i64::from(after[channel]) - i64::from(now[channel]);
            let value = i64::from(now[channel]) + slope * i64::from(self.part) / 65536;
            (value * i64::from(self.loudness) / 100) as i32
        });
        self.part += self.step;
        self.at += (self.part >> 16) as usize;
        self.part &= 0xFFFF;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(kind: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let block = channels * bits / 8;
        let mut bytes = b"RIFF\0\0\0\0WAVEodd \x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
        bytes.extend(kind.to_le_bytes());
        bytes.extend(channels.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * u32::from(block)).to_le_bytes());
        bytes.extend(block.to_le_bytes());
        bytes.extend(bits.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes
    }

    fn play(file: &[u8], percent: u32) -> Vec<[i32; 2]> {
        let mut player = Player::new(parse(file).unwrap(), percent);
        let mut out = Vec::new();
        while !player.done() {
            out.push(player.next(file));
        }
        assert_eq!(player.next(file), [0; 2]);
        out
    }

    #[test]
    fn every_kind() {
        let half = 1 << 30;
        let quarter = half / 5; // 20 percent of half is a tenth of full scale
        for (kind, bits, data) in [
            (1, 16, vec![0x00, 0x40]),
            (1, 24, vec![0, 0x00, 0x40]),
            (1, 32, vec![0, 0, 0x00, 0x40]),
            (3, 32, 0.5f32.to_le_bytes().to_vec()),
        ] {
            let out = play(&file(kind, 1, 48_000, bits, &data), 20);
            assert_eq!(out, [[quarter; 2]], "{bits}");
        }
        let out = play(&file(1, 2, 48_000, 16, &[0, 0x40, 0, 0xC0]), 20);
        assert_eq!(out, [[quarter, -quarter]]);
    }

    #[test]
    fn other_rates() {
        let data: Vec<u8> = (0..100i16).flat_map(|n| (n * 100).to_le_bytes()).collect();
        let out = play(&file(1, 1, 24_000, 16, &data), 20);
        assert_eq!(out.len(), 200);
        assert_eq!(out[1][0], (out[0][0] + out[2][0]) / 2);
        let out = play(&file(1, 1, 44_100, 16, &data), 20);
        assert!(out.len().abs_diff(109) <= 1, "{}", out.len());
    }

    #[test]
    fn broken() {
        let good = file(1, 1, 48_000, 16, &[1, 2, 3, 4]);
        assert_eq!(parse(&good).unwrap().frames, 2);
        assert_eq!(parse(&good[..good.len() - 2]).unwrap().frames, 1);
        for end in 0..good.len() - 4 {
            assert!(parse(&good[..end]).is_err(), "{end}");
        }
        assert!(parse(&file(2, 1, 48_000, 16, &[])).is_err());
        assert!(parse(&file(1, 3, 48_000, 16, &[])).is_err());
        assert!(parse(&file(1, 1, 0, 16, &[])).is_err());
        let mut endless = good;
        endless[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse(&endless).is_err());
    }
}
