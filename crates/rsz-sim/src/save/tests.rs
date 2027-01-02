// SPDX-License-Identifier: MPL-2.0
//! Saved drives which go on in their scenery after it was changed, in a small world made up here.

use std::path::Path;
use std::sync::Arc;

use rsz_core::{TrackId, VehicleId};
use rsz_vfs::{Layer, LayerSource, Vfs};

use super::*;
use crate::Action;
use crate::load::ground::GroundDetail;
use crate::load::{Watch, Wish};
use crate::sim::FRAME;

/// A plain track along the z axis.
fn track(name: &str, from: f64, to: f64) -> String {
    let length = to - from;
    format!(
        "node -1 0 {name} track normal {length} 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
         0 0 {from} 0  0 0 0  0 0 0  0 0 {to} 0  0 endtrack\n"
    )
}

fn coach(name: &str, kind: &str, coupling: u32) -> String {
    format!("node -1 0 {name} dynamic zmyslone none {kind} 0 nobody {coupling} 0 enddynamic\n")
}

fn train(track: &str, offset: f64, coaches: &[String]) -> String {
    format!(
        "trainset none {track} {offset} 0\n{}endtrainset\n",
        coaches.concat()
    )
}

/// The parts of a scenery, each of which a test may change.
#[derive(Clone)]
struct World {
    /// Before everything else.
    first: String,
    /// The track the train begins on, the one without a name it goes on to, and the last one.
    tracks: [String; 3],
    events: String,
    trains: String,
}

impl Default for World {
    fn default() -> Self {
        let events = "node -1 0 kom memcell 5 0 5 pusto 0 0 none endmemcell\n\
            node -1 0 none model 30 0 40 0 slup.t3d none endmodel\n\
            event onstart_teraz updatevalues 0 kom nowe 7 * endevent\n\
            event onstart_potem updatevalues 3 kom koniec 8 * endevent\n\
            event inne updatevalues 0 kom inne 1 * endevent\n";
        Self {
            first: String::new(),
            tracks: [
                track("tor", 0.0, 1000.0),
                track("none", 1000.0, 2000.0),
                track("dalej", 2000.0, 3000.0),
            ],
            events: events.into(),
            trains: train(
                "tor",
                990.0,
                &[coach("wagon1", "wagon", 3), coach("wagon2", "wagon", 0)],
            ),
        }
    }
}

impl World {
    fn load(&self) -> Arc<Content> {
        let folder = tempfile::tempdir().expect("a folder for a test");
        let write = |path: &str, text: &str| {
            let path = folder.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).expect("a folder");
            std::fs::write(path, text).expect("a file");
        };
        let (first, tracks, events, trains) = (&self.first, self.tracks.concat(), &self.events, &self.trains);
        write(
            "scenery/proba.scn",
            &format!("time 10:20 6:00 19:30 endtime\n{first}{tracks}{events}FirstInit\n{trains}"),
        );
        for kind in ["wagon", "inny"] {
            write(
                &format!("dynamic/zmyslone/{kind}.fiz"),
                include_str!("../../tests/fixtures/steam/wagon.fiz"),
            );
            write(
                &format!("dynamic/zmyslone/{kind}.mmd"),
                "models: wagon.t3d\nendmodels\n",
            );
        }
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("it was just written");
        let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
        let wish = Wish {
            scenery: "proba.scn".into(),
            ground: GroundDetail::None,
            vehicle_models: false,
            ..Wish::default()
        };
        Content::load(files, &wish, &Watch::new()).expect("it can be read")
    }
}

fn find(simulation: &Simulation, name: &str) -> VehicleId {
    simulation.vehicles().find(name).expect("it is there")
}

/// Where the front axle of a vehicle is: its track and how far along it.
fn place(simulation: &Simulation, name: &str) -> (TrackId, f64) {
    let vehicle = simulation
        .vehicles()
        .vehicle(find(simulation, name))
        .expect("it is there");
    let axle = &vehicle.axles()[0];
    (axle.track().expect("it is on a track"), axle.distance())
}

fn go(simulation: &mut Simulation, seconds: f64) {
    (0..(seconds / FRAME) as u32).for_each(|_| simulation.step());
}

/// The train on its way for two seconds, on the track without a name by then, and the state as it comes back from a file.
fn under_way() -> (Simulation, Saved) {
    let mut simulation = Simulation::new(&World::default().load(), Rules::default());
    let wagon = find(&simulation, "wagon1");
    simulation.push_train(wagon, 20.0);
    for _ in 0..100 {
        simulation.step();
        simulation.push_train(wagon, 20.0);
    }
    assert_eq!(
        place(&simulation, "wagon1").0,
        TrackId(1),
        "it came onto the track without a name"
    );
    let bytes = simulation
        .save()
        .expect("it can be saved")
        .to_bytes()
        .expect("and written");
    (simulation, Saved::from_bytes(&bytes).expect("and read"))
}

