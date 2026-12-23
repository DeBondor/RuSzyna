// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/AirCoupler.cpp, vehicle/Button.cpp, vehicle/dynamic/lifecycle.cpp (Init), vehicle/dynamic/animations.cpp (SetPneumatic), vehicle/dynamic/visual.cpp (ABuLittleUpdate)
//! Which of the couplers, hoses, cables, gangways, lamps and boards of a vehicle are shown.
//!
//! A model has a submodel for each state of such a part: `coupler1_on` joined, `coupler1_off` hung up, `coupler1_xon` the other
//! way to be joined, which for a lamp is dimmed. Of two joined vehicles one shows the joined coupler, the other only its own
//! half; which hoses fit together is worked out from the hoses the two models have.

use rsz_core::{ByEnd, End, VehicleId};
use rsz_model::{Model, SubmodelId};
use rsz_physics::types::LampSet;
use rsz_physics::{VehicleDefinition, VehicleState};
use rsz_vehicle_def::fiz::Couplings;

use crate::lights::{self, LightSwitches};

/// The state of a fitting, which has a submodel for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setting {
    Off,
    On,
    Crossed,
}

/// The endings of the submodels of the states, in the order of [`Fitting::submodels`].
const ENDINGS: [(&str, Setting); 3] = [
    ("_on", Setting::On),
    ("_off", Setting::Off),
    ("_xon", Setting::Crossed),
];

/// What a fitting is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Coupler(End),
    /// The hose of the brake pipe; the second one of the end or the first.
    BrakeHose(End, bool),
    /// The hose of the main pipe.
    MainHose(End, bool),
    ControlCable(End),
    Gangway(End),
    /// A red lamp of the end of a train.
    Marker(End, LampSet),
    /// Both red lamps as one part.
    Markers(End),
    Boards(End),
    Headlight(End, LampSet),
    HighBeam(End, LampSet),
    /// Shown from outside only.
    Outside,
    /// The figure of the driver at the front desk or at the rear one, in the simple interior.
    Driver(End),
    /// The shutters of the cooling: of the main circuit or of the auxiliary one.
    Shutters(bool),
}

use Part::{
    Boards, BrakeHose, ControlCable, Coupler, Driver, Gangway, Headlight, HighBeam, MainHose, Marker, Markers,
};
use Part::{Outside, Shutters};

const LEFT: LampSet = LampSet::HEADLIGHT_LEFT;
const RIGHT: LampSet = LampSet::HEADLIGHT_RIGHT;
const UPPER: LampSet = LampSet::HEADLIGHT_UPPER;
const RED: LampSet = LampSet::RED_LEFT.with(LampSet::RED_RIGHT);

/// The names of the fittings in the models.
const FITTINGS: [(&str, Part); 41] = [
    ("coupler1", Coupler(End::Front)),
    ("coupler2", Coupler(End::Rear)),
    ("cpneumatic1", BrakeHose(End::Front, false)),
    ("cpneumatic2", BrakeHose(End::Rear, false)),
    ("cpneumatic1r", BrakeHose(End::Front, true)),
    ("cpneumatic2r", BrakeHose(End::Rear, true)),
    ("pneumatic1", MainHose(End::Front, false)),
    ("pneumatic2", MainHose(End::Rear, false)),
    ("pneumatic1r", MainHose(End::Front, true)),
    ("pneumatic2r", MainHose(End::Rear, true)),
    ("cctrl1", ControlCable(End::Front)),
    ("cctrl2", ControlCable(End::Rear)),
    ("cpass1", Gangway(End::Front)),
    ("cpass2", Gangway(End::Rear)),
    ("endsignal12", Marker(End::Front, LampSet::RED_RIGHT)),
    ("endsignal13", Marker(End::Front, LampSet::RED_LEFT)),
    ("endsignal22", Marker(End::Rear, LampSet::RED_RIGHT)),
    ("endsignal23", Marker(End::Rear, LampSet::RED_LEFT)),
    ("endsignals1", Markers(End::Front)),
    ("endsignals2", Markers(End::Rear)),
    ("endtab1", Boards(End::Front)),
    ("endtab2", Boards(End::Rear)),
    ("headlamp11", Headlight(End::Front, UPPER)),
    ("headlamp12", Headlight(End::Front, RIGHT)),
    ("headlamp13", Headlight(End::Front, LEFT)),
    ("headlamp21", Headlight(End::Rear, UPPER)),
    ("headlamp22", Headlight(End::Rear, RIGHT)),
    ("headlamp23", Headlight(End::Rear, LEFT)),
    ("highbeam12", HighBeam(End::Front, RIGHT)),
    ("highbeam13", HighBeam(End::Front, LEFT)),
    ("highbeam22", HighBeam(End::Rear, RIGHT)),
    ("highbeam23", HighBeam(End::Rear, LEFT)),
    ("headsignal12", Headlight(End::Front, LampSet::AUXILIARY_RIGHT)),
    ("headsignal13", Headlight(End::Front, LampSet::AUXILIARY_LEFT)),
    ("headsignal22", Headlight(End::Rear, LampSet::AUXILIARY_RIGHT)),
    ("headsignal23", Headlight(End::Rear, LampSet::AUXILIARY_LEFT)),
    ("external_only", Outside),
    ("mechanik1", Driver(End::Front)),
    ("mechanik2", Driver(End::Rear)),
    ("shutters1", Shutters(false)),
    ("shutters2", Shutters(true)),
];

