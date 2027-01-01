// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/gensettakeover.h, vehicle/gensettakeover.cpp
//! When the driver of a dual-mode vehicle changes between the overhead wire and the generator set by himself, where its `.fiz` lets
//! him (`GensetTakeover`).
//!
//! Standing with the pantographs up and no voltage he turns the traction selector to the set and starts it; standing under a live
//! wire again he goes back. He goes back only from a set he has taken himself: one selected by the scenery or a person stays
//! selected, unless it can't run and the wire has voltage. One selected but not started he starts.

use rsz_core::{End, VehicleId};
use rsz_physics::electrics;
use rsz_physics::electrics::sources::{collector_min_voltage, genset_selected};
use rsz_physics::electrics::state::GensetFault;
use rsz_physics::types::{Scope, TractionMode};
use rsz_physics::{VehicleCommand as C, VehicleDefinition, VehicleState};
use rsz_vehicle_def::fiz::{Couplings, Start};
use serde::{Deserialize, Serialize};

use crate::driver::Driver;
use crate::hints::Hint;
use crate::power_stall::Stall;
use crate::scene::Scene;
use crate::state::NO_MOVEMENT;

/// How long he waits for the voltage before he takes the set \[s\].
pub const TAKE_DELAY: f64 = 10.0;
/// How long the raised pantographs are given to find the voltage of a wire over the standing vehicle \[s\]. Past it they go down
/// again until the next stop.
pub const PROBE_TIME: f64 = 20.0;
/// The most of the power of the set the heating may take. Over it he switches the heating off.
pub const HEATING_SHARE: f64 = 0.5;

/// What he knows when he looks (`State`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// The vehicle has a set, and the computer may take it.
    pub fitted: bool,
    /// Its traction selector is on the set.
    pub selected: bool,
    /// The vehicle stands.
    pub standing: bool,
    /// It waits for the voltage with its pantographs up, or they have to stay down here.
    pub stalled: bool,
    /// The set has fuel and no fault, and every engine driven from here goes on without the wire.
    pub runnable: bool,
    /// It was asked to start.
    pub asked: bool,
    /// On a section run without power, where the wire is of no use.
    pub coasting: bool,
    /// There is a wire over the pantographs, up or down.
    pub wire: bool,
    /// The raised pantographs collect the voltage the vehicle needs.
    pub voltage: bool,
}

/// What he does (`Step`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing.
    None,
    /// Opens the line breaker, turns the selector to the set, and starts it.
    ToGenset,
    /// The selector is on the set: only starts it.
    Start,
    /// Opens the line breaker, turns the selector to the wire, and stops the set.
    ToCatenary,
}

/// What he keeps in mind (`genset_takeover::Driver`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Takeover {
    /// The set is on by his own doing.
    taken: bool,
    /// He has switched the heating off, as it left the traction too little of the set.
    pub heating_off: bool,
    /// A person has taken the vehicle off the set with the heating off: that of the engine is theirs to switch on, and his again
    /// once he is back at the controls.
    pub heating_due: bool,
    /// When he began to wait for the voltage.
    stalled_at: Option<f64>,
    /// When the pantographs were raised to a wire over the standing vehicle.
    probed_at: Option<f64>,
    /// And found no voltage.
    probe_failed: bool,
}

impl Takeover {
    /// The set is on by his own doing (`HasTaken`).
    pub fn has_taken(&self) -> bool {
        self.taken
    }

    /// The pantographs are to be down: running on the set, and standing with no wire to try (`KeepsPantographsDown`). A raised one
    /// with no wire to hold it down goes up to its stop, and breaks at the first wire it comes to from under it.
    pub fn keeps_pantographs_down(&self) -> bool {
        self.taken && !(self.probed_at.is_some() && !self.probe_failed)
    }

    /// The vehicle did what [`Self::look`] asked for: it is on the set (`Took`).
    pub fn took(&mut self) {
        self.start_anew(true);
    }

    /// It is on the wire (`GaveBack`).
    pub fn gave_back(&mut self) {
        self.start_anew(false);
    }

    /// A person has the controls (`Leave`): the waiting starts anew after them, and the set he has taken stays his own as long as the
    /// selector stays on it.
    pub fn leave(&mut self, selected: bool) {
        self.start_anew(self.taken && selected);
        self.heating_due |= self.heating_off && !selected;
        self.heating_off &= selected;
    }

