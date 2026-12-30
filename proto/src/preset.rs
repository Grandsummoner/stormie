//! A preset of any kind of instrument (docs/shokado/formats.md) as the sounds of a track.

use core::fmt;

use crate::engine::{Bank, SampleInfo};
use crate::instrument;
use crate::json::{Error, Json};
use crate::project::*;

const NEWER: Error = "that is from a newer Shokado";
/// Longest name of a sample's file in a preset.
const SAMPLE_NAME: usize = SAMPLE_PATH;

/// What each kind of preset is called in its file, and the list of its sounds there.
pub(crate) const KINDS: [(u8, &str, &str); 7] = [
    (DRUMS, "drumkit", "pads"),
    (KEYS, "multisample", "zones"),
    (SAMPLER, "sampler", "slices"),
    (GRANULAR, "granular", "sounds"),
    (WAVETABLE, "wavetable", "oscillators"),
    (RINGS, "rings", "sounds"),
    (PLAITS, "plaits", "sounds"),
];

/// One pad or zone of a preset.
pub struct Part<'a> {
    /// The pad, from 0, or the zone's number.
    pub place: usize,
    /// The file: a full path, or one from the preset's folder.
    pub sample: &'a str,
    /// Everything but which sample it is.
    pub slot: Slot,
    /// Play the file from this frame, and only to that one.
    pub start: u32,
    pub end: Option<u32>,
    /// First frame of the loop, and the one behind it.
    pub repeat: Option<(u32, u32)>,
}

/// What a preset makes of a track, besides its sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instrument {
    pub kind: u8,
    /// `POLY`, `MONO` or `LEGATO`.
    pub voicing: u8,
    /// Milliseconds.
    pub glide: u16,
    /// Settings of this kind of instrument, see [`crate::instrument`].
    pub own: [u16; OWN],
}

/// The kind of track a preset file makes, from its first bytes, without reading it all.
/// None for other files. The `shokado` field has to be near the start, where we write it.
pub fn sniff(start: &[u8]) -> Option<u8> {
    const FIELD: &[u8] = b"\"shokado\"";
    let at = start.windows(FIELD.len()).position(|part| part == FIELD)?;
    let rest = start[at + FIELD.len()..].trim_ascii_start();
    let value = rest.strip_prefix(b":")?.trim_ascii_start();
    let value = value.strip_prefix(b"\"")?;
    let word = value.split(|byte| *byte == b'"').next()?;
    let known = KINDS.iter().find(|kind| kind.1.as_bytes() == word)?;
    Some(known.0)
}

/// Gives `part` each sound of the preset, in the file's order. Returns what the track is.
/// To see whether the whole file is good before changing anything, read it once for nothing.
pub fn read(
    text: &str,
    mut part: impl FnMut(Part) -> Result<(), Error>,
) -> Result<Instrument, Error> {
    let (instrument, common) = header(text)?;
    let kind = instrument.kind;
    let listed = list_of(kind);
    let mut count = 0;
    let mut taken = [0; PADS];
    Json::new(text).object(|json, name| {
        if name != listed {
            return json.skip();
        }
        json.array(|json| {
            let mut sample = [0; SAMPLE_NAME];
            let mut length = 0;
            let mut found = Part {
                place: count,
                sample: "",
                slot: common,
                start: 0,
                end: None,
                repeat: None,
            };
            let mut pad = None;
            json.object(|json, name| match name {
                "sample" => {
                    length = json.string(&mut sample)?.len();
                    Ok(())
                }
                "pad" => {
                    pad = Some(json.number()? as usize);
                    Ok(())
                }
                "start" => {
                    found.start = json.number()? as u32;
                    Ok(())
                }
                "end" => {
                    found.end = Some(json.number()? as u32);
                    Ok(())
                }
                "loop" => {
                    let [start, end] = pair(json)?;
                    found.repeat = Some((start as u32, end as u32));
                    Ok(())
                }
                _ => setting(json, name, &mut found.slot),
            })?;
            found.sample = core::str::from_utf8(&sample[..length]).unwrap_or("");
            if kind == DRUMS {
                let pad = pad.filter(|pad| (1..=PADS).contains(pad));
                let pad = pad.ok_or("a pad without a number from 1 to 16")? - 1;
                // A pad that is named again has one more sound that takes its turn (#67),
                // [`PADS`] further on.
                found.place = pad + PADS * taken[pad];
                taken[pad] += usize::from(!found.sample.is_empty());
            }
            count += 1;
            if found.sample.is_empty() {
                return Ok(());
            }
            part(found)
        })
    })?;
    Ok(instrument)
}

