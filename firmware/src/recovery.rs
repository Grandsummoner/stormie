//! Unsaved work when the bento turns off: it goes into a file of its own, the project file
//! isn't touched, and the next time the groovebox starts it offers to bring the work back.

use super::*;

/// The most turns that a full look over the project takes.
const LOOKS: usize = size_of::<Project>() / 4 / CHECK + 1;

impl Session {
    /// If the project differs from the card, keep it in the recovery file.
    #[inline(never)]
    pub fn keep_unsaved(
        &mut self,
        time: &mut Millis,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        self.untry();
        // Volumes that were turned just before, or while it played.
        if self.settings_read && self.screens.volumes_wait(0) {
            self.save_volumes(time, say);
        }
        // All of it, from the start: the last full look may be from before the last change.
        (self.changes.at, self.changes.sum) = (0, 0);
        for _ in 0..LOOKS {
            self.changes.step();
            if self.changes.at == 0 {
                break;
            }
        }
        if !self.changes.changed {
            return Ok(());
        }
        // Safe: only saving uses this part of the memory, one file at a time.
        let bytes =
            unsafe { core::slice::from_raw_parts_mut(TEXT as *mut u8, project_file::TEXT_MAX) };
        let mut text = Text { bytes, len: 0 };
        let name = self.screens.project_name();
        let mut kept = Label::EMPTY;
        let _ = kept.write_str(name);
        self.screens
            .write_kept(self.project, Some(kept.as_str()), &mut text)
            .map_err(|_| "the project is too big")?;
        let len = text.len;
        watchdog::feed();
        let (card, volume) = files::open_card(time)?;
        let mut disk = CardDisk::new(&card, time);
        let name = project_file::RECOVERY;
        volume.save(&mut disk, FOLDER, name, &text.bytes[..len])?;
        let _ = write!(say, "# groove ok: kept unsaved work, {len} bytes\r\n");
        Ok(())
    }

    /// When the groovebox starts: ask about work that was kept.
    #[inline(never)]
    pub fn offer_recovery(&mut self, time: &mut Millis) -> Result<(), &'static str> {
        let (card, volume) = files::open_card(time)?;
        let mut disk = CardDisk::new(&card, time);
        let Some(mut folder) = volume.folder_at(&mut disk, FOLDER)? else {
            return Ok(());
        };
        let mut name = Name::new();
        while let Some(entry) = volume.next(&mut disk, &mut folder, &mut name)? {
            if entry.folder || !name.as_str().eq_ignore_ascii_case(project_file::RECOVERY) {
                continue;
            }
            if entry.size > 0 {
                let text = Self::project_text(time, (FOLDER, project_file::RECOVERY))?;
                self.screens
                    .offer_recovery(project_file::kept_name(text).as_str());
            }
            break;
        }
        Ok(())
    }

    /// Bring the kept work back, under the name it had, as unsaved work.
    #[inline(never)]
    pub(super) fn recover(
        &mut self,
        time: &mut Millis,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        self.screens.say("Loading...");
        self.draw_all();
        let mut name = Label::EMPTY;
        let text = Self::project_text(time, (FOLDER, project_file::RECOVERY))?;
        let _ = name.write_str(project_file::kept_name(text).as_str());
        let missing = self.read_project(time, (FOLDER, project_file::RECOVERY), say)?;
        self.opened(name.as_str());
        self.changes.recovered = true;
        self.screens.say("Brought back, not saved yet");
        let _ = write!(say, "# groove ok: recovered, {missing} missing\r\n");
        Ok(())
    }

    /// Empty the recovery file.
    #[inline(never)]
    pub(super) fn forget_recovery(&mut self, time: &mut Millis) -> Result<(), &'static str> {
        let (card, volume) = files::open_card(time)?;
        let mut disk = CardDisk::new(&card, time);
        volume.save(&mut disk, FOLDER, project_file::RECOVERY, &[])?;
        self.changes.recovered = false;
        Ok(())
    }
}
