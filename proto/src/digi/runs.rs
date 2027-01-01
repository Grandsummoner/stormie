//! The screen packed for the PC's mirror: each run of one colour as its length and the
//! colour, 2 bytes each. The screens are mostly flat, so this is a small part of them.

/// The longest run. A packet of 512 bytes holds 128 of them and is filled between the
/// other work of the main loop, so this bounds how long that work waits.
const LONGEST: usize = 64;

/// Pack from `pixels`, 2 bytes each, as much as fits in `out`. Returns the bytes taken and
/// the bytes written.
pub fn pack(pixels: &[u8], out: &mut [u8]) -> (usize, usize) {
    let (mut taken, mut written) = (0, 0);
    while written + 4 <= out.len() && taken + 2 <= pixels.len() {
        let pixel = &pixels[taken..taken + 2];
        let (rest, _) = pixels[taken..].as_chunks::<2>();
        let same = rest
            .iter()
            .take(LONGEST)
            .take_while(|&next| next == pixel)
            .count();
        out[written..written + 2].copy_from_slice(&(same as u16).to_le_bytes());
        out[written + 2..written + 4].copy_from_slice(pixel);
        taken += 2 * same;
        written += 4;
    }
    (taken, written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_give_back_the_pixels() {
        let pixels = [1, 2, 1, 2, 1, 2, 3, 4];
        let mut out = [0; 64];
        assert_eq!(pack(&pixels, &mut out), (8, 8));
        assert_eq!(out[..8], [3, 0, 1, 2, 1, 0, 3, 4]);
        assert_eq!(pack(&pixels, &mut out[..6]), (6, 4));
    }
}