fn list_of(kind: u8) -> &'static str {
    let known = KINDS.iter().find(|known| known.0 == kind);
    known.map_or("", |known| known.2)
}

/// The instrument, and the settings that all its sounds start from. A first look through
/// the file, as fields may come in any order.
fn header(text: &str) -> Result<(Instrument, Slot), Error> {
    let mut kind = None;
    // A multisample is played while held, unless it says otherwise.
    let mut multisample = Slot {
        mode: GATE,
        ..Slot::EMPTY
    };
    let mut version = 0.0;
    let (mut voices, mut voicing, mut glide) = (0.0, None, 0.0);
    // Their names depend on the kind, which may only come after them.
    let mut own = [None; KINDS.len()];
    Json::new(text).object(|json, name| match name {
        "voices" => {
            voices = json.number()?;
            Ok(())
        }
        "voicing" => {
            let mut word = [0; 16];
            voicing = match json.string(&mut word)? {
                "mono" => Some(MONO),
                "legato" => Some(LEGATO),
                _ => Some(POLY),
            };
            Ok(())
        }
        "glide_ms" => {
            glide = json.number()?;
            Ok(())
        }
        "shokado" => {
            let mut word = [0; 16];
            let word = json.string(&mut word)?;
            kind = KINDS.iter().find(|kind| kind.1 == word).map(|kind| kind.0);
            Ok(())
        }
        "version" => {
            version = json.number()?;
            Ok(())
        }
        "settings" => settings(json, &mut own),
        _ if KINDS.iter().any(|kind| kind.2 == name) => json.skip(),
        _ => setting(json, name, &mut multisample),
    })?;
    let kind = kind.ok_or("that is not a preset")?;
    if version != 1.0 {
        return Err(NEWER);
    }
    // A multisample's settings are for all of it, a kit has them on each pad.
    let common = if kind != DRUMS {
        multisample
    } else {
        Slot::EMPTY
    };
    let one = if voices == 1.0 { MONO } else { POLY };
    let instrument = Instrument {
        kind,
        voicing: match pads(kind) {
            0 => voicing.unwrap_or(one),
            _ => POLY,
        },
        glide: within(glide, 0.0, 2000.0) as u16,
        own: own[usize::from(kind)].unwrap_or(instrument::usual(kind)),
    };
    Ok((instrument, common))
}

/// The settings of the kind of instrument. Each name is looked up for every kind, as we may
/// not know yet which one it is.
fn settings(json: &mut Json, own: &mut [Option<[u16; OWN]>; KINDS.len()]) -> Result<(), Error> {
    json.object(|json, name| {
        let mut value = None;
        for (at, own) in own.iter_mut().enumerate() {
            let kind = KINDS[at].0;
            let names = instrument::names(kind);
            let Some(which) = names.iter().position(|known| *known == name) else {
                continue;
            };
            let value = match value {
                Some(value) => value,
                None => *value.insert(json.number()?),
            };
            let most = f64::from(instrument::most(kind, which));
            let own = own.get_or_insert(instrument::usual(kind));
            own[which] = within(value, 0.0, most) as u16;
        }
        match value {
            Some(_) => Ok(()),
            None => json.skip(),
        }
    })
}

pub(crate) fn pair(json: &mut Json) -> Result<[f64; 2], Error> {
    let mut values = [0.0; 2];
    let mut count = 0;
    json.array(|json| {
        let value = json.number()?;
        *values.get_mut(count).ok_or("too many numbers")? = value;
        count += 1;
        Ok(())
    })?;
    Ok(values)
}

fn within(value: f64, low: f64, high: f64) -> f64 {
    value.clamp(low, high)
}