/// A part with a submodel for each of its states.
#[derive(Clone, Debug, PartialEq)]
struct Fitting {
    name: &'static str,
    part: Part,
    /// Those of the states [`ENDINGS`]: whether each is there, and which one it is with a model at hand.
    submodels: [Option<Option<SubmodelId>>; 3],
}

impl Fitting {
    fn has(&self, setting: Setting) -> bool {
        ENDINGS
            .iter()
            .zip(&self.submodels)
            .any(|((_, of), found)| *of == setting && found.is_some())
    }

    /// Crossed, or another state where the model has no such submodel.
    fn crossed_or(&self, otherwise: Setting) -> Setting {
        if self.has(Setting::Crossed) {
            Setting::Crossed
        } else {
            otherwise
        }
    }
}

/// How the hoses of a pipe hang at an end (`GetPneumatic`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hoses {
    None,
    /// Only the first one.
    First,
    /// Only the second one.
    Second,
    Both,
}

/// Which of the hoses of an end is joined, and in which of its two shapes, for the hoses of the other vehicle
/// (`shownPneumatic`).
fn joined_hose(own: Hoses, other: Hoses, first_shows: bool) -> Option<(bool, Setting)> {
    let (first, second) = (false, true);
    Some(match (own, other) {
        (Hoses::First, Hoses::First) => (first, Setting::Crossed),
        (Hoses::Second, Hoses::Second) => (second, Setting::Crossed),
        // all four of them straight
        (Hoses::Both, Hoses::Both) if first_shows => (first, Setting::On),
        (Hoses::Both, Hoses::Both) | (Hoses::Both, Hoses::First) | (Hoses::Second, _) => {
            (second, Setting::On)
        }
        (Hoses::Both | Hoses::First, _) => (first, Setting::On),
        (Hoses::None, _) => return None,
    })
}

/// What the look of a vehicle depends on beside its state.
#[derive(Clone, Copy, Debug)]
pub struct View<'v> {
    /// The vehicle.
    pub id: VehicleId,
    /// The dimming of its headlights.
    pub switches: &'v LightSwitches,
    /// The look of the vehicle joined with each end, and which end of that one it is.
    pub joined: ByEnd<Option<(&'v Look, End)>>,
    /// The player looks from the cab of this vehicle, drawn in its place.
    pub from_cab: bool,
    /// Where the figure of the driver is seen: 1 at the front desk, -1 at the rear one, 0 nowhere
    /// ([`crate::driver_figure::shown`]).
    pub driver: i32,
}

/// A submodel to show or to hide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Its name.
    pub name: String,
    /// Which one it is, if the model was at hand.
    pub submodel: Option<SubmodelId>,
    /// It is in the model of the simple interior, not in that of the vehicle.
    pub interior: bool,
    /// It is to be seen.
    pub visible: bool,
}

/// The parts of a vehicle which are shown or hidden.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    fittings: Vec<Fitting>,
}

