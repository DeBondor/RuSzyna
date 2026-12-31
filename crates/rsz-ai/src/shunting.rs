// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/shunting.h, signalling/shunting.cpp, signalling/shuntingrules.h, signalling/systems/plir9.h, signalling/systems/plir9.cpp
//! Shunting: who lets a movement go and who bids it, the steps of the work, and the rules of an infrastructure manager.
//!
//! A movement needs two things: the [`ShuntPermission`] of who sets the route, and the order ([`ShuntOrder`]) of who leads the
//! shunting. The [`ShuntingRules`] give the speed, what may roll off on its own, the brakes and what lets a movement onto the line.
//! The paragraphs named here are those of the Polish instructions Ir-9 and Ir-1.
//!
//! The drivers of the computer still go by the commands of the sceneries; [`legacy_shunt`] reads those as steps.

mod cuts;

use rsz_events::signalling::{Day, Hump, ShuntOrder, in_force_on};
use serde::{Deserialize, Serialize};

pub use cuts::{Cut, CutVehicle, ReleaseTarget, ReleaseVerdict, ReleaseWay};

/// How a permission was given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionSource {
    /// By a shunting signal at proceed (Ms2, M2, Z2).
    #[default]
    Signal,
    /// By hand, past a signal which can't show it.
    Hand,
    /// By radio or telephone.
    Radio,
}

/// Where a permission ends (Ir-9 § 10, § 15).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LimitKind {
    /// At the next signal valid for the movement.
    #[default]
    Signal,
    /// At the clearance marker of converging tracks (W17), or at the joint before the points without a signal.
    ClearancePoint,
    /// At the derailer of the next signalling area.
    Derailer,
    /// At the board of the limit of the shunting (W5), or at the last points towards the line.
    ShuntingLimit,
    /// At a kilometre of the line the permission names.
    LineKilometre,
}

/// The end of a permission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShuntLimit {
    /// What it ends at.
    pub kind: LimitKind,
    /// Along the route of the movement \[m\].
    pub place: f64,
}

/// What a permission onto the line past the limit of the shunting needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineAccess {
    /// Nothing: the movement stays in the station.
    None,
    /// The word of the dispatcher.
    Oral,
    /// A written order naming the track, the kilometre, the time of return and the signal to return at.
    WrittenOrder,
}

/// The track of the line a movement goes onto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineTrack {
    /// Of a line with one track.
    Single,
    /// Of a line with more, against its usual direction.
    AgainstDirection,
    /// In its usual direction, worked both ways.
    WithDirectionBothWays,
    /// In its usual direction, worked one way only.
    WithDirectionOneWay,
}

/// The permission onto the line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinePermission {
    /// The number of its track.
    pub track: i32,
    /// The furthest kilometre.
    pub kilometre: f64,
    /// The latest return, minutes of the day.
    pub return_by: i32,
    /// The signal which lets the movement back in (Ms2, Sz).
    pub return_signal: String,
}

/// The permission for one shunting movement, given by who sets the route.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShuntPermission {
    /// How it was given.
    pub source: PermissionSource,
    /// Where it ends.
    pub limit: ShuntLimit,
    /// For one route, and given anew for each. Not so for sorting where the points aren't locked in the route.
    pub single_route: bool,
    /// Without a crew for the shunting it is the order to move too (Ir-9 § 6, § 10).
    pub without_crew: bool,
    /// Onto the line.
    pub line: Option<LinePermission>,
    /// Until when the shunting on a main track is allowed, minutes of the day.
    pub valid_until: Option<i32>,
}

impl Default for ShuntPermission {
    fn default() -> Self {
        Self {
            source: PermissionSource::default(),
            limit: ShuntLimit::default(),
            single_route: true,
            without_crew: false,
            line: None,
            valid_until: None,
        }
    }
}

/// Whether a movement may start: a permission covers it and an order bids it, or the permission came without a crew. An order to
/// stop or to slow down needs no permission and is obeyed whoever gives it.
pub fn may_move(permission: Option<&ShuntPermission>, order: Option<ShuntOrder>) -> bool {
    let Some(permission) = permission else {
        return false;
    };
    match order {
        Some(ShuntOrder::Stop | ShuntOrder::Release | ShuntOrder::SlowDown) => false,
        Some(ShuntOrder::TowardsGiver | ShuntOrder::AwayFromGiver | ShuntOrder::PressUp) => true,
        None => permission.without_crew,
    }
}

/// What has to be done before the shunting counts as broken off for a train to come (Ir-1 § 12, Ir-9 § 15).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShuntingBreak {
    /// The vehicles are off its route.
    pub off_train_route: bool,
    /// They stand where they don't endanger it.
    pub stopped_safely: bool,
    /// The signals forbid the shunting.
    pub signals_forbid: bool,
    /// Who leads the shunting reported it.
    pub reported: bool,
}

impl ShuntingBreak {
    /// Whether all of it is done.
    pub fn is_done(self) -> bool {
        self.off_train_route && self.stopped_safely && self.signals_forbid && self.reported
    }
}

