//! The card's folders as the browser shows them: the presets, all of them in `/Presets`, or
//! the single samples, which are anywhere else (#55). A preset is a preset file
//! (docs/shokado/formats.md), or a folder with one of the folder's own name in it.

use core::cmp::Ordering;

use crate::exfat::{Disk, Entry as File, Error, Name, Volume, NOT_FOUND};
use crate::project::{SamplePath, DRUMS, GRANULAR, SAMPLER, SAMPLE_PATH, WAVETABLE};
use crate::ui::{Entry, Listing, PresetAsk, Ui, BESIDE, ENTRIES};
use crate::{kit, preset};

/// Where all presets are. The browser never leaves it, and nothing reads or writes a preset
/// anywhere else (#104).
pub const FOLDER: &str = "/Presets";
const ENDING: &str = ".json";
/// Folders at the top of the card that hold no samples of the user's (#104).
const NOT_SAMPLES: [&str; 3] = ["Presets", "Projects", "Shokado"];

/// One thing in the open folder.
#[derive(Debug, Clone, Copy)]
pub struct Item {
    /// A folder's name, or a preset's without the ending of its file.
    pub name: SamplePath,
    pub kind: Entry,
    /// A preset whose file is in a folder of the same name.
    in_folder: bool,
}

/// The open folder as it was last read, with the folders next to it. Too big for a stack.
/// All zeros is an empty one.
pub struct Shelf {
    pub entries: [Item; ENTRIES],
    pub count: usize,
    pub beside: [SamplePath; BESIDE],
    pub beside_count: usize,
    /// Which of those beside is the open one.
    pub here: usize,
    /// There is more in the folder than is kept.
    pub more: bool,
    name: Name,
    within: Name,
}

/// Where in the card's folders the browser is.
#[derive(Debug, Clone, Copy)]
pub struct Browser {
    /// Like "/Presets/Mine".
    folder: SamplePath,
    /// The highlighted entry.
    pub at: usize,
    opened: bool,
    /// It goes through the samples, not the presets.
    samples: bool,
    /// Where it was among the others.
    other: (SamplePath, usize, bool),
}

impl Browser {
    pub const NEW: Self = Self {
        folder: SamplePath::EMPTY,
        at: 0,
        opened: false,
        samples: false,
        other: (SamplePath::EMPTY, 0, false),
    };

    /// Go through the samples or through the presets, from where it last was there.
    pub fn turn_to(&mut self, samples: bool) {
        if self.samples != samples {
            self.samples = samples;
            let was = (self.folder, self.at, self.opened);
            (self.folder, self.at, self.opened) = self.other;
            self.other = was;
        }
    }

    pub fn samples(&self) -> bool {
        self.samples
    }