impl Look {
    /// Finds the parts in the model of a vehicle and in that of its simple interior.
    pub fn find(main: &Model, interior: Option<&Model>) -> Self {
        let mut look = Self::default();
        for (name, part) in FITTINGS {
            let model = if matches!(part, Driver(_)) {
                interior
            } else {
                Some(main)
            };
            let Some(model) = model else { continue };
            let submodels = ENDINGS.map(|(ending, _)| model.find(&format!("{name}{ending}")).map(Some));
            look.add(name, part, submodels);
        }
        look
    }

    /// One with all the parts there are, for a vehicle whose model isn't at hand, as on a server.
    pub fn whole() -> Self {
        let mut look = Self::default();
        for (name, part) in FITTINGS {
            look.add(name, part, [Some(None); 3]);
        }
        look
    }

    fn add(&mut self, name: &'static str, part: Part, mut submodels: [Option<Option<SubmodelId>>; 3]) {
        let crosses = matches!(
            part,
            Coupler(_) | BrakeHose(..) | MainHose(..) | Headlight(..) | HighBeam(..)
        );
        if !crosses {
            submodels[2] = None;
        }
        if submodels.iter().any(Option::is_some) {
            self.fittings.push(Fitting {
                name,
                part,
                submodels,
            });
        }
    }

    fn get(&self, part: Part) -> Option<&Fitting> {
        self.fittings.iter().find(|fitting| fitting.part == part)
    }

    /// Whether the vehicle has a part which can be lit.
    fn can_light(&self, part: Part) -> bool {
        self.get(part).is_some_and(|fitting| {
            // a lamp of the kind which can be dimmed counts by its lit states, another one by either of its two
            let crosses = matches!(part, Headlight(..) | HighBeam(..));
            fitting.has(Setting::On) || fitting.has(if crosses { Setting::Crossed } else { Setting::Off })
        })
    }

    /// The lamps and boards an end has (`iInventory`).
    pub fn lamps(&self, end: End) -> LampSet {
        let single = [LampSet::RED_LEFT, LampSet::RED_RIGHT].map(|lamp| (Marker(end, lamp), lamp));
        let head = [
            LEFT,
            UPPER,
            RIGHT,
            LampSet::AUXILIARY_LEFT,
            LampSet::AUXILIARY_RIGHT,
        ];
        let head = head.map(|lamp| (Headlight(end, lamp), lamp));
        let high = [(LEFT, LampSet::HIGH_BEAM_LEFT), (RIGHT, LampSet::HIGH_BEAM_RIGHT)];
        let high = high.map(|(side, lamp)| (HighBeam(end, side), lamp));
        let other = [(Markers(end), RED), (Boards(end), LampSet::END_BOARDS)];
        let all = single.into_iter().chain(head).chain(high).chain(other);
        all.filter(|(part, _)| self.can_light(*part))
            .fold(LampSet::NONE, |set, (_, lamp)| set.with(lamp))
    }

    fn hoses(&self, part: impl Fn(bool) -> Part) -> Hoses {
        let hangs = |second| {
            self.get(part(second))
                .is_some_and(|hose| hose.has(Setting::On) || hose.has(Setting::Crossed))
        };
        match (hangs(false), hangs(true)) {
            (true, true) => Hoses::Both,
            (true, false) => Hoses::First,
            (false, true) => Hoses::Second,
            (false, false) => Hoses::None,
        }
    }

    fn hose(
        &self,
        end: End,
        second: bool,
        part: impl Fn(End, bool) -> Part,
        view: &View<'_>,
        first: bool,
    ) -> Setting {
        let own = self.hoses(|second| part(end, second));
        let other =
            view.joined[end].map_or(Hoses::None, |(look, end)| look.hoses(|second| part(end, second)));
        match joined_hose(own, other, first) {
            Some((which, setting)) if which == second => setting,
            _ => Setting::Off,
        }
    }