    fn start_anew(&mut self, taken: bool) {
        *self = Self {
            taken,
            heating_off: self.heating_off,
            heating_due: self.heating_due,
            ..Self::default()
        };
    }

    /// One look at the vehicle at a time \[s\]: what to do now (`Look`).
    pub fn look(&mut self, view: &View, now: f64) -> Step {
        if !view.fitted {
            return Step::None;
        }
        if self.taken && !view.selected {
            // somebody else moved the selector back
            self.gave_back();
        }
        if self.taken {
            return self.look_on_genset(view, now);
        }
        if view.selected && view.standing && view.voltage && !view.runnable {
            return Step::ToCatenary;
        }
        if (view.selected && view.asked) || !view.stalled || !view.runnable {
            self.stalled_at = None;
            return Step::None;
        }
        let since = *self.stalled_at.get_or_insert(now);
        if now - since < TAKE_DELAY {
            Step::None
        } else if view.selected {
            Step::Start
        } else {
            Step::ToGenset
        }
    }

    /// `lookOnGenset`
    fn look_on_genset(&mut self, view: &View, now: f64) -> Step {
        if !view.standing {
            // a new stop, a new try
            self.probed_at = None;
            self.probe_failed = false;
        } else if (view.voltage && !view.coasting) || !view.runnable {
            // out of fuel it waits for the voltage as any other
            return Step::ToCatenary;
        }
        if view.runnable && !view.asked {
            // a person has stopped it
            return Step::Start;
        }
        if !view.standing || !view.wire || view.coasting {
            self.probed_at = None;
            return Step::None;
        }
        let since = *self.probed_at.get_or_insert(now);
        self.probe_failed |= now - since >= PROBE_TIME;
        Step::None
    }
}

/// The set of this vehicle can run (`can_run`).
fn can_run(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let set = &state.electrics.genset;
    let fitted = definition.fiz.power.genset.as_ref();
    fitted.is_some_and(|fitted| set.has_fuel(fitted) && set.fault == GensetFault::None)
}

impl Driver {
    /// The vehicle has a set, and its `.fiz` lets the computer take it (`AIHintGensetTakeover`).
    fn may_take_genset(&self, scene: &Scene<'_, '_>) -> bool {
        scene.body(self.controlling).is_some_and(|motors| {
            let fiz = &motors.definition.fiz;
            fiz.control.ai.genset_takeover && fiz.power.genset.is_some()
        })
    }

    fn is_genset_selected(&self, scene: &Scene<'_, '_>) -> bool {
        scene
            .body(self.controlling)
            .is_some_and(|motors| genset_selected(motors.state))
    }

    /// The traction is fed by a set he may take: a section run without power asks for nothing but the pantographs down
    /// (`runsOnGenset`).
    pub(crate) fn runs_on_genset(&self, scene: &Scene<'_, '_>) -> bool {
        self.may_take_genset(scene) && self.is_genset_selected(scene)
    }

    /// The voltage the traction has and the least it needs \[V\], as he sees them: of the wire, and where he may take the set, of
    /// the set with the selector there (`traction_voltage`, `traction_min_voltage`).
    pub(crate) fn traction_voltage(&self, scene: &mut Scene<'_, '_>) -> (f64, f64) {
        if self.may_take_genset(scene) {
            let fleet = scene.around.vehicles.fleet_mut();
            let voltages = fleet.with_turn(self.controlling, |turn| {
                (
                    electrics::sources::traction_supply_voltage(turn),
                    electrics::sources::traction_supply_min_voltage(turn),
                )
            });
            return voltages.unwrap_or((0.0, 0.0));
        }
        let line = scene.trainset_voltage(self.controlling);
        scene.body(self.controlling).map_or((0.0, 0.0), |motors| {
            (
                line.max(motors.state.electrics.pantograph_circuit.supply_voltage),
                collector_min_voltage(motors.definition, motors.state),
            )
        })
    }

