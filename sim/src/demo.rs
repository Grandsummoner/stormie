//! A made up project with sounds made here, so that every page has something on it.

use std::f32::consts::TAU;

use shokado_proto::instrument;
use shokado_proto::project::*;
use shokado_proto::ui::Ui;
use shokado_proto::wav::{self, Wav};
use shokado_proto::wavetable::{self, Dice, WAVE};

use crate::library::{Item, Preset, Source};
use crate::machine::{named, Machine, Sound};

const RATE: f32 = 48_000.0;
/// One period of the looped tones, close to C3.
const PERIOD: usize = 184;

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

fn once(seconds: f32, mut wave: impl FnMut(f32) -> f32) -> Sound {
    let data = (0..(RATE * seconds) as usize)
        .map(|n| (wave(n as f32 / RATE).clamp(-1.0, 1.0) * 30_000.0) as i16)
        .collect();
    Sound {
        data,
        channels: 1,
        loop_start: 0,
        loop_end: 0,
        rate: RATE as u32,
        waves: 0,
    }
}

/// A tone that goes round: `wave` gets the part of one period, 0 to 1.
fn tone(wave: impl Fn(f32) -> f32) -> Sound {
    let mut sound = once(PERIOD as f32 * 64.0 / RATE, |time| {
        wave((time * RATE / PERIOD as f32).fract())
    });
    sound.loop_end = (PERIOD * 64) as u32;
    sound
}

fn harmonics(part: f32, loudness: &[f32]) -> f32 {
    loudness
        .iter()
        .enumerate()
        .map(|(n, level)| level * (TAU * part * (n + 1) as f32).sin())
        .sum()
}

fn kit(noise: &mut Noise) -> Vec<(&'static str, Sound)> {
    let mut phase = 0.0;
    let kick = once(0.4, |time| {
        phase += TAU * (45.0 + 110.0 * (-time * 30.0).exp()) / RATE;
        phase.sin() * (-time * 9.0).exp()
    });
    let snare = once(0.3, |time| {
        noise.next() * 0.6 * (-time * 16.0).exp()
            + (TAU * 190.0 * time).sin() * 0.4 * (-time * 25.0).exp()
    });
    let clap = once(0.3, |time| {
        let bursts = if time < 0.03 {
            (time * 100.0).fract()
        } else {
            1.0
        };
        noise.next() * 0.6 * bursts * (-time * 14.0).exp()
    });
    let closed = once(0.08, |time| noise.next() * 0.4 * (-time * 60.0).exp());
    let open = once(0.5, |time| noise.next() * 0.35 * (-time * 7.0).exp());
    let tom = once(0.4, |time| {
        (TAU * 110.0 * time * (1.0 + (-time * 20.0).exp())).sin() * (-time * 9.0).exp()
    });
    let rim = once(0.05, |time| {
        (TAU * 900.0 * time).sin() * 0.6 * (-time * 90.0).exp()
    });
    let cymbal = once(1.6, |time| noise.next() * 0.25 * (-time * 2.5).exp());
    vec![
        ("Kick", kick),
        ("Snare", snare),
        ("Clap", clap),
        ("Hat cl", closed),
        ("Hat op", open),
        ("Tom", tom),
        ("Rim", rim),
        ("Cymbal", cymbal),
    ]
}

fn percussion(noise: &mut Noise) -> Vec<(&'static str, Sound)> {
    let shaker = once(0.1, |time| noise.next() * 0.3 * (time * 60.0).min(1.0));
    let bell = once(0.3, |time| {
        let square = |hz: f32| (TAU * hz * time).sin().signum();
        (square(540.0) + square(800.0)) * 0.2 * (-time * 12.0).exp()
    });
    let conga = once(0.25, |time| {
        (TAU * 260.0 * time).sin() * 0.7 * (-time * 14.0).exp()
    });
    vec![("Shaker", shaker), ("Bell", bell), ("Conga", conga)]
}

fn add_kit(machine: &mut Machine, track: usize, folder: &str, sounds: Vec<(&str, Sound)>) {
    for (place, (name, sound)) in sounds.into_iter().enumerate() {
        let number = machine.add(&format!("/{folder}/{name}.wav"), sound);
        machine.project.tracks[track].slots[place].sample = number;
    }
}

