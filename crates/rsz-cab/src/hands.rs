// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/train.cpp (GetLabel, clamp_inside, point_inside), application/drivermouseinput.cpp, vehicle/cab/setup.cpp
//! What the hands of a player need of a cab: which command a click on a submodel gives, where its levers are, where a sound comes from
//! and how far he can move his head.

use rsz_brakes::HandlePosition;
use rsz_core::glam::Vec3;
use rsz_input::{Command, UniversalControl, cab_control};
use rsz_physics::Fleet;
use rsz_vehicle_def::cab::{Control, SoundSource as Origin};
use rsz_vehicle_def::sound::SoundDef;

use crate::cab::Cab;
use crate::gauge::{GaugeSound, Subject};
use crate::sound::SoundSource;

/// How many universal controls the input knows.
const UNIVERSALS: u8 = 30;
/// The head is at least so much over the floor \[m\],
const LOWEST_HEAD: f32 = 0.5;
/// and at most so much over the upper corner of the room.
const HIGHEST_HEAD: f32 = 1.8;

/// What a click on a submodel means. A lever with a command which sets its position (`...Set`) is dragged: `rsz-input` works that
/// position out, from [`Cab::input_state`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clicked {
    /// The control it belongs to.
    pub control: Control,
    /// The command of the left mouse button: to be pressed, and let go with the button.
    pub left: Option<Command>,
    /// The command of the right one.
    pub right: Option<Command>,
}

/// The commands a click on a control gives, for a cab with this control.
pub fn commands_of(control: Control) -> [Option<Command>; 2] {
    let of_input = || cab_control(&control.key()).unwrap_or_default();
    match control {
        // two controls the table of the original, and so that of `rsz-input`, leaves out
        Control::IgnitionKey => [Some(Command::LineBreakerToggle), None],
        Control::AutoSandAllowSwitch => [Some(Command::AutoSandboxToggle), None],
        _ => of_input(),
    }
}

/// A sound of a cab to be played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CabSoundDef<'c> {
    /// Its definition.
    pub definition: &'c SoundDef,
    /// Where it is heard \[m\], in the frame of the vehicle.
    pub place: Vec3,
}

impl Cab {
    /// What a click on a submodel of the cab means, for a player with a mouse as for one who walks in the cab and reaches for it. None
    /// for a submodel which is neither a control nor a needle; a needle has no commands. The parts of a control may have a command of their own set by the player: those of
    /// `rsz_input::InputConfig` count before these.
    pub fn clicked(&self, submodel: &str) -> Option<Clicked> {
        let control = self.panel.control_at(submodel)?;
        let [left, right] = commands_of(control);
        Some(Clicked { control, left, right })
    }

    /// Where the levers are, for `rsz-input`: a slider starts there, and a lever knows how many positions there are.
    pub fn input_state(&self, fleet: &Fleet) -> rsz_input::CabState {
        let vehicle = |id| fleet.vehicle(id);
        let (Some(occupied), Some(controlled)) =
            (vehicle(self.units.occupied), vehicle(self.units.controlled))
        else {
            return rsz_input::CabState::default();
        };
        let count = |number: i32| u32::try_from(number).unwrap_or(0);
        let (fiz, state) = (&controlled.definition().fiz, &controlled.state.controllers);
        let brakes = &occupied.state.air.brakes;
        let [lowest, highest] =
            [HandlePosition::Min, HandlePosition::Max].map(|at| brakes.handle.position(at));
        let travel = highest - lowest;
        let train_brake = if travel > 0.0 {
            (brakes.levers.handle_smooth - lowest) / travel
        } else {
            0.0
        };
        let universal = |number| {
            let gauge = self.panel.gauge(Control::Universal(number));
            gauge.map_or_else(UniversalControl::default, |gauge| UniversalControl {
                drag: gauge.drag(),
                position: f64::from(gauge.target()).clamp(0.0, 1.0),
            })
        };
        let wipers = &occupied.state.cab.wipers;
        let of_wiper = |control, position: f64| UniversalControl {
            drag: self
                .panel
                .gauge(control)
                .map(|gauge| gauge.drag())
                .unwrap_or_default(),
            position: position.clamp(0.0, 1.0),
        };
        rsz_input::CabState {
            master_position: count(state.main),
            master_positions: count(fiz.control.main_positions),
            second_position: count(state.second),
            second_positions: count(fiz.control.second_positions),
            coupled_controllers: fiz.control.coupled,
            train_brake: train_brake.clamp(0.0, 1.0),
            independent_brake: brakes.levers.independent.clamp(0.0, 1.0),
            independent_brake_is_knorr: occupied.definition().fiz.brakes.independent_handle
                == rsz_vehicle_def::fiz::HandleKind::Knorr,
            dynamic_brake: controlled
                .state
                .air
                .brakes
                .electrodynamic
                .controller
                .clamp(0.0, 1.0),
            universals: (0..UNIVERSALS).map(universal).collect(),
            wiper_handles: [0, 1, 2, 3].map(|wiper| {
                let position = wipers.position(usize::from(wiper));
                of_wiper(Control::WiperDrive(wiper), position)
            }),
            wiper_reducers: [0, 1, 2, 3].map(|wiper| {
                let setting = wipers.reducers.get(usize::from(wiper)).copied();
                of_wiper(Control::WiperReducer(wiper), setting.unwrap_or(1.0))
            }),
        }
    }