    /// The folder that it doesn't leave. The samples start at the card's root.
    fn top(&self) -> &'static str {
        if self.samples {
            ""
        } else {
            FOLDER
        }
    }

    /// Do what moves about ask for, and read what is then open.
    pub fn walk(
        &mut self,
        ask: PresetAsk,
        volume: &Volume,
        disk: &mut impl Disk,
        shelf: &mut Shelf,
    ) -> Result<(), Error> {
        let mut from = SamplePath::EMPTY;
        match ask {
            PresetAsk::Show if !self.opened => {
                self.folder = SamplePath::new(self.top()).unwrap_or(SamplePath::EMPTY);
                self.opened = true;
            }
            PresetAsk::Show => {}
            PresetAsk::Up if self.folder.as_str().eq_ignore_ascii_case(self.top()) => return Ok(()),
            PresetAsk::Up => {
                let (parent, name) = split(self.folder.as_str());
                from = join(&[name]).unwrap_or(SamplePath::EMPTY);
                self.folder = join(&[parent]).unwrap_or(SamplePath::EMPTY);
                self.at = 0;
            }
            PresetAsk::Into(n) => {
                let entry = shelf.entries[..shelf.count].get(n);
                let Some(entry) = entry.filter(|entry| entry.kind == Entry::Folder) else {
                    return Ok(());
                };
                let folder = join(&[self.folder.as_str(), "/", entry.name.as_str()]);
                self.folder = folder.ok_or("that path is too long")?;
                self.at = 0;
            }
            PresetAsk::Beside(n) => {
                let (parent, name) = split(self.folder.as_str());
                let next = shelf.beside[..shelf.beside_count].get(n);
                let Some(next) = next.filter(|next| !name.is_empty() && next.as_str() != name)
                else {
                    return Ok(());
                };
                let folder = join(&[parent, "/", next.as_str()]);
                self.folder = folder.ok_or("that path is too long")?;
                self.at = 0;
            }
            _ => return Ok(()),
        }
        let mut read = shelf.read(volume, disk, self.folder.as_str(), self.samples);
        if read == Err(NOT_FOUND) {
            // Another card, or the folder is gone.
            let top = SamplePath::new(self.top()).unwrap_or(SamplePath::EMPTY);
            (self.folder, self.at) = (top, 0);
            read = shelf.read(volume, disk, self.top(), self.samples);
        }
        if read == Err(NOT_FOUND) {
            // No presets on this card yet. Saving one makes the folder.
            read = Ok(());
        }
        if !from.as_str().is_empty() {
            let came = |entry: &Item| entry.name.as_str() == from.as_str();
            self.at = shelf.entries[..shelf.count]
                .iter()
                .position(came)
                .unwrap_or(0);
        }
        self.at = self.at.min(shelf.count.saturating_sub(1));
        read
    }

    /// The open folder, like "/Presets/Mine".
    pub fn folder(&self) -> &str {
        self.folder.as_str()
    }

    /// The file of the highlighted entry, if that is a preset or a sample.
    pub fn preset(&self, shelf: &Shelf) -> Option<SamplePath> {
        let entry = shelf.entries[..shelf.count].get(self.at)?;
        if entry.kind == Entry::Folder {
            return None;
        }
        let (folder, name) = (self.folder.as_str(), entry.name.as_str());
        if entry.kind == Entry::Sample {
            join(&[folder, "/", name])
        } else if entry.in_folder {
            join(&[folder, "/", name, "/", name, ENDING])
        } else {
            join(&[folder, "/", name, ENDING])
        }
    }

    /// Give the screens what was read. `tries`: the pads play the highlighted entry.
    pub fn show(&self, shelf: &Shelf, tries: bool, ui: &mut Ui) {
        let path = self.folder.as_str().trim_start_matches('/');
        // Filled where they are: `from_fn` builds a second copy, which the stack has no
        // room for.
        let mut beside = [""; BESIDE];
        for (to, from) in beside.iter_mut().zip(&shelf.beside) {
            *to = from.as_str();
        }
        let mut entries = [("", Entry::Folder); ENTRIES];
        for (to, from) in entries.iter_mut().zip(&shelf.entries) {
            *to = (from.name.as_str(), from.kind);
        }
        ui.set_presets(&Listing {
            path: if path.is_empty() { "Card" } else { path },
            beside: &beside[..shelf.beside_count],
            here: shelf.here,
            entries: &entries[..shelf.count],
            at: self.at,
            tries,
        });
    }
}

impl Shelf {
    /// Read the folder at `path`, and the folders next to it: its presets, or its samples.
    pub fn read(
        &mut self,
        volume: &Volume,
        disk: &mut impl Disk,
        path: &str,
        samples: bool,
    ) -> Result<(), Error> {
        (self.count, self.beside_count, self.here, self.more) = (0, 0, 0, false);
        let (parent, open) = split(path);
        if is_top(path, samples) {
            let open = if samples { "Card" } else { open };
            self.beside[0] = join(&[open]).unwrap_or(SamplePath::EMPTY);
            self.beside_count = 1;
        } else {
            self.read_beside(volume, disk, parent, samples)?;
            let here = self.beside[..self.beside_count]
                .iter()
                .position(|name| name.as_str().eq_ignore_ascii_case(open));
            self.here = here.unwrap_or(0);
        }

        let mut folder = volume.folder_at(disk, path)?.ok_or(NOT_FOUND)?;
        while let Some(file) = volume.next(disk, &mut folder, &mut self.name)? {
            let name = self.name.as_str();
            if hidden(name) || (samples && path.is_empty() && kept_apart(name)) {
                continue;
            }
            let found = if samples {
                let kind = match (file.folder, kit::is_sound(name)) {
                    (true, _) => Some(Entry::Folder),
                    (false, true) => Some(Entry::Sample),
                    (false, false) => None,
                };
                kind.and_then(|kind| join(&[name]).map(|name| (name, kind, false)))
            } else if file.folder {
                match kind_inside(volume, disk, &file, name, &mut self.within)? {
                    Some(kind) => join(&[name]).map(|name| (name, kind, true)),
                    None => join(&[name]).map(|name| (name, Entry::Folder, false)),
                }
            } else {
                match stem(name) {
                    Some(stem) => kind_of(volume, disk, &file)?
                        .and_then(|kind| join(&[stem]).map(|name| (name, kind, false))),
                    None => None,
                }
            };
            let Some((name, kind, in_folder)) = found else {
                continue;
            };
            let Some(entry) = self.entries.get_mut(self.count) else {
                self.more = true;
                break;
            };
            *entry = Item {
                name,
                kind,
                in_folder,
            };
            self.count += 1;
        }
        self.entries[..self.count].sort_unstable_by(before);
        Ok(())
    }

