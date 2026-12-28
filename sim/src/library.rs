//! Presets in folders, as they would be on the SD card. A preset is a track's sounds. Here
//! they are made up, or are the folders of WAVs in the folder given on the command line.
//! Saved ones are gone when the window closes.

use std::path::{Path, PathBuf};

use shokado_proto::project::{Slot, DRUMS, GRANULAR, KEYS, OWN, SAMPLER, WAVETABLE};
use shokado_proto::ui::{Entry, PresetAsk};

use crate::machine::Sound;

/// One sound of a preset: its path on the card, the audio and the settings.
pub type Part = (String, Sound, Slot);

#[derive(Clone)]
pub enum Source {
    Made(Vec<Part>),
    /// A folder of WAVs on the PC.
    Folder(PathBuf),
}

#[derive(Clone)]
pub struct Preset {
    pub kind: u8,
    pub own: [u16; OWN],
    pub source: Source,
}

pub enum Item {
    Folder(String, Vec<Item>),
    Preset(String, Preset),
}

impl Item {
    pub fn name(&self) -> &str {
        match self {
            Self::Folder(name, _) | Self::Preset(name, _) => name,
        }
    }
}

/// The open folder and the place in it.
#[derive(Default)]
pub struct Library {
    top: Vec<Item>,
    /// Which item of each folder on the way down.
    path: Vec<usize>,
    pub at: usize,
}

/// What the screen shows of a folder.
pub struct Shelf {
    pub path: String,
    pub beside: Vec<String>,
    pub here: usize,
    pub entries: Vec<(String, Entry)>,
}

/// The items in the order the screen shows them: folders, then presets.
fn seen(items: &[Item]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|n| matches!(items[*n], Item::Preset(..)));
    order
}

/// The folder at the end of `path`.
fn inside<'a>(items: &'a [Item], path: &[usize]) -> &'a [Item] {
    path.iter().fold(items, |items, n| match items.get(*n) {
        Some(Item::Folder(_, inner)) => inner,
        _ => items,
    })
}

impl Library {
    pub fn new(top: Vec<Item>) -> Self {
        Self {
            top,
            path: Vec::new(),
            at: 0,
        }
    }

    fn open(&self) -> &[Item] {
        inside(&self.top, &self.path)
    }

    /// The folders next to the open one, as numbers of their parent's items.
    fn beside(&self) -> Vec<usize> {
        let parent = inside(&self.top, &self.path[..self.path.len().saturating_sub(1)]);
        (0..parent.len())
            .filter(|n| matches!(parent[*n], Item::Folder(..)))
            .collect()
    }

    pub fn shelf(&self) -> Shelf {
        let mut items = &self.top[..];
        let mut path = String::from("Presets");
        for n in &self.path {
            if let Some(Item::Folder(name, inner)) = items.get(*n) {
                path = format!("{path} > {name}");
                items = inner;
            }
        }
        let parent = inside(&self.top, &self.path[..self.path.len().saturating_sub(1)]);
        let (beside, here) = match self.path.last() {
            None => (vec!["Presets".to_string()], 0),
            Some(last) => {
                let folders = self.beside();
                let here = folders.iter().position(|n| n == last).unwrap_or(0);
                let names = folders.iter().map(|n| parent[*n].name().to_string());
                (names.collect(), here)
            }
        };
        let entries = seen(items)
            .into_iter()
            .map(|n| {
                let entry = match &items[n] {
                    Item::Folder(..) => Entry::Folder,
                    Item::Preset(_, preset) => match preset.kind {
                        KEYS => Entry::Multisample,
                        SAMPLER => Entry::Sampler,
                        GRANULAR => Entry::Granular,
                        WAVETABLE => Entry::Wavetable,
                        _ => Entry::Kit,
                    },
                };
                (items[n].name().to_string(), entry)
            })
            .collect();
        Shelf {
            path,
            beside,
            here,
            entries,
        }
    }

    /// The preset in this place of the open folder.
    pub fn preset(&self, entry: usize) -> Option<(&str, &Preset)> {
        let items = self.open();
        match &items[*seen(items).get(entry)?] {
            Item::Preset(name, preset) => Some((name, preset)),
            Item::Folder(..) => None,
        }
    }

    /// Move about. Loading and saving are not ours to do.
    pub fn walk(&mut self, ask: PresetAsk) {
        match ask {
            PresetAsk::Up => {
                if let Some(from) = self.path.pop() {
                    let entries = seen(self.open());
                    self.at = entries.iter().position(|n| *n == from).unwrap_or(0);
                }
            }
            PresetAsk::Into(entry) => {
                if let Some(&n) = seen(self.open()).get(entry) {
                    if matches!(self.open()[n], Item::Folder(..)) {
                        self.path.push(n);
                        self.at = 0;
                    }
                }
            }
            PresetAsk::Beside(number) => {
                let folder = self.beside().get(number).copied();
                if let (Some(last), Some(n)) = (self.path.last_mut(), folder) {
                    if *last != n {
                        (*last, self.at) = (n, 0);
                    }
                }
            }
            PresetAsk::Highlight(entry) => self.at = entry,
            _ => {}
        }
    }

    /// Is there a preset of this name in the open folder?
    pub fn has(&self, name: &str) -> bool {
        self.open().iter().any(|item| item.name() == name)
    }

    /// Put a preset in the open folder, over one of the same name.
    pub fn put(&mut self, name: String, preset: Preset) {
        let path = self.path.clone();
        let mut items = &mut self.top;
        for n in path {
            let Item::Folder(_, inner) = &mut items[n] else {
                return;
            };
            items = inner;
        }
        let new = Item::Preset(name, preset);
        match items.iter_mut().find(|item| item.name() == new.name()) {
            Some(old) => *old = new,
            None => items.push(new),
        }
    }
}

/// The folders under `folder`. One with WAVs in it is a preset: of keys when its files name
/// their notes, else of drums.
pub fn from_folder(folder: &Path) -> Vec<Item> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.is_dir())
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let name = name.into_owned();
            let files = crate::machine::sounds_in(&path).unwrap_or_default();
            if files.is_empty() {
                Item::Folder(name, from_folder(&path))
            } else {
                let keys = files.iter().all(|file| {
                    shokado_proto::sample::note_in_name(&file.to_string_lossy()).is_some()
                });
                let source = Source::Folder(path);
                let kind = if keys { KEYS } else { DRUMS };
                let own = [0; OWN];
                Item::Preset(name, Preset { kind, own, source })
            }
        })
        .collect()
}
