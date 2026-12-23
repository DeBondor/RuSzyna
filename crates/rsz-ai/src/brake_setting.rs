// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/brakesetting.h, vehicle/brakesetting.cpp
//! The brake setting (G, P, R, Mg) of every vehicle of a train, by the paragraphs 18 and 19 of the brake instruction Cw-1, and
//! the brakes the inspector cuts out in a train on G.

use rsz_brakes::{BrakeDelays, BrakeStatus, Distributor};
use rsz_core::VehicleId;
use rsz_physics::VehicleCommand as C;
use serde::{Deserialize, Serialize};

use crate::orders::Orders;
use crate::scene::{Body, Scene};
use crate::state::MOVEMENT;

/// How many wagons next to the locomotive stay on G in a [`TrainSetting::FreightGp`] train.
pub const WAGONS_ON_G: usize = 5;
/// The limits of a goods train on P: its length \[m\] and its mass \[kg\] (Cw-1, 19.2).
const LONGEST_ON_P: f64 = 500.0;
const HEAVIEST_ON_P: f64 = 1_300_000.0;
/// The limits of one with all its wagons on P (Cw-1, 19.3).
const LONGEST_ALL_ON_P: f64 = 300.0;
const HEAVIEST_ALL_ON_P: f64 = 600_000.0;
/// The most cars on P in a passenger train on R (Cw-1, 18.3 and 18.4).
const MOST_ON_P: usize = 3;

/// What the rules ask of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vehicle {
    /// The settings it has.
    pub delays: BrakeDelays,
    /// A locomotive or a powered unit, and no wagon.
    pub powered: bool,
    /// Its length \[m\].
    pub length: f64,
    /// Its mass with the load \[kg\].
    pub mass: f64,
    /// Its brake is cut out for a reason of its own: damage, the scenery, a person.
    pub cut_out: bool,
    /// The train is driven from it: its brake is never cut out.
    pub driven: bool,
    /// A powered one hauled dead: it counts into the length and the mass of the train.
    pub hauled: bool,
}

/// The kind of a train by its brakes (`train_setting`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrainSetting {
    /// No wagons: R where there is one, else P.
    LightEngine,
    /// A passenger train on R, the vehicles with Mg on R+Mg.
    PassengerR,
    /// A passenger train on P.
    PassengerP,
    /// A goods train on P: the locomotives on G, the wagons on P.
    FreightP,
    /// The locomotives and the first five wagons on G, the rest on P.
    FreightGp,
    /// All on G.
    FreightG,
}

/// What is done with a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Choice {
    /// It stays as it is.
    Keep,
    /// It gets this setting.
    Set(BrakeDelays),
    /// Its brake is cut out.
    CutOut,
}

/// The wagons of a train by the fastest setting they have, and what counts for the limits: the wagons and the locomotives hauled
/// dead. A dead locomotive is no wagon, though: it makes the train neither one for goods nor one for passengers.
#[derive(Default)]
struct Counts {
    /// With R: cars of fast trains.
    rapid: usize,
    /// With G but no R.
    goods: usize,
    /// The rest: cars with P only.
    passenger: usize,
    /// Of those with R the ones whose brake is cut out.
    rapid_cut_out: usize,
    length: f64,
    mass: f64,
}

impl Counts {
    fn of(train: &[Vehicle]) -> Self {
        let mut counts = Self::default();
        for vehicle in train {
            if !vehicle.powered || vehicle.hauled {
                counts.length += vehicle.length;
                counts.mass += vehicle.mass;
            }
            if vehicle.powered {
                continue;
            }
            if vehicle.delays.contains(BrakeDelays::R) {
                counts.rapid += 1;
                counts.rapid_cut_out += usize::from(vehicle.cut_out);
            } else if vehicle.delays.contains(BrakeDelays::G) {
                counts.goods += 1;
            } else {
                counts.passenger += 1;
            }
        }
        counts
    }

    fn wagons(&self) -> usize {
        self.rapid + self.goods + self.passenger
    }

    /// For passengers, unless it has at least as many goods wagons as others, or four of them. The instruction doesn't say.
    fn for_passengers(&self) -> bool {
        self.goods < (self.rapid + self.passenger).min(4)
    }
}

