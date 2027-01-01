// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/regionrelease.cpp in what a region keeps while it is gone
//! A long line made up here, gone along with the regions and without.

use std::sync::Arc;

use rsz_core::VehicleId;

use super::*;
use crate::load::ground::GroundDetail;
use crate::load::{Content, Watch, Wish};
use crate::sim::FRAME;
use crate::{Rules, Saved};

#[path = "../../tests/common/long_line.rs"]
mod long_line;

/// How fast the train is pushed along it \[m/s\].
const FAST: f64 = 120.0;

fn load(regions: Settings) -> Arc<Content> {
    let wish = Wish {
        scenery: long_line::SCENERY.into(),
        ground: GroundDetail::None,
        vehicle_models: false,
        regions,
        ..Wish::default()
    };
    let (_folder, files) = long_line::files();
    Content::load(files, &wish, &Watch::new()).expect("it can be read")
}

/// The regions, let go of after seconds rather than minutes.
fn by_regions() -> Settings {
    Settings {
        on: true,
        after: 5.0,
        ..Settings::default()
    }
}

fn start(regions: Settings) -> Simulation {
    Simulation::new(&load(regions), Rules::default())
}

fn wagon(simulation: &Simulation) -> VehicleId {
    simulation.vehicles().find("wagon").expect("it is there")
}

fn along(simulation: &Simulation) -> f64 {
    let vehicle = simulation
        .vehicles()
        .vehicle(wagon(simulation))
        .expect("it is there");
    vehicle.state.frame.position.z
}

/// Pushes the coach at a speed for so long.
fn push(simulation: &mut Simulation, speed: f64, seconds: f64) {
    let id = wagon(simulation);
    for frame in 0..(seconds / FRAME) as u32 {
        if frame % 50 == 0 {
            simulation.push_train(id, speed);
        }
        simulation.step();
    }
}

fn bytes(simulation: &Simulation) -> Vec<u8> {
    let saved = simulation.save().expect("it can be saved");
    saved.to_bytes().expect("it can be written")
}

fn count(simulation: &Simulation) -> Count {
    simulation.regions().expect("it goes by regions")
}

#[test]
fn nothing_is_divided_unless_it_is_asked_for() {
    let simulation = start(Settings::default());
    assert!(!Settings::default().on && Settings::default().release);
    assert_eq!(simulation.regions(), None);
    assert!(!simulation.network().tracks().is_divided() && !simulation.wires().wires().is_divided());
}

#[test]
fn a_drive_there_and_back_is_the_same_with_the_regions_and_without() {
    let (mut whole, mut parted) = (start(Settings::default()), start(by_regions()));
    let begun = count(&parted);
    // that of what is nowhere, and five along the line: nobody is in the coach, and it stands
    assert_eq!((begun.regions, begun.released), (6, 5), "{begun:?}");
    assert_eq!(bytes(&whole), bytes(&parted));
    for speed in [FAST, FAST, FAST, -FAST, -FAST] {
        push(&mut whole, speed, 70.0);
        push(&mut parted, speed, 70.0);
        assert_eq!(along(&whole), along(&parted));
        assert!(bytes(&whole) == bytes(&parted), "at {} m", along(&whole));
        assert!(count(&parted).released > 0, "{:?}", count(&parted));
    }
    let ended = count(&parted);
    assert!(ended.let_go > begun.let_go && ended.came_back > 2, "{ended:?}");
    let position = along(&parted);
    assert!((0.0..16_000.0).contains(&position), "back at {position} m");
}

#[test]
fn a_region_comes_back_as_it_was_left() {
    let mut simulation = start(by_regions());
    push(&mut simulation, FAST, 210.0);
    let network = simulation.network();
    let [slow, switch] = ["tor1", "zwr"].map(|name| network.find(name).expect("it is there"));
    let first = simulation
        .content()
        .regions
        .as_ref()
        .map(|(layout, _)| layout.region_of(DVec3::Z));
    let first = first.expect("it has regions");
    assert!(
        !network.tracks().is_here(first),
        "the train is at {} m",
        along(&simulation)
    );
    // what the events did at the start is known without the tracks, and holds when they are back
    assert_eq!((network.velocity(slow), network.state(switch).set), (40.0, 1));
    assert!(!network.tracks().is_here(first));
    assert_eq!(
        network.track(slow).and_then(|track| track.name.as_deref()),
        Some("tor1")
    );
    assert!(network.tracks().is_here(first));
    assert_eq!((network.velocity(slow), network.state(switch).set), (40.0, 1));
}

