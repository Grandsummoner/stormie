//! A project as a text file, one thing per line. Numbers count from 0.
//!
//! ```text
//! shokado 1
//! tempo 1200
//! swing 50
//! key 0 0
//! solo 8
//! sample 0 /Kits/My kit/kick.wav
//! track 0 kind=0 volume=100 pan=0 mute=0 voicing=0 glide=0
//! own 0 250 50 60 70 15 50 0 0 0 0 0 0
//! play 0 chords=1 arp=0 hold=0 chord=0 inversion=0 mode=0 rate=3 strum=0 octaves=2 gate=60
//! preset 0 /Presets/Mine/Soft kit.json
//! slot 0 0 sample=1 root=60 ...
//! pattern 0 0 steps=16
//! note 0 0 start=0 length=24 key=36 velocity=127 chance=100
//! note 0 0 start=24 length=96 key=36 velocity=127 when=2
//! glitch 0 0 1 repeats=4 drop=-12
//! glitched 0 0 01
//! scene 0 0 0 0 0 0 0 0 0
//! part 0 scene=0 repeats=4
//! mix 0 saved=1 muted=2 keeps=7 when=1 with=0
//! level 0 1 volume=80 pan=-20
//! ```
//!
//! Lines and names that we don't know are skipped, so a later Shokado can add some.

use core::fmt::{self, Write};

use crate::glitch::{Glitch, GLITCHES};
use crate::instrument;
use crate::modulation::{Lane, Lfo, Modulation, LANES, POINTS, SOURCES};
use crate::project::*;

pub type Error = &'static str;
const DAMAGED: Error = "the project file looks damaged";

/// Room that is enough to write any project.
pub const TEXT_MAX: usize = 0x2F_0000;

/// The lines of a track's own settings.
fn write_track(number: usize, track: &Track, to: &mut impl Write) -> fmt::Result {
    writeln!(
        to,
        "track {number} kind={} volume={} pan={} mute={} voicing={} glide={} priority={} output={}",
        track.kind,
        track.volume,
        track.pan,
        track.mute,
        track.voicing,
        track.glide,
        track.priority,
        track.output
    )?;
    if track.own != instrument::usual(track.kind) {
        write!(to, "own {number}")?;
        for setting in track.own {
            write!(to, " {setting}")?;
        }
        writeln!(to)?;
    }
    let play = track.play;
    if play != Play::OFF {
        let on = [play.chords, play.arp, play.hold].map(u8::from);
        writeln!(
            to,
            "play {number} chords={} arp={} hold={} chord={} inversion={} mode={} rate={} strum={} octaves={} gate={}",
            on[0],
            on[1],
            on[2],
            play.chord,
            play.inversion,
            play.mode,
            play.rate,
            play.strum,
            play.octaves,
            play.gate
        )?;
    }
    Ok(())
}

/// A track's matrix: a line for each source that goes somewhere, and one for what the LFOs
/// and the envelope are set to.
fn write_modulation(to: &mut impl Write, track: usize, of: &Modulation) -> fmt::Result {
    for (source, row) in of.amounts.iter().enumerate() {
        if row.iter().any(|amount| *amount != 0) {
            write!(to, "mod {track} {source}")?;
            for amount in row {
                write!(to, " {amount}")?;
            }
            writeln!(to)?;
        }
    }
    let usual = Modulation::NONE;
    if (of.lfos, of.attack, of.decay) != (usual.lfos, usual.attack, usual.decay) {
        write!(to, "lfo {track}")?;
        for lfo in of.lfos {
            write!(to, " {} {} {}", lfo.shape, lfo.rate, lfo.restart)?;
        }
        writeln!(to, " {} {}", of.attack, of.decay)?;
    }
    Ok(())
}

/// A lane that isn't flat: two hex digits for each of its points.
fn write_lane(to: &mut impl Write, of: (usize, usize, usize), lane: &Lane) -> fmt::Result {
    let (track, number, which) = of;
    if *lane == [0; POINTS] {
        return Ok(());
    }
    write!(to, "lane {track} {number} {which} ")?;
    for value in lane {
        write!(to, "{:02x}", value.cast_unsigned())?;
    }
    writeln!(to)
}

