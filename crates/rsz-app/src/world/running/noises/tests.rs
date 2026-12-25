// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn of_the_relays_of_a_frame_the_first_is_heard_and_a_file_is_drawn_once() {
    let files = Vfs::new(Vec::new()).expect("no files");
    let mut noises = Noises::new(Arc::default(), files, 7);
    let id = VehicleId(3);
    // a step to parallel with a click of the contactors beside it, and air let out
    noises.relays.insert(
        id,
        [
            (false, false),
            (true, false),
            (true, true),
            (true, false),
            (false, false),
        ],
    );
    noises.tell_relays(1.0);
    let told: Vec<_> = noises.kept.iter().map(|(_, own)| own.noise.clone()).collect();
    assert_eq!(
        told,
        [
            Noise::Relays(id, VehicleSound::Parallel, true),
            Noise::Relays(id, VehicleSound::Pneumatic, false),
        ]
    );
    let numbers: Vec<u64> = noises.kept.iter().map(|(_, own)| own.number).collect();
    assert_eq!(numbers, [1, 2]);

    let all: Vec<usize> = (0..40).map(|sound| drawn(7, SoundId(sound), 3)).collect();
    assert!((0..3).all(|file| all.contains(&file)) && all.iter().all(|file| *file < 3));
    assert_eq!(all[5], drawn(7, SoundId(5), 3));
    assert_eq!(drawn(7, SoundId(5), 0), 0);
}
