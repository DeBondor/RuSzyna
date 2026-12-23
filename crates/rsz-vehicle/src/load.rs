// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/load.cpp, world/station.cpp
//! The load: its exchange at the stops, a step for each whole second through the doors on the sides of the platforms, and how
//! high it lies in its vehicle.

use rsz_core::VehicleId;
use rsz_physics::types::{Damage, Scope, Side};
use rsz_physics::{Fleet, VehicleCommand, VehicleDefinition, VehicleState};
use rsz_vehicle_def::fiz::DoorControl;
use serde::{Deserialize, Serialize};

/// Less than this of a load is none.
const NOTHING: f32 = 0.01;
/// The speed the exchange goes on below, and stops for good above \[km/h\].
const STANDING: f64 = 2.0;
/// The load a vehicle with doors takes at the stops.
const PASSENGERS: &str = "passengers";
/// How much of what a vehicle can take gets in or out at a stop at the most, before the size of the stop is counted in.
const SHARE_AT_STOP: f32 = 0.15;

/// The sides with a platform, seen the way the train goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Platforms {
    /// On the left.
    pub left: bool,
    /// On the right.
    pub right: bool,
}

impl Platforms {
    /// By the number the timetables and the scripts give: 1 left, 2 right, 3 both.
    pub fn from_number(number: i32) -> Self {
        Self {
            left: number & 1 != 0,
            right: number & 2 != 0,
        }
    }

    /// There is none.
    pub fn is_none(self) -> bool {
        !(self.left || self.right)
    }

    /// Whether there is one at a side of a vehicle, which stands along its train (its front ahead) or turned round in it.
    pub fn at(self, side: Side, along: bool) -> bool {
        if (side == Side::Left) == along {
            self.left
        } else {
            self.right
        }
    }

    /// How fast the exchange is with all the doors open: twice as fast on two sides.
    fn nominal_speed(self) -> f32 {
        if self.left && self.right { 2.0 } else { 1.0 }
    }
}

/// The exchange of the load of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Exchange {
    /// Still to come out, in the units of the load.
    pub unload: f32,
    /// Still to come in.
    pub load: f32,
    /// Where.
    pub platforms: Platforms,
    /// Since its last step \[s\].
    time: f32,
}

impl Exchange {
    /// So much more is to come out and in. Nothing without a platform.
    pub fn add(&mut self, unload: f32, load: f32, platforms: Platforms) {
        if !platforms.is_none() {
            self.unload += unload;
            self.load += load;
            self.platforms = platforms;
            self.time = 0.0;
        }
    }

    /// Nothing is left to do.
    pub fn is_over(&self) -> bool {
        self.unload < NOTHING && self.load < NOTHING
    }

    /// How fast it goes on now: 1 for each side with a platform and open doors.
    pub fn speed(&self, state: &VehicleState, along: bool) -> f32 {
        let open = |side: Side| self.platforms.at(side, along) && state.doors.sides[side].open;
        f32::from(u8::from(open(Side::Left))) + f32::from(u8::from(open(Side::Right)))
    }

    /// How long it still takes \[s\], through the doors which are open now, or those at the platforms if none is.
    pub fn time_left(&self, definition: &VehicleDefinition, state: &VehicleState, along: bool) -> f32 {
        if self.is_over() {
            return 0.0;
        }
        let load = &definition.fiz.load;
        let one_side = self.unload / load.unloading_speed + self.load / load.loading_speed;
        let speed = self.speed(state, along);
        one_side
            / if speed > 0.0 {
                speed
            } else {
                self.platforms.nominal_speed()
            }
    }

    /// Goes on with the exchange of a vehicle for so many seconds: opens its doors at the platforms, takes the load out and then
    /// in, and closes the doors the passengers close. A vehicle which moves off breaks it off.
    pub fn step(&mut self, fleet: &mut Fleet, id: VehicleId, along: bool, dt: f64) {
        if self.is_over() {
            return;
        }
        let Some(vehicle) = fleet.vehicle(id) else { return };
        let moves = vehicle.state.body.speed;
        if moves < STANDING {
            let speed = self.speed(&vehicle.state, along);
            if speed < self.platforms.nominal_speed() {
                self.open_doors(fleet, id, along);
            }
            if speed > 0.0 {
                self.time += dt as f32;
                self.move_load(fleet, id, speed);
            }
        }
        if moves > STANDING {
            self.unload = 0.0;
            self.load = 0.0;
        }
        if self.is_over() {
            do_command(fleet, id, VehicleCommand::FinishLoadExchange);
            close_doors(fleet, id);
            if fleet
                .vehicle(id)
                .is_some_and(|vehicle| vehicle.state.load.amount == 0.0)
            {
                do_command(
                    fleet,
                    id,
                    VehicleCommand::AssignLoad {
                        name: String::new(),
                        amount: 0.0,
                    },
                );
            }
        }
    }