/// One field of a pad, a zone or a multisample. Fields we don't know are skipped.
pub(crate) fn setting(json: &mut Json, name: &str, slot: &mut Slot) -> Result<(), Error> {
    let byte = |value| within(value, 0.0, 127.0) as u8;
    match name {
        "gain_db" => slot.volume = volume(json.number()?),
        "pan" => slot.pan = within(json.number()?, -100.0, 100.0) as i8,
        "loop_fade" => slot.loop_fade = within(json.number()?, 0.0, 100.0) as u8,
        "tune_cents" => slot.tune = within(json.number()?, -4800.0, 4800.0) as i16,
        "choke" => slot.choke = byte(json.number()?),
        "root" => slot.root = byte(json.number()?),
        "keys" => [slot.low, slot.high] = pair(json)?.map(byte),
        "velocities" => [slot.softest, slot.hardest] = pair(json)?.map(byte),
        "beats" => slot.beats = byte(json.number()?),
        "mode" => {
            let mut word = [0; 16];
            slot.mode = match json.string(&mut word)? {
                "gate" => GATE,
                "loop" => LOOP,
                "stretch" => STRETCH,
                "repitch" => REPITCH,
                _ => ONE_SHOT,
            };
        }
        "envelope" => json.object(|json, name| envelope(json, name, slot))?,
        "filter" => json.object(|json, name| filter(json, name, slot))?,
        _ => json.skip()?,
    }
    Ok(())
}

fn envelope(json: &mut Json, name: &str, slot: &mut Slot) -> Result<(), Error> {
    let time = |value| within(value, 0.0, 65_535.0) as u16;
    match name {
        "attack_ms" => slot.attack = time(json.number()?),
        "decay_ms" => slot.decay = time(json.number()?),
        "release_ms" => slot.release = time(json.number()?),
        "sustain" => slot.sustain = within(json.number()?, 0.0, 100.0) as u8,
        _ => json.skip()?,
    }
    Ok(())
}

fn filter(json: &mut Json, name: &str, slot: &mut Slot) -> Result<(), Error> {
    match name {
        "type" => {
            let mut word = [0; 16];
            slot.filter = match json.string(&mut word)? {
                "lowpass" => LOW_PASS,
                "highpass" => HIGH_PASS,
                "bandpass" => BAND_PASS,
                _ => NO_FILTER,
            };
        }
        "cutoff_hz" => slot.cutoff = cutoff(json.number()?),
        "resonance" => slot.resonance = within(json.number()?, 0.0, 100.0) as u8,
        _ => json.skip()?,
    }
    Ok(())
}

/// dB as the percent of a sound. 6 dB is the most there is.
pub(crate) fn volume(db: f64) -> u8 {
    if db <= -96.0 {
        return 0;
    }
    let percent = 100.0 * libm::powf(10.0, db as f32 / 20.0);
    libm::roundf(percent).min(200.0) as u8
}

/// Hz as the engine's 0 to 100, which is 20 Hz to 20 kHz.
fn cutoff(hz: f64) -> u8 {
    let steps = 100.0 * libm::log10f((hz.max(20.0) / 20.0) as f32) / 3.0;
    libm::roundf(steps).clamp(0.0, 100.0) as u8
}

