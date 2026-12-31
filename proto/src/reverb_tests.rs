use super::*;

/// The loudest of each second after a click.
fn tail(size: u8, seconds: usize) -> Vec<f32> {
    let mut state = State::NONE;
    let mut memory = vec![f32::NAN; MEMORY];
    (0..seconds)
        .map(|second| {
            let mut sound = vec![[0.0; 2]; RATE as usize];
            if second == 0 {
                sound[0] = [1.0, 1.0];
            }
            for block in sound.chunks_mut(32) {
                state.run([size, 80], None, block, &mut memory);
            }
            sound
                .iter()
                .fold(0.0f32, |loudest, moment| loudest.max(moment[0].abs()))
        })
        .collect()
}

#[test]
fn a_small_room_is_soon_quiet() {
    let tail = tail(0, 3);
    assert!(tail[0] > 0.005, "{tail:?}");
    assert!(tail[2] < 0.000_01, "{tail:?}");
}

#[test]
fn the_largest_size_rings_on_and_never_grows() {
    let tail = tail(100, 20);
    assert!(tail[19] > 0.000_1, "{tail:?}");
    assert!(tail[19] < tail[1] && tail[0] < 1.0, "{tail:?}");
}

/// How loud a tone comes back, in its loudest moment of the second second.
fn tone(hz: f32) -> f32 {
    let mut state = State::NONE;
    let mut memory = vec![f32::NAN; MEMORY];
    let mut sound: Vec<[f32; 2]> = (0..2 * RATE)
        .map(|n| [libm::sinf(core::f32::consts::TAU * hz * n as f32 / RATE as f32); 2])
        .collect();
    for block in sound.chunks_mut(32) {
        state.run([50, 100], None, block, &mut memory);
    }
    let heard = &sound[RATE as usize..];
    heard
        .iter()
        .fold(0.0, |loudest, moment| loudest.max(moment[0].abs()))
}

#[test]
fn high_tones_dont_come_back_as_low_ones() {
    // At half the rate, 21 kHz would turn into 3 kHz without a filter.
    let (heard, left_out) = (tone(3000.0), tone(21_000.0));
    assert!(left_out < heard / 50.0, "{heard} {left_out}");
}

#[test]
fn a_cloud_rings_longer_shimmer_stays_bounded_and_freeze_holds() {
    let mut memory = std::vec![0.0; MEMORY];
    // The loudest moment of each second after a short burst.
    let mut run = |shimmer: u8, freeze_after: usize, size: u8| {
        let mut state = State::NONE;
        std::array::from_fn::<f32, 20, _>(|second| {
            let mut most = 0.0_f32;
            for piece in 0..1500 {
                let mut block = [[0.0; 2]; 32];
                if second == 0 && piece < 100 {
                    for (n, moment) in block.iter_mut().enumerate() {
                        *moment = [libm::sinf((piece * 32 + n) as f32 * 0.06); 2];
                    }
                }
                let cloud = Cloud {
                    shimmer,
                    freeze: second >= freeze_after,
                };
                state.run([size, 100], Some(cloud), &mut block, &mut memory);
                for [left, right] in block {
                    most = most.max(left.abs()).max(right.abs());
                }
            }
            most
        })
    };
    for size in [0, 60, 100] {
        let loud = run(100, 99, size);
        assert!(
            loud.iter().all(|most| most.is_finite() && *most < 1.5),
            "{loud:?}"
        );
        assert!(loud[19] < loud[0] * 0.7, "size {size}: {loud:?}");
    }
    let held = run(0, 2, 50);
    assert!(held[19] > held[2] * 0.5 && held[19] > 0.01, "{held:?}");
    assert!(held[19] < held[2] * 1.5, "{held:?}");
}

/// The second chip runs it two moments at a time, and it sounds as it does here.
#[test]
fn short_pieces_sound_like_long_ones() {
    let cloud = Cloud {
        shimmer: 50,
        freeze: false,
    };
    for cloud in [None, Some(cloud)] {
        let play = |piece: usize| {
            let mut state = State::NONE;
            let mut memory = std::vec![0.0; MEMORY];
            let mut sound = std::vec![[0.0f32; 2]; RATE as usize];
            sound[..64].fill([0.5, -0.2]);
            for (n, block) in sound.chunks_mut(piece).enumerate() {
                // A knob that is turned is heard at once, however short the pieces.
                let size = if n * piece < 9600 { 50 } else { 70 };
                state.run([size, 80], cloud, block, &mut memory);
            }
            sound
        };
        assert!(play(32) == play(2));
    }
}