/// A pattern and its notes, unless it is as a new one.
fn write_pattern(to: &mut impl Write, of: (usize, usize), pattern: &Pattern) -> fmt::Result {
    let (track, number) = of;
    let still = pattern.lanes == [[0; POINTS]; LANES];
    if pattern.steps == 16 && pattern.count == 0 && pattern.direction == 0 && still {
        return Ok(());
    }
    write!(to, "pattern {track} {number} steps={}", pattern.steps)?;
    if pattern.direction != 0 {
        write!(to, " direction={}", pattern.direction)?;
    }
    writeln!(to)?;
    for (lane, values) in pattern.lanes.iter().enumerate() {
        write_lane(to, (track, number, lane), values)?;
    }
    for n in pattern.notes() {
        write!(
            to,
            "note {track} {number} start={} length={} key={} velocity={}",
            n.start, n.length, n.key, n.velocity
        )?;
        // A note has a chance or a time when it plays, never both.
        if n.when() == 0 {
            write!(to, " chance={}", n.chance)?;
        } else {
            write!(to, " when={}", n.when())?;
        }
        writeln!(to)?;
    }
    write_glitches(to, of, pattern)
}

/// The glitches that a pattern's notes have, a line each, and then which note has which:
/// a hex digit for each note in their order, 0 for none. So the fullest project still fits.
fn write_glitches(to: &mut impl Write, of: (usize, usize), pattern: &Pattern) -> fmt::Result {
    let (track, number) = of;
    let notes = pattern.notes();
    let Some(last) = notes.iter().rposition(|note| note.glitch_number() != 0) else {
        return Ok(());
    };
    for n in 1..=GLITCHES as u8 {
        let mut used = notes.iter();
        let Some(note) = used.find(|note| note.glitch_number() == n) else {
            continue;
        };
        let glitch = pattern.glitch(note);
        write!(to, "glitch {track} {number} {n} repeats={}", glitch.repeats)?;
        let values = [
            ("spacing", i32::from(glitch.spacing)),
            ("level", glitch.level.into()),
            ("into", glitch.start.into()),
            ("back", glitch.backwards.into()),
            ("drop", glitch.drop.into()),
        ];
        for (name, value) in values {
            if value != 0 {
                write!(to, " {name}={value}")?;
            }
        }
        writeln!(to)?;
    }
    write!(to, "glitched {track} {number} ")?;
    for note in &notes[..=last] {
        write!(to, "{:x}", note.glitch_number())?;
    }
    writeln!(to)
}

/// Writes all of the project that isn't as it starts out.
pub fn write(project: &Project, to: &mut impl Write) -> fmt::Result {
    writeln!(to, "shokado 1")?;
    writeln!(to, "tempo {}", project.tempo)?;
    writeln!(to, "swing {}", project.swing)?;
    writeln!(to, "key {} {}", project.root, project.scale)?;
    if project.solo != 0 {
        writeln!(to, "solo {}", project.solo)?;
    }
    for (n, path) in project.samples[..usize::from(project.sample_count)]
        .iter()
        .enumerate()
    {
        writeln!(to, "sample {n} {}", path.as_str())?;
    }
    for (track_number, track) in project.tracks.iter().enumerate() {
        write_track(track_number, track, to)?;
        if !track.preset.as_str().is_empty() {
            writeln!(to, "preset {track_number} {}", track.preset.as_str())?;
        }
        for (n, slot) in track.slots.iter().enumerate() {
            if *slot == Slot::EMPTY {
                continue;
            }
            writeln!(
                to,
                "slot {track_number} {n} sample={} tune={} start={} end={} from={} to={} fade={} beats={} attack={} decay={} release={} root={} low={} \
                 high={} softest={} hardest={} mode={} choke={} volume={} pan={} sustain={} filter={} cutoff={} \
                 resonance={}",
                slot.sample,
                slot.tune,
                slot.start,
                slot.end,
                slot.loop_from,
                slot.loop_to,
                slot.loop_fade,
                slot.beats,
                slot.attack,
                slot.decay,
                slot.release,
                slot.root,
                slot.low,
                slot.high,
                slot.softest,
                slot.hardest,
                slot.mode,
                slot.choke,
                slot.volume,
                slot.pan,
                slot.sustain,
                slot.filter,
                slot.cutoff,
                slot.resonance,
            )?;
        }
        write_modulation(to, track_number, &track.modulation)?;
        for (number, pattern) in track.patterns.iter().enumerate() {
            write_pattern(to, (track_number, number), pattern)?;
        }
    }
    for (n, scene) in project.scenes.iter().enumerate() {
        if n < usize::from(project.scene_count) || *scene != [0; TRACKS] {
            write!(to, "scene {n}")?;
            for pattern in scene {
                write!(to, " {pattern}")?;
            }
            writeln!(to)?;
        }
    }
    for (n, part) in project.song[..usize::from(project.song_len).min(SONG)]
        .iter()
        .enumerate()
    {
        writeln!(to, "part {n} scene={} repeats={}", part.scene, part.repeats)?;
    }
    if (project.song_from, project.song_to) != (0, 0) {
        writeln!(to, "loop {} {}", project.song_from, project.song_to)?;
    }
    for (n, mix) in project.mixes.iter().enumerate() {
        write_mix(n, mix, to)?;
    }
    for (place, chain) in project.inserts.iter().enumerate() {
        for (n, insert) in chain.iter().enumerate() {
            if insert.kind != 0 {
                write_insert(place, n, insert, to)?;
            }
        }
    }
    write_sends(&project.sends, to)?;
    Ok(())
}