fn add_keys(machine: &mut Machine, track: usize, name: &str, sound: Sound, slot: Slot) {
    let number = machine.add(&format!("/Demo/{name}.wav"), sound);
    let to = &mut machine.project.tracks[track];
    to.kind = KEYS;
    to.slots[0] = Slot {
        sample: number,
        ..slot
    };
}

/// A pattern of one bar: (step, steps, note).
fn play(machine: &mut Machine, track: usize, pattern: usize, notes: &[(u32, u32, u8)]) {
    for &(step, steps, key) in notes {
        machine.project.tracks[track].patterns[pattern].add(Note {
            start: (step * STEP) as u16,
            length: (steps * STEP) as u16,
            key,
            velocity: 100,
            chance: 100,
            extra: 0,
        });
    }
}

/// One drum on these steps.
fn beat(machine: &mut Machine, track: usize, pattern: usize, drum: u8, steps: &[u32]) {
    let notes: Vec<_> = steps
        .iter()
        .map(|step| (*step, 1, FIRST_PAD + drum))
        .collect();
    play(machine, track, pattern, &notes);
}

fn drum_patterns(machine: &mut Machine) {
    let every_other: Vec<u32> = (0..16).step_by(2).collect();
    for pattern in 0..3 {
        beat(machine, 0, pattern, 0, &[0, 4, 8, 12]);
        beat(machine, 0, pattern, 3, &every_other);
    }
    beat(machine, 0, 1, 1, &[4, 12]);
    beat(machine, 0, 2, 1, &[4, 12]);
    beat(machine, 0, 2, 2, &[12]);
    beat(machine, 0, 2, 4, &[7, 15]);
    beat(machine, 6, 0, 0, &every_other);
    beat(machine, 6, 1, 2, &[3, 6, 11, 14]);
}

fn note_patterns(machine: &mut Machine) {
    let low = [(0, 3, 36), (3, 2, 36), (6, 2, 48), (10, 2, 39), (14, 2, 41)];
    play(machine, 1, 0, &low);
    play(
        machine,
        1,
        1,
        &[(0, 6, 41), (8, 2, 39), (11, 2, 36), (14, 2, 34)],
    );
    for key in [60, 63, 67] {
        play(machine, 2, 0, &[(2, 2, key), (10, 2, key)]);
        play(machine, 3, 0, &[(0, 16, key)]);
        play(machine, 3, 1, &[(0, 8, key - 2), (8, 8, key)]);
    }
    let lead = [(0, 2, 72), (3, 1, 75), (6, 2, 79), (12, 4, 77)];
    play(machine, 4, 0, &lead);
    play(machine, 5, 0, &[(0, 4, 67), (8, 4, 65)]);
    play(machine, 7, 0, &[(14, 2, 60)]);
}

/// The demo's scenes remember the mix: the break turns the drums down and the keys up in the
/// reverb.
fn mixes(machine: &mut Machine, ui: &mut Ui) {
    for number in 0..usize::from(machine.project.scene_count) {
        ui.keep_sound(number, &mut machine.project);
    }
    let (sends, volume) = (
        machine.project.sends.reverb,
        machine.project.tracks[0].volume,
    );
    machine.project.sends.reverb[2] = 80;
    machine.project.tracks[0].volume = 40;
    ui.keep_sound(4, &mut machine.project);
    machine.project.sends.reverb = sends;
    machine.project.tracks[0].volume = volume;
}

/// Scenes, and a song made of them.
fn arrangement(machine: &mut Machine, ui: &mut Ui) {
    // Which pattern each track plays. 7 is left empty, for silence.
    let scenes = [
        ("Intro", [0, 7, 7, 0, 7, 7, 0, 7]),
        ("Verse", [1, 0, 0, 0, 7, 7, 0, 7]),
        ("Build", [1, 0, 0, 1, 7, 0, 1, 0]),
        ("Drop", [2, 1, 0, 1, 0, 0, 1, 7]),
        ("Break", [7, 7, 0, 0, 0, 0, 7, 7]),
        ("Outro", [0, 0, 7, 0, 7, 7, 7, 7]),
    ];
    for (number, (name, patterns)) in scenes.into_iter().enumerate() {
        machine.project.scenes[number] = patterns;
        ui.extras.scene_names[number] = named(name);
    }
    machine.project.scene_count = scenes.len() as u8;
    for (number, repeats) in [2, 4, 2, 4, 2, 2].into_iter().enumerate() {
        machine.project.song[number] = Part {
            scene: number as u8,
            repeats,
        };
    }
    machine.project.song_len = 6;
}

