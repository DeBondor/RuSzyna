// SPDX-License-Identifier: MPL-2.0
//! What the tests of the rest share.

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_physics::body::mass::compute_mass;
use rsz_physics::controllers::positions::is_max_power;
use rsz_physics::load::assign_load;
use rsz_physics::rig::Rig;
use rsz_physics::types::{Damage, Relays, Scope};
use rsz_physics::{Event, Settings, VehicleCommand as C, VehicleInput};
use rsz_vehicle_def::fiz::{Couplings, EngineKind, Start};

use crate::train::{FULL_LEVER, Train};

/// Vehicles which only stand against each other.
pub const APART: Couplings = Couplings(0);

/// The track of the original's tests: no limit of the speed, 0.15 of friction.
pub fn on_the_line(settings: Settings) -> Train {
    let mut train = Train::with(settings);
    train.rig.track.friction = 0.15;
    train.rig.track.max_speed = -1.0;
    train
}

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

/// Goes on for so many seconds, with the driver of a vehicle attending to its vigilance device.
pub fn drive(train: &mut Train, index: usize, seconds: u32) {
    for _ in 0..seconds {
        let security = &train.state(index).security.protection.security;
        if security.is_cab_signal_lit() && security.config().separate_acknowledge {
            train.command(index, C::CabSignalReset);
        }
        if train.state(index).security.protection.security.is_blinking() {
            train.command(index, C::SecuritySystemReset);
        }
        train.run(1.0);
    }
}

fn forward(train: &mut Train, index: usize) {
    for _ in 0..3 {
        if train.state(index).controllers.direction <= 0 {
            train.command(index, C::DirectionForward);
        }
    }
}

/// The controllers down, the relays reset and the engine started. A mechanical diesel starts at idle, the first position giving
/// it fuel.
fn start_engine(train: &mut Train, index: usize, scope: Scope) {
    let relays = Relays(Relays::MAIN_GROUND.0 | Relays::MOTOR_OVERLOAD.0 | Relays::CONVERTER_PRIMARY.0);
    let definition = train.vehicle(index).definition().clone();
    while train.command(index, C::DecMainCtrl { speed: 2 }) {}
    train.command(index, C::DecScndCtrl { speed: 2 });
    train.command(index, C::RelayReset { relays, scope });
    let has_fuel = |train: &Train| {
        let position = usize::try_from(train.state(index).controllers.main).unwrap();
        let row = definition.fiz.series.resistors.get(position);
        row.is_some_and(|row| row.motors != 0)
    };
    while definition.engine() == EngineKind::DieselEngine
        && !has_fuel(train)
        && train.command(index, C::IncMainCtrl { speed: 1 })
    {}
    train.command(index, C::MainSwitch { on: true, scope });
}

/// Makes a diesel ready as the driver of the original's tests does, its pumps and heater first (`test::start_up`).
pub fn start_diesel(train: &mut Train, index: usize) {
    let (on, scope) = (true, Scope::Consist);
    let starts = train.vehicle(index).definition().fiz.control.starts.converter;
    for _ in 0..300 {
        for command in [
            C::BatterySwitch { on, scope },
            C::CabActivisation { enforce: false },
            C::OilPumpSwitch { on, scope },
            C::WaterPumpBreakerSwitch { on, scope },
            C::WaterPumpSwitch { on, scope },
            C::WaterHeaterBreakerSwitch { on, scope },
            C::WaterHeaterSwitch { on, scope },
            C::FuelPumpSwitch { on, scope },
        ] {
            train.command(index, command);
        }
        forward(train, index);
        let runs = train.state(index).traction.main.line_breaker.closed;
        if runs {
            train.command(index, C::ConverterSwitch { on, scope });
            train.command(index, C::CompressorSwitch { on, scope });
        } else {
            start_engine(train, index, scope);
        }
        drive(train, index, 1);
        let state = train.state(index);
        let converter = starts != Start::Manual || state.electrics.converter.running;
        if runs && state.traction.main.line_breaker.closed && state.air.main_pipe.pressure >= 4.5 && converter
        {
            return;
        }
    }
    panic!("the diesel didn't get ready: {:#?}", train.state(index).diesel);
}

/// The brakes of the vehicle let go, its reverser forward and ten seconds for them.
pub fn get_going(train: &mut Train, index: usize) {
    train.handle_to(index, HandlePosition::Running);
    train.command(index, C::DecLocalBrakeLevel { speed: FULL_LEVER });
    train.release_hand_brake(index);
    train.command(index, C::SpringBrakeActivate { on: false });
    forward(train, index);
    drive(train, index, 10);
}

/// The master controller up to its last position, a notch a second once the first has closed the contactors. The function
/// is called every second.
pub fn full_power(train: &mut Train, index: usize, mut every_second: impl FnMut(&Train)) {
    train.command(index, C::IncMainCtrl { speed: 1 });
    for _ in 0..90 {
        if train.state(index).traction.main.contactors.closed {
            break;
        }
        drive(train, index, 1);
    }
    for _ in 0..60 {
        let vehicle = train.vehicle(index);
        if is_max_power(vehicle.definition(), &vehicle.state) {
            break;
        }
        train.command(index, C::IncMainCtrl { speed: 1 });
        drive(train, index, 1);
        every_second(train);
    }
}
