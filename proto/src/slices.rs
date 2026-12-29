//! Cutting a sampler's sample into slices, evenly or where something is hit. Each slice is a
//! sound of the track, played by a pad.

use crate::engine::SampleInfo;
use crate::instrument::*;
use crate::project::*;

/// The sample is looked at in at most this many pieces, and at so many values of each. So
/// even a long one is over before the sound needs more.
const PIECES: usize = 2048;
const LOOKS: usize = 24;
/// The shortest piece, in moments.
const SHORTEST: usize = 256;
/// Hits closer together than this many pieces are one.
const CLOSEST: usize = 4;
/// A slice starts this many moments before its hit: it is faded in that long.
const BEFORE: usize = 48;

/// The starts of the slices, in order. The first is always the start of the sample.
struct Starts {
    /// How hard the hit there is, and where.
    found: [(u32, u32); SLICES],
    count: usize,
}

impl Starts {
    fn evenly(frames: u32, count: usize) -> Self {
        let mut found = [(0, 0); SLICES];
        for (n, start) in found[..count].iter_mut().enumerate() {
            start.1 = (u64::from(frames) * n as u64 / count as u64) as u32;
        }
        Self { found, count }
    }

    /// The hardest hits, at most `most` with the start.
    fn at_hits(info: &SampleInfo, data: &[i16], most: usize) -> Self {
        let channels = usize::from(info.channels.max(1));
        let frames = data.len() / channels;
        let piece = frames.div_ceil(PIECES).max(SHORTEST);
        let mut starts = Self {
            found: [(0, 0); SLICES],
            count: 1,
        };
        starts.found[0].0 = u32::MAX;
        // How loud the pieces before were, the latest last.
        let mut before = [0u32; 3];
        for (n, part) in data.chunks(piece * channels).enumerate() {
            let loud = loudness(part);
            let quiet = before.iter().copied().max().unwrap_or(0);
            // Half as loud again as what came before, and not just noise.
            if n > 0 && loud > quiet + quiet / 2 + 150 {
                let at = n * piece + first_loud(part, channels, (quiet + loud) / 2);
                let at = at.saturating_sub(BEFORE);
                starts.add(loud - quiet, at as u32, most, (CLOSEST * piece) as u32);
            }
            before = [before[1], before[2], loud];
        }
        let found = &mut starts.found[..starts.count];
        crate::sort::by(found, |left, right| left.1 < right.1);
        starts
    }

    fn add(&mut self, hard: u32, at: u32, most: usize, closest: u32) {
        let near = |start: &(u32, u32)| at.abs_diff(start.1) < closest;
        if let Some(there) = self.found[..self.count]
            .iter_mut()
            .find(|start| near(start))
        {
            // The same hit, still getting louder.
            there.0 = there.0.max(hard);
            return;
        }
        if self.count < most {
            self.found[self.count] = (hard, at);
            self.count += 1;
            return;
        }
        let softest = self.found[..self.count]
            .iter_mut()
            .min_by_key(|start| start.0);
        if let Some(softest) = softest.filter(|start| start.0 < hard) {
            *softest = (hard, at);
        }
    }
}

/// The mean of some of the values, spread over the piece.
fn loudness(part: &[i16]) -> u32 {
    // Odd, so that both sides are looked at.
    let step = (part.len() / LOOKS) | 1;
    let (sum, count) = part
        .iter()
        .step_by(step)
        .fold((0, 0), |(sum, count), value| {
            (sum + u32::from(value.unsigned_abs()), count + 1)
        });
    sum / count.max(1)
}

/// The first moment of a piece that is this loud.
fn first_loud(part: &[i16], channels: usize, loud: u32) -> usize {
    let at = part
        .iter()
        .position(|value| u32::from(value.unsigned_abs()) >= loud);
    at.unwrap_or(0) / channels
}

