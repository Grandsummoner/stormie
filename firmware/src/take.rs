//! Saving a recording of what was played (#69): `/record/Take 1.wav` and so on. A part of
//! groove.rs. The engine records it into the big memory, `proto/src/resample.rs`.

use core::fmt::Write;

use shokado_proto::resample::{self, FOLDER, HEADER, MOST_FRAMES};

use super::*;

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
        let mut last = 0;
        if let Some(mut folder) = volume.folder_at(&mut disk, FOLDER)? {
            let mut name = Name::new();
            while let Some(_entry) = volume.next(&mut disk, &mut folder, &mut name)? {
                last = last.max(resample::number_of(name.as_str()).unwrap_or(0));
            }
        }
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
}