impl TrainSetting {
    /// By the rules, for a train from its head to its tail (`choose_train_setting`).
    pub fn by_rules(train: &[Vehicle]) -> Self {
        let counts = Counts::of(train);
        if counts.wagons() == 0 {
            return Self::LightEngine;
        }
        if counts.for_passengers() {
            // a car whose brake is cut out counts as one on P
            let on_p = counts.goods + counts.passenger + counts.rapid_cut_out;
            let on_r = counts.rapid - counts.rapid_cut_out;
            return if on_p <= MOST_ON_P && on_r > on_p {
                Self::PassengerR
            } else {
                Self::PassengerP
            };
        }
        if counts.length > LONGEST_ON_P || counts.mass > HEAVIEST_ON_P {
            Self::FreightG
        } else if counts.length > LONGEST_ALL_ON_P || counts.mass > HEAVIEST_ALL_ON_P {
            Self::FreightGp
        } else {
            Self::FreightP
        }
    }

    /// As the releases before the rules did it, the locomotives counted in (`choose_legacy_setting`).
    fn as_before(train: &[Vehicle]) -> Self {
        let counts = Counts::of(train);
        if counts.wagons() == 0 {
            return Self::LightEngine;
        }
        if counts.for_passengers() {
            return if counts.goods > 0 && counts.rapid < counts.goods + counts.passenger {
                Self::PassengerP
            } else {
                Self::PassengerR
            };
        }
        let length: f64 = train.iter().map(|vehicle| vehicle.length).sum();
        let mass: f64 = train.iter().map(|vehicle| vehicle.mass).sum();
        if length < LONGEST_ALL_ON_P && mass < HEAVIEST_ALL_ON_P {
            Self::FreightP
        } else if length < LONGEST_ON_P && mass < HEAVIEST_ON_P {
            Self::FreightGp
        } else {
            Self::FreightG
        }
    }

    /// A passenger train or a light engine, and no goods train.
    pub fn is_passenger(self) -> bool {
        matches!(self, Self::LightEngine | Self::PassengerR | Self::PassengerP)
    }
}

/// The first of the settings the vehicle has.
fn pick(vehicle: &Vehicle, wanted: &[BrakeDelays]) -> Choice {
    let has = wanted.iter().find(|setting| vehicle.delays.contains(**setting));
    has.map_or(Choice::Keep, |setting| Choice::Set(*setting))
}

/// The setting of a goods vehicle in a train on G: a wagon without G has its brake cut out (Cw-1, 19.9). A locomotive, the
/// vehicle the train is driven from, and everything in shunting, which isn't a train, brakes on P.
fn on_g(vehicle: &Vehicle, as_train: bool) -> Choice {
    use BrakeDelays as B;
    if vehicle.delays.contains(B::G) {
        Choice::Set(B::G)
    } else if vehicle.powered || vehicle.driven || vehicle.delays.is_empty() || !as_train {
        // one which tells no settings is left alone
        pick(vehicle, &[B::P])
    } else {
        Choice::CutOut
    }
}

/// What is done with each vehicle of a train, from its head on, by the rules (`choose`). `as_train`: it is run as a train, and
/// not shunted. A vehicle without the setting the train needs gets the other one of G and P it has.
pub fn choose(train: &[Vehicle], as_train: bool) -> Vec<Choice> {
    use BrakeDelays as B;
    let setting = TrainSetting::by_rules(train);
    let mut wagons = 0;
    train
        .iter()
        .map(|vehicle| {
            wagons += usize::from(!vehicle.powered);
            match setting {
                TrainSetting::LightEngine => pick(vehicle, &[B::R, B::P]),
                TrainSetting::PassengerR if vehicle.powered => pick(vehicle, &[B::R, B::P]),
                TrainSetting::PassengerR => pick(vehicle, &[B::R | B::M, B::R, B::P]),
                TrainSetting::PassengerP => pick(vehicle, &[B::P]),
                // the wagons are counted from the head, past any locomotive in the middle
                TrainSetting::FreightGp if vehicle.powered || wagons <= WAGONS_ON_G => {
                    pick(vehicle, &[B::G, B::P])
                }
                TrainSetting::FreightP if vehicle.powered => pick(vehicle, &[B::G, B::P]),
                TrainSetting::FreightP | TrainSetting::FreightGp => pick(vehicle, &[B::P, B::G]),
                TrainSetting::FreightG => on_g(vehicle, as_train),
            }
        })
        .collect()
}