/// Cut the sample of the track's first sound again, as the track's settings say. The slices
/// take the first sound's settings, but for where they are. `data` is all of the pool.
pub fn cut(track: &mut Track, info: &SampleInfo, data: &[i16]) {
    let count = usize::from(track.own[SLICE_COUNT]).clamp(1, SLICES);
    let start = info.start as usize;
    let Some(data) = data.get(start..start + info.values()) else {
        return;
    };
    let starts = if track.own[SLICE_AT_HITS] != 0 {
        Starts::at_hits(info, data, count)
    } else {
        Starts::evenly(info.frames, count)
    };
    let like = track.slots[0];
    track.slots[..SLICES].fill(Slot::EMPTY);
    let found = &starts.found[..starts.count];
    for (n, (slot, start)) in track.slots.iter_mut().zip(found).enumerate() {
        let next = found.get(n + 1).map_or(info.frames, |next| next.1);
        *slot = Slot {
            start: start.1,
            end: next,
            loop_from: 0,
            loop_to: 0,
            tune: 0,
            pan: 0,
            volume: 100,
            // One slice stops the one before, as on other samplers.
            choke: 1,
            ..like
        };
    }
}

/// How many slices there are.
pub fn count(track: &Track) -> usize {
    let slots = track.slots[..SLICES].iter();
    slots.filter(|slot| slot.sample != 0).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sampler track with a sample of 2 s that is hit at these moments, each hit softer
    /// than the one before.
    fn track(hits: &[usize]) -> (Box<Project>, SampleInfo, Vec<i16>) {
        let mut project = boxed();
        let track = &mut project.tracks[0];
        (track.kind, track.own) = (SAMPLER, usual(SAMPLER));
        track.slots[0].sample = 1;
        let mut data = vec![0i16; 2 * 96_000];
        for (n, hit) in hits.iter().enumerate() {
            for at in *hit..96_000.min(hit + 8000) {
                let faded = 20_000.0 * (-((at - hit) as f32) / 1500.0).exp();
                let value = (at as f32 * 0.3).sin() * faded / (n + 1) as f32;
                data[2 * at] = data[2 * at].saturating_add(value as i16);
                data[2 * at + 1] = data[2 * at];
            }
        }
        let info = SampleInfo {
            frames: 96_000,
            channels: 2,
            ..SampleInfo::default()
        };
        (project, info, data)
    }

    fn starts(track: &Track) -> Vec<u32> {
        let slots = track.slots[..count(track)].iter();
        slots.map(|slot| slot.start).collect()
    }

    #[test]
    fn even_slices_cover_the_sample() {
        let (mut project, info, data) = track(&[]);
        let track = &mut project.tracks[0];
        (track.own[SLICE_AT_HITS], track.own[SLICE_COUNT]) = (0, 3);
        track.slots[0].release = 77;
        cut(track, &info, &data);
        assert_eq!(starts(track), [0, 32_000, 64_000]);
        let ends: Vec<u32> = track.slots[..3].iter().map(|slot| slot.end).collect();
        assert_eq!(ends, [32_000, 64_000, 96_000]);
        assert!(track.slots[..3].iter().all(|slot| slot.release == 77));
        assert_eq!(track.slots[3], Slot::EMPTY);
        track.own[SLICE_COUNT] = 64;
        cut(track, &info, &data);
        assert_eq!(count(track), 64);
    }

    #[test]
    fn hits_are_found_where_they_are() {
        let hits = [0, 20_000, 41_000, 60_500, 80_000];
        let (mut project, info, data) = track(&hits);
        let track = &mut project.tracks[0];
        cut(track, &info, &data);
        let found = starts(track);
        assert_eq!(found.len(), hits.len(), "{found:?}");
        for (found, hit) in found.iter().zip(hits) {
            let early = hit as i64 - i64::from(*found);
            let whole = if hit == 0 { 0 } else { 40 };
            assert!((whole..=100).contains(&early), "{found} for {hit}");
        }
        // Fewer slices keep the hardest hits.
        track.own[SLICE_COUNT] = 3;
        cut(track, &info, &data);
        let found = starts(track);
        assert_eq!(found.len(), 3);
        assert!(found[1].abs_diff(20_000) < 100 && found[2].abs_diff(41_000) < 100);
    }

    #[test]
    fn silence_is_one_slice() {
        let (mut project, info, data) = track(&[]);
        cut(&mut project.tracks[0], &info, &data);
        assert_eq!(starts(&project.tracks[0]), [0]);
    }
}
