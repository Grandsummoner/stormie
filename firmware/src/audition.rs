//! The preset browser's work on a track (docs/shokado/ux.md, "Presets"): while nothing else
//! plays, the pads play the highlighted preset, and "Save here" keeps the track's sounds as a
//! preset. A part of groove.rs.

use core::fmt::Write;

use shokado_proto::ui::{PresetAsk, Request, Text as Label};
use shokado_proto::{exfat, preset};

use super::*;

/// The highlight has to rest this long before its preset is loaded.
const REST_MS: u32 = 300;
/// A preset on a track: which one, and on which track.
type Wanted = (usize, SamplePath);

/// What a track was before a preset was tried on it. Its sounds are at [`OWN_SLOTS`].
#[derive(Clone, Copy)]
struct Own {
    track: usize,
    kind: u8,
    voicing: u8,
    glide: u16,
    settings: [u16; OWN],
    preset: SamplePath,
    /// All of the preset is on the track, so that loading it has nothing left to do.
    complete: bool,
}

#[derive(Default)]
pub(super) struct Audition {
    /// What the browser highlights for the pads to play.
    wanted: Option<Wanted>,
    since: u32,
    /// Loading it was asked for.
    asked: bool,
    own: Option<Own>,
    /// Samples that only a trial used are still in memory.
    left_over: bool,
}

impl Audition {
    /// A track has other sounds than the project's for the moment.
    pub(super) fn holds_a_track(&self) -> bool {
        self.own.is_some()
    }

    /// The preset that was last loaded to be tried has every sound on the track.
    pub(super) fn all_loaded(&mut self) {
        if let Some(own) = &mut self.own {
            own.complete = true;
        }
    }
}

impl Session {
    /// What the pads should play now, if it isn't what they do.
    fn wanted(&self) -> Option<Wanted> {
        if self.engine.playing() {
            return None;
        }
        let (track, _) = self.screens.audition()?;
        // Safe: only the preset browser uses that memory, and there is only one session.
        let shelf = unsafe { &*(SHELF as *const Shelf) };
        Some((track, self.browser.preset(shelf)?))
    }

    /// Call often. Puts the track's own sounds back as soon as the highlight moves on, and
    /// asks for the next preset once it rests.
    pub(super) fn audition(&mut self, now: u32) -> Option<Request> {
        let wanted = self.wanted();
        let same = match (&wanted, &self.trying.wanted) {
            (Some(new), Some(old)) => new.0 == old.0 && new.1.as_str() == old.1.as_str(),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.untry();
            (self.trying.wanted, self.trying.since) = (wanted, now);
        }
        let rested = now.wrapping_sub(self.trying.since) >= REST_MS;
        if self.trying.wanted.is_some() && !self.trying.asked && rested {
            self.trying.asked = true;
            return Some(Request::Preset(PresetAsk::Try));
        }
        None
    }

    /// Put a track's own sounds back, if a preset was on trial there.
    pub(super) fn untry(&mut self) {
        (self.trying.wanted, self.trying.asked) = (None, false);
        if let Some(own) = self.trying.own.take() {
            self.rest_screen();
            self.engine.cut_track(own.track);
            self.screens.new_sounds(own.track);
            let track = &mut self.project.tracks[own.track];
            // Safe: written when the trial began, and only that uses this memory.
            let slots = unsafe { &*(OWN_SLOTS as *const [Slot; SOUNDS]) };
            track.slots.copy_from_slice(slots);
            (track.kind, track.voicing, track.glide) = (own.kind, own.voicing, own.glide);
            (track.own, track.preset) = (own.settings, own.preset);
            self.trying.left_over = true;
        }
        // Forgetting samples moves others, which must not be sounding. While the sequencer
        // plays they stay until another time.
        if self.trying.left_over && !self.engine.playing() {
            self.rest_screen();
            self.engine.cut();
            self.state.used = kit::tidy(self.project, self.bank, self.pool);
            self.trying.left_over = false;
        }
    }

    /// Keep a track's sounds aside and leave it empty, without forgetting their samples.
    pub(super) fn set_aside(&mut self, track: usize, kind: u8) {
        self.rest_screen();
        self.engine.cut_track(track);
        self.screens.new_sounds(track);
        let to = &mut self.project.tracks[track];
        // Safe: only this and `untry` use that memory, one after the other.
        let slots = unsafe { &mut *(OWN_SLOTS as *mut [Slot; SOUNDS]) };
        slots.copy_from_slice(&to.slots);
        self.trying.own = Some(Own {
            track,
            kind: to.kind,
            voicing: to.voicing,
            glide: to.glide,
            settings: to.own,
            preset: to.preset,
            complete: false,
        });
        to.slots.fill(Slot::EMPTY);
        to.preset = SamplePath::EMPTY;
        (to.kind, to.voicing, to.glide) = (kind, POLY, 0);
        to.own = instrument::usual(kind);
    }

    /// Load the highlighted preset for the pads to play.
    pub(super) fn try_preset(
        &mut self,
        time: &mut Millis,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        let Some((track, path)) = self.trying.wanted else {
            return Ok(());
        };
        self.screens.say("Loading...");
        self.draw_all();
        let keys = self.screens.pad_keys(self.project, track);
        self.load_preset(time, track, path.as_str(), Some(keys), say)?;
        self.screens.say("On the pads");
        Ok(())
    }

    /// "Load" for a preset that is on trial and whole: it only has to stay. False if it has
    /// to be loaded, which then starts from the track's own sounds.
    pub(super) fn keep_trial(&mut self, path: &str) -> bool {
        let track = self.screens.track();
        let trial = self.trying.wanted.filter(|wanted| {
            wanted.0 == track
                && wanted.1.as_str() == path
                && self.trying.own.is_some_and(|own| own.complete)
        });
        if trial.is_none() {
            self.untry();
            return false;
        }
        (self.trying.own, self.trying.wanted, self.trying.asked) = (None, None, false);
        self.rest_screen();
        self.engine.cut();
        self.state.used = kit::tidy(self.project, self.bank, self.pool);
        true
    }