/// Write a track's sounds as a preset file that lies in `folder`, like "/Presets". Every
/// setting is written for every pad or zone, so that nothing depends on the usual values.
/// `samples` and `bank` are those of the project.
pub fn write(
    track: &Track,
    samples: &[SamplePath],
    bank: &Bank,
    folder: &str,
    to: &mut impl fmt::Write,
) -> Result<(), Error> {
    const NO_ROOM: Error = "the preset is too big";
    let known = KINDS
        .iter()
        .find(|known| known.0 == track.kind && !is_synth(track.kind));
    let &(_, kind, list) = known.ok_or("this kind of track can't be saved")?;
    let kit = track.kind == DRUMS;
    let sounds = track.slots.iter().take(most_sounds(track.kind));
    if sounds.clone().all(|slot| slot.sample == 0) {
        return Err("this track has no sounds to save");
    }
    let mut head = || {
        write!(to, "{{\n  \"shokado\": \"{kind}\",\n  \"version\": 1,\n")?;
        if pads(track.kind) == 0 {
            let voicing = match track.voicing {
                MONO => "mono",
                LEGATO => "legato",
                _ => "poly",
            };
            writeln!(to, "  \"voicing\": \"{voicing}\",")?;
            writeln!(to, "  \"glide_ms\": {},", track.glide)?;
        }
        let names = instrument::names(track.kind);
        if !names.is_empty() {
            to.write_str("  \"settings\": {")?;
            for (n, name) in names.iter().enumerate() {
                let between = if n == 0 { "" } else { ", " };
                write!(to, "{between}\"{name}\": {}", track.own[n])?;
            }
            to.write_str("},\n")?;
        }
        write!(to, "  \"{list}\": [")
    };
    head().map_err(|_| NO_ROOM)?;
    let mut between = "";
    for (place, slot) in sounds.enumerate() {
        let Some(number) = usize::from(slot.sample).checked_sub(1) else {
            continue;
        };
        let path = samples.get(number).ok_or("a sound has no sample")?;
        let info = bank.get(number).copied().unwrap_or_default();
        write!(to, "{between}\n    {{").map_err(|_| NO_ROOM)?;
        if kit {
            write!(to, "\"pad\": {}, ", place % PADS + 1).map_err(|_| NO_ROOM)?;
        }
        part(slot, within_folder(path.as_str(), folder), &info, to).map_err(|_| NO_ROOM)?;
        to.write_char('}').map_err(|_| NO_ROOM)?;
        between = ",";
    }
    to.write_str("\n  ]\n}\n").map_err(|_| NO_ROOM)
}

/// A path as a preset in `folder` names it: from that folder if it is in there.
fn within_folder<'a>(path: &'a str, folder: &str) -> &'a str {
    let inside = path
        .get(..folder.len())
        .filter(|start| !folder.is_empty() && start.eq_ignore_ascii_case(folder))
        .and_then(|_| path[folder.len()..].strip_prefix('/'));
    inside.unwrap_or(path)
}

/// A number with as many decimals as `ten` has noughts. Writing it as the `f32` it is takes
/// 11 KB of code more.
/// The inside of a JSON string.
pub(crate) fn escaped(text: &str, to: &mut impl fmt::Write) -> fmt::Result {
    for character in text.chars() {
        match character {
            '"' | '\\' => write!(to, "\\{character}")?,
            control if control < ' ' => to.write_char(' ')?,
            other => to.write_char(other)?,
        }
    }
    Ok(())
}

pub(crate) fn decimals(value: f32, ten: u32, to: &mut impl fmt::Write) -> fmt::Result {
    let steps = libm::roundf(value * ten as f32) as i32;
    let sign = if steps < 0 { "-" } else { "" };
    let (whole, part) = (steps.unsigned_abs() / ten, steps.unsigned_abs() % ten);
    let digits = ten.ilog10() as usize;
    write!(to, "{sign}{whole}.{part:0digits$}")
}

