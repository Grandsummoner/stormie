//! Saving a recording of what was played (#69): `/record/Take 1.wav` and so on. A part of
//! groove.rs. The engine records it into the big memory, `proto/src/resample.rs`.
//!
//! Stems (#70) are recorded the same way, one track at a time, but as fast as the engine can
//! make the sound, with none of it heard. One is made and saved at a time, with the controls
//! served in between.

use core::fmt::Write;

use shokado_proto::resample::{self, FOLDER, HEADER, MOST_FRAMES};

use super::*;

/// The engine is asked for this much sound between looks at the card.
const PIECE: usize = 32;

/// The stems of an export that are still to be made.
pub(super) struct Stems {
    /// The tracks, a bit each.
    tracks: u8,
    /// How long each is, in ticks, and the number of the folder they go to.
    ticks: u32,
    folder: u32,
    /// How many are saved, and of how many.
    saved: u32,
    all: u32,
}

/// The engine writes the sound behind the place of the file's header.
pub(super) fn give_memory(engine: &mut Engine) {
    let sound = (TAKE + HEADER as u32) as *mut i16;
    // Safe: only takes use that memory, and the caller drops the old session first.
    let memory = unsafe { core::slice::from_raw_parts_mut(sound, 2 * MOST_FRAMES) };
    engine.take.set_memory(memory);
}

impl Session {
    pub(super) fn save_take(
        &mut self,
        time: &mut Millis,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        // Given up first, so that a card that fails isn't tried again and again.
        let Some(frames) = self.engine.take.finished() else {
            return Ok(());
        };
        self.screens.say("Saving the take...");
        self.draw_all();
        // Safe: the engine is done with it until another take is armed, which only the
        // screens do, and they wait for this.
        let file = unsafe { core::slice::from_raw_parts_mut(TAKE as *mut u8, HEADER + 4 * frames) };
        file[..HEADER].copy_from_slice(&resample::wav_header(frames));
        watchdog::feed();
        let (card, volume) = files::open_card(time)?;
        let start = time.now();
        let mut disk = CardDisk::new(&card, time);
        let last = last_number(&volume, &mut disk, resample::number_of)?;
        let mut name = Label::EMPTY;
        let _ = write!(name, "Take {}.wav", last + 1);
        volume.save(&mut disk, FOLDER, name.as_str(), file)?;
        let ms = time.now().wrapping_sub(start);
        let _ = write!(say, "# groove take: {frames} moments saved in {ms} ms\r\n");
        let mut message = Label::EMPTY;
        let _ = write!(message, "Saved as record/{}", name.as_str());
        self.screens.say(message.as_str());
        Ok(())
    }

    /// Look at what there is to export, and make the folder's name.
    pub(super) fn export_stems(&mut self, time: &mut Millis) -> Result<(), &'static str> {
        let engine = &*self.engine;
        let (tracks, ticks) = resample::stems(self.project, |track| engine.pattern(track));
        if tracks == 0 {
            return Err("No track has notes to export");
        }
        let (card, volume) = files::open_card(time)?;
        let mut disk = CardDisk::new(&card, time);
        let last = last_number(&volume, &mut disk, resample::stems_number)?;
        self.stems = Some(Stems {
            tracks,
            ticks,
            folder: last + 1,
            saved: 0,
            all: tracks.count_ones(),
        });
        Ok(())
    }

    /// Make the next track's stem, and save it.
    pub(super) fn next_stem(
        &mut self,
        time: &mut Millis,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        // Given up first, so that a card that fails isn't tried again and again.
        let Some(mut stems) = self.stems.take() else {
            return Ok(());
        };
        // Pressing Play between two of them stops the export.
        if self.engine.playing() {
            self.screens.say("Stems: stopped by Play");
            return Ok(());
        }
        let track = stems.tracks.trailing_zeros() as usize;
        stems.tracks &= stems.tracks - 1;
        let mut message = Label::EMPTY;
        let _ = write!(message, "Stem {} of {}...", stems.saved + 1, stems.all);
        self.screens.say(message.as_str());
        self.draw_all();

        let frames = self.render(time, track, stems.ticks)?;
        self.stream.pause(time);
        // Safe: the take is finished, and only this and `save_take` use it.
        let file = unsafe { core::slice::from_raw_parts_mut(TAKE as *mut u8, HEADER + 4 * frames) };
        file[..HEADER].copy_from_slice(&resample::wav_header(frames));
        watchdog::feed();
        let (card, volume) = files::open_card(time)?;
        let mut disk = CardDisk::new(&card, time);
        let mut folder = Label::EMPTY;
        let _ = write!(folder, "{FOLDER}/Stems {}", stems.folder);
        let mut name = Label::EMPTY;
        let _ = write!(name, "Track {}.wav", track + 1);
        volume.save(&mut disk, folder.as_str(), name.as_str(), file)?;
        let _ = write!(
            say,
            "# groove stem: track {}, {frames} moments\r\n",
            track + 1
        );

        stems.saved += 1;
        if stems.tracks != 0 {
            self.stems = Some(stems);
            return Ok(());
        }
        let mut message = Label::EMPTY;
        let cut = frames >= MOST_FRAMES;
        let _ = match cut {
            true => write!(
                message,
                "Stems cut at 30 s, in record/Stems {}",
                stems.folder
            ),
            false => write!(message, "Saved in record/Stems {}", stems.folder),
        };
        self.screens.say(message.as_str());
        Ok(())
    }

    /// Play the track's patterns into the take's memory, with nothing heard. Returns how
    /// many moments there are.
    fn render(
        &mut self,
        time: &mut Millis,
        track: usize,
        ticks: u32,
    ) -> Result<usize, &'static str> {
        // Nothing of the track before this one, or of what was played, is in it.
        self.engine.cut();
        self.engine.take.arm_ticks(track as u8 + 1, ticks);
        self.engine.play(self.project, false);
        let played = self.run_take(time);
        self.engine.cut();
        // Taken also after a failure, or it would be saved as a take.
        let frames = self.engine.take.finished();
        played?;
        frames.ok_or("nothing was recorded")
    }

    /// Make sound until the take has all of it.
    fn run_take(&mut self, time: &mut Millis) -> Result<(), &'static str> {
        while matches!(
            self.engine.take.state(),
            resample::State::Armed | resample::State::Recording
        ) {
            // All that the voices need next is read first: nothing is waiting for us.
            loop {
                self.feed(time)?;
                if !self.stream.busy() {
                    break;
                }
                watchdog::feed();
            }
            fast_stack::run(|| {
                for _ in 0..PIECE {
                    self.next(0, None);
                }
            });
            watchdog::feed();
        }
        Ok(())
    }
}

/// The highest number of the takes or the stem folders that are there.
fn last_number(
    volume: &Volume,
    disk: &mut CardDisk,
    number_of: fn(&str) -> Option<u32>,
) -> Result<u32, &'static str> {
    let mut last = 0;
    if let Some(mut folder) = volume.folder_at(disk, FOLDER)? {
        let mut name = Name::new();
        while volume.next(disk, &mut folder, &mut name)?.is_some() {
            last = last.max(number_of(name.as_str()).unwrap_or(0));
        }
    }
    Ok(last)
}