    fn open_doors(&self, fleet: &mut Fleet, id: VehicleId, along: bool) {
        for side in [Side::Left, Side::Right] {
            let shut = |vehicle: &rsz_physics::Vehicle| {
                let door = &vehicle.state.doors.sides[side];
                !(door.open || door.opening)
            };
            if self.platforms.at(side, along) && fleet.vehicle(id).is_some_and(shut) {
                do_command(
                    fleet,
                    id,
                    VehicleCommand::OperateDoors {
                        side,
                        open: true,
                        scope: Scope::Local,
                    },
                );
            }
        }
    }

    /// A step for each whole second.
    fn move_load(&mut self, fleet: &mut Fleet, id: VehicleId, speed: f32) {
        let Some(vehicle) = fleet.vehicle(id) else { return };
        let load = &vehicle.definition().fiz.load;
        // a vehicle which can't be loaded or unloaded at all would keep the doors open for ever; the original does
        let [out, into] = [load.unloading_speed, load.loading_speed].map(|pace| pace * speed);
        while self.unload > NOTHING && self.time >= 1.0 {
            self.time -= 1.0;
            let amount = self.unload.min(out);
            self.unload -= amount;
            do_command(fleet, id, VehicleCommand::UnloadStep { amount });
        }
        // what is to come out does so first; no more comes in than there is room for
        if self.unload < NOTHING {
            let load = fleet.vehicle(id).map(|vehicle| &vehicle.state.load);
            self.load = self
                .load
                .min(load.map_or(0.0, |load| load.capacity - load.amount));
            while self.load > NOTHING && self.time >= 1.0 {
                self.time -= 1.0;
                let amount = self.load.min(into);
                self.load -= amount;
                do_command(fleet, id, VehicleCommand::LoadStep { amount });
            }
        }
    }
}

/// A command of the exchange. Whether the vehicle does it is up to the vehicle: a locked door stays shut.
fn do_command(fleet: &mut Fleet, id: VehicleId, command: VehicleCommand) {
    let _ = fleet.command(id, command);
}

/// The passengers close the doors after them, those which can also be closed from the cab less often.
fn close_doors(fleet: &mut Fleet, id: VehicleId) {
    let Some(vehicle) = fleet.vehicle_mut(id) else {
        return;
    };
    let likely = match vehicle.definition().fiz.doors.close_control {
        DoorControl::Passenger => 0.75,
        DoorControl::Mixed => 0.50,
        _ => return,
    };
    if vehicle.state.body.speed > STANDING || vehicle.state.rng.unit() < likely {
        for side in [Side::Left, Side::Right] {
            do_command(
                fleet,
                id,
                VehicleCommand::OperateDoors {
                    side,
                    open: false,
                    scope: Scope::Local,
                },
            );
        }
    }
}

/// A stop in the timetable, for the passengers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stop {
    /// The first one of the train.
    pub first: bool,
    /// The last one.
    pub last: bool,
    /// Not for the passengers, but to have the locomotive changed or looked after.
    pub maintenance: bool,
    /// Without a station building: fewer people come.
    pub small: bool,
    /// Where the platforms are.
    pub platforms: Platforms,
}

impl Stop {
    /// Of a place of the timetable, by its number from 1 on among so many, its name and its equipment.
    pub fn of(number: i32, count: i32, name: &str, equipment: &str, platforms: Platforms) -> Self {
        Self {
            first: number == 1,
            last: number == count,
            maintenance: equipment.contains("pt"),
            small: name.ends_with("po") || equipment.contains("po"),
            platforms,
        }
    }
}

/// The passengers of a vehicle get out and in at a stop: how many is drawn. Returns how long it takes \[s\]; 0 for a vehicle
/// which takes no part.
pub fn arrive(fleet: &mut Fleet, id: VehicleId, exchange: &mut Exchange, along: bool, stop: Stop) -> f32 {
    let Some(vehicle) = fleet.vehicle_mut(id) else {
        return 0.0;
    };
    if vehicle.definition().fiz.doors.range == 0.0 {
        return 0.0;
    }
    if vehicle.state.load.kind.is_none() {
        // an empty one takes passengers, if it can
        vehicle.state.load.amount = 0.0;
        do_command(
            fleet,
            id,
            VehicleCommand::AssignLoad {
                name: PASSENGERS.into(),
                amount: 0.0,
            },
        );
    }
    let Some(vehicle) = fleet.vehicle_mut(id) else {
        return 0.0;
    };
    let load = &vehicle.state.load;
    if load.kind.as_ref().is_none_or(|kind| kind.name != PASSENGERS) {
        return 0.0;
    }
    let everybody_out = stop.last || vehicle.state.body.damage.has(Damage::DERAILED);
    let most = load.capacity * SHARE_AT_STOP * if stop.small { 1.0 } else { 2.0 };
    let amount = load.amount;
    let mut draw = || vehicle.state.rng.range(0.0, f64::from(most)) as f32;
    let out = if everybody_out {
        amount
    } else if stop.first || stop.maintenance {
        0.0
    } else {
        amount.min(draw())
    }
    .trunc();
    let mut into = if everybody_out || stop.maintenance {
        0.0
    } else {
        draw()
    }
    .trunc();
    if stop.first {
        // more people at the first station
        into *= 2.0;
    }
    if out <= 0.0 && into <= 0.0 {
        return 0.0;
    }
    exchange.add(out, into, stop.platforms);
    exchange.time_left(vehicle.definition(), &vehicle.state, along)
}

