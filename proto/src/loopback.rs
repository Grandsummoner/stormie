//! What went to the second chip and came back (#79). Both ways are rings of eight channels,
//! so a word's place says which channel it is in.

/// The channels of one moment.
const CHANNELS: u32 = 8;
/// What the second chip says until it has seen the pattern.
pub const NOT_SEEN: u32 = 0xFF;

/// The main chip's pattern at this place.
pub const fn pattern(place: u32) -> u32 {
    0xA500_005A | place << 8
}

/// How many channels on from where it was sent a word of the pattern is, at this place.
/// None for any other word.
pub const fn arrived(word: u32, place: u32) -> Option<u32> {
    if word & 0xFF00_00FF != pattern(0) {
        return None;
    }
    let sent = (word >> 8) & 0xFFFF;
    Some(place.wrapping_sub(sent) % CHANNELS)
}

/// What the second chip sends from this place: its channel, and what it saw arrive.
pub const fn tag(place: u32, on: u32) -> u32 {
    0xB000_0000 | (place % CHANNELS) << 8 | on
}

/// From what came back: how many channels on the way there was, if the second chip saw the
/// pattern, how many the way back was, and how many words said so. None if no tag came.
pub fn shifts(got: &[u32]) -> Option<(Option<u32>, u32, usize)> {
    let read = |(place, word): (usize, &u32)| {
        (word & 0xFFFF_F800 == tag(0, 0)).then(|| {
            let channel = (word >> 8) & 7;
            let back = (place as u32).wrapping_sub(channel) % CHANNELS;
            let there = Some(word & 0xFF).filter(|on| *on != NOT_SEEN);
            (there, back)
        })
    };
    let mut tags = got.iter().enumerate().filter_map(read);
    let first = tags.next()?;
    let same = 1 + tags.filter(|other| *other == first).count();
    Some((first.0, first.1, same))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_of_the_pattern_tells_how_far_on_it_is() {
        assert_eq!(arrived(pattern(8), 8), Some(0));
        assert_eq!(arrived(pattern(8), 9), Some(1));
        assert_eq!(arrived(pattern(127), 0), Some(1));
        assert_eq!(arrived(0, 3), None);
    }

    #[test]
    fn what_comes_back_tells_both_ways() {
        let mut got = [0; 128];
        for place in 0..128u32 {
            got[((place + 3) % 128) as usize] = tag(place, 1);
        }
        assert_eq!(shifts(&got), Some((Some(1), 3, 128)));
        assert_eq!(shifts(&[tag(0, NOT_SEEN); 1]), Some((None, 0, 1)));
        assert_eq!(shifts(&[0; 128]), None);
    }
}