fn melodic(machine: &mut Machine) {
    let saw = tone(|part| harmonics(part, &[0.5, 0.25, 0.17, 0.12, 0.1, 0.08, 0.07]));
    let piano = tone(|part| harmonics(part, &[0.6, 0.25, 0.05, 0.08]));
    let strings = tone(|part| harmonics(part, &[0.35, 0.2, 0.15, 0.1, 0.08]));
    let square = tone(|part| harmonics(part, &[0.45, 0.0, 0.15, 0.0, 0.09, 0.0, 0.06]));
    let voice = tone(|part| harmonics(part, &[0.3, 0.3, 0.05, 0.02, 0.2]));
    let sweep = once(1.2, |time| {
        (TAU * (200.0 + 900.0 * time) * time).sin() * 0.3 * (1.2 - time)
    });
    let gate = Slot {
        mode: LOOP,
        release: 60,
        ..Slot::EMPTY
    };
    let bass = Slot {
        filter: LOW_PASS,
        cutoff: 55,
        resonance: 40,
        decay: 200,
        sustain: 60,
        ..gate
    };
    add_keys(machine, 1, "Bass", saw, bass);
    let keys = Slot {
        decay: 600,
        sustain: 20,
        ..gate
    };
    add_keys(machine, 2, "Keys", piano, keys);
    let pad = Slot {
        attack: 300,
        release: 600,
        volume: 60,
        ..gate
    };
    add_keys(machine, 3, "Pad", strings, pad);
    add_keys(machine, 4, "Lead", square, Slot { volume: 60, ..gate });
    add_keys(machine, 5, "Vox", voice, Slot { attack: 60, ..gate });
    add_keys(machine, 7, "Sweep", sweep, Slot::EMPTY);
}

/// A preset of keys made of one sound.
fn keys_preset(name: &str, sound: Sound, slot: Slot) -> Item {
    let parts = vec![(format!("/Presets/{name}.wav"), sound, slot)];
    let source = Source::Made(parts);
    Item::Preset(
        name.to_string(),
        Preset {
            kind: KEYS,
            own: [0; OWN],
            source,
        },
    )
}

fn kit_preset(name: &str, sounds: Vec<(&str, Sound)>) -> Item {
    let parts = sounds
        .into_iter()
        .map(|(sound_name, sound)| {
            let path = format!("/Presets/{name}/{sound_name}.wav");
            (path, sound, Slot::EMPTY)
        })
        .collect();
    let source = Source::Made(parts);
    Item::Preset(
        name.to_string(),
        Preset {
            kind: DRUMS,
            own: [0; OWN],
            source,
        },
    )
}

/// Some folders of made up presets to browse.
pub fn presets() -> Vec<Item> {
    let gate = Slot {
        mode: LOOP,
        release: 60,
        ..Slot::EMPTY
    };
    let filtered = |cutoff, resonance| Slot {
        filter: LOW_PASS,
        cutoff,
        resonance,
        ..gate
    };
    let saw = || tone(|part| harmonics(part, &[0.5, 0.25, 0.17, 0.12, 0.1, 0.08, 0.07]));
    let square = || tone(|part| harmonics(part, &[0.45, 0.0, 0.15, 0.0, 0.09, 0.0, 0.06]));
    let soft = || tone(|part| harmonics(part, &[0.6, 0.08]));
    let folder = |name: &str, items| Item::Folder(name.to_string(), items);
    let mut noise = Noise(0x0BAD_CAFE);
    vec![
        folder(
            "Bass",
            vec![
                folder(
                    "Analog",
                    vec![
                        keys_preset("Reese bass, long and detuned", saw(), filtered(45, 60)),
                        keys_preset("Rubber pluck", square(), filtered(40, 30)),
                        keys_preset("Acid line with slide", saw(), filtered(62, 80)),
                    ],
                ),
                folder(
                    "Sub and 808",
                    vec![keys_preset("Round bass for dub, soft attack", soft(), gate)],
                ),
            ],
        ),
        folder(
            "Keys",
            vec![
                keys_preset("Organ", square(), gate),
                keys_preset("Soft keys", soft(), gate),
            ],
        ),
        folder(
            "Drum kits",
            vec![
                kit_preset("Demo kit", kit(&mut noise)),
                kit_preset("Percussion", percussion(&mut noise)),
            ],
        ),
    ]
}