    /// "Save here": the track's sounds as a preset file in the open folder. For a name that
    /// is taken the screens ask first, then this is called again with the answer.
    pub(super) fn save_preset(
        &mut self,
        time: &mut Millis,
        ask: PresetAsk,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        self.untry();
        let track = self.screens.track();
        let (card, volume) = files::open_card(time)?;
        let mut disk = CardDisk::new(&card, time);
        let folder = SamplePath::new(self.browser.folder()).ok_or("that path is too long")?;
        let folder = folder.as_str();

        let mut name = Label::EMPTY;
        let mut typed = Label::EMPTY;
        let _ = typed.write_str(self.screens.typed_name());
        let _ = name.write_str(typed.as_str());
        let mut there = place_of(&volume, &mut disk, folder, name.as_str())?;
        if there != Place::Free {
            match ask {
                PresetAsk::Replace => {}
                PresetAsk::KeepBoth => {
                    let mut number = 2;
                    while there != Place::Free {
                        name = Label::EMPTY;
                        let _ = write!(name, "{} {number}", typed.as_str());
                        there = place_of(&volume, &mut disk, folder, name.as_str())?;
                        number += 1;
                        if number > 100 {
                            return Err("too many presets of that name");
                        }
                    }
                }
                _ => {
                    self.screens.preset_taken(name.as_str());
                    return Ok(());
                }
            }
        }

        // A preset that is a folder of its own stays one.
        let mut bytes = [0; SAMPLE_PATH];
        let mut within = Text {
            bytes: &mut bytes,
            len: 0,
        };
        let fits = if there == Place::OwnFolder {
            write!(within, "{folder}/{}", name.as_str())
        } else {
            write!(within, "{folder}")
        };
        fits.map_err(|_| "that path is too long")?;
        let len = within.len;
        let within = core::str::from_utf8(&bytes[..len]).map_err(|_| "that name doesn't work")?;
        let mut file = [0; 64];
        let mut file_name = Text {
            bytes: &mut file,
            len: 0,
        };
        write!(file_name, "{}.json", name.as_str()).map_err(|_| "that name is too long")?;
        let len = file_name.len;
        let file = core::str::from_utf8(&file[..len]).map_err(|_| "that name doesn't work")?;

        // Safe: only loading and saving use this part of the memory, one at a time.
        let bytes =
            unsafe { core::slice::from_raw_parts_mut(TEXT as *mut u8, project_file::TEXT_MAX) };
        let mut text = Text { bytes, len: 0 };
        let project = &*self.project;
        let sounds = &project.tracks[track];
        preset::write(sounds, &project.samples, self.bank, within, &mut text)?;
        let len = text.len;
        watchdog::feed();
        volume.save(&mut disk, within, file, &text.bytes[..len])?;
        // The track is that preset now.
        let mut path = Label::EMPTY;
        let _ = write!(path, "{within}/{file}");
        self.project.tracks[track].preset =
            SamplePath::new(path.as_str()).unwrap_or(SamplePath::EMPTY);
        let _ = write!(say, "# groove ok: saved {within}/{file}, {len} bytes\r\n");

        // Read the folder again, and highlight what was saved.
        // Safe: only the preset browser uses that memory, and there is only one session.
        let shelf = unsafe { &mut *(SHELF as *mut Shelf) };
        self.browser
            .walk(PresetAsk::Show, &volume, &mut disk, shelf)?;
        let saved = |item: &shokado_proto::browse::Item| item.name.as_str() == name.as_str();
        if let Some(at) = shelf.entries[..shelf.count].iter().position(saved) {
            self.browser.at = at;
        }
        self.browser.show(shelf, true, self.screens);
        let mut message = Label::EMPTY;
        let _ = write!(message, "Saved {}", name.as_str());
        self.screens.say(message.as_str());
        Ok(())
    }
}

/// Whether a folder already has a preset of this name, and as what.
#[derive(PartialEq, Eq)]
enum Place {
    Free,
    /// As a file.
    File,
    /// As a folder with a preset file of its own name in it.
    OwnFolder,
}

fn place_of(
    volume: &Volume,
    disk: &mut CardDisk,
    folder: &str,
    name: &str,
) -> Result<Place, &'static str> {
    let mut bytes = [0; 2 * SAMPLE_PATH];
    let mut path = Text {
        bytes: &mut bytes,
        len: 0,
    };
    write!(path, "{folder}/{name}/{name}.json").map_err(|_| "that path is too long")?;
    let len = path.len;
    let own = core::str::from_utf8(&bytes[..len]).map_err(|_| "that name doesn't work")?;
    if there(volume, disk, own)? {
        return Ok(Place::OwnFolder);
    }
    let mut path = Text {
        bytes: &mut bytes,
        len: 0,
    };
    write!(path, "{folder}/{name}.json").map_err(|_| "that path is too long")?;
    let len = path.len;
    let file = core::str::from_utf8(&bytes[..len]).map_err(|_| "that name doesn't work")?;
    Ok(if there(volume, disk, file)? {
        Place::File
    } else {
        Place::Free
    })
}

fn there(volume: &Volume, disk: &mut CardDisk, path: &str) -> Result<bool, &'static str> {
    match volume.find(disk, path) {
        Ok(found) => Ok(found.is_some()),
        Err(exfat::NOT_FOUND) => Ok(false),
        Err(why) => Err(why),
    }
}