/// A shunting movement, as far as the rules of its speed care.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Movement {
    /// The vehicles go ahead of the engine.
    pub pushing: bool,
    /// An engine alone or a pulled train on a free track, and the driver was told so.
    pub free_track: bool,
    /// Over points.
    pub over_points: bool,
    /// Over a level crossing without barriers.
    pub unprotected_crossing: bool,
    /// With passengers.
    pub passengers: bool,
    /// On a main track falling more than 2.5 per mille, with the engine not at its lower end.
    pub steep_main_track: bool,
    /// Pushed, with a worker walking ahead.
    pub preceded_on_foot: bool,
    /// Coming up to standing vehicles.
    pub approaching_standing: bool,
    /// Behind a train sent onto the line.
    pub behind_train: bool,
    /// Moved by a road vehicle.
    pub road_vehicle: bool,
    /// Moved by a winch, a traverser or the like.
    pub mechanical: bool,
    /// What the disc of a hump bids.
    pub hump: Option<Hump>,
    /// The lower speed the rules of the station set, km/h.
    pub local_limit: Option<i32>,
}

/// What a step of the work is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShuntStepKind {
    /// Couple to the vehicles ahead.
    Couple,
    /// Uncouple, keeping some vehicles at the engine. With nothing coupled: stand where it is.
    Uncouple,
    /// Change the direction of the movement.
    Reverse,
    /// Move by the permission given, up to its limit.
    Move,
    /// Stand until this driver is given a permission.
    #[default]
    Wait,
    /// Fling or roll off the cuts of the list.
    Release,
    /// The shunting is over and the driver goes on as a train; a loose one as a banking engine.
    BecomeTrain,
}

/// A step of the work of shunting given to one driver.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShuntStep {
    /// What it is.
    pub kind: ShuntStepKind,
    /// To couple with: the bits of [`rsz_vehicle_def::fiz::Couplings`].
    pub couplings: i32,
    /// The vehicles kept at the engine when it uncouples.
    pub keep: i32,
    /// The vehicles go ahead of the engine as it moves.
    pub pushing: bool,
    /// The pushed vehicles go uncoupled with their brakes released.
    pub loose: bool,
    /// How far to move.
    pub permission: Option<ShuntPermission>,
    /// What to let roll.
    pub cuts: Vec<Cut>,
}

impl ShuntStep {
    fn new(kind: ShuntStepKind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }
}

/// The steps which the command `Shunt` or `Loose_shunt` of a scenery gives a driver: `couplings` to couple with, and to reverse after
/// it if below 0; `vehicles` to keep, -1 for all of them, -2 to wait after it, -3 to become a train then.
pub fn legacy_shunt(vehicles: f64, couplings: f64, loose: bool) -> Vec<ShuntStep> {
    use ShuntStepKind::*;
    let mut steps = Vec::new();
    let uncoupling = ShuntStep {
        keep: vehicles.floor() as i32,
        ..ShuntStep::new(Uncouple)
    };
    if couplings != 0.0 {
        steps.push(ShuntStep {
            couplings: couplings.abs().floor() as i32,
            ..ShuntStep::new(Couple)
        });
        if vehicles >= 0.0 {
            // takes the vehicles given: draws them and uncouples the rest behind
            steps.extend([ShuntStep::new(Reverse), uncoupling]);
            // pushes on after it
            if couplings > 0.0 && loose {
                steps.push(ShuntStep::new(Reverse));
            }
        } else if couplings < 0.0 {
            steps.push(ShuntStep::new(Reverse));
        }
    } else if vehicles >= 0.0 {
        steps.push(uncoupling);
    }
    if vehicles < -1.5 {
        steps.push(ShuntStep::new(Wait));
    }
    if vehicles < -2.5 {
        steps.push(ShuntStep::new(BecomeTrain));
    }
    for step in &mut steps {
        step.loose = loose;
    }
    steps
}

/// The rules of an infrastructure manager: how fast a shunting movement may go, what may be flung or rolled off a hump, how many
/// wagons may go without a brake manned, what lets a movement onto the line, how its list of cuts reads.
pub trait ShuntingRules: Send + Sync {
    /// The name by which sceneries know them: `pl.ir9`. The editions of one instruction share it.
    fn id(&self) -> &str;

    /// The first day the edition is in force.
    fn valid_from(&self) -> Day;

    /// The last day it was in force. Nothing while it still is.
    fn valid_to(&self) -> Option<Day> {
        None
    }

    /// The highest speed of a movement, km/h.
    fn speed(&self, moving: &Movement) -> f64;

    /// The highest speed at which a cut rolling on its own may come up to standing vehicles, km/h. More at a hump which brakes the cuts
    /// to their place by itself.
    fn cut_arrival(&self, target_braking: bool) -> f64;

    /// Whether a cut of these vehicles may go off on its own to the target.
    fn may_release(&self, vehicles: &[CutVehicle], way: ReleaseWay, target: &ReleaseTarget)
    -> ReleaseVerdict;