    /// Every engine driven from here goes on without the wire: by a set of its own, or by the high voltage line from this one
    /// (`multiple_traction::runs_on_genset`).
    pub(crate) fn all_run_on_genset(&self, scene: &Scene<'_, '_>) -> bool {
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let voltage = motors.definition.fiz.power.genset.as_ref().map(|set| set.voltage);
        let vehicles = &scene.around.vehicles;
        let goes_on = |id: VehicleId| {
            let Some(body) = scene.body(id) else { return true };
            if body.definition.power() <= 0.01 || !body.definition.has_collectors() {
                return true;
            }
            if body.definition.fiz.power.genset.is_some() {
                return can_run(body.definition, body.state);
            }
            let least = collector_min_voltage(body.definition, body.state);
            vehicles.are_connected(id, self.controlling, Couplings::HIGH_VOLTAGE)
                && voltage.is_some_and(|voltage| voltage > least)
        };
        let driven = vehicles.train(self.controlling, End::Front, Couplings::CONTROL);
        driven.into_iter().all(|(id, _)| goes_on(id)) && can_run(motors.definition, motors.state)
    }

    /// There is a wire over one of the pantographs, up or down, which they may be raised to here (`is_wire_overhead`).
    fn is_wire_overhead(&self, scene: &Scene<'_, '_>) -> bool {
        let overhead = &self.power.overhead;
        if overhead.mode > 0.0 || overhead.track_without_pantographs {
            return false;
        }
        scene.vehicle(self.pantographs).is_some_and(|carrier| {
            let frame = &carrier.state.frame;
            carrier.stock.parts.pantographs.iter().any(|measures| {
                let base = frame.point(measures.place);
                let signs = &scene.around.signs;
                signs.has_wire_over(base, frame.front, measures.half_width)
            })
        })
    }

    /// What he knows of the vehicle (`vehicle_state`, `control_genset`).
    fn genset_view(&self, scene: &Scene<'_, '_>, stall: Stall) -> Option<View> {
        let (own, motors) = scene.body(self.vehicle).zip(scene.body(self.controlling))?;
        let roof = scene.body(self.pantographs)?;
        let overhead = &self.power.overhead;
        let standing = own.speed() < NO_MOVEMENT;
        let selected = genset_selected(motors.state);
        let kept_down = overhead.mode > 0.0 || overhead.track_without_pantographs;
        Some(View {
            fitted: true,
            selected,
            standing,
            // where the pantographs have to stay down there is no voltage to wait for either
            stalled: matches!(stall, Stall::NoWire | Stall::NoVoltage)
                || (stall == Stall::Waiting && standing && kept_down),
            runnable: self.all_run_on_genset(scene),
            asked: if motors.definition.fiz.control.starts.genset == Start::Automatic {
                selected
            } else {
                motors.state.electrics.genset.enabled
            },
            // there the vehicle would coast on the wire, and on the set it keeps its power
            coasting: self.runs_without_current(),
            wire: self.power.genset.has_taken() && standing && self.is_wire_overhead(scene),
            voltage: roof.state.electrics.pantograph_circuit.supply_voltage
                > collector_min_voltage(roof.definition, roof.state),
        })
    }

    /// Looks whether to change the source of the traction, and does it (`control_genset`).
    pub(crate) fn control_genset(&mut self, scene: &mut Scene<'_, '_>, stall: Stall) {
        if self.person || !self.may_take_genset(scene) {
            let was_off = self.power.genset.heating_off;
            self.power.genset.leave(self.is_genset_selected(scene));
            if was_off && !self.power.genset.heating_off {
                // off the set: the coaches the computer left cold are heated again, no switch of a person reaches them
                self.control_train_heating(scene);
            }
            return;
        }
        let Some(view) = self.genset_view(scene, stall) else {
            return;
        };
        match self.power.genset.look(&view, self.timers.elapsed) {
            Step::ToGenset => self.switch_traction_source(scene, true),
            Step::Start => {
                let scope = Scope::Consist;
                scene.command(self.controlling, C::GensetSwitch { on: true, scope });
            }
            Step::ToCatenary => self.switch_traction_source(scene, false),
            Step::None => {}
        }
        self.control_heating_on_genset(scene);
    }