    fn setting(
        &self,
        fitting: &Fitting,
        definition: &VehicleDefinition,
        state: &VehicleState,
        view: &View<'_>,
    ) -> Option<Setting> {
        let on = |on: bool| if on { Setting::On } else { Setting::Off };
        let joined = |end: End, by: Couplings| state.couplers[end].couplings.has(by);
        // of two joined vehicles the one put down first shows what they share
        let is_first = |end: End| {
            state.couplers[end]
                .coupled
                .is_none_or(|coupled| view.id < coupled.vehicle)
        };
        let lit = |end: End| state.electrics.lights.lit[end];
        let powered = lights::are_powered(state);
        let head = |end: End| powered && !view.switches.off[end];
        let dims = |shines: bool| match (shines, view.switches.dimmed) {
            (false, _) => Setting::Off,
            (true, false) => Setting::On,
            (true, true) => fitting.crossed_or(Setting::On),
        };
        Some(match fitting.part {
            Coupler(end) if joined(end, Couplings::COUPLER) => {
                if is_first(end) {
                    Setting::On
                } else {
                    fitting.crossed_or(Setting::Off)
                }
            }
            Coupler(end) if state.couplers[end].adapter.is_some() => fitting.crossed_or(Setting::Off),
            Coupler(_) => Setting::Off,
            BrakeHose(end, second) if joined(end, Couplings::BRAKE_HOSE) => {
                self.hose(end, second, BrakeHose, view, is_first(end))
            }
            MainHose(end, second) if joined(end, Couplings::MAIN_HOSE) => {
                self.hose(end, second, MainHose, view, is_first(end))
            }
            BrakeHose(..) | MainHose(..) => Setting::Off,
            ControlCable(end) => on(joined(end, Couplings::CONTROL)),
            Gangway(end) => on(joined(end, Couplings::GANGWAY)),
            Markers(end) => on(powered && lit(end).has(RED)),
            // a model with both as one part leaves the two on their own dark
            Marker(end, lamp) => on(head(end) && lit(end).has(lamp) && !self.can_light(Markers(end))),
            Boards(end) => on(lit(end).has(LampSet::END_BOARDS)),
            Headlight(end, lamp) => {
                let high_beam_instead = view.switches.high_beam && (lamp == LEFT || lamp == RIGHT);
                dims(head(end) && lit(end).has(lamp) && !high_beam_instead)
            }
            HighBeam(end, side) if head(end) && lit(end).has(side) && view.switches.high_beam => {
                fitting.crossed_or(Setting::On)
            }
            HighBeam(..) => Setting::Off,
            Outside => on(!view.from_cab),
            Driver(End::Front) => on(!view.from_cab && view.driver > 0),
            Driver(End::Rear) => on(!view.from_cab && view.driver < 0),
            Shutters(auxiliary) => {
                let heat = &definition.fiz.diesel.heat;
                let (fitted, open) = if auxiliary {
                    (
                        heat.auxiliary_water.shutters,
                        state.diesel.heat.auxiliary_shutters,
                    )
                } else {
                    (heat.water.shutters, state.diesel.heat.shutters)
                };
                if !fitted {
                    return None;
                }
                // shown on while they are shut
                on(!open)
            }
        })
    }

