// SPDX-License-Identifier: MPL-2.0
//! What a player chooses for the tracks and for the desks gets there, and what the scenery says of it counts before that.

mod common {
    pub mod yard;
}

use std::path::Path;
use std::sync::Arc;

use common::yard::{wish, yard};
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::net::Terms;
use rsz_sim::{Action, Rules, Simulation, walker_of};
use rsz_track::Buckling;
use rsz_vfs::{Layer, LayerSource, Vfs};

/// The station written by [`yard`] under this name, read again with another wish.
fn again(name: &str, wish: &Wish) -> Arc<Content> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("yard-{name}"));
    let layer = Layer::scan(LayerSource::installation(root)).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
    Content::load(files, wish, &Watch::new()).expect("it can be read")
}

#[test]
fn the_tracks_are_laid_as_the_player_wants_them() {
    let usual = yard("chosen", "", &[]);
    let settings = usual.network.settings();
    assert_eq!(
        (settings.rail_joints, settings.buckling),
        (true, Buckling::Scenery)
    );
    let chosen = Wish {
        rail_joints: false,
        buckling: Buckling::Automatic,
        ..wish()
    };
    let other = again("chosen", &chosen);
    let settings = other.network.settings();
    assert_eq!(
        (settings.rail_joints, settings.buckling),
        (false, Buckling::Automatic)
    );

    // a guest has the tracks of the host
    let terms = Terms::of(&chosen, &Rules::default(), 0);
    let told = Terms::from_bytes(&terms.to_bytes()).expect("they were just written");
    assert_eq!(told.wish(chosen.ground, false).buckling, Buckling::Automatic);
}

#[test]
fn the_scenery_has_the_last_word_on_its_tracks() {
    yard("chosen-own", "config physics.trackbuckling off endconfig", &[]);
    let chosen = Wish {
        buckling: Buckling::Automatic,
        ..wish()
    };
    let content = again("chosen-own", &chosen);
    assert_eq!(content.network.settings().buckling, Buckling::Off);
}

#[test]
fn the_brake_keys_are_those_of_the_player_at_every_desk() {
    let mut simulation = Simulation::new(
        &yard("chosen-keys", "", &[]),
        Rules {
            threads: Some(1),
            ..Rules::default()
        },
    );
    let engine = {
        let vehicles = simulation.vehicles();
        let found = vehicles.ids().into_iter().find(|id| {
            let vehicle = vehicles.vehicle(*id).expect("it is there");
            vehicle.stock.type_name.eq_ignore_ascii_case("engine")
        });
        found.expect("the train has one")
    };
    let place = simulation.vehicles().vehicle(engine).expect("it is there");
    let place = place.state.frame.position;
    let me = simulation.enter_alone("Player", place, 0.0);
    simulation.step();
    assert!(simulation.seat_person(walker_of(me), engine, 1));
    simulation.step();
    let take = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    assert_eq!(simulation.act(me, &take), Ok(()));
    let of_desk = |simulation: &Simulation| {
        let settings = &simulation
            .desks()
            .get(engine)
            .expect("somebody is there")
            .cab
            .settings;
        (settings.brake_speed, settings.brake_step)
    };
    assert_eq!(of_desk(&simulation), (3.0, 1.0), "those of the original");
    simulation.desks_mut().set_brake_keys(1.5, 0.25);
    assert_eq!(of_desk(&simulation), (1.5, 0.25));
    let next = &simulation.desks().settings;
    assert_eq!((next.brake_speed, next.brake_step), (1.5, 0.25));
}
