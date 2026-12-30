//! A random idea (#88): the presets on the card are looked through, four are loaded, and
//! `proto/src/idea.rs` makes up the music. A part of groove.rs.

use core::fmt::Write;

use shokado_proto::exfat::Entry;
use shokado_proto::idea::{self, Picks, MOST_BYTES, PARTS};
use shokado_proto::wavetable::Dice;
use shokado_proto::{browse, preset};

use super::*;

impl Session {
    /// A new project with a few tracks made up.
    pub(super) fn random_idea(
        &mut self,
        time: &mut Millis,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        self.screens.say("Making something up...");
        self.draw_all();
        // When it is pressed is as good as chance.
        let mut dice = Dice::new(cortex_m::peripheral::DWT::cycle_count() ^ time.now());
        // All of them are looked at before the old project goes.
        let picks = choose(time, &mut dice)?;
        self.forget_sounds();
        self.project.clear();
        let mut found = [false; PARTS];
        for (part, found) in found.iter_mut().enumerate() {
            if !picks.found(part) {
                continue;
            }
            let path = picks.chosen[part];
            match self.load_preset(time, part, path.as_str(), say) {
                Ok(()) => *found = true,
                Err(why) => {
                    let _ = write!(say, "# groove {}: {why}\r\n", path.as_str());
                }
            }
        }
        idea::compose(self.project, &mut dice, found);
        self.opened("");
        // It is in no file, so it counts as unsaved work.
        (self.changes.idea, self.changes.changed) = (true, true);
        // Said now: the first full look at the project takes a while.
        self.changes.untouched = true;
        self.screens.say("A new idea: press Play");
        let _ = write!(say, "# groove ok: an idea\r\n");
        Ok(())
    }
}

/// Look through the folders of presets, and choose one for each part.
#[inline(never)]
fn choose(time: &mut Millis, dice: &mut Dice) -> Result<Picks, &'static str> {
    let (card, volume) = files::open_card(time)?;
    let mut picks = Picks::NONE;
    // Folders that are still to be looked into. Too big for the stack, so they are where
    // the names of a folder's files go when one is loaded, which isn't happening now.
    // Safe: the memory runs, and only one user of that part at a time.
    let Scratch {
        found: waiting,
        name,
        ..
    } = unsafe {
        core::ptr::write_bytes(SCRATCH as *mut u8, 0, size_of::<Scratch>());
        &mut *(SCRATCH as *mut Scratch)
    };
    waiting[0] = SamplePath::new(browse::FOLDER).ok_or("no folder")?;
    let mut count = 1;
    while count > 0 {
        count -= 1;
        let path = waiting[count];
        let mut disk = CardDisk::new(&card, time);
        let Some(mut folder) = volume.folder_at(&mut disk, path.as_str())? else {
            continue;
        };
        loop {
            let mut disk = CardDisk::new(&card, time);
            let Some(entry) = volume.next(&mut disk, &mut folder, name)? else {
                break;
            };
            let mut inner = Label::EMPTY;
            let _ = write!(inner, "{}/{}", path.as_str(), name.as_str());
            let Some(inner) = SamplePath::new(inner.as_str()) else {
                continue;
            };
            if entry.folder {
                if let Some(free) = waiting.get_mut(count) {
                    (*free, count) = (inner, count + 1);
                }
            } else if let Some(kind) = kind_of(time, &card, &volume, &entry, name.as_str())? {
                picks.offer(dice, inner, kind);
            }
            watchdog::feed();
        }
    }
    if (0..PARTS).any(|part| picks.found(part)) {
        Ok(picks)
    } else {
        Err("There are no presets to make an idea with")
    }
}

/// The kind of track that a file makes, if it is a preset that loads quickly.
fn kind_of(
    time: &mut Millis,
    card: &Card,
    volume: &Volume,
    entry: &Entry,
    name: &str,
) -> Result<Option<u8>, &'static str> {
    let ends = name.len().checked_sub(5).and_then(|at| name.get(at..));
    let preset = ends.is_some_and(|ending| ending.eq_ignore_ascii_case(".json"));
    // Macs leave files of their own next to the real ones.
    if !preset || name.starts_with('.') || entry.size == 0 || entry.size > MOST_BYTES {
        return Ok(None);
    }
    let file = files::read_file(time, card, volume, entry)?;
    Ok(preset::sniff(file))
}