pub fn fill(machine: &mut Machine, ui: &mut Ui) {
    let mut noise = Noise(0x1234_5678);
    add_kit(machine, 0, "Demo/Drums", kit(&mut noise));
    add_kit(machine, 6, "Demo/Perc", percussion(&mut noise));
    melodic(machine);
    drum_patterns(machine);
    note_patterns(machine);
    arrangement(machine, ui);
    machine.project.swing = 54;
    for (track, name) in ["Drums", "Bass", "Keys", "Pad", "Lead", "Vox", "Perc", "FX"]
        .into_iter()
        .enumerate()
    {
        ui.extras.track_names[track] = named(name);
        machine.project.tracks[track].volume = [90, 70, 55, 50, 45, 50, 60, 40][track];
    }
    mixes(machine, ui);
    engines(machine);
    // There is no battery or card to ask here.
    (ui.extras.battery, ui.extras.card_free) = (Some(82), Some(96));
}

/// A track for each kind of instrument that plays one sample or none.
fn engines(machine: &mut Machine) {
    tables(machine);
    let pad = &mut machine.project.tracks[3];
    (pad.kind, pad.own) = (GRANULAR, instrument::usual(GRANULAR));
    // A bar of drums, cut at its hits.
    let mut noise = Noise(0x0F0F_1234);
    let beat = once(2.0, |time| {
        let step = (time * 8.0) as usize;
        let since = time - step as f32 / 8.0;
        let low = matches!(step, 0 | 3 | 8 | 10);
        let level = [0.9, 0.0, 0.35, 0.8, 0.7, 0.0, 0.35, 0.0][step % 8];
        let fall = (-since * if low { 12.0 } else { 30.0 }).exp();
        let body = if low {
            (since * 55.0 * TAU).sin()
        } else {
            noise.next() * 0.6
        };
        level * fall * body
    });
    let number = machine.add("/Demo/Beat 120.wav", beat);
    for track in [5, 7] {
        let on = &mut machine.project.tracks[track];
        on.slots.fill(Slot::EMPTY);
        on.slots[0].sample = number;
        (on.kind, on.own) = (SAMPLER, instrument::usual(SAMPLER));
        machine.cut_slices(track);
    }
    machine.random_waves(4, &mut Dice::new(7));
}

/// Some wavetables, each a move from one sound to another.
fn tables(machine: &mut Machine) {
    type Shape = fn(f32, f32) -> f32;
    let shapes: [(&str, Shape); 5] = [
        ("Sine to saw", |turn, at| {
            (1..40)
                .map(|n| (turn * n as f32 * TAU).sin() / n as f32 * at.powi(n - 1).min(1.0))
                .sum()
        }),
        ("Pulse width", |turn, at| {
            if turn < 0.5 - 0.45 * at {
                1.0
            } else {
                -1.0
            }
        }),
        ("Folded", |turn, at| {
            ((turn * TAU).sin() * (1.0 + 7.0 * at)).sin()
        }),
        ("Bell", |turn, at| {
            (turn * TAU + (turn * 3.0 * TAU).sin() * 4.0 * at).sin()
        }),
        ("Vowels", |turn, at| {
            (1..24)
                .map(|n| {
                    let away = (n as f32 - 2.0 - 14.0 * at) / 3.0;
                    (turn * n as f32 * TAU).sin() * (-away * away).exp()
                })
                .sum()
        }),
    ];
    for (name, shape) in shapes {
        let bytes: Vec<u8> = (0..32 * WAVE)
            .map(|n| shape((n % WAVE) as f32 / WAVE as f32, (n / WAVE) as f32 / 31.0))
            .flat_map(|value| (value * 0.2).to_le_bytes())
            .collect();
        let wav = Wav {
            rate: 48_000,
            channels: 1,
            sample: wav::Sample::Float32,
            data: 0,
            frames: 32 * WAVE,
        };
        let mut data = vec![0; 32 * wavetable::FULL];
        let waves = wavetable::load(&wav, None, &mut data, |from, len| {
            bytes.get(from..from + len).ok_or("past the end")
        });
        let sound = Sound {
            data,
            channels: 1,
            loop_start: 0,
            loop_end: 0,
            rate: 48_000,
            waves: waves.expect("it was just made"),
        };
        machine.add_table(&format!("/Wavetables/{name}.wav"), sound);
    }
}