    /// The definition of a sound of this cab and where it is heard. None if the cab hasn't got it, and for the sounds of the vehicle,
    /// which those play who play its others.
    pub fn sound(&self, source: SoundSource) -> Option<CabSoundDef<'_>> {
        let (definition, origin) = match source {
            SoundSource::Cab(sound) => {
                let definition = self.kit.sounds.get(&sound)?;
                (
                    definition,
                    sound.sources().iter().find_map(|origin| self.origin(*origin)),
                )
            }
            SoundSource::Gauge(at, sound) => {
                let gauge = &self
                    .definition()?
                    .controls
                    .get(self.panel.definition_of(at)?)?
                    .gauge;
                let definition = match sound {
                    GaugeSound::Increase => gauge.sound_increase.as_ref(),
                    GaugeSound::Decrease => gauge.sound_decrease.as_ref(),
                    GaugeSound::On => gauge.sound_on.as_ref(),
                    GaugeSound::Off => gauge.sound_off.as_ref(),
                    GaugeSound::Value(value) => gauge.sound_values.get(&value),
                };
                (definition?, self.place_of_gauge(at))
            }
            SoundSource::Lamp(at, lit) => {
                let button = &self
                    .definition()?
                    .lamps
                    .get(self.panel.definition_of_lamp(at)?)?
                    .button;
                let definition = if lit { &button.sound_on } else { &button.sound_off };
                (definition.as_ref()?, self.place_of_lamp(at))
            }
            SoundSource::Vehicle(_) => return None,
        };
        let own = definition.offset.map(Vec3::from).filter(|own| *own != Vec3::ZERO);
        let place = own.or(origin).unwrap_or_else(|| self.middle());
        Some(CabSoundDef { definition, place })
    }

    /// Where a control is \[m\], in the frame of the vehicle: for a sound, an arrow or a hand.
    pub fn place_of(&self, control: Control) -> Option<Vec3> {
        self.place_of_gauge(self.panel.place_of(control)?)
    }

    fn origin(&self, origin: Origin) -> Option<Vec3> {
        match origin {
            Origin::Control(control) => self.place_of(control),
            Origin::Lamp(lamp) => self.place_of_lamp(self.panel.place_of_lamp(lamp)?),
        }
    }

    fn place_of_gauge(&self, at: usize) -> Option<Vec3> {
        let gauge = self.panel.gauges().get(at)?;
        gauge
            .submodels()
            .find_map(|submodel| self.kit.parts(self.place).place(submodel))
    }

    fn place_of_lamp(&self, at: usize) -> Option<Vec3> {
        let button = &self
            .definition()?
            .lamps
            .get(self.panel.definition_of_lamp(at)?)?
            .button;
        let parts = self.kit.parts(self.place);
        let names = ["_on", "_off"].map(|state| format!("{}{state}", button.submodel));
        names.iter().find_map(|name| parts.place_of_lamp(name))
    }

    /// The nearest place to `head` \[m\] which is in the room of the cab. The corners may be the wrong way round in a file: then the
    /// head stays at the second one, as in the original.
    pub fn clamp_inside(&self, head: Vec3) -> Vec3 {
        let Some([low, high]) = self.head_room() else {
            return head;
        };
        head.max(low).min(high)
    }

    /// Whether a place \[m\] is in the room of the cab.
    pub fn is_inside(&self, head: Vec3) -> bool {
        let Some([low, high]) = self.head_room() else {
            return false;
        };
        head.cmpge(low).all() && head.cmple(high).all()
    }

    fn head_room(&self) -> Option<[Vec3; 2]> {
        let [low, high] = self.definition()?.room.map(Vec3::from);
        Some([low + Vec3::Y * LOWEST_HEAD, high + Vec3::Y * HIGHEST_HEAD])
    }

    /// The controls the player can work or read here, in their order.
    pub fn controls(&self) -> impl Iterator<Item = Control> {
        self.panel
            .gauges()
            .iter()
            .filter(|gauge| gauge.is_present())
            .filter_map(|gauge| match gauge.shows {
                Subject::Control(control) => Some(control),
                _ => None,
            })
    }
}

#[cfg(test)]
mod tests;