    /// The most wagons of a cut without a brake manned. A hump with track brakes sets its own.
    fn unbraked_cut(&self, way: ReleaseWay) -> i32;

    /// The hand brakes a shunting train of the wagons needs on the gradient, per mille.
    fn brakes_needed(&self, wagons: i32, gradient: f64) -> i32;

    /// What a movement onto the track of the line needs.
    fn onto_line(&self, track: LineTrack) -> LineAccess;

    /// A line of the list of cuts: the wagons with their marks, the gross mass in tonnes and the sorting track (`//X 144 78`). Nothing
    /// where it doesn't read, and for the line which ends the list.
    fn read_cut(&self, line: &str) -> Option<Cut>;
}

/// The rules of the PKP Polskie Linie Kolejowe: the instruction Ir-9 in force from 19 July 2026, with § 11 to § 13 of Ir-1.
#[derive(Clone, Copy, Debug, Default)]
pub struct PolishShunting;

/// What the disc of a hump bids the pushing at, km/h (Ir-9 § 10). Closing up at 10, below the 15 of Rt5 in Ie-1.
fn hump_speed(bids: Hump) -> Option<f64> {
    match bids {
        Hump::PushForbidden => Some(0.0),
        Hump::PushSlowly => Some(3.0),
        Hump::PushModerately => Some(5.0),
        Hump::CloseUp => Some(10.0),
        Hump::PullBack => None,
    }
}

impl ShuntingRules for PolishShunting {
    fn id(&self) -> &str {
        "pl.ir9"
    }

    fn valid_from(&self) -> Day {
        Day(2026, 7, 19)
    }

    fn speed(&self, moving: &Movement) -> f64 {
        // 40 for an engine alone or a pulled train on a free track off the points (Ir-9 § 10)
        let is_free = moving.free_track && !moving.pushing && !moving.over_points;
        let usual = if is_free { 40.0 } else { 25.0 };
        let limits = [
            (moving.unprotected_crossing, 20.0),
            (moving.behind_train, 20.0),
            (moving.pushing, 15.0),
            (moving.steep_main_track, 10.0),
            (moving.passengers, 10.0),
            (moving.preceded_on_foot, 5.0),
            (moving.road_vehicle, 5.0),
            (moving.approaching_standing, 3.0),
            (moving.mechanical, 3.0),
        ];
        let limits = limits
            .into_iter()
            .filter(|(applies, _)| *applies)
            .map(|limit| limit.1);
        limits
            .chain(moving.hump.and_then(hump_speed))
            .chain(moving.local_limit.map(f64::from))
            .fold(usual, f64::min)
    }

    fn cut_arrival(&self, target_braking: bool) -> f64 {
        // 1.5 m/s at an automatic hump, 1 m/s elsewhere (Ir-9 § 10)
        if target_braking { 5.4 } else { 3.6 }
    }

    fn may_release(&self, vehicles: &[CutVehicle], _: ReleaseWay, target: &ReleaseTarget) -> ReleaseVerdict {
        if !target.is_allowed() || vehicles.iter().any(CutVehicle::is_never_released) {
            ReleaseVerdict::Forbidden
        } else if vehicles.iter().any(|vehicle| vehicle.caution_mark) {
            ReleaseVerdict::Braked
        } else {
            ReleaseVerdict::Allowed
        }
    }

    fn unbraked_cut(&self, _: ReleaseWay) -> i32 {
        // off a hump without track brakes or flung (§ 11)
        3
    }

    fn brakes_needed(&self, wagons: i32, gradient: f64) -> i32 {
        // the wagons which go without a brake manned, by the gradient, and a brake more for as many again begun (§ 12)
        const STEPS: [(f64, i32); 5] = [(1.0, 20), (2.5, 15), (5.0, 12), (8.0, 10), (10.0, 5)];
        let step = STEPS.iter().find(|step| gradient.abs() <= step.0);
        let unbraked = step.map_or(3, |step| step.1);
        if wagons <= unbraked {
            0
        } else {
            (wagons - 1) / unbraked
        }
    }

    fn onto_line(&self, track: LineTrack) -> LineAccess {
        // Ir-1 § 12
        if track == LineTrack::WithDirectionOneWay {
            LineAccess::Oral
        } else {
            LineAccess::WrittenOrder
        }
    }

    fn read_cut(&self, line: &str) -> Option<Cut> {
        cuts::read(line)
    }
}

/// The rules of the name, in the edition of the day of the scenery. Nothing for a name nobody knows.
pub fn shunting_rules_on(id: &str, day: Day) -> Option<&'static dyn ShuntingRules> {
    let editions: [&'static dyn ShuntingRules; 1] = [&PolishShunting];
    let ours = editions.into_iter().filter(|rules| rules.id() == id);
    in_force_on(ours, day, |rules| (rules.valid_from(), rules.valid_to()))
}

/// The rules of the name, in their newest edition.
pub fn shunting_rules(id: &str) -> Option<&'static dyn ShuntingRules> {
    shunting_rules_on(id, Day(i32::MAX, 12, 31))
}

#[cfg(test)]
mod tests;