/// A scene's mix, if it isn't as it starts out. A track's level has a line of its own
/// where it isn't the usual one.
fn write_mix(n: usize, mix: &SceneMix, to: &mut impl Write) -> fmt::Result {
    if *mix == SceneMix::EMPTY {
        return Ok(());
    }
    writeln!(
        to,
        "mix {n} saved={} muted={} keeps={} when={} with={} over={} fill={}",
        mix.saved, mix.muted, mix.keeps, mix.comes_in, mix.transition, mix.length, mix.fill
    )?;
    for (track, (volume, pan)) in mix.volume.iter().zip(mix.pan).enumerate() {
        if (*volume, pan) != (100, 0) {
            writeln!(to, "level {n} {track} volume={volume} pan={pan}")?;
        }
    }
    Ok(())
}

fn write_insert(place: usize, n: usize, insert: &Insert, to: &mut impl Write) -> fmt::Result {
    let [first, second, third, fourth] = insert.settings;
    write!(
        to,
        "insert {place} {n} kind={} on={} a={first} b={second} c={third} d={fourth} pingpong={}",
        insert.kind,
        u8::from(insert.on),
        u8::from(insert.ping_pong)
    )?;
    // Only where there is one, so that older builds open projects without a sidechain.
    if insert.key != 0 {
        write!(to, " key={}", insert.key)?;
    }
    writeln!(to)
}

fn write_sends(sends: &Sends, to: &mut impl Write) -> fmt::Result {
    for (track, (reverb, delay)) in sends.reverb.iter().zip(sends.delay).enumerate() {
        if (*reverb, delay) != (0, 0) {
            writeln!(to, "send {track} reverb={reverb} delay={delay}")?;
        }
    }
    let ping_pong = u8::from(sends.ping_pong);
    if (sends.returns, sends.ping_pong) != (Sends::EMPTY.returns, false) {
        let [level, size, tone, echo, time, feedback] = sends.returns;
        writeln!(
            to,
            "returns level={level} size={size} tone={tone} echo={echo} time={time} feedback={feedback} pingpong={ping_pong}"
        )?;
    }
    Ok(())
}

/// The words of a line after its kind: first numbers that say which thing, then name=value.
struct Words<'a>(core::str::SplitAsciiWhitespace<'a>);

impl<'a> Words<'a> {
    fn index(&mut self, below: usize) -> Result<usize, Error> {
        let n: usize = self.number()?;
        (n < below).then_some(n).ok_or(DAMAGED)
    }

    fn number<T: core::str::FromStr>(&mut self) -> Result<T, Error> {
        self.0.next().and_then(|w| w.parse().ok()).ok_or(DAMAGED)
    }