    /// The folders in `parent`, without those that are presets.
    fn read_beside(
        &mut self,
        volume: &Volume,
        disk: &mut impl Disk,
        parent: &str,
        samples: bool,
    ) -> Result<(), Error> {
        let mut folder = volume.folder_at(disk, parent)?.ok_or(NOT_FOUND)?;
        while let Some(file) = volume.next(disk, &mut folder, &mut self.name)? {
            let name = self.name.as_str();
            let apart = samples && parent.is_empty() && kept_apart(name);
            if !file.folder || hidden(name) || apart {
                continue;
            }
            if !samples && kind_inside(volume, disk, &file, name, &mut self.within)?.is_some() {
                continue;
            }
            let Some(place) = self.beside.get_mut(self.beside_count) else {
                break;
            };
            if let Some(name) = join(&[name]) {
                *place = name;
                self.beside_count += 1;
            }
        }
        self.beside[..self.beside_count]
            .sort_unstable_by(|left, right| kit::order(left.as_str(), right.as_str()));
        Ok(())
    }
}

fn is_top(path: &str, samples: bool) -> bool {
    path.eq_ignore_ascii_case(if samples { "" } else { FOLDER })
}

fn kept_apart(name: &str) -> bool {
    NOT_SAMPLES
        .iter()
        .any(|apart| name.eq_ignore_ascii_case(apart))
}

/// Whether a preset may be read or written there.
pub fn holds(path: &str) -> bool {
    path.split_at_checked(FOLDER.len())
        .is_some_and(|(folder, rest)| is_top(folder, false) && rest.starts_with('/'))
}

/// Folders first, then by name as people count.
fn before(left: &Item, right: &Item) -> Ordering {
    let preset = |item: &Item| item.kind != Entry::Folder;
    preset(left)
        .cmp(&preset(right))
        .then_with(|| kit::order(left.name.as_str(), right.name.as_str()))
}

fn hidden(name: &str) -> bool {
    name.starts_with('.') || name.eq_ignore_ascii_case("System Volume Information")
}

/// The name of a preset file without its ending.
fn stem(name: &str) -> Option<&str> {
    let at = name.len().checked_sub(ENDING.len())?;
    let ending = name.get(at..)?;
    ending.eq_ignore_ascii_case(ENDING).then(|| &name[..at])
}

/// The folder of a path and the name in it. The top folder has neither.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", ""))
}

fn join(parts: &[&str]) -> Option<SamplePath> {
    let mut bytes = [0; SAMPLE_PATH];
    let mut len = 0;
    for part in parts {
        bytes
            .get_mut(len..len + part.len())?
            .copy_from_slice(part.as_bytes());
        len += part.len();
    }
    SamplePath::new(core::str::from_utf8(&bytes[..len]).ok()?)
}

/// What a preset file makes, from its start. None for other files.
fn kind_of(volume: &Volume, disk: &mut impl Disk, file: &File) -> Result<Option<Entry>, Error> {
    let mut pieces = volume.pieces(file)?;
    let Some((block, _)) = volume.piece(disk, &mut pieces, 1)? else {
        return Ok(None);
    };
    let start = disk.read(block)?;
    let len = start.len().min(file.size as usize);
    Ok(preset::sniff(&start[..len]).map(|kind| match kind {
        DRUMS => Entry::Kit,
        SAMPLER => Entry::Sampler,
        GRANULAR => Entry::Granular,
        WAVETABLE => Entry::Wavetable,
        _ => Entry::Multisample,
    }))
}

/// The kind of the preset that a folder is, if it has a preset file of its own name.
fn kind_inside(
    volume: &Volume,
    disk: &mut impl Disk,
    folder: &File,
    name: &str,
    found: &mut Name,
) -> Result<Option<Entry>, Error> {
    let mut inside = volume.open(folder)?;
    while let Some(file) = volume.next(disk, &mut inside, found)? {
        let own = stem(found.as_str()).is_some_and(|stem| stem.eq_ignore_ascii_case(name));
        if own && !file.folder {
            return kind_of(volume, disk, &file);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_only_in_their_folder() {
        for path in ["/Presets/Kit.json", "/presets/Mine/Soft/Soft.json"] {
            assert!(holds(path), "{path}");
        }
        for path in [
            "/Patches/Kit.json",
            "/Presets",
            "/Presets.json",
            "/Presets 2/Kit.json",
            "/Kits/Presets/Kit.json",
            "",
            "/Prés",
        ] {
            assert!(!holds(path), "{path}");
        }
    }
}
