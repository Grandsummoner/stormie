//! What came back from the second chip, against what was sent to it (#79). Both are rings
//! that started at the same word, so what comes back is what was sent, turned by the delay.

/// The delay in words, and how many of the words are right with it. None if the first word
/// sent is nowhere in what came back.
pub fn delay(sent: &[u32], got: &[u32]) -> Option<(usize, usize)> {
    let first = sent.first()?;
    let late = got.iter().position(|word| word == first)?;
    let right = sent
        .iter()
        .enumerate()
        .filter(|(at, word)| got.get((at + late) % got.len()) == Some(word))
        .count();
    Some((late, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_ring_is_all_right() {
        let sent = [1, 2, 3, 4, 5, 6, 7, 8];
        let mut got = sent;
        got.rotate_right(3);
        assert_eq!(delay(&sent, &got), Some((3, 8)));
        got[0] = 0;
        assert_eq!(delay(&sent, &got), Some((3, 7)));
        assert_eq!(delay(&sent, &[0; 8]), None);
    }
}