    fn values(self) -> impl Iterator<Item = Result<(&'a str, i32), Error>> {
        self.0.map(|word| {
            let (name, value) = word.split_once('=').ok_or(DAMAGED)?;
            Ok((name, value.parse().map_err(|_| DAMAGED)?))
        })
    }
}

fn fit<T: TryFrom<i32>>(value: i32) -> Result<T, Error> {
    T::try_from(value).map_err(|_| DAMAGED)
}

/// The file that unsaved work is kept in before the bento turns off. It doesn't end like a
/// project, so it isn't in the list of projects. Empty, it keeps nothing.
pub const RECOVERY: &str = "recovery.txt";

/// Follows the project in that file: the name it was open under, which may be none.
/// [`read`] skips the line.
pub fn write_kept_name(name: &str, to: &mut impl Write) -> fmt::Result {
    writeln!(to, "name {name}")
}

pub fn kept_name(text: &str) -> &str {
    let mut lines = text.lines().rev();
    lines
        .find_map(|line| line.strip_prefix("name "))
        .unwrap_or("")
}

/// Replaces everything in `project`. After an error it holds part of the file.
pub fn read(project: &mut Project, text: &str) -> Result<(), Error> {
    project.clear();
    let mut lines = text.lines();
    if lines.next() != Some("shokado 1") {
        return Err("not a project, or from a newer Shokado");
    }
    for line in lines {
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        let mut words = Words(rest.split_ascii_whitespace());
        match kind {
            "tempo" => project.tempo = words.number()?,
            "swing" => project.swing = words.number()?,
            "key" => {
                (project.root, project.scale) = (fit(words.index(12)? as i32)?, words.number()?)
            }
            "solo" => project.solo = words.number()?,
            "sample" => read_sample(project, rest)?,
            "track" => read_track(project, words)?,
            "own" => read_own(project, words)?,
            "play" => read_play(project, words)?,
            "preset" => read_preset(project, rest)?,
            "slot" => read_slot(project, words)?,
            "pattern" => read_pattern(project, words)?,
            "note" => read_note(project, words)?,
            "glitch" => read_glitch(project, words)?,
            "mod" => read_amounts(project, words)?,
            "lfo" => read_lfos(project, words)?,
            "lane" => read_lane(project, words)?,
            "glitched" => read_glitched(project, words)?,
            "scene" => read_scene(project, words)?,
            "part" => read_part(project, words)?,
            "loop" => (project.song_from, project.song_to) = (words.number()?, words.number()?),
            "mix" => read_mix(project, words)?,
            "level" => read_level(project, words)?,
            "insert" => read_insert(project, words)?,
            "send" => read_send(project, words)?,
            "returns" => read_returns(project, words)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_sample(project: &mut Project, rest: &str) -> Result<(), Error> {
    // The path is the rest of the line, spaces and all.
    let (number, path) = rest.split_once(' ').ok_or(DAMAGED)?;
    let count = usize::from(project.sample_count);
    if number.parse() != Ok(count) || count >= SAMPLES {
        return Err(DAMAGED);
    }
    project.samples[count] = SamplePath::new(path).ok_or(DAMAGED)?;
    project.sample_count += 1;
    Ok(())
}

fn read_track(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = &mut project.tracks[words.index(TRACKS)?];
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "kind" => {
                track.kind = fit(value)?;
                track.own = instrument::usual(track.kind);
            }
            "volume" => track.volume = fit(value)?,
            "pan" => track.pan = fit(value)?,
            "mute" => track.mute = fit(value)?,
            "voicing" => track.voicing = fit(value)?,
            "glide" => track.glide = fit(value)?,
            "priority" => track.priority = fit(value)?,
            "output" => track.output = fit(value)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_own(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let own = &mut project.tracks[words.index(TRACKS)?].own;
    for (setting, word) in own.iter_mut().zip(words.0) {
        *setting = word.parse().map_err(|_| DAMAGED)?;
    }
    Ok(())
}

fn read_play(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let play = &mut project.tracks[words.index(TRACKS)?].play;
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "chords" => play.chords = value != 0,
            "arp" => play.arp = value != 0,
            "hold" => play.hold = value != 0,
            "chord" => play.chord = fit(value)?,
            "inversion" => play.inversion = fit(value)?,
            "mode" => play.mode = fit(value)?,
            "rate" => play.rate = fit(value)?,
            "strum" => play.strum = fit(value)?,
            "octaves" => play.octaves = fit(value)?,
            "gate" => play.gate = fit(value)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_preset(project: &mut Project, rest: &str) -> Result<(), Error> {
    // The path is the rest of the line, spaces and all.
    let (number, path) = rest.split_once(' ').ok_or(DAMAGED)?;
    let track = number.parse().ok().filter(|track| *track < TRACKS);
    let track: usize = track.ok_or(DAMAGED)?;
    project.tracks[track].preset = SamplePath::new(path).ok_or(DAMAGED)?;
    Ok(())
}

fn read_slot(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    let slot = &mut project.tracks[track].slots[words.index(SOUNDS)?];
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "sample" => slot.sample = fit(value)?,
            "tune" => slot.tune = fit(value)?,
            "start" => slot.start = fit(value)?,
            "end" => slot.end = fit(value)?,
            "from" => slot.loop_from = fit(value)?,
            "to" => slot.loop_to = fit(value)?,
            "fade" => slot.loop_fade = fit(value)?,
            "beats" => slot.beats = fit(value)?,
            "attack" => slot.attack = fit(value)?,
            "decay" => slot.decay = fit(value)?,
            "release" => slot.release = fit(value)?,
            "root" => slot.root = fit(value)?,
            "low" => slot.low = fit(value)?,
            "high" => slot.high = fit(value)?,
            "softest" => slot.softest = fit(value)?,
            "hardest" => slot.hardest = fit(value)?,
            "mode" => slot.mode = fit(value)?,
            "choke" => slot.choke = fit(value)?,
            "volume" => slot.volume = fit(value)?,
            "pan" => slot.pan = fit(value)?,
            "sustain" => slot.sustain = fit(value)?,
            "filter" => slot.filter = fit(value)?,
            "cutoff" => slot.cutoff = fit(value)?,
            "resonance" => slot.resonance = fit(value)?,
            _ => {}
        }
    }
    if usize::from(slot.sample) > SAMPLES {
        return Err(DAMAGED);
    }
    Ok(())
}

fn read_pattern(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    let pattern = &mut project.tracks[track].patterns[words.index(PATTERNS)?];
    for pair in words.values() {
        match pair? {
            ("steps", value) => pattern.steps = fit(value)?,
            ("direction", value) => pattern.direction = fit(value)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_note(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    let pattern = &mut project.tracks[track].patterns[words.index(PATTERNS)?];
    let mut note = Note {
        start: 0,
        length: STEP as u16,
        key: FIRST_PAD,
        velocity: 100,
        chance: 100,
        extra: 0,
    };
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "start" => note.start = fit(value)?,
            "length" => note.length = fit(value)?,
            "key" => note.key = fit(value)?,
            "velocity" => note.velocity = fit(value)?,
            "chance" => note.chance = fit(value)?,
            "when" => note.set_when(fit(value)?),
            _ => {}
        }
    }
    if !pattern.add(note) {
        return Err(DAMAGED);
    }
    Ok(())
}

fn read_glitch(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    let pattern = &mut project.tracks[track].patterns[words.index(PATTERNS)?];
    let number = words.index(GLITCHES + 1)?;
    let mut glitch = Glitch::NONE;
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "repeats" => glitch.repeats = fit(value)?,
            "spacing" => glitch.spacing = fit(value)?,
            "level" => glitch.level = fit(value)?,
            "into" => glitch.start = fit(value)?,
            "back" => glitch.backwards = fit(value)?,
            "drop" => glitch.drop = fit(value)?,
            _ => {}
        }
    }
    let place = number.checked_sub(1).ok_or(DAMAGED)?;
    pattern.glitches[place] = glitch.fitted();
    Ok(())
}

/// Which note has which glitch. The notes come before it.
fn read_glitched(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    let pattern = &mut project.tracks[track].patterns[words.index(PATTERNS)?];
    let digits = words.0.next().ok_or(DAMAGED)?;
    if digits.len() > pattern.notes().len() {
        return Err(DAMAGED);
    }
    for (note, digit) in pattern.notes.iter_mut().zip(digits.chars()) {
        let number = digit.to_digit(16).ok_or(DAMAGED)?;
        note.set_glitch_number(number as u8);
    }
    Ok(())
}

fn read_amounts(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    let source = words.index(SOURCES)?;
    for amount in &mut project.tracks[track].modulation.amounts[source] {
        *amount = words.number::<i8>()?.clamp(-100, 100);
    }
    Ok(())
}

fn read_lfos(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    let of = &mut project.tracks[track].modulation;
    for lfo in &mut of.lfos {
        *lfo = Lfo {
            shape: words.number()?,
            rate: words.number()?,
            restart: words.number()?,
        };
    }
    (of.attack, of.decay) = (words.number()?, words.number()?);
    Ok(())
}

fn read_lane(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    let pattern = &mut project.tracks[track].patterns[words.index(PATTERNS)?];
    let lane = &mut pattern.lanes[words.index(LANES)?];
    let digits = words.0.next().ok_or(DAMAGED)?;
    if digits.len() != 2 * POINTS {
        return Err(DAMAGED);
    }
    for (n, value) in lane.iter_mut().enumerate() {
        let pair = digits.get(2 * n..2 * n + 2).ok_or(DAMAGED)?;
        let byte = u8::from_str_radix(pair, 16).map_err(|_| DAMAGED)?;
        *value = byte.cast_signed().clamp(-100, 100);
    }
    Ok(())
}

fn read_scene(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let number = words.index(SCENES)?;
    for pattern in &mut project.scenes[number] {
        *pattern = words.index(PATTERNS)? as u8;
    }
    project.scene_count = project.scene_count.max(number as u8 + 1);
    Ok(())
}

fn read_part(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let number = words.index(SONG)?;
    for pair in words.values() {
        match pair? {
            ("scene", value) => project.song[number].scene = fit(value)?,
            ("repeats", value) => project.song[number].repeats = fit(value)?,
            _ => {}
        }
    }
    project.song_len = project.song_len.max(number as u8 + 1);
    Ok(())
}

fn read_mix(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let mix = &mut project.mixes[words.index(SCENES)?];
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "saved" => mix.saved = fit(value)?,
            "muted" => mix.muted = fit(value)?,
            "keeps" => mix.keeps = fit(value)?,
            "when" => mix.comes_in = fit(value)?,
            "with" => mix.transition = fit(value)?,
            "over" => mix.length = fit(value)?,
            "fill" => mix.fill = fit(value)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_level(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let mix = &mut project.mixes[words.index(SCENES)?];
    let track = words.index(TRACKS)?;
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "volume" => mix.volume[track] = fit(value)?,
            "pan" => mix.pan[track] = fit(value)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_insert(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let place = words.index(TRACKS + 1)?;
    let insert = &mut project.inserts[place][words.index(2)?];
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "kind" => insert.kind = fit(value)?,
            "on" => insert.on = value != 0,
            "a" => insert.settings[0] = fit(value)?,
            "b" => insert.settings[1] = fit(value)?,
            "c" => insert.settings[2] = fit(value)?,
            "d" => insert.settings[3] = fit(value)?,
            "pingpong" => insert.ping_pong = value != 0,
            "key" => insert.key = fit(value)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_send(project: &mut Project, mut words: Words) -> Result<(), Error> {
    let track = words.index(TRACKS)?;
    for pair in words.values() {
        let (name, value) = pair?;
        match name {
            "reverb" => project.sends.reverb[track] = fit(value)?,
            "delay" => project.sends.delay[track] = fit(value)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_returns(project: &mut Project, words: Words) -> Result<(), Error> {
    const NAMES: [&str; 6] = ["level", "size", "tone", "echo", "time", "feedback"];
    for pair in words.values() {
        let (name, value) = pair?;
        if let Some(at) = NAMES.iter().position(|known| *known == name) {
            project.sends.returns[at] = fit(value)?;
        } else if name == "pingpong" {
            project.sends.ping_pong = value != 0;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::boxed;

    #[test]
    fn kept_work_remembers_its_name() {
        for name in ["My song 2", ""] {
            let mut project = boxed();
            project.tempo = 97;
            let mut text = std::string::String::new();
            write(&project, &mut text).unwrap();
            write_kept_name(name, &mut text).unwrap();
            let mut back = boxed();
            read(&mut back, &text).unwrap();
            assert_eq!((back.tempo, kept_name(&text)), (97, name));
        }
    }

    fn text(project: &Project) -> String {
        let mut out = String::new();
        write(project, &mut out).unwrap();
        out
    }

    fn matrix_and_lane(track: &mut Track) {
        track.modulation.amounts[7][3] = -100;
        track.modulation.lfos[1].rate = 18;
        track.modulation.attack = 40;
        track.patterns[5].lanes[1][127] = -100;
    }

    fn same_matrix_and_lane(back: &Project, project: &Project) {
        assert_eq!(back.tracks[7].modulation, project.tracks[7].modulation);
        assert_eq!(back.tracks[7].patterns[5].lanes[1][127], -100);
    }

    #[test]
    fn there_and_back() {
        let mut project = boxed();
        (project.tempo, project.swing) = (1337, 60);
        (project.root, project.scale) = (7, 2);
        assert_eq!(project.sample("/Kits/My kit/Kick 1.wav"), Some(0));
        assert_eq!(project.sample("/Kits/Grüße.wav"), Some(1));
        assert_eq!(project.sample("/Kits/My kit/Kick 1.wav"), Some(0));
        let track = &mut project.tracks[7];
        (track.kind, track.volume, track.pan, track.mute) = (KEYS, 80, -100, 1);
        track.priority = crate::project::LOW_PRIORITY;
        (track.voicing, track.glide) = (LEGATO, 120);
        track.preset = SamplePath::new("/Presets/My own/Soft keys.json").unwrap();
        track.play = Play {
            chords: true,
            arp: true,
            hold: true,
            chord: 1,
            inversion: 2,
            mode: 3,
            rate: 4,
            strum: 5,
            octaves: 1,
            gate: 100,
        };
        let mix = &mut project.mixes[15];
        (
            mix.saved,
            mix.muted,
            mix.keeps,
            mix.comes_in,
            mix.transition,
        ) = (1, 130, 5, 1, 3);
        (mix.volume[7], mix.pan[0]) = (200, -100);
        track.slots[15] = Slot {
            sample: 2,
            start: 9,
            tune: -50,
            end: 900_000,
            loop_from: 10,
            loop_to: 800_000,
            loop_fade: 25,
            beats: 7,
            attack: 1,
            decay: 2,
            release: 3,
            root: 4,
            low: 5,
            high: 6,
            softest: 7,
            hardest: 8,
            mode: LOOP,
            choke: 2,
            volume: 150,
            pan: 33,
            sustain: 40,
            filter: BAND_PASS,
            cutoff: 41,
            resonance: 42,
        };
        track.patterns[7].steps = 64;
        track.patterns[7].add(Note {
            start: 1535,
            length: 1,
            key: 127,
            velocity: 1,
            chance: 100,
            extra: 12,
        });
        let glitch = Glitch {
            repeats: 16,
            spacing: 2,
            level: 1,
            start: 95,
            backwards: 1,
            drop: -24,
        };
        assert!(track.patterns[7].set_glitch(0, glitch));
        matrix_and_lane(track);
        // An empty pattern that has a direction is saved too.
        track.patterns[6].direction = 2;
        project.scenes[3] = [7, 0, 0, 0, 0, 0, 0, 7];
        project.scene_count = 4;
        project.song[1] = Part {
            scene: 3,
            repeats: 8,
        };
        project.song_len = 2;
        (project.song_from, project.song_to) = (1, 2);
        let first = text(&project);
        let mut back = boxed();
        back.tempo = 1; // must not stay
        read(&mut back, &first).unwrap();
        assert_eq!(text(&back), first);
        assert_eq!(back.tracks[7].patterns[7].notes()[0].when(), 12);
        assert_eq!(back.tracks[7].patterns[6].direction, 2);
        same_matrix_and_lane(&back, &project);
        let pattern = &back.tracks[7].patterns[7];
        assert_eq!(pattern.glitch(&pattern.notes()[0]), glitch);
        assert_eq!(back.song_loop(), (1, 2));
        assert_eq!(back.tracks[7].slots[15], project.tracks[7].slots[15]);
        assert_eq!(back.samples[1].as_str(), "/Kits/Grüße.wav");
    }

    #[test]
    fn unknown_things_are_skipped() {
        let mut project = boxed();
        read(
            &mut project,
            "shokado 1\nreverb 5\ntrack 0 kind=1 colour=3\ntempo 900\n",
        )
        .unwrap();
        assert_eq!((project.tempo, project.tracks[0].kind), (900, KEYS));
    }

    #[test]
    fn damage_is_noticed() {
        let mut project = boxed();
        for bad in [
            "",
            "shokado 2",
            "shokado 1\ntrack 8 kind=0",
            "shokado 1\nslot 0 256 sample=1",
            "shokado 1\nslot 0 0 sample=1025",
            "shokado 1\nslot 0 0 volume=999",
            "shokado 1\nsample 1 /a.wav",
            "shokado 1\nnote 0 0 start=x",
            "shokado 1\nscene 0 1 2",
            "shokado 1\ntempo",
        ] {
            assert!(read(&mut project, bad).is_err(), "{bad:?}");
        }
    }

    /// The largest file that a project can make still fits where it is put together.
    #[test]
    fn the_fullest_project_fits() {
        let mut project = boxed();
        for n in 0..SAMPLES {
            let path = format!("/{n:0>width$}", width = SAMPLE_PATH - 1);
            assert_eq!(project.sample(&path), Some(n));
        }
        (project.tempo, project.swing) = (u16::MAX, u8::MAX);
        let slot = Slot {
            sample: u16::MAX,
            start: i32::MAX as u32,
            tune: i16::MIN,
            end: i32::MAX as u32,
            loop_from: i32::MAX as u32,
            loop_to: i32::MAX as u32,
            loop_fade: u8::MAX,
            beats: u8::MAX,
            attack: u16::MAX,
            decay: u16::MAX,
            release: u16::MAX,
            root: u8::MAX,
            low: u8::MAX,
            high: u8::MAX,
            softest: u8::MAX,
            hardest: u8::MAX,
            mode: u8::MAX,
            choke: u8::MAX,
            volume: u8::MAX,
            pan: i8::MIN,
            sustain: u8::MAX,
            filter: u8::MAX,
            cutoff: u8::MAX,
            resonance: u8::MAX,
        };
        let note = Note {
            start: u16::MAX,
            length: u16::MAX,
            key: u8::MAX,
            velocity: u8::MAX,
            chance: u8::MAX,
            extra: 0,
        };
        for track in &mut project.tracks {
            (track.kind, track.volume, track.pan, track.mute) =
                (u8::MAX, u8::MAX, i8::MIN, u8::MAX);
            track.slots = [slot; SOUNDS];
            track.modulation = Modulation {
                amounts: [[-100; 8]; 8],
                lfos: [Lfo {
                    shape: 255,
                    rate: 255,
                    restart: 255,
                }; 2],
                attack: u16::MAX,
                decay: u16::MAX,
            };
            for pattern in &mut track.patterns {
                pattern.steps = u16::MAX;
                pattern.direction = u8::MAX;
                pattern.lanes = [[-100; POINTS]; LANES];
                while pattern.add(note) {}
                // Every note glitched in every way.
                let glitch = Glitch {
                    repeats: 16,
                    spacing: 2,
                    level: 2,
                    start: 95,
                    backwards: 1,
                    drop: -24,
                };
                assert!(pattern.set_glitch(0, glitch));
                pattern.glitches = [glitch; GLITCHES];
                for (at, note) in pattern.notes.iter_mut().enumerate() {
                    note.set_glitch_number((at % GLITCHES) as u8 + 1);
                }
            }
        }
        project.scenes = [[u8::MAX; TRACKS]; SCENES];
        project.scene_count = SCENES as u8;
        let part = Part {
            scene: u8::MAX,
            repeats: u8::MAX,
        };
        (project.song, project.song_len) = ([part; SONG], SONG as u8);
        let length = text(&project).len();
        assert!(length <= TEXT_MAX, "{length}");
    }
}