/// The fields of one pad or zone.
pub(crate) fn part(
    slot: &Slot,
    sample: &str,
    info: &SampleInfo,
    to: &mut impl fmt::Write,
) -> fmt::Result {
    to.write_str("\"sample\": \"")?;
    escaped(sample, to)?;
    let mode = match slot.mode {
        GATE => "gate",
        LOOP => "loop",
        STRETCH => "stretch",
        REPITCH => "repitch",
        _ => "oneshot",
    };
    let filter = match slot.filter {
        LOW_PASS => "lowpass",
        HIGH_PASS => "highpass",
        BAND_PASS => "bandpass",
        _ => "none",
    };
    let gain = if slot.volume == 0 {
        -96.0
    } else {
        20.0 * libm::log10f(f32::from(slot.volume) / 100.0)
    };
    let hz = 20.0 * libm::powf(10.0, f32::from(slot.cutoff) * 0.03);
    write!(to, "\", \"root\": {}", slot.root)?;
    write!(to, ", \"keys\": [{}, {}]", slot.low, slot.high)?;
    write!(to, ", \"velocities\": [{}, {}]", slot.softest, slot.hardest)?;
    write!(to, ", \"mode\": \"{mode}\", \"gain_db\": ")?;
    decimals(gain, 1000, to)?;
    write!(to, ", \"pan\": {}, \"tune_cents\": {}", slot.pan, slot.tune)?;
    write!(to, ", \"loop_fade\": {}", slot.loop_fade)?;
    if slot.beats != 0 {
        write!(to, ", \"beats\": {}", slot.beats)?;
    }
    write!(to, ", \"choke\": {}", slot.choke)?;
    write!(to, ", \"envelope\": {{\"attack_ms\": {}", slot.attack)?;
    write!(to, ", \"decay_ms\": {}", slot.decay)?;
    write!(to, ", \"sustain\": {}", slot.sustain)?;
    write!(to, ", \"release_ms\": {}}}", slot.release)?;
    write!(
        to,
        ", \"filter\": {{\"type\": \"{filter}\", \"cutoff_hz\": "
    )?;
    decimals(hz, 100, to)?;
    write!(to, ", \"resonance\": {}}}", slot.resonance)?;
    // The file's frames, of which a loaded sample may have fewer. Rounded up, so that
    // loading comes to the same moment again.
    let frame = |moment: u32| {
        let rate = u64::from(info.rate.max(1));
        (u64::from(moment) * u64::from(info.file_rate)).div_ceil(rate)
    };
    if slot.start > 0 {
        write!(to, ", \"start\": {}", frame(slot.start))?;
    }
    if slot.end > 0 {
        write!(to, ", \"end\": {}", frame(slot.end))?;
    }
    if slot.loop_to > slot.loop_from {
        let (from, until) = (frame(slot.loop_from), frame(slot.loop_to));
        write!(to, ", \"loop\": [{from}, {until}]")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EMPTY_BANK;

    #[test]
    fn numbers_are_written_with_their_decimals() {
        let written = |value, ten| {
            let mut to = String::new();
            decimals(value, ten, &mut to).unwrap();
            to
        };
        assert_eq!(written(-96.0, 1000), "-96.000");
        assert_eq!(written(-0.0862, 1000), "-0.086");
        assert_eq!(written(3.5218, 1000), "3.522");
        assert_eq!(written(20.0, 100), "20.00");
        assert_eq!(written(632.456, 100), "632.46");
        assert_eq!(written(0.0, 100), "0.00");
    }
    use crate::project::boxed;

    /// A [`Part`] with its name kept: place, sample, sound, end, loop.
    type Kept = (usize, String, Slot, Option<u32>, Option<(u32, u32)>);

    fn parts(text: &str) -> (Instrument, Vec<Kept>) {
        let mut found = Vec::new();
        let kind = read(text, |part| {
            let sample = part.sample.to_string();
            found.push((part.place, sample, part.slot, part.end, part.repeat));
            Ok(())
        })
        .unwrap();
        (kind, found)
    }

    /// What is written and read again is what there was, for every level and cutoff, and
    /// for a file that was slower than 48 kHz or faster.
    #[test]
    fn a_saved_track_loads_as_it_was() {
        for (kind, rate, file_rate) in [
            (DRUMS, 48_000, 96_000),
            (KEYS, 44_100, 44_100),
            (SAMPLER, 48_000, 48_000),
            (GRANULAR, 44_100, 44_100),
            (WAVETABLE, 48_000, 48_000),
        ] {
            let mut project = boxed();
            let mut bank = EMPTY_BANK;
            let count = most_sounds(kind).min(201);
            for n in 0..count {
                let folder = if n % 2 == 0 { "/Kits/Mine" } else { "/Other" };
                let number = project.sample(&format!("{folder}/{n} \"é.wav")).unwrap();
                (bank[number].rate, bank[number].file_rate) = (rate, file_rate);
                bank[number].frames = 100_000;
                let n = n as u32;
                project.tracks[2].slots[n as usize] = Slot {
                    sample: number as u16 + 1,
                    tune: n as i16 * 40 - 4800,
                    start: n * 5,
                    end: n * 7,
                    loop_from: n,
                    loop_to: n * 3,
                    loop_fade: (n % 101) as u8,
                    beats: (n % 8) as u8,
                    attack: n as u16,
                    decay: n as u16 * 300,
                    release: 65_535 - n as u16,
                    root: (n % 128) as u8,
                    low: (n % 60) as u8,
                    high: (n % 60) as u8 + 60,
                    softest: 1 + (n % 3) as u8,
                    hardest: 127 - (n % 3) as u8,
                    mode: (n % 3) as u8,
                    choke: (n % 5) as u8,
                    volume: n as u8,
                    pan: (n as i32 - 100) as i8,
                    sustain: (n % 101) as u8,
                    filter: (n % 4) as u8,
                    cutoff: (n % 101) as u8,
                    resonance: (100 - n % 101) as u8,
                };
                if kind == DRUMS {
                    let slot = &mut project.tracks[2].slots[n as usize];
                    (slot.volume, slot.cutoff, slot.pan) = (200 - n as u8, 100 - n as u8, -100);
                }
            }
            let track = &mut project.tracks[2];
            (track.kind, track.voicing, track.glide) = (kind, POLY, 0);
            for (n, own) in track.own.iter_mut().enumerate() {
                let named = n < instrument::names(kind).len();
                *own = if named { 1 } else { 0 };
            }
            if pads(kind) == 0 {
                (track.voicing, track.glide) = (LEGATO, 250);
            }
            let mut text = String::new();
            let samples = &project.samples;
            write(&project.tracks[2], samples, &bank, "/kits/mine", &mut text).unwrap();
            assert_eq!(sniff(&text.as_bytes()[..64]), Some(kind));
            let mut found = 0;
            let made = read(&text, |part| {
                let was = project.tracks[2].slots[part.place];
                let path = project.samples[usize::from(was.sample) - 1].as_str();
                let named = path.strip_prefix("/Kits/Mine/").unwrap_or(path);
                assert_eq!(part.sample, named);
                // As the groovebox does it, from the file's frames.
                let moment =
                    |frame: u32| (u64::from(frame) * u64::from(rate) / u64::from(file_rate)) as u32;
                let (from, to) = part.repeat.unwrap_or_default();
                let now = Slot {
                    sample: was.sample,
                    start: moment(part.start),
                    end: part.end.map_or(0, moment),
                    loop_from: moment(from),
                    loop_to: moment(to),
                    ..part.slot
                };
                let loops = was.loop_to > was.loop_from;
                let wanted = Slot {
                    loop_from: if loops { was.loop_from } else { 0 },
                    loop_to: if loops { was.loop_to } else { 0 },
                    ..was
                };
                assert_eq!(now, wanted, "{}", part.place);
                found += 1;
                Ok(())
            })
            .unwrap();
            assert_eq!(found, count);
            let track = &project.tracks[2];
            assert_eq!(
                (made.kind, made.voicing, made.glide, made.own),
                (kind, track.voicing, track.glide, track.own)
            );
        }
    }

    #[test]
    fn what_is_not_saved() {
        let mut project = boxed();
        let mut text = String::new();
        for (kind, why) in [
            (DRUMS, "this track has no sounds to save"),
            (200, "this kind of track can't be saved"),
        ] {
            project.tracks[0].kind = kind;
            let (track, samples) = (&project.tracks[0], &project.samples);
            let saved = write(track, samples, &EMPTY_BANK, "", &mut text);
            assert_eq!(saved, Err(why));
        }
    }

    #[test]
    fn a_kit() {
        let (made, found) = parts(
            r#"{"shokado": "drumkit", "version": 1, "colour": [1, 2], "pads": [
                {"pad": 9, "sample": "kick.wav", "start": 0, "end": 1000},
                {"pad": 13, "sample": "/a/hat.wav", "choke": 1, "gain_db": -6, "pan": -20,
                 "tune_cents": -150, "mode": "gate",
                 "envelope": {"attack_ms": 5, "decay_ms": 70000, "sustain": 50, "release_ms": 300},
                 "filter": {"type": "highpass", "cutoff_hz": 632, "resonance": 30}}
            ]}"#,
        );
        assert_eq!((made.kind, made.voicing), (DRUMS, POLY));
        assert_eq!(found.len(), 2);
        let (place, sample, slot, end, repeat) = &found[0];
        assert_eq!(
            (*place, sample.as_str(), *slot),
            (8, "kick.wav", Slot::EMPTY)
        );
        assert_eq!((*end, *repeat), (Some(1000), None));
        let (place, _, slot, ..) = &found[1];
        let wanted = Slot {
            choke: 1,
            volume: 50,
            pan: -20,
            tune: -150,
            mode: GATE,
            attack: 5,
            decay: 65_535,
            sustain: 50,
            release: 300,
            filter: HIGH_PASS,
            cutoff: 50,
            resonance: 30,
            ..Slot::EMPTY
        };
        assert_eq!((*place, *slot), (12, wanted));
    }

    /// The whole instrument's settings apply to every zone, wherever they stand.
    #[test]
    fn a_multisample() {
        let (made, found) = parts(
            r#"{"shokado": "multisample", "version": 1, "zones": [
                {"sample": "a.wav", "root": 48, "keys": [0, 53], "velocities": [1, 80],
                 "loop": [2000, 9000]},
                {"sample": "b.wav"}
            ], "gain_db": 12, "envelope": {"release_ms": 900}}"#,
        );
        assert_eq!((made.kind, made.voicing, made.glide), (KEYS, POLY, 0));
        let (_, _, first, _, repeat) = found[0];
        assert_eq!(*repeat_of(&repeat), (2000, 9000));
        assert_eq!((first.root, first.low, first.high), (48, 0, 53));
        assert_eq!((first.softest, first.hardest), (1, 80));
        assert_eq!((first.volume, first.release, first.mode), (200, 900, GATE));
        let (place, _, second, ..) = found[1];
        assert_eq!(
            (place, second.root, second.low, second.high),
            (1, 60, 0, 127)
        );
    }

    fn repeat_of(repeat: &Option<(u32, u32)>) -> &(u32, u32) {
        repeat.as_ref().unwrap()
    }

    #[test]
    fn mono_and_legato_presets() {
        for (fields, voicing, glide) in [
            (r#""voices": 1"#, MONO, 0),
            (r#""voices": 8"#, POLY, 0),
            (r#""voicing": "legato", "glide_ms": 80"#, LEGATO, 80),
            (
                r#""voices": 1, "voicing": "poly", "glide_ms": 90000"#,
                POLY,
                2000,
            ),
        ] {
            let text = format!(r#"{{"shokado": "multisample", "version": 1, {fields}}}"#);
            let made = read(&text, |_| Ok(())).unwrap();
            assert_eq!((made.voicing, made.glide), (voicing, glide), "{fields}");
        }
    }

    #[test]
    fn a_file_is_known_from_its_start() {
        let project = br#"{"shokado": "project", "tracks": [{"sound": {"type": "drumkit"}}]}"#;
        assert_eq!(sniff(b"{ \"shokado\" : \"drumkit\", \"pa"), Some(DRUMS));
        assert_eq!(sniff(b"\n{\"shokado\":\"multisample\""), Some(KEYS));
        assert_eq!(sniff(project), None);
        for other in [
            &b""[..],
            b"{\"pads\": []}",
            b"{\"shokado\"",
            b"{\"shokado\": ",
        ] {
            assert_eq!(sniff(other), None, "{other:?}");
        }
    }

    #[test]
    fn what_is_refused() {
        for (bad, why) in [
            (
                r#"{"shokado": "project", "version": 1}"#,
                "that is not a preset",
            ),
            (r#"{"shokado": "drumkit", "version": 2}"#, NEWER),
            (
                r#"{"shokado": "drumkit", "version": 1, "pads": [{"sample": "a.wav"}]}"#,
                "a pad without a number from 1 to 16",
            ),
        ] {
            assert_eq!(read(bad, |_| Ok(())), Err(why), "{bad}");
        }
    }
}

#[cfg(test)]
mod alternative_tests {
    use super::*;

    #[test]
    fn a_pad_named_again_gets_an_alternative() {
        let text = r#"{"shokado": "drumkit", "version": 1, "pads": [
            {"pad": 3, "sample": "a.wav"}, {"pad": 1, "sample": "b.wav"},
            {"pad": 3, "sample": "c.wav"}, {"pad": 3, "sample": "d.wav"}]}"#;
        let mut places = Vec::new();
        read(text, |part| {
            places.push(part.place);
            Ok(())
        })
        .unwrap();
        assert_eq!(places, [2, 0, 2 + PADS, 2 + 2 * PADS]);
    }
}