/// The same as the releases before the rules did it, `ai.brakesetting.cw1 no` (`choose_legacy`). A vehicle which hasn't the
/// setting asked for keeps its own.
pub fn choose_as_before(train: &[Vehicle]) -> Vec<Choice> {
    use BrakeDelays as B;
    let setting = TrainSetting::as_before(train);
    let mut wagons = 0;
    let either = |vehicle: &Vehicle, wanted: B| {
        if vehicle.delays.contains(wanted) {
            wanted
        } else {
            B::P
        }
    };
    train
        .iter()
        .map(|vehicle| {
            // counted anew from each locomotive
            wagons = if vehicle.powered { 0 } else { wagons + 1 };
            Choice::Set(match setting {
                TrainSetting::LightEngine | TrainSetting::PassengerR => either(vehicle, B::R),
                TrainSetting::PassengerP => B::P,
                TrainSetting::FreightP if vehicle.powered => B::G,
                TrainSetting::FreightP => B::P,
                TrainSetting::FreightGp if wagons <= WAGONS_ON_G => B::G,
                TrainSetting::FreightGp => B::P,
                TrainSetting::FreightG => either(vehicle, B::G),
            })
        })
        .collect()
}

/// Whether these orders run the vehicles as a train; banking counts, for it goes with the brakes of a train.
pub fn runs_as_train(orders: Orders) -> bool {
    orders.any(Orders::OBEY_TRAIN.with(Orders::BANK))
}

/// Whether the inspector looks at the train under these orders (`inspects_train`). Not as he `couples`: the wagons keep their hand
/// brakes until the next order, which may leave some of them.
pub fn inspects_train(orders: Orders, couples: bool) -> bool {
    orders.any(Orders::SHUNTING.with(Orders::OBEY_TRAIN).with(Orders::BANK))
        || (orders.any(Orders::CONNECT) && !couples)
}

/// Whether the train stands for the inspector: one which creeps to its stop does, one which runs or couples doesn't.
pub fn at_standstill(speed: f64) -> bool {
    speed.abs() < MOVEMENT
}

/// Whether the brake is cut out, by whomever.
pub fn is_cut_out(body: &Body<'_>) -> bool {
    let distributor = &body.state.air.brakes.distributor;
    distributor.base().status.contains(BrakeStatus::CUT_OUT)
}

/// What the rules need to know of a vehicle. A brake the inspector cut out himself doesn't count as cut out: he decides about it
/// anew. `working`: a powered one works in the train ([`works`]).
pub fn describe(body: &Body<'_>, driven: bool, working: bool) -> Vehicle {
    let powered = body.definition.power() >= 1.0;
    Vehicle {
        delays: body.definition.brakes.available_delays,
        powered,
        length: body.definition.length(),
        mass: body.state.body.mass.total,
        cut_out: is_cut_out(body) && !body.state.air.brakes.cut_out_by_inspector,
        driven,
        hauled: powered && !working,
    }
}

/// Whether a powered vehicle works in the train: it is the one driven, a crew of its own drives it, or it is controlled from the
/// driven one. A passenger in it, or a crew made passive, doesn't make it work.
pub fn works(driven: bool, crew_drives: bool, multiple_control: bool) -> bool {
    driven || crew_drives || multiple_control
}

/// Does with a vehicle what was chosen (`apply`). A brake is cut out only at a standstill: true tells that one was left for the
/// next. The brakes somebody else cut out stay so.
pub fn apply(scene: &mut Scene<'_, '_>, id: VehicleId, choice: Choice, standstill: bool) -> bool {
    let look = |scene: &Scene<'_, '_>| {
        let body = scene.body(id)?;
        Some((is_cut_out(&body), body.state.air.brakes.cut_out_by_inspector))
    };
    if look(scene) == Some((false, true)) {
        // somebody put it back meanwhile: it is his now
        scene.command(id, C::ClaimBrakeCutOut);
    }
    let Some((cut_out, by_inspector)) = look(scene) else {
        return false;
    };
    if choice == Choice::CutOut {
        if cut_out {
            return false;
        }
        if !standstill {
            return true;
        }
        let command = C::CutOutBrake {
            on: true,
            by_inspector: true,
        };
        scene.command(id, command);
        return false;
    }
    if by_inspector {
        let command = C::CutOutBrake {
            on: false,
            by_inspector: true,
        };
        scene.command(id, command);
    }
    if let Choice::Set(setting) = choice {
        scene.command(id, C::BrakeDelaySwitch { setting });
    }
    false
}

#[cfg(test)]
#[path = "brake_setting/tests.rs"]
mod tests;