#[test]
fn a_region_somebody_looks_at_stays() {
    let mut simulation = start(by_regions());
    push(&mut simulation, FAST, 150.0);
    let slow = simulation.network().find("tor1").expect("it is there");
    for _ in 0..10 {
        let seen = simulation.network().track(slow).is_some();
        push(&mut simulation, 0.0, 2.0);
        let region = simulation
            .content()
            .regions
            .as_ref()
            .map(|(layout, _)| layout.region_of(DVec3::Z));
        assert!(
            seen && simulation
                .network()
                .tracks()
                .is_here(region.expect("it has regions"))
        );
    }
}

#[test]
fn nothing_is_let_go_of_without_the_second_setting() {
    let mut simulation = start(Settings {
        release: false,
        ..by_regions()
    });
    assert_eq!(count(&simulation).released, 5);
    push(&mut simulation, FAST, 210.0);
    let ended = count(&simulation);
    assert_eq!((ended.let_go, ended.came_back), (0, 5), "{ended:?}");
}

#[test]
fn a_saved_drive_goes_on_with_the_regions_and_without() {
    let mut simulation = start(by_regions());
    push(&mut simulation, FAST, 210.0);
    assert!(count(&simulation).released > 1);
    let saved = Saved::from_bytes(&bytes(&simulation)).expect("it can be read");
    let go_on = |regions: Settings| {
        let mut restored = Simulation::restore(&load(regions), &saved).expect("it is of this scenery");
        let released = restored.regions().map(|count| count.released);
        push(&mut restored, -FAST, 150.0);
        (released, bytes(&restored))
    };
    let (by_parts, whole) = (go_on(by_regions()), go_on(Settings::default()));
    assert!(by_parts.0.is_some_and(|released| released > 1) && whole.0.is_none());
    push(&mut simulation, -FAST, 150.0);
    assert!(
        by_parts.1 == whole.1,
        "the regions change a drive which was saved"
    );
    assert!(
        bytes(&simulation) == whole.1,
        "the drive saved goes on as the one which wasn't"
    );
}

#[test]
fn the_models_come_back_for_who_asks_and_go_again() {
    let (whole, parted) = (load(Settings::default()), load(by_regions()));
    let (_, reader) = parted.regions.as_ref().expect("it has regions");
    let released = |models: &crate::load::Models| models.presence().released;
    assert_eq!(
        (released(&parted.places.models), released(&reader.models())),
        (5, 5)
    );
    let pole = parted.model_names["slup33"];
    let (one, other) = (whole.model(pole), parted.model(pole));
    let (one, other) = one.zip(other).expect("it is there");
    assert_eq!(format!("{one:?}"), format!("{other:?}"));
    assert_eq!(other.position(), DVec3::new(4.0, 0.2, 33_000.5));
    // only the region asked about came back, and only for the readers
    assert_eq!(
        (released(&parted.places.models), released(&reader.models())),
        (5, 4)
    );
    reader.renew();
    assert_eq!(released(&reader.models()), 5);
    assert_eq!(whole.places.models.len(), parted.places.models.len());
}

#[test]
fn others_read_the_tracks_of_the_scenery_beside_the_simulation() {
    let content = load(by_regions());
    let length = |content: &Content| {
        content.with_network(|network| network.tracks().iter().map(|track| track.length).sum::<f64>())
    };
    let whole = length(&load(Settings::default()));
    assert_eq!(length(&content), whole);
    let (_, reader) = content.regions.as_ref().expect("it has regions");
    assert_eq!(reader.network().tracks().presence().released, 0);
    reader.renew();
    assert!(reader.network().tracks().presence().released > 3);
    assert!(content.network.tracks().presence().released > 3);
    assert_eq!(length(&content), whole);
}
