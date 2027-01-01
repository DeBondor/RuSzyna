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
            (true, false),
        ],
    );
    noises.tell_relays(1.0);
    let told: Vec<_> = noises.kept.iter().map(|(_, own)| own.noise.clone()).collect();
    assert_eq!(
        told,
        [
            Noise::Relays(id, VehicleSound::Parallel, true),
            Noise::Relays(id, VehicleSound::Pneumatic, false),
            Noise::Relays(id, VehicleSound::DoorPermit(Side::Right), false),
        ]
    );
    let numbers: Vec<u64> = noises.kept.iter().map(|(_, own)| own.number).collect();
    assert_eq!(numbers, [1, 2, 3]);

    let all: Vec<usize> = (0..40).map(|sound| drawn(7, SoundId(sound), 3)).collect();
    assert!((0..3).all(|file| all.contains(&file)) && all.iter().all(|file| *file < 3));
    assert_eq!(all[5], drawn(7, SoundId(5), 3));
    assert_eq!(drawn(7, SoundId(5), 0), 0);
}

/// The announcements inside a train are for those who ride in it, and not for a train beside it.
#[test]
fn a_train_beside_it_does_not_hear_what_is_announced() {
    use crate::content::files::{mount, own_world};
    use crate::content::{Content, Watch, Wish};
    use crate::world::running::making;

    let folder = tempfile::tempdir().expect("a folder");
    let world = own_world().expect("our own world");
    let write = |name: &str, text: &str| {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("it");
        std::fs::write(path, text).expect("a file");
    };
    for coach in ["twp2a", "twp2b"] {
        let name = format!("dynamic/testowo/{coach}.mmd");
        let own = std::fs::read_to_string(world.join(&name)).expect("the file");
        write(
            &name,
            &own.replace("sounds:", "sounds:\n  announcements: { stop: rsz/at }"),
        );
    }
    write("sounds/rsz/at.wav", "");
    // nothing is announced without the name of the stop
    write("sounds/sip/Testowo.wav", "");
    write("sounds/rsz/at-pl.txt", "[0][5]This is");
    let files = mount(&world, Some(folder.path()), None, false).expect("its files");
    let wish = Wish {
        scenery: "testowo_jazda.scn".into(),
        time: Some((10, 2)),
        seed: 1,
        ..Wish::default()
    };
    let content = Arc::new(Content::load(files.clone(), &wish, &Watch::default()).expect("it can be read"));
    let simulated = making::read(&content, &Watch::default()).expect("the simulation can read it");
    let mut simulation = Simulation::new(&simulated, rsz_sim::Rules::default());
    // the computer has the train at the platform announce the stop
    let find = |simulation: &Simulation, name: &str| simulation.vehicles().find(name).expect("the vehicle");
    let (coach, other) = (find(&simulation, "twp2-011"), find(&simulation, "tek4-012"));
    let mut telling = None;
    for _ in 0..20_000 {
        simulation.step();
        telling = simulation.take_happenings().into_iter().find(|happening| {
            let Happening::Driver(own) = happening else {
                return false;
            };
            // the loudspeakers need the voltage of the battery
            let body = simulation.vehicles().fleet().vehicle(coach).expect("it is there");
            matches!(own.what, Told::Announcement { .. })
                && simulation.vehicles().same_train(own.by, coach)
                && body.state.electrics.low_voltage.power_24v
        });
        if telling.is_some() {
            break;
        }
    }
    let telling = telling.expect("the stop is announced");
    assert!(!simulation.vehicles().same_train(coach, other));
    let pose = |id| {
        simulation
            .view()
            .frame(Frame::Vehicle(id))
            .expect("it is there")
            .0
    };
    let place = pose(coach).position + DVec3::Y;
    let hears = |feet: (Frame, DVec3), ear: DVec3| {
        let ears = Arc::new(Ears::default());
        ears.set(Some(Ear {
            place: ear,
            ..Ear::default()
        }));
        let mut noises = Noises::new(ears, files.clone(), 1);
        let around = Around {
            me: PlayerId(0),
            feet,
        };
        noises.hear(&simulation, &around, &telling);
        let is_said = |own: &(f64, Numbered)| matches!(own.1.noise, Noise::Announcement(..));
        (
            noises.kept.iter().any(is_said),
            !noises.take_captions(&simulation).is_empty(),
        )
    };
    let aboard = |id: VehicleId| (Frame::Vehicle(id), pose(id).to_local(place));
    assert_eq!(hears(aboard(coach), place), (true, true), "who rides in it");
    assert_eq!(hears((Frame::World, place), place), (true, true), "at its doors");
    assert_eq!(
        hears(aboard(other), place),
        (false, false),
        "in a train beside it"
    );
    // a camera which flies there listens there
    let away = (Frame::Vehicle(other), DVec3::ZERO);
    let far = pose(other).position.distance(place) > AT_THE_FEET;
    assert_eq!(hears(away, place).0, far);
}