    /// The heating of a long train may take most of what the set gives: he switches it off to go on, and on again once the vehicle is
    /// back on the wire (`control_heating_on_genset`).
    fn control_heating_on_genset(&mut self, scene: &mut Scene<'_, '_>) {
        let selected = self.is_genset_selected(scene);
        let heating_off = self.power.genset.heating_off;
        if !heating_off && selected && self.heating_takes_too_much(scene) {
            self.power.genset.heating_off = true;
            self.control_train_heating(scene);
        } else if heating_off && !selected {
            self.power.genset.heating_off = false;
            self.control_train_heating(scene);
        }
    }

    /// The heating switched on in the train takes more than its share of the set (`heating_takes_too_much`).
    fn heating_takes_too_much(&self, scene: &Scene<'_, '_>) -> bool {
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let train = scene.from_head(self.train.ends[End::Front]);
        let heating: f64 = (train.into_iter())
            .filter_map(|id| scene.body(id))
            .filter(|body| body.state.electrics.heating.on)
            .map(|body| body.definition.fiz.heating.power)
            .sum();
        let power = motors
            .definition
            .fiz
            .power
            .genset
            .as_ref()
            .map_or(0.0, |set| set.power);
        motors.state.electrics.genset.auxiliary_load.min(heating) > HEATING_SHARE * power
    }

    /// Opens the line breaker, turns the selector, and starts or stops the set (`switch_traction_source`). A selector which doesn't
    /// turn, for the breaker of the vehicle is still closed, is tried again at the next look.
    pub(crate) fn switch_traction_source(&mut self, scene: &mut Scene<'_, '_>, genset: bool) {
        self.cue(scene, Hint::ControllerToZero, 0.0);
        self.cue(scene, Hint::LineBreakerOpen, 0.0);
        let (scope, motors) = (Scope::Consist, self.controlling);
        let mode = if genset {
            TractionMode::Genset
        } else {
            TractionMode::Catenary
        };
        scene.command(motors, C::TractionModeSwitch { mode, scope });
        if self.is_genset_selected(scene) != genset {
            return;
        }
        scene.command(motors, C::GensetSwitch { on: genset, scope });
        if genset {
            self.power.genset.took();
        } else {
            self.power.genset.gave_back();
        }
    }

    /// What the pantographs have to do with the set: he looks for the wire to go back to, and to the heating
    /// (`control_pantographs`).
    pub(crate) fn look_at_genset(&mut self, scene: &mut Scene<'_, '_>) {
        let selected = self.is_genset_selected(scene);
        let genset = self.power.genset;
        if genset.has_taken() || (genset.heating_off && !selected) {
            self.control_genset(scene, Stall::None);
        } else if !self.person && selected && self.may_take_genset(scene) {
            // whether to start one somebody else selected is up to `prepare_engine`, which knows how long the vehicle waits
            self.control_heating_on_genset(scene);
        }
        if !self.person && self.power.engine_active && self.power.genset.heating_due {
            self.power.genset.heating_due = false;
            self.control_train_heating(scene);
        }
    }

