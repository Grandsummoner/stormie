//! The wavetables on the card that Random picks from, and the sounds it made before.

use crate::exfat::{Disk, Error, Folder, Name, Volume};
use crate::kit;
use crate::project::*;
use crate::wavetable::Dice;

/// Files right in here are wavetables.
pub const OURS: &str = "/Wavetables";
/// So are those in the folders in here: stock's presets, each with its own.
pub const STOCKS: &str = "/Patches/Wavetable";
/// What a stock preset sounds like, next to its wavetables.
const PREVIEW: &str = "preview.wav";
/// The most files that are remembered.
pub const FILES: usize = 384;
/// How many sounds Step back goes back.
const STEPS: usize = 8;

/// A sound that was on a track, with the files of its two tables.
#[derive(Clone, Copy)]
pub struct Sound {
    /// From 1. 0 is no sound.
    track: u8,
    pub own: [u16; OWN],
    pub slots: [Slot; 2],
    pub files: [SamplePath; 2],
}

/// Too big for a stack. All zeros is an empty one.
pub struct Tables {
    /// The card was looked through.
    pub looked: bool,
    files: [SamplePath; FILES],
    count: usize,
    /// The latest last.
    earlier: [Sound; STEPS],
}

impl Tables {
    /// Add a file, unless one of the same name is there: stock's presets share most of their
    /// tables, each with a copy of its own.
    pub fn add(&mut self, path: &str) {
        let name = |path: &str| path.rsplit('/').next().map_or(0, str::len);
        let own = &path[path.len() - name(path)..];
        let same = |file: &SamplePath| {
            let file = file.as_str();
            file[file.len() - name(file)..].eq_ignore_ascii_case(own)
        };
        let is_table = kit::is_sound(own) && !own.eq_ignore_ascii_case(PREVIEW);
        if !is_table || self.count == FILES || self.files[..self.count].iter().any(same) {
            return;
        }
        if let Some(path) = SamplePath::new(path) {
            self.files[self.count] = path;
            self.count += 1;
        }
    }

    /// Look through the card. Folders that aren't there are no trouble.
    pub fn look(&mut self, volume: &Volume, disk: &mut impl Disk) -> Result<(), Error> {
        self.count = 0;
        if let Some(mut folder) = volume.folder_at(disk, OURS)? {
            self.look_in(volume, disk, &mut folder, &[OURS])?;
        }
        if let Some(mut folder) = volume.folder_at(disk, STOCKS)? {
            let mut name = Name::new();
            while let Some(entry) = volume.next(disk, &mut folder, &mut name)? {
                if entry.folder && !name.as_str().starts_with('.') {
                    let mut inside = volume.open(&entry)?;
                    self.look_in(volume, disk, &mut inside, &[STOCKS, name.as_str()])?;
                }
            }
        }
        self.looked = true;
        Ok(())
    }

    fn look_in(
        &mut self,
        volume: &Volume,
        disk: &mut impl Disk,
        folder: &mut Folder,
        within: &[&str],
    ) -> Result<(), Error> {
        let mut name = Name::new();
        while let Some(entry) = volume.next(disk, folder, &mut name)? {
            if entry.folder {
                continue;
            }
            let mut bytes = [0; SAMPLE_PATH];
            let mut len = 0;
            let parts = within.iter().copied().chain([name.as_str()]);
            let mut fits = true;
            for (n, part) in parts.enumerate() {
                for piece in [if n > 0 { "/" } else { "" }, part] {
                    match bytes.get_mut(len..len + piece.len()) {
                        Some(to) => to.copy_from_slice(piece.as_bytes()),
                        None => fits = false,
                    }
                    len += piece.len();
                }
            }
            let path = bytes.get(..len).filter(|_| fits);
            if let Some(path) = path.and_then(|path| core::str::from_utf8(path).ok()) {
                self.add(path);
            }
        }
        Ok(())
    }

    pub fn count(&self) -> usize {
        self.count
    }

    /// Two files, different ones if there is more than one.
    pub fn pick(&self, dice: &mut Dice) -> Option<[SamplePath; 2]> {
        let last = self.count.checked_sub(1)? as u32;
        let first = dice.roll(0, last);
        let second = (first + dice.roll(last.min(1), last.max(1))) % (last + 1);
        Some([first, second].map(|n| self.files[n as usize]))
    }

    /// Remember the sound of a wavetable track, before it gets another.
    pub fn remember(&mut self, project: &Project, track: usize) {
        let from = &project.tracks[track];
        let slots = [from.slots[0], from.slots[1]];
        if from.kind != WAVETABLE || slots.iter().all(|slot| slot.sample == 0) {
            return;
        }
        let file = |slot: Slot| {
            let number = usize::from(slot.sample).checked_sub(1);
            number.map_or(SamplePath::EMPTY, |number| project.samples[number])
        };
        self.earlier.rotate_left(1);
        self.earlier[STEPS - 1] = Sound {
            track: track as u8 + 1,
            own: from.own,
            slots,
            files: slots.map(file),
        };
    }

    /// The last sound that this track had, which is then forgotten.
    pub fn step_back(&mut self, track: usize) -> Option<Sound> {
        let of_track = |sound: &Sound| usize::from(sound.track) == track + 1;
        let at = self.earlier.iter().rposition(of_track)?;
        let sound = self.earlier[at];
        self.earlier[at].track = 0;
        Some(sound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::boxed;

    fn empty() -> Box<Tables> {
        // Safe: numbers, arrays of them and a false.
        unsafe { Box::new_zeroed().assume_init() }
    }

    #[test]
    fn the_same_table_is_only_there_once() {
        let mut tables = empty();
        assert!(tables.pick(&mut Dice::new(1)).is_none());
        tables.add("/Patches/Wavetable/One/Saws.wav");
        tables.add("/Patches/Wavetable/Two/saws.WAV");
        tables.add("/Patches/Wavetable/Two/preview.wav");
        tables.add("/Patches/Wavetable/Two/patch.xml");
        assert_eq!(tables.count(), 1);
        let [first, second] = tables.pick(&mut Dice::new(1)).unwrap();
        assert_eq!(first.as_str(), second.as_str());
        tables.add("/Wavetables/Glass.wav");
        for seed in 0..50 {
            let [first, second] = tables.pick(&mut Dice::new(seed)).unwrap();
            assert_ne!(first.as_str(), second.as_str());
        }
    }

    #[test]
    fn stepping_back_is_for_each_track() {
        let mut tables = empty();
        let mut project = boxed();
        for name in ["/a.wav", "/b.wav"] {
            project.sample(name).unwrap();
        }
        for track in [2, 5] {
            project.tracks[track].kind = WAVETABLE;
            project.tracks[track].slots[0].sample = 2;
        }
        tables.remember(&project, 0);
        assert!(tables.step_back(0).is_none(), "it isn't a wavetable track");
        for speed in 0..20 {
            project.tracks[2].own[3] = speed;
            tables.remember(&project, 2);
        }
        assert!(tables.step_back(5).is_none());
        for speed in (12..20).rev() {
            let sound = tables.step_back(2).unwrap();
            assert_eq!(sound.own[3], speed);
            assert_eq!([0, 1].map(|n| sound.files[n].as_str()), ["/b.wav", ""]);
        }
        assert!(tables.step_back(2).is_none());
    }
}
