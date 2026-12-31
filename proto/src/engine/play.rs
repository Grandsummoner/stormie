//! Between a pressed key and the sounds: chords, their strum, and the arpeggiators.

use super::*;
use crate::chords;
use crate::glitch::Glitch;

/// Notes of strummed chords that wait for their moment.
pub(super) const WAITING: usize = 16;

#[derive(Debug, Clone, Copy)]
pub(super) struct Waiting {
    track: u8,
    /// Blocks until it starts.
    blocks: u32,
    struck: Struck,
}

impl Waiting {
    pub(super) fn is_of(&self, track: usize) -> bool {
        usize::from(self.track) == track
    }
}

impl Engine {
    /// A key of a track is pressed, by a finger or the sequencer: start its sound, or those
    /// of its chord.
    pub(super) fn strike(&mut self, source: &Source, track: usize, struck: Struck) {
        let Some(of) = source.project.tracks.get(track) else {
            return;
        };
        if !chords::plays_chords(of) {
            self.start(source, track, struck);
            return;
        }
        if one_at_a_time(of) {
            // One chord at a time.
            self.drop_waiting(|waits| waits.is_of(track));
            let voices = self.voices.iter_mut();
            voices
                .filter(|voice| usize::from(voice.track) == track)
                .for_each(kill);
        }
        let apart = u32::from(of.play.strum) * 5 * RATE / 1000;
        let keys = chords::keys(source.project, of, struck.key);
        for (n, key) in keys.as_slice().iter().enumerate() {
            let struck = Struck {
                locked: crate::digi::locks::Locked::NONE,
                key: *key,
                together: keys.as_slice().len() as u8,
                ..struck
            };
            let blocks = n as u32 * apart / BLOCK as u32;
            let free = self.waiting.iter_mut().find(|place| place.is_none());
            match free {
                Some(place) if blocks > 0 => {
                    *place = Some(Waiting {
                        track: track as u8,
                        blocks,
                        struck,
                    });
                }
                _ => self.start(source, track, struck),
            }
        }
    }

    pub(super) fn drop_waiting(&mut self, mut gone: impl FnMut(&Waiting) -> bool) {
        for place in &mut self.waiting {
            if place.as_ref().is_some_and(&mut gone) {
                *place = None;
            }
        }
    }

    /// A finger let go before all of the chord was there. Sounds that play to the end come
    /// anyway.
    pub(super) fn let_go_waiting(&mut self, project: &Project, track: usize, by: u8) {
        let of = &project.tracks[track];
        self.drop_waiting(|waits| {
            let Struck {
                key,
                velocity,
                ticks,
                ..
            } = waits.struck;
            let slot = of.slot_for(key, velocity);
            let to_the_end = slot.is_some_and(|slot| of.slots[slot].mode == ONE_SHOT);
            waits.is_of(track) && waits.struck.by == by && ticks == 0 && !to_the_end
        });
    }

    /// Start what has waited long enough. Once for each block.
    pub(super) fn start_waiting(&mut self, source: &Source) {
        for n in 0..WAITING {
            let Some(waits) = &mut self.waiting[n] else {
                continue;
            };
            waits.blocks -= 1;
            if waits.blocks == 0 {
                let (track, struck) = (waits.track, waits.struck);
                self.waiting[n] = None;
                self.start(source, track.into(), struck);
            }
        }
    }

    /// The tick that comes next, for the arpeggiators: they also run while the sequencer
    /// doesn't, and in the count-in.
    pub(super) fn arp_tick(&self) -> u32 {
        if !self.playing {
            self.idle
        } else if self.counting > 0 {
            self.counting.next_multiple_of(BAR) - self.counting
        } else {
            self.tick
        }
    }

    /// Whether ticks have to pass though the sequencer is stopped.
    pub(super) fn arps_run(&self) -> bool {
        self.arps.iter().any(Arp::runs) || self.voices.iter().any(|voice| voice.ticks > 0)
    }

    /// A finger presses a key of a track with an arpeggiator.
    pub(super) fn press_arp(&mut self, project: &Project, track: usize, key: u8, velocity: u8) {
        if !self.playing && !self.arps_run() {
            // The first tick is right now.
            (self.idle, self.count) = (0, TICK);
        }
        let tick = self.arp_tick();
        self.arps[track].press(key, velocity, tick, &project.tracks[track].play);
    }

    /// A tick has passed: what the sequencer or an arpeggiator started gets shorter.
    pub(super) fn pass_tick(&mut self, project: &Project) {
        for voice in &mut self.voices {
            if voice.ticks > 0 {
                voice.ticks -= 1;
                if voice.ticks == 0 {
                    voice.held = false;
                    if matches!(voice.stage, Stage::Attack | Stage::Decay) {
                        voice.stage = Stage::Release;
                    }
                }
            }
        }
        for waits in self.waiting.iter_mut().flatten() {
            if waits.struck.ticks > 1 {
                waits.struck.ticks -= 1;
            }
        }
        for (arp, track) in self.arps.iter_mut().zip(&project.tracks) {
            if chords::plays_arp(track) {
                arp.pass(track.play.hold);
            } else if arp.runs() {
                *arp = Arp::NONE;
            }
        }
    }

    /// Start the notes of the arpeggiators for this tick.
    pub(super) fn run_arps(&mut self, source: &Source, tick: u32) {
        // How late every second sixteenth is.
        let swing = swing(source.project.swing, STEP as u16);
        for number in 0..TRACKS {
            if !self.arps[number].runs() {
                continue;
            }
            let track = &source.project.tracks[number];
            self.stir();
            let random = self.random;
            let next = self.arps[number].next(source.project, track, tick, swing, random);
            let Some((key, velocity, ticks)) = next else {
                continue;
            };
            let over = self.lead(number).is_some_and(|n| self.voices[n].ticks > 0);
            let struck = Struck {
                locked: crate::digi::locks::Locked::NONE,
                key,
                by: key,
                velocity,
                ticks,
                over,
                together: 1,
                glitch: Glitch::NONE,
            };
            self.start(source, number, struck);
        }
    }
}