    /// On the set he has taken the pantographs are down, or up to try the wire over the standing vehicle
    /// (`control_pantographs_on_genset`).
    pub(crate) fn control_pantographs_on_genset(&mut self, scene: &mut Scene<'_, '_>) {
        if self.person {
            // who has taken over may well raise them, to go back to the wire
            return;
        }
        if self.power.genset.keeps_pantographs_down() {
            for (end, down) in [
                (End::Front, Hint::FrontPantographDown),
                (End::Rear, Hint::RearPantographDown),
            ] {
                let up = |body: crate::scene::Body<'_>| body.state.electrics.pantographs[end].active;
                if scene.body(self.pantographs).is_some_and(up) {
                    self.cue(scene, down, 0.0);
                }
            }
            return;
        }
        let forwards = self.assignment.direction >= 0;
        let (front, rear) = if forwards { (5.0, 0.0) } else { (0.0, 5.0) };
        self.cue(scene, Hint::PantographsValveOn, 0.0);
        self.cue(scene, Hint::FrontPantographUp, front);
        self.cue(scene, Hint::RearPantographUp, rear);
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_genset_takeover.cpp` which are about the rules. Those with vehicles are in `tests/genset.rs`.

    use super::*;

    const STALLED: View = View {
        fitted: true,
        selected: false,
        standing: true,
        stalled: true,
        runnable: true,
        asked: false,
        coasting: false,
        wire: false,
        voltage: false,
    };
    const UNDER_WIRE: View = View {
        stalled: false,
        wire: true,
        voltage: true,
        ..STALLED
    };
    const ON_GENSET: View = View {
        selected: true,
        stalled: false,
        asked: true,
        ..STALLED
    };

    fn taken() -> Takeover {
        let mut driver = Takeover::default();
        driver.took();
        driver
    }

    #[test]
    fn one_without_a_set_waits_for_the_voltage() {
        let mut driver = Takeover::default();
        let view = View {
            fitted: false,
            ..STALLED
        };
        for now in 0..600 {
            assert_eq!(driver.look(&view, f64::from(now)), Step::None);
        }
        assert!(!driver.has_taken() && !driver.keeps_pantographs_down());
    }

    #[test]
    fn standing_without_the_voltage_he_takes_it_after_a_while() {
        let waiting = || {
            let mut driver = Takeover::default();
            assert_eq!(driver.look(&UNDER_WIRE, 0.0), Step::None);
            assert_eq!(driver.look(&STALLED, 100.0), Step::None);
            assert_eq!(driver.look(&STALLED, 100.0 + TAKE_DELAY - 0.1), Step::None);
            driver
        };
        let mut driver = waiting();
        assert_eq!(driver.look(&STALLED, 100.0 + TAKE_DELAY), Step::ToGenset);
        // asked again until it is done
        assert_eq!(driver.look(&STALLED, 101.0 + TAKE_DELAY), Step::ToGenset);
        driver.took();
        assert!(driver.has_taken() && driver.keeps_pantographs_down());
        // the voltage came back meanwhile
        let mut driver = waiting();
        assert_eq!(driver.look(&UNDER_WIRE, 100.0 + TAKE_DELAY), Step::None);
        assert_eq!(driver.look(&STALLED, 101.0 + TAKE_DELAY), Step::None);
        // no fuel
        let empty = View {
            runnable: false,
            ..STALLED
        };
        assert_eq!(waiting().look(&empty, 500.0), Step::None);
    }

    #[test]
    fn one_selected_by_the_scenery_stays_selected() {
        let mut driver = Takeover::default();
        let view = View {
            wire: true,
            voltage: true,
            ..ON_GENSET
        };
        for now in 0..60 {
            assert_eq!(driver.look(&view, f64::from(now)), Step::None);
        }
        assert!(!driver.keeps_pantographs_down());
    }

    #[test]
    fn one_selected_but_not_started_is_started_after_the_same_while() {
        let idle = View {
            asked: false,
            ..ON_GENSET
        };
        // the vehicle has another power, from the line of the train
        let mut driver = Takeover::default();
        assert_eq!([0.0, 100.0].map(|now| driver.look(&idle, now)), [Step::None; 2]);
        let stalled = View {
            stalled: true,
            ..idle
        };
        let mut driver = Takeover::default();
        assert_eq!(driver.look(&stalled, 0.0), Step::None);
        assert_eq!(driver.look(&stalled, TAKE_DELAY - 0.1), Step::None);
        assert_eq!(driver.look(&stalled, TAKE_DELAY), Step::Start);
        // it stays the one of who selected it
        assert!(!driver.has_taken());
        let asked = View {
            asked: true,
            ..stalled
        };
        assert_eq!(driver.look(&asked, TAKE_DELAY + 1.0), Step::None);
        // with no fuel it is of no use, the wire is
        let mut driver = Takeover::default();
        let empty = View {
            runnable: false,
            ..stalled
        };
        assert_eq!(driver.look(&empty, 100.0), Step::None);
        let live = View {
            voltage: true,
            ..empty
        };
        assert_eq!(driver.look(&live, 101.0), Step::ToCatenary);
        let moving = View {
            standing: false,
            stalled: false,
            ..live
        };
        assert_eq!(driver.look(&moving, 102.0), Step::None);
    }

    #[test]
    fn the_one_he_has_taken_is_started_again_after_a_person_has_stopped_it() {
        let mut driver = taken();
        let mut view = View {
            asked: false,
            ..ON_GENSET
        };
        assert_eq!(driver.look(&view, 0.0), Step::Start);
        view.standing = false;
        assert_eq!(driver.look(&view, 1.0), Step::Start);
        // but standing under a live wire there is no need of it
        (view.standing, view.voltage) = (true, true);
        assert_eq!(driver.look(&view, 2.0), Step::ToCatenary);
    }

    #[test]
    fn he_goes_back_at_a_stop_under_a_live_wire() {
        let mut driver = taken();
        let mut view = View {
            standing: false,
            wire: true,
            ..ON_GENSET
        };
        // moving under the wire: the pantographs stay down
        assert_eq!(driver.look(&view, 0.0), Step::None);
        assert!(driver.keeps_pantographs_down());
        view.standing = true;
        assert_eq!(driver.look(&view, 10.0), Step::None);
        assert!(!driver.keeps_pantographs_down());
        view.voltage = true;
        assert_eq!(driver.look(&view, 15.0), Step::ToCatenary);
        driver.gave_back();
        assert!(!driver.has_taken());
    }

    #[test]
    fn a_dead_wire_is_tried_once_at_each_stop() {
        let mut driver = taken();
        let mut view = View {
            wire: true,
            ..ON_GENSET
        };
        for (now, down) in [(10.0, false), (10.0 + PROBE_TIME, true), (500.0, true)] {
            assert_eq!(driver.look(&view, now), Step::None);
            assert_eq!(driver.keeps_pantographs_down(), down, "{now}");
        }
        view.standing = false;
        assert_eq!(driver.look(&view, 510.0), Step::None);
        view.standing = true;
        assert_eq!(driver.look(&view, 600.0), Step::None);
        assert!(!driver.keeps_pantographs_down());
    }

    #[test]
    fn on_a_section_run_without_power_the_wire_isnt_tried() {
        let on_section = || {
            let mut driver = taken();
            let mut view = View {
                wire: true,
                coasting: true,
                ..ON_GENSET
            };
            assert_eq!(driver.look(&view, 10.0), Step::None);
            assert!(driver.keeps_pantographs_down());
            // nor is the voltage taken which the pantographs still collect on their way down
            view.voltage = true;
            assert_eq!(driver.look(&view, 11.0), Step::None);
            (driver, view)
        };
        // but a set which can't run is of no use there either
        let (mut driver, mut view) = on_section();
        view.runnable = false;
        assert_eq!(driver.look(&view, 12.0), Step::ToCatenary);
        let (mut driver, mut view) = on_section();
        (view.coasting, view.voltage) = (false, false);
        assert_eq!(driver.look(&view, 12.0), Step::None);
        assert!(!driver.keeps_pantographs_down());
    }

    #[test]
    fn out_of_fuel_or_with_the_selector_moved_it_is_an_electric_vehicle_again() {
        let empty = View {
            runnable: false,
            ..ON_GENSET
        };
        assert_eq!(taken().look(&empty, 1.0), Step::ToCatenary);
        let moving = View {
            standing: false,
            ..empty
        };
        assert_eq!(taken().look(&moving, 1.0), Step::None);
        let mut driver = taken();
        let moved = View {
            selected: false,
            ..ON_GENSET
        };
        assert_eq!(driver.look(&moved, 1.0), Step::None);
        assert!(!driver.has_taken());
    }

    #[test]
    fn after_a_person_he_waits_from_the_start() {
        let mut driver = Takeover::default();
        assert_eq!(driver.look(&STALLED, 0.0), Step::None);
        driver.leave(false);
        assert_eq!(driver.look(&STALLED, 600.0), Step::None);
        assert_eq!(driver.look(&STALLED, 600.0 + TAKE_DELAY), Step::ToGenset);
    }

    #[test]
    fn the_one_he_has_taken_is_his_after_a_person_too_unless_they_moved_the_selector() {
        let mut driver = taken();
        driver.heating_off = true;
        driver.leave(true);
        assert!(driver.has_taken() && driver.heating_off && !driver.heating_due);
        assert!(driver.keeps_pantographs_down());
        let live = View {
            wire: true,
            voltage: true,
            ..ON_GENSET
        };
        assert_eq!(driver.look(&live, 0.0), Step::ToCatenary);
        // moved to the wire, and to the set again
        let mut driver = taken();
        driver.heating_off = true;
        driver.leave(false);
        driver.leave(true);
        assert!(!driver.has_taken() && !driver.heating_off);
        // it is for him to switch on when he is back
        assert!(driver.heating_due);
    }
}