fn cell(simulation: &Simulation) -> (String, f64) {
    let id = simulation.content.program.cell("kom").expect("it is there");
    let contents = simulation.events.cell(id).expect("it is there");
    (contents.text.to_string(), contents.values[0])
}

/// What keeps the drive from going on in a world.
fn reasons(saved: &Saved, world: &World) -> Vec<String> {
    match Simulation::restore_told(&world.load(), saved) {
        Err(RestoreError::Changed { reasons, .. }) => {
            for reason in &reasons {
                assert!(in_polish(reason).is_some(), "no Polish for: {reason}");
            }
            reasons
        }
        other => panic!("it should be refused: {other:?}"),
    }
}

#[test]
fn a_drive_goes_on_after_things_were_added_before_its_own() {
    let (mut before, saved) = under_way();
    let plain = World::default();
    let changed = World {
        first: format!(
            "{}{}node -1 0 none memcell 1 0 1 a 1 1 none endmemcell\n\
             node -1 0 none model 1 0 2 0 inny.t3d none endmodel\n\
             event onstart_a updatevalues 0 kom zle 99 * endevent\n\
             event predko updatevalues -1 kom zle 98 * endevent\n",
            track("none", -5000.0, -4000.0),
            track("bocznica", -7000.0, -6000.0)
        ),
        ..plain
    };
    let (mut after, remarks) = Simulation::restore_told(&changed.load(), &saved).expect("it goes on");
    assert_eq!(remarks.len(), 1, "{remarks:?}");
    assert!(in_polish(&remarks[0]).is_some(), "{remarks:?}");
    let ((old, distance), (new, now)) = (place(&before, "wagon1"), place(&after, "wagon1"));
    assert_eq!(
        (old, new, distance.to_bits()),
        (TrackId(1), TrackId(3), now.to_bits())
    );
    assert_eq!(
        after.rail.network.state(new).vehicles.len(),
        before.rail.network.state(old).vehicles.len()
    );
    // the new events of the start don't run, and the one which waited does, when it was to
    assert_eq!(cell(&after), ("nowe".into(), 7.0));
    for _ in 0..3 {
        go(&mut before, 1.0);
        go(&mut after, 1.0);
        assert_eq!(cell(&after), cell(&before));
        let (old, new) = (place(&before, "wagon1"), place(&after, "wagon1"));
        assert_eq!((old.0.0 + 2, old.1.to_bits()), (new.0.0, new.1.to_bits()));
    }
    assert_eq!(cell(&after), ("koniec".into(), 8.0));
}

#[test]
fn a_drive_goes_on_as_ever_in_a_scenery_which_is_as_it_was() {
    let (before, saved) = under_way();
    let (after, remarks) = Simulation::restore_told(&World::default().load(), &saved).expect("it goes on");
    assert_eq!(remarks, [] as [String; 0]);
    let states = [&before, &after].map(|one| {
        one.save()
            .expect("it can be saved")
            .to_bytes()
            .expect("and written")
    });
    assert!(states[0] == states[1]);
}

#[test]
fn a_drive_is_refused_where_something_it_needs_is_gone() {
    let (_, saved) = under_way();
    let plain = World::default();
    let with_track = |own: String| {
        let [first, _, last] = plain.tracks.clone();
        World {
            tracks: [first, own, last],
            ..plain.clone()
        }
    };
    // longer by half a metre, another kind and gone
    let longer = reasons(&saved, &with_track(track("none", 1000.0, 2000.5)));
    assert_eq!(
        longer,
        ["the track #1 isn't where it was, or it is another one now"]
    );
    let road = track("none", 1000.0, 2000.0)
        .replace("track normal", "road normal")
        .replace("endtrack", "endroad");
    assert_eq!(
        reasons(&saved, &with_track(road)),
        [&longer[0], "the roads with lanes aren't what they were"]
    );
    assert_eq!(reasons(&saved, &with_track(String::new())), longer);
    // two of them in the same place, and a number which can't tell them apart
    let twice = track("none", 1000.0, 2000.0).repeat(2);
    assert_eq!(
        reasons(&saved, &with_track(twice)),
        ["2 tracks stand where the track #1 stood"]
    );

    let of_events = |from: &str, to: &str| World {
        events: plain.events.replace(from, to),
        ..plain.clone()
    };
    let gone = reasons(&saved, &of_events("onstart_potem", "onstart_kiedys"));
    assert_eq!(gone, ["the event onstart_potem isn't in the scenery"]);
}