/// How far the bottom of the load lies from the floor of the vehicle \[m\]: that of coal in a tender goes up as it fills.
pub fn offset(state: &VehicleState) -> f32 {
    let load = &state.load;
    let lowest = load.kind.as_ref().map_or(0.0, |kind| kind.min_offset);
    let share = if load.capacity == 0.0 {
        0.0
    } else {
        load.amount / load.capacity
    };
    lowest * (1.0 - share.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use rsz_physics::rig::Rig;
    use rsz_vehicle_def::fiz::{AcceptedLoad, DoorKind, FizDef};

    use super::*;

    const LEFT: Platforms = Platforms {
        left: true,
        right: false,
    };
    const BOTH: Platforms = Platforms {
        left: true,
        right: true,
    };

    fn coach(fiz: &mut FizDef) {
        fiz.load.accepted = vec![AcceptedLoad {
            name: PASSENGERS.into(),
            min_offset: 0.0,
        }];
        fiz.load.max = 80.0;
        fiz.load.loading_speed = 2.0;
        fiz.load.unloading_speed = 4.0;
        fiz.doors.kind = DoorKind::Shift;
        fiz.doors.range = 1.0;
        fiz.doors.open_rate = 1.0;
        fiz.doors.close_rate = 1.0;
        fiz.doors.open_control = DoorControl::Passenger;
        fiz.doors.close_control = DoorControl::Passenger;
    }

    fn coach_with(amount: f32) -> (Rig, VehicleId) {
        let mut rig = Rig::new();
        let id = rig.add_with("coach", coach);
        let command = VehicleCommand::AssignLoad {
            name: PASSENGERS.into(),
            amount,
        };
        assert_eq!(rig.fleet.command(id, command), Ok(true));
        (rig, id)
    }

    fn exchange_over(rig: &mut Rig, id: VehicleId, exchange: &mut Exchange, along: bool, most: f64) -> f64 {
        let mut time = 0.0;
        while !exchange.is_over() && time < most {
            exchange.step(&mut rig.fleet, id, along, 0.1);
            rig.run(0.1);
            time += 0.1;
        }
        time
    }

    #[test]
    fn the_sides_of_a_turned_vehicle_are_the_other_ones() {
        assert_eq!(Platforms::from_number(1), LEFT);
        assert_eq!(Platforms::from_number(3), BOTH);
        assert!(Platforms::from_number(0).is_none() && !Platforms::from_number(2).is_none());
        assert!(LEFT.at(Side::Left, true) && !LEFT.at(Side::Right, true));
        assert!(LEFT.at(Side::Right, false) && !LEFT.at(Side::Left, false));
    }

    #[test]
    fn people_get_out_before_others_get_in_through_the_door_at_the_platform() {
        let (mut rig, id) = coach_with(40.0);
        let mut exchange = Exchange::default();
        exchange.add(40.0, 30.0, Platforms::default());
        assert!(exchange.is_over(), "no platform, no exchange");
        exchange.add(40.0, 30.0, LEFT);
        let vehicle = rig.fleet.vehicle(id).expect("there");
        // 40 out at 4 a second, 30 in at 2 a second, one side
        assert_eq!(
            exchange.time_left(vehicle.definition(), &vehicle.state, true),
            25.0
        );
        let mut fewest = f32::MAX;
        let mut opened = [false; 2];
        let mut time = 0.0;
        while !exchange.is_over() && time < 60.0 {
            exchange.step(&mut rig.fleet, id, true, 0.1);
            rig.run(0.1);
            time += 0.1;
            let state = rig.state(id);
            fewest = fewest.min(state.load.amount);
            opened[0] |= state.doors.sides[Side::Left].open;
            opened[1] |= state.doors.sides[Side::Right].open;
        }
        assert_eq!((fewest, rig.state(id).load.amount), (0.0, 30.0));
        assert_eq!(opened, [true, false]);
        // the time to open the doors comes on top
        assert!((25.0..29.0).contains(&time), "{time}");
        assert!(
            rig.state(id)
                .load
                .exchange
                .has(rsz_physics::types::LoadExchange::FINISHED)
        );
    }

    #[test]
    fn both_sides_take_half_the_time() {
        let mut times = [LEFT, BOTH].map(|platforms| {
            let (mut rig, id) = coach_with(40.0);
            let mut exchange = Exchange::default();
            exchange.add(40.0, 0.0, platforms);
            exchange_over(&mut rig, id, &mut exchange, true, 60.0)
        });
        times.iter_mut().for_each(|time| *time -= 1.0);
        assert!((times[0] / times[1] - 2.0).abs() < 0.4, "{times:?}");
    }

    #[test]
    fn no_more_come_in_than_there_is_room_for_and_an_empty_coach_forgets_its_load() {
        let (mut rig, id) = coach_with(70.0);
        let mut exchange = Exchange::default();
        exchange.add(0.0, 30.0, LEFT);
        exchange_over(&mut rig, id, &mut exchange, true, 60.0);
        assert_eq!(rig.state(id).load.amount, 80.0);
        exchange.add(80.0, 0.0, LEFT);
        exchange_over(&mut rig, id, &mut exchange, true, 60.0);
        assert_eq!(
            (rig.state(id).load.amount, rig.state(id).load.kind.clone()),
            (0.0, None)
        );
    }

    #[test]
    fn moving_off_breaks_it_off() {
        let (mut rig, id) = coach_with(40.0);
        let mut exchange = Exchange::default();
        exchange.add(40.0, 0.0, LEFT);
        rig.vehicle_mut(id).state.body.speed = 10.0;
        exchange.step(&mut rig.fleet, id, true, 0.1);
        assert!(exchange.is_over());
        assert_eq!(rig.state(id).load.amount, 40.0);
    }

    #[test]
    fn a_stop_draws_who_gets_in_and_out() {
        let stop = |number, name: &str, equipment: &str| Stop::of(number, 5, name, equipment, LEFT);
        assert!(stop(1, "A", "").first && !stop(2, "A", "").first && stop(5, "A", "").last);
        assert!(stop(2, "Brzeg po", "").small && stop(2, "A", "po").small && !stop(2, "Opole", "").small);
        assert!(stop(2, "A", "pt").maintenance);

        let (mut rig, id) = coach_with(40.0);
        let mut arrive = |stop| {
            let mut exchange = Exchange::default();
            let time = arrive(&mut rig.fleet, id, &mut exchange, true, stop);
            assert_eq!(time > 0.0, !exchange.is_over());
            [exchange.unload, exchange.load]
        };
        assert_eq!(arrive(stop(5, "A", "")), [40.0, 0.0]);
        assert_eq!(arrive(stop(2, "A", "pt")), [0.0, 0.0]);
        let mut most = [0.0_f32; 3];
        for _ in 0..200 {
            let first = arrive(stop(1, "A", ""));
            assert_eq!((first[0], first[1] % 2.0), (0.0, 0.0));
            let [out, into] = arrive(stop(3, "A po", ""));
            assert_eq!((out.fract(), into.fract()), (0.0, 0.0));
            most = [most[0].max(first[1]), most[1].max(out), most[2].max(into)];
        }
        // 80 * 0.15, twice for a station, twice again at the first one
        assert_eq!(most, [46.0, 11.0, 11.0]);
    }

    #[test]
    fn a_wagon_without_doors_or_with_coal_takes_no_part() {
        let mut rig = Rig::new();
        let wagon = rig.wagon("wagon");
        let mut exchange = Exchange::default();
        let stop = Stop {
            first: true,
            platforms: BOTH,
            ..Stop::default()
        };
        assert_eq!(arrive(&mut rig.fleet, wagon, &mut exchange, true, stop), 0.0);
        let coal = rig.add_with("coal", |fiz| {
            coach(fiz);
            fiz.load.accepted.push(AcceptedLoad {
                name: "coal".into(),
                min_offset: -1.5,
            });
        });
        let command = VehicleCommand::AssignLoad {
            name: "coal".into(),
            amount: 20.0,
        };
        assert_eq!(rig.fleet.command(coal, command), Ok(true));
        assert_eq!(arrive(&mut rig.fleet, coal, &mut exchange, true, stop), 0.0);
        assert!(exchange.is_over());
        assert_eq!(offset(rig.state(coal)), -1.5 * 0.75);
        assert_eq!(offset(rig.state(wagon)), 0.0);
    }
}
