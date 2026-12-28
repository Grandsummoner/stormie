//! Times the card the way streaming would use it: many files, each read a piece at a time,
//! in turns. Each "voice" reads the next piece of its file, then it is the next one's turn.
//! One round is every voice once. Streaming keeps up if a round takes less time than one
//! piece plays for. Only reads.

use core::fmt::Write;

use shokado_proto::card::BLOCK;
use shokado_proto::exfat::{Name, Run, Volume};
use shokado_proto::kit;

use crate::card::Card;
use crate::clock::Millis;
use crate::files::{self, CardDisk, FILE};
use crate::{sdram, watchdog, Output};

const FILES: usize = 24;
const RUNS: usize = 64;
/// Where the files are, in the big memory.
const TABLE: u32 = 0xC430_0000;
const VOICES: [usize; 4] = [1, 8, 16, 24];
const PIECES_KB: [u32; 4] = [8, 16, 32, 64];
/// Read for each line, at least.
const BYTES: u32 = 4 << 20;
/// Files shorter than the biggest piece are left out.
const SHORTEST: u64 = 64 << 10;
/// Bytes a second of one stereo 16 bit voice at 48 kHz.
const VOICE_RATE: u32 = 48_000 * 4;

#[derive(Clone, Copy)]
struct File {
    runs: [Run; RUNS],
    pieces: usize,
    blocks: u32,
}

pub struct Test {
    card: Card,
    files: &'static [File],
    /// Which line comes next.
    line: usize,
}

impl Test {
    pub fn start(output: &mut Output, time: &mut Millis, folder: &str) -> Option<Self> {
        match find(time, folder) {
            Ok((card, files, skipped)) => {
                let most = files.iter().map(|file| file.pieces).max().unwrap_or(0);
                let _ = write!(
                    output,
                    "# streams reading {} files, {skipped} left out, at most {most} pieces in one\r\n",
                    files.len()
                );
                Some(Self {
                    card,
                    files,
                    line: 0,
                })
            }
            Err(why) => {
                let _ = write!(output, "# streams failed: {why}\r\n");
                None
            }
        }
    }

    /// Takes up to a few seconds, and writes one line. False at the end.
    pub fn next(&mut self, output: &mut Output, time: &mut Millis) -> bool {
        let Some(voices) = VOICES.get(self.line / PIECES_KB.len()) else {
            output.text("# streams done\r\n");
            return false;
        };
        let kb = PIECES_KB[self.line % PIECES_KB.len()];
        self.line += 1;
        match self.measure(time, *voices, kb) {
            Ok(result) => {
                // What one piece of one voice plays for.
                let plays = kb * 1024 * 1000 / (VOICE_RATE / 1000);
                let verdict = if result.slowest_round < plays {
                    "keeps up"
                } else {
                    "TOO SLOW"
                };
                let _ = write!(
                    output,
                    "# streams {voices} voices, {kb} KB: {} KB/s, slowest read {} us, slowest round {} of {plays} us, {verdict}\r\n",
                    result.kb_per_second, result.slowest_read, result.slowest_round,
                );
                true
            }
            Err(why) => {
                let _ = write!(output, "# streams failed: {why}\r\n");
                false
            }
        }
    }

    fn measure(&self, time: &mut Millis, voices: usize, kb: u32) -> Result<Measured, &'static str> {
        let blocks = kb * 1024 / BLOCK as u32;
        let rounds = (BYTES / (kb * 1024)).div_ceil(voices as u32).max(4);
        // Voices of the same file start in different places.
        let mut at: [u32; FILES] = core::array::from_fn(|voice| {
            let file = &self.files[voice % self.files.len()];
            let share = voices.div_ceil(self.files.len()) as u32;
            file.blocks / share.max(1) * (voice / self.files.len()) as u32
        });
        let (mut total, mut slowest_read, mut slowest_round) = (0, 0, 0);
        for _ in 0..rounds {
            let mut round = 0;
            for (voice, at) in at.iter_mut().enumerate().take(voices) {
                let file = &self.files[voice % self.files.len()];
                if *at + blocks > file.blocks {
                    *at = 0;
                }
                let before = time.micros();
                let runs = &file.runs[..file.pieces];
                // Safe: the memory runs, and only the picture and this use it. A piece is
                // at most 64 KB.
                unsafe { files::read_blocks(&self.card, time, runs, *at, blocks, FILE)? };
                let took = time.micros().wrapping_sub(before);
                *at += blocks;
                slowest_read = slowest_read.max(took);
                round += took;
                watchdog::feed();
            }
            slowest_round = slowest_round.max(round);
            total += round;
        }
        let bytes = u64::from(rounds) * voices as u64 * u64::from(kb) * 1024;
        Ok(Measured {
            kb_per_second: (bytes * 1_000_000 / 1024 / u64::from(total.max(1))) as u32,
            slowest_read,
            slowest_round,
        })
    }
}

struct Measured {
    kb_per_second: u32,
    slowest_read: u32,
    slowest_round: u32,
}

/// The first WAV files of a folder, and how many others were left out: too short, or in
/// too many pieces.
fn find(time: &mut Millis, folder: &str) -> Result<(Card, &'static [File], u32), &'static str> {
    sdram::start(time)?;
    let (card, volume) = files::open_card(time)?;
    // Safe: the memory runs, and only this test uses this part of it. Zeros are a good File,
    // and the caller has dropped the test before.
    let table = unsafe {
        core::ptr::write_bytes(TABLE as *mut File, 0, FILES);
        &mut *(TABLE as *mut [File; FILES])
    };
    let mut disk = CardDisk::new(&card, time);
    let (count, skipped) = collect(&volume, &mut disk, folder, table)?;
    if count == 0 {
        return Err("no WAV files of 64 KB or more there");
    }
    Ok((card, &table[..count], skipped))
}

fn collect(
    volume: &Volume,
    disk: &mut CardDisk,
    path: &str,
    table: &mut [File; FILES],
) -> Result<(usize, u32), &'static str> {
    let mut folder = match volume.find(disk, path)? {
        None => volume.root(),
        Some(entry) => volume.open(&entry)?,
    };
    let mut name = Name::new();
    let (mut count, mut skipped) = (0, 0);
    while count < FILES {
        let Some(entry) = volume.next(disk, &mut folder, &mut name)? else {
            break;
        };
        if entry.folder || !kit::is_sound(name.as_str()) {
            continue;
        }
        let file = &mut table[count];
        let pieces = match entry.size >= SHORTEST {
            true => volume.runs(disk, &entry, &mut file.runs)?,
            false => None,
        };
        match pieces {
            Some(pieces) => {
                file.pieces = pieces;
                file.blocks = file.runs[..pieces].iter().map(|run| run.count).sum();
                count += 1;
            }
            None => skipped += 1,
        }
    }
    Ok((count, skipped))
}