    /// The submodels to show and to hide now.
    pub fn shown(&self, definition: &VehicleDefinition, state: &VehicleState, view: &View<'_>) -> Vec<Shown> {
        let mut all = Vec::with_capacity(2 * self.fittings.len());
        for fitting in &self.fittings {
            let Some(now) = self.setting(fitting, definition, state, view) else {
                continue;
            };
            for ((ending, setting), submodel) in ENDINGS.iter().zip(&fitting.submodels) {
                let Some(submodel) = submodel else { continue };
                all.push(Shown {
                    name: format!("{}{ending}", fitting.name),
                    submodel: *submodel,
                    interior: matches!(fitting.part, Driver(_)),
                    visible: *setting == now,
                });
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::Mat4;
    use rsz_dynamics::coupler::CouplerType;
    use rsz_model::{Kind, Submodel};
    use rsz_physics::couplers::state::{Adapter, Coupled};
    use rsz_physics::rig::Rig;

    use super::*;

    fn model(names: &[&str]) -> Model {
        let mut model = Model::default();
        for name in names {
            let mut submodel = Submodel::new(*name, Kind::Group);
            submodel.transform = Mat4::IDENTITY;
            model.add(None, submodel);
        }
        model
    }

    struct Scene {
        rig: Rig,
        id: VehicleId,
        switches: LightSwitches,
    }

    impl Scene {
        fn new() -> Self {
            let mut rig = Rig::new();
            let id = rig.wagon("wagon");
            rig.vehicle_mut(id).state.electrics.low_voltage.power_24v = true;
            Self {
                rig,
                id,
                switches: LightSwitches::default(),
            }
        }

        fn state(&mut self) -> &mut VehicleState {
            &mut self.rig.vehicle_mut(self.id).state
        }

        /// The names of what is seen.
        fn seen(&self, look: &Look, joined: ByEnd<Option<(&Look, End)>>) -> Vec<String> {
            let vehicle = self.rig.fleet.vehicle(self.id).expect("it was put down");
            let view = View {
                id: self.id,
                switches: &self.switches,
                joined,
                from_cab: false,
                driver: 0,
            };
            let shown = look.shown(vehicle.definition(), &vehicle.state, &view);
            shown
                .into_iter()
                .filter(|part| part.visible)
                .map(|part| part.name)
                .collect()
        }

        fn join(&mut self, end: End, other: usize, couplings: Couplings) {
            let coupler = &mut self.state().couplers[end];
            coupler.coupled = Some(Coupled {
                vehicle: VehicleId::from(other),
                end: End::Front,
            });
            coupler.couplings = couplings;
        }
    }

    const ALONE: ByEnd<Option<(&Look, End)>> = ByEnd([None, None]);

    #[test]
    fn of_two_joined_vehicles_the_first_one_shows_the_coupler() {
        let look = Look::find(&model(&["coupler2_on", "coupler2_off", "coupler2_xon"]), None);
        let mut scene = Scene::new();
        assert_eq!(scene.seen(&look, ALONE), ["coupler2_off"]);
        scene.join(End::Rear, 7, Couplings::COUPLER);
        assert_eq!(scene.seen(&look, ALONE), ["coupler2_on"]);
        scene.id = {
            scene.rig.wagon("another");
            scene.rig.fleet.ids()[1]
        };
        scene.join(End::Rear, 0, Couplings::COUPLER);
        assert_eq!(scene.seen(&look, ALONE), ["coupler2_xon"]);
        // without the other half of it, it hangs as if it weren't joined
        let short = Look::find(&model(&["coupler2_on", "coupler2_off"]), None);
        assert_eq!(scene.seen(&short, ALONE), ["coupler2_off"]);
        // an adapter without anybody at it shows as the other half too
        let coupler = &mut scene.state().couplers[End::Rear];
        coupler.couplings = Couplings(0);
        coupler.adapter = Some(Adapter {
            kind: CouplerType::Screw,
            length: 0.1,
            height: 1.0,
        });
        assert_eq!(scene.seen(&look, ALONE), ["coupler2_xon"]);
    }

    #[test]
    fn the_hoses_fit_those_of_the_other_vehicle() {
        use Hoses::{Both, First, Second};
        let (first, second) = (false, true);
        for (own, other, renders, expected) in [
            (First, First, true, Some((first, Setting::Crossed))),
            (Second, Second, true, Some((second, Setting::Crossed))),
            (Both, Both, true, Some((first, Setting::On))),
            (Both, Both, false, Some((second, Setting::On))),
            (Second, First, true, Some((second, Setting::On))),
            (First, Both, true, Some((first, Setting::On))),
            (Both, First, true, Some((second, Setting::On))),
            (Both, Second, true, Some((first, Setting::On))),
            (Hoses::None, Both, true, None),
            (Hoses::None, Hoses::None, true, None),
        ] {
            assert_eq!(joined_hose(own, other, renders), expected, "{own:?} {other:?}");
        }
        // two models with one hose at each end, slanted to meet
        let look = Look::find(
            &model(&["cpneumatic1_off", "cpneumatic1_on", "cpneumatic1_xon"]),
            None,
        );
        let mut scene = Scene::new();
        assert_eq!(scene.seen(&look, ALONE), ["cpneumatic1_off"]);
        scene.join(End::Front, 7, Couplings::BRAKE_HOSE);
        let joined = ByEnd([Some((&look, End::Front)), None]);
        assert_eq!(scene.seen(&look, joined), ["cpneumatic1_xon"]);
        assert_eq!(scene.seen(&look, ALONE), ["cpneumatic1_on"]);
    }

    #[test]
    fn the_lamps_an_end_has_are_those_of_the_model() {
        let names = [
            "headlamp11_on",
            "headlamp13_xon",
            "headlamp12_off",
            "endsignal13_off",
            "endtab2_on",
        ];
        let look = Look::find(&model(&names), None);
        let front = LampSet::HEADLIGHT_UPPER
            .with(LampSet::HEADLIGHT_LEFT)
            .with(LampSet::RED_LEFT);
        assert_eq!(
            (look.lamps(End::Front), look.lamps(End::Rear)),
            (front, LampSet::END_BOARDS)
        );
        let both = Look::find(&model(&["endsignals2_on"]), None);
        assert_eq!(both.lamps(End::Rear), RED);
        assert_eq!(Look::whole().lamps(End::Front).0, 0x7f7);
    }

    #[test]
    fn the_headlights_are_dimmed_and_the_high_beam_takes_the_place_of_the_lower_ones() {
        let names = [
            "headlamp13_on",
            "headlamp13_xon",
            "headlamp11_on",
            "highbeam13_on",
            "endtab1_on",
        ];
        let look = Look::find(&model(&names), None);
        let mut scene = Scene::new();
        scene.state().electrics.lights.lit[End::Front] = LEFT.with(UPPER).with(LampSet::END_BOARDS);
        assert_eq!(
            scene.seen(&look, ALONE),
            ["endtab1_on", "headlamp11_on", "headlamp13_on"]
        );
        scene.switches.dimmed = true;
        // the upper one has no dimmed state in this model
        assert_eq!(
            scene.seen(&look, ALONE),
            ["endtab1_on", "headlamp11_on", "headlamp13_xon"]
        );
        scene.switches.high_beam = true;
        assert_eq!(
            scene.seen(&look, ALONE),
            ["endtab1_on", "headlamp11_on", "highbeam13_on"]
        );
        scene.switches.off[End::Front] = true;
        assert_eq!(scene.seen(&look, ALONE), ["endtab1_on"]);
        // the boards need no current
        scene.switches = LightSwitches::default();
        scene.state().electrics.low_voltage.power_24v = false;
        assert_eq!(scene.seen(&look, ALONE), ["endtab1_on"]);
    }

    #[test]
    fn the_red_lamps_are_one_part_or_two() {
        let mut scene = Scene::new();
        scene.state().electrics.lights.lit[End::Rear] = RED;
        let two = Look::find(
            &model(&["endsignal22_on", "endsignal23_on", "endsignal23_off"]),
            None,
        );
        assert_eq!(scene.seen(&two, ALONE), ["endsignal22_on", "endsignal23_on"]);
        let one = Look::find(&model(&["endsignal22_on", "endsignals2_on"]), None);
        assert_eq!(scene.seen(&one, ALONE), ["endsignals2_on"]);
        scene.state().electrics.lights.lit[End::Rear] = LampSet::RED_LEFT;
        assert!(scene.seen(&one, ALONE).is_empty());
    }

    #[test]
    fn the_driver_is_in_the_interior_and_not_seen_from_it() {
        let look = Look::find(
            &model(&["external_only_on"]),
            Some(&model(&["mechanik1_on", "mechanik2_on"])),
        );
        let scene = Scene::new();
        let vehicle = scene.rig.fleet.vehicle(scene.id).expect("it was put down");
        let seen = |from_cab, driver| {
            let view = View {
                id: scene.id,
                switches: &scene.switches,
                joined: ALONE,
                from_cab,
                driver,
            };
            let shown = look.shown(vehicle.definition(), &vehicle.state, &view);
            shown
                .into_iter()
                .filter(|part| part.visible)
                .map(|part| (part.name, part.interior))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            seen(false, -1),
            [
                ("external_only_on".to_owned(), false),
                ("mechanik2_on".to_owned(), true)
            ]
        );
        assert!(seen(true, 1).is_empty());
    }
}