#[test]
fn a_drive_goes_on_within_a_centimetre() {
    let (_, saved) = under_way();
    let plain = World::default();
    let mut tracks = plain.tracks.clone();
    tracks[1] = track("none", 1000.0, 2000.005);
    let close = World { tracks, ..plain };
    assert!(Simulation::restore_told(&close.load(), &saved).is_ok());
}

#[test]
fn a_new_vehicle_stands_where_the_scenery_puts_it_unless_the_train_is_there() {
    let (_, saved) = under_way();
    let plain = World::default();
    let with = |more: String| World {
        trains: format!("{}{more}", plain.trains),
        ..plain.clone()
    };
    let new = |track: &str, offset| with(train(track, offset, &[coach("nowy", "wagon", 0)]));
    // next to the track the train is on
    assert_eq!(
        reasons(&saved, &new("dalej", 500.0)),
        ["the new vehicle nowy stands where a vehicle of the saved drive does"]
    );
    let mut far = new("boczny", 300.0);
    far.tracks[2] += &track("boczny", -7000.0, -6000.0);
    let (mut simulation, remarks) = Simulation::restore_told(&far.load(), &saved).expect("it goes on");
    assert_eq!(remarks.len(), 1);
    assert_eq!(place(&simulation, "nowy").0, TrackId(3));
    assert_eq!(place(&simulation, "wagon1").0, TrackId(1));
    go(&mut simulation, 1.0);

    let trains = plain.trains.replace("wagon2", "wagon3");
    let other = reasons(
        &saved,
        &World {
            trains,
            ..plain.clone()
        },
    );
    assert_eq!(
        other,
        [
            "the new vehicle wagon3 is in a train of the saved drive",
            "the vehicle wagon2 isn't in the scenery"
        ]
    );
    let trains = plain.trains.replace(
        "wagon2 dynamic zmyslone none wagon",
        "wagon2 dynamic zmyslone none inny",
    );
    assert_eq!(
        reasons(
            &saved,
            &World {
                trains,
                ..plain.clone()
            }
        ),
        ["the vehicle wagon2 was a dynamic/zmyslone/wagon, it is a dynamic/zmyslone/inny now"]
    );
}

#[test]
fn a_drive_without_places_is_for_its_own_scenery_only() {
    let (before, mut saved) = under_way();
    saved.places = None;
    let bytes = saved.to_bytes().expect("it can be written");
    let old = Saved::from_bytes(&bytes).expect("it can be read");
    assert_eq!(old, saved);
    let again = Simulation::restore(&World::default().load(), &old).expect("it goes on");
    assert_eq!(place(&again, "wagon1"), place(&before, "wagon1"));
    let changed = World {
        first: track("none", -5000.0, -4000.0) + "event nowe updatevalues 0 kom a 1 1 endevent\n",
        ..World::default()
    };
    let refused = Simulation::restore(&changed.load(), &old);
    assert!(
        matches!(refused, Err(RestoreError::OtherScenery { .. })),
        "{refused:?}"
    );
}

#[test]
fn a_lamp_an_event_put_out_stays_out_when_models_and_poles_were_added() {
    let pole = |name: &str, x: f64| {
        format!("node -1 0 {name} powerpole {x} 0 9 90 family spun code E10/2 endpowerpole\n")
    };
    let mut world = World::default();
    world.events += &(pole("lampa", 4.0) + "event gas lights 0 lampa 0 1 endevent\n");
    let content = world.load();
    let mut simulation = Simulation::new(&content, Rules::default());
    let event = content.program.event("gas").expect("it is there");
    let me = simulation.enter_alone("Player", rsz_core::glam::DVec3::new(0.0, 1.0, 0.0), 0.0);
    simulation.act(me, &Action::Event(event)).expect("alone one may");
    go(&mut simulation, 0.5);
    let lights = |simulation: &Simulation| {
        let id = simulation.content.program.model("lampa").expect("it is there");
        let state = simulation.objects().get(id).expect("the event reached it");
        (id.0, [state.lights[0], state.lights[1], state.lights[2]])
    };
    let off = [Some(0.0), Some(1.0), None];
    assert_eq!(lights(&simulation), (1, off));
    let bytes = simulation.save().expect("it can be saved").to_bytes();
    let saved = Saved::from_bytes(&bytes.expect("and written")).expect("and read");
    let same = Simulation::restore(&content, &saved).expect("it goes on");
    assert_eq!(lights(&same), (1, off));
    world.first = pole("nowy", 7.0) + "node -1 0 none model 1 0 2 0 inny.t3d none endmodel\n";
    let (after, _) = Simulation::restore_told(&world.load(), &saved).expect("it goes on");
    assert_eq!(lights(&after), (3, off), "the number of it is another one now");
    assert_eq!(after.objects().states().len(), 1, "and nothing else changed");
}
