// SPDX-License-Identifier: MPL-2.0
//! What the tests of the rest share.

use rsz_core::End;
use rsz_physics::body::mass::compute_mass;
use rsz_physics::load::assign_load;
use rsz_physics::rig::Rig;
use rsz_physics::types::Damage;
use rsz_physics::{Event, VehicleInput};

use crate::train::Train;

/// The keys of the messages since the last time.
pub fn told(rig: &mut Rig) -> Vec<String> {
    let events = rig.fleet.take_events();
    let messages = events.into_iter().filter_map(|told| match told.event {
        Event::Message(message) => Some(message.key.into_owned()),
        _ => None,
    });
    messages.collect()
}

/// Loads a vehicle.
pub fn load(train: &mut Train, index: usize, name: &str, amount: f32) {
    train.turn(index, |turn| {
        assert!(assign_load(turn, name, amount));
        let own = turn.own();
        compute_mass(own.definition, own.state, own.settings);
    });
}

pub fn is_derailed(train: &Train, index: usize) -> bool {
    train.state(index).body.damage.has(Damage::DERAILED)
}

/// The crush of an end \[m\].
pub fn crush(train: &Train, index: usize, end: End) -> f64 {
    train.state(index).couplers[end].crush
}

/// The crush of the two ends between a vehicle and the one behind it \[m\].
pub fn crush_between(train: &Train, ahead: usize) -> f64 {
    crush(train, ahead, End::Rear) + crush(train, ahead + 1, End::Front)
}

/// One step with other surroundings for a vehicle than the line has, as `test::vehicle::damage_track` gives it.
pub fn step_with(train: &mut Train, index: usize, change: impl FnOnce(&mut VehicleInput)) {
    let id = train.ids[index];
    let rig = &mut train.rig;
    rig.look_around();
    let mut input = VehicleInput {
        shape: rig.shape,
        track: rig.track,
        weather: rig.weather,
        ..VehicleInput::default()
    };
    input.position.z = rig.position(id);
    change(&mut input);
    rig.fleet.set_input(id, input);
    let moves = rig.fleet.step(rsz_physics::FrameTime {
        dt: train.dt,
        steps: 1,
    });
    rig.carry(&moves);
}
