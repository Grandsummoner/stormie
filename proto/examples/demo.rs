//! Play a demo on the PC with the same engine as on the bento, into WAV files.
//!
//!   cargo run --release --example demo -- <folder to write to>
//!
//! The sounds are made here, so it needs no sample files.

use std::f32::consts::TAU;
use std::path::Path;

use shokado_proto::engine::{Engine, SampleInfo, Source, EMPTY_BANK};
use shokado_proto::project::*;
use shokado_proto::{sample, wav};

const RATE: u32 = 48_000;

fn noise(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// `seconds` of `wave(time)`.
fn sound(rate: u32, seconds: f32, mut wave: impl FnMut(f32) -> f32) -> Vec<i16> {
    (0..(rate as f32 * seconds) as usize)
        .map(|n| (wave(n as f32 / rate as f32).clamp(-1.0, 1.0) * 32000.0) as i16)
        .collect()
}

fn write_wav(path: &Path, frames: &[[i16; 2]]) {
    let data: Vec<u8> = frames
        .iter()
        .flatten()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 4).to_le_bytes());
    file.extend(b"\x04\0\x10\0data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    std::fs::write(path, file).unwrap();
    println!("{}", path.display());
}

/// Kick, snare, closed and open hat, and a saw for the bass.
fn sounds() -> [Vec<i16>; 5] {
    let mut seed = 0x1234_5678;
    let mut phase = 0.0f32;
    let kick = sound(RATE, 0.4, |time| {
        phase += TAU * (45.0 + 110.0 * (-time * 30.0).exp()) / RATE as f32;
        phase.sin() * (-time * 9.0).exp()
    });
    let snare = sound(RATE, 0.3, |time| {
        (noise(&mut seed) * 0.7 * (-time * 16.0).exp())
            + (TAU * 190.0 * time).sin() * 0.4 * (-time * 25.0).exp()
    });
    let closed = sound(RATE, 0.08, |time| {
        noise(&mut seed) * 0.5 * (-time * 60.0).exp()
    });
    let open = sound(RATE, 0.5, |time| {
        noise(&mut seed) * 0.4 * (-time * 7.0).exp()
    });
    // One period of a soft saw at C3 lasts 183.47 moments, so loop many of them.
    let hz = 261.626;
    let saw = sound(RATE, 2.0, |time| {
        (1..30)
            .map(|harmonic| (TAU * hz * harmonic as f32 * time).sin() / harmonic as f32)
            .sum::<f32>()
            * 0.35
    });
    [kick, snare, closed, open, saw]
}

fn note(track: &mut Track, step: u32, steps: u32, key: u8, velocity: u8) {
    track.patterns[0].add(Note {
        start: (step * STEP) as u16,
        length: (steps * STEP) as u16,
        key,
        velocity,
        chance: 100,
        extra: 0,
    });
}

/// Two bars on a kit of the first four samples.
fn drums(track: &mut Track) {
    track.volume = 90;
    for (number, slot) in track.slots.iter_mut().take(4).enumerate() {
        slot.sample = number as u16 + 1;
    }
    // The closed hat cuts off the open one.
    for hat in &mut track.slots[2..4] {
        (hat.choke, hat.pan) = (1, 25);
    }
    track.patterns[0].steps = 32;
    for step in [0, 7, 8, 16, 23, 24, 27] {
        note(track, step, 1, FIRST_PAD, 120);
    }
    for step in [4, 12, 20, 28] {
        note(track, step, 1, FIRST_PAD + 1, 110);
    }
    for step in (0..32).step_by(2) {
        let (pad, velocity) = if step % 16 == 14 {
            (3, 90)
        } else {
            (2, if step % 4 == 0 { 90 } else { 65 })
        };
        note(track, step, 1, FIRST_PAD + pad, velocity);
    }
    note(track, 31, 1, FIRST_PAD + 2, 50);
}

/// Two bars on the saw, the fifth sample.
fn bass(track: &mut Track) {
    track.kind = KEYS;
    track.slots[0] = Slot {
        sample: 5,
        mode: GATE,
        attack: 2,
        decay: 200,
        sustain: 40,
        release: 60,
        filter: LOW_PASS,
        cutoff: 45,
        resonance: 60,
        ..Slot::EMPTY
    };
    track.volume = 80;
    track.patterns[0].steps = 32;
    for (step, steps, key) in [
        (0, 3, 36),
        (3, 2, 36),
        (6, 2, 48),
        (10, 2, 39),
        (14, 2, 41),
        (16, 3, 36),
        (19, 2, 36),
        (22, 2, 46),
        (26, 2, 43),
        (30, 2, 34),
    ] {
        note(track, step, steps, key, 110);
    }
}

fn beat(folder: &Path) {
    // Safe: a project is plain numbers, for which zero is fine.
    let mut project: Box<Project> = unsafe { Box::new_zeroed().assume_init() };
    project.clear();
    let mut bank = EMPTY_BANK;
    let mut data = Vec::new();
    for (info, sound) in bank.iter_mut().zip(sounds()) {
        *info = SampleInfo {
            start: data.len() as u32,
            frames: sound.len() as u32,
            channels: 1,
            loop_start: 0,
            loop_end: 0,
            rate: 48_000,
            file_rate: 48_000,
            head: 0,
            stored: 0,
            waves: 0,
        };
        data.extend(sound);
    }
    drums(&mut project.tracks[0]);
    bass(&mut project.tracks[1]);
    project.tempo = 1100;
    project.swing = 58;

    let source = Source {
        project: &project,
        bank: &bank,
        data: &data,
        streamed: shokado_proto::stream::Streamed::NONE,
    };
    let mut engine = Box::new(Engine::new());
    engine.set_loudness(20);
    engine.play(&project, false);
    // Four times the two bars. The bento plays at most a fifth of full scale, so turn up.
    let moments = (RATE as f32 * 60.0 / 110.0 * 32.0) as usize;
    let out: Vec<[i16; 2]> = (0..moments)
        .map(|_| {
            engine
                .next(&source)
                .map(|sample| ((sample >> 16) * 4) as i16)
        })
        .collect();
    write_wav(&folder.join("shokado-engine-demo.wav"), &out);
}

/// The same 44.1 kHz sweep, converted the old way (straight lines) and the new way.
fn sweeps(folder: &Path) {
    let mut angle = 0.0f32;
    let sweep = sound(44_100, 6.0, |time| {
        angle = (angle + TAU * 500.0 * 40f32.powf(time / 6.0) / 44_100.0) % TAU;
        angle.sin() * 0.3
    });
    let file: Vec<u8> = sweep
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let info = wav::Wav {
        rate: 44_100,
        channels: 1,
        sample: wav::Sample::Int16,
        data: 0,
        frames: sweep.len(),
    };
    let mut table = [0.0; sample::TABLE];
    sample::make_table(&mut table);
    let mut new = vec![0; sample::frames(&info)];
    sample::convert(&info, &file, &table, 0, &mut new);
    write_wav(
        &folder.join("shokado-sweep-new-conversion.wav"),
        &new.into_iter()
            .map(|sample| [sample; 2])
            .collect::<Vec<_>>(),
    );
    let mut player = wav::Player::new(info, 20);
    let old: Vec<[i16; 2]> = std::iter::from_fn(|| {
        (!player.done()).then(|| player.next(&file).map(|sample| ((sample >> 16) * 5) as i16))
    })
    .collect();
    write_wav(&folder.join("shokado-sweep-old-conversion.wav"), &old);
}

fn main() {
    let folder = std::env::args().nth(1).expect("which folder to write to?");
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    beat(folder);
    sweeps(folder);
}
